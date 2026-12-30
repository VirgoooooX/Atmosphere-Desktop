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
        // Only live affected screens, not every historical configured monitor.
        extra: Vec<model::Scene>,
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
        extra: &[model::Scene],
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
        let (mut layer_mask, mut depth_mask) = gpu::initial_masks_for_scene(
            scene,
            cfg,
            &meta,
            m.format,
            backing.available_layers(),
            backing.available_depths(),
        );
        if meta.rules.modern {
            for peer in extra {
                let (l, d) = gpu::initial_masks_for_scene(
                    peer,
                    cfg,
                    &meta,
                    m.format,
                    backing.available_layers(),
                    backing.available_depths(),
                );
                layer_mask |= l;
                depth_mask |= d;
            }
        }
        if original.watch.is_none() && meta.rules.modern {
            let validate =
                |format: u32, parts: &[&[u8]; pack::PARTS], skip: u32| -> Result<(), String> {
                    for (i, b) in parts.iter().enumerate() {
                        if self.cancelled() {
                            return Err("cancelled".into());
                        }
                        if b.is_empty() || i == pack::FIELD || skip & (1 << i) != 0 {
                            continue;
                        }
                        pack::decode_for_format(
                            format,
                            b,
                            i == pack::FIELD
                                || (format == 7 && matches!(i, pack::SKY | pack::SNOW_SKY)),
                        )
                        .map_err(|e| format!("{}: {e}", pack::SLOT_NAMES[i]))?;
                    }
                    Ok(())
                };
            validate(m.format, &layers, layer_mask)?;
            // A frozen variant is a genuine alternate package rather than a
            // synthetic overlay. Validate its colour payload too before commit.
            if source.frozen_water {
                let (om, op) = pack::parse(data)?;
                validate(om.format, &op, 0)?;
            } else {
                let (om, _) = pack::parse(data)?;
                if let Some(raw) = pack::frozen_package(data, &om) {
                    let (fm, fp) = pack::parse(raw)?;
                    validate(fm.format, &fp, 0)?;
                }
            }
        }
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
                let (w, h, mut pixels) = pack::decode_for_format(
                    format,
                    bytes,
                    index == pack::FIELD
                        || (format == 7 && matches!(index, pack::SKY | pack::SNOW_SKY)),
                )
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
            Request::ExactFor {
                source,
                scene,
                cfg,
                extra,
            } => self.decode(source.clone(), scene, cfg, extra),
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
            let loaded = self.decode(source.clone(), scene, cfg, &[]);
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
                    &[],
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
    pub retryable: bool,
    pub index: usize,
    pub abandoned: u32,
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
    pub fn decode(&self, index: usize) -> std::io::Result<StreamPart> {
        if index >= pack::PARTS {
            let anchor = index - pack::PARTS;
            let mut map = self
                .backing
                .decode_depth(anchor)?
                .ok_or_else(|| std::io::Error::other("缺失场景深度"))?;
            map.crop_centered = self.backing.format == 7;
            return Ok(StreamPart::Depth { anchor, map });
        }
        let (w, h, pixels) = if index == pack::ATLAS {
            (1024, 1024, crate::particles::build_atlas())
        } else {
            self.backing
                .decode_layer(index)?
                .ok_or_else(|| std::io::Error::other("缺失场景图层"))?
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
                    let part = req.decode(index);
                    let retryable = part.as_ref().is_err_and(|e| {
                        use std::io::ErrorKind;
                        use windows_sys::Win32::Foundation::{
                            ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
                        };
                        matches!(
                            e.raw_os_error().map(|v| v as u32),
                            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
                        ) || matches!(
                            e.kind(),
                            ErrorKind::Interrupted
                                | ErrorKind::WouldBlock
                                | ErrorKind::TimedOut
                                | ErrorKind::NotFound
                        )
                    });
                    let failed = part.is_err();
                    if tx
                        .send(StreamEvent {
                            pool_id: req.pool_id,
                            source_key: req.source_key,
                            part: part.map_err(|e| format!("资源 {index} 加载失败：{e}")),
                            retryable,
                            index,
                            abandoned: if failed { parts } else { 0 },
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
        width: 3840,
        height: 2160,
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
    assert!(!event.retryable);
    assert!(matches!(event.part, Err(e) if e.contains("场景文件已变化")));
}

#[test]
fn v7_apply_worker_prefetches_actual_peer_seasons() {
    use crate::model::{Config, Scene};
    let mut webp = vec![];
    image_webp::WebPEncoder::new(&mut webp)
        .encode(
            &[80u8, 120, 170].repeat(64 * 64),
            64,
            64,
            image_webp::ColorType::Rgb8,
        )
        .unwrap();
    let bytes = pack::build_custom_scene(
        "qa-peer",
        "Peer QA",
        1,
        &[(0, webp.clone()), (1, webp.clone()), (2, webp)],
        Some(pack::Seasons {
            mode: pack::SeasonMode::Discrete,
            schedule: [301, 601, 901, 1201],
        }),
    )
    .unwrap();
    // Select two actual authored seasons on different screens, not every
    // possible scene or a stale display's saved config.
    let one = Scene {
        package: "qa-peer".into(),
        mode: 2,
        season: 2,
        kind: 1,
        hour: Some(12.),
        ..Default::default()
    };
    let two = Scene {
        package: "qa-peer".into(),
        mode: 2,
        season: 3,
        kind: 1,
        hour: Some(12.),
        ..Default::default()
    };
    let worker = Worker::new();
    let session = worker.start(Request::ExactFor {
        source: Source::imported(bytes.into()),
        scene: Box::new(one),
        cfg: Box::new(Config::default()),
        extra: vec![two],
    });
    let start = std::time::Instant::now();
    let mut mask = 0u32;
    loop {
        match session.poll() {
            Ok(Event::Layer { index, .. }) => mask |= 1 << index,
            Ok(Event::Done { .. }) => break,
            Ok(Event::Failed(e)) => panic!("{e}"),
            _ => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
        assert!(start.elapsed().as_secs() < 5);
    }
    assert_eq!(
        mask,
        (1 << 1) | (1 << 2),
        "only two actual active peers should be decoded"
    );
}
