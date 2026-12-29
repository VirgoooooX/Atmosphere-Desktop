//! Official scene catalog (embedded fallback + online refresh from GitHub Releases)
//! and background streaming downloader with SHA-256 & package verification.
use crate::{model, pack, update};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};

const REPO: &str = "VirgoooooX/Atmosphere-Desktop";
const CATALOG_URL: &str =
    "https://github.com/VirgoooooX/Atmosphere-Desktop/releases/download/scenes/scenes-catalog.json";
const CATALOG_FILE: &str = "scenes-catalog.json";
const MAX_CATALOG_BYTES: usize = 512 * 1024;
const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_SCENE_BYTES: u64 = 128 * 1024 * 1024;

const EMBEDDED_CATALOG: &str = include_str!("../assets/scenes/official-catalog.json");
const PREVIEW_LIGHTHOUSE: &[u8] = include_bytes!("../assets/scenes/previews/lighthouse-coast.webp");
const PREVIEW_ALPINE: &[u8] = include_bytes!("../assets/scenes/previews/alpine-meadow.webp");

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfficialScene {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: u32,
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
    pub url: String,
    #[serde(default)]
    pub preview_url: String,
}

#[derive(Deserialize, Serialize)]
struct CatalogDoc {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    scenes: Vec<OfficialScene>,
}

fn default_version() -> u32 {
    1
}

fn valid_url(url: &str) -> bool {
    url.starts_with("https://") && url.len() <= 512 && !url.contains(char::is_whitespace)
}

fn valid_scene(s: &OfficialScene) -> bool {
    model::valid_id(&s.id)
        && !s.name.trim().is_empty()
        && s.version > 0
        && s.size > 0
        && s.size <= MAX_SCENE_BYTES
        && valid_url(&s.url)
        && (s.preview_url.is_empty() || valid_url(&s.preview_url))
        && (s.sha256.is_empty()
            || (s.sha256.len() == 64 && s.sha256.bytes().all(|b| b.is_ascii_hexdigit())))
}

fn parse_catalog(bytes: &[u8]) -> Option<Vec<OfficialScene>> {
    let doc: CatalogDoc = serde_json::from_slice(bytes).ok()?;
    let scenes: Vec<_> = doc.scenes.into_iter().filter(valid_scene).collect();
    if scenes.is_empty() {
        return None;
    }
    Some(scenes)
}

pub fn merge_catalog(mut base: Vec<OfficialScene>, incoming: Vec<OfficialScene>) -> Vec<OfficialScene> {
    for item in incoming {
        if let Some(existing) = base
            .iter_mut()
            .find(|s| s.id.eq_ignore_ascii_case(&item.id))
        {
            if item.version >= existing.version {
                *existing = item;
            }
        } else {
            base.push(item);
        }
    }
    base
}

pub fn embedded_catalog() -> Vec<OfficialScene> {
    parse_catalog(EMBEDDED_CATALOG.as_bytes()).unwrap_or_default()
}

pub fn initial_catalog() -> Vec<OfficialScene> {
    let base = embedded_catalog();
    let cached = fs::read(model::path(CATALOG_FILE))
        .ok()
        .and_then(|bytes| parse_catalog(&bytes));
    match cached {
        Some(items) => merge_catalog(base, items),
        None => base,
    }
}

pub fn embedded_preview(id: &str) -> Option<&'static [u8]> {
    if id.eq_ignore_ascii_case("lighthouse-coast") {
        Some(PREVIEW_LIGHTHOUSE)
    } else if id.eq_ignore_ascii_case("alpine-meadow") {
        Some(PREVIEW_ALPINE)
    } else {
        None
    }
}

fn preview_cache_path(id: &str) -> PathBuf {
    model::path("previews").join(format!("{id}.webp"))
}

fn http_agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(timeout))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .new_agent()
}

pub fn fetch_preview(scene: &OfficialScene) -> Option<Vec<u8>> {
    if let Some(bytes) = embedded_preview(&scene.id) {
        return Some(bytes.to_vec());
    }
    let cache = preview_cache_path(&scene.id);
    if let Ok(bytes) = fs::read(&cache)
        && !bytes.is_empty()
    {
        return Some(bytes);
    }
    if !valid_url(&scene.preview_url) {
        return None;
    }
    let bytes = http_agent(Duration::from_secs(12))
        .get(&scene.preview_url)
        .header("User-Agent", "Atmosphere-Desktop")
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(MAX_PREVIEW_BYTES as u64)
        .read_to_vec()
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    if let Some(parent) = cache.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cache, &bytes);
    Some(bytes)
}

