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
// A cache from the old distribution repository contains retired download URLs.
const CATALOG_FILE: &str = "official-scenes.json";
const MAX_CATALOG_BYTES: usize = 512 * 1024;
const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_SCENE_BYTES: u64 = 128 * 1024 * 1024;

const EMBEDDED_CATALOG: &str = include_str!("../assets/scenes/official-catalog.json");
const PREVIEW_LIGHTHOUSE: &[u8] = include_bytes!("../assets/scenes/previews/lighthouse-coast.webp");
const PREVIEW_ALPINE: &[u8] = include_bytes!("../assets/scenes/previews/alpine-meadow.webp");
const PREVIEW_CORNER_TOWER: &[u8] =
    include_bytes!("../assets/scenes/previews/forbidden-city-corner-tower.webp");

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
        && s.sha256.len() == 64
        && s.sha256.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_catalog(bytes: &[u8]) -> Option<Vec<OfficialScene>> {
    let doc: CatalogDoc = serde_json::from_slice(bytes).ok()?;
    let scenes: Vec<_> = doc.scenes.into_iter().filter(valid_scene).collect();
    if scenes.is_empty() {
        return None;
    }
    Some(scenes)
}

pub fn merge_catalog(
    mut base: Vec<OfficialScene>,
    incoming: Vec<OfficialScene>,
) -> Vec<OfficialScene> {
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
    if id.eq_ignore_ascii_case("mountain") {
        Some(include_bytes!("../assets/scenes/previews/mountain.webp"))
    } else if id.eq_ignore_ascii_case("lighthouse-coast") {
        Some(PREVIEW_LIGHTHOUSE)
    } else if id.eq_ignore_ascii_case("alpine-meadow") {
        Some(PREVIEW_ALPINE)
    } else if id.eq_ignore_ascii_case("forbidden-city-corner-tower") {
        Some(PREVIEW_CORNER_TOWER)
    } else {
        None
    }
}

#[derive(Deserialize)]
struct GhRelease {
    assets: Vec<GhAsset>,
}
#[derive(Deserialize)]
struct GhAsset {
    id: u64,
    name: String,
    size: u64,
}

fn gh_find_scene_asset(gh: &std::path::Path, asset_name: &str) -> Result<GhAsset, String> {
    let bytes = update::gh_get(
        gh,
        &format!("repos/{REPO}/releases/tags/scenes"),
        "application/vnd.github+json",
        MAX_CATALOG_BYTES,
        Duration::from_secs(20),
    )?;
    let release: GhRelease =
        serde_json::from_slice(&bytes).map_err(|_| "GitHub 场景发布数据无效")?;
    release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(asset_name))
        .ok_or_else(|| format!("未在 scenes 发布中找到资产 {asset_name}"))
}

fn url_asset_name(url: &str) -> Option<&str> {
    url.rsplit('/').next().filter(|s| !s.is_empty())
}

fn preview_cache_path(id: &str) -> PathBuf {
    model::path("previews").join(format!("{id}.webp"))
}

pub fn cached_preview_bytes(id: &str) -> Option<Vec<u8>> {
    if let Some(bytes) = embedded_preview(id) {
        return Some(bytes.to_vec());
    }
    let cache = preview_cache_path(id);
    fs::read(&cache).ok().filter(|b| !b.is_empty())
}

fn http_agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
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
        .ok()
        .and_then(|mut r| {
            r.body_mut()
                .with_config()
                .limit(MAX_PREVIEW_BYTES as u64)
                .read_to_vec()
                .ok()
        })
        .or_else(|| {
            let gh = update::gh_path()?;
            let name = url_asset_name(&scene.preview_url)?;
            let asset = gh_find_scene_asset(&gh, name).ok()?;
            update::gh_get(
                &gh,
                &format!("repos/{REPO}/releases/assets/{}", asset.id),
                "application/octet-stream",
                MAX_PREVIEW_BYTES,
                Duration::from_secs(20),
            )
            .ok()
        })?;
    if bytes.is_empty() {
        return None;
    }
    if let Some(parent) = cache.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cache, &bytes);
    Some(bytes)
}

pub enum CatalogPoll {
    None,
    Updated {
        list: Vec<OfficialScene>,
        manual: bool,
    },
    Failed {
        error: String,
        manual: bool,
    },
}

pub struct CatalogSync {
    pending: Option<(Receiver<Result<Vec<OfficialScene>, String>>, bool)>,
    succeeded: bool,
}

