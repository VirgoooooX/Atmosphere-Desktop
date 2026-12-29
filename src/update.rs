//! Bounded, opt-out release checks and a same-directory portable EXE transaction.
//! GitHub's authenticated HTTPS asset digest is the trust root (not Authenticode).
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
    Security::Cryptography::*,
    Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    System::Threading::{CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};
const REPO: &str = "VirgoooooX/Atmosphere-Desktop-Releases";
const RELEASE_PREFIX: &str = "Atmosphere-";
const STAGE_PREFIX: &str = ".atmosphere-update-";
const MAX_EXE: usize = 128 * 1024 * 1024;
const META_MAX: usize = 2 * 1024 * 1024;
const CHECK_PERIOD: Duration = Duration::from_secs(86400);
const RETRY_PERIOD: Duration = Duration::from_secs(3600);
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Deserialize, Debug)]
struct Asset {
    id: u64,
    name: String,
    size: usize,
    digest: Option<String>,
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Clone, Debug)]
enum Source {
    Public,
    Cli(PathBuf),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateKind {
    Installer,
    Portable,
}
#[derive(Clone, Debug)]
struct Available {
    tag: String,
    kind: UpdateKind,
    asset: Asset,
    checksum: Asset,
    source: Source,
}
enum Staged {
    Portable {
        dir: PathBuf,
        target: PathBuf,
        tag: String,
        digest: String,
        size: usize,
    },
    Installer {
        setup: PathBuf,
        install_dir: PathBuf,
    },
}
impl Staged {
    fn cleanup(&self) {
        match self {
            Staged::Portable { dir, .. } => clean(dir),
            Staged::Installer { setup, .. } => {
                let _ = fs::remove_file(setup);
            }
        }
    }
}
enum Reply {
    Check(Result<Option<Available>>),
    Download(Result<Staged>),
}
pub struct Updater {
    pending: Option<Receiver<Reply>>,
    available: Option<Available>,
    next: Instant,
    pub status: String,
    pub detail: String,
    downloading: bool,
    notified: Option<String>,
}
impl Updater {
    pub fn new() -> Self {
        Self {
            pending: None,
            available: None,
            next: Instant::now() + Duration::from_secs(6),
            status: "尚未检查".into(),
            detail: String::new(),
            downloading: false,
            notified: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn has_update(&self) -> bool {
        self.available.is_some()
    }
    pub fn new_notice(&mut self) -> Option<String> {
        let tag = &self.available.as_ref()?.tag;
        if self.notified.as_ref() == Some(tag) {
            return None;
        }
        self.notified = Some(tag.clone());
        Some(tag.clone())
    }
    pub fn button(&self) -> &str {
        if self.downloading {
            "下载并校验中…"
        } else if self.busy() {
            "检查中…"
        } else if self.has_update() {
            "立即更新"
        } else {
            "检查更新"
        }
    }
    pub fn check_if_due(&mut self, enabled: bool) {
        if enabled && !self.busy() && Instant::now() >= self.next {
            self.check();
        }
    }
    pub fn check(&mut self) {
        if self.busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.status = "正在检查 GitHub 正式版…".into();
        self.detail.clear();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Check(check()));
        });
    }
    pub fn action(&mut self) {
        if self.busy() {
            return;
        }
        if let Some(available) = self.available.clone() {
            let (tx, rx) = mpsc::channel();
            self.status = format!("正在下载 {}，完成后自动重启", available.tag);
            self.pending = Some(rx);
            self.downloading = true;
            self.detail.clear();
            std::thread::spawn(move || {
                let result = stage(available);
                if let Err(mpsc::SendError(Reply::Download(Ok(staged)))) =
                    tx.send(Reply::Download(result))
                {
                    staged.cleanup();
                }
            });
        } else {
            self.check();
        }
    }
    // Called on the existing message/render loop, no additional periodic wake.
    // Only the main thread is allowed to shut down the wallpaper.
    pub fn poll(&mut self) -> Option<bool> {
        let reply = match self.pending.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                if self.downloading {
                    Reply::Download(Err("更新任务意外结束".into()))
                } else {
                    Reply::Check(Err("更新任务意外结束".into()))
                }
            }
        };
        self.pending = None;
        self.downloading = false;
        self.next = Instant::now() + CHECK_PERIOD;
        match reply {
            Reply::Check(Ok(Some(a))) => {
                self.status = format!("发现正式版 {}", a.tag);
                self.available = Some(a);
            }
            Reply::Check(Ok(None)) => {
                self.status = "当前已是最新正式版".into();
                self.available = None;
            }
            Reply::Check(Err(e)) => {
                self.available = None;
                self.status = "无法检查更新 · 查看详情".into();
                self.detail = e;
                self.next = Instant::now() + RETRY_PERIOD;
            }
            Reply::Download(Err(e)) => {
                self.status = "下载或校验失败 · 可重试".into();
                self.detail = e;
                self.next = Instant::now() + RETRY_PERIOD;
            }
            Reply::Download(Ok(staged)) => match launch_helper(&staged) {
                Ok(()) => return Some(true),
                Err(e) => {
                    staged.cleanup();
                    self.status = "无法启动更新 · 原版未变".into();
                    self.detail = e;
                    self.next = Instant::now() + RETRY_PERIOD;
                }
            },
        }
        Some(false)
    }
}