pub struct CatalogSync {
    pending: Option<Receiver<Vec<OfficialScene>>>,
    started: bool,
}

impl CatalogSync {
    pub fn new() -> Self {
        Self {
            pending: None,
            started: false,
        }
    }

    pub fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let Ok(mut resp) = http_agent(Duration::from_secs(12))
                .get(CATALOG_URL)
                .header("User-Agent", "Atmosphere-Desktop")
                .header("Accept", "application/json")
                .call()
            else {
                return;
            };
            let Ok(bytes) = resp
                .body_mut()
                .with_config()
                .limit(MAX_CATALOG_BYTES as u64)
                .read_to_vec()
            else {
                return;
            };
            let Some(online) = parse_catalog(&bytes) else {
                return;
            };
            let _ = model::save(CATALOG_FILE, &bytes);
            let merged = merge_catalog(embedded_catalog(), online);
            let _ = tx.send(merged);
        });
    }

    pub fn poll(&mut self) -> Option<Vec<OfficialScene>> {
        let rx = self.pending.as_ref()?;
        match rx.try_recv() {
            Ok(list) => {
                self.pending = None;
                Some(list)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

enum WorkerMsg {
    Progress { downloaded: u64, total: u64 },
    Done,
    Cancelled,
    Failed(String),
}

pub enum DownloadEvent {
    None,
    Progress,
    Finished { id: String, name: String },
    Cancelled { name: String },
    Failed { name: String, error: String },
}

struct ActiveDownload {
    scene: OfficialScene,
    downloaded: u64,
    total: u64,
    cancelled: Arc<AtomicBool>,
    rx: Receiver<WorkerMsg>,
}

pub struct SceneDownloader {
    active: Option<ActiveDownload>,
}

impl SceneDownloader {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active.as_ref().map(|a| a.scene.id.as_str())
    }

    pub fn progress(&self, id: &str) -> Option<(u64, u64)> {
        let a = self.active.as_ref()?;
        if a.scene.id.eq_ignore_ascii_case(id) {
            Some((a.downloaded, a.total.max(1)))
        } else {
            None
        }
    }

    pub fn cancel(&mut self) {
        if let Some(a) = &self.active {
            a.cancelled.store(true, Ordering::Release);
        }
    }

    pub fn start(&mut self, scene: OfficialScene) {
        self.cancel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        let task_scene = scene.clone();
        let total = scene.size;
        std::thread::spawn(move || {
            let result = download_and_install(&task_scene, &flag, &tx);
            match result {
                Ok(()) => {
                    let _ = tx.send(WorkerMsg::Done);
                }
                Err(e) if flag.load(Ordering::Acquire) => {
                    let _ = e;
                    let _ = tx.send(WorkerMsg::Cancelled);
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Failed(e));
                }
            }
        });
        self.active = Some(ActiveDownload {
            scene,
            downloaded: 0,
            total,
            cancelled,
            rx,
        });
    }

    pub fn poll(&mut self) -> DownloadEvent {
        let Some(active) = &mut self.active else {
            return DownloadEvent::None;
        };
        let mut progressed = false;
        loop {
            match active.rx.try_recv() {
                Ok(WorkerMsg::Progress { downloaded, total }) => {
                    active.downloaded = downloaded;
                    if total > 0 {
                        active.total = total;
                    }
                    progressed = true;
                }
                Ok(WorkerMsg::Done) => {
                    let scene = self.active.take().unwrap().scene;
                    return DownloadEvent::Finished {
                        id: scene.id,
                        name: scene.name,
                    };
                }
                Ok(WorkerMsg::Cancelled) => {
                    let scene = self.active.take().unwrap().scene;
                    return DownloadEvent::Cancelled { name: scene.name };
                }
                Ok(WorkerMsg::Failed(error)) => {
                    let scene = self.active.take().unwrap().scene;
                    return DownloadEvent::Failed {
                        name: scene.name,
                        error,
                    };
                }
                Err(TryRecvError::Empty) => {
                    return if progressed {
                        DownloadEvent::Progress
                    } else {
                        DownloadEvent::None
                    };
                }
                Err(TryRecvError::Disconnected) => {
                    let scene = self.active.take().unwrap().scene;
                    return DownloadEvent::Failed {
                        name: scene.name,
                        error: "下载任务异常中断".into(),
                    };
                }
            }
        }
    }
}

fn download_and_install(
    scene: &OfficialScene,
    cancelled: &AtomicBool,
    tx: &mpsc::Sender<WorkerMsg>,
) -> Result<(), String> {
    if !valid_scene(scene) {
        return Err("官方场景元数据无效".into());
    }
    let dir = model::scenes_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建场景目录：{e}"))?;
    let part = dir.join(format!(".{}.atmos.part", scene.id));
    let cleanup = |p: &PathBuf| {
        let _ = fs::remove_file(p);
    };

    let resp = http_agent(Duration::from_secs(300))
        .get(&scene.url)
        .header("User-Agent", "Atmosphere-Desktop")
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| format!("连接 GitHub Releases 失败（{REPO}）：{e}"))?;

    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(scene.size);
    if content_len > MAX_SCENE_BYTES {
        return Err("场景包体积超过安全限制".into());
    }

    let mut reader = resp.into_body().into_reader();
    let mut file = fs::File::create(&part).map_err(|e| format!("无法创建临时文件：{e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_report = 0u64;
    loop {
        if cancelled.load(Ordering::Acquire) {
            drop(file);
            cleanup(&part);
            return Err("cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|e| {
            cleanup(&part);
            format!("下载中断：{e}")
        })?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_SCENE_BYTES {
            drop(file);
            cleanup(&part);
            return Err("下载文件超过安全大小限制".into());
        }
        file.write_all(&buf[..n]).map_err(|e| {
            cleanup(&part);
            format!("写入临时文件失败：{e}")
        })?;
        if downloaded.saturating_sub(last_report) >= 256 * 1024 || downloaded == content_len {
            last_report = downloaded;
            let _ = tx.send(WorkerMsg::Progress {
                downloaded,
                total: content_len.max(downloaded),
            });
        }
    }
    file.flush().map_err(|e| {
        cleanup(&part);
        format!("落盘失败：{e}")
    })?;
    drop(file);

    if cancelled.load(Ordering::Acquire) {
        cleanup(&part);
        return Err("cancelled".into());
    }

    let data = fs::read(&part).map_err(|e| {
        cleanup(&part);
        format!("读取下载文件失败：{e}")
    })?;
    if !scene.sha256.is_empty() {
        let actual = update::sha256(&data).inspect_err(|_| cleanup(&part))?;
        if !actual.eq_ignore_ascii_case(&scene.sha256) {
            cleanup(&part);
            return Err("场景包 SHA-256 校验不匹配，已取消安装".into());
        }
    }
    let (manifest, _) = pack::parse(&data).map_err(|e| {
        cleanup(&part);
        format!("场景包格式校验失败：{e}")
    })?;
    if !manifest.id.eq_ignore_ascii_case(&scene.id) {
        cleanup(&part);
        return Err("场景包 ID 与官方清单不匹配".into());
    }

    let target = model::scene_path(&scene.id);
    unsafe {
        if MoveFileExW(
            crate::w(&part.to_string_lossy()).as_ptr(),
            crate::w(&target.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        ) == 0
        {
            let err = std::io::Error::last_os_error();
            cleanup(&part);
            return Err(format!("安装场景文件失败：{err}"));
        }
    }
    let legacy = model::legacy_scene_path(&scene.id);
    if legacy.is_file() {
        let _ = fs::remove_file(legacy);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_is_valid() {
        let list = embedded_catalog();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "lighthouse-coast");
        assert_eq!(list[1].id, "alpine-meadow");
        for item in &list {
            assert!(valid_scene(item));
            assert!(embedded_preview(&item.id).is_some());
        }
    }

    #[test]
    fn merge_updates_existing_and_appends_new() {
        let base = embedded_catalog();
        let mut updated = base[0].clone();
        updated.version += 1;
        updated.description = "新版灯塔".into();
        let extra = OfficialScene {
            id: "corner-tower".into(),
            name: "故宫角楼".into(),
            description: "红墙金瓦与护城河".into(),
            version: 1,
            size: 42 * 1024 * 1024,
            sha256: String::new(),
            url: "https://github.com/VirgoooooX/Atmosphere-Desktop/releases/download/scenes/corner-tower.atmos".into(),
            preview_url: String::new(),
        };
        let merged = merge_catalog(base, vec![updated.clone(), extra.clone()]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].version, updated.version);
        assert_eq!(merged[0].description, "新版灯塔");
        assert_eq!(merged[2].id, "corner-tower");
    }
}
