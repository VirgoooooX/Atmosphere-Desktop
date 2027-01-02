use crate::weather::*;
use chrono::{Datelike, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};
#[cfg(test)]
pub const NAMES: [&str; 14] = [
    "晴朗",
    "少云",
    "多云",
    "阴天",
    "浓雾",
    "小雨",
    "中雨",
    "大雨",
    "雷雨",
    "小雪",
    "中雪",
    "大雪",
    "暴雪",
    "雨夹雪",
];
pub const PICKS: [&str; 20] = [
    "春日晨露",
    "春日暖阳",
    "春雨绵绵",
    "春风花落",
    "春夜月色",
    "盛夏晴空",
    "夏日多云",
    "盛夏雷雨",
    "雨后彩虹",
    "夏夜流萤",
    "深秋薄霜",
    "金秋夕照",
    "秋雨萧瑟",
    "秋风落叶",
    "中秋满月",
    "冬晨日出",
    "冬日飘雪",
    "冬日寒雾",
    "晨光融霜",
    "冬夜静谧",
];
pub const MODES: [&str; 4] = ["实时同步", "四季流转", "固定场景", "完全随机"];
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassDropsOverride {
    #[default]
    Auto,
    Mask,
    Fullscreen,
    Off,
}

pub fn effective_glass_drops(
    override_mode: GlassDropsOverride,
    declared: crate::pack::GlassDropsMode,
    has_mask: bool,
) -> crate::pack::GlassDropsMode {
    let chosen = match override_mode {
        GlassDropsOverride::Auto => declared,
        GlassDropsOverride::Mask => crate::pack::GlassDropsMode::Mask,
        GlassDropsOverride::Fullscreen => crate::pack::GlassDropsMode::Fullscreen,
        GlassDropsOverride::Off => crate::pack::GlassDropsMode::Off,
    };
    if chosen == crate::pack::GlassDropsMode::Mask && !has_mask {
        crate::pack::GlassDropsMode::Fullscreen
    } else {
        chosen
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Scene {
    pub mode: u8,
    pub pick: u8,
    pub season: u8,
    pub kind: u8,
    pub hour: Option<f32>,
    // An explicit 22:00 is different from a preset whose stored hour is 22:00.
    pub absolute_hour: bool,
    pub weather_override: bool,
    pub phase: Option<f32>,
    pub date: Option<NaiveDate>,
    pub day: u32,
    pub package: String,
    /// Explicit ice rendering for fixed winter mode, only on supported scenes.
    /// Live freezing uses real temperature state, not this preset field.
    pub frozen_water: bool,
    /// Custom wallpaper option: skip procedural ambient day/weather grading.
    /// Actual image encoding/exposure/resizing still depends on the package.
    pub custom_no_tint: bool,
    /// Single-image custom wallpaper option: allow procedural sky/celestial effects
    /// (clouds, moon, stars, rainbow, twilight glow) over the upper frame.
    pub custom_sky: bool,
    /// User override for rain glass droplets (Auto follows scene declaration).
    pub glass_drops: GlassDropsOverride,
}
impl Scene {
    pub fn solar_pick(&self) -> u8 {
        if self.pick > 0
            && self.pick <= 20
            && self.day == 0
            && !self.absolute_hour
            && self.hour == Self::preset(self.pick as usize - 1).hour
        {
            self.pick
        } else {
            0
        }
    }
    pub fn modified(&self) -> bool {
        if !(1..=20).contains(&self.pick) {
            return false;
        }
        let mut source = Self::preset(self.pick as usize - 1);
        source.package.clone_from(&self.package);
        source.custom_no_tint = self.custom_no_tint;
        source.custom_sky = self.custom_sky;
        source.glass_drops = self.glass_drops;
        *self != source
    }
    pub fn preset(i: usize) -> Self {
        let (k, h) = [
            (0, 6.),
            (0, 11.),
            (5, 13.),
            (0, 15.),
            (0, 22.),
            (0, 12.),
            (2, 14.),
            (8, 15.),
            (0, 16.),
            (0, 21.),
            (0, 7.),
            (0, 17.),
            (6, 13.),
            (0, 12.), // Autumn wind: bright clear daylight; falling leaves remain.
            (0, 21.),
            (0, 12.),  // Keep the saved hour marker. solar_pick resolves it to sunrise.
            (12, 12.), // Winter snowfall: real blizzard. Snow depth stays independent.
            (4, 10.),
            (0, 8.),
            (0, 22.),
        ][i];
        Self {
            mode: 2,
            pick: i as u8 + 1,
            season: [2, 1, 3, 4][i / 5],
            kind: k + 1,
            hour: Some(h),
            phase: Some(match i {
                4 => 0.25,
                9 => 0.125,
                19 => 0.625,
                _ => 0.5,
            }),
            ..Self::default()
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperPreferences {
    pub no_tint: bool,
    pub sky: bool,
    pub glass_drops: GlassDropsOverride,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    #[serde(default = "legacy_complete")]
    pub onboarding_complete: bool,
    pub mountain_pending: bool,
    pub system_preferences: BTreeMap<String, WallpaperPreferences>,
    #[serde(skip)]
    pub read_error: bool,
    #[serde(skip)]
    pub rollback_pending: bool,
    #[serde(skip)]
    pub needs_save: bool,
    pub always: bool,
    pub independent: bool,
    pub common: Scene,
    pub screens: BTreeMap<String, Scene>,
    pub favorites: Vec<Scene>,
    /// Ownership is local provenance, never inferred from a package's claimed author.
    pub workshop_owned: BTreeSet<String>,
    pub workshop_preferences: BTreeMap<String, WallpaperPreferences>,
    pub city: Option<City>,
    pub cache: Option<Forecast>,
    /// Old configurations migrate to follow-scene; city remains their
    /// fallback for packages with no declared geographic location.
    pub weather_manual: bool,
    pub weather_caches: BTreeMap<String, Forecast>,
    pub freeze_states: BTreeMap<String, crate::freeze::State>,
    pub fps: u32,
    pub scale: u32,
    pub battery_full: bool,
    pub disable_accent_sync: bool,
    pub disable_icon_weather: bool,
    pub disable_taskbar_weather: bool,
    pub disable_update_check: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowState>,
}
fn legacy_complete() -> bool {
    true
}
pub fn path(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Atmosphere")
        .join(file)
}
fn appdata_scenes_dir() -> PathBuf {
    path("scenes")
}
#[cfg(not(test))]
fn dir_writable(dir: &std::path::Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}
pub fn scenes_dir() -> PathBuf {
    #[cfg(test)]
    {
        appdata_scenes_dir()
    }
    #[cfg(not(test))]
    {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            if let Ok(exe) = std::env::current_exe()
                && let Some(parent) = exe.parent()
            {
                let local = parent.join("scenes");
                if dir_writable(&local) {
                    return local;
                }
            }
            appdata_scenes_dir()
        })
        .clone()
    }
}
pub fn scene_path(id: &str) -> PathBuf {
    scenes_dir().join(format!("{id}.atmos"))
}
pub fn legacy_scene_path(id: &str) -> PathBuf {
    path(&format!("scene-{id}.atmos"))
}
pub fn read_manifest_header(file_path: &std::path::Path) -> Option<crate::pack::Manifest> {
    use std::io::Read;
    let mut file = fs::File::open(file_path).ok()?;
    let n = (file.metadata().ok()?.len().min(4096)) as usize;
    if n < 6 {
        return None;
    }
    let mut header = vec![0u8; n];
    file.read_exact(&mut header).ok()?;
    let line = header.get(4..n)?.split(|&b| b == 10).next()?;
    if !line.starts_with(b"{") {
        return None;
    }
    serde_json::from_slice(line).ok()
}
pub fn find_scene_file(id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let primary_dir = scenes_dir();
    let appdata_dir = appdata_scenes_dir();
    let dirs: Vec<&std::path::Path> = if primary_dir == appdata_dir {
        vec![primary_dir.as_path()]
    } else {
        vec![primary_dir.as_path(), appdata_dir.as_path()]
    };
    for dir in &dirs {
        let exact = dir.join(format!("{id}.atmos"));
        if exact.is_file() {
            return Some(exact);
        }
    }
    for dir in &dirs {
        if let Ok(files) = fs::read_dir(dir) {
            for file in files.flatten() {
                let p = file.path();
                if p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("atmos"))
                    && p.is_file()
                    && let Some(m) = read_manifest_header(&p)
                    && m.id.eq_ignore_ascii_case(id)
                {
                    return Some(p);
                }
            }
        }
    }
    let legacy = legacy_scene_path(id);
    if legacy.is_file() {
        return Some(legacy);
    }
    None
}
pub fn read_package(name: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(name).map_err(|e| e.to_string())?;
    use std::io::Read;
    let mut data = vec![];
    file.take((128 << 20) + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(data)
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 48 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == 45)
}

fn package_entry(id: &str) -> Result<(crate::pack::Manifest, Vec<u8>), String> {
    if !valid_id(id) {
        return Err("场景 ID 无效".into());
    }
    let file_path = find_scene_file(id).ok_or_else(|| "未找到本地场景文件".to_string())?;
    let data = read_package(&file_path.to_string_lossy())?;
    let m = crate::pack::parse(&data)?.0;
    if !m.id.eq_ignore_ascii_case(id) {
        return Err("场景文件与 ID 不匹配".into());
    }
    Ok((m, data))
}

pub fn package(id: &str) -> Result<std::borrow::Cow<'static, [u8]>, String> {
    use std::borrow::Cow;
    package_entry(id).map(|(_, data)| Cow::Owned(data))
}

pub fn validate_import(m: &crate::pack::Manifest) -> Result<(), String> {
    if let Some(file) = find_scene_file(&m.id)
        && let Some(current) = read_manifest_header(&file)
        && current.id.eq_ignore_ascii_case(&m.id)
        && current.version > m.version
    {
        return Err("本地已有较高版本，已保留原场景".into());
    }
    Ok(())
}

pub type CatalogFiles = Vec<(String, u64, Option<std::time::SystemTime>)>;

pub fn catalog_files() -> Result<CatalogFiles, String> {
    let mut by_id: BTreeMap<String, (String, u64, Option<std::time::SystemTime>)> = BTreeMap::new();
    // 1. Legacy %LOCALAPPDATA%\Atmosphere\scene-<id>.atmos
    match fs::read_dir(path("")) {
        Ok(files) => {
            for file in files.flatten() {
                let name = file.file_name();
                let Some(id) = name
                    .to_str()
                    .and_then(|s| s.strip_prefix("scene-"))
                    .and_then(|s| s.strip_suffix(".atmos"))
                    .filter(|s| valid_id(s))
                else {
                    continue;
                };
                if let Ok(meta) = file.metadata()
                    && meta.is_file()
                {
                    by_id.insert(
                        id.to_ascii_lowercase(),
                        (id.to_owned(), meta.len(), meta.modified().ok()),
                    );
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    // 2. Fallback %LOCALAPPDATA%\Atmosphere\scenes\*.atmos (if distinct from install dir)
    // 3. Primary <install-dir>\scenes\*.atmos (takes highest precedence)
    let primary_dir = scenes_dir();
    let appdata_dir = appdata_scenes_dir();
    let mut scan_dirs = Vec::new();
    if primary_dir != appdata_dir {
        scan_dirs.push(appdata_dir);
    }
    scan_dirs.push(primary_dir);
    for dir in scan_dirs {
        match fs::read_dir(&dir) {
            Ok(files) => {
                for file in files.flatten() {
                    let p = file.path();
                    if !p
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("atmos"))
                    {
                        continue;
                    }
                    let Ok(meta) = file.metadata() else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    let id = read_manifest_header(&p)
                        .map(|m| m.id)
                        .filter(|s| valid_id(s))
                        .or_else(|| {
                            p.file_stem()
                                .and_then(|s| s.to_str())
                                .map(|s| s.strip_prefix("scene-").unwrap_or(s).to_owned())
                                .filter(|s| valid_id(s))
                        });
                    let Some(id) = id else { continue };
                    by_id.insert(
                        id.to_ascii_lowercase(),
                        (id, meta.len(), meta.modified().ok()),
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut entries: CatalogFiles = by_id.into_values().collect();
    entries.sort();
    Ok(entries)
}

fn external_label(id: &str) -> String {
    find_scene_file(id)
        .and_then(|p| read_manifest_header(&p))
        .filter(|m| m.id.eq_ignore_ascii_case(id) && !m.name.trim().is_empty() && m.version > 0)
        .map(|m| format!("{} · v{} ({id})", m.name.replace('&', "&&"), m.version))
        .unwrap_or_else(|| format!("{id} · 无法读取"))
}

pub fn catalog(files: &CatalogFiles) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(id, ..)| (id.clone(), external_label(id)))
        .collect()
}
pub fn removable() -> Result<Vec<(String, String)>, String> {
    Ok(catalog(&catalog_files()?))
}

#[cfg(test)]
pub fn installed() -> Result<Vec<(String, String)>, String> {
    Ok(catalog_files()?
        .into_iter()
        .map(|(id, ..)| (id.clone(), external_label(&id)))
        .collect())
}

#[cfg(test)]
fn available() -> Result<Vec<(String, String)>, String> {
    Ok(catalog(&catalog_files()?))
}

pub(crate) fn save_to_path(target: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::*;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension(format!(
        "{}.tmp",
        target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("part")
    ));
    fs::write(&tmp, data)?;
    unsafe {
        if MoveFileExW(
            crate::w(&tmp.to_string_lossy()).as_ptr(),
            crate::w(&target.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        ) == 0
        {
            let error = std::io::Error::last_os_error();
            let _ = fs::remove_file(tmp);
            return Err(error);
        }
    }
    Ok(())
}
pub fn save(file: &str, data: &[u8]) -> std::io::Result<()> {
    save_to_path(&path(file), data)
}
pub fn save_scene(id: &str, data: &[u8]) -> std::io::Result<()> {
    if !valid_id(id) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    save_to_path(&scene_path(id), data)?;
    let legacy = legacy_scene_path(id);
    if legacy.is_file() {
        let _ = fs::remove_file(legacy);
    }
    Ok(())
}
pub fn remove_scene(id: &str) -> std::io::Result<()> {
    if !valid_id(id) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut removed = false;
    let mut last_err = None;
    let primary_dir = scenes_dir();
    let appdata_dir = appdata_scenes_dir();
    let mut dirs = vec![primary_dir.clone()];
    if appdata_dir != primary_dir {
        dirs.push(appdata_dir);
    }
    for dir in &dirs {
        let exact = dir.join(format!("{id}.atmos"));
        if exact.is_file() {
            match fs::remove_file(&exact) {
                Ok(()) => removed = true,
                Err(e) => last_err = Some(e),
            }
        }
        if let Ok(files) = fs::read_dir(dir) {
            for file in files.flatten() {
                let p = file.path();
                if p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("atmos"))
                    && p.is_file()
                    && read_manifest_header(&p).is_some_and(|m| m.id.eq_ignore_ascii_case(id))
                {
                    match fs::remove_file(&p) {
                        Ok(()) => removed = true,
                        Err(e) => last_err = Some(e),
                    }
                }
            }
        }
    }
    let legacy = legacy_scene_path(id);
    if legacy.is_file() {
        match fs::remove_file(&legacy) {
            Ok(()) => removed = true,
            Err(e) => last_err = Some(e),
        }
    }
    if removed {
        Ok(())
    } else if let Some(e) = last_err {
        Err(e)
    } else {
        Ok(())
    }
}
// Recover exactly one interrupted local workshop apply. Old packages are
// backed up before any replace; settings and package each use existing atomic
// save. No journal paths come from the package or the WebView.
#[derive(serde::Serialize, serde::Deserialize)]
struct WorkshopTransaction {
    id: String,
    old: Option<(usize, u32)>,
    new: (usize, u32),
    settings_before: Option<(usize, u32)>,
    settings_after: (usize, u32),
}

fn workshop_revision(bytes: &[u8]) -> (usize, u32) {
    (bytes.len(), crc32fast::hash(bytes))
}

fn workshop_file_revision(p: &std::path::Path) -> Option<(usize, u32)> {
    fs::read(p).ok().map(|data| workshop_revision(&data))
}

fn clear_workshop_transaction() -> Result<(), String> {
    // Journal is removed first only after commit or a verified rollback.
    // An orphan backup is harmless and never appears in the catalog.
    fs::remove_file(path("workshop-transaction.json")).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(path("workshop-rollback.atmos.tmp"));
    Ok(())
}

fn recover_workshop_transaction() -> Result<(), String> {
    let journal = path("workshop-transaction.json");
    if !journal.is_file() {
        return Ok(());
    }
    let tx: WorkshopTransaction =
        serde_json::from_slice(&fs::read(&journal).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if !valid_id(&tx.id) {
        return Err("工坊事务 ID 无效".into());
    }
    let settings = workshop_file_revision(&path("settings.json"));
    let installed = find_scene_file(&tx.id).and_then(|p| workshop_file_revision(&p));
    if installed == Some(tx.new) && settings == Some(tx.settings_after) {
        return clear_workshop_transaction();
    }
    if settings != tx.settings_before {
        return Err("设置或作品在事务中被外部修改；保留备份，未覆盖".into());
    }
    rollback_workshop_transaction(&tx, installed)
}

fn rollback_workshop_transaction(
    tx: &WorkshopTransaction,
    installed: Option<(usize, u32)>,
) -> Result<(), String> {
    if installed == tx.old {
        return clear_workshop_transaction();
    }
    if installed != Some(tx.new) {
        return Err("作品事务状态不一致；保留备份，未覆盖".into());
    }
    if let Some(old) = tx.old {
        let bytes = fs::read(path("workshop-rollback.atmos.tmp")).map_err(|e| e.to_string())?;
        if workshop_revision(&bytes) != old || crate::pack::parse(&bytes)?.0.id != tx.id {
            return Err("作品恢复备份无效".into());
        }
        save_scene(&tx.id, &bytes).map_err(|e| e.to_string())?;
    } else {
        // A newly created package did not commit settings. Remove only that
        // exact transaction revision; never select unrelated files.
        remove_scene(&tx.id).map_err(|e| e.to_string())?;
    }
    clear_workshop_transaction()
}

pub fn commit_workshop_package(
    id: &str,
    data: &[u8],
    next: &Config,
    expected: Option<(usize, u32)>,
) -> Result<(), String> {
    if !valid_id(id) || crate::pack::parse(data)?.0.id != id {
        return Err("工坊作品 ID 无效".into());
    }
    recover_workshop_transaction()?;
    let old = if let Some(p) = find_scene_file(id) {
        let bytes = read_package(&p.to_string_lossy())?;
        let revision = workshop_revision(&bytes);
        if Some(revision) != expected || crate::pack::parse(&bytes)?.0.id != id {
            return Err("作品已发生变化，请重新编辑或另存".into());
        }
        save("workshop-rollback.atmos.tmp", &bytes).map_err(|e| e.to_string())?;
        Some(revision)
    } else if expected.is_some() {
        return Err("原作品已移除，请另存".into());
    } else {
        None
    };
    let settings_before = workshop_file_revision(&path("settings.json"));
    let settings_after = workshop_revision(&serde_json::to_vec(next).map_err(|e| e.to_string())?);
    let tx = WorkshopTransaction {
        id: id.to_owned(),
        old,
        new: workshop_revision(data),
        settings_before,
        settings_after,
    };
    save(
        "workshop-transaction.json",
        &serde_json::to_vec(&tx).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if let Err(e) = save_scene(id, data) {
        recover_workshop_transaction().map_err(|r| format!("保存失败：{e}；回滚失败：{r}"))?;
        return Err(format!("作品保存失败：{e}"));
    }
    if let Err(e) = next.store() {
        let installed = find_scene_file(id).and_then(|p| workshop_file_revision(&p));
        rollback_workshop_transaction(&tx, installed)
            .map_err(|r| format!("保存设置失败：{e}；回滚失败：{r}"))?;
        return Err(format!("保存设置失败：{e}"));
    }
    // Both writes succeeded. If cleanup fails, startup recognizes the exact
    // committed package and settings identity and finishes cleanup.
    if let Err(e) = clear_workshop_transaction() {
        eprintln!("清理工坊事务：{e}");
    }
    Ok(())
}

impl Config {
    pub fn owns_workshop(&self, id: &str) -> bool {
        self.workshop_owned
            .iter()
            .any(|key| key.eq_ignore_ascii_case(id))
    }

    pub fn workshop_effects(&self, id: &str) -> Option<WallpaperPreferences> {
        self.workshop_preferences
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(id))
            .map(|(_, prefs)| *prefs)
    }

    pub fn remember_workshop_effects(&mut self, scene: &Scene) {
        if !self.owns_workshop(&scene.package) {
            return;
        }
        self.workshop_preferences
            .retain(|id, _| !id.eq_ignore_ascii_case(&scene.package));
        self.workshop_preferences.insert(
            scene.package.clone(),
            WallpaperPreferences {
                no_tint: scene.custom_no_tint,
                sky: scene.custom_sky,
                glass_drops: scene.glass_drops,
            },
        );
    }

    pub fn store(&self) -> Result<(), String> {
        if self.read_error {
            return Err("配置读取失败，已保护原文件".into());
        }
        if self.rollback_pending {
            return Err("正在确认升级，请稍后重试".into());
        }
        let data = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        save("settings.json", &data).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(path("legacy-mountain"));
        Ok(())
    }

    pub fn forget_package(&mut self, id: &str) {
        self.workshop_owned
            .retain(|owned| !owned.eq_ignore_ascii_case(id));
        self.workshop_preferences
            .retain(|owned, _| !owned.eq_ignore_ascii_case(id));
        if id.eq_ignore_ascii_case("mountain") {
            self.mountain_pending = false
        }
        for (key, scene) in std::iter::once(("", &mut self.common))
            .chain(self.screens.iter_mut().map(|(k, s)| (k.as_str(), s)))
            .chain(self.favorites.iter_mut().map(|s| ("", s)))
        {
            if scene.package.eq_ignore_ascii_case(id) {
                let prefs = self
                    .system_preferences
                    .get(key)
                    .copied()
                    .unwrap_or_default();
                scene.package = crate::pack::SYSTEM.into();
                scene.custom_no_tint = prefs.no_tint;
                scene.custom_sky = prefs.sky;
                scene.glass_drops = prefs.glass_drops;
                scene.frozen_water = false;
            }
        }
    }

    // Old versions cleared pick on weather edits. Newer ones retain the source preset.
    pub(crate) fn refresh_named_presets(&mut self) {
        for scene in std::iter::once(&mut self.common)
            .chain(self.screens.values_mut())
            .chain(&mut self.favorites)
        {
            if scene.mode == 2 && scene.pick == 17 && scene.kind == 11 && !scene.weather_override {
                scene.kind = Self::winter_snow_kind();
            }
        }
    }

    fn winter_snow_kind() -> u8 {
        Scene::preset(16).kind
    }

    pub fn system_effects(&self, id: &str) -> WallpaperPreferences {
        self.system_preferences
            .get(if self.independent { id } else { "" })
            .copied()
            .unwrap_or_default()
    }
    pub fn remember_system(&mut self, id: &str) {
        let scene = self.scene(id);
        if scene.package == crate::pack::SYSTEM {
            self.system_preferences.insert(
                if self.independent {
                    id.into()
                } else {
                    String::new()
                },
                WallpaperPreferences {
                    no_tint: scene.custom_no_tint,
                    sky: scene.custom_sky,
                    glass_drops: scene.glass_drops,
                },
            );
        }
    }
    pub fn references_mountain(&self) -> bool {
        std::iter::once(&self.common)
            .chain(self.screens.values())
            .chain(&self.favorites)
            .any(|x| x.package.eq_ignore_ascii_case("mountain"))
    }
    pub fn fresh() -> Self {
        Self {
            common: Scene {
                package: crate::pack::SYSTEM.into(),
                ..Default::default()
            },
            disable_accent_sync: true,
            fps: 60,
            scale: 100,
            ..Default::default()
        }
    }
    pub fn parse_settings(data: &[u8]) -> Result<Self, String> {
        let json: serde_json::Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        let old = !json
            .as_object()
            .ok_or("配置格式错误")?
            .contains_key("onboarding_complete");
        let mut cfg: Self = serde_json::from_value(json).map_err(|e| e.to_string())?;
        if old {
            for scene in std::iter::once(&mut cfg.common)
                .chain(cfg.screens.values_mut())
                .chain(&mut cfg.favorites)
            {
                if scene.package.is_empty() || scene.package.eq_ignore_ascii_case("mountain") {
                    scene.package = "mountain".into();
                }
            }
            cfg.mountain_pending = cfg.references_mountain();
            cfg.needs_save = true;
        }
        Ok(cfg)
    }
    pub fn load() -> Self {
        Self::load_upgrade(None)
    }
    pub fn load_upgrade(backup: Option<&std::path::Path>) -> Self {
        let loaded =
            recover_workshop_transaction().and_then(|_| match fs::read(path("settings.json")) {
                Ok(data) => Self::parse_settings(&data),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if path("legacy-mountain").is_file()
                        || backup.is_some_and(crate::migration::known_upgrade)
                    {
                        Self::parse_settings(b"{}")
                    } else {
                        Ok(Self::fresh())
                    }
                }
                Err(e) => Err(e.to_string()),
            });
        let mut cfg = loaded.unwrap_or_else(|_| Self {
            read_error: true,
            onboarding_complete: true,
            ..Self::fresh()
        });
        if ![15, 30, 60, 90, 120].contains(&cfg.fps) {
            cfg.fps = 60
        }
        if ![50, 75, 100].contains(&cfg.scale) {
            cfg.scale = 100
        }
        cfg.refresh_named_presets();
        cfg
    }
    pub fn scene(&self, id: &str) -> &Scene {
        if self.independent {
            self.screens.get(id).unwrap_or(&self.common)
        } else {
            &self.common
        }
    }
    pub fn edit(&mut self, id: &str) -> &mut Scene {
        if self.independent {
            self.screens
                .entry(id.to_owned())
                .or_insert_with(|| self.common.clone())
        } else {
            &mut self.common
        }
    }
    pub fn effective_city<'a>(&'a self, location: Option<&'a City>) -> Option<&'a City> {
        if self.weather_manual {
            self.city.as_ref()
        } else {
            location.or(self.city.as_ref())
        }
    }

    pub fn set_manual_city(&mut self, city: City) {
        self.city = Some(city);
        self.weather_manual = true;
    }
    pub fn follow_scene_weather(&mut self) {
        self.weather_manual = false;
    }

    /// Weather is indexed by physical site, not by display label or package.
    /// The old single-cache setting remains readable and serves as fallback.
    pub fn cached_for(&self, city: &City) -> Option<&Forecast> {
        self.weather_caches
            .get(&city.key())
            .filter(|f| f.city.same_site(city))
            .into_iter()
            .chain(self.cache.iter().filter(|f| f.city.same_site(city)))
            .max_by_key(|f| (f.at, f.history_attempted))
    }
    pub fn utc_offset_for(&self, city: Option<&City>) -> i32 {
        city.and_then(|c| self.cached_for(c).map(|f| f.offset))
            .or_else(|| {
                city.and_then(|c| match c.timezone.as_str() {
                    "Asia/Shanghai" | "Asia/Hong_Kong" | "Asia/Taipei" => Some(8 * 3600),
                    "GMT" | "UTC" | "Etc/UTC" => Some(0),
                    _ => None,
                })
            })
            .unwrap_or_else(|| Local::now().offset().local_minus_utc())
            .clamp(-50400, 50400)
    }
    pub fn forecast_for(&self, city: &City) -> Option<&Forecast> {
        let now = Utc::now().timestamp();
        self.cached_for(city)
            .filter(|f| (0..7200).contains(&now.saturating_sub(f.at)))
    }

    /// Caller must establish that this request is still the current generation
    /// for its site; reject misrouted results, future and out-of-order data.
    pub fn accept_forecast(&mut self, expected: &City, forecast: Forecast) -> bool {
        let now = Utc::now().timestamp();
        if !forecast.city.same_site(expected)
            || !forecast.temp.is_finite()
            || !(0..7200).contains(&now.saturating_sub(forecast.at))
            || self
                .cached_for(expected)
                .is_some_and(|old| old.at > forecast.at)
        {
            return false;
        }
        // Keep legacy single-cache functionality for scenes without metadata.
        if self.city.as_ref().is_some_and(|c| c.same_site(expected)) {
            self.cache = Some(forecast.clone());
        }
        self.weather_caches.insert(expected.key(), forecast);
        // Independent displays can have different sites. Retain a bounded
        // copy of recent weather; never grow settings indefinitely.
        while self.weather_caches.len() > 32 {
            let Some(key) = self
                .weather_caches
                .iter()
                .min_by_key(|(_, f)| f.at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.weather_caches.remove(&key);
        }
        true
    }
    #[cfg(test)]
    pub fn forecast(&self) -> Option<&Forecast> {
        self.effective_city(None)
            .and_then(|city| self.forecast_for(city))
    }
}
/// The immutable authored season/ground-image capability of a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeasonRules {
    pub discrete: bool,
    /// March/June/September/December defaults; pack validation rejects invalid dates.
    pub schedule: [u32; 4],
    /// Bits 0/1/2 correspond to authored thin/medium/thick snow images.
    pub snow_mask: u8,
    pub has_winter: bool,
    /// False for historical packages, whose weather and visual snow are unchanged.
    pub modern: bool,
}
impl Default for SeasonRules {
    fn default() -> Self {
        Self {
            discrete: false,
            schedule: [301, 601, 901, 1201],
            snow_mask: 7,
            has_winter: true,
            modern: false,
        }
    }
}

/// Runtime's existing index order: summer=0, spring=1, autumn=2, winter=3.
pub fn calendar_season(date: NaiveDate, schedule: [u32; 4]) -> u8 {
    let md = date.month() * 100 + date.day();
    if md < schedule[0] || md >= schedule[3] {
        3
    } else if md < schedule[1] {
        1
    } else if md < schedule[2] {
        0
    } else {
        2
    }
}

/// Independent authored ground-image transition. Weather/icon snow remains
/// driven by the physical accumulation and historical params[11].
#[derive(Clone, Copy, Debug, Default)]
struct VisualSnow {
    target: f32,
    from: f32,
    visible: f32,
    age: f32,
    initialized: bool,
    mask: u8,
}
impl VisualSnow {
    fn step(&mut self, amount: f32, mask: u8, dt: f32) -> f32 {
        let mask = mask & 7;
        let mut next = 0.;
        let mut previous = 0.;
        for (i, level) in [0.25, 0.5, 1.].into_iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            let threshold = if previous == 0. {
                0.125
            } else {
                (previous + level) * 0.5
            };
            let margin = if self.target >= level && self.mask == mask {
                0.05
            } else {
                0.
            };
            if amount < threshold - margin {
                break;
            }
            next = level;
            previous = level;
        }
        if !self.initialized || self.mask != mask {
            self.from = next;
            self.age = 2.;
        } else if self.target != next {
            self.from = self.visible;
            self.age = 0.;
        }
        self.initialized = true;
        self.mask = mask;
        self.target = next;
        self.age = (self.age + dt.max(0.)).min(2.);
        self.visible = if self.age >= 2. {
            next
        } else {
            self.from + (next - self.from) * layer_ease(self.age, 2.)
        };
        self.visible
    }
}

/// Resolve visible snow between actual authored anchors; 0 is always valid.
/// Both color and depth consumers must use this same pair and fraction.
pub fn visual_snow_pair(amount: f32, mask: u8) -> (u8, u8, f32) {
    let mut lower = 0_u8;
    let amount = amount.clamp(0., 1.) * 100.;
    for (i, upper) in [25_u8, 50, 100].into_iter().enumerate() {
        if mask & (1 << i) == 0 {
            continue;
        }
        if amount == upper as f32 {
            return (upper, upper, 0.);
        }
        if amount <= lower as f32 {
            return (lower, lower, 0.);
        }
        if amount < upper as f32 {
            return (
                lower,
                upper,
                (amount - lower as f32) / (upper - lower) as f32,
            );
        }
        lower = upper;
    }
    (lower, lower, 0.)
}

#[derive(Default, Clone)]
pub struct Simulation {
    pub elapsed: f64,
    pub params: [f32; 32],
    pub initialized: bool,
    seed: u32,
    surface: f32,
    snow_target: f32,
    snow_from: f32,
    snow_age: f32,
    residue: f32,
    fade_from: [f32; 32],
    fade_age: f32,
    last_pick: u8,
    last_season: u8,
    // Keep actual surface weather separate from sparse authored pictures.
    visual_snow: VisualSnow,
    scene_snow: f32,
    desired_season: u8,
}

// Web CSS ease is cubic-bezier(.25,.1,.25,1). Solve the time component first.
pub(crate) fn layer_ease(seconds: f32, duration: f32) -> f32 {
    let x = seconds / duration;
    if !(0.0..1.).contains(&x) || x == 0. {
        return x.clamp(0., 1.);
    }
    let mut u = x;
    for _ in 0..5 {
        let err = u * (0.75 + u * (u - 0.75)) - x;
        u = (u - err / (0.75 + u * (3. * u - 1.5))).clamp(0., 1.);
    }
    u * (0.3 + u * (2.4 - 1.7 * u))
}

impl Simulation {
    // Physical accumulation stays continuous. Only a change of stage starts a
    // visual transition, independent of weather fades and time of day.
    fn snow_cover(&mut self, dt: f32) -> f32 {
        const DURATION: f32 = 2.;
        let mut next = 0.;
        for (threshold, level) in [(0.125, 0.25), (0.375, 0.5), (0.75, 1.)] {
            let margin = if self.snow_target >= level { 0.05 } else { 0. };
            if self.surface < threshold - margin {
                break;
            }
            next = level;
        }
        if !self.initialized {
            self.snow_age = DURATION;
        } else if next != self.snow_target {
            self.snow_from = self.params[11];
            self.snow_age = 0.;
        }
        self.snow_target = next;
        self.snow_age = (self.snow_age + dt).min(DURATION);
        if self.snow_age >= DURATION {
            next
        } else {
            self.snow_from + (next - self.snow_from) * layer_ease(self.snow_age, DURATION)
        }
    }

    pub fn is_settled(&self) -> bool {
        self.initialized
            && self.fade_age >= 1.8
            && self.snow_age >= 2.
            && (!self.visual_snow.initialized || self.visual_snow.age >= 2.)
    }

    #[cfg(test)]
    pub fn tick(&mut self, scene: &Scene, cfg: &Config, dt: f32) {
        self.tick_for(scene, cfg, None, dt);
    }

    pub fn tick_for(&mut self, scene: &Scene, cfg: &Config, location: Option<&City>, dt: f32) {
        self.tick_for_rules(scene, cfg, location, dt, SeasonRules::default());
    }

    pub fn scene_snow(&self) -> f32 {
        self.scene_snow
    }
    pub fn desired_season(&self) -> u8 {
        self.desired_season
    }

    pub fn tick_for_rules(
        &mut self,
        scene: &Scene,
        cfg: &Config,
        location: Option<&City>,
        dt: f32,
        rules: SeasonRules,
    ) {
        if !self.initialized {
            self.seed = Utc::now().timestamp_millis() as u32;
        }
        self.elapsed += dt as f64;
        let t = self.elapsed as f32;
        let mut target = [0.; 32];
        let site = cfg.effective_city(location);
        let forecast = site.and_then(|city| cfg.forecast_for(city));
        let offset = cfg.utc_offset_for(site);
        let now = Utc::now().naive_utc() + chrono::Duration::seconds(offset as _);
        let date = scene.date.unwrap_or(now.date());
        let random = scene.mode == 3;
        let flow = scene.mode == 1;
        let cycle = t * 4. / scene.day.max(60) as f32;
        let index = cycle as usize % 4;
        let part = cycle.fract();
        let epoch = if flow {
            cycle as u32
        } else {
            (self.elapsed / scene.day.max(1) as f64) as u32 * u32::from(scene.day != 0)
        };
        let seed = self.seed.wrapping_add(epoch).wrapping_mul(2654435761);
        let season = if flow {
            [1, 0, 2, 3][index]
        } else if random {
            seed % 4
        } else if scene.season > 0 {
            (scene.season - 1).min(3) as u32
        } else if rules.discrete {
            calendar_season(date, rules.schedule) as u32
        } else {
            [3, 3, 1, 1, 1, 0, 0, 0, 2, 2, 2, 3][date.month0() as usize]
        };
        if rules.discrete {
            target[4 + season as usize] = 1.;
        } else if flow {
            let x = (4. * part - 3.).max(0.);
            let fade = x * x * (3. - 2. * x);
            target[5] = [1. - fade, 0., 0., fade][index];
            target[6] = [0., fade, 1. - fade, 0.][index];
            target[7] = if index >= 2 { 1. } else { 0. };
        } else if scene.season == 0 && !random && (scene.mode == 0 || scene.date.is_some()) {
            let ramp = |a, b| {
                let day =
                    |md: u32| NaiveDate::from_ymd_opt(date.year(), md / 100, md % 100).unwrap();
                let u = ((date - day(a)).num_days() as f32 / (day(b) - day(a)).num_days() as f32)
                    .clamp(0., 1.);
                u * u * (3. - 2. * u)
            };
            target[5] = ramp(210, 405) * (1. - ramp(420, 601));
            target[6] = ramp(901, 1028) * (1. - ramp(1112, 1231));
            let winter = date.month() * 100 + date.day();
            if !(405..1112).contains(&winter) {
                target[7] = 1.;
            } else {
                target[4] = 1.;
            }
        } else {
            target[4 + season as usize] = 1.
        }
        let hour = if random {
            ((seed >> 8) % 1440) as f32 / 60.
        } else {
            scene.hour.unwrap_or_else(|| {
                if scene.mode == 2 {
                    12.
                } else {
                    now.num_seconds_from_midnight() as f32 / 3600.
                }
            })
        };
        let hour = if flow {
            ((part * 1440. + 720.) % 1440.).floor() / 60.
        } else if scene.day > 0 && !random {
            (scene.hour.unwrap_or(0.) + t * 24. / scene.day as f32) % 24.
        } else {
            hour
        };
        let k = if (random || flow) && scene.kind == 0 {
            let choices: &[u8] = match season {
                0 => &[0, 1, 2, 3, 4, 5, 6, 7, 8],
                1 => &[0, 1, 2, 3, 4, 5, 6],
                2 => &[0, 1, 2, 3, 4, 5, 6, 9],
                _ => &[0, 1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13],
            };
            choices[(seed >> 16) as usize % choices.len()]
        } else if scene.kind != 0 {
            (scene.kind - 1).min(13)
        } else if scene.mode == 2 {
            0
        } else {
            forecast.map(|f| f.kind.min(13)).unwrap_or(4)
        };
        // solar.js: simulated days have fixed 06/18 edges. Presets are relative to sunrise/sunset.
        let pick = if scene.weather_override {
            0
        } else {
            scene.pick.min(20) as usize
        };
        let live = scene.kind == 0 && scene.mode == 0;
        let meteo = forecast.filter(|_| live);
        let staged = scene.solar_pick() != 0;
        let manual = scene.day > 0 || scene.hour.is_some() && !staged || random || flow;
        let [rise, set] = if manual {
            [360., 1080.]
        } else {
            meteo
                .and_then(|f| f.daylight)
                .unwrap_or(if (5..=8).contains(&now.month()) {
                    [312., 1140.]
                } else {
                    [408., 1032.]
                })
        };
        let minutes = if staged {
            match scene.pick {
                1 | 11 | 16 => rise,
                19 => rise + 48.,
                12 => set - 28.,
                5 | 10 | 15 | 20 => set + 120.,
                _ => (rise + set) * 0.5,
            }
        } else {
            hour * 60.
        };
        let edge = (minutes - rise).min(set - minutes);
        let morning = minutes <= (rise + set) * 0.5;
        let smooth = |x: f32| {
            let v = x.clamp(0., 1.);
            v * v * (3. - 2. * v)
        };
        let band = |a, b, c| smooth((edge - a) / (b - a)) * smooth((c - edge) / (c - b));
        let night = 1. - smooth((edge + 60.) / 105.);
        let day = ((minutes - rise) / (set - rise).max(1.)).clamp(0., 1.);
        target[8] = night;
        target[9] = [
            0., 0.10, 0.20, 0.35, 0.70, 0.40, 0.45, 0.50, 0.50, 0.40, 0.45, 0.50, 0.50, 0.45,
        ][k as usize];
        target[11] = match pick {
            11 => 0., // Autumn frost is not an accumulated winter snow layer.
            16 => 1.,
            17 => 0.5,
            18 => 0.25,
            19 => 0.32 * 0.15,
            20 => 1.,
            _ => meteo.map(|f| f.depth).unwrap_or(match k {
                9 => 0.12,
                10 => 0.5,
                11 | 12 => 1.,
                _ => 0.,
            }),
        };
        target[12] = k as f32;
        target[13] = match k {
            1 | 5 | 9 => 1.,
            7 | 8 | 11 | 12 => 3.,
            4 if pick == 18 || meteo.is_some() => 3.,
            _ => 2.,
        };
        let simulated = pick == 0 && !live;
        let [humidity, wind, cloud, visibility] = if simulated {
            [
                match k {
                    0 => 48.,
                    1 | 2 => 63.,
                    3 => 72.,
                    4 => 98.,
                    _ => 90.,
                },
                if k == 4 {
                    4.
                } else if k == 11 {
                    24.
                } else if target[13] == 3. {
                    42.
                } else if k == 1 || k == 2 {
                    18.
                } else {
                    12.
                },
                match k {
                    0 => 0.,
                    1 => 25.,
                    2 => 55.,
                    _ => 100.,
                },
                10000.,
            ]
        } else {
            meteo.and_then(|f| f.air).unwrap_or([
                65.,
                if live { 8. } else { 9. },
                if k == 1 || k == 2 { 55. } else { 0. },
                10000.,
            ])
        };
        let humidity = match pick {
            1 => 96.,
            11 => 94.,
            13 => 92.,
            18 => 99.,
            19 => 88.,
            _ => humidity,
        };
        let wind = match pick {
            1 | 19 => 3.,
            2 | 10 | 18 => 6.,
            4 => 22.,
            5 => 4.,
            7 => 18.,
            8 => 42.,
            11 => 2.,
            13 => 19.,
            14 => 26.,
            17 if k == 12 => 42., // Blizzard wind, matching explicit simulated severe weather.
            _ => wind,
        };
        let temp = if simulated {
            match k {
                9..=12 => -target[13],
                13 => 1.,
                _ => [28., 16., 13., 3.][season as usize],
            }
        } else if pick > 0 {
            [
                12., 20., 14., 18., 13., 30., 27., 24., 23., 25., 2., 6., 11., 13., 16., 6., -2.,
                -3., 4., -3.,
            ][pick - 1]
        } else {
            meteo
                .map(|m| m.temp)
                .unwrap_or(if (9..=12).contains(&k) { -1.5 } else { 3. })
        };
        target[10] = smooth((humidity - 25.) / 75.);
        target[14] = (wind / 20.).clamp(0., 4.);
        target[15] = match (k, pick) {
            (13, _) => 0.72,
            (_, 9) => 0.68,
            _ => meteo.map_or(0., |f| f.residue),
        };
        if simulated {
            let prev = self.params[12] as u8;
            let change = !self.initialized || prev != k;
            if change {
                if random {
                    self.surface = 0.;
                    self.residue = 0.;
                } else if (5..=8).contains(&prev) || prev == 13 {
                    self.residue = 0.65;
                }
                if (9..=12).contains(&k) {
                    self.surface = self.surface.max([0.18, 0.52, 0.78, 0.95][(k - 9) as usize]);
                }
            }
            if !random && t.floor() > (t - dt).floor() {
                if (10..=12).contains(&k) {
                    self.surface = (self.surface + (target[13] - 1.) * 0.01).min(1.);
                } else if temp > 0. {
                    self.surface = (self.surface - (temp / 6.).ceil() * 0.01).max(0.);
                }
                self.residue = (self.residue - 0.05).max(0.);
            }
            if flow && index == 0 && !(9..=12).contains(&k) {
                self.surface = self.surface.min((1. - part * 2.).max(0.));
            }
            if !(5..=8).contains(&k) && k != 13 {
                target[15] = self.residue;
            }
        } else {
            self.surface = target[11];
            self.residue = target[15];
        }
        target[11] = self.snow_cover(dt);
        self.scene_snow = if rules.modern {
            self.visual_snow.step(self.surface, rules.snow_mask, dt)
        } else {
            self.visual_snow = VisualSnow::default();
            target[11]
        };
        // New packages don't force unrelated absent winter images, nor discard
        // the actual requested season. Snow leaves the winter override when
        // the visible image transition has returned to zero.
        let winter_override = if rules.modern {
            rules.has_winter
                && (self.scene_snow > 0. || self.visual_snow.target > 0. || (9..=12).contains(&k))
        } else {
            !flow && (self.snow_target > 0. || (9..=12).contains(&k))
        };
        if winter_override {
            target[4..8].copy_from_slice(&[0., 0., 0., 1.]);
        }
        self.desired_season = if winter_override { 3 } else { season as u8 };
        target[16] = band(-60., -34., -6.);
        target[17] = band(-30., 0., 32.);
        if k <= 2 && edge < -18. {
            let (lat, lon) = site
                .map(|c| (c.latitude, c.longitude))
                .unwrap_or((31.5323, 120.3813));
            let lunar = if flow {
                let year = now.year() + (cycle / 4.) as i32;
                let day =
                    NaiveDate::from_ymd_opt(year, 3 + index as u32 * 3, [5, 19, 26, 12][index])
                        .unwrap_or(date);
                let days = (day.and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() as f64
                    - offset as f64
                    - 946728000.)
                    / 86400.
                    + part as f64;
                crate::moon::local(days, lat, lon)
            } else if let Some(phase) = if random {
                Some(seed as f32 / u32::MAX as f32)
            } else {
                scene.phase
            } {
                let arc =
                    (0.5 + if morning { 360. + edge } else { -360. - edge } / 720.).clamp(0., 1.);
                [
                    0.18 + 0.64 * arc,
                    0.40 - 0.27 * (std::f32::consts::PI * arc).sin(),
                    (1. - (phase * std::f32::consts::TAU).cos()) * 0.5,
                    if phase > 0.5 {
                        std::f32::consts::PI - 0.35
                    } else {
                        0.35
                    },
                ]
            } else {
                let days = (date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() as f64
                    - offset as f64
                    + minutes as f64 * 60.
                    - 946728000.)
                    / 86400.;
                crate::moon::local(days, lat, lon)
            };
            target[18..22].copy_from_slice(&lunar);
        }
        target[23] = if pick == 9 {
            0.92
        } else {
            meteo.map_or(0., |f| f.rainbow)
        };
        target[24] = band(-5., 28., 80.);
        target[25] = (day * std::f32::consts::PI).sin().powi(2);
        target[26] = if morning { 1. } else { 0. };
        target[27] = smooth((temp + 12.) / 48.);
        target[28] = if k >= 3 { 1. } else { cloud / 100. };
        // Blend the weather-specific minimum with visibility before changing the sky.
        let minimum = match k {
            4 if target[13] == 3. => 1.,
            4 => 0.25 + 0.45 * target[10],
            5..=8 | 13 => 0.55 + target[13] * 0.15,
            12 => 0.69,
            9..=11 => 0.48,
            _ => 0.,
        };
        target[29] = (1. - smooth(visibility / 10000.)).max(minimum);
        target[30] = if season == 0 && edge < -45. && temp >= 20. && k <= 1 {
            1.
        } else {
            0.
        };
        target[31] = if (pick == 4 && season == 1 || pick == 14 && season == 2) && edge >= -60. {
            pick as f32
        } else if live && edge >= -60. && wind >= 8. && (k == 0 || k == 4 && target[13] < 3.) {
            match if rules.discrete {
                [6, 3, 10, 12][self.desired_season as usize]
            } else {
                date.month()
            } {
                3..=5 if (8.0..=26.0).contains(&temp) => 4.,
                9 if temp < 20. => 14.,
                10 | 11 if temp <= 22. => 14.,
                _ => 0.,
            }
        } else if pick == 0 && !live && k <= 2 && edge >= -60. && wind >= 8. {
            match season {
                1 => 4.,
                2 => 14.,
                _ => 0.,
            }
        } else {
            0.
        };
        // The renderer moves these two values to the end of its constant buffer.
        target[0] = u8::from(k >= 3) as f32;
        target[1] = u8::from((5..=8).contains(&k) || k == 13) as f32;
        if !self.initialized {
            self.fade_age = 1.8;
        } else {
            if self.params[12] != target[12]
                || self.last_pick != scene.pick
                || (rules.modern && !rules.discrete && self.last_season != scene.season)
            {
                self.fade_from = self.params;
                self.fade_age = 0.;
            }
            self.fade_age = (self.fade_age + dt).min(1.8);
            // A storm rolling in front of the moon should hide it progressively.
            if k >= 3 && self.fade_age < 1.6 && self.params[20] > 0. && !flow && scene.day == 0 {
                target[18..22].copy_from_slice(&self.params[18..22]);
            }
            let layer = layer_ease(self.fade_age, 1.8);
            let light = layer_ease(self.fade_age, 1.6);
            for i in [0, 1, 4, 5, 6, 7, 8, 9, 10, 16, 17, 23, 24, 25, 27, 28, 29] {
                if rules.discrete && (4..=7).contains(&i) {
                    continue;
                }
                if self.fade_age < 1.8 && !flow && scene.day == 0 {
                    let weight = if (4..=9).contains(&i) { layer } else { light };
                    target[i] = self.fade_from[i] + (target[i] - self.fade_from[i]) * weight;
                    continue;
                }
                let rate = if scene.day > 0 || flow { 16. } else { 6. };
                target[i] = self.params[i] + (target[i] - self.params[i]) * (dt * rate).min(1.);
            }
        }
        self.last_pick = scene.pick;
        self.last_season = scene.season;
        self.params = target;
        self.initialized = true;
    }
}
#[test]
fn weather_transition() {
    let mut sim = Simulation::default();
    let cfg = Config::default();
    sim.tick(&Scene::preset(16), &cfg, 0.);
    let snow = sim.params[11];
    let thaw = Scene::preset(18);
    sim.tick(&thaw, &cfg, 0.44);
    assert!((0.048..snow).contains(&sim.params[11]));
    let held = sim.params;
    sim.tick(&thaw, &cfg, 0.);
    assert_eq!(held, sim.params);
    sim.tick(&thaw, &cfg, 0.44);
    assert!(sim.params[11] < held[11]);
    assert!((0.0..1.0).contains(&sim.params[0]));
    sim.tick(&thaw, &cfg, 1.);
    assert_eq!(sim.params[0], 0.);
    assert_eq!(sim.params[9], 0.);
    assert!((sim.surface - 0.048).abs() < 0.0001);
    assert!(sim.params[11] > 0.);
    sim.tick(&thaw, &cfg, 0.13);
    assert_eq!(sim.params[11], 0.);
    assert!((layer_ease(0.9, 1.8) - 0.8024).abs() < 0.001);
}

#[test]
fn staged_snow_thresholds_and_reversal() {
    let mut sim = Simulation {
        surface: 0.5,
        ..Default::default()
    };
    sim.params[11] = sim.snow_cover(0.);
    assert_eq!(sim.params[11], 0.5);
    sim.initialized = true;
    for (amount, expected) in [
        (0.75, 1.),
        (0.71, 1.),
        (0.69, 0.5),
        (0.34, 0.5),
        (0.32, 0.25),
        (0.10, 0.25),
        (0.07, 0.),
        (0.124, 0.),
        (0.125, 0.25),
        (0.374, 0.25),
        (0.375, 0.5),
    ] {
        sim.surface = amount;
        sim.params[11] = sim.snow_cover(2.);
        assert_eq!(sim.params[11], expected);
        let (a, b, _) = crate::pack::depth_anchor_mix(sim.params[11], true).unwrap();
        assert_eq!(a, b);
    }
    sim.surface = 1.;
    let mid = sim.snow_cover(1.);
    assert!((0.5..1.).contains(&mid));
    sim.params[11] = mid;
    sim.surface = 0.6;
    assert_eq!(sim.snow_cover(0.), mid);
    assert_eq!(sim.snow_cover(2.), 0.5);
}

#[test]
fn snow_at_night() {
    let mut sim = Simulation::default();
    let mut scene = Scene::preset(16);
    let cfg = Config::default();
    sim.tick(&scene, &cfg, 0.);
    let snow = sim.params[11];
    scene.hour = Some(23.);
    sim.tick(&scene, &cfg, 0.04);
    assert_eq!(sim.params[11], snow);
    for i in 0..20 {
        sim.tick(&Scene::preset(i), &cfg, 0.02);
        assert!(sim.params.iter().all(|v| v.is_finite()));
    }
}

#[test]
fn moon_visibility() {
    let cfg = Config::default();
    let draw = |scene: &Scene| {
        let mut sim = Simulation::default();
        sim.tick(scene, &cfg, 0.);
        sim.params
    };
    for i in 0..20 {
        let params = draw(&Scene::preset(i));
        assert_eq!(params[20] > 0., matches!(i, 4 | 9 | 14 | 19));
    }
    let mut scene = Scene::preset(14);
    scene.phase = Some(0.);
    assert_eq!(draw(&scene)[20], 0.);
    scene.phase = Some(0.5);
    scene.kind = 7;
    assert_eq!(draw(&scene)[20], 0.);
    scene.kind = 1;
    scene.hour = Some(12.);
    assert_eq!(draw(&scene)[20], 0.);
}
#[test]
fn web_moon_wuxi() {
    let utc = NaiveDate::from_ymd_opt(2026, 12, 24)
        .unwrap()
        .and_hms_opt(14, 0, 0)
        .unwrap()
        .and_utc();
    let moon = crate::moon::local(
        (utc.timestamp() - 946728000) as f64 / 86400.,
        31.5323,
        120.3813,
    );
    for (v, expected) in moon
        .into_iter()
        .zip([0.21554596, 0.1995887, 0.994_922, -4.0549884])
    {
        assert!((v - expected).abs() < 0.000002);
    }
}
#[test]
fn web_cycle() {
    let scene = Scene {
        mode: 1,
        day: 60,
        ..Default::default()
    };
    let mut sim = Simulation::default();
    for (second, expected) in [
        (0., [1., 0., 0.]),
        (15., [0., 0., 0.]),
        (30., [0., 1., 1.]),
        (45., [0., 0., 1.]),
    ] {
        sim.elapsed = second;
        sim.initialized = false;
        sim.tick(&scene, &Default::default(), 0.);
        assert_eq!(&sim.params[5..8], &expected);
        assert_eq!(sim.params[8], 0.);
    }
}

#[test]
fn remove_package_preserves_settings() {
    let custom = Scene {
        package: "Test".into(),
        kind: 8,
        ..Scene::default()
    };
    let mut cfg = Config {
        common: custom.clone(),
        favorites: vec![custom.clone()],
        ..Config::default()
    };
    cfg.screens.insert("left".into(), custom);
    cfg.screens.insert(
        "right".into(),
        Scene {
            package: "other".into(),
            ..Scene::default()
        },
    );
    cfg.forget_package("test");
    assert_eq!(cfg.common.package, crate::pack::SYSTEM);
    assert_eq!(cfg.screens["left"].package, crate::pack::SYSTEM);
    assert_eq!(cfg.favorites[0].package, crate::pack::SYSTEM);
    assert_eq!(cfg.favorites[0].kind, 8);
    assert_eq!(cfg.screens["right"].package, "other");
}

#[test]
fn sunrise_and_frost_have_reproducible_light_and_snow() {
    let mut sim = Simulation::default();
    let cfg = Config::default();
    sim.tick(&Scene::preset(15), &cfg, 0.);
    assert_eq!(sim.params[11], 1.);
    assert_eq!(sim.params[17], 1.);
    assert_eq!(sim.params[25], 0.);
    assert_eq!(sim.params[26], 1.);
    sim.tick(&Scene::preset(10), &cfg, 2.);
    assert_eq!(sim.params[11], 0.);
    let mut fresh = Simulation::default();
    fresh.tick(&Scene::preset(10), &cfg, 0.);
    assert_eq!(sim.params[11], fresh.params[11]);
}

#[test]
fn moon_uses_effective_site_even_through_broken_clouds() {
    let city = City {
        name: "Beijing".into(),
        latitude: 39.92,
        longitude: 116.39,
        timezone: "Asia/Shanghai".into(),
    };
    let sc = Scene {
        mode: 2,
        date: NaiveDate::from_ymd_opt(2026, 12, 24),
        hour: Some(22.),
        kind: 3,
        ..Default::default()
    };
    let mut sim = Simulation::default();
    let mut cfg = Config::default();
    cfg.set_manual_city(City {
        longitude: 120.38,
        latitude: 31.53,
        ..city.clone()
    });
    sim.tick_for(&sc, &cfg, Some(&city), 0.);
    let old = sim.params[18..22].to_vec();
    cfg.follow_scene_weather();
    sim.tick_for(&sc, &cfg, Some(&city), 0.);
    assert_ne!(sim.params[18..22], old);
    let utc = sc
        .date
        .unwrap()
        .and_hms_opt(14, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert_eq!(
        sim.params[18..22],
        crate::moon::local(
            (utc as f64 - 946728000.) / 86400.,
            city.latitude,
            city.longitude
        )
    );
}

#[test]
fn storm_transition_preserves_sky_and_blends_vegetation() {
    let mut sim = Simulation::default();
    let cfg = Config::default();
    sim.tick(&Scene::preset(14), &cfg, 0.);
    let old = sim.params;
    let snow = Scene {
        mode: 2,
        kind: 13,
        season: 3,
        hour: Some(21.),
        ..Default::default()
    };
    sim.tick(&snow, &cfg, 0.1);
    assert_eq!(sim.params[18..22], old[18..22]);
    assert!(sim.params[6] > 0.9 && sim.params[7] < 0.1);
    sim.tick(&snow, &cfg, 2.);
    assert_eq!(sim.params[20], 0.);
    assert_eq!(sim.params[7], 1.);
    let severe = sim.params;
    sim.tick(&Scene { kind: 12, ..snow }, &cfg, 2.);
    assert!(sim.params[14] < severe[14] && sim.params[29] < severe[29]);
}

#[test]
fn clear_midday_presets() {
    let cfg = Config::default();
    for (i, season) in [(1, 5), (5, 4), (13, 6)] {
        let mut sim = Simulation::default();
        sim.tick(&Scene::preset(i), &cfg, 0.);
        assert_eq!(sim.params[12], 0., "clear preset {}", i);
        assert_eq!(sim.params[season], 1.);
        assert_eq!(sim.params[8], 0., "no night overlay");
        assert_eq!(sim.params[9], 0., "no mist overlay");
        assert_eq!(sim.params[28], 0., "no baked cloud cover");
        assert!(sim.params[25] > 0.99);
        assert_eq!(sim.params[16], 0.);
        assert_eq!(sim.params[17], 0.);
        assert_eq!(sim.params[24], 0.);
        if i == 13 {
            assert_eq!(sim.params[31], 14., "keep autumn leaves");
        }
    }
}
#[test]
fn snow_transition_survives_time_change() {
    let cfg = Config::default();
    let mut sim = Simulation::default();
    let mut sc = Scene::preset(16);
    sim.tick(&sc, &cfg, 0.);
    let depth = sim.params[11];
    sc.hour = Some(23.);
    sim.tick(&sc, &cfg, 0.04);
    assert_eq!(sim.params[11], depth);
    assert_eq!(sim.params[3], 0.);
    let thaw = Scene::preset(18);
    sim.tick(&thaw, &cfg, 0.44);
    let lower = sim.params[11];
    assert!(lower < depth);
    sim.tick(&thaw, &cfg, 0.2);
    assert!(sim.params[11] < lower);
    assert_eq!(sim.params[3], 0.);
}

// Integration contract: use actual candidate+legacy files, and the real atomic storage path.
// Explicit invocation only with LOCALAPPDATA redirected to a dedicated isolated test directory.
#[test]
#[ignore = "Requires actual format-2/3 packages and isolated LOCALAPPDATA"]
fn rich_package_storage_integration() {
    let sandbox = std::env::var_os("ATMOSPHERE_QA_STORAGE_ROOT").expect("isolated storage root");
    assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&sandbox));
    let root = std::path::PathBuf::from(sandbox);
    assert!(root.ends_with("import-storage-sandbox"));
    let read = |var| read_package(&std::env::var(var).expect("actual package path")).unwrap();
    let legacy = read("ATMOSPHERE_QA_FORMAT2");
    let rich = read("ATMOSPHERE_QA_FORMAT3");
    let old = crate::pack::parse(&legacy).unwrap().0;
    let new = crate::pack::parse(&rich).unwrap().0;
    assert_eq!((old.format, new.format), (2, 3));
    assert_eq!(old.id, new.id);
    assert!(new.version > old.version);
    let name = format!("scene-{}.atmos", new.id);
    let mut cfg = Config::default();
    cfg.common.package = new.id.clone();
    cfg.store().unwrap();
    let original_settings = fs::read(path("settings.json")).unwrap();
    save(&name, &legacy).unwrap();
    assert_eq!(package_entry(&new.id).unwrap().0.version, old.version);
    save(&name, &rich).unwrap();
    let (installed_manifest, installed_bytes) = package_entry(&new.id).unwrap();
    assert_eq!(installed_manifest.version, new.version);
    assert_eq!(installed_bytes, rich);
    assert!(installed().unwrap().iter().any(|(id, _)| id == &new.id));
    assert_eq!(fs::read(path("settings.json")).unwrap(), original_settings);
    // Reject corruption before installing it, preserving the last valid same-ID package.
    let mut corrupt = rich.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(crate::pack::parse(&corrupt).is_err());
    assert_eq!(package(&new.id).unwrap().as_ref(), rich.as_slice());
    // Built-in scene remains independent from installed package state.
    assert_eq!(
        crate::pack::parse(crate::pack::BUILTIN).unwrap().0.id,
        "mountain"
    );
    println!(
        "ACTUAL ISOLATED STORAGE: format 2 -> 3 validated, same ID version update, config bytes preserved"
    );
}

// QA only: capture the actual fixed-preset simulation parameters for D3D A/B.
#[test]
#[ignore = "Explicit QA output path required"]
fn export_botanical_preset_parameters() {
    let path = std::env::var_os("ATMOSPHERE_QA_PRESETS").expect("QA output file");
    let cfg = Config::default();
    let params: Vec<_> = [3usize, 13usize]
        .into_iter()
        .map(|index| {
            let mut simulation = Simulation::default();
            simulation.tick(&Scene::preset(index), &cfg, 0.);
            simulation.params
        })
        .collect();
    assert_eq!(params[0][31], 4.);
    assert_eq!(params[1][31], 14.);
    std::fs::write(path, serde_json::to_vec_pretty(&params).unwrap()).unwrap();
}

#[test]
fn winter_snowfall_preset_is_real_blizzard_and_migrates_only_named_weather() {
    let winter = Scene::preset(16);
    assert_eq!(winter.pick, 17);
    assert_eq!(winter.kind, 13);
    assert_eq!(NAMES[winter.kind as usize - 1], "暴雪");
    let mut sim = Simulation::default();
    sim.tick(&winter, &Config::default(), 0.);
    assert_eq!(sim.params[12], 12.);
    assert_eq!(sim.params[13], 3.);
    assert_eq!(sim.params[14], 2.1);
    assert_eq!(
        sim.params[11], 0.5,
        "ground snow independent of falling snow"
    );
    let mut legacy = winter.clone();
    legacy.kind = 11;
    legacy.package = "lighthouse-coast".into();
    legacy.hour = Some(14.);
    let mut manual = legacy.clone();
    manual.pick = 0;
    let mut cfg = Config {
        common: legacy.clone(),
        favorites: vec![manual.clone(), legacy.clone()],
        ..Default::default()
    };
    cfg.screens.insert("left".into(), legacy.clone());
    cfg.screens.insert("right".into(), manual.clone());
    cfg.refresh_named_presets();
    legacy.kind = 13;
    assert!(cfg.common == legacy && cfg.favorites[1] == legacy && cfg.screens["left"] == legacy);
    assert!(cfg.favorites[0] == manual && cfg.screens["right"] == manual);
    let mut old = Scene::preset(16);
    old.kind = 11;
    let mut old_sim = Simulation::default();
    old_sim.tick(&old, &Config::default(), 0.);
    let mut before = crate::particles::Weather::default();
    before.update(&old_sim.params, [1280., 720.]);
    let mut after = crate::particles::Weather::default();
    after.update(&sim.params, [1280., 720.]);
    let n = |w: &crate::particles::Weather| {
        w.batch
            .iter()
            .filter(|v| v[5] >= -4. && v[5] <= -2.)
            .count()
    };
    assert!(
        n(&after) > n(&before) * 2,
        "actual particle batch count: {} -> {}",
        n(&before),
        n(&after)
    );
}
#[test]
#[ignore = "Explicit QA output path required"]
fn export_winter_blizzard_parameters() {
    let path = std::env::var_os("ATMOSPHERE_QA_PRESETS").expect("QA output file");
    let cfg = Config::default();
    let mut old = Scene::preset(16);
    old.kind = 11;
    let params: Vec<_> = [old, Scene::preset(16), Scene::preset(3), Scene::preset(13)]
        .iter()
        .map(|scene| {
            let mut sim = Simulation::default();
            sim.tick(scene, &cfg, 0.);
            sim.params
        })
        .collect();
    std::fs::write(path, serde_json::to_vec_pretty(&params).unwrap()).unwrap();
}

// Explicit real file integration test; unrelated production configuration never touched.
#[test]
#[ignore = "Requires an isolated empty LOCALAPPDATA directory"]
fn builtins_storage_upgrade_and_catalog() {
    let root = std::env::var_os("ATMOSPHERE_QA_BUILTINS_ROOT").expect("isolated root");
    assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
    assert!(std::path::PathBuf::from(root).ends_with("builtins-storage-sandbox"));
    assert!(installed().unwrap().is_empty());
    assert!(available().unwrap().is_empty());
    assert!(package(crate::pack::SYSTEM).is_err());
    for b in &crate::pack::BUILTINS {
        let file = format!("scene-{}.atmos", b.id);
        save(&file, b.bytes).unwrap();
        assert_eq!(available().unwrap().len(), crate::pack::BUILTINS.len());
        assert_eq!(removable().unwrap().len(), 1);
        assert_eq!(package(b.id).unwrap().as_ref(), b.bytes);
        // Real compatible update from identical authored layers, only manifest version differs.
        let tail = b.bytes[4..].iter().position(|&x| x == 10).unwrap() + 4;
        let mut m: serde_json::Value = serde_json::from_slice(&b.bytes[4..tail]).unwrap();
        m["version"] = (b.version + 1).into();
        let mut data = vec![0; 4];
        data.extend(serde_json::to_vec(&m).unwrap());
        data.push(10);
        data.extend(&b.bytes[tail + 1..]);
        let crc = crc32fast::hash(&data[4..]);
        data[..4].copy_from_slice(&crc.to_le_bytes());
        assert!(validate_import(&crate::pack::parse(&data).unwrap().0).is_ok());
        save(&file, &data).unwrap();
        assert_eq!(package(b.id).unwrap().as_ref(), data.as_slice());
        assert_eq!(available().unwrap().len(), crate::pack::BUILTINS.len());
        assert_eq!(removable().unwrap().len(), 1);
        assert_eq!(removable().unwrap()[0].0, b.id);
        assert!(validate_import(&crate::pack::parse(b.bytes).unwrap().0).is_err());
        save(&file, b"corrupt").unwrap();
        assert!(package(b.id).is_err());
        std::fs::remove_file(path(&file)).unwrap();
        assert!(package(b.id).is_err());
    }
}
#[test]
#[ignore = "Actual old external meadow package + isolated LOCALAPPDATA"]
fn old_meadow_stays_local_without_settings_loss() {
    let root = std::env::var_os("ATMOSPHERE_QA_BUILTINS_ROOT").expect("isolated root");
    assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
    assert!(std::path::PathBuf::from(root).ends_with("meadow-upgrade-sandbox"));
    assert!(installed().unwrap().is_empty());
    let old = std::fs::read(std::env::var_os("ATMOSPHERE_MEADOW_V1").unwrap()).unwrap();
    let (m, _) = crate::pack::parse(&old).unwrap();
    assert_eq!((m.id.as_str(), m.version), ("alpine-meadow", 1));
    save("scene-alpine-meadow.atmos", &old).unwrap();
    let mut old_cfg = Config {
        fps: 30,
        scale: 75,
        disable_accent_sync: true,
        disable_update_check: true,
        ..Default::default()
    };
    old_cfg.common = Scene::preset(4);
    old_cfg.common.package = "alpine-meadow".into();
    old_cfg.favorites.push(old_cfg.common.clone());
    let mut stored = serde_json::to_value(&old_cfg).unwrap();
    stored["common"]
        .as_object_mut()
        .unwrap()
        .remove("absolute_hour");
    stored["common"]
        .as_object_mut()
        .unwrap()
        .remove("weather_override");
    let bytes = serde_json::to_vec(&stored).unwrap();
    save("settings.json", &bytes).unwrap();
    let loaded = Config::load();
    assert!(loaded.common == old_cfg.common);
    assert!(loaded.favorites == old_cfg.favorites);
    assert_eq!((loaded.fps, loaded.scale), (30, 75));
    assert_eq!(package("alpine-meadow").unwrap().as_ref(), old.as_slice());
    assert_eq!(available().unwrap().len(), 1);
    assert_eq!(removable().unwrap().len(), 1);
    assert_eq!(std::fs::read(path("settings.json")).unwrap(), bytes);
    assert_eq!(
        std::fs::read(path("scene-alpine-meadow.atmos")).unwrap(),
        old
    );
    println!(
        "actual old meadow v1 + configuration: local package, no mutation, stable selected ID/favorites"
    );
}

#[cfg(test)]
mod weather_site_tests {
    use super::*;
    fn city(name: &str, lat: f64, lon: f64, tz: &str) -> City {
        City {
            name: name.into(),
            latitude: lat,
            longitude: lon,
            timezone: tz.into(),
        }
    }
    fn forecast(city: &City, at: i64, kind: u8) -> Forecast {
        Forecast {
            city: city.clone(),
            at,
            offset: 28800,
            kind,
            depth: 0.,
            residue: 0.,
            rainbow: 0.,
            temp: -4.,
            air: None,
            daylight: None,
            history: Vec::new(),
            history_attempted: false,
        }
    }
    #[test]
    fn old_city_is_fallback_and_declared_sites_follow_by_default() {
        let old = city("无锡", 31.5, 120.3, "Asia/Shanghai");
        let palace = city("故宫", 39.92, 116.38, "Asia/Shanghai");
        let cfg_old = serde_json::json!({"city":old,"cache":{
            "city":old,"at":Utc::now().timestamp(),"offset":28800,"kind":2,"depth":0.0,"temp":2.0
        },"fps":90,"scale":75});
        let mut cfg: Config = serde_json::from_value(cfg_old).unwrap();
        assert!(!cfg.weather_manual);
        assert!(cfg.effective_city(None).unwrap().same_site(&old));
        assert!(
            cfg.effective_city(Some(&palace))
                .unwrap()
                .same_site(&palace)
        );
        assert_eq!(cfg.forecast().unwrap().kind, 2);
        assert!(cfg.forecast_for(&palace).is_none());
        assert!(cfg.forecast().unwrap().history.is_empty());
        assert_eq!(cfg.fps, 90);
        assert_eq!(cfg.scale, 75);
        cfg.set_manual_city(old.clone());
        assert!(cfg.effective_city(Some(&palace)).unwrap().same_site(&old));
        let blob = serde_json::to_vec(&cfg).unwrap();
        let mut loaded: Config = serde_json::from_slice(&blob).unwrap();
        assert!(loaded.weather_manual);
        loaded.follow_scene_weather();
        assert!(
            loaded
                .effective_city(Some(&palace))
                .unwrap()
                .same_site(&palace)
        );
        assert!(loaded.effective_city(None).unwrap().same_site(&old));
    }

    #[test]
    fn weather_cache_identity_order_freshness_and_multisite_isolation() {
        let a = city("北京", 39.92, 116.38, "Asia/Shanghai");
        let b = city("无锡", 31.5, 120.3, "Asia/Shanghai");
        let mut alias = a.clone();
        alias.name = "故宫".into();
        let now = Utc::now().timestamp();
        let mut cfg = Config::default();
        assert!(cfg.accept_forecast(&a, forecast(&a, now - 5, 10)));
        assert!(cfg.accept_forecast(&b, forecast(&b, now - 4, 1)));
        assert!(!cfg.accept_forecast(&b, forecast(&a, now, 7)));
        assert!(!cfg.accept_forecast(&a, forecast(&a, now - 6, 5)));
        assert!(!cfg.accept_forecast(&a, forecast(&a, now + 3600, 4)));
        assert_eq!(cfg.forecast_for(&alias).unwrap().kind, 10);
        assert_eq!(cfg.forecast_for(&b).unwrap().kind, 1);
        assert_eq!(cfg.utc_offset_for(Some(&a)), 28800);
        let mut fresh = Simulation::default();
        let sc = Scene::default();
        fresh.tick_for(&sc, &cfg, Some(&a), 0.);
        let pa = fresh.params;
        let mut other = Simulation::default();
        other.tick_for(&sc, &cfg, Some(&b), 0.);
        assert_ne!(
            pa[9], other.params[9],
            "independent scenes use independent current weather"
        );
        cfg.set_manual_city(b.clone());
        assert_eq!(cfg.effective_city(Some(&a)).unwrap().key(), b.key());
        for i in 0..40 {
            let c = city("another", i as f64, 0., "UTC");
            assert!(cfg.accept_forecast(&c, forecast(&c, now, 2)));
        }
        assert!(cfg.weather_caches.len() <= 32);
    }
}

#[cfg(test)]
mod format7_season_tests {
    use super::*;

    #[test]
    fn calendar_boundaries_and_same_season_in_simulation() {
        let schedule = [315, 615, 915, 1215];
        for (month, day, expected) in [
            (1, 1, 3),
            (2, 29, 3),
            (3, 14, 3),
            (3, 15, 1),
            (6, 14, 1),
            (6, 15, 0),
            (9, 14, 0),
            (9, 15, 2),
            (12, 14, 2),
            (12, 15, 3),
            (12, 31, 3),
        ] {
            let d = NaiveDate::from_ymd_opt(2028, month, day).unwrap();
            assert_eq!(calendar_season(d, schedule), expected);
            let rules = SeasonRules {
                discrete: true,
                schedule,
                modern: true,
                ..Default::default()
            };
            let scene = Scene {
                mode: 0,
                kind: 1,
                date: Some(d),
                ..Default::default()
            };
            let mut sim = Simulation::default();
            sim.tick_for_rules(&scene, &Config::default(), None, 0., rules);
            assert_eq!(sim.desired_season(), expected);
            for index in 0..4 {
                assert_eq!(
                    sim.params[4 + index],
                    if index == expected as usize { 1. } else { 0. }
                );
            }
        }
    }

    #[test]
    fn sparse_snow_eight_subsets_use_actual_endpoints_and_hysteresis() {
        let expected = [
            vec![],
            vec![(0.125, 0.25)],
            vec![(0.125, 0.5)],
            vec![(0.125, 0.25), (0.375, 0.5)],
            vec![(0.125, 1.)],
            vec![(0.125, 0.25), (0.625, 1.)],
            vec![(0.125, 0.5), (0.75, 1.)],
            vec![(0.125, 0.25), (0.375, 0.5), (0.75, 1.)],
        ];
        for mask in 0..8_u8 {
            let mut snow = VisualSnow::default();
            assert_eq!(snow.step(0., mask, 0.), 0.);
            let mut previous = 0.;
            for &(threshold, anchor) in &expected[mask as usize] {
                assert_eq!(snow.step(threshold - 0.001, mask, 2.), previous);
                assert_eq!(snow.step(threshold, mask, 2.), anchor);
                assert_eq!(snow.step(threshold - 0.025, mask, 2.), anchor);
                assert_eq!(snow.step(threshold - 0.051, mask, 2.), previous);
                assert_eq!(snow.step(threshold, mask, 2.), anchor);
                previous = anchor;
            }
            assert_eq!(snow.step(1., mask, 2.), previous);
            assert_eq!(snow.step(0., mask, 2.), 0.);
        }
        assert_eq!(visual_snow_pair(0.625, 5), (25, 100, 0.5));
        assert_eq!(visual_snow_pair(0.4, 0), (0, 0, 0.));
        assert_eq!(visual_snow_pair(1., 1), (25, 25, 0.));
        let mut snow = VisualSnow::default();
        snow.step(0.125, 5, 0.);
        let mid = snow.step(1., 5, 0.5);
        assert!(mid > 0.25 && mid < 1.);
        assert_eq!(snow.step(0.125, 5, 0.), mid);
        assert_eq!(snow.step(0.125, 5, 2.), 0.25);
    }

    #[test]
    fn discrete_manual_switch_and_zero_snow_independent_of_desktop() {
        let rules = SeasonRules {
            discrete: true,
            modern: true,
            snow_mask: 0,
            has_winter: true,
            ..Default::default()
        };
        let cfg = Config::default();
        let mut sim = Simulation::default();
        let spring = Scene {
            mode: 2,
            season: 2,
            kind: 1,
            ..Default::default()
        };
        sim.tick_for_rules(&spring, &cfg, None, 0., rules);
        assert_eq!(&sim.params[4..8], &[0., 1., 0., 0.]);
        let snow = Scene {
            kind: 13,
            ..spring.clone()
        };
        sim.tick_for_rules(&snow, &cfg, None, 0.1, rules);
        assert_eq!(sim.scene_snow(), 0.);
        assert_eq!(&sim.params[4..8], &[0., 0., 0., 1.]);
        sim.tick_for_rules(&snow, &cfg, None, 2., rules);
        assert!(sim.params[11] > 0.);
        sim.tick_for_rules(&spring, &cfg, None, 0.1, rules);
        assert_eq!(&sim.params[4..8], &[0., 1., 0., 0.]);
        assert_eq!(spring.season, 2);
        let no_winter = SeasonRules {
            has_winter: false,
            ..rules
        };
        let mut sim = Simulation::default();
        sim.tick_for_rules(&snow, &cfg, None, 0., no_winter);
        assert_eq!(&sim.params[4..8], &[0., 1., 0., 0.]);
    }

    #[test]
    fn gradual_manual_season_change_preserves_previous_visible_frame() {
        let rules = SeasonRules {
            modern: true,
            ..Default::default()
        };
        let cfg = Config::default();
        let mut sim = Simulation::default();
        let spring = Scene {
            mode: 2,
            season: 2,
            kind: 1,
            ..Default::default()
        };
        sim.tick_for_rules(&spring, &cfg, None, 0., rules);
        let autumn = Scene {
            season: 3,
            ..spring
        };
        sim.tick_for_rules(&autumn, &cfg, None, 0., rules);
        assert_eq!(&sim.params[4..8], &[0., 1., 0., 0.]);
        sim.tick_for_rules(&autumn, &cfg, None, 0.9, rules);
        assert!(sim.params[5] > 0. && sim.params[6] > 0.);
        sim.tick_for_rules(&autumn, &cfg, None, 0.9, rules);
        assert_eq!(&sim.params[4..8], &[0., 0., 1., 0.]);
    }

    #[test]
    fn old_settings_have_no_implicit_workshop_ownership() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.workshop_owned.is_empty());
        let mut cfg = cfg;
        cfg.workshop_owned.insert("user-photo".to_owned());
        cfg.workshop_preferences.insert(
            "user-photo".to_owned(),
            WallpaperPreferences {
                no_tint: true,
                sky: true,
                ..Default::default()
            },
        );
        let mut cfg: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert!(cfg.workshop_owned.contains("user-photo"));
        assert!(cfg.workshop_preferences["user-photo"].sky);
        assert!(cfg.owns_workshop("USER-photo"));
        assert!(cfg.workshop_effects("USER-PHOTO").unwrap().sky);
        cfg.remember_workshop_effects(&Scene {
            package: "USER-photo".into(),
            ..Default::default()
        });
        assert_eq!(cfg.workshop_preferences.len(), 1);
        assert_eq!(cfg.workshop_effects("user-photo"), Some(Default::default()));
        cfg.forget_package("USER-PHOTO");
        assert!(cfg.workshop_owned.is_empty() && cfg.workshop_preferences.is_empty());
    }
}

#[cfg(test)]
mod workshop_transaction_tests {
    use super::*;
    #[test]
    #[ignore = "Requires isolated LOCALAPPDATA; simulates interrupted writes without touching real settings"]
    fn interrupted_workshop_transaction_recovers_old_or_committed_revision() {
        let root = std::env::var_os("LOCALAPPDATA").expect("isolated root");
        assert!(std::path::PathBuf::from(&root).ends_with("workshop-transaction-sandbox"));
        assert!(installed().unwrap().is_empty());
        let mut bmp = vec![0u8; 54 + 64 * 64 * 3];
        let len = bmp.len() as u32;
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&len.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&64u32.to_le_bytes());
        bmp[22..26].copy_from_slice(&64u32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        let id = "custom-journal-qa";
        let old = crate::pack::build_custom_scene(id, "old", 1, &[(0, bmp.clone())], None).unwrap();
        let new = crate::pack::build_custom_scene(id, "new", 2, &[(0, bmp)], None).unwrap();
        let mut cfg = Config::default();
        cfg.workshop_owned.insert(id.into());
        cfg.common.package = id.into();
        commit_workshop_package(id, &old, &cfg, None).unwrap();
        assert!(commit_workshop_package(id, &new, &cfg, None).is_err());
        assert!(commit_workshop_package(id, &new, &cfg, Some(workshop_revision(&new))).is_err());
        assert_eq!(fs::read(find_scene_file(id).unwrap()).unwrap(), old);
        let mut next = cfg.clone();
        next.common.custom_sky = true;
        let tx = WorkshopTransaction {
            id: id.into(),
            old: Some(workshop_revision(&old)),
            new: workshop_revision(&new),
            settings_before: workshop_file_revision(&path("settings.json")),
            settings_after: workshop_revision(&serde_json::to_vec(&next).unwrap()),
        };
        let stage = || {
            save("workshop-rollback.atmos.tmp", &old).unwrap();
            save(
                "workshop-transaction.json",
                &serde_json::to_vec(&tx).unwrap(),
            )
            .unwrap();
            save_scene(id, &new).unwrap();
        };
        stage();
        let recovered = Config::load();
        assert!(!recovered.common.custom_sky);
        assert_eq!(fs::read(find_scene_file(id).unwrap()).unwrap(), old);
        assert!(!path("workshop-transaction.json").exists());
        stage();
        next.store().unwrap();
        let recovered = Config::load();
        assert!(recovered.common.custom_sky);
        assert_eq!(fs::read(find_scene_file(id).unwrap()).unwrap(), new);
        assert!(!path("workshop-transaction.json").exists());
        eprintln!("V7_WORKSHOP_TRANSACTION_PASS old_rollback=true committed_cleanup=true");
    }
}

#[test]
fn sources_migrate_once_and_preserve_user_choices() {
    let old=Config::parse_settings(br#"{"common":{},"screens":{"offline":{"package":"MoUnTaIn"},"right":{"package":"Other"}},"favorites":[{"package":""}],"weather_manual":true}"#).unwrap();
    assert!(
        old.onboarding_complete
            && old.mountain_pending
            && old.weather_manual
            && !old.disable_accent_sync
    );
    assert_eq!(old.common.package, "mountain");
    assert_eq!(old.screens["offline"].package, "mountain");
    assert_eq!(old.screens["right"].package, "Other");
    assert_eq!(old.favorites[0].package, "mountain");
    let bytes = serde_json::to_vec(&old).unwrap();
    assert_eq!(
        serde_json::to_vec(&Config::parse_settings(&bytes).unwrap()).unwrap(),
        bytes
    );
    let fresh = Config::fresh();
    assert!(!fresh.onboarding_complete && fresh.disable_accent_sync && !fresh.mountain_pending);
    assert_eq!(fresh.common.package, crate::pack::SYSTEM);
    assert!(
        Config {
            read_error: true,
            ..fresh
        }
        .store()
        .is_err()
    );
    assert!(Config::parse_settings(b"[]").is_err());
}

#[test]
fn glass_drops_override_precedence_and_fallback() {
    use crate::pack::GlassDropsMode;
    // Auto follows scene declaration; Mask falls back to Fullscreen when no mask exists.
    assert_eq!(
        effective_glass_drops(GlassDropsOverride::Auto, GlassDropsMode::Off, false),
        GlassDropsMode::Off
    );
    assert_eq!(
        effective_glass_drops(GlassDropsOverride::Auto, GlassDropsMode::Mask, true),
        GlassDropsMode::Mask
    );
    assert_eq!(
        effective_glass_drops(GlassDropsOverride::Mask, GlassDropsMode::Fullscreen, false),
        GlassDropsMode::Fullscreen
    );
    // Explicit user override beats scene declaration.
    assert_eq!(
        effective_glass_drops(GlassDropsOverride::Fullscreen, GlassDropsMode::Off, true),
        GlassDropsMode::Fullscreen
    );
    assert_eq!(
        effective_glass_drops(GlassDropsOverride::Off, GlassDropsMode::Mask, true),
        GlassDropsMode::Off
    );
    // Legacy settings without glass_drops default cleanly to Auto.
    let s: Scene = serde_json::from_str("{}").unwrap();
    assert_eq!(s.glass_drops, GlassDropsOverride::Auto);
}