fn stable_version(tag: &str) -> Option<[u64; 3]> {
    let s = tag.strip_prefix('v')?;
    let v: Vec<_> = s.split('.').collect();
    if v.len() != 3 {
        return None;
    }
    let mut out = [0; 3];
    for (i, p) in v.iter().enumerate() {
        if p.is_empty()
            || (p.len() > 1 && p.starts_with('0'))
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        out[i] = p.parse().ok()?;
    }
    Some(out)
}
fn sha_hex(digest: &str) -> Option<String> {
    let value = digest.strip_prefix("sha256:")?;
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}
fn current_update_kind() -> UpdateKind {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("unins000.exe").is_file()
    {
        UpdateKind::Installer
    } else {
        UpdateKind::Portable
    }
}
fn asset_name(tag: &str, kind: UpdateKind) -> Result<String> {
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Err("当前架构不支持自动更新".into());
    }
    if stable_version(tag).is_none() {
        return Err("无效正式版版本号".into());
    }
    Ok(match kind {
        UpdateKind::Installer => format!("{RELEASE_PREFIX}{tag}-windows-x64-setup.exe"),
        UpdateKind::Portable => format!("{RELEASE_PREFIX}{tag}-windows-x64-portable.zip"),
    })
}
fn release_candidate(
    release: Release,
    current: [u64; 3],
    source: Source,
    kind: UpdateKind,
) -> Result<Option<Available>> {
    let Some(version) = stable_version(&release.tag_name) else {
        return Ok(None);
    };
    if release.draft || release.prerelease || version <= current {
        return Ok(None);
    }
    let name = asset_name(&release.tag_name, kind)?;
    let select = |name: &str, min, max| -> Result<Asset> {
        let mut items = release.assets.iter().filter(|a| a.name == name);
        let asset = items.next().ok_or("正式版尚缺更新文件")?;
        if items.next().is_some()
            || asset.id == 0
            || !(min..=max).contains(&asset.size)
            || asset.digest.as_deref().and_then(sha_hex).is_none()
        {
            return Err("正式版文件元数据或 SHA-256 无效".into());
        }
        Ok(asset.clone())
    };
    let asset = select(&name, 4096, MAX_EXE)?;
    let checksum = select(&format!("{name}.sha256"), 64, 4096)?;
    Ok(Some(Available {
        tag: release.tag_name,
        kind,
        asset,
        checksum,
        source,
    }))
}

