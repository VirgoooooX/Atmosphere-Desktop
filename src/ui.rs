use super::*;
use crate::model::*;
use crate::scene_loader as loader;
use crate::ui_draw::Thumbnail;
use crate::weather::*;
use crate::webview::WebViewHost;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Graphics::Dwm::*,
    System::Registry::*,
    UI::Controls::{Dialogs::*, MARGINS},
};

pub const WIN_W: f32 = 1180.0;
pub const WIN_H: f32 = 820.0;
const LIBRARY_BASE: usize = 10_000;
const PREVIEW_BEZEL_RGB: u32 = 0x202124;
const IDLE_RECLAIM_SECS: u64 = 120;
const COLD_SHOW_TIMEOUT_MS: u64 = 3500;

// Windows 11 DWM attributes (no-op safely on Windows 10)
const DWMWA_CLOAK: u32 = 13;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenStateJson {
    system_version: u64,
    system_error: bool,
    fallback: bool,
    id: String,
    name: String,
    package_id: String,
    reason: String,
    w: i32,
    h: i32,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryItemJson {
    id: String,
    name: String,
    description: String,
    version: u32,
    latest_version: u32,
    update_available: bool,
    custom_image: bool,
    editable: bool,
    size: u64,
    removable: bool,
    installed: bool,
    builtin: bool,
    official: bool,
    download_done: Option<u64>,
    download_total: Option<u64>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ForecastJson {
    temp: f32,
    kind: u8,
    age_minutes: i64,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdaterJson {
    status: String,
    detail: String,
    button: String,
    busy: bool,
    has_update: bool,
}

#[derive(Clone, PartialEq, Serialize)]
struct SceneJson {
    mode: u8,
    pick: u8,
    season: u8,
    kind: u8,
    hour: Option<f32>,
    absolute_hour: bool,
    weather_override: bool,
    phase: Option<f32>,
    date: Option<String>,
    day: u32,
    package: String,
    frozen_water: bool,
    custom_tint: bool,
    custom_sky: bool,
    glass_drops: GlassDropsOverride,
    modified: bool,
}

impl From<&Scene> for SceneJson {
    fn from(s: &Scene) -> Self {
        Self {
            mode: s.mode,
            pick: s.pick,
            season: s.season,
            kind: s.kind,
            hour: s.hour,
            absolute_hour: s.absolute_hour,
            weather_override: s.weather_override,
            phase: s.phase,
            date: s.date.map(|d| d.to_string()),
            day: s.day,
            package: s.package.clone(),
            frozen_water: s.frozen_water,
            custom_tint: !s.custom_no_tint,
            custom_sky: s.custom_sky,
            glass_drops: s.glass_drops,
            modified: s.modified(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkshopFallbackJson {
    requested: usize,
    base: usize,
    overcast: Option<usize>,
    mist: Option<usize>,
    night: Option<usize>,
}

fn workshop_fallback_rows(mask: u32) -> Vec<WorkshopFallbackJson> {
    // Use the exact renderer's source resolver, not another interpretation
    // of absent images. Snow only lists the real available anchor cells.
    let season_rows = (0..4).map(|season| (season, gpu::v7_base_source(mask, season)));
    let snow_rows = [10, 11, 4]
        .into_iter()
        .filter(|&slot| mask & (1 << slot) != 0)
        .map(|slot| (slot, slot));
    season_rows
        .chain(snow_rows)
        .map(|(requested, base)| {
            let [overcast, mist, night] = gpu::v7_cell_sources(mask, base);
            WorkshopFallbackJson {
                requested,
                base,
                overcast,
                mist,
                night,
            }
        })
        .collect()
}

#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkshopJson {
    name: String,
    size: usize,
    slots: Vec<usize>,
    discrete: bool,
    schedule: [u32; 4],
    replacing: bool,
    revision: u64,
    fallbacks: Vec<WorkshopFallbackJson>,
    fallback_description: String,
    apply_trial: bool,
    effects: pack::SceneEffects,
}
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiStateJson {
    onboarding: bool,
    settings_error: bool,
    mountain_pending: bool,
    recovery_error: String,
    fallback_location: Option<City>,
    version: String,
    scenes_dir: String,
    window_maximized: bool,
    active_monitor_index: usize,
    screens: Vec<ScreenStateJson>,
    paused: bool,
    always: bool,
    independent: bool,
    scene: Option<SceneJson>,
    live_package: String,
    package_name: String,
    has_candidate: bool,
    loading: bool,
    applying: bool,
    library: Vec<LibraryItemJson>,
    catalog_busy: bool,
    city: Option<City>,
    forecast: Option<ForecastJson>,
    weather_manual: bool,
    declared_location: bool,
    fallback_city: bool,
    supports_frozen: bool,
    frozen_water: bool,
    is_custom_image: bool,
    custom_sky_available: bool,
    scene_effects: pack::SceneEffects,
    scene_has_weather_mask: bool,
    scene_has_glass_mask: bool,
    workshop: Option<WorkshopJson>,
    weather_tag: String,
    net_status: String,
    net_busy: bool,
    city_results: Vec<City>,
    fps: u32,
    scale: u32,
    battery: bool,
    battery_full: bool,
    icon_weather: bool,
    taskbar_weather: bool,
    sync_accent: bool,
    autorun: bool,
    disable_update_check: bool,
    updater: Option<UpdaterJson>,
    favorites: Vec<SceneJson>,
    toast_seq: u64,
    toast_message: String,
    cover_rev: u64,
    resume_seq: u64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum WebAction {
    PreviewOnboarding {
        tint: bool,
        sky: bool,
    },
    CompleteOnboarding {
        tint: bool,
        sky: bool,
        icons: bool,
        taskbar: bool,
        city: Option<City>,
    },
    RecoverSettings {
        reset: bool,
    },
    RetrySource,
    SetFallback {
        index: usize,
    },
    Ready,
    FirstPaint,
    WindowDrag,
    WindowResize {
        edge: String,
    },
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    PreviewSlot {
        visible: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: f32,
    },
    SelectWallpaper {
        id: String,
    },
    DownloadWallpaper {
        id: String,
    },
    CancelDownload,
    ApplyDraft,
    CancelDraft,
    ImportWallpaper,
    ImportCustomImage,
    EditWorkshop {
        id: String,
    },
    SaveWorkshopAs,
    SetWorkshopTrial {
        apply: bool,
    },
    ExportWorkshop {
        id: String,
    },
    WorkshopSlot {
        slot: usize,
    },
    RemoveWorkshopSlot {
        slot: usize,
        #[serde(default)]
        cascade: bool,
    },
    WorkshopMeta {
        name: String,
        discrete: bool,
        schedule: [u32; 4],
        #[serde(default)]
        effects: Option<pack::SceneEffects>,
    },
    SetCustomEffects {
        #[serde(default, rename = "customTint")]
        custom_tint: Option<bool>,
        #[serde(default, rename = "customSky")]
        custom_sky: Option<bool>,
        #[serde(default, rename = "glassDrops")]
        glass_drops: Option<GlassDropsOverride>,
    },
    RemoveWallpaper {
        id: String,
    },
    RefreshCatalog,
    SetMode {
        mode: u8,
        #[serde(default)]
        reshuffle: bool,
    },
    SetHour {
        hour: Option<f32>,
    },
    SetSeason {
        season: u8,
        #[serde(default, rename = "frozenWater")]
        frozen_water: bool,
    },
    SetWeather {
        kind: u8,
    },
    ApplyPreset {
        index: usize,
    },
    RandomPreset,
    ResetLive,
    SetPhase {
        phase: Option<f32>,
    },
    SetCycle {
        day: u32,
    },
    SetDate {
        date: String,
    },
    ToggleFavorite,
    ApplyFavorite {
        index: usize,
    },
    RemoveFavorite {
        index: usize,
    },
    SearchCity {
        query: String,
    },
    SelectCity {
        index: usize,
    },
    RefreshWeather,
    SetWeatherFollow {
        follow: bool,
    },
    RestoreSceneLocation,
    ClearFallbackCity,
    SelectMonitor {
        index: usize,
    },
    SetIndependent {
        independent: bool,
    },
    SetAlways {
        always: bool,
    },
    TogglePause,
    SetFps {
        fps: u32,
    },
    SetScale {
        scale: u32,
    },
    SetBatteryLimit {
        limit: bool,
    },
    SetIconWeather {
        enabled: bool,
    },
    SetTaskbarWeather {
        enabled: bool,
    },
    SetSyncAccent {
        enabled: bool,
    },
    SetAutorun {
        enabled: bool,
    },
    SetAutoUpdate {
        enabled: bool,
    },
    UpdateAction,
}

#[derive(Clone, Copy, PartialEq)]
struct PreviewSlot {
    visible: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
}

impl Default for PreviewSlot {
    fn default() -> Self {
        Self {
            visible: true,
            x: 38,
            y: 76,
            w: 472,
            h: 266,
            radius: 4.0,
        }
    }
}

pub unsafe fn choose(h: HWND, items: &[(usize, &str)]) -> usize {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    choose_at(h, items, pt)
}

unsafe fn choose_at(h: HWND, items: &[(usize, &str)], pt: POINT) -> usize {
    let menu = CreatePopupMenu();
    for &(id, title) in items {
        AppendMenuW(
            menu,
            if id == 0 { MF_SEPARATOR } else { MF_STRING },
            id,
            w(title).as_ptr(),
        );
    }
    SetForegroundWindow(h);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        h,
        null(),
    ) as usize;
    DestroyMenu(menu);
    PostMessageW(h, WM_NULL, 0, 0);
    id
}

pub unsafe fn options(h: HWND, base: usize, titles: &[&str]) -> usize {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    options_at(h, base, titles, pt)
}

unsafe fn options_at(h: HWND, base: usize, titles: &[&str], pt: POINT) -> usize {
    choose_at(
        h,
        &titles
            .iter()
            .enumerate()
            .map(|(i, s)| (base + i, *s))
            .collect::<Vec<_>>(),
        pt,
    )
}

pub unsafe fn autorun(toggle: bool) -> bool {
    let key = w(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = w("Atmosphere Desktop");
    let mut size = 0;
    let enabled = RegGetValueW(
        HKEY_CURRENT_USER,
        key.as_ptr(),
        name.as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        null_mut(),
        &mut size,
    ) == 0;
    if toggle {
        let mut k = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut k,
            null_mut(),
        ) != 0
        {
            alert("无法修改开机启动");
            return enabled;
        }
        let rc = if enabled {
            RegDeleteValueW(k, name.as_ptr())
        } else {
            let path = w(&format!(
                "\"{}\"",
                std::env::current_exe().unwrap().display()
            ));
            RegSetValueExW(
                k,
                name.as_ptr(),
                0,
                REG_SZ,
                path.as_ptr().cast(),
                (path.len() * 2) as _,
            )
        };
        RegCloseKey(k);
        if rc != 0 {
            alert("写入开机启动设置失败")
        } else {
            return !enabled;
        }
    }
    enabled
}

#[cfg(test)]
fn cycle_label(mode: u8, day: u32) -> String {
    match (mode, day) {
        (1, n) => format!("每轮 {} 分钟", n.max(60) / 60),
        (3, 0) => "仅手动切换".into(),
        (3, 30) => "每 30 秒".into(),
        (3, n) => format!("每 {} 分钟", n / 60),
        (_, 0) => "停止轮播".into(),
        (_, n) => format!("一天 {} 分钟", n / 60),
    }
}

#[cfg(test)]
fn time_title(scene: &Scene) -> String {
    if scene.day > 0 {
        return cycle_label(scene.mode, scene.day);
    }
    if scene.mode == 3 {
        return "随机".into();
    }
    if scene.mode == 1 {
        return "随季节流转".into();
    }
    match scene.solar_pick() {
        0 => scene
            .hour
            .map(|h| format!("{:02}:00", h as u32))
            .unwrap_or_else(|| "自动".into()),
        1 | 11 | 16 => "日出".into(),
        19 => "日出后 48 分".into(),
        12 => "日落前 28 分".into(),
        5 | 10 | 15 | 20 => "日落后 2 小时".into(),
        _ => "正午".into(),
    }
}

#[cfg(test)]
fn scene_title(sc: &Scene) -> String {
    if sc.mode == 2 && sc.season == 4 && sc.frozen_water {
        return "冬季 · 冻河".into();
    }
    let name = if sc.pick > 0 {
        PICKS[sc.pick.min(20) as usize - 1]
    } else {
        MODES[sc.mode.min(3) as usize]
    };
    format!("{name}{}", if sc.modified() { " · 已调整" } else { "" })
}

unsafe fn set_cloaked(h: HWND, cloak: bool) {
    let val: u32 = if cloak { 1 } else { 0 };
    let _ = DwmSetWindowAttribute(h, DWMWA_CLOAK, (&val as *const u32).cast(), 4);
}

fn apply_dwm_style(h: HWND) {
    unsafe {
        let dark: u32 = 0;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const u32).cast(),
            4,
        );
        let corner: u32 = 2; // DWMWCP_ROUND (8px Win11 rounded corners)
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            4,
        );
        let bdr: u32 = 0x00DCDCDC; // Subtle Win11 light border
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&bdr as *const u32).cast(), 4);
        let backdrop: u32 = 2; // DWMSBT_MAINWINDOW (Win11 Mica; safely ignored on Win10)
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const u32).cast(),
            4,
        );
        let margins = MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 1,
            cyBottomHeight: 0,
        };
        let _ = DwmExtendFrameIntoClientArea(h, &margins);
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub type Thumbnails = Rc<[Option<Thumbnail>]>;
pub type PreparedScene = (gpu::Layers, Thumbnails);

#[cfg(test)]
fn thumbnail(thumbs: &[Option<Thumbnail>], role: usize) -> Option<&Thumbnail> {
    let get = |i: usize| thumbs.get(i).and_then(Option::as_ref);
    get(role)
        .or_else(|| match role {
            4 => [12, 13, 10, 11, 14, 15, 16, 17].into_iter().find_map(get),
            6 => get(20),
            3 => get(19),
            _ => None,
        })
        .or_else(|| thumbs.iter().flatten().next())
}

pub unsafe fn prepare_scene(gpu: &gpu::Renderer, bytes: &[u8]) -> Result<PreparedScene, String> {
    prepare_scene_variant(gpu, bytes, false)
}
pub unsafe fn prepare_scene_variant(
    gpu: &gpu::Renderer,
    bytes: &[u8],
    frozen: bool,
) -> Result<PreparedScene, String> {
    let mut thumbs: Vec<_> = (0..pack::PARTS).map(|_| None).collect();
    let layers = gpu.prepare_layers_variant(bytes, frozen, |i, w, h, rgba| {
        if pack::is_color_layer(i) {
            thumbs[i] = Some(Thumbnail::sample(w, h, rgba));
        }
    })?;
    Ok((layers, thumbs.into()))
}
pub unsafe fn prepare_scene_for_cfg(
    gpu: &gpu::Renderer,
    bytes: &[u8],
    backing_data: pack::BackingData,
    scene: &Scene,
    cfg: &Config,
    frozen: bool,
) -> Result<PreparedScene, String> {
    let (outer, primary) = pack::parse(bytes)?;
    let ice = if frozen {
        pack::frozen_package(bytes, &outer)
    } else {
        None
    };
    let meta = gpu::SceneMeta::new(bytes, &outer, ice.is_some());
    let (selected, m, layers) = if let Some(ice) = ice {
        let (m, layers) = pack::parse(ice)?;
        (ice, m, layers)
    } else {
        (bytes, outer, primary)
    };
    let backing = pack::SceneBacking::build(bytes, selected, &m, &layers, backing_data.clone());
    let (layer_mask, depth_mask) = gpu::initial_masks_for_scene(
        scene,
        cfg,
        &meta,
        m.format,
        backing.available_layers(),
        backing.available_depths(),
    );
    let mut thumbs: Vec<_> = (0..pack::PARTS).map(|_| None).collect();
    let layers = gpu.prepare_layers_masked(
        bytes,
        backing_data,
        frozen,
        layer_mask,
        depth_mask,
        |i, w, h, rgba| {
            if pack::is_color_layer(i) {
                thumbs[i] = Some(Thumbnail::sample(w, h, rgba));
            }
        },
    )?;
    Ok((layers, thumbs.into()))
}

#[test]
fn sparse_thumbnails_keep_their_layer_roles() {
    let mut slots: Vec<_> = (0..pack::PARTS).map(|_| None).collect();
    for i in [1, 3, 6, 14] {
        slots[i] = Some(Thumbnail::sample(1, 1, &[i as u8, 0, 0, 255]));
    }
    for (role, i) in [(1, 1), (3, 3), (6, 6), (4, 14)] {
        assert!(thumbnail(&slots, role) == slots[i].as_ref());
    }
}

#[derive(Clone)]
struct WorkshopOrigin {
    // None means a new local work, not an overwrite.
    previous: Option<(String, usize, u32)>,
    apply_trial: bool,
}

fn workshop_apply_scene(live: &Scene, trial: &Scene, apply_trial: bool) -> Scene {
    let mut next = if apply_trial {
        trial.clone()
    } else {
        live.clone()
    };
    // Preview environment changes are not silently persisted. Artwork and
    // its two actual effects do commit; workshops have no frozen variation.
    next.package = trial.package.clone();
    next.custom_no_tint = trial.custom_no_tint;
    next.custom_sky = trial.custom_sky;
    next.glass_drops = trial.glass_drops;
    next.frozen_water = false;
    next
}
struct PhotoRequest {
    screen_id: String,
    scene: Scene,
    origin: WorkshopOrigin,
    work: Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>,
}