impl CatalogSync {
    pub fn new() -> Self {
        Self {
            pending: None,
            succeeded: false,
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn ensure_started(&mut self) {
        if self.succeeded || self.pending.is_some() {
            return;
        }
        self.refresh(false);
    }

    pub fn refresh(&mut self, manual: bool) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some((rx, manual));
        std::thread::spawn(move || {
            let res = (|| -> Result<Vec<OfficialScene>, String> {
                let public = http_agent(Duration::from_secs(12))
                    .get(CATALOG_URL)
                    .header("User-Agent", "Atmosphere-Desktop")
                    .header("Accept", "application/json")
                    .call()
                    .ok()
                    .and_then(|mut resp| {
                        resp.body_mut()
                            .with_config()
                            .limit(MAX_CATALOG_BYTES as u64)
                            .read_to_vec()
                            .ok()
                    });
                let bytes = match public {
                    Some(b) => b,
                    None => {
                        let gh = update::gh_path()
                            .ok_or("无法读取在线壁纸清单；私有仓库需安装 GitHub CLI 并登录")?;
                        let asset = gh_find_scene_asset(&gh, "scenes-catalog.json")?;
                        update::gh_get(
                            &gh,
                            &format!("repos/{REPO}/releases/assets/{}", asset.id),
                            "application/octet-stream",
                            MAX_CATALOG_BYTES,
                            Duration::from_secs(20),
                        )?
                    }
                };
                let online = parse_catalog(&bytes).ok_or("在线场景清单格式无效")?;
                let _ = model::save(CATALOG_FILE, &bytes);
                Ok(merge_catalog(embedded_catalog(), online))
            })();
            let _ = tx.send(res);
        });
    }

    pub fn poll(&mut self) -> CatalogPoll {
        let Some((rx, manual)) = &self.pending else {
            return CatalogPoll::None;
        };
        let manual = *manual;
        match rx.try_recv() {
            Ok(Ok(list)) => {
                self.pending = None;
                self.succeeded = true;
                CatalogPoll::Updated { list, manual }
            }
            Ok(Err(error)) => {
                self.pending = None;
                CatalogPoll::Failed { error, manual }
            }
            Err(TryRecvError::Empty) => CatalogPoll::None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                CatalogPoll::Failed {
                    error: "刷新任务异常中断".into(),
                    manual,
                }
            }
        }
    }
}