fn http_get(
    url: &str,
    accept: &str,
    max: usize,
    timeout: Duration,
) -> std::result::Result<Vec<u8>, ureq::Error> {
    use ureq::tls::{TlsConfig, TlsProvider};
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(timeout))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .new_agent();
    agent
        .get(url)
        .header("User-Agent", "Atmosphere-Desktop")
        .header("Accept", accept)
        .call()?
        .body_mut()
        .with_config()
        .limit(max as u64)
        .read_to_vec()
}
pub(crate) fn gh_path() -> Option<PathBuf> {
    // Do not run gh.exe from the wallpaper directory or arbitrary current directory.
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .flat_map(|p| {
            [
                p.join("GitHub CLI").join("gh.exe"),
                p.join("Programs").join("GitHub CLI").join("gh.exe"),
            ]
        })
        .find(|p| p.is_file())
}
fn wait_child(child: &mut Child, timeout: Duration) -> Result<bool> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status.success());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("连接或进程超时".into())
}
pub(crate) fn gh_get(
    gh: &Path,
    endpoint: &str,
    accept: &str,
    max: usize,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let mut child = Command::new(gh)
        .args([
            "api",
            "--hostname",
            "github.com",
            endpoint,
            "-H",
            &format!("Accept: {accept}"),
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
    let reader = std::thread::spawn(move || -> Result<Vec<u8>> {
        let mut data = Vec::new();
        (&mut pipe)
            .take(max as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > max {
            return Err("响应超过允许大小".into());
        }
        Ok(data)
    });
    let ok = wait_child(&mut child, timeout)?;
    let data = reader.join().map_err(|_| "GitHub CLI 读取失败")??;
    if !ok {
        return Err("GitHub CLI 无权限或网络异常；私有版请运行 gh auth login".into());
    }
    Ok(data)
}
fn check() -> Result<Option<Available>> {
    let endpoint = format!("repos/{REPO}/releases/latest");
    let accept = "application/vnd.github+json";
    let public = http_get(
        &format!("https://api.github.com/{endpoint}"),
        accept,
        META_MAX,
        Duration::from_secs(12),
    );
    let (bytes, source) = match public {
        Ok(bytes) => (bytes, Source::Public),
        Err(_) => {
            let gh = gh_path().ok_or("无法读取正式版；私有仓库需安装 GitHub CLI 并登录")?;
            (
                gh_get(&gh, &endpoint, accept, META_MAX, Duration::from_secs(20))?,
                Source::Cli(gh),
            )
        }
    };
    let release: Release = serde_json::from_slice(&bytes).map_err(|_| "GitHub 正式版数据无效")?;
    let current = stable_version(concat!("v", env!("CARGO_PKG_VERSION")))
        .ok_or("不支持当前开发版自动更新")?;
    release_candidate(release, current, source, current_update_kind())
}
pub(crate) fn sha256(data: &[u8]) -> Result<String> {
    let mut provider = std::ptr::null_mut();
    let mut digest = [0u8; 32];
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut provider, BCRYPT_SHA256_ALGORITHM, std::ptr::null(), 0)
            != 0
        {
            return Err("无法初始化 SHA-256".into());
        }
        let rc = BCryptHash(
            provider,
            std::ptr::null(),
            0,
            data.as_ptr(),
            u32::try_from(data.len()).unwrap_or(u32::MAX),
            digest.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(provider, 0);
        if rc != 0 {
            return Err("SHA-256 计算失败".into());
        }
    }
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}
fn verify(bytes: &[u8], asset: &Asset) -> Result<()> {
    if bytes.len() != asset.size
        || Some(sha256(bytes)?) != asset.digest.as_deref().and_then(sha_hex)
    {
        return Err("文件长度或 GitHub SHA-256 不匹配，拒绝执行".into());
    }
    Ok(())
}
fn verify_checksum(data: &[u8], name: &str, digest: &str) -> Result<()> {
    let line = std::str::from_utf8(data)
        .map_err(|_| "校验文件编码无效")?
        .trim();
    let mut parts = line.split_ascii_whitespace();
    if !parts.next().is_some_and(|v| v.eq_ignore_ascii_case(digest))
        || parts.next() != Some(name)
        || parts.next().is_some()
    {
        return Err("独立 SHA-256 校验文件不匹配".into());
    }
    Ok(())
}
fn pe_exe(data: &[u8]) -> bool {
    if !data.starts_with(b"MZ") {
        return false;
    }
    let Some(offset) = data
        .get(60..64)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()) as usize)
    else {
        return false;
    };
    data.get(offset..offset.saturating_add(4)) == Some(b"PE\0\0")
}
fn pe_x64(data: &[u8]) -> bool {
    if !data.starts_with(b"MZ") {
        return false;
    }
    let Some(offset) = data
        .get(60..64)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()) as usize)
    else {
        return false;
    };
    data.get(offset..offset.saturating_add(6)) == Some(b"PE\0\0\x64\x86")
}
fn extract_portable_exe(zip_bytes: &[u8], stage_dir: &Path) -> Result<Vec<u8>> {
    let zip_path = stage_dir.join("portable.zip");
    let extract_dir = stage_dir.join("extract");
    write_new(&zip_path, zip_bytes)?;
    fs::create_dir(&extract_dir).map_err(|e| e.to_string())?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
        .join("tar.exe");
    let mut child = Command::new(&tar)
        .arg("-xf")
        .arg(&zip_path)
        .arg("-C")
        .arg(&extract_dir)
        .arg("Atmosphere.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法解压便携版更新包：{e}"))?;
    let ok = wait_child(&mut child, Duration::from_secs(30))?;
    let exe_path = extract_dir.join("Atmosphere.exe");
    let result = if ok && exe_path.is_file() {
        read_exe(&exe_path)
    } else {
        Err("便携版更新包中未找到 Atmosphere.exe".into())
    };
    let _ = fs::remove_file(&exe_path);
    let _ = fs::remove_dir(&extract_dir);
    let _ = fs::remove_file(&zip_path);
    result
}
fn fetch_asset(a: &Available, asset: &Asset) -> Result<Vec<u8>> {
    let max = asset.size;
    let data = match &a.source {
        Source::Public => http_get(
            &format!(
                "https://github.com/{REPO}/releases/download/{}/{}",
                a.tag, asset.name
            ),
            "application/octet-stream",
            max,
            Duration::from_secs(180),
        )
        .map_err(|_| "GitHub 下载失败或超时".to_string())?,
        Source::Cli(gh) => gh_get(
            gh,
            &format!("repos/{REPO}/releases/assets/{}", asset.id),
            "application/octet-stream",
            max,
            Duration::from_secs(180),
        )?,
    };
    verify(&data, asset)?;
    Ok(data)
}
fn create_stage(target: &Path) -> Result<PathBuf> {
    let parent = target.parent().ok_or("无法定位 EXE 目录")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "时钟无效")?
        .as_nanos();
    let dir = parent.join(format!("{STAGE_PREFIX}{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).map_err(|e| format!("EXE 所在目录无法写入，请移动到个人可写目录：{e}"))?;
    Ok(dir)
}
fn write_new(file: &Path, data: &[u8]) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
        .map_err(|e| e.to_string())?;
    f.write_all(data)
        .and_then(|()| f.sync_all())
        .map_err(|e| e.to_string())
}
fn stage(a: Available) -> Result<Staged> {
    let target = std::env::current_exe().map_err(|e| e.to_string())?;
    let checksum = fetch_asset(&a, &a.checksum)?;
    let digest = a
        .asset
        .digest
        .as_deref()
        .and_then(sha_hex)
        .ok_or("缺少 SHA-256")?;
    verify_checksum(&checksum, &a.asset.name, &digest)?;
    let data = fetch_asset(&a, &a.asset)?;

    match a.kind {
        UpdateKind::Installer => {
            if !pe_exe(&data) {
                return Err("发布文件不是有效的 Windows 安装程序".into());
            }
            let install_dir = target
                .parent()
                .ok_or("无法定位安装目录")?
                .to_path_buf();
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "时钟无效")?
                .as_nanos();
            let setup = std::env::temp_dir().join(format!(
                "Atmosphere-setup-{}-{stamp}.exe",
                std::process::id()
            ));
            write_new(&setup, &data)?;
            Ok(Staged::Installer { setup, install_dir })
        }
        UpdateKind::Portable => {
            let dir = create_stage(&target)?;
            let result = (|| {
                let exe_data = extract_portable_exe(&data, &dir)?;
                if !pe_x64(&exe_data) {
                    return Err("更新包中的程序不是 Windows x64 EXE".into());
                }
                let exe_digest = sha256(&exe_data)?;
                let exe_size = exe_data.len();
                write_new(&dir.join("new.exe"), &exe_data)?;
                fs::copy(&target, dir.join("helper.exe")).map_err(|e| e.to_string())?;
                Ok(Staged::Portable {
                    dir: dir.clone(),
                    target,
                    tag: a.tag,
                    digest: exe_digest,
                    size: exe_size,
                })
            })();
            if result.is_err() {
                clean(&dir);
            }
            result
        }
    }
}
fn launch_helper(s: &Staged) -> Result<()> {
    match s {
        Staged::Portable {
            dir,
            target,
            tag,
            digest,
            size,
        } => {
            Command::new(dir.join("helper.exe"))
                .arg("--apply-update")
                .arg(target)
                .arg(std::process::id().to_string())
                .arg(tag)
                .arg(digest)
                .arg(size.to_string())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("更新程序无法启动：{e}"))?;
        }
        Staged::Installer { setup, install_dir } => {
            Command::new(setup)
                .arg("/VERYSILENT")
                .arg("/SUPPRESSMSGBOXES")
                .arg("/NORESTART")
                .arg("/CLOSEAPPLICATIONS")
                .arg("/SP-")
                .arg(format!("/DIR={}", install_dir.display()))
                .spawn()
                .map_err(|e| format!("安装程序无法启动：{e}"))?;
        }
    }
    Ok(())
}
fn path_w(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn replace(from: &Path, to: &Path) -> Result<()> {
    unsafe {
        if MoveFileExW(
            path_w(from).as_ptr(),
            path_w(to).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}
fn wait_pid(pid: u32, millis: u32) -> Result<()> {
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            if windows_sys::Win32::Foundation::GetLastError() == ERROR_INVALID_PARAMETER {
                return Ok(());
            }
            return Err("无法等待旧进程退出".into());
        }
        let status = WaitForSingleObject(handle, millis);
        CloseHandle(handle);
        if status != WAIT_OBJECT_0 {
            return Err("等待旧进程退出超时".into());
        }
    }
    Ok(())
}
fn stage_valid(dir: &Path, target: &Path) -> bool {
    dir.parent() == target.parent()
        && dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.strip_prefix(STAGE_PREFIX).is_some_and(|tail| {
                tail.contains('-') && tail.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            })
        })
        && fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.is_symlink())
}
fn clean(dir: &Path) {
    // Only remove our known files, not a recursively discovered tree.
    for f in ["new.exe", "helper.exe", "backup.exe", "ready", "done"] {
        let _ = fs::remove_file(dir.join(f));
    }
    let _ = fs::remove_dir(dir);
}
fn read_exe(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX_EXE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_EXE {
        return Err("EXE 超过大小限制".into());
    }
    Ok(bytes)
}
fn version_probe(path: &Path, expected: &str) -> Result<()> {
    let mut child = Command::new(path)
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if !wait_child(&mut child, Duration::from_secs(8))? {
        return Err("新版本无法启动".into());
    }
    let mut output = String::new();
    child
        .stdout
        .take()
        .ok_or("无版本输出")?
        .take(4096)
        .read_to_string(&mut output)
        .map_err(|e| e.to_string())?;
    if output.trim() != format!("Atmosphere Desktop {}", expected.trim_start_matches('v')) {
        return Err("EXE 内部版本号与正式版标签不一致".into());
    }
    Ok(())
}
fn restart(target: &Path) -> Result<()> {
    Command::new(target)
        .spawn()
        .map_err(|e| format!("重新启动原版失败：{e}"))?;
    Ok(())
}
pub fn apply_update(args: &[std::ffi::OsString]) -> Result<()> {
    if args.len() != 5 {
        return Err("更新参数无效".into());
    }
    let target = PathBuf::from(&args[0]);
    let pid = args[1]
        .to_str()
        .and_then(|x| x.parse::<u32>().ok())
        .filter(|p| *p > 0)
        .ok_or("旧进程 ID 无效")?;
    let tag = args[2].to_str().ok_or("更新标签无效")?;
    let digest = args[3]
        .to_str()
        .and_then(|v| sha_hex(&format!("sha256:{v}")))
        .ok_or("更新校验值无效")?;
    let size = args[4]
        .to_str()
        .and_then(|x| x.parse::<usize>().ok())
        .filter(|n| (4096..=MAX_EXE).contains(n))
        .ok_or("更新大小无效")?;
    let helper = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = helper.parent().ok_or("更新目录无效")?;
    if helper.file_name().and_then(|n| n.to_str()) != Some("helper.exe")
        || !stage_valid(dir, &target)
    {
        return Err("更新目录与原程序位置不匹配".into());
    }
    let current = stable_version(concat!("v", env!("CARGO_PKG_VERSION"))).ok_or("当前版本无效")?;
    if stable_version(tag).is_none_or(|v| v <= current) {
        return Err("拒绝降级或非正式版".into());
    }
    wait_pid(pid, 30_000)?;
    let old = match read_exe(&target).and_then(|bytes| {
        if sha256(&bytes)? != sha256(&read_exe(&helper)?)? {
            return Err("原 EXE 已变化，拒绝替换".into());
        }
        Ok(bytes)
    }) {
        Ok(bytes) => bytes,
        Err(e) => {
            return Err(e);
        }
    };
    let new = dir.join("new.exe");
    let backup = dir.join("backup.exe");
    let validate = || {
        let bytes = read_exe(&new)?;
        if bytes.len() != size || sha256(&bytes)? != digest || !pe_x64(&bytes) {
            return Err("临时更新文件校验失败".into());
        }
        version_probe(&new, tag)?;
        // Recheck immediately after running the already verified version probe.
        if sha256(&read_exe(&new)?)? != digest {
            return Err("临时文件发生变化".into());
        }
        write_new(&backup, &old)?;
        replace(&new, &target)
    };
    if let Err(e) = validate() {
        restart(&target)?;
        let _ = fs::remove_file(&new);
        let _ = fs::remove_file(&backup);
        return Err(format!("更新未应用，已恢复旧版：{e}"));
    }
    let mut child = Command::new(&target)
        .arg("--update-restarted")
        .arg(dir)
        .arg(std::process::id().to_string())
        .spawn();
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut ready = false;
    if let Ok(process) = &mut child {
        while Instant::now() < deadline {
            if process.try_wait().map_or(true, |s| s.is_some()) {
                break;
            }
            if dir.join("ready").is_file() {
                // Startup has initialized settings, scene textures, and rendered a complete first frame.
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !ready {
            let _ = process.kill();
            let _ = process.wait();
        }
    }
    if ready {
        // The restarted process will clean the helper after this process really exits.
        // Keep the backup until the restarted process observes this completed transaction.
        write_new(&dir.join("done"), b"ok")?;
        return Ok(());
    }
    replace(&backup, &target)
        .map_err(|e| format!("更新回滚失败，请保留旧版备份 {}：{e}", backup.display()))?;
    restart(&target)?;
    Err("新版未完成首帧，已回滚并重启旧版".into())
}
pub fn restarted(args: &[std::ffi::OsString]) -> Result<(PathBuf, u32)> {
    if args.len() != 2 {
        return Err("重启参数无效".into());
    }
    let dir = PathBuf::from(&args[0]);
    let target = std::env::current_exe().map_err(|e| e.to_string())?;
    let pid = args[1]
        .to_str()
        .and_then(|x| x.parse::<u32>().ok())
        .filter(|p| *p > 0)
        .ok_or("更新进程无效")?;
    if !stage_valid(&dir, &target) || !dir.join("backup.exe").is_file() {
        return Err("重启目录无效".into());
    }
    Ok((dir, pid))
}
pub fn startup_ready(dir: PathBuf, pid: u32) -> Result<()> {
    write_new(&dir.join("ready"), b"ready")?;
    std::thread::spawn(move || {
        if wait_pid(pid, 30_000).is_ok() && dir.join("done").is_file() {
            clean(&dir);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(tag: &str, draft: bool, prerelease: bool) -> Release {
        let setup = format!("{RELEASE_PREFIX}{tag}-windows-x64-setup.exe");
        let portable = format!("{RELEASE_PREFIX}{tag}-windows-x64-portable.zip");
        Release {
            tag_name: tag.into(),
            draft,
            prerelease,
            assets: vec![
                Asset {
                    id: 1,
                    name: setup.clone(),
                    size: 5000,
                    digest: Some(format!("sha256:{}", "ab".repeat(32))),
                },
                Asset {
                    id: 2,
                    name: format!("{setup}.sha256"),
                    size: 100,
                    digest: Some(format!("sha256:{}", "cd".repeat(32))),
                },
                Asset {
                    id: 3,
                    name: portable.clone(),
                    size: 5000,
                    digest: Some(format!("sha256:{}", "ef".repeat(32))),
                },
                Asset {
                    id: 4,
                    name: format!("{portable}.sha256"),
                    size: 100,
                    digest: Some(format!("sha256:{}", "12".repeat(32))),
                },
            ],
        }
    }
    #[test]
    #[ignore = "Requires access to the actual GitHub release; read-only"]
    fn live_release_transport() {
        let gh = gh_path().expect("GitHub CLI install");
        let bytes = gh_get(
            &gh,
            &format!("repos/{REPO}/releases/latest"),
            "application/vnd.github+json",
            META_MAX,
            Duration::from_secs(20),
        )
        .unwrap();
        let release: Release = serde_json::from_slice(&bytes).unwrap();
        let a = release_candidate(release, [0, 0, 0], Source::Cli(gh), UpdateKind::Installer)
            .unwrap()
            .expect("published release");
        let checksum = fetch_asset(&a, &a.checksum).unwrap();
        let digest = a.asset.digest.as_deref().and_then(sha_hex).unwrap();
        verify_checksum(&checksum, &a.asset.name, &digest).unwrap();
        let exe = fetch_asset(&a, &a.asset).unwrap();
        assert!(pe_exe(&exe));
        eprintln!("official {} bytes={} sha256={digest}", a.tag, exe.len());
    }
    #[test]
    fn stable_only_and_numeric_order() {
        assert_eq!(stable_version("v1.10.0"), Some([1, 10, 0]));
        for s in [
            "v1.01.0",
            "1.0.0",
            "v1.2.3-verify",
            "v1.2.3+foo",
            "v1.0",
            "v1.+2.3",
            "v1.2.3/x",
        ] {
            assert!(stable_version(s).is_none());
        }
        for r in [
            sample("v1.10.0", true, false),
            sample("v1.10.0", false, true),
            sample("v1.9.0", false, false),
            sample("v1.10.0-rc.1", false, false),
        ] {
            assert!(
                release_candidate(r, [1, 9, 0], Source::Public, UpdateKind::Installer)
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            release_candidate(
                sample("v1.10.0", false, false),
                [1, 9, 0],
                Source::Public,
                UpdateKind::Installer,
            )
            .unwrap()
            .is_some_and(|a| a.asset.name.ends_with("-setup.exe"))
        );
        assert!(
            release_candidate(
                sample("v1.10.0", false, false),
                [1, 9, 0],
                Source::Public,
                UpdateKind::Portable,
            )
            .unwrap()
            .is_some_and(|a| a.asset.name.ends_with("-portable.zip"))
        );
        let mut bad = sample("v2.0.0", false, false);
        bad.assets[0].digest = None;
        assert!(
            release_candidate(bad, [1, 9, 0], Source::Public, UpdateKind::Installer).is_err()
        );
    }
    #[test]
    fn sha_and_checksum_reject_tampering() {
        let data = b"abc";
        let d = sha256(data).unwrap();
        assert_eq!(
            d,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let asset = Asset {
            id: 1,
            name: "a.exe".into(),
            size: 3,
            digest: Some(format!("sha256:{d}")),
        };
        assert!(verify(data, &asset).is_ok());
        assert!(verify(b"abd", &asset).is_err());
        assert!(verify(b"ab", &asset).is_err());
        assert!(
            verify_checksum(
                format!("{}  a.exe\r\n", d.to_uppercase()).as_bytes(),
                "a.exe",
                &d
            )
            .is_ok()
        );
        assert!(verify_checksum(format!("{d}  b.exe").as_bytes(), "a.exe", &d).is_err());
        assert!(!pe_x64(b"MZ"));
        assert!(!pe_x64(b"<html>"));
    }
    #[test]
    fn update_path_unicode_and_replace() {
        let root = std::env::temp_dir().join(format!("Atmosphere-校验-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let target = root.join("桌面 壁纸.exe");
        write_new(&target, b"old").unwrap();
        let dir = create_stage(&target).unwrap();
        assert!(stage_valid(&dir, &target));
        assert!(!stage_valid(&dir, &root.join("other").join("a.exe")));
        let new = dir.join("new.exe");
        let backup = dir.join("backup.exe");
        write_new(&new, b"new").unwrap();
        write_new(&backup, b"old").unwrap();
        replace(&new, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        replace(&backup, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"old");
        clean(&dir);
        fs::remove_dir_all(root).unwrap();
    }
}