pub struct Draft {
    pub scene: Scene,
    effects_edited: bool,
    screen: String,
    name: String,
    device: usize,
    import: Option<std::sync::Arc<[u8]>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadKind {
    Preview,
    Variant,
    Apply,
}
struct LoadTarget {
    index: usize,
    monitor: String,
    device: usize,
    builder: Option<gpu::SceneUpload>,
    ready: Option<PreparedScene>,
}
impl LoadTarget {
    fn new(index: usize, s: &Screen) -> Self {
        Self {
            index,
            monitor: s.mon.id.clone(),
            device: s.gpu.device_key(),
            builder: None,
            ready: None,
        }
    }
    fn valid(&self, list: &[Screen]) -> bool {
        list.get(self.index)
            .is_some_and(|s| s.mon.id == self.monitor && s.gpu.device_key() == self.device)
    }
}
enum UploadPacket {
    Layer {
        index: usize,
        w: u32,
        h: u32,
        pixels: Vec<u8>,
        next: usize,
    },
    Finish {
        depth: gpu::DepthMaps,
        thumbs: Thumbnails,
        next: usize,
    },
}
struct ActiveLoad {
    kind: LoadKind,
    session: loader::Session,
    targets: Vec<LoadTarget>,
    source: Option<loader::Source>,
    packet: Option<UploadPacket>,
}
struct LoadResult {
    source: loader::Source,
    scenes: Vec<(usize, PreparedScene)>,
}
impl ActiveLoad {
    fn new(
        worker: &loader::Worker,
        kind: LoadKind,
        request: loader::Request,
        targets: Vec<LoadTarget>,
    ) -> Self {
        Self {
            kind,
            session: worker.start(request),
            targets,
            source: None,
            packet: None,
        }
    }
    // One target texture upload per event-loop iteration, never wait for CPU.
    unsafe fn poll(&mut self, list: &[Screen]) -> Result<Option<LoadResult>, String> {
        if self.targets.iter().any(|t| !t.valid(list)) {
            return Err("显示器已变更，请重新选择壁纸".into());
        }
        if self.packet.is_none() {
            match self.session.poll() {
                Ok(loader::Event::Begin {
                    format,
                    exposure,
                    name,
                    source,
                    backing,
                }) => {
                    for t in &mut self.targets {
                        let mut building = gpu::SceneUpload::new(format, exposure, name.clone());
                        building.bind_meta(source.meta().ok_or("场景来源元数据缺失")?);
                        building.bind_backing(backing.clone());
                        t.builder = Some(building);
                        t.ready = None
                    }
                    self.source = Some(source);
                    return Ok(None);
                }
                Ok(loader::Event::Layer {
                    index,
                    w,
                    h,
                    pixels,
                }) => {
                    self.packet = Some(UploadPacket::Layer {
                        index,
                        w,
                        h,
                        pixels,
                        next: 0,
                    })
                }
                Ok(loader::Event::Done { depth, thumbs }) => {
                    self.packet = Some(UploadPacket::Finish {
                        depth,
                        thumbs: thumbs.into(),
                        next: 0,
                    })
                }
                Ok(loader::Event::Failed(e)) => return Err(e),
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(None),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err("场景加载意外中断".into());
                }
            }
        }
        let packet = self.packet.as_mut().unwrap();
        match packet {
            UploadPacket::Layer {
                index,
                w,
                h,
                pixels,
                next,
            } => {
                let t = &mut self.targets[*next];
                t.builder.as_mut().ok_or("场景图层顺序错误")?.layer(
                    &list[t.index].gpu,
                    *index,
                    *w,
                    *h,
                    pixels,
                )?;
                *next += 1;
                if *next == self.targets.len() {
                    self.packet = None
                }
            }
            UploadPacket::Finish {
                depth,
                thumbs,
                next,
            } => {
                let t = &mut self.targets[*next];
                let layers = t
                    .builder
                    .take()
                    .ok_or("场景组装未开始")?
                    .finish(&list[t.index].gpu, depth.clone())?;
                t.ready = Some((layers, thumbs.clone()));
                *next += 1;
                if *next == self.targets.len() {
                    let source = self.source.take().ok_or("场景来源缺失")?;
                    let scenes = self
                        .targets
                        .iter_mut()
                        .map(|t| (t.index, t.ready.take().unwrap()))
                        .collect();
                    return Ok(Some(LoadResult { source, scenes }));
                }
            }
        }
        Ok(None)
    }
}

#[derive(Clone)]
struct Wallpaper {
    id: String,
    name: String,
    description: String,
    version: u32,
    latest_version: u32,
    update_available: bool,
    custom_image: bool,
    size: u64,
    removable: bool,
    installed: bool,
    builtin: bool,
    official: Option<crate::catalog::OfficialScene>,
}

pub struct Panel {
    pub h: HWND,
    pub index: usize,
    pub preview: Option<gpu::Renderer>,
    pub candidate: Option<Draft>,
    pub worker: loader::Worker,
    pending_load: Option<ActiveLoad>,
    photo_load: Option<(
        String,
        Scene,
        WorkshopOrigin,
        std::sync::mpsc::Receiver<Result<Vec<u8>, String>>,
    )>,
    photo_cancelled: bool,
    photo_next: Option<PhotoRequest>,
    workshop: Option<WorkshopOrigin>,
    workshop_json: Option<WorkshopJson>,
    draft_cover_change: u64,
    prepared_preview: Option<PreparedScene>,
    preview_source: Option<loader::Source>,
    preview_variant_target: Option<bool>,
    preview_variant_failed: Option<bool>,
    library: Vec<Wallpaper>,
    library_files: CatalogFiles,
    official_catalog: Vec<crate::catalog::OfficialScene>,
    catalog_sync: crate::catalog::CatalogSync,
    downloader: crate::catalog::SceneDownloader,
    pub onboarding_preview: Option<(bool, bool)>,
    recovery_attempted: bool,
    restoring: bool,
    recovery_error: String,
    download_target: Option<String>,
    cover_prefetch: Option<std::sync::mpsc::Receiver<()>>,
    cover_rev: u64,
    pub sim: Simulation,
    pub transition: Option<Instant>,
    pub last: Instant,
    // Geocoding only. Live weather requests use the main-loop keyed scheduler.
    pub net: Network,
    pub weather_refresh: Option<City>,
    pub weather_status: String,
    pub updater: crate::update::Updater,
    city_results: Vec<City>,
    thumbs: Thumbnails,
    preview_pending: bool,
    preview_slot: PreviewSlot,
    dpi: i32,
    webview: WebViewHost,
    snap: UiStateJson,
    state_dirty: bool,
    toast_seq: u64,
    toast_message: String,
    resume_seq: u64,
    pending_show: Option<Instant>,
    idle_reclaim_at: Option<Instant>,
    geometry_applied: bool,
    normal_rect: Option<RECT>,
    want_maximized: bool,
    in_size_move: bool,
    resized_during_move: bool,
}