enum WorkerMsg {
    Progress { downloaded: u64, total: u64 },
    Done(Verified),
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
            let result = download_and_verify(&task_scene, &flag, &tx);
            match result {
                Ok(file) => {
                    let _ = tx.send(WorkerMsg::Done(file));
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
                Ok(WorkerMsg::Done(file)) => {
                    let job = self.active.take().unwrap();
                    let scene = job.scene;
                    if job.cancelled.load(Ordering::Acquire) {
                        return DownloadEvent::Cancelled { name: scene.name };
                    }
                    if let Err(error) = install(&scene, &file) {
                        return DownloadEvent::Failed {
                            name: scene.name,
                            error,
                        };
                    }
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

struct Verified(PathBuf);
impl Drop for Verified {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn download_and_verify(
    scene: &OfficialScene,
    cancelled: &AtomicBool,
    tx: &mpsc::Sender<WorkerMsg>,
) -> Result<Verified, String> {
    if !valid_scene(scene) {
        return Err("官方场景元数据无效".into());
    }
    let dir = model::scenes_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建场景目录：{e}"))?;
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let part = dir.join(format!(
        ".{}.{}.{}.atmos.part",
        scene.id,
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let verified = Verified(part.clone());
    let cleanup = |p: &PathBuf| {
        let _ = fs::remove_file(p);
    };

    let stream_to_part = |reader: &mut dyn Read, content_len: u64| -> Result<(), String> {
        if content_len > MAX_SCENE_BYTES {
            return Err("场景包体积超过安全限制".into());
        }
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
        Ok(())
    };

    match http_agent(Duration::from_secs(300))
        .get(&scene.url)
        .header("User-Agent", "Atmosphere-Desktop")
        .header("Accept", "application/octet-stream")
        .call()
    {
        Ok(resp) => {
            let content_len = resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(scene.size);
            let mut reader = resp.into_body().into_reader();
            stream_to_part(&mut reader, content_len)?;
        }
        Err(http_err) => {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            let gh = update::gh_path()
                .ok_or_else(|| format!("连接 GitHub Releases 失败（{REPO}）：{http_err}"))?;
            let asset_name = url_asset_name(&scene.url).ok_or("场景包 URL 无效")?;
            let asset = gh_find_scene_asset(&gh, asset_name)?;
            let mut child = Command::new(&gh)
                .args([
                    "api",
                    "--hostname",
                    "github.com",
                    &format!("repos/{REPO}/releases/assets/{}", asset.id),
                    "-H",
                    "Accept: application/octet-stream",
                ])
                .env("GH_PROMPT_DISABLED", "1")
                .env("GH_NO_UPDATE_NOTIFIER", "1")
                .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "GitHub CLI 无法启动".to_string())?;
            let mut pipe = child.stdout.take().ok_or("GitHub CLI 输出不可用")?;
            let res = stream_to_part(&mut pipe, asset.size.max(scene.size));
            if res.is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(res.unwrap_err());
            }
            let status = child.wait().map_err(|e| e.to_string())?;
            if !status.success() {
                cleanup(&part);
                return Err("GitHub CLI 下载失败；私有版请运行 gh auth login".into());
            }
        }
    }

    if cancelled.load(Ordering::Acquire) {
        cleanup(&part);
        return Err("cancelled".into());
    }

    let data = fs::read(&part).map_err(|e| {
        cleanup(&part);
        format!("读取下载文件失败：{e}")
    })?;
    if data.len() as u64 != scene.size {
        return Err("场景包长度不符".into());
    }
    {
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

    if manifest.version != scene.version {
        return Err("场景版本不符".into());
    }
    Ok(verified)
}

// Only the UI thread commits a verified download, serialized with cancel and removal.
fn install(scene: &OfficialScene, file: &Verified) -> Result<(), String> {
    let part = &file.0;
    let target = model::scene_path(&scene.id);
    if let Some(path) = model::find_scene_file(&scene.id)
        && model::read_manifest_header(&path).is_some_and(|m| m.version > scene.version)
        && model::package(&scene.id).is_ok()
    {
        return Err("已保留本地更高版本".into());
    }
    if scene.id.eq_ignore_ascii_case("mountain") && !crate::migration::usable(&target) {
        crate::migration::protect(&target)?
    }
    unsafe {
        if MoveFileExW(
            crate::w(&part.to_string_lossy()).as_ptr(),
            crate::w(&target.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        ) == 0
        {
            let err = std::io::Error::last_os_error();
            return Err(format!("安装场景文件失败：{err}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_before_commit_discards_queued_result() {
        let (tx, rx) = mpsc::channel();
        let mut loader = SceneDownloader::new();
        let mut scene = embedded_catalog().remove(0);
        scene.id = format!("cancel-test-{}", std::process::id());
        let part = std::env::temp_dir().join(format!("{}.atmos.part", scene.id));
        fs::File::create_new(&part).unwrap();
        loader.active = Some(ActiveDownload {
            scene,
            downloaded: 1,
            total: 1,
            cancelled: Arc::new(AtomicBool::new(false)),
            rx,
        });
        tx.send(WorkerMsg::Done(Verified(part.clone()))).unwrap();
        loader.cancel();
        assert!(matches!(loader.poll(), DownloadEvent::Cancelled { .. }));
        assert!(loader.active_id().is_none());
        assert!(!part.exists());
    }

    #[test]
    fn embedded_catalog_is_valid() {
        let list = embedded_catalog();
        assert_eq!(
            list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            [
                "mountain",
                "lighthouse-coast",
                "alpine-meadow",
                "forbidden-city-corner-tower"
            ]
        );
        let mut bad = list[0].clone();
        bad.sha256.clear();
        assert!(!valid_scene(&bad));
        for item in &list {
            assert!(valid_scene(item));
            let prefix = format!("https://github.com/{REPO}/releases/download/scenes/");
            assert_eq!(item.url, format!("{prefix}{}.atmos", item.id));
            assert_eq!(
                item.preview_url,
                format!("{prefix}{}-preview.webp", item.id)
            );
            let preview = embedded_preview(&item.id).expect("embedded preview");
            let (w, h, rgba) = pack::decode_preview(preview).expect("decode embedded preview");
            assert_eq!((w, h), (320, 180));
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
    }

    #[test]
    fn merge_updates_existing_and_appends_new() {
        let base = embedded_catalog();
        let initial_len = base.len();
        let mut updated = base[0].clone();
        updated.version += 1;
        updated.description = "新版灯塔".into();
        let extra = OfficialScene {
            id: "test-extra-scene".into(),
            name: "测试新场景".into(),
            description: "测试说明".into(),
            version: 1,
            size: 42 * 1024 * 1024,
            sha256: String::new(),
            url: "https://github.com/VirgoooooX/Atmosphere-Desktop/releases/download/scenes/test-extra-scene.atmos".into(),
            preview_url: String::new(),
        };
        let merged = merge_catalog(base, vec![updated.clone(), extra.clone()]);
        assert_eq!(merged.len(), initial_len + 1);
        assert_eq!(merged[0].version, updated.version);
        assert_eq!(merged[0].description, "新版灯塔");
        assert_eq!(merged.last().unwrap().id, "test-extra-scene");
    }
}
