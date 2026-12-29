//! Single, latest-wins CPU scene worker. No D3D interface or HWND crosses threads.
//! One queued layer lets the decoders run while the UI uploads. No relay queue.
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
    frozen_water: bool,
    meta: Option<gpu::SceneMeta>,
}
impl Source {
    pub fn imported(data: Arc<[u8]>) -> Self {
        Self {
            bytes: Bytes::Owned(data),
            watch: None,
            frozen_water: false,
            meta: None,
        }
    }
    pub fn bytes(&self) -> &[u8] {
        match &self.bytes {
            Bytes::Static(b) => b,
            Bytes::Owned(b) => b,
        }
    }
    pub fn with_frozen(mut self, requested: bool) -> Self {
        self.frozen_water = requested;
        self.meta = None;
        self
    }
    pub fn frozen(&self) -> bool {
        self.frozen_water
    }
    pub fn meta(&self) -> Option<&gpu::SceneMeta> {
        self.meta.as_ref()
    }
    pub fn current(&self) -> bool {
        self.watch.as_ref().is_none_or(|(p, s)| stamp(p) == *s)
    }
}
pub enum Request {
    Package(String),
    PackageVariant(String, bool),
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
        let path = model::find_scene_file(real).unwrap_or_else(|| model::scene_path(real));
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
            frozen_water: false,
            meta: None,
        })
    }
    fn decode(&self, mut source: Source) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        // Clone only the Arc/static byte reference; decode selected payload in the
        // worker. Keep the full outer package in Source for Apply/install fidelity.
        let original = source.clone();
        let data = original.bytes();
        let (outer, primary) = pack::parse(data)?;
        let ice = if source.frozen_water {
            pack::frozen_package(data, &outer)
        } else {
            None
        };
        source.frozen_water = ice.is_some();
        source.meta = Some(gpu::SceneMeta::new(data, &outer, source.frozen_water));
        let (selected, m, layers) = if let Some(ice) = ice {
            let (m, layers) = pack::parse(ice)?;
            (ice, m, layers)
        } else {
            (data, outer, primary)
        };
        self.send(Event::Begin {
            format: m.format,
            exposure: m.exposure,
            name: m.name.clone(),
            source: source.clone(),
        })?;
        // Two bounded decoder lanes. No full decoded scene cache; at most two
        // lane-local RGBA buffers plus one queued and one uploading. No relay thread.
        // Thumbnails indexed by role remain deterministic even if layers finish out of order.
        let thumbs = Mutex::new([const { None }; 7]);
        let tasks: Vec<_> = layers
            .into_iter()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .collect();
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let format = m.format;
        let decode_lane = || -> Result<(), String> {
            while !self.cancelled() && !failed.load(Ordering::Acquire) {
                let Some(&(index, bytes)) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                let (w, h, mut pixels) = pack::decode(bytes, index == pack::FIELD)
                    .inspect_err(|_| failed.store(true, Ordering::Release))?;
                if index < 7 {
                    let thumb = Thumbnail::sample(w, h, &pixels);
                    thumbs.lock().unwrap()[index] = Some(thumb);
                }
                gpu::prepare_pixels(index, format, w, h, &mut pixels);
                self.send(Event::Layer {
                    index,
                    w,
                    h,
                    pixels,
                })?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let other = scope.spawn(decode_lane);
            let result = decode_lane();
            other.join().map_err(|_| "场景解码线程异常")?.and(result)
        })?;
        let thumbs = thumbs
            .into_inner()
            .unwrap()
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("缺失必需的场景缩略图")?;
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let depth = gpu::prepare_depth(selected, &m);
        self.send(Event::Done { depth, thumbs })
    }
    fn run(&self) {
        let result = match &self.request {
            Request::Exact(source) => self.decode(source.clone()),
            Request::Package(id) | Request::PackageVariant(id, _) => {
                self.package(id).and_then(|source| {
                    let requested = matches!(&self.request, Request::PackageVariant(_, true));
                    let source = source.with_frozen(requested);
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
                            frozen_water: false,
                            meta: None,
                        })
                    } else {
                        loaded
                    }
                })
            }
        };
        if let Err(e) = result {
            if !self.cancelled() {
                let _ = self.send(Event::Failed(e));
            }
        }
    }
}
