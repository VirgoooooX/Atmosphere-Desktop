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
    pub fn meta(&self) -> Option<&gpu::SceneMeta> {
        self.meta.as_ref()
    }
    pub fn current(&self) -> bool {
        self.watch.as_ref().is_none_or(|(p, s)| stamp(p) == *s)
    }
    pub fn backing_data(&self) -> pack::BackingData {
        match &self.bytes {
            Bytes::Static(b) => pack::BackingData::Static(b),
            Bytes::Owned(b) => {
                if let Some((path, Some(st))) = &self.watch {
                    pack::BackingData::File {
                        path: path.clone(),
                        len: st.len,
                        modified: st.modified,
                    }
                } else {
                    pack::BackingData::Owned(b.clone())
                }
            }
        }
    }
}
pub enum Request {
    PackageFor {
        id: String,
        frozen: bool,
        scene: Box<model::Scene>,
        cfg: Box<model::Config>,
    },
    ExactFor {
        source: Source,
        scene: Box<model::Scene>,
        cfg: Box<model::Config>,
    },
}
pub enum Event {
    Begin {
        format: u32,
        exposure: f32,
        name: String,
        source: Source,
        backing: Arc<pack::SceneBacking>,
    },
    Layer {
        index: usize,
        w: u32,
        h: u32,
        pixels: Vec<u8>,
    },
    Done {
        depth: gpu::DepthMaps,
        thumbs: Vec<Option<Thumbnail>>,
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
    fn decode(
        &self,
        mut source: Source,
        scene: &model::Scene,
        cfg: &model::Config,
    ) -> Result<(), String> {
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
        let meta = gpu::SceneMeta::new(data, &outer, source.frozen_water);
        source.meta = Some(meta.clone());
        let (selected, m, layers) = if let Some(ice) = ice {
            let (m, layers) = pack::parse(ice)?;
            (ice, m, layers)
        } else {
            (data, outer, primary)
        };
        let backing = Arc::new(pack::SceneBacking::build(
            data,
            selected,
            &m,
            &layers,
            source.backing_data(),
        ));
        let (layer_mask, depth_mask) = gpu::initial_masks_for_scene(
            scene,
            cfg,
            &meta,
            m.format,
            backing.available_layers(),
            backing.available_depths(),
        );
        self.send(Event::Begin {
            format: m.format,
            exposure: m.exposure,
            name: m.name.clone(),
            source: source.clone(),
            backing: backing.clone(),
        })?;
        // Two bounded decoder lanes. Decode only the active initial layer subset;
        // remaining layers stream on demand from the compact SceneBacking index.
        let thumbs = Mutex::new((0..pack::PARTS).map(|_| None).collect::<Vec<_>>());
        let tasks: Vec<_> = layers
            .into_iter()
            .enumerate()
            .filter(|&(i, b)| {
                !b.is_empty()
                    && !(m.format >= 3 && i == pack::FIELD)
                    && (layer_mask & (1u32 << i) != 0)
            })
            .collect();
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let format = m.format;
        let decode_lane = || -> Result<(), String> {
            while !self.cancelled() && !failed.load(Ordering::Acquire) {
                let Some(&(index, bytes)) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                let (w, h, mut pixels) =
                    pack::decode_for_format(format, bytes, index == pack::FIELD)
                        .inspect_err(|_| failed.store(true, Ordering::Release))?;
                if pack::is_color_layer(index) {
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
        let thumbs = thumbs.into_inner().unwrap();
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let depth = gpu::prepare_depth_masked(selected, &m, depth_mask);
        self.send(Event::Done { depth, thumbs })
    }
    fn run(&self) {
        let result = match &self.request {
            Request::ExactFor { source, scene, cfg } => self.decode(source.clone(), scene, cfg),
            Request::PackageFor {
                id,
                frozen,
                scene,
                cfg,
            } => self.run_package(id, *frozen, scene, cfg),
        };
        if let Err(e) = result {
            if !self.cancelled() {
                let _ = self.send(Event::Failed(e));
            }
        }
    }
    fn run_package(
        &self,
        id: &str,
        requested: bool,
        scene: &model::Scene,
        cfg: &model::Config,
    ) -> Result<(), String> {
        self.package(id).and_then(|source| {
            let source = source.with_frozen(requested);
            let loaded = self.decode(source.clone(), scene, cfg);
            if loaded.is_err()
                && !self.cancelled()
                && matches!(&source.bytes, Bytes::Owned(_))
                && let Some(b) = pack::builtin(id)
            {
                // A corrupt newer local override must never mix layers with the builtin.
                // A new Begin event atomically drops any partially uploaded old data.
                self.decode(
                    Source {
                        bytes: Bytes::Static(b.bytes),
                        watch: source.watch,
                        frozen_water: false,
                        meta: None,
                    },
                    scene,
                    cfg,
                )
            } else {
                loaded
            }
        })
    }
}

pub struct StreamRequest {
    pub pool_id: usize,
    pub source_key: (usize, u32),
    pub backing: Arc<pack::SceneBacking>,
    pub layers: u32,
    pub depths: u8,
}

pub struct StreamEvent {
    pub pool_id: usize,
    pub source_key: (usize, u32),
    pub part: Result<StreamPart, String>,
}

pub enum StreamPart {
    Layer {
        index: usize,
        w: u32,
        h: u32,
        pixels: Vec<u8>,
    },
    Depth {
        anchor: usize,
        map: crate::depth::DepthMap,
    },
}

impl StreamRequest {
    pub fn decode(&self, index: usize) -> Result<StreamPart, String> {
        if index >= pack::PARTS {
            let anchor = index - pack::PARTS;
            let map = self.backing.decode_depth(anchor)?.ok_or("缺失场景深度")?;
            return Ok(StreamPart::Depth { anchor, map });
        }
        let (w, h, pixels) = if index == pack::ATLAS {
            (1024, 1024, crate::particles::build_atlas())
        } else {
            self.backing.decode_layer(index)?.ok_or("缺失场景图层")?
        };
        Ok(StreamPart::Layer {
            index,
            w,
            h,
            pixels,
        })
    }
}

struct StreamQueue {
    stop: bool,
    pending: Vec<StreamRequest>,
}

/// Lightweight single-thread on-demand slice decoder for cold layers and depth anchors.
/// Reads only the exact WebP/ATDP byte ranges via SceneBacking without holding the
/// full `.atmos` package in RAM.
pub struct LayerStreamer {
    shared: Arc<(Mutex<StreamQueue>, Condvar)>,
    rx: mpsc::Receiver<StreamEvent>,
}

impl LayerStreamer {
    pub fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(StreamQueue {
                stop: false,
                pending: Vec::new(),
            }),
            Condvar::new(),
        ));
        let (tx, rx) = mpsc::sync_channel(2);
        let worker = shared.clone();
        std::thread::spawn(move || {
            loop {
                let req = {
                    let (lock, wait) = &*worker;
                    let mut q = lock.lock().unwrap();
                    while !q.stop && q.pending.is_empty() {
                        q = wait.wait(q).unwrap();
                    }
                    if q.stop {
                        return;
                    }
                    q.pending.remove(0)
                };
                let mut parts = req.layers | ((req.depths as u32) << pack::PARTS);
                while parts != 0 {
                    let index = parts.trailing_zeros() as usize;
                    parts &= parts - 1;
                    let part = req
                        .decode(index)
                        .map_err(|e| format!("资源 {index} 加载失败：{e}"));
                    let failed = part.is_err();
                    if tx
                        .send(StreamEvent {
                            pool_id: req.pool_id,
                            source_key: req.source_key,
                            part,
                        })
                        .is_err()
                    {
                        return;
                    }
                    if failed {
                        break;
                    }
                }
            }
        });
        Self { shared, rx }
    }

    pub fn request(&self, req: StreamRequest) {
        if req.layers == 0 && req.depths == 0 {
            return;
        }
        let (lock, wait) = &*self.shared;
        let mut q = lock.lock().unwrap();
        if let Some(existing) = q
            .pending
            .iter_mut()
            .find(|r| r.pool_id == req.pool_id && r.source_key == req.source_key)
        {
            existing.layers |= req.layers;
            existing.depths |= req.depths;
        } else {
            q.pending.push(req);
        }
        wait.notify_one();
    }

    pub fn poll(&self) -> std::result::Result<StreamEvent, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
}

impl Drop for LayerStreamer {
    fn drop(&mut self) {
        let (lock, wait) = &*self.shared;
        let mut q = lock.lock().unwrap();
        q.stop = true;
        q.pending.clear();
        wait.notify_one();
    }
}

#[test]
fn stale_file_stream_signals_failure() {
    let path = std::env::current_exe().unwrap();
    let mut backing = pack::SceneBacking {
        data: pack::BackingData::File {
            path,
            len: 0,
            modified: None,
        },
        format: 5,
        parts: [None; pack::PARTS],
        depths: [None; 4],
    };
    backing.parts[0] = Some(pack::ByteSlice { offset: 0, len: 1 });
    let streamer = LayerStreamer::new();
    streamer.request(StreamRequest {
        pool_id: 7,
        source_key: (4, 3),
        backing: Arc::new(backing),
        layers: 1,
        depths: 0,
    });
    let event = streamer
        .rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap();
    assert_eq!(event.pool_id, 7);
    assert!(matches!(event.part, Err(e) if e.contains("场景文件已变化")));
}