impl Panel {
    unsafe fn size_window(h: HWND, dpi: i32, suggested: Option<&RECT>) -> i32 {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let monitor = match suggested {
            Some(r) => MonitorFromRect(r, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST),
        };
        let mut scale = dpi;
        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let area = info.rcWork;
            let aw = area.right - area.left;
            let ah = area.bottom - area.top;
            scale = dpi
                .min(aw * 96 / WIN_W as i32)
                .min(ah * 96 / WIN_H as i32)
                .max(1);
            let w_px = (WIN_W * scale as f32 / 96.0).round() as i32;
            let h_px = (WIN_H * scale as f32 / 96.0).round() as i32;
            let dx = (aw - w_px).max(0);
            let dy = (ah - h_px).max(0);
            let x = suggested.map_or(area.left + dx / 2, |r| {
                r.left.clamp(area.left, area.left + dx)
            });
            let y = suggested.map_or(area.top + dy / 2, |r| r.top.clamp(area.top, area.top + dy));
            SetWindowPos(h, null_mut(), x, y, w_px, h_px, flags);
        } else {
            flags |= SWP_NOMOVE;
            let w_px = (WIN_W * scale as f32 / 96.0).round() as i32;
            let h_px = (WIN_H * scale as f32 / 96.0).round() as i32;
            SetWindowPos(h, null_mut(), 0, 0, w_px, h_px, flags);
        }
        scale
    }

    pub unsafe fn new(h: HWND) -> Self {
        apply_dwm_style(h);
        let dpi = Self::size_window(h, GetDpiForWindow(h).max(96) as i32, None);
        let px = |n: f32| (n * dpi as f32 / 96.0).round() as i32;
        let _preview_h = CreateWindowExW(
            0,
            w("AtmosphereLayer").as_ptr(),
            w("").as_ptr(),
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
            0,
            0,
            px(472.0),
            px(266.0),
            h,
            80 as _,
            GetModuleHandleW(null()),
            null(),
        );

        let mut panel = Self {
            h,
            index: 0,
            preview: None,
            candidate: None,
            worker: loader::Worker::new(),
            pending_load: None,
            photo_load: None,
            photo_cancelled: false,
            photo_next: None,
            workshop: None,
            workshop_json: None,
            draft_cover_change: 0,
            prepared_preview: None,
            preview_source: None,
            preview_variant_target: None,
            preview_variant_failed: None,
            library: Vec::new(),
            library_files: Vec::new(),
            official_catalog: crate::catalog::initial_catalog(),
            catalog_sync: crate::catalog::CatalogSync::new(),
            downloader: crate::catalog::SceneDownloader::new(),
            onboarding_preview: None,
            recovery_attempted: false,
            restoring: false,
            recovery_error: String::new(),
            download_target: None,
            cover_prefetch: None,
            cover_rev: 1,
            sim: Simulation::default(),
            transition: None,
            last: Instant::now(),
            net: Network::new(),
            weather_refresh: None,
            weather_status: String::new(),
            updater: crate::update::Updater::new(),
            city_results: Vec::new(),
            thumbs: Rc::default(),
            preview_pending: true,
            preview_slot: PreviewSlot::default(),
            dpi,
            webview: WebViewHost::new(h, WEB_MSG),
            snap: UiStateJson::default(),
            state_dirty: true,
            toast_seq: 0,
            toast_message: String::new(),
            resume_seq: 0,
            pending_show: None,
            idle_reclaim_at: None,
            geometry_applied: false,
            normal_rect: None,
            want_maximized: false,
            in_size_move: false,
            resized_during_move: false,
        };
        panel.sync_preview_window();
        panel
    }

    pub fn invalidate(&mut self) {
        self.state_dirty = true;
    }

    pub fn dpi(&self) -> i32 {
        self.dpi
    }

    pub fn pending_show(&self) -> bool {
        self.pending_show.is_some()
    }

    pub fn preview_active(&self) -> bool {
        unsafe {
            IsWindowVisible(self.h) != 0
                && IsIconic(self.h) == 0
                && self.pending_show.is_none()
                && !self.in_size_move
                && !self.resized_during_move
                && self.preview_slot.visible
                && self.preview_slot.w >= 8
                && self.preview_slot.h >= 8
        }
    }

    pub unsafe fn begin_size_move(&mut self) {
        self.in_size_move = true;
        self.resized_during_move = false;
    }

    pub unsafe fn end_size_move(&mut self) {
        let was_resized = self.resized_during_move;
        self.in_size_move = false;
        self.resized_during_move = false;
        if IsZoomed(self.h) == 0 && IsIconic(self.h) == 0 {
            let mut rc = RECT::default();
            if GetWindowRect(self.h, &mut rc) != 0
                && rc.right - rc.left >= 300
                && rc.bottom - rc.top >= 240
            {
                self.normal_rect = Some(rc);
            }
        }
        if was_resized {
            self.resume_seq = self.resume_seq.wrapping_add(1);
            self.state_dirty = true;
        }
        self.sync_preview_window();
    }

    pub unsafe fn on_resize(&mut self, w: i32, h: i32) {
        if self.in_size_move {
            self.resized_during_move = true;
            let preview_h = GetDlgItem(self.h, 80);
            if !preview_h.is_null() {
                ShowWindow(preview_h, SW_HIDE);
            }
        }
        self.webview.resize(w, h);
        self.state_dirty = true;
    }

    unsafe fn apply_window_geometry(&mut self, cfg: &Config) {
        if self.geometry_applied {
            return;
        }
        self.geometry_applied = true;
        if let Some(ws) = &cfg.window
            && ws.w >= 400
            && ws.h >= 300
        {
            let saved = RECT {
                left: ws.x,
                top: ws.y,
                right: ws.x + ws.w,
                bottom: ws.y + ws.h,
            };
            let mon = MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let (x, y, w_px, h_px) = if GetMonitorInfoW(mon, &mut info) != 0 {
                let area = info.rcWork;
                let aw = (area.right - area.left).max(400);
                let ah = (area.bottom - area.top).max(300);
                let min_w = (920.0 * self.dpi as f32 / 96.0).round() as i32;
                let min_h = (600.0 * self.dpi as f32 / 96.0).round() as i32;
                let w_px = ws.w.clamp(min_w.min(aw), aw);
                let h_px = ws.h.clamp(min_h.min(ah), ah);
                let x = ws.x.clamp(area.left, (area.right - w_px).max(area.left));
                let y = ws.y.clamp(area.top, (area.bottom - h_px).max(area.top));
                (x, y, w_px, h_px)
            } else {
                (ws.x, ws.y, ws.w, ws.h)
            };
            SetWindowPos(
                self.h,
                null_mut(),
                x,
                y,
                w_px,
                h_px,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            self.dpi = GetDpiForWindow(self.h).max(96) as i32;
            self.normal_rect = Some(RECT {
                left: x,
                top: y,
                right: x + w_px,
                bottom: y + h_px,
            });
            self.want_maximized = ws.maximized;
        } else {
            self.dpi = Self::size_window(self.h, GetDpiForWindow(self.h).max(96) as i32, None);
            let mut rc = RECT::default();
            if GetWindowRect(self.h, &mut rc) != 0 {
                self.normal_rect = Some(rc);
            }
            self.want_maximized = false;
        }
    }

    pub unsafe fn capture_window_state(&mut self, cfg: &mut Config) -> bool {
        if !self.geometry_applied || IsIconic(self.h) != 0 {
            return false;
        }
        let maximized = IsZoomed(self.h) != 0;
        if !maximized {
            let mut rc = RECT::default();
            if GetWindowRect(self.h, &mut rc) != 0
                && rc.right - rc.left >= 400
                && rc.bottom - rc.top >= 300
            {
                self.normal_rect = Some(rc);
            }
        }
        let Some(r) = self.normal_rect else {
            return false;
        };
        let next = WindowState {
            x: r.left,
            y: r.top,
            w: (r.right - r.left).max(400),
            h: (r.bottom - r.top).max(300),
            maximized,
        };
        self.want_maximized = maximized;
        if cfg.window.as_ref() != Some(&next) {
            cfg.window = Some(next);
            true
        } else {
            false
        }
    }

    unsafe fn reveal_window(&mut self) {
        self.pending_show = None;
        if self.want_maximized {
            ShowWindow(self.h, SW_SHOWMAXIMIZED);
        } else if IsWindowVisible(self.h) == 0 {
            ShowWindow(self.h, SW_SHOWNORMAL);
        }
        set_cloaked(self.h, false);
        SetForegroundWindow(self.h);
        let mut rc = RECT::default();
        GetClientRect(self.h, &mut rc);
        self.webview.resize(rc.right, rc.bottom);
        self.sync_preview_window();
        self.state_dirty = true;
    }

    pub unsafe fn poll_lifecycle(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        if let Some(since) = self.pending_show {
            let deadline = since + Duration::from_millis(COLD_SHOW_TIMEOUT_MS);
            if now >= deadline {
                self.reveal_window();
            } else {
                next = Some(deadline);
            }
        }
        if let Some(deadline) = self.idle_reclaim_at {
            if IsWindowVisible(self.h) != 0 || self.pending_show.is_some() {
                self.idle_reclaim_at = None;
            } else if now >= deadline {
                self.webview.close();
                self.preview_slot = PreviewSlot::default();
                self.idle_reclaim_at = None;
            } else {
                next = Some(next.map_or(deadline, |cur| cur.min(deadline)));
            }
        }
        next
    }

    pub unsafe fn handle_dpi_changed(&mut self, new_dpi: i32, rect: *const RECT) {
        self.dpi = new_dpi.max(96);
        if let Some(r) = rect.as_ref() {
            SetWindowPos(
                self.h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        apply_dwm_style(self.h);
        let mut rc = RECT::default();
        GetClientRect(self.h, &mut rc);
        self.webview.resize(rc.right, rc.bottom);
        self.state_dirty = true;
    }

    unsafe fn sync_preview_window(&mut self) {
        let preview_h = GetDlgItem(self.h, 80);
        if preview_h.is_null() {
            return;
        }
        let slot = self.preview_slot;
        let can_show = IsWindowVisible(self.h) != 0
            && IsIconic(self.h) == 0
            && self.pending_show.is_none()
            && !self.in_size_move
            && !self.resized_during_move;
        if can_show && slot.visible && slot.w >= 8 && slot.h >= 8 {
            // Clear any legacy Win32 region: hardware HLSL previewPS handles antialiased corners.
            SetWindowRgn(preview_h, null_mut(), 0);
            if let Some(preview) = self.preview.as_mut() {
                if preview
                    .resize_preview(slot.w as u32, slot.h as u32)
                    .is_err()
                {
                    self.preview = None;
                    self.preview_pending = true;
                } else {
                    let _ = preview.set_preview_corners(PREVIEW_BEZEL_RGB, slot.radius);
                }
            }
            SetWindowPos(
                preview_h,
                HWND_TOP,
                slot.x,
                slot.y,
                slot.w,
                slot.h,
                SWP_NOACTIVATE,
            );
            ShowWindow(
                preview_h,
                if self.preview.is_some() {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        } else {
            ShowWindow(preview_h, SW_HIDE);
        }
    }

    fn notify(&mut self, msg: &str) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast_message = msg.to_owned();
        self.state_dirty = true;
    }

    pub fn set_city_results(&mut self, cities: Vec<City>) {
        if cities.is_empty() {
            self.net.status = "没有匹配的城市".into();
        } else {
            self.net.status.clear();
        }
        self.city_results = cities;
        self.state_dirty = true;
    }

    pub fn take_web_messages(&self) -> Vec<String> {
        self.webview.take_messages()
    }

    pub unsafe fn status(&mut self, cfg: &Config, list: &[Screen], paused: bool) -> bool {
        if self.webview.take_failed() {
            alert("无法初始化设置界面：请确认系统已安装 Microsoft Edge WebView2 运行时。");
            PostMessageW(self.h, ACTION, 8, 0);
            return false;
        }
        let mut covers_changed = false;
        let current_draft_cover_change = crate::webview::draft_cover_change();
        if current_draft_cover_change != self.draft_cover_change {
            self.draft_cover_change = current_draft_cover_change;
            self.cover_rev = self.cover_rev.wrapping_add(1);
            covers_changed = true;
        }
        if let Some(rx) = &self.cover_prefetch {
            while rx.try_recv().is_ok() {
                covers_changed = true;
                self.cover_rev = self.cover_rev.wrapping_add(1);
            }
        }
        if covers_changed {
            self.state_dirty = true;
        }
        let idx = self.index.min(list.len().saturating_sub(1));
        self.index = idx;
        let id = &list[idx].mon.id;
        let sc = self
            .candidate
            .as_ref()
            .map_or_else(|| cfg.scene(id).clone(), |d| d.scene.clone());

        let layers = if self.candidate.is_some() {
            self.draft_layers()
        } else {
            Some(&list[idx].gpu.layers)
        };
        let location = layers.and_then(|l| l.location.clone());
        let city = cfg.effective_city(location.as_ref());
        let forecast = city.and_then(|c| cfg.forecast_for(c));
        let supports_frozen = layers.is_some_and(|l| l.supports_frozen);
        let frozen_water = layers.is_some_and(|l| l.frozen_water);
        let is_custom_image = layers.is_some_and(|l| l.rules.modern);
        let custom_sky_available = sc.package == pack::SYSTEM
            || layers.is_some_and(|l| l.single_image) && !list[idx].wallpaper.fallback;
        let scene_effects = layers.map_or_else(pack::SceneEffects::default, |l| l.effects);
        let scene_has_weather_mask =
            layers.is_some_and(|l| l.available_layers() & (1 << pack::WEATHER) != 0);
        let scene_has_glass_mask =
            layers.is_some_and(|l| l.available_layers() & (1 << pack::GLASS) != 0);
        let declared_location = location.is_some();

        let weather_tag = if sc.mode == 2 || sc.weather_override || sc.kind != 0 && sc.mode != 3 {
            "固定天气"
        } else if sc.mode == 3 || sc.mode == 1 {
            "随机天气"
        } else if city.is_some() {
            match forecast {
                Some(f) if chrono::Utc::now().timestamp().saturating_sub(f.at) < 1800 => "实时预报",
                Some(_) => "本地缓存",
                None => "离线模拟",
            }
        } else {
            "离线模拟"
        }
        .to_string();

        let package_name = self
            .candidate
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| list[idx].gpu.layers.name.clone());

        let mut power = SYSTEM_POWER_STATUS::default();
        let battery = GetSystemPowerStatus(&mut power) != 0 && power.ACLineStatus == 0;

        let library: Vec<LibraryItemJson> = self
            .library
            .iter()
            .map(|entry| {
                let dl = self.downloader.progress(&entry.id);
                LibraryItemJson {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    version: entry.version,
                    latest_version: entry.latest_version,
                    update_available: entry.update_available,
                    custom_image: entry.custom_image,
                    editable: entry.installed
                        && !entry.builtin
                        && entry.official.is_none()
                        && entry.custom_image
                        && (cfg.owns_workshop(&entry.id) || entry.id.starts_with("custom-")),
                    size: entry.size,
                    removable: entry.removable,
                    installed: entry.installed,
                    builtin: entry.builtin,
                    official: entry.official.is_some(),
                    download_done: dl.map(|(d, _)| d),
                    download_total: dl.map(|(_, t)| t),
                }
            })
            .collect();

        let snapshot = UiStateJson {
            onboarding: !cfg.onboarding_complete,
            settings_error: cfg.read_error,
            mountain_pending: cfg.mountain_pending,
            recovery_error: self.recovery_error.clone(),
            fallback_location: cfg.city.clone(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            scenes_dir: scenes_dir().display().to_string(),
            window_maximized: IsZoomed(self.h) != 0,
            active_monitor_index: idx,
            screens: list
                .iter()
                .map(|s| ScreenStateJson {
                    system_version: s.wallpaper.version,
                    system_error: s.wallpaper.failed,
                    fallback: s.wallpaper.fallback,
                    id: s.mon.id.clone(),
                    name: s.gpu.layers.name.clone(),
                    package_id: cfg.scene(&s.mon.id).package.clone(),
                    reason: s.reason.clone(),
                    w: s.mon.rect.right - s.mon.rect.left,
                    h: s.mon.rect.bottom - s.mon.rect.top,
                })
                .collect(),
            paused,
            always: cfg.always,
            independent: cfg.independent,
            scene: Some(SceneJson::from(&sc)),
            live_package: cfg.scene(id).package.clone(),
            package_name,
            has_candidate: self.candidate.is_some(),
            loading: self.load_pending(),
            applying: self.is_applying(),
            library,
            catalog_busy: self.catalog_sync.busy(),
            city: city.cloned(),
            forecast: forecast.map(|f| ForecastJson {
                temp: f.temp,
                kind: f.kind,
                age_minutes: chrono::Utc::now().timestamp().saturating_sub(f.at).max(0) / 60,
            }),
            weather_manual: cfg.weather_manual,
            declared_location,
            fallback_city: cfg.city.is_some(),
            supports_frozen,
            frozen_water,
            is_custom_image,
            custom_sky_available,
            scene_effects,
            scene_has_weather_mask,
            scene_has_glass_mask,
            workshop: self.workshop_json.clone().map(|mut workshop| {
                workshop.fallback_description = if sc.custom_no_tint {
                    "保持当前底图".into()
                } else {
                    "当前晴图程序化调色".into()
                };
                workshop
            }),
            weather_tag,
            net_status: if self.net.status.is_empty() {
                self.weather_status.clone()
            } else {
                self.net.status.clone()
            },
            net_busy: self.net.pending.is_some(),
            city_results: self.city_results.clone(),
            fps: cfg.fps,
            scale: cfg.scale,
            battery,
            battery_full: cfg.battery_full,
            icon_weather: !cfg.disable_icon_weather,
            taskbar_weather: !cfg.disable_taskbar_weather,
            sync_accent: !cfg.disable_accent_sync,
            autorun: autorun(false),
            disable_update_check: cfg.disable_update_check,
            updater: Some(UpdaterJson {
                status: self.updater.status.clone(),
                detail: self.updater.detail.clone(),
                button: self.updater.button().to_owned(),
                busy: self.updater.busy(),
                has_update: self.updater.has_update(),
            }),
            favorites: cfg.favorites.iter().map(SceneJson::from).collect(),
            toast_seq: self.toast_seq,
            toast_message: self.toast_message.clone(),
            cover_rev: self.cover_rev,
            resume_seq: self.resume_seq,
        };

        let changed = covers_changed || self.state_dirty || self.snap != snapshot;
        if changed {
            self.snap = snapshot;
            self.state_dirty = false;
            if let Ok(json) = serde_json::to_string(&self.snap) {
                self.webview.post_state(json);
            }
        }
        changed
    }

    pub unsafe fn refresh(&mut self, screen: &Screen) {
        if self
            .candidate
            .as_ref()
            .is_some_and(|d| d.screen != screen.mon.id || d.device != screen.gpu.device_key())
        {
            self.cancel_draft();
            self.notify("目标显示器已更改，已取消预览");
        }
        self.preview = None;
        if self.candidate.is_none() {
            self.thumbs = screen.thumbs.clone();
        }
        self.preview_pending = true;
        self.sim = Simulation::default();
        self.sync_preview_window();
        self.state_dirty = true;
    }

    pub unsafe fn system_updated(&mut self, screen: &Screen) {
        if self
            .candidate
            .as_ref()
            .is_some_and(|d| d.scene.package == pack::SYSTEM)
        {
            self.prepared_preview = screen.wallpaper.cached.clone();
        } else if self.candidate.is_some() || screen.gpu.layers.scene_id != pack::SYSTEM {
            return;
        }
        if screen.wallpaper.cached.is_none() {
            self.preview = None;
            self.preview_pending = true;
            self.sync_preview_window();
        } else if let Some(preview) = &mut self.preview {
            if let Some((layers, _)) = &screen.wallpaper.cached {
                preview.layers = layers.clone()
            }
        } else {
            self.preview_pending = true
        }
        self.invalidate();
    }
    pub unsafe fn prepare_preview(&mut self, screen: &Screen) -> Result<(), String> {
        if (!screen.gpu.scene_resident()
            || self
                .candidate
                .as_ref()
                .is_some_and(|d| d.scene.package == pack::SYSTEM))
            && self.prepared_preview.is_none()
        {
            return Ok(());
        }
        if !std::mem::take(&mut self.preview_pending) {
            return Ok(());
        }
        let target = GetDlgItem(self.h, 80);
        let mut rect = RECT::default();
        GetClientRect(target, &mut rect);
        let w = rect.right.max(1) as u32;
        let h = rect.bottom.max(1) as u32;
        let mut preview = screen
            .gpu
            .preview(target, w, h)
            .map_err(|e| e.to_string())?;
        if let Some((layers, thumbs)) = &self.prepared_preview {
            preview.layers = layers.clone();
            self.thumbs = thumbs.clone();
        } else {
            self.thumbs = screen.thumbs.clone();
        }
        let _ = preview.set_preview_corners(PREVIEW_BEZEL_RGB, self.preview_slot.radius);
        self.preview = Some(preview);
        self.last = Instant::now();
        self.sync_preview_window();
        self.state_dirty = true;
        Ok(())
    }

    fn reload_library(&mut self) -> Result<(), String> {
        let files = catalog_files()?;
        if !self.library.is_empty()
            && files == self.library_files
            && files.iter().all(|f| f.2.is_some())
        {
            return Ok(());
        }
        let entries = catalog(&files);
        self.library_files = files;

        let mut library = Vec::new();
        let mut prefetch_official = Vec::new();
        for (id, label) in entries {
            let name = label
                .split(" · ")
                .next()
                .unwrap_or(&label)
                .replace("&&", "&");
            let removable = true;
            let official = self
                .official_catalog
                .iter()
                .find(|s| pack::same_scene(&s.id, &id))
                .cloned();
            let local_file = find_scene_file(&id);
            let local_manifest = local_file.as_deref().and_then(read_manifest_header);
            let custom_image = local_manifest
                .as_ref()
                .is_some_and(|m| m.format == pack::CUSTOM_SINGLE_FORMAT);
            let description = official
                .as_ref()
                .map(|o| o.description.clone())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| {
                    if custom_image {
                        "自定义单图壁纸 · 叠加实时天气粒子与桌面交互".into()
                    } else {
                        "本地 .atmos 动态壁纸包".into()
                    }
                });
            let installed_version = local_manifest.as_ref().map(|m| m.version).unwrap_or(0);
            let latest_version = official
                .as_ref()
                .map(|o| o.version)
                .unwrap_or(installed_version);
            let update_available =
                official.is_some() && installed_version > 0 && latest_version > installed_version;
            let size = official
                .as_ref()
                .map(|o| o.size)
                .filter(|&s| s > 0)
                .or_else(|| {
                    local_file
                        .as_deref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| m.len())
                })
                .unwrap_or(0);
            library.push(Wallpaper {
                id,
                name,
                description,
                version: installed_version,
                latest_version,
                update_available,
                custom_image,
                size,
                removable,
                installed: true,
                builtin: false,
                official,
            });
        }
        for scene in &self.official_catalog {
            if library.iter().any(|w| pack::same_scene(&w.id, &scene.id)) {
                continue;
            }
            if crate::catalog::cached_preview_bytes(&scene.id).is_none() {
                prefetch_official.push(scene.clone());
            }
            library.push(Wallpaper {
                id: scene.id.clone(),
                name: scene.name.clone(),
                description: scene.description.clone(),
                version: scene.version,
                latest_version: scene.version,
                update_available: false,
                custom_image: false,
                size: scene.size,
                removable: false,
                installed: false,
                builtin: false,
                official: Some(scene.clone()),
            });
        }

        library.sort_by_key(|w| {
            self.official_catalog
                .iter()
                .position(|e| pack::same_scene(&e.id, &w.id))
                .unwrap_or(usize::MAX)
        });
        library.insert(
            0,
            Wallpaper {
                id: pack::SYSTEM.into(),
                name: "跟随系统壁纸".into(),
                description: "在 Windows 更换图片时自动跟随".into(),
                version: 0,
                latest_version: 0,
                update_available: false,
                custom_image: false,
                size: 0,
                removable: false,
                installed: true,
                builtin: false,
                official: None,
            },
        );
        let (send, recv) = std::sync::mpsc::channel();
        self.cover_prefetch = Some(recv);
        let ids = library.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
        std::thread::spawn(move || {
            crate::webview::sync_cover_files(ids.iter().map(String::as_str));
            if send.send(()).is_err() {
                return;
            }
            for scene in prefetch_official {
                if crate::catalog::fetch_preview(&scene).is_some() {
                    crate::webview::sync_cover_files([scene.id.as_str()]);
                    if send.send(()).is_err() {
                        break;
                    }
                }
            }
        });
        self.library = library;
        self.cover_rev = self.cover_rev.wrapping_add(1);
        self.state_dirty = true;
        Ok(())
    }

    pub unsafe fn cancel_hidden_load(&mut self, screen: &Screen) {
        if self.load_pending() {
            self.cancel_draft();
            self.refresh(screen);
        }
    }

    pub fn release_idle_preview(&mut self) {
        if self.candidate.is_none() && !self.load_pending() {
            self.preview = None;
            self.prepared_preview = None;
            self.preview_pending = true;
        }
    }

    pub fn start_restore_for(
        &self,
        id: String,
        frozen: bool,
        scene: Scene,
        cfg: Config,
    ) -> loader::Session {
        self.worker.start(loader::Request::PackageFor {
            id,
            frozen,
            scene: Box::new(scene),
            cfg: Box::new(cfg),
        })
    }

    pub fn draft_layers(&self) -> Option<&gpu::Layers> {
        self.prepared_preview.as_ref().map(|p| &p.0)
    }

    pub unsafe fn ensure_preview_variant(&mut self, screen: &Screen, frozen: bool) {
        let Some(draft) = &self.candidate else { return };
        let Some(current) = &self.prepared_preview else {
            return;
        };
        if draft.screen != screen.mon.id || draft.device != screen.gpu.device_key() {
            return;
        }
        let desired = current.0.supports_frozen && frozen;
        if self.preview_variant_target != Some(desired) {
            self.preview_variant_failed = None;
            if self
                .pending_load
                .as_ref()
                .is_some_and(|l| l.kind == LoadKind::Variant)
            {
                self.pending_load = None;
            }
        }
        self.preview_variant_target = Some(desired);
        if current.0.frozen_water == desired
            || self.preview_variant_failed == Some(desired)
            || self.pending_load.is_some()
        {
            return;
        }
        let Some(source) = self.preview_source.clone() else {
            return;
        };
        if !source.current() {
            self.preview_variant_failed = Some(desired);
            self.notify("场景文件已更新，请取消后重新选择");
            return;
        }
        self.pending_load = Some(ActiveLoad::new(
            &self.worker,
            LoadKind::Variant,
            loader::Request::ExactFor {
                source: source.with_frozen(desired),
                scene: Box::new(draft.scene.clone()),
                cfg: Box::new(Config::default()),
                extra: Vec::new(),
            },
            vec![LoadTarget::new(self.index, screen)],
        ));
        self.state_dirty = true;
    }

    pub fn load_pending(&self) -> bool {
        self.pending_load.is_some() || self.photo_load.is_some()
    }

    fn is_applying(&self) -> bool {
        self.pending_load
            .as_ref()
            .is_some_and(|x| x.kind == LoadKind::Apply)
    }

    pub fn preview_waiting(&self) -> bool {
        self.candidate.is_some() && self.prepared_preview.is_none()
    }

    pub unsafe fn stream_failed(&mut self, screen: &Screen, error: &str) {
        self.cancel_draft();
        self.refresh(screen);
        self.notify(&format!("场景资源加载失败：{error}"));
    }

    fn cancel_draft(&mut self) {
        self.photo_cancelled = true;
        self.photo_next = None;
        self.pending_load = None;
        self.prepared_preview = None;
        self.preview_source = None;
        self.preview_variant_target = None;
        self.preview_variant_failed = None;
        self.candidate = None;
        self.workshop = None;
        self.workshop_json = None;
        crate::webview::clear_draft_covers();
        self.state_dirty = true;
    }

    unsafe fn stage(
        &mut self,
        screen: &Screen,
        scene: Scene,
        import: Option<Vec<u8>>,
    ) -> Result<(), String> {
        self.cancel_draft();
        self.download_target = None;
        if scene.package == pack::SYSTEM {
            self.prepared_preview = screen.wallpaper.cached.clone();
            self.candidate = Some(Draft {
                scene,
                effects_edited: false,
                screen: screen.mon.id.clone(),
                device: screen.gpu.device_key(),
                name: "跟随系统壁纸".into(),
                import: None,
            });
            self.refresh(screen);
            return Ok(());
        }
        let imported = import.map(std::sync::Arc::<[u8]>::from);
        let name = if let Some(data) = &imported {
            pack::parse(data)?.0.name
        } else {
            self.library
                .iter()
                .find(|x| pack::same_scene(&x.id, &scene.package))
                .map(|x| x.name.clone())
                .unwrap_or_else(|| scene.package.clone())
        };
        let fixed_ice = scene.mode == 2 && scene.season == 4 && scene.frozen_water;
        let req = if let Some(data) = &imported {
            loader::Request::ExactFor {
                source: loader::Source::imported(data.clone()).with_frozen(fixed_ice),
                scene: Box::new(scene.clone()),
                cfg: Box::new(Config::default()),
                extra: Vec::new(),
            }
        } else {
            loader::Request::PackageFor {
                id: scene.package.clone(),
                frozen: fixed_ice,
                scene: Box::new(scene.clone()),
                cfg: Box::new(Config::default()),
            }
        };
        if self.preview.is_none() {
            self.preview_pending = true;
            self.prepare_preview(screen)?
        }
        if let Some(preview) = &mut self.preview {
            preview.layers = screen.gpu.layers.clone();
            preview.reset_weather_for_scene();
        }
        self.thumbs = screen.thumbs.clone();
        self.candidate = Some(Draft {
            scene,
            effects_edited: false,
            screen: screen.mon.id.clone(),
            device: screen.gpu.device_key(),
            name,
            import: imported,
        });
        self.pending_load = Some(ActiveLoad::new(
            &self.worker,
            LoadKind::Preview,
            req,
            vec![LoadTarget::new(self.index, screen)],
        ));
        self.transition = None;
        self.sim = Simulation::default();
        self.state_dirty = true;
        Ok(())
    }

    pub fn catalog_busy(&self) -> bool {
        self.catalog_sync.busy() || self.downloader.active_id().is_some()
    }

    pub fn recover_mountain(&mut self, cfg: &mut Config, list: &[Screen]) {
        if !cfg.mountain_pending || cfg.rollback_pending || cfg.read_error {
            return;
        }
        if !cfg.references_mountain() {
            cfg.mountain_pending = false;
            cfg.needs_save = true;
            return;
        }
        let active = list
            .iter()
            .any(|s| cfg.scene(&s.mon.id).package == "mountain");
        if !active || self.recovery_attempted || self.downloader.active_id().is_some() {
            return;
        }
        if let Some(scene) = self
            .official_catalog
            .iter()
            .find(|s| s.id == "mountain")
            .cloned()
        {
            self.recovery_attempted = true;
            self.restoring = true;
            self.download_target = None;
            self.recovery_error.clear();
            self.downloader.start(scene);
            self.invalidate();
        }
    }
    fn begin_download(&mut self, scene: crate::catalog::OfficialScene, target: &str) {
        self.restoring = false;
        self.download_target = Some(target.to_owned());
        self.downloader.start(scene);
        self.invalidate();
    }
    pub unsafe fn poll_catalog(&mut self, cfg: &mut Config, list: &mut [Screen]) -> bool {
        let mut activity = false;
        match self.catalog_sync.poll() {
            crate::catalog::CatalogPoll::None => {}
            crate::catalog::CatalogPoll::Updated {
                list: online,
                manual,
            } => {
                let changed = online != self.official_catalog;
                self.official_catalog = online;
                if changed || manual {
                    self.library.clear();
                    if let Err(e) = self.reload_library() {
                        eprintln!("刷新官方壁纸库：{e}");
                    }
                }
                if manual {
                    self.notify(&format!("壁纸库已刷新（共 {} 张）", self.library.len()));
                }
                self.state_dirty = true;
                activity = true;
            }
            crate::catalog::CatalogPoll::Failed { error, manual } => {
                if manual {
                    self.notify(&format!("刷新官方壁纸库失败：{error}"));
                }
                self.state_dirty = true;
                activity = true;
            }
        }
        match self.downloader.poll() {
            crate::catalog::DownloadEvent::None => {}
            crate::catalog::DownloadEvent::Progress => {
                self.state_dirty = true;
                activity = true;
            }
            crate::catalog::DownloadEvent::Finished { id, name } => {
                crate::webview::invalidate_cover(&id);
                self.library.clear();
                if let Err(e) = self.reload_library() {
                    eprintln!("刷新壁纸库：{e}");
                }
                self.notify(&format!("已更新「{name}」"));
                if self.restoring || id == "mountain" && cfg.mountain_pending {
                    self.restoring = false;
                    cfg.mountain_pending = false;
                    cfg.needs_save = true;
                    self.recovery_error.clear();
                    for screen in list.iter_mut() {
                        if cfg.scene(&screen.mon.id).package == "mountain"
                            && screen.wallpaper.fallback
                        {
                            screen.wallpaper.fallback = false;
                            screen.gpu.park_scene();
                            screen.restore_retry = None;
                        }
                    }
                } else if self.candidate.is_none()
                    && IsWindowVisible(self.h) != 0
                    && list
                        .get(self.index)
                        .is_some_and(|s| self.download_target.as_ref() == Some(&s.mon.id))
                {
                    let idx = self.index.min(list.len() - 1);
                    let mut scene = cfg.scene(&list[idx].mon.id).clone();
                    scene.package = id;
                    if let Err(e) =
                        wake_device(list, idx).and_then(|()| self.stage(&list[idx], scene, None))
                    {
                        eprintln!("预览已下载壁纸失败：{e}");
                    }
                }
                self.state_dirty = true;
                activity = true;
            }
            crate::catalog::DownloadEvent::Cancelled { name } => {
                self.restoring = false;
                self.download_target = None;
                self.notify(&format!("已取消下载「{name}」"));
                self.state_dirty = true;
                activity = true;
            }
            crate::catalog::DownloadEvent::Failed { name, error } => {
                if self.restoring {
                    self.recovery_error = error.clone()
                }
                self.restoring = false;
                self.download_target = None;
                self.notify(&format!("下载「{name}」失败：{error}"));
                self.state_dirty = true;
                activity = true;
            }
        }
        activity
    }

    pub unsafe fn poll_scene_load(&mut self, cfg: &mut Config, list: &mut [Screen]) -> bool {
        if let Some((screen_id, mut scene, origin, rx)) = self.photo_load.take() {
            match rx.try_recv() {
                Ok(result) => {
                    if let Some(next) = self.photo_next.take() {
                        self.launch_photo(next);
                        return true;
                    }
                    if !self.photo_cancelled
                        && list.get(self.index).is_some_and(|s| s.mon.id == screen_id)
                    {
                        let result = result.and_then(|data| {
                            scene.package = pack::parse(&data)?.0.id;
                            scene.frozen_water = false;
                            self.stage_workshop(&list[self.index], scene, data, origin)
                        });
                        if let Err(e) = result {
                            self.notify(&format!("图片加载失败：{e}"));
                        }
                    }
                    self.state_dirty = true;
                    return true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.photo_load = Some((screen_id, scene, origin, rx));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if let Some(next) = self.photo_next.take() {
                        self.launch_photo(next);
                        return true;
                    }
                    if !self.photo_cancelled {
                        self.notify("图片加载任务已终止");
                    }
                    self.state_dirty = true;
                    return true;
                }
            }
        }
        let Some(mut load) = self.pending_load.take() else {
            return false;
        };
        let kind = load.kind;
        match load.poll(list) {
            Ok(None) => {
                self.pending_load = Some(load);
                false
            }
            Ok(Some(result)) => {
                if matches!(kind, LoadKind::Preview | LoadKind::Variant) {
                    if let Some((_, prepared)) = result.scenes.into_iter().next() {
                        let name = prepared.0.name.clone();
                        if let Some(draft) = &mut self.candidate {
                            draft.name = name;
                            if !prepared.0.supports_frozen {
                                draft.scene.frozen_water = false;
                            }
                        }
                        self.preview_variant_target = Some(prepared.0.frozen_water);
                        self.preview_variant_failed = None;
                        self.preview_source = Some(result.source);
                        self.prepared_preview = Some(prepared.clone());
                        self.thumbs = prepared.1.clone();
                        if let Some(preview) = &mut self.preview {
                            preview.layers = prepared.0;
                            preview.reset_weather_for_scene();
                        } else {
                            self.preview_pending = true;
                        }
                        self.transition = (kind == LoadKind::Preview).then(Instant::now);
                        if kind == LoadKind::Preview {
                            self.sim = Simulation::default();
                        }
                        self.state_dirty = true;
                    }
                } else if let Err(e) = self.commit_draft(cfg, list, result.scenes) {
                    self.notify(&format!("应用失败：{e}"));
                }
                true
            }
            Err(e) => {
                if kind == LoadKind::Preview {
                    self.cancel_draft();
                    self.refresh(&list[self.index.min(list.len() - 1)]);
                } else if kind == LoadKind::Variant {
                    self.preview_variant_failed = self.preview_variant_target;
                }
                self.notify(&format!("加载失败：{e}"));
                true
            }
        }
    }

    unsafe fn import(
        &mut self,
        screen: &Screen,
        mut sc: Scene,
        cfg: &Config,
    ) -> Result<(), String> {
        let mut file = [0; 32768];
        let filter = w("Atmosphere\0*.atmos\0");
        let mut of = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as _,
            Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut of) == 0 {
            return Ok(());
        }
        let data = read_package(String::from_utf16_lossy(&file).trim_end_matches('\0'))?;
        let manifest = pack::parse(&data)?.0;
        validate_import(&manifest)?;
        if cfg.owns_workshop(&manifest.id) {
            return Err("本机工坊作品只能从编辑入口覆盖".into());
        }
        sc.package = manifest.id.clone();
        self.stage(screen, sc, Some(data))?;
        Ok(())
    }

    unsafe fn import_custom_image(&mut self, screen: &Screen, sc: Scene) -> Result<(), String> {
        if self.is_applying() {
            return Err("正在应用作品，请稍候".into());
        }
        let mut file = [0; 32768];
        let filter =
            w("图片文件 (*.png;*.jpg;*.jpeg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0");
        let mut of = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as _,
            Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut of) == 0 {
            return Ok(());
        }
        let path_str = String::from_utf16_lossy(&file);
        let path_str = path_str.trim_end_matches('\0');
        let path = std::path::PathBuf::from(path_str);
        let name = custom_auto_name(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
        let mut sc = sc;
        sc.custom_no_tint = false;
        sc.custom_sky = false;
        sc.glass_drops = GlassDropsOverride::Auto;
        let id = self.new_workshop_id();
        self.queue_photo(PhotoRequest {
            screen_id: screen.mon.id.clone(),
            scene: sc,
            origin: WorkshopOrigin {
                previous: None,
                apply_trial: false,
            },
            work: Box::new(move || {
                let raw = read_custom_image(&path)?;
                let (_, _, image) = pack::normalize_custom_image(&raw, false, None)?;
                pack::build_custom_scene(&id, &name, 1, &[(0, image)], None)
            }),
        });
        Ok(())
    }

    fn launch_photo(&mut self, request: PhotoRequest) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.photo_cancelled = false;
        self.photo_load = Some((request.screen_id, request.scene, request.origin, rx));
        self.state_dirty = true;
        std::thread::spawn(move || {
            let _ = tx.send((request.work)());
        });
    }
    fn queue_photo(&mut self, request: PhotoRequest) {
        if self.photo_load.is_some() {
            // At most one image is decoded at a time. Drop any obsolete
            // queued selection and suppress the old worker's result.
            self.photo_next = Some(request);
            self.photo_cancelled = true;
            self.state_dirty = true;
        } else {
            self.launch_photo(request);
        }
    }

    fn new_workshop_id(&self) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for serial in 0u32.. {
            let id = format!("custom-{now:x}-{serial:x}");
            if find_scene_file(&id).is_none()
                && !self.library.iter().any(|x| pack::same_scene(&x.id, &id))
            {
                return id;
            }
        }
        unreachable!()
    }

    unsafe fn stage_workshop(
        &mut self,
        screen: &Screen,
        scene: Scene,
        data: Vec<u8>,
        origin: WorkshopOrigin,
    ) -> Result<(), String> {
        let m = pack::parse(&data)?.0;
        let slots = (0..pack::PARTS)
            .filter(|&i| m.slot_mask() & (1u32 << i) != 0)
            .collect();
        let mut info = WorkshopJson {
            name: m.name.clone(),
            size: data.len(),
            slots,
            discrete: m
                .seasons
                .as_ref()
                .is_some_and(|s| s.mode == pack::SeasonMode::Discrete),
            schedule: m.seasons.map_or([301, 601, 901, 1201], |s| s.schedule),
            replacing: origin.previous.is_some(),
            revision: 0,
            fallbacks: workshop_fallback_rows(m.slot_mask()),
            fallback_description: String::new(),
            apply_trial: origin.apply_trial,
            effects: m.resolved_effects(),
        };
        let previous = crate::webview::take_draft_cover_cache();
        self.stage(screen, scene, Some(data))?;
        let raw = self
            .candidate
            .as_ref()
            .and_then(|d| d.import.clone())
            .ok_or("草稿资源不存在")?;
        info.revision = crate::webview::prepare_draft_covers(raw, previous);
        self.workshop = Some(origin);
        self.workshop_json = Some(info);
        self.state_dirty = true;
        Ok(())
    }

    fn editable_workshop(&self, cfg: &Config, id: &str) -> Result<Vec<u8>, String> {
        if !valid_id(id)
            || self
                .official_catalog
                .iter()
                .any(|x| pack::same_scene(&x.id, id))
        {
            return Err("官方场景不可编辑或复制".into());
        }
        let path = find_scene_file(id).ok_or("未找到本机作品")?;
        let data = read_package(&path.to_string_lossy())?;
        let (m, slots) = pack::parse(&data)?;
        if !m.id.eq_ignore_ascii_case(id) || !m.editable_custom() {
            return Err("此场景包含不支持的附件，无法无损编辑".into());
        }
        let legacy = if m.slot_mask() == 1 {
            let mut h = crc32fast::Hasher::new();
            h.update(slots[0]);
            h.update(m.name.as_bytes());
            id.eq_ignore_ascii_case(&format!("custom-{:08x}", h.finalize()))
        } else {
            false
        };
        if !cfg.owns_workshop(id) && !legacy {
            return Err("普通导入场景为只读，无法确认本机创建来源".into());
        }
        Ok(data)
    }

    fn workshop_bytes(&self) -> Result<(&[u8], WorkshopOrigin), String> {
        if self.load_pending() {
            return Err("图片仍在处理，请稍候".into());
        }
        let origin = self.workshop.clone().ok_or("请先打开工坊")?;
        let raw = self
            .candidate
            .as_ref()
            .and_then(|d| d.import.as_deref())
            .ok_or("工坊草稿已取消")?;
        Ok((raw, origin))
    }

    unsafe fn edit_workshop(
        &mut self,
        screen: &Screen,
        cfg: &Config,
        mut scene: Scene,
        id: &str,
    ) -> Result<(), String> {
        if self.load_pending() {
            return Err("资源仍在处理".into());
        }
        let raw = self.editable_workshop(cfg, id)?;
        let (m, parts) = pack::parse(&raw)?;
        let pieces = parts
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .map(|(i, b)| (i, b.to_vec()))
            .collect::<Vec<_>>();
        let next = pack::build_custom_scene_with_effects(
            id,
            &m.name,
            m.version.checked_add(1).ok_or("作品版本已达上限")?,
            &pieces,
            m.seasons.clone(),
            m.effects,
        )?;
        if !pack::same_scene(&scene.package, id)
            && let Some(pref) = cfg.workshop_effects(id)
        {
            scene.custom_no_tint = pref.no_tint;
            scene.custom_sky = pref.sky;
            scene.glass_drops = pref.glass_drops;
        }
        scene.package = id.to_owned();
        let origin = WorkshopOrigin {
            previous: Some((id.to_owned(), raw.len(), crc32fast::hash(&raw))),
            apply_trial: false,
        };
        self.stage_workshop(screen, scene, next, origin)
    }

    unsafe fn edit_workshop_slot(
        &mut self,
        screen: &Screen,
        scene: Scene,
        slot: usize,
    ) -> Result<(), String> {
        if slot >= pack::PARTS || matches!(slot, 7 | 9) {
            return Err("无效图片槽位".into());
        }
        let (raw, origin) = self.workshop_bytes()?;
        let raw = raw.to_vec();
        let mut file = [0u16; 32768];
        let filter =
            w("图片文件 (*.png;*.jpg;*.jpeg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0");
        let mut of = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as _,
            Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut of) == 0 {
            return Ok(());
        }
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&file).trim_end_matches('\0'));
        self.queue_photo(PhotoRequest {
            screen_id: screen.mon.id.clone(),
            scene,
            origin,
            work: Box::new(move || {
                let (m, parts) = pack::parse(&raw)?;
                let input = read_custom_image(&path)?;
                let target = if slot == 0 && m.slot_mask() == 1 {
                    None
                } else {
                    Some(pack::custom_image_dimensions(parts[0])?)
                };
                let (_, _, img) =
                    pack::normalize_custom_image(&input, pack::is_alpha_mask(slot), target)?;
                let mut pieces = parts
                    .iter()
                    .enumerate()
                    .filter(|(i, b)| *i != slot && !b.is_empty())
                    .map(|(i, b)| (i, b.to_vec()))
                    .collect::<Vec<_>>();
                pieces.push((slot, img));
                // New multi-image packages must use normalized static WebP.
                // The existing legacy image is normalized only when upgrading.
                if pieces.len() > 1 && m.slot_mask() == 1 && slot != 0 {
                    if let Some(clear) = pieces.iter_mut().find(|x| x.0 == 0) {
                        let (_, _, img) = pack::normalize_custom_image(&clear.1, false, target)?;
                        clear.1 = img;
                    }
                }
                pack::build_custom_scene_with_effects(
                    &m.id, &m.name, m.version, &pieces, m.seasons, m.effects,
                )
            }),
        });
        Ok(())
    }

    unsafe fn rebuild_workshop(
        &mut self,
        screen: &Screen,
        mut scene: Scene,
        name: Option<String>,
        schedule: Option<(bool, [u32; 4])>,
        effects: Option<pack::SceneEffects>,
        remove: Option<(usize, bool)>,
        copy: bool,
    ) -> Result<(), String> {
        let (raw, mut origin) = self.workshop_bytes()?;
        let (m, parts) = pack::parse(raw)?;
        let name = name.unwrap_or_else(|| m.name.clone());
        let seasons = schedule
            .map(|(discrete, schedule)| {
                if !discrete && m.slot_mask() == 1 {
                    return None;
                }
                Some(pack::Seasons {
                    mode: if discrete {
                        pack::SeasonMode::Discrete
                    } else {
                        pack::SeasonMode::Blend
                    },
                    schedule,
                })
            })
            .unwrap_or(m.seasons);
        let mut omitted = vec![];
        if let Some((slot, cascade)) = remove {
            if slot == 0 {
                return Err("主图不能移除".into());
            }
            if slot >= pack::PARTS {
                return Err("无效图片槽位".into());
            }
            omitted.push(slot);
            let children: &[usize] = match slot {
                1 => &[22, 23],
                2 => &[24, 25],
                3 => &[19, 20],
                10 => &[14, 16],
                11 => &[15, 17],
                4 => &[12, 13],
                8 => &[21],
                _ => &[],
            };
            let affected = children.iter().any(|i| !parts[*i].is_empty());
            let orphan_snow = matches!(slot, 4 | 10 | 11)
                && [4, 10, 11]
                    .iter()
                    .all(|i| *i == slot || parts[*i].is_empty())
                && !parts[21].is_empty();
            if (affected || orphan_snow) && !cascade {
                return Err("移除该晴图会同时移除附属阴夜图或雪态遮罩，请确认".into());
            }
            omitted.extend_from_slice(children);
            if orphan_snow {
                omitted.push(21);
            }
        }
        let mut pieces = parts
            .iter()
            .enumerate()
            .filter(|(i, b)| !b.is_empty() && !omitted.contains(i))
            .map(|(i, b)| (i, b.to_vec()))
            .collect::<Vec<_>>();
        let has_mask = pieces
            .iter()
            .any(|(i, _)| matches!(*i, pack::WEATHER | pack::GLASS));
        let mut next_effects = effects.or(m.effects);
        if let Some(eff) = &mut next_effects {
            if eff.glass_drops == pack::GlassDropsMode::Mask && !has_mask {
                eff.glass_drops = pack::GlassDropsMode::Fullscreen;
            }
            if eff.is_default() {
                next_effects = None;
            }
        }
        if m.is_legacy_single()
            && (seasons.is_some() || next_effects.is_some())
            && let Some(clear) = pieces.iter_mut().find(|x| x.0 == 0)
        {
            let (_, _, img) = pack::normalize_custom_image(&clear.1, false, None)?;
            clear.1 = img;
        }
        let (id, version) = if copy {
            origin.previous = None;
            (self.new_workshop_id(), 1)
        } else {
            (m.id, m.version)
        };
        let data = pack::build_custom_scene_with_effects(
            &id,
            &name,
            version,
            &pieces,
            seasons,
            next_effects,
        )?;
        scene.package = id;
        self.stage_workshop(screen, scene, data, origin)
    }

    unsafe fn export_workshop(&self, cfg: &Config, id: &str) -> Result<(), String> {
        let raw = self.editable_workshop(cfg, id)?;
        let (manifest, parts) = pack::parse(&raw)?;
        if manifest.is_legacy_single()
            && pack::may_contain_photo_metadata(parts[0])
            && MessageBoxW(
                self.h,
                w("此作品保留了原始照片。导出的场景包可能包含拍摄地点、设备等 EXIF 信息。是否继续导出？").as_ptr(),
                w("导出作品").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) != IDYES
        {
            return Ok(());
        }
        let mut file = [0u16; 32768];
        let suggest = w(&format!("{id}.atmos"));
        file[..suggest.len()].copy_from_slice(&suggest);
        let filter = w("Atmosphere\0*.atmos\0");
        let ext = w("atmos");
        let mut of = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as _,
            lpstrDefExt: ext.as_ptr(),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut of) == 0 {
            return Ok(());
        }
        let target =
            std::path::PathBuf::from(String::from_utf16_lossy(&file).trim_end_matches('\0'));
        if let Ok(parent) = target
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .canonicalize()
        {
            if scenes_dir()
                .canonicalize()
                .is_ok_and(|dir| parent.starts_with(dir))
                || crate::model::path("")
                    .canonicalize()
                    .is_ok_and(|dir| parent == dir)
            {
                return Err("请导出到场景库之外，避免绕过作品版本管理".into());
            }
        }
        std::fs::write(&target, raw).map_err(|e| format!("导出失败：{e}"))
    }

    unsafe fn start_apply(&mut self, cfg: &mut Config, list: &mut [Screen]) -> Result<(), String> {
        if self.load_pending() {
            self.notify("场景资源仍在加载，请稍候");
            return Ok(());
        }
        let draft = self.candidate.as_ref().ok_or("请先预览")?;
        if draft.scene.package == pack::SYSTEM {
            let id = &list[self.index].mon.id;
            if &draft.screen != id {
                return Err("目标显示器已更改".into());
            }
            let mut next = cfg.clone();
            *next.edit(id) = draft.scene.clone();
            next.remember_system(id);
            return self.apply_config_scene_swap(cfg, next, None, list);
        }
        let source = self.preview_source.clone().ok_or("场景资源尚未加载")?;
        let actual = &self.prepared_preview.as_ref().ok_or("场景资源尚未准备")?.0;
        let fixed_ice =
            draft.scene.mode == 2 && draft.scene.season == 4 && draft.scene.frozen_water;
        let fixed_mismatch =
            draft.scene.mode == 2 && actual.supports_frozen && actual.frozen_water != fixed_ice;
        let target_mismatch = self
            .preview_variant_target
            .is_some_and(|target| actual.frozen_water != target);
        if fixed_mismatch || target_mismatch {
            self.notify("正在准备对应河面状态，请稍候");
            return Ok(());
        }
        if !source.current() {
            return Err("场景文件已更新，请取消后重新选择".into());
        }
        let selected = self.index;
        if draft.screen != list[selected].mon.id || draft.device != list[selected].gpu.device_key()
        {
            return Err("目标显示器已更改，请重新预览".into());
        }
        let desired = self.workshop.as_ref().map_or_else(
            || draft.scene.clone(),
            |origin| {
                workshop_apply_scene(
                    cfg.scene(&list[selected].mon.id),
                    &draft.scene,
                    origin.apply_trial,
                )
            },
        );
        let mut must_prepare = desired != draft.scene;
        let mut next = cfg.clone();
        *next.edit(&list[selected].mon.id) = desired.clone();
        let extra: Vec<Scene> = if actual.rules.modern {
            list.iter()
                .enumerate()
                .filter(|(i, screen)| {
                    *i != selected
                        && pack::same_scene(&next.scene(&screen.mon.id).package, &desired.package)
                        && (draft.import.is_some()
                            || next.scene(&screen.mon.id).package
                                != cfg.scene(&screen.mon.id).package)
                })
                .map(|(_, screen)| next.scene(&screen.mon.id).clone())
                .collect()
        } else {
            Vec::new()
        };
        // A preset can change after the preview loaded, before its new frame
        // has streamed. Check the selected screen as well as its peers.
        if actual.rules.modern
            && let Some(backing) = actual.backing()
        {
            let meta = actual.meta();
            for peer in std::iter::once(&desired).chain(&extra) {
                let (l, d) = gpu::initial_masks_for_scene(
                    peer,
                    &next,
                    &meta,
                    backing.format,
                    backing.available_layers(),
                    backing.available_depths(),
                );
                must_prepare |= l & !actual.resident_layers_mask() != 0
                    || d & !actual.resident_depths_mask() != 0;
            }
        }
        let targets = list
            .iter()
            .enumerate()
            .filter(|(i, screen)| {
                if *i == selected {
                    return must_prepare;
                }
                screen.gpu.device_key() != draft.device
                    && pack::same_scene(&next.scene(&screen.mon.id).package, &desired.package)
                    && (draft.import.is_some()
                        || next.scene(&screen.mon.id).package != cfg.scene(&screen.mon.id).package)
            })
            .map(|(i, s)| LoadTarget::new(i, s))
            .collect::<Vec<_>>();
        if targets.is_empty() {
            self.commit_draft(cfg, list, Vec::new())
        } else {
            self.pending_load = Some(ActiveLoad::new(
                &self.worker,
                LoadKind::Apply,
                loader::Request::ExactFor {
                    source,
                    scene: Box::new(desired),
                    cfg: Box::new(next),
                    extra,
                },
                targets,
            ));
            self.state_dirty = true;
            Ok(())
        }
    }

    unsafe fn commit_draft(
        &mut self,
        cfg: &mut Config,
        list: &mut [Screen],
        mut prepared: Vec<(usize, PreparedScene)>,
    ) -> Result<(), String> {
        let selected = self.index;
        let draft = self.candidate.as_ref().ok_or("请先预览")?;
        if draft.screen != list[selected].mon.id || draft.device != list[selected].gpu.device_key()
        {
            return Err("显示器已更改，请重新预览".into());
        }
        if !self
            .preview_source
            .as_ref()
            .is_some_and(loader::Source::current)
        {
            return Err("场景文件已更新，请重新选择".into());
        }
        let current = prepared
            .iter()
            .find(|(i, _)| *i == selected)
            .map(|(_, p)| p.clone())
            .or_else(|| self.prepared_preview.clone())
            .ok_or("场景资源尚未准备")?;
        if self
            .preview_variant_target
            .is_some_and(|target| current.0.frozen_water != target)
            || (current.0.supports_frozen
                && draft.scene.mode == 2
                && current.0.frozen_water != (draft.scene.season == 4 && draft.scene.frozen_water))
        {
            return Err("河面状态已变化，请等待场景准备完毕后再应用".into());
        }
        let desired = self.workshop.as_ref().map_or_else(
            || draft.scene.clone(),
            |origin| {
                workshop_apply_scene(
                    cfg.scene(&list[selected].mon.id),
                    &draft.scene,
                    origin.apply_trial,
                )
            },
        );
        let mut next = cfg.clone();
        *next.edit(&list[selected].mon.id) = desired;
        if !prepared.iter().any(|(i, _)| *i == selected) {
            prepared.push((selected, current.clone()));
        }
        for (i, screen) in list.iter().enumerate() {
            let key = &next.scene(&screen.mon.id).package;
            if (key != &cfg.scene(&screen.mon.id).package
                || draft.import.is_some() && pack::same_scene(key, &draft.scene.package))
                && !prepared.iter().any(|(j, _)| *j == i)
            {
                if screen.gpu.device_key() == draft.device
                    && pack::same_scene(key, &draft.scene.package)
                {
                    prepared.push((i, current.clone()));
                } else {
                    return Err("显示器配置已更改，请重新预览".into());
                }
            }
        }
        let install = if let Some(data) = draft.import.as_deref() {
            let m = pack::parse(data)?.0;
            validate_import(&m)?;
            Some((m.id.clone(), data))
        } else {
            None
        };
        if let Some((key, bytes)) = install.as_ref() {
            if let Some(origin) = self.workshop.as_ref() {
                let m = pack::parse(bytes)?.0;
                if let Some((old_id, len, crc)) = origin.previous.as_ref() {
                    let old = self.editable_workshop(cfg, old_id)?;
                    if key != old_id || old.len() != *len || crc32fast::hash(&old) != *crc {
                        return Err("作品已发生变化，请重新编辑".into());
                    }
                    let old_m = pack::parse(&old)?.0;
                    if old_m.version.checked_add(1) != Some(m.version) {
                        return Err("作品版本不匹配".into());
                    }
                } else if find_scene_file(key).is_some()
                    || self
                        .official_catalog
                        .iter()
                        .any(|x| pack::same_scene(&x.id, key))
                {
                    return Err("新作品 ID 已被占用，请另存".into());
                }
                if !next.owns_workshop(key) {
                    next.workshop_owned.insert(key.clone());
                }
            } else if cfg.owns_workshop(key) {
                return Err("本机工坊作品只能从编辑入口覆盖".into());
            }
        }
        if self.workshop.is_some() || draft.effects_edited {
            next.remember_workshop_effects(&draft.scene);
        }
        let imported = install.is_some();
        let saved_key = if let Some((key, bytes)) = install {
            if let Some(origin) = &self.workshop {
                // Prepare all affected displays before persisting either file.
                let expected = origin.previous.as_ref().map(|&(_, len, crc)| (len, crc));
                crate::model::commit_workshop_package(&key, bytes, &next, expected)?;
            } else {
                // Keep existing ordinary scene import/official upgrade contract.
                next.store()?;
                if let Err(e) = save_scene(&key, bytes) {
                    cfg.store()
                        .map_err(|restore| format!("场景保存失败：{e}。配置恢复失败：{restore}"))?;
                    return Err(format!("场景文件保存失败：{e}"));
                }
            }
            Some(key)
        } else {
            next.store()?;
            None
        };
        for (i, scene) in prepared {
            if let Some(key) = &saved_key {
                scene.0.rebind_backing_file(&scene_path(key));
            }
            list[i].apply(scene)
        }
        *cfg = next;
        self.cancel_draft();
        self.notify("壁纸与环境已应用");
        if imported {
            if let Some(key) = &saved_key {
                crate::webview::invalidate_cover(key);
            }
            self.library.clear();
            if let Err(e) = self.reload_library() {
                eprintln!("刷新壁纸库：{e}")
            }
        }
        self.refresh(&list[selected]);
        Ok(())
    }

    unsafe fn apply_config_scene_swap(
        &mut self,
        cfg: &mut Config,
        next: Config,
        remove: Option<String>,
        list: &mut [Screen],
    ) -> Result<(), String> {
        let mut prepared: Vec<(usize, PreparedScene)> = Vec::new();
        let mut reveal = Vec::new();
        for (i, screen) in list.iter().enumerate() {
            let key = &next.scene(&screen.mon.id).package;
            if key == &cfg.scene(&screen.mon.id).package {
                continue;
            }
            if key == pack::SYSTEM {
                if let Some(frame) = &screen.wallpaper.cached {
                    prepared.push((i, frame.clone()))
                } else {
                    reveal.push(i)
                }
                continue;
            }
            let shared = prepared.iter().find(|(other, _)| {
                screen.gpu.device_key() == list[*other].gpu.device_key()
                    && pack::same_scene(key, &next.scene(&list[*other].mon.id).package)
            });
            let scene = if let Some((_, scene)) = shared {
                scene.clone()
            } else if let Some(peer) = list.iter().find(|other| {
                other.gpu.scene_resident()
                    && screen.gpu.device_key() == other.gpu.device_key()
                    && pack::same_scene(key, &cfg.scene(&other.mon.id).package)
            }) {
                (peer.gpu.layers.clone(), peer.thumbs.clone())
            } else {
                screen.prepare(key)?
            };
            prepared.push((i, scene));
        }
        next.store()?;
        let removed_any = remove.is_some();
        let result = if let Some(key) = remove {
            let r = remove_scene(&key);
            if r.is_ok() {
                crate::webview::invalidate_cover(&key);
            }
            r
        } else {
            Ok(())
        };
        if let Err(e) = result {
            cfg.store()
                .map_err(|restore| format!("场景保存失败：{e}。配置恢复失败：{restore}"))?;
            return Err(format!("场景文件操作失败，已保留原场景：{e}"));
        }
        for i in reveal {
            let s = &mut list[i];
            ShowWindow(s.h, SW_HIDE);
            s.gpu.park_scene();
            s.gpu.layers = Default::default();
            s.gpu.layers.name = "跟随系统壁纸".into();
            s.wallpaper.fallback = false;
            s.last = None;
        }
        for (i, scene) in prepared {
            list[i].apply(scene);
        }
        *cfg = next;
        self.cancel_draft();
        if removed_any {
            self.notify("已移除本地场景包");
            self.library.clear();
            if let Err(e) = self.reload_library() {
                eprintln!("刷新壁纸库：{e}")
            }
        }
        self.refresh(&list[self.index]);
        Ok(())
    }

    unsafe fn remove_package_direct(
        &mut self,
        key: &str,
        cfg: &mut Config,
        list: &mut [Screen],
    ) -> Result<(), String> {
        if self.candidate.is_some() {
            self.notify("请先应用或取消当前壁纸预览");
            return Ok(());
        }
        for i in 0..list.len() {
            wake_device(list, i)?;
        }
        let mut next = cfg.clone();
        if self
            .downloader
            .active_id()
            .is_some_and(|k| pack::same_scene(k, key))
        {
            self.downloader.cancel()
        }
        if !valid_id(key) {
            return Err("不可移除该来源".into());
        }
        next.forget_package(key);
        self.apply_config_scene_swap(cfg, next, Some(key.to_owned()), list)
    }

    unsafe fn set_independent_direct(
        &mut self,
        independent: bool,
        cfg: &mut Config,
        list: &mut [Screen],
    ) -> Result<(), String> {
        if cfg.independent == independent {
            return Ok(());
        }
        if self.candidate.is_some() {
            self.notify("请先应用或取消当前壁纸预览");
            return Ok(());
        }
        for i in 0..list.len() {
            wake_device(list, i)?;
        }
        let id = &list[self.index].mon.id;
        let sc = cfg.scene(id).clone();
        let mut next = cfg.clone();
        if !independent {
            next.common = sc;
            self.index = 0;
        } else {
            for s in list.iter() {
                next.screens
                    .entry(s.mon.id.clone())
                    .or_insert_with(|| sc.clone());
            }
        }
        next.independent = independent;
        for s in list.iter() {
            let key = &s.mon.id;
            if next.scene(key).package == pack::SYSTEM
                && let Some(prefs) = next
                    .system_preferences
                    .get(if independent { key.as_str() } else { "" })
                    .copied()
            {
                let scene = next.edit(key);
                scene.custom_no_tint = prefs.no_tint;
                scene.custom_sky = prefs.sky;
            }
        }
        self.apply_config_scene_swap(cfg, next, None, list)
    }

    unsafe fn change_scene(
        &mut self,
        a: usize,
        cfg: &mut Config,
        list: &mut [Screen],
    ) -> Result<(), String> {
        if a == 23 {
            return self.start_apply(cfg, list);
        }
        let id = &list[self.index].mon.id;
        let mut next = cfg.clone();
        let mut remove = None;
        match a {
            11 => {
                let sc = cfg.scene(id);
                if cfg.independent {
                    if MessageBoxW(
                        self.h,
                        w(&format!(
                            "所有屏幕将使用显示器 {} 的壁纸和环境。切换到复制模式？",
                            self.index + 1
                        ))
                        .as_ptr(),
                        w("复制壁纸与环境").as_ptr(),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) != IDYES
                    {
                        return Ok(());
                    }
                    next.common = sc.clone();
                } else {
                    for s in list.iter() {
                        next.screens
                            .entry(s.mon.id.clone())
                            .or_insert_with(|| sc.clone());
                    }
                }
                next.independent = !cfg.independent;
            }
            31 => {
                let items = removable()?;
                if items.is_empty() {
                    self.notify("没有可移除的外部场景或本地更新");
                    return Ok(());
                }
                let labels: Vec<_> = items.iter().map(|item| item.1.as_str()).collect();
                let choice = options(self.h, 1, &labels);
                if choice == 0 {
                    return Ok(());
                }
                let (key, label) = &items[choice - 1];
                let question = format!(
                    "移除本地场景包「{}」？使用它的显示器和收藏将改用系统壁纸，保留模拟参数。",
                    label.replace("&&", "&")
                );
                if MessageBoxW(
                    self.h,
                    w(&question).as_ptr(),
                    w("移除场景包").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                ) != IDYES
                {
                    return Ok(());
                }
                next.forget_package(key);
                remove = Some(key.clone());
            }
            _ => unreachable!(),
        }
        self.apply_config_scene_swap(cfg, next, remove, list)
    }

    pub unsafe fn handle_web_message(
        &mut self,
        raw: &str,
        cfg: &mut Config,
        list: &mut [Screen],
        paused: &mut bool,
    ) -> Result<(bool, bool), String> {
        let action: WebAction =
            serde_json::from_str(raw).map_err(|e| format!("无效界面消息：{e}"))?;
        let id = list[self.index].mon.id.clone();
        let sc = self
            .candidate
            .as_ref()
            .map_or_else(|| cfg.scene(&id).clone(), |d| d.scene.clone());

        let supports_frozen = if self.candidate.is_some() {
            self.draft_layers().is_some_and(|l| l.supports_frozen)
        } else {
            list[self.index].gpu.layers.supports_frozen
        };
        let active_location = if self.candidate.is_some() {
            self.draft_layers().and_then(|l| l.location.clone())
        } else {
            list[self.index].gpu.layers.location.clone()
        };
        let active_city = cfg.effective_city(active_location.as_ref()).cloned();

        let mut persist_needed = false;
        let mut weather_now = false;

        match action {
            WebAction::PreviewOnboarding { tint, sky } => {
                if !cfg.onboarding_complete {
                    self.onboarding_preview = Some((tint, sky));
                }
            }
            WebAction::CompleteOnboarding {
                tint,
                sky,
                icons,
                taskbar,
                city,
            } => {
                if !cfg.onboarding_complete {
                    let mut next = cfg.clone();
                    next.common.package = pack::SYSTEM.into();
                    next.common.custom_no_tint = !tint;
                    next.common.custom_sky = sky;
                    next.remember_system(&id);
                    next.disable_icon_weather = !icons;
                    next.disable_taskbar_weather = !taskbar;
                    next.disable_accent_sync = true;
                    next.weather_manual = false;
                    if let Some(city) = city {
                        if !pack::valid_location(&city) {
                            return Err("所选城市无效".into());
                        }
                        next.city = Some(city);
                    }
                    next.onboarding_complete = true;
                    if let Err(e) = next.store() {
                        self.notify(&format!("保存失败：{e}"));
                        return Ok((false, false));
                    }
                    *cfg = next;
                    self.onboarding_preview = None;
                    self.city_results.clear();
                    weather_now = true;
                }
            }
            WebAction::RecoverSettings { reset } => {
                if cfg.read_error {
                    let mut next = if reset {
                        Config::fresh()
                    } else {
                        Config::load()
                    };
                    if next.read_error {
                        self.notify("配置仍无法读取，已保留原文件");
                        return Ok((false, false));
                    }
                    if next.mountain_pending {
                        crate::migration::restore(&mut next, None);
                    }
                    if reset {
                        next.store()?
                    }
                    *cfg = next;
                    self.recovery_attempted = false;
                    PostMessageW(self.h, ACTION, 99, 0);
                }
            }
            WebAction::RetrySource => {
                let s = &mut list[self.index];
                if cfg.mountain_pending && cfg.scene(&id).package == "mountain" {
                    self.recovery_attempted = false
                } else if s.wallpaper.fallback {
                    let current = cfg.scene(&id);
                    if let Ok(prepared) = s.prepare_for_cfg(&current.package, current, cfg) {
                        s.apply(prepared);
                        self.refresh(s)
                    } else {
                        self.notify("场景仍不可用，请检查本地场景包或重新下载")
                    }
                }
                wallpaper::changed();
            }
            WebAction::SetFallback { index } => {
                if !cfg.weather_manual
                    && let Some(city) = self.city_results.get(index).cloned()
                {
                    weather_now = cfg.city.as_ref() != Some(&city);
                    cfg.city = Some(city);
                    self.city_results.clear();
                    self.net.status.clear();
                    persist_needed = weather_now;
                }
            }
            WebAction::Ready => {
                self.state_dirty = true;
            }
            WebAction::FirstPaint => {
                self.webview.mark_painted();
                if self.pending_show.is_some() {
                    self.reveal_window();
                }
            }
            WebAction::WindowDrag => {
                ReleaseCapture();
                PostMessageW(self.h, WM_SYSCOMMAND, (SC_MOVE + 2) as usize, 0);
            }
            WebAction::WindowResize { edge } => {
                if IsZoomed(self.h) == 0 {
                    let dir: usize = match edge.as_str() {
                        "w" => 1,
                        "e" => 2,
                        "n" => 3,
                        "nw" => 4,
                        "ne" => 5,
                        "s" => 6,
                        "sw" => 7,
                        "se" => 8,
                        _ => 0,
                    };
                    if dir != 0 {
                        ReleaseCapture();
                        PostMessageW(self.h, WM_SYSCOMMAND, (SC_SIZE as usize) + dir, 0);
                    }
                }
            }
            WebAction::WindowMinimize => {
                PostMessageW(self.h, ACTION, 9, 0);
            }
            WebAction::WindowMaximize => {
                if IsZoomed(self.h) != 0 {
                    ShowWindow(self.h, SW_RESTORE);
                } else {
                    let mut rc = RECT::default();
                    if GetWindowRect(self.h, &mut rc) != 0
                        && rc.right - rc.left >= 400
                        && rc.bottom - rc.top >= 300
                    {
                        self.normal_rect = Some(rc);
                    }
                    ShowWindow(self.h, SW_MAXIMIZE);
                }
                persist_needed |= self.capture_window_state(cfg);
                self.resume_seq = self.resume_seq.wrapping_add(1);
                self.state_dirty = true;
            }
            WebAction::WindowClose => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            WebAction::PreviewSlot {
                visible,
                x,
                y,
                w,
                h,
                radius,
            } => {
                let next_slot = PreviewSlot {
                    visible,
                    x,
                    y,
                    w,
                    h,
                    radius,
                };
                if next_slot != self.preview_slot {
                    self.preview_slot = next_slot;
                    self.sync_preview_window();
                }
            }
            WebAction::SelectWallpaper { id: pkg_id } => {
                if let Some(idx) = self
                    .library
                    .iter()
                    .position(|w| pack::same_scene(&w.id, &pkg_id))
                {
                    persist_needed |= self.command(LIBRARY_BASE + idx, cfg, list, paused)?;
                }
            }
            WebAction::DownloadWallpaper { id: pkg_id } => {
                if let Some(entry) = self
                    .library
                    .iter()
                    .find(|w| pack::same_scene(&w.id, &pkg_id))
                    .cloned()
                {
                    if let Some(scene) = entry.official
                        && (!entry.installed || entry.update_available)
                    {
                        if cfg.owns_workshop(&scene.id) {
                            return Err("官方场景与本机工坊作品 ID 冲突，已取消下载".into());
                        }
                        if self.downloader.active_id().is_some()
                            && (!self.restoring || self.downloader.active_id() == Some(&scene.id))
                        {
                            self.notify("已有场景正在下载，请稍候");
                        } else {
                            let verb = if entry.update_available {
                                "正在升级"
                            } else {
                                "正在下载"
                            };
                            self.notify(&format!("{verb}「{}」…", scene.name));
                            self.begin_download(scene, &id);
                            self.state_dirty = true;
                        }
                    }
                }
            }
            WebAction::CancelDownload => {
                if self.downloader.active_id().is_some() {
                    self.downloader.cancel();
                    self.state_dirty = true;
                }
            }
            WebAction::ApplyDraft => {
                persist_needed |= self.command(23, cfg, list, paused)?;
            }
            WebAction::CancelDraft => {
                persist_needed |= self.command(32, cfg, list, paused)?;
            }
            WebAction::ImportWallpaper => {
                persist_needed |= self.command(22, cfg, list, paused)?;
            }
            WebAction::ImportCustomImage => {
                wake_device(list, self.index)?;
                self.import_custom_image(&list[self.index], sc)?;
            }
            WebAction::EditWorkshop { id } => {
                wake_device(list, self.index)?;
                self.edit_workshop(&list[self.index], cfg, sc, &id)?;
            }
            WebAction::WorkshopSlot { slot } => {
                self.edit_workshop_slot(&list[self.index], sc, slot)?
            }
            WebAction::RemoveWorkshopSlot { slot, cascade } => self.rebuild_workshop(
                &list[self.index],
                sc,
                None,
                None,
                None,
                Some((slot, cascade)),
                false,
            )?,
            WebAction::WorkshopMeta {
                name,
                discrete,
                schedule,
                effects,
            } => self.rebuild_workshop(
                &list[self.index],
                sc,
                Some(name),
                Some((discrete, schedule)),
                effects,
                None,
                false,
            )?,
            WebAction::SetWorkshopTrial { apply } => {
                if self.load_pending() {
                    return Err("作品仍在处理，请稍候".into());
                }
                if let Some(origin) = self.workshop.as_mut() {
                    origin.apply_trial = apply;
                    if let Some(json) = self.workshop_json.as_mut() {
                        json.apply_trial = apply;
                    }
                    self.state_dirty = true;
                } else {
                    return Err("请先打开工坊".into());
                }
            }
            WebAction::SaveWorkshopAs => {
                self.rebuild_workshop(&list[self.index], sc, None, None, None, None, true)?
            }
            WebAction::ExportWorkshop { id } => {
                self.export_workshop(cfg, &id)?;
            }
            WebAction::SetCustomEffects {
                custom_tint,
                custom_sky,
                glass_drops,
            } => {
                if self.is_applying() {
                    self.notify("正在应用，稍候调整效果或取消");
                } else {
                    let mut next = sc.clone();
                    if let Some(tint) = custom_tint {
                        next.custom_no_tint = !tint;
                    }
                    if let Some(sky) = custom_sky {
                        next.custom_sky = sky;
                    }
                    if let Some(glass) = glass_drops {
                        next.glass_drops = glass;
                    }
                    if next != sc {
                        if let Some(draft) = &mut self.candidate {
                            draft.scene = next;
                            draft.effects_edited = true;
                        } else {
                            cfg.remember_workshop_effects(&next);
                            *cfg.edit(&id) = next;
                            cfg.remember_system(&id);
                            persist_needed = true;
                        }
                        self.state_dirty = true;
                    }
                }
            }
            WebAction::RemoveWallpaper { id: pkg_id } => {
                self.remove_package_direct(&pkg_id, cfg, list)?;
            }
            WebAction::RefreshCatalog => {
                persist_needed |= self.command(37, cfg, list, paused)?;
            }
            WebAction::SetMode { mode, reshuffle } => {
                let cmd = if reshuffle && mode == 3 {
                    7
                } else {
                    200 + mode.min(3) as usize
                };
                persist_needed |= self.command(cmd, cfg, list, paused)?;
            }
            WebAction::SetHour { hour } => {
                if self.is_applying() {
                    self.notify("正在应用，稍候调整环境或取消");
                } else {
                    let mut next = sc.clone();
                    if next.mode == 3 {
                        next.mode = 0;
                    }
                    if next.mode == 1 || (hour.is_none() && next.mode == 2) {
                        next.mode = 0;
                    }
                    next.hour = hour.map(|v| v.clamp(0.0, 23.95));
                    next.absolute_hour = next.pick != 0 && next.hour.is_some();
                    next.day = 0;
                    if next != sc {
                        if let Some(draft) = &mut self.candidate {
                            draft.scene = next;
                        } else {
                            *cfg.edit(&id) = next;
                            persist_needed = true;
                        }
                        self.state_dirty = true;
                    }
                }
            }
            WebAction::SetSeason {
                season,
                frozen_water,
            } => {
                if frozen_water && season == 4 && supports_frozen {
                    persist_needed |= self.command(265, cfg, list, paused)?;
                } else {
                    let cmd = 260 + season.min(4) as usize;
                    persist_needed |= self.command(cmd, cfg, list, paused)?;
                }
            }
            WebAction::SetWeather { kind } => {
                let cmd = 240 + kind.min(14) as usize;
                persist_needed |= self.command(cmd, cfg, list, paused)?;
            }
            WebAction::ApplyPreset { index } => {
                if index < 20 {
                    persist_needed |= self.command(210 + index, cfg, list, paused)?;
                }
            }
            WebAction::RandomPreset => {
                persist_needed |= self.command(36, cfg, list, paused)?;
            }
            WebAction::ResetLive => {
                persist_needed |= self.command(6, cfg, list, paused)?;
            }
            WebAction::SetPhase { phase } => {
                if self.is_applying() {
                    self.notify("正在应用，稍候调整环境或取消");
                } else {
                    let mut next = sc.clone();
                    if next.mode == 3 {
                        next.mode = 0;
                    }
                    next.phase = phase.map(|v| v.clamp(0.0, 0.999));
                    if next != sc {
                        if let Some(draft) = &mut self.candidate {
                            draft.scene = next;
                        } else {
                            *cfg.edit(&id) = next;
                            persist_needed = true;
                        }
                        self.state_dirty = true;
                    }
                }
            }
            WebAction::SetCycle { day } => {
                if !self.is_applying() {
                    let mut next = sc.clone();
                    next.day = day;
                    if next != sc {
                        self.sim.elapsed = 0.0;
                        if let Some(draft) = &mut self.candidate {
                            draft.scene = next;
                        } else {
                            *cfg.edit(&id) = next;
                            persist_needed = true;
                        }
                        self.state_dirty = true;
                    }
                }
            }
            WebAction::SetDate { date } => {
                if !self.is_applying() {
                    let mut next = sc.clone();
                    if let Err(err) = edit_environment(&mut next, 26, &date) {
                        self.notify(&err);
                    } else if next != sc {
                        if let Some(draft) = &mut self.candidate {
                            draft.scene = next;
                        } else {
                            *cfg.edit(&id) = next;
                            persist_needed = true;
                        }
                        self.state_dirty = true;
                    }
                }
            }
            WebAction::ToggleFavorite => {
                let saved = cfg.favorites.contains(&sc);
                persist_needed |= self.command(if saved { 401 } else { 400 }, cfg, list, paused)?;
            }
            WebAction::ApplyFavorite { index } => {
                persist_needed |= self.command(402 + index, cfg, list, paused)?;
            }
            WebAction::RemoveFavorite { index } => {
                if index < cfg.favorites.len() {
                    cfg.favorites.remove(index);
                    self.notify("已移出收藏");
                    persist_needed = true;
                }
            }
            WebAction::SearchCity { query } => {
                let q = query.trim().to_owned();
                if q.is_empty() {
                    self.notify("请输入城市名");
                } else if self.net.pending.is_none() {
                    self.city_results.clear();
                    self.net.request(None, q);
                    self.net.status = "正在搜索城市…".into();
                    self.state_dirty = true;
                }
            }
            WebAction::SelectCity { index } => {
                if let Some(city) = self.city_results.get(index).cloned() {
                    let name = city.name.clone();
                    cfg.set_manual_city(city);
                    self.city_results.clear();
                    self.net.status.clear();
                    self.notify(&format!("已切换城市：{name}"));
                    persist_needed = true;
                    weather_now = true;
                }
            }
            WebAction::RefreshWeather => {
                if self.net.pending.is_none()
                    && let Some(city) = active_city
                {
                    self.weather_refresh = Some(city);
                    self.weather_status = "正在刷新预报…".into();
                    weather_now = true;
                    self.state_dirty = true;
                }
            }
            WebAction::SetWeatherFollow { follow } => {
                let currently = sc.kind == 0 && sc.mode == 0;
                if currently != follow {
                    persist_needed |= self.command(38, cfg, list, paused)?;
                }
            }
            WebAction::RestoreSceneLocation => {
                persist_needed |= self.command(21, cfg, list, paused)?;
                weather_now = true;
            }
            WebAction::ClearFallbackCity => {
                if !cfg.weather_manual && cfg.city.is_some() {
                    cfg.city = None;
                    cfg.cache = None;
                    self.weather_refresh = None;
                    self.notify("已清除备用城市");
                    persist_needed = true;
                    weather_now = true;
                }
            }
            WebAction::SelectMonitor { index } => {
                if index < list.len() {
                    persist_needed |= self.command(100 + index, cfg, list, paused)?;
                }
            }
            WebAction::SetIndependent { independent } => {
                self.set_independent_direct(independent, cfg, list)?;
            }
            WebAction::SetAlways { always } => {
                if cfg.always != always {
                    cfg.always = always;
                    persist_needed = true;
                }
            }
            WebAction::TogglePause => {
                persist_needed |= self.command(3, cfg, list, paused)?;
            }
            WebAction::SetFps { fps } => {
                if [15, 30, 60, 90, 120].contains(&fps) && cfg.fps != fps {
                    cfg.fps = fps;
                    persist_needed = true;
                }
            }
            WebAction::SetScale { scale } => {
                if [50, 75, 100].contains(&scale) && cfg.scale != scale {
                    cfg.scale = scale;
                    persist_needed = true;
                    PostMessageW(self.h, ACTION, 99, 0);
                }
            }
            WebAction::SetBatteryLimit { limit } => {
                let next_full = !limit;
                if cfg.battery_full != next_full {
                    cfg.battery_full = next_full;
                    persist_needed = true;
                }
            }
            WebAction::SetIconWeather { enabled } => {
                let next = !enabled;
                if cfg.disable_icon_weather != next {
                    cfg.disable_icon_weather = next;
                    persist_needed = true;
                }
            }
            WebAction::SetTaskbarWeather { enabled } => {
                let next = !enabled;
                if cfg.disable_taskbar_weather != next {
                    cfg.disable_taskbar_weather = next;
                    persist_needed = true;
                }
            }
            WebAction::SetSyncAccent { enabled } => {
                let next = !enabled;
                if cfg.disable_accent_sync != next {
                    cfg.disable_accent_sync = next;
                    persist_needed = true;
                }
            }
            WebAction::SetAutorun { enabled } => {
                if autorun(false) != enabled {
                    autorun(true);
                    self.state_dirty = true;
                }
            }
            WebAction::SetAutoUpdate { enabled } => {
                let next = !enabled;
                if cfg.disable_update_check != next {
                    cfg.disable_update_check = next;
                    if !cfg.disable_update_check {
                        self.updater.check();
                    }
                    persist_needed = true;
                }
            }
            WebAction::UpdateAction => {
                persist_needed |= self.command(33, cfg, list, paused)?;
            }
        }
        self.state_dirty = true;
        Ok((persist_needed, weather_now))
    }

    pub unsafe fn command(
        &mut self,
        mut a: usize,
        cfg: &mut Config,
        list: &mut [Screen],
        paused: &mut bool,
    ) -> Result<bool, String> {
        let h = self.h;
        if a == 2 {
            a = choose(
                h,
                &[
                    (1, "设置"),
                    (3, if *paused { "继续" } else { "暂停" }),
                    (6, "恢复实时"),
                    (7, "完全随机"),
                    (19, "收藏"),
                    (10, "显示器"),
                    (
                        351,
                        if cfg.disable_icon_weather {
                            "开启桌面图标天气"
                        } else {
                            "关闭桌面图标天气"
                        },
                    ),
                    (
                        352,
                        if cfg.disable_taskbar_weather {
                            "开启任务栏天气"
                        } else {
                            "关闭任务栏天气"
                        },
                    ),
                    (
                        4,
                        if cfg.always {
                            "仅桌面前台播放"
                        } else {
                            "始终播放"
                        },
                    ),
                    (
                        27,
                        if autorun(false) {
                            "关闭开机启动"
                        } else {
                            "开机启动"
                        },
                    ),
                    (
                        33,
                        if self.updater.has_update() {
                            "立即更新 Atmosphere"
                        } else {
                            "检查软件更新"
                        },
                    ),
                    (5, "退出"),
                ],
            );
        }
        if (!cfg.onboarding_complete || cfg.read_error) && !matches!(a, 0 | 1 | 3 | 5 | 8 | 9 | 50)
        {
            a = 1
        }
        let id = list[self.index].mon.id.clone();

        let sc = self
            .candidate
            .as_ref()
            .map_or_else(|| cfg.scene(&id).clone(), |d| d.scene.clone());

        let supports_frozen = if self.candidate.is_some() {
            self.draft_layers().is_some_and(|l| l.supports_frozen)
        } else {
            list[self.index].gpu.layers.supports_frozen
        };
        let active_location = if self.candidate.is_some() {
            self.draft_layers().and_then(|l| l.location.clone())
        } else {
            list[self.index].gpu.layers.location.clone()
        };
        let active_city = cfg.effective_city(active_location.as_ref()).cloned();

        a = match a {
            10 => {
                let labels = list
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("显示器 {} · {} ({})", i + 1, s.mon.id, s.reason))
                    .collect::<Vec<_>>();
                options(
                    self.h,
                    100,
                    &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            }
            19 => {
                let mut v = vec!["收藏当前场景".to_string(), "移除当前收藏".into()];
                for (i, f) in cfg.favorites.iter().enumerate() {
                    v.push(format!(
                        "{} · {} · {}",
                        i + 1,
                        MODES[f.mode.min(3) as usize],
                        if f.pick == 0 {
                            "自定义"
                        } else {
                            PICKS[f.pick.min(20) as usize - 1]
                        }
                    ))
                }
                options(
                    self.h,
                    400,
                    &v.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            }
            36 => {
                let n = chrono::Utc::now().timestamp_subsec_nanos() as usize;
                210 + if sc.pick == 0 {
                    n % 20
                } else {
                    (n % 19 + sc.pick as usize) % 20
                }
            }
            39 | 40 => {
                if cfg.independent == (a == 40) {
                    0
                } else {
                    11
                }
            }
            41 | 42 => {
                if cfg.always == (a == 42) {
                    0
                } else {
                    4
                }
            }
            38 => {
                if sc.kind == 0 && sc.mode == 0 {
                    241 + active_city
                        .as_ref()
                        .and_then(|c| cfg.forecast_for(c))
                        .map_or(4, |f| f.kind.min(13)) as usize
                } else {
                    240
                }
            }
            _ => a,
        };
        if matches!(a, 11 | 23 | 31) {
            for i in 0..list.len() {
                wake_device(list, i)?;
            }
        }
        if a >= LIBRARY_BASE {
            let Some(item) = self.library.get(a - LIBRARY_BASE) else {
                return Ok(false);
            };
            if !item.installed {
                let item_id = item.id.clone();
                let official = item.official.clone();
                if self
                    .downloader
                    .active_id()
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(&item_id))
                {
                    self.downloader.cancel();
                    self.state_dirty = true;
                } else if self.downloader.active_id().is_some() && !self.restoring {
                    self.notify("正在下载其他官方壁纸，请稍候或先点击取消");
                } else if let Some(scene) = official {
                    if cfg.owns_workshop(&scene.id) {
                        return Err("官方场景与本机工坊作品 ID 冲突，已取消下载".into());
                    }
                    self.notify(&format!("开始下载「{}」", scene.name));
                    self.begin_download(scene, &id);
                    self.state_dirty = true;
                }
                return Ok(false);
            }
            self.download_target = None;
            if pack::same_scene(&item.id, &cfg.scene(&id).package) {
                if self.candidate.is_none() {
                    return Ok(false);
                }
                a = 32;
            } else {
                let mut scene = sc;
                scene.package.clone_from(&item.id);
                let prefs = if item.id == pack::SYSTEM {
                    Some(cfg.system_effects(&id))
                } else {
                    cfg.workshop_effects(&item.id)
                };
                scene.frozen_water = false;
                scene.custom_no_tint = prefs.is_some_and(|p| p.no_tint);
                scene.custom_sky = prefs.is_some_and(|p| p.sky);
                scene.glass_drops = prefs.map_or(GlassDropsOverride::Auto, |p| p.glass_drops);
                wake_device(list, self.index)?;
                self.stage(&list[self.index], scene, None)?;
                return Ok(false);
            }
        }
        if a >= 402 {
            if let Some(fav) = cfg.favorites.get(a - 402).cloned() {
                if self.candidate.is_some() || !pack::same_scene(&fav.package, &sc.package) {
                    wake_device(list, self.index)?;
                    self.stage(&list[self.index], fav.clone(), None)?;
                } else {
                    *cfg.edit(&id) = fav.clone();
                    cfg.remember_system(&id);
                    self.sim = Simulation::default();
                    self.notify("已应用收藏");
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if self.candidate.is_some() && matches!(a, 11 | 31 | 100..=199 | 400 | 401) {
            self.notify("请先应用或取消当前壁纸预览");
            return Ok(false);
        }
        if matches!(a, 11 | 23 | 31) {
            self.change_scene(a, cfg, list)?;
            return Ok(false);
        }
        if matches!(a, 6 | 7 | 26 | 200..=203 | 210..=229 | 240..=254 | 260..=265 | 270..=294 | 300..=308 | 320..=324)
        {
            if a == 265 && !supports_frozen {
                return Ok(false);
            }
            if self.is_applying() {
                self.notify("正在应用，稍候调整环境或取消");
                return Ok(false);
            }
            if (200..=203).contains(&a) && a == 200 + sc.mode as usize {
                return Ok(false);
            }
            let mut next = sc.clone();
            edit_environment(&mut next, a, "")?;
            let changed = next != sc;
            if !changed && a != 7 {
                return Ok(false);
            }
            if matches!(a, 7 | 203) {
                self.sim = Simulation::default();
            } else if (next.day, next.mode) != (sc.day, sc.mode) {
                self.sim.elapsed = 0.;
            }
            if (210..=229).contains(&a) {
                self.transition = Some(Instant::now());
            }
            if let Some(draft) = &mut self.candidate {
                draft.scene = next;
                self.state_dirty = true;
                return Ok(false);
            }
            *cfg.edit(&id) = next;
            self.state_dirty = true;
            return Ok(true);
        }

        match a {
            0 => return Ok(false),
            1 => {
                self.idle_reclaim_at = None;
                if self.pending_show.is_some() {
                    return Ok(false);
                }
                if IsWindowVisible(h) == 0 {
                    self.apply_window_geometry(cfg);
                    if self.webview.is_warm() {
                        self.catalog_sync.ensure_started();
                        if let Err(e) = self.reload_library() {
                            eprintln!("加载壁纸库：{e}")
                        }
                        self.refresh(&list[self.index]);
                        self.webview.resume();
                        self.resume_seq = self.resume_seq.wrapping_add(1);
                        self.status(cfg, list, *paused);
                        self.reveal_window();
                    } else {
                        // Cloak window via DWM while setting WS_VISIBLE=1 so Chromium's GPU
                        // compositor actually rasterizes and fires rAF before atomic reveal.
                        self.preview_slot = PreviewSlot::default();
                        let preview_h = GetDlgItem(h, 80);
                        if !preview_h.is_null() {
                            ShowWindow(preview_h, SW_HIDE);
                        }
                        set_cloaked(h, true);
                        ShowWindow(h, SW_SHOWNA);
                        self.pending_show = Some(Instant::now());
                        self.webview.ensure_created();
                        self.catalog_sync.ensure_started();
                        if let Err(e) = self.reload_library() {
                            eprintln!("加载壁纸库：{e}")
                        }
                        self.refresh(&list[self.index]);
                        self.status(cfg, list, *paused);
                    }
                    return Ok(false);
                }
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                    if IsIconic(h) != 0 {
                        SetTimer(h, RESTORE_TIMER, 500, None);
                    }
                } else {
                    ShowWindow(
                        h,
                        if IsZoomed(h) != 0 {
                            SW_SHOWMAXIMIZED
                        } else {
                            SW_SHOWNORMAL
                        },
                    );
                }
                SetForegroundWindow(h);
                self.state_dirty = true;
                return Ok(false);
            }
            8 => {
                self.onboarding_preview = None;
                self.download_target = None;
                KillTimer(h, RESTORE_TIMER);
                let saved = self.capture_window_state(cfg);
                self.pending_show = None;
                ShowWindow(h, SW_HIDE);
                set_cloaked(h, false);
                let preview_h = GetDlgItem(h, 80);
                if !preview_h.is_null() {
                    ShowWindow(preview_h, SW_HIDE);
                }
                self.preview = None;
                self.preview_pending = false;
                self.thumbs = Rc::default();
                self.preview_slot = PreviewSlot::default();
                self.cancel_draft();
                self.city_results.clear();
                // Keep WebView2 suspended for 2 minutes for instant reopen, then reclaim to 0 MB.
                if self.webview.is_warm() {
                    self.webview.suspend();
                    self.idle_reclaim_at =
                        Some(Instant::now() + Duration::from_secs(IDLE_RECLAIM_SECS));
                } else {
                    self.webview.close();
                    self.idle_reclaim_at = None;
                }
                return Ok(saved);
            }
            50 => {
                return Ok(self.capture_window_state(cfg));
            }
            9 => {
                if self.load_pending() {
                    self.cancel_draft();
                    self.refresh(&list[self.index]);
                }
                KillTimer(h, RESTORE_TIMER);
                ShowWindow(h, SW_MINIMIZE);
                return Ok(false);
            }
            3 => {
                *paused = !*paused;
                self.state_dirty = true;
                return Ok(false);
            }
            4 => cfg.always = !cfg.always,
            5 => {
                let saved = self.capture_window_state(cfg);
                PostQuitMessage(0);
                return Ok(saved);
            }
            21 => {
                cfg.follow_scene_weather();
                self.weather_refresh = None;
                self.notify("已恢复跟随场景位置");
            }
            22 => {
                wake_device(list, self.index)?;
                self.import(&list[self.index], sc, cfg)?;
                return Ok(false);
            }
            33 => {
                if self.updater.busy() {
                    return Ok(false);
                }
                self.updater.action();
                self.state_dirty = true;
                return Ok(false);
            }
            35 => {
                cfg.disable_update_check = !cfg.disable_update_check;
                if !cfg.disable_update_check {
                    self.updater.check();
                }
            }
            37 => {
                self.library.clear();
                if let Err(e) = self.reload_library() {
                    eprintln!("刷新本地壁纸库：{e}");
                }
                if !self.catalog_sync.busy() {
                    self.catalog_sync.refresh(true);
                    self.notify("正在刷新壁纸库…");
                }
                self.state_dirty = true;
                return Ok(false);
            }
            32 => {
                self.cancel_draft();
                self.notify("已取消预览，桌面保持不变");
                self.refresh(&list[self.index]);
                return Ok(false);
            }
            27 | 349 => {
                autorun(true);
                self.state_dirty = true;
            }
            28 => {
                if self.net.pending.is_some() {
                    return Ok(false);
                }
                if let Some(city) = active_city {
                    self.weather_refresh = Some(city);
                    self.weather_status = "正在刷新预报…".into();
                    self.state_dirty = true;
                }
                return Ok(false);
            }
            100..=199 => {
                self.download_target = None;
                self.index = (a - 100).min(list.len() - 1);
                if self.candidate.is_none() {
                    self.refresh(&list[self.index]);
                }
            }
            340..=344 => cfg.fps = [15, 30, 60, 90, 120][a - 340],
            345..=347 => {
                cfg.scale = [50, 75, 100][a - 345];
                PostMessageW(h, ACTION, 99, 0);
            }
            348 => cfg.battery_full = !cfg.battery_full,
            350 => cfg.disable_accent_sync = !cfg.disable_accent_sync,
            351 => cfg.disable_icon_weather = !cfg.disable_icon_weather,
            352 => cfg.disable_taskbar_weather = !cfg.disable_taskbar_weather,
            400 => {
                if !cfg.favorites.contains(&sc) {
                    self.notify("已添加到我的收藏");
                    cfg.favorites.push(sc);
                }
            }
            401 => {
                cfg.favorites.retain(|s| s != &sc);
                self.notify("已移出收藏");
            }
            _ => {}
        }
        self.state_dirty = true;
        Ok(true)
    }
}

fn edit_environment(s: &mut Scene, a: usize, date: &str) -> Result<(), String> {
    let (no_tint, sky) = (s.custom_no_tint, s.custom_sky);
    if matches!(a, 240..=308) && s.mode == 3 {
        s.mode = 0;
    }
    match a {
        6 | 7 | 200..=203 => {
            let mode = match a {
                6 => 0,
                7 => 3,
                _ => (a - 200) as u8,
            };
            if mode == 2 {
                s.mode = 2;
                s.hour.get_or_insert(12.);
                if s.kind == 0 {
                    s.kind = 1
                }
            } else {
                *s = Scene {
                    mode,
                    package: s.package.clone(),
                    ..Scene::default()
                }
            }
        }
        26 => {
            s.date = if date.trim().is_empty() {
                None
            } else {
                Some(
                    date.trim()
                        .parse()
                        .map_err(|_| "日期格式应为 YYYY-MM-DD，清空恢复自动")?,
                )
            }
        }
        210..=229 => {
            *s = Scene {
                package: s.package.clone(),
                ..Scene::preset(a - 210)
            }
        }
        240..=254 => {
            s.kind = (a - 240) as u8;
            s.weather_override =
                s.pick > 0 && s.kind != Scene::preset(s.pick.min(20) as usize - 1).kind;
            if a == 240 {
                s.mode = 0
            }
        }
        260..=264 => {
            s.season = (a - 260) as u8;
            s.frozen_water = false;
            if s.mode == 1 {
                s.mode = 0
            }
        }
        265 => {
            s.mode = 2;
            s.season = 4;
            s.frozen_water = true;
            s.hour.get_or_insert(12.);
            if s.kind == 0 {
                s.kind = 1;
            }
        }
        270..=294 => {
            if s.mode == 1 || a == 270 && s.mode == 2 {
                s.mode = 0
            }
            s.hour = (a > 270).then(|| (a - 271) as f32);
            s.absolute_hour = s.pick != 0 && s.hour.is_some();
            s.day = 0;
        }
        300..=308 => s.phase = (a > 300).then(|| (a - 301) as f32 / 8.),
        320..=324 => {
            s.day = if s.mode == 3 {
                [0, 30, 60, 300, 900][a - 320]
            } else {
                [0, 60, 300, 900, 3600][a - 320]
            }
        }
        _ => unreachable!(),
    }
    if s.mode != 2 || s.season != 4 {
        s.frozen_water = false;
    }
    s.custom_no_tint = no_tint;
    s.custom_sky = sky;
    Ok(())
}

fn custom_auto_name(stem: &str) -> String {
    let mut name = String::new();
    for ch in stem.trim().chars().filter(|c| !c.is_control()).take(40) {
        if name.len() + ch.len_utf8() > 100 {
            break;
        }
        name.push(ch);
    }
    let name = name.trim();
    if name.is_empty() {
        "自定义壁纸".to_owned()
    } else {
        name.to_owned()
    }
}

fn read_custom_image(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    const LIMIT: u64 = 32 * 1024 * 1024;
    let f = std::fs::File::open(path).map_err(|e| format!("无法读取图片：{e}"))?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    if size > LIMIT {
        return Err("图片不得超过 32 MiB".into());
    }
    let mut data = Vec::with_capacity(size as usize);
    f.take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("无法读取图片：{e}"))?;
    if data.len() as u64 > LIMIT {
        return Err("图片不得超过 32 MiB".into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires isolated LOCALAPPDATA, installed WebView2 Runtime and hidden native window; no GPU/desktop wallpaper"]
    fn actual_workshop_webview_dom() {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        };
        let home = std::env::var_os("LOCALAPPDATA").expect("isolated LOCALAPPDATA");
        assert!(std::path::PathBuf::from(home).ends_with("workshop-webview-sandbox"));
        unsafe fn pump() {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        unsafe fn eval(host: &WebViewHost, js: &str) -> serde_json::Value {
            let rx = host.qa_eval(js).unwrap();
            let started = Instant::now();
            loop {
                pump();
                match rx.try_recv() {
                    Ok(result) => {
                        return serde_json::from_str(&result.unwrap())
                            .unwrap_or(serde_json::Value::Null);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(e) => panic!("WebView script completion: {e}"),
                }
                assert!(
                    started.elapsed() < Duration::from_secs(15),
                    "WebView script timeout"
                );
            }
        }
        unsafe fn wait_js(host: &WebViewHost, js: &str) {
            let started = Instant::now();
            loop {
                if eval(host, js) == serde_json::Value::Bool(true) {
                    return;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(30),
                    "DOM condition timeout: {js}"
                );
            }
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let hwnd = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1180,
                820,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            let host = WebViewHost::new(hwnd, WEB_MSG);
            host.ensure_created();
            let started = Instant::now();
            let mut ready = false;
            while !ready {
                pump();
                assert!(!host.take_failed(), "WebView initialization failed");
                ready = host.take_messages().iter().any(|raw| {
                    matches!(serde_json::from_str::<WebAction>(raw), Ok(WebAction::Ready))
                });
                assert!(
                    started.elapsed() < Duration::from_secs(40),
                    "WebView ready timeout"
                );
            }
            let mut scene = Scene {
                package: "custom-webview-qa".into(),
                ..Default::default()
            };
            let mut state = UiStateJson {
                version: "qa".into(),
                scenes_dir: "QA isolated".into(),
                screens: vec![ScreenStateJson {
                    system_version: 0,
                    system_error: false,
                    fallback: false,
                    id: "qa".into(),
                    name: "QA".into(),
                    package_id: scene.package.clone(),
                    reason: "hidden".into(),
                    w: 1920,
                    h: 1080,
                }],
                scene: Some(SceneJson::from(&scene)),
                live_package: "".into(),
                package_name: "单图试验".into(),
                has_candidate: true,
                is_custom_image: true,
                custom_sky_available: true,
                workshop: Some(WorkshopJson {
                    name: "单图试验".into(),
                    size: 1234,
                    slots: vec![0],
                    schedule: [301, 601, 901, 1201],
                    revision: 1,
                    fallbacks: workshop_fallback_rows(1),
                    fallback_description: "当前晴图程序化调色".into(),
                    ..Default::default()
                }),
                fps: 60,
                scale: 100,
                updater: Some(UpdaterJson {
                    status: "qa".into(),
                    detail: "".into(),
                    button: "检查".into(),
                    busy: false,
                    has_update: false,
                }),
                ..Default::default()
            };
            host.post_state(serde_json::to_string(&state).unwrap());
            wait_js(
                &host,
                r#"document.getElementById('workshop-name')?.value === '单图试验' && document.body.innerText.includes('原图光影调色') && document.body.innerText.includes('天空与云层特效')"#,
            );
            assert_eq!(
                eval(
                    &host,
                    r#"(()=>{const tab=[...document.querySelectorAll('[role=tab]')].find(x=>x.textContent.includes('图层来源与回退'));if(!tab)return false;tab.click();return true})()"#
                ),
                serde_json::Value::Bool(true)
            );
            wait_js(
                &host,
                r#"document.body.innerText.includes('没有地面雪图') && document.body.innerText.includes('当前晴图程序化调色')"#,
            );
            let _ = host.take_messages();
            assert_eq!(
                eval(
                    &host,
                    r#"(()=>{let l=[...document.querySelectorAll('label')].find(x=>x.textContent.includes('原图光影调色'));if(!l)return false;l.click();return true})()"#
                ),
                serde_json::Value::Bool(true)
            );
            let started = Instant::now();
            loop {
                pump();
                if host.take_messages().iter().any(|raw| {
                    matches!(
                        serde_json::from_str::<WebAction>(raw),
                        Ok(WebAction::SetCustomEffects {
                            custom_tint: Some(false),
                            custom_sky: None,
                            glass_drops: None,
                        })
                    )
                }) {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(15),
                    "React switch action did not reach native bridge"
                );
            }
            scene.custom_no_tint = true;
            state.scene = Some(SceneJson::from(&scene));
            state.custom_sky_available = false;
            let w = state.workshop.as_mut().unwrap();
            w.slots = vec![0, 1, 6, 8, 11];
            w.fallbacks =
                workshop_fallback_rows((1 << 0) | (1 << 1) | (1 << 6) | (1 << 8) | (1 << 11));
            w.fallback_description = "保持当前底图".into();
            host.post_state(serde_json::to_string(&state).unwrap());
            wait_js(
                &host,
                r#"document.body.innerText.includes('保持当前底图') && document.body.innerText.includes('地面积雪最多到中雪') && !document.body.innerText.includes('天空与云层特效') && document.querySelectorAll('tbody tr').length===5"#,
            );
            // Test the actual WebView2 routing, including the virtual folder mapping.
            let cover =
                wallpaper::test_cover(crate::catalog::embedded_preview("mountain").unwrap());
            state.workshop = None;
            state.onboarding = true;
            state.has_candidate = false;
            state.screens[0].system_version = cover.version;
            host.post_state(serde_json::to_string(&state).unwrap());
            wait_js(
                &host,
                r#"document.querySelector('.welcome .preview-fallback-img')?.naturalWidth > 0"#,
            );
            drop(cover);
            host.close();
            DestroyWindow(hwnd);
            CoUninitialize();
            eprintln!(
                "V7_WEBVIEW_DOM_PASS fallback_tab=true real_bridge_toggle=true native_source_matrix=true actual_mask_hides_sky_switch=true"
            );
        }
    }

    #[test]
    fn workshop_trial_is_opt_in_and_preserves_effects() {
        let live = Scene {
            package: "mountain".into(),
            mode: 0,
            kind: 4,
            hour: Some(10.),
            season: 2,
            ..Default::default()
        };
        let trial = Scene {
            package: "custom-test".into(),
            mode: 2,
            kind: 11,
            hour: Some(18.),
            season: 4,
            custom_no_tint: true,
            custom_sky: true,
            ..Default::default()
        };
        let resolved = workshop_apply_scene(&live, &trial, false);
        assert_eq!(
            (resolved.mode, resolved.kind, resolved.hour, resolved.season),
            (live.mode, live.kind, live.hour, live.season)
        );
        assert_eq!(resolved.package, trial.package);
        assert!(resolved.custom_no_tint && resolved.custom_sky);
        assert!(workshop_apply_scene(&live, &trial, true) == trial);
    }

    #[test]
    fn workshop_fallbacks_use_actual_renderer_cells() {
        let rows = workshop_fallback_rows((1 << 0) | (1 << 1) | (1 << 6) | (1 << 11));
        let spring = &rows[1];
        assert_eq!((spring.base, spring.night), (1, None));
        assert_eq!((rows[2].base, rows[2].night), (0, Some(6)));
        assert_eq!(rows[4].requested, 11);
        assert_eq!(rows[4].night, None);
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn custom_options_survive_modes_and_presets() {
        let mut scene = Scene::default();
        scene.custom_no_tint = true;
        scene.custom_sky = true;
        for action in (210..230).chain(200..204) {
            edit_environment(&mut scene, action, "").unwrap();
            assert!(scene.custom_no_tint && scene.custom_sky, "{action}");
        }
    }

    #[test]
    fn automatic_photo_name_respects_utf8_byte_budget() {
        for source in [
            "汉".repeat(34),
            "😀".repeat(40),
            "a".repeat(41),
            "\x00".into(),
        ] {
            let name = custom_auto_name(&source);
            assert!(!name.is_empty() && name.len() <= 100 && name.chars().count() <= 40);
        }
    }

    #[test]
    #[ignore = "Requires isolated LOCALAPPDATA and hidden native D3D11 windows"]
    fn actual_three_builtin_settings_preview_apply() {
        let root = std::env::var_os("ATMOSPHERE_QA_BUILTINS_ROOT").expect("isolated root");
        assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
        assert!(std::path::PathBuf::from(root).ends_with("builtins-ui-sandbox"));
        let out = std::path::PathBuf::from(std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").unwrap());
        assert!(out.is_dir());
        assert!(installed().unwrap().is_empty());
        unsafe {
            let instance = GetModuleHandleW(null());
            let layer = w("AtmosphereLayer");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: layer.as_ptr(),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1096,
                728,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!hwnd.is_null());
            let background = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                960,
                540,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!background.is_null());
            let g = gpu::Renderer::new(background, 960, 540).unwrap();
            let mut list = [Screen {
                h: background,
                mon: Monitor {
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: 960,
                        bottom: 540,
                    },
                    id: "qa".into(),
                },
                gpu: g,
                thumbs: Rc::default(),
                wallpaper: Default::default(),
                layers_changed: false,
                frames: 0,
                t: 0.,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: "QA hidden".into(),
                sim: Simulation::default(),
            }];
            let initial = prepare_scene(&list[0].gpu, pack::BUILTIN).unwrap();
            list[0].apply(initial);
            let mut cfg = Config {
                fps: 60,
                scale: 100,
                disable_accent_sync: true,
                disable_update_check: true,
                ..Default::default()
            };
            cfg.onboarding_complete = true;
            cfg.common = Scene::preset(1);
            cfg.common.package = "mountain".into();
            cfg.store().unwrap();
            let mut panel = Panel::new(hwnd);
            panel.refresh(&list[0]);
            panel.reload_library().unwrap();
            panel.status(&cfg, &list, false);
            assert!(!panel.status(&cfg, &list, false));
            assert!(panel.status(&cfg, &list, true));
            assert!(panel.status(&cfg, &list, false));
            assert!(!panel.snap.library.is_empty());
            let mut paused = false;
            panel.command(32, &mut cfg, &mut list, &mut paused).unwrap();
            assert!(panel.candidate.is_none());
            assert_eq!(panel.library[0].id, pack::SYSTEM);
            assert!(!panel.library[0].removable);
            assert_eq!(panel.library[1].id, "mountain");
            // A preview, then a failed save, must leave the previous file intact.
            let original = std::fs::read(path("settings.json")).unwrap();
            let mut fresh = Config::fresh();
            panel.handle_web_message(r#"{"type":"previewOnboarding","tint":false,"sky":true,"icons":false,"taskbar":true}"#,&mut fresh,&mut list,&mut paused).unwrap();
            assert_eq!(panel.onboarding_preview, Some((false, true)));
            assert!(!fresh.common.custom_no_tint && !fresh.common.custom_sky);
            let finish = r#"{"type":"completeOnboarding","tint":false,"sky":true,"icons":false,"taskbar":true,"city":null}"#;
            let blocked = path("settings.json.tmp");
            std::fs::create_dir(&blocked).unwrap();
            panel
                .handle_web_message(finish, &mut fresh, &mut list, &mut paused)
                .unwrap();
            assert!(!fresh.onboarding_complete);
            assert_eq!(std::fs::read(path("settings.json")).unwrap(), original);
            std::fs::remove_dir(blocked).unwrap();
            panel
                .handle_web_message(finish, &mut fresh, &mut list, &mut paused)
                .unwrap();
            let saved = Config::load();
            assert!(
                saved.onboarding_complete && saved.common.custom_no_tint && saved.common.custom_sky
            );
            assert!(saved.disable_icon_weather && !saved.disable_taskbar_weather);
            assert_eq!(saved.common.package, pack::SYSTEM);
            assert!(panel.onboarding_preview.is_none());
            drop(panel);
            DestroyWindow(background);
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn read_photo_rejects_oversize_before_read() {
        let file = std::env::temp_dir().join(format!(
            "atmos-photo-limit-{}-{}.bmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .unwrap();
        f.set_len(32 * 1024 * 1024 + 1).unwrap();
        drop(f);
        let result = read_custom_image(&file);
        std::fs::remove_file(file).unwrap();
        assert!(result.unwrap_err().contains("32 MiB"));
    }

    #[test]
    #[ignore = "Requires isolated LOCALAPPDATA and hidden native D3D11 windows"]
    fn actual_workshop_native_edit_apply_cancel() {
        let root = std::env::var_os("ATMOSPHERE_QA_BUILTINS_ROOT").expect("isolated root");
        assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
        assert!(std::path::PathBuf::from(root).ends_with("workshop-ui-sandbox"));
        assert!(installed().unwrap().is_empty());
        unsafe {
            let instance = GetModuleHandleW(null());
            let layer = w("AtmosphereLayer");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: layer.as_ptr(),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1096,
                728,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!hwnd.is_null());
            let background = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                960,
                540,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!background.is_null());
            let g = gpu::Renderer::new(background, 960, 540).unwrap();
            let mut list = [Screen {
                h: background,
                mon: Monitor {
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: 960,
                        bottom: 540,
                    },
                    id: "qa".into(),
                },
                gpu: g,
                thumbs: Rc::default(),
                wallpaper: Default::default(),
                layers_changed: false,
                frames: 0,
                t: 0.,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: "QA hidden".into(),
                sim: Simulation::default(),
            }];
            let initial = prepare_scene(&list[0].gpu, pack::BUILTIN).unwrap();
            list[0].apply(initial);
            let mut cfg = Config {
                fps: 60,
                scale: 100,
                disable_accent_sync: true,
                disable_update_check: true,
                ..Default::default()
            };
            cfg.onboarding_complete = true;
            cfg.common = Scene::preset(1);
            cfg.common.package = "mountain".into();
            cfg.store().unwrap();
            let mut panel = Panel::new(hwnd);
            panel.refresh(&list[0]);
            panel.reload_library().unwrap();
            let mut paused = false;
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
            for px in bmp[54..].chunks_exact_mut(3) {
                px.copy_from_slice(&[52, 101, 150]);
            }
            let (_, _, photo) = pack::normalize_custom_image(&bmp, false, None).unwrap();
            let id = "custom-workshop-qa";
            let data = pack::build_custom_scene(
                id,
                "工作台原图",
                1,
                &[(0, photo.clone()), (1, photo.clone()), (23, photo)],
                None,
            )
            .unwrap();
            let scene = Scene {
                package: id.into(),
                ..Scene::default()
            };
            let stale = pack::build_custom_scene(
                "custom-stale-qa",
                "stale",
                1,
                &[(0, pack::parse(&data).unwrap().1[0].to_vec())],
                None,
            )
            .unwrap();
            panel.queue_photo(PhotoRequest {
                screen_id: "qa".into(),
                scene: scene.clone(),
                origin: WorkshopOrigin {
                    previous: None,
                    apply_trial: false,
                },
                work: Box::new(move || {
                    std::thread::sleep(Duration::from_millis(30));
                    Ok(stale)
                }),
            });
            let last = data.clone();
            panel.queue_photo(PhotoRequest {
                screen_id: "qa".into(),
                scene,
                origin: WorkshopOrigin {
                    previous: None,
                    apply_trial: false,
                },
                work: Box::new(move || Ok(last)),
            });
            let poll = |panel: &mut Panel, cfg: &mut Config, list: &mut [Screen]| {
                let start = Instant::now();
                while panel.load_pending() {
                    panel.poll_scene_load(cfg, list);
                    assert!(start.elapsed() < Duration::from_secs(30));
                    std::thread::sleep(Duration::from_millis(8));
                }
            };
            poll(&mut panel, &mut cfg, &mut list);
            assert!(panel.candidate.is_some() && panel.prepared_preview.is_some());
            assert_eq!(panel.candidate.as_ref().unwrap().scene.package, id);
            assert!(find_scene_file("custom-stale-qa").is_none());
            assert!(find_scene_file(id).is_none());
            panel
                .handle_web_message(
                    r#"{"type":"setCustomEffects","customTint":false}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            panel
                .handle_web_message(
                    r#"{"type":"setCustomEffects","customSky":true}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            panel
                .handle_web_message(
                    r#"{"type":"setMode","mode":1}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            assert!(
                panel.candidate.as_ref().unwrap().scene.custom_no_tint
                    && panel.candidate.as_ref().unwrap().scene.custom_sky
            );
            panel
                .handle_web_message(r#"{"type":"applyDraft"}"#, &mut cfg, &mut list, &mut paused)
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert_eq!(
                cfg.common.mode,
                Scene::preset(1).mode,
                "trial mode must not silently replace live mode"
            );
            assert!(cfg.workshop_owned.contains(id));
            assert_eq!(cfg.common.package, id);
            assert_eq!(std::fs::read(find_scene_file(id).unwrap()).unwrap(), data);
            let restored = Config::load();
            assert!(
                restored.workshop_preferences[id].no_tint && restored.workshop_preferences[id].sky
            );
            // An ordinary package may spell an owned ID differently on Windows.
            let alias = id.to_ascii_uppercase();
            let primary = pack::parse(&data).unwrap().1[0].to_vec();
            let other =
                pack::build_custom_scene(&alias, "外部同名包", 1, &[(0, primary.clone())], None)
                    .unwrap();
            let mut imported = cfg.common.clone();
            imported.package = alias;
            panel.stage(&list[0], imported, Some(other)).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert!(
                panel
                    .start_apply(&mut cfg, &mut list)
                    .unwrap_err()
                    .contains("工坊")
            );
            assert_eq!(std::fs::read(find_scene_file(id).unwrap()).unwrap(), data);
            assert_eq!(Config::load().common.package, id);
            panel.cancel_draft();

            // Re-select an existing work, change only its preview options and
            // switch to a cold summer preset before the next preview draw.
            let second = "custom-test-second";
            let b = pack::build_custom_scene(second, "另一张", 1, &[(0, primary)], None).unwrap();
            save_scene(second, &b).unwrap();
            panel.reload_library().unwrap();
            let select = |p: &mut Panel, c: &mut Config, screens: &mut [Screen], key: &str| {
                let i = p.library.iter().position(|item| item.id == key).unwrap();
                p.command(LIBRARY_BASE + i, c, screens, &mut false).unwrap();
                poll(p, c, screens);
            };
            select(&mut panel, &mut cfg, &mut list, second);
            panel.start_apply(&mut cfg, &mut list).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            select(&mut panel, &mut cfg, &mut list, id);
            panel
                .handle_web_message(
                    r#"{"type":"setCustomEffects","customTint":true,"customSky":false}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            assert_eq!(panel.draft_layers().unwrap().resident_layers_mask(), 1 << 1);
            panel
                .command(215, &mut cfg, &mut list, &mut paused)
                .unwrap();
            panel.start_apply(&mut cfg, &mut list).unwrap();
            assert!(panel.is_applying());
            assert_eq!(Config::load().common.package, second);
            poll(&mut panel, &mut cfg, &mut list);
            assert_eq!(list[0].gpu.layers.resident_layers_mask(), 1);
            assert_eq!(
                Config::load().workshop_effects(id),
                Some(Default::default())
            );
            assert_eq!(std::fs::read(find_scene_file(id).unwrap()).unwrap(), data);
            select(&mut panel, &mut cfg, &mut list, second);
            panel.start_apply(&mut cfg, &mut list).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            select(&mut panel, &mut cfg, &mut list, id);
            let selected = &panel.candidate.as_ref().unwrap().scene;
            assert!(!selected.custom_no_tint && !selected.custom_sky);
            panel.start_apply(&mut cfg, &mut list).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            remove_scene(second).unwrap();
            panel
                .handle_web_message(
                    r#"{"type":"editWorkshop","id":"custom-workshop-qa"}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert!(
                panel
                    .handle_web_message(
                        r#"{"type":"removeWorkshopSlot","slot":1}"#,
                        &mut cfg,
                        &mut list,
                        &mut paused
                    )
                    .is_err()
            );
            panel
                .handle_web_message(
                    r#"{"type":"removeWorkshopSlot","slot":1,"cascade":true}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert_eq!(panel.workshop_json.as_ref().unwrap().slots, vec![0]);
            panel.handle_web_message(r#"{"type":"workshopMeta","name":"改名试验","discrete":false,"schedule":[301,601,901,1201]}"#,&mut cfg,&mut list,&mut paused).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            panel
                .handle_web_message(
                    r#"{"type":"saveWorkshopAs"}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert_ne!(panel.candidate.as_ref().unwrap().scene.package, id);
            panel
                .handle_web_message(
                    r#"{"type":"cancelDraft"}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            assert_eq!(std::fs::read(find_scene_file(id).unwrap()).unwrap(), data);
            panel
                .handle_web_message(
                    r#"{"type":"editWorkshop","id":"custom-workshop-qa"}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            panel.handle_web_message(r#"{"type":"workshopMeta","name":"正式改名","discrete":true,"schedule":[301,601,901,1201]}"#,&mut cfg,&mut list,&mut paused).unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            panel
                .handle_web_message(
                    r#"{"type":"setMode","mode":1}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            panel
                .handle_web_message(
                    r#"{"type":"setWorkshopTrial","apply":true}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();

            panel
                .handle_web_message(r#"{"type":"applyDraft"}"#, &mut cfg, &mut list, &mut paused)
                .unwrap();
            poll(&mut panel, &mut cfg, &mut list);
            assert_eq!(cfg.common.mode, 1, "explicit trial environment opt-in");
            let final_data = std::fs::read(find_scene_file(id).unwrap()).unwrap();
            let (m, slots) = pack::parse(&final_data).unwrap();
            assert_eq!(
                (m.id.as_str(), m.name.as_str(), m.version),
                (id, "正式改名", 2)
            );
            assert_eq!(m.seasons.unwrap().mode, pack::SeasonMode::Discrete);
            assert_eq!(slots[0], pack::parse(&data).unwrap().1[0]);
            panel
                .handle_web_message(
                    r#"{"type":"removeWallpaper","id":"custom-workshop-qa"}"#,
                    &mut cfg,
                    &mut list,
                    &mut paused,
                )
                .unwrap();
            assert!(find_scene_file(id).is_none());
            assert!(!Config::load().workshop_owned.contains(id));
            eprintln!(
                "V7_WORKSHOP_NATIVE_PASS id_preserved=true cancel_unchanged=true ownership_removed=true"
            );
            drop(panel);
            DestroyWindow(background);
            DestroyWindow(hwnd);
        }
    }

    #[test]
    #[ignore = "Actual hidden two-device D3D windows and isolated settings required"]
    fn async_copy_mode_and_frozen_last_frame() {
        copy_mode(false);
    }

    #[test]
    #[ignore = "Hidden shared D3D device and isolated settings required"]
    fn shared_copy_mode_and_frozen_last_frame() {
        copy_mode(true);
    }

    fn copy_mode(shared: bool) {
        let root = std::env::var_os("ATMOSPHERE_QA_BUILTINS_ROOT").unwrap();
        assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
        assert!(std::path::PathBuf::from(root).ends_with("switch-two-devices-sandbox"));
        save_scene("alpine-meadow", pack::ALPINE_MEADOW).unwrap();
        unsafe {
            let instance = GetModuleHandleW(null());
            let cls = w("AtmosphereLayer");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: cls.as_ptr(),
                ..Default::default()
            });
            let window = |width, height| {
                CreateWindowExW(
                    0,
                    w("STATIC").as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    width,
                    height,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                )
            };
            let hwnd = window(1096, 728);
            let mut list: Vec<Screen> = Vec::new();
            for (i, (w, h)) in [(960, 540), (1720, 720)].into_iter().enumerate() {
                let hwnd = window(w, h);
                assert!(!hwnd.is_null());
                let peer = list.first().filter(|_| shared);
                let mut screen = Screen {
                    h: hwnd,
                    mon: Monitor {
                        rect: RECT {
                            left: 0,
                            top: 0,
                            right: w,
                            bottom: h,
                        },
                        id: format!("qa-{i}"),
                    },
                    gpu: gpu::Renderer::for_screen(hwnd, w as _, h as _, peer.map(|p| &p.gpu))
                        .unwrap(),
                    thumbs: Rc::default(),
                    wallpaper: Default::default(),
                    layers_changed: false,
                    frames: 0,
                    t: 0.,
                    last: None,
                    quiet_since: None,
                    restore_retry: None,
                    reason: "QA frozen".into(),
                    sim: Simulation::default(),
                };
                let scene = match peer {
                    Some(p) => (p.gpu.layers.clone(), p.thumbs.clone()),
                    None => prepare_scene(&screen.gpu, pack::BUILTIN).unwrap(),
                };
                screen.apply(scene);
                list.push(screen);
            }
            let mut cfg = Config {
                fps: 60,
                scale: 100,
                disable_accent_sync: true,
                disable_update_check: true,
                ..Default::default()
            };
            cfg.onboarding_complete = true;
            cfg.common = Scene::preset(1);
            cfg.common.package = "mountain".into();
            let mut sim = Simulation::default();
            sim.tick(&cfg.common, &cfg, 0.);
            let mut params = sim.params;
            params[22] = -1.;
            list[1].gpu.draw(params, false).unwrap();
            let old_frame = list[1].gpu.capture_rgba8().unwrap();
            assert_eq!(list[0].gpu.device_key() == list[1].gpu.device_key(), shared);
            let mut panel = Panel::new(hwnd);
            panel.refresh(&list[0]);
            panel.reload_library().unwrap();
            let meadow = panel
                .library
                .iter()
                .position(|entry| entry.id == "alpine-meadow")
                .unwrap();
            let mut paused = true;
            panel
                .command(LIBRARY_BASE + meadow, &mut cfg, &mut list, &mut paused)
                .unwrap();
            let timer = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert!(timer.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8))
            }
            let key = panel.preview.as_ref().unwrap().texture_key();
            panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
            assert_eq!(panel.is_applying(), !shared);
            let start = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8));
            }
            assert_eq!(cfg.common.package, "alpine-meadow");
            assert_eq!(list[0].gpu.texture_key(), key);
            assert_eq!(list[1].gpu.capture_rgba8().unwrap(), old_frame);
            drop(panel);
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn absolute_time_survives_same_preset_hour() {
        let mut scene = Scene::preset(4);
        assert_eq!(time_title(&scene), "日落后 2 小时");
        edit_environment(&mut scene, 293, "").unwrap();
        assert_eq!(time_title(&scene), "22:00");
        assert!(scene.modified());
        assert_eq!(scene.solar_pick(), 0);
        edit_environment(&mut scene, 214, "").unwrap();
        assert!(!scene.modified());
        assert_eq!(scene.solar_pick(), 5);
    }

    #[test]
    fn following_weather_keeps_other_overrides() {
        let mut scene = Scene {
            package: "lighthouse-coast".into(),
            ..Scene::preset(4)
        };
        edit_environment(&mut scene, 26, "2026-01-24").unwrap();
        let before = scene.clone();
        edit_environment(&mut scene, 240, "").unwrap();
        assert_eq!((scene.mode, scene.kind), (0, 0));
        assert_eq!(
            (
                scene.season,
                scene.phase,
                scene.date,
                scene.hour,
                scene.package.as_str()
            ),
            (
                before.season,
                before.phase,
                before.date,
                before.hour,
                before.package.as_str()
            )
        );
        assert_eq!(time_title(&scene), "日落后 2 小时");
    }

    #[test]
    fn manual_weather_survives_config_upgrade() {
        let mut scene = Scene::preset(16);
        edit_environment(&mut scene, 251, "").unwrap();
        assert_eq!(scene.pick, 17);
        assert!(scene.weather_override && scene.modified());
        let mut cfg = Config {
            common: scene,
            ..Config::default()
        };
        cfg.refresh_named_presets();
        assert_eq!(cfg.common.kind, 11);
    }

    #[test]
    fn web_action_json_deserializes_cleanly() {
        let msg = r#"{"type":"setHour","hour":15.5}"#;
        let parsed: WebAction = serde_json::from_str(msg).unwrap();
        assert!(matches!(parsed, WebAction::SetHour { hour: Some(h) } if (h - 15.5).abs() < 1e-4));

        let slot =
            r#"{"type":"previewSlot","visible":true,"x":24,"y":72,"w":480,"h":270,"radius":4}"#;
        let parsed_slot: WebAction = serde_json::from_str(slot).unwrap();
        assert!(matches!(
            parsed_slot,
            WebAction::PreviewSlot {
                visible: true,
                w: 480,
                h: 270,
                ..
            }
        ));

        let paint: WebAction = serde_json::from_str(r#"{"type":"firstPaint"}"#).unwrap();
        assert!(matches!(paint, WebAction::FirstPaint));

        let resize: WebAction =
            serde_json::from_str(r#"{"type":"windowResize","edge":"se"}"#).unwrap();
        assert!(matches!(resize, WebAction::WindowResize { ref edge } if edge == "se"));

        let cfg = Config {
            window: Some(WindowState {
                x: 120,
                y: 80,
                w: 1280,
                h: 860,
                maximized: true,
            }),
            ..Config::default()
        };
        let encoded = serde_json::to_string(&cfg).unwrap();
        let decoded: Config = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.window, cfg.window);
    }
}

#[cfg(test)]
mod fixed_ice_environment_tests {
    use super::*;
    #[test]
    fn fixed_ice_selection_is_explicit_and_resets_in_other_modes() {
        let mut sc = Scene {
            mode: 2,
            package: "sample".into(),
            ..Scene::default()
        };
        edit_environment(&mut sc, 265, "").unwrap();
        assert_eq!(sc.mode, 2);
        assert_eq!(sc.season, 4);
        assert!(sc.frozen_water);
        assert!(scene_title(&sc).contains("冻河"));
        edit_environment(&mut sc, 241, "").unwrap();
        assert!(sc.frozen_water);
        edit_environment(&mut sc, 264, "").unwrap();
        assert!(!sc.frozen_water);
        edit_environment(&mut sc, 265, "").unwrap();
        edit_environment(&mut sc, 240, "").unwrap();
        assert!(!sc.frozen_water);
        assert_eq!(sc.mode, 0);
        edit_environment(&mut sc, 265, "").unwrap();
        edit_environment(&mut sc, 225, "").unwrap();
        assert!(!sc.frozen_water);
        assert_eq!(sc.season, 4);
        let json = serde_json::to_vec(&sc).unwrap();
        let legacy: Scene = serde_json::from_str("{\"mode\":2,\"season\":4}").unwrap();
        assert!(!legacy.frozen_water);
        assert!(serde_json::from_slice::<Scene>(&json).unwrap() == sc);
    }
}
