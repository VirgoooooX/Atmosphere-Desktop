//! Single, latest-wins CPU scene worker. No D3D interface or HWND crosses threads.
//! One decoded layer in the bounded channel; UI / immediate context never waits.
use crate::{gpu, model, pack, ui_draw::Thumbnail};
use std::{
    borrow::Cow,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::SystemTime,
};
#[derive(Clone)]
enum Bytes {
    Static(&'static [u8]),
    Owned(Arc<[u8]>),
}
#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}
fn stamp(path: &PathBuf) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| Stamp {
        len: m.len(),
        modified: m.modified().ok(),
    })
}
#[derive(Clone)]
pub struct Source {
    bytes: Bytes,
    watch: Option<(PathBuf, Option<Stamp>)>,
}
impl Source {
    pub fn imported(data: Arc<[u8]>) -> Self {
        Self {
            bytes: Bytes::Owned(data),
            watch: None,
        }
    }
    pub fn bytes(&self) -> &[u8] {
        match &self.bytes {
            Bytes::Static(b) => b,
            Bytes::Owned(b) => b,
        }
    }
    pub fn current(&self) -> bool {
        self.watch.as_ref().is_none_or(|(p, s)| stamp(p) == *s)
    }
}
pub enum Request {
    Package(String),
    Exact(Source),
}
pub enum Event {
    Begin {
        format: u32,
        exposure: f32,
        name: String,
        source: Source,
    },
    Layer {
        index: usize,
        w: u32,
        h: u32,
        pixels: Vec<u8>,
    },
    Done {
        depth: gpu::DepthMaps,
        thumbs: Vec<Thumbnail>,
    },
    Failed(String),
}
struct Job {
    request: Request,
    tx: mpsc::SyncSender<Event>,
    cancelled: Arc<AtomicBool>,
}
struct Queue {
    stop: bool,
    next: Option<Job>,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
pub struct Worker {
    shared: Shared,
}
pub struct Session {
    rx: mpsc::Receiver<Event>,
    cancelled: Arc<AtomicBool>,
}
impl Session {
    pub fn poll(&self) -> std::result::Result<Event, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release)
    }
}
impl Worker {
    pub fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(Queue {
                stop: false,
                next: None,
            }),
            Condvar::new(),
        ));
        let worker = shared.clone();
        std::thread::spawn(move || {
            loop {
                let job = {
                    let (lock, wait) = &*worker;
                    let mut q = lock.lock().unwrap();
                    while !q.stop && q.next.is_none() {
                        q = wait.wait(q).unwrap()
                    }
                    if q.stop {
                        return;
                    }
                    q.next.take().unwrap()
                };
                job.run();
            }
        });
        Self { shared }
    }
    pub fn start(&self, request: Request) -> Session {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let (lock, wait) = &*self.shared;
        let mut q = lock.lock().unwrap();
        if let Some(old) = q.next.replace(Job {
            request,
            tx,
            cancelled: cancelled.clone(),
        }) {
            old.cancelled.store(true, Ordering::Release);
        }
        wait.notify_one();
        Session { rx, cancelled }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, wait) = &*self.shared;
        let mut q = lock.lock().unwrap();
        q.stop = true;
        if let Some(next) = q.next.take() {
            next.cancelled.store(true, Ordering::Release)
        }
        wait.notify_one();
    }
}
impl Job {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn send(&self, e: Event) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        self.tx.send(e).map_err(|_| "cancelled".into())
    }
    fn package(&self, id: &str) -> Result<Source, String> {
        let real = pack::builtin(id).map_or(id, |b| b.id);
        let path = model::path(&format!("scene-{real}.atmos"));
        let prior = stamp(&path);
        let b = model::package(id)?;
        let after = stamp(&path);
        if prior != after {
            return Err("场景文件已变化，请重新选择".into());
        }
        Ok(Source {
            bytes: match b {
                Cow::Borrowed(x) => Bytes::Static(x),
                Cow::Owned(x) => Bytes::Owned(x.into()),
            },
            watch: Some((path, after)),
        })
    }
    fn decode(&self, source: Source) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let data = source.bytes();
        let (m, layers) = pack::parse(data)?;
        self.send(Event::Begin {
            format: m.format,
            exposure: m.exposure,
            name: m.name.clone(),
            source: source.clone(),
        })?;
        // Two bounded decoder lanes. No full decoded scene cache; at most two
        // lane-local RGBA buffers plus the one-channel item and current upload.
        // Thumbnails indexed by role remain deterministic even if layers finish out of order.
        let mut thumbs: [Option<Thumbnail>; 7] = std::array::from_fn(|_| None);
        let tasks: Vec<_> = layers
            .into_iter()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .collect();
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let format = m.format;
        std::thread::scope(|scope| -> Result<(), String> {
            type Decoded = (usize, u32, u32, Vec<u8>, Option<Thumbnail>);
            let (tx, rx) = mpsc::sync_channel::<Result<Decoded, String>>(0);
            for _ in 0..2 {
                let tx = tx.clone();
                let tasks = &tasks;
                let next = &next;
                let failed = &failed;
                scope.spawn(move || {
                    loop {
                        if self.cancelled() || failed.load(Ordering::Acquire) {
                            break;
                        }
                        let Some(&(index, b)) = tasks.get(next.fetch_add(1, Ordering::Relaxed))
                        else {
                            break;
                        };
                        let result =
                            pack::decode(b, index == pack::FIELD).map(|(w, h, mut pixels)| {
                                let thumb = (index < 7).then(|| Thumbnail::sample(w, h, &pixels));
                                gpu::prepare_pixels(index, format, w, h, &mut pixels);
                                (index, w, h, pixels, thumb)
                            });
                        let bad = result.is_err();
                        if tx.send(result).is_err() || bad {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            let mut result = Ok(());
            for decoded in &rx {
                match decoded.and_then(|(index, w, h, pixels, thumb)| {
                    if let Some(t) = thumb {
                        thumbs[index] = Some(t)
                    }
                    self.send(Event::Layer {
                        index,
                        w,
                        h,
                        pixels,
                    })
                }) {
                    Ok(()) => {}
                    Err(e) => {
                        failed.store(true, Ordering::Release);
                        result = Err(e);
                        break;
                    }
                }
            }
            drop(rx);
            result
        })?;
        let thumbs = thumbs
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("缺失必需的场景缩略图")?;
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let depth = gpu::prepare_depth(data, &m);
        self.send(Event::Done { depth, thumbs })
    }
    fn run(&self) {
        let result = match &self.request {
            Request::Exact(source) => self.decode(source.clone()),
            Request::Package(id) => self.package(id).and_then(|source| {
                let loaded = self.decode(source.clone());
                if loaded.is_err()
                    && !self.cancelled()
                    && matches!(&source.bytes, Bytes::Owned(_))
                    && let Some(b) = pack::builtin(id)
                {
                    // A corrupt newer local override must never mix layers with the builtin.
                    // A new Begin event atomically drops any partially uploaded old data.
                    self.decode(Source {
                        bytes: Bytes::Static(b.bytes),
                        watch: source.watch,
                    })
                } else {
                    loaded
                }
            }),
        };
        if let Err(e) = result {
            if !self.cancelled() {
                let _ = self.send(Event::Failed(e));
            }
        }
    }
}
