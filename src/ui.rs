use super::*;
use crate::model::*;
use crate::scene_loader as loader;
use crate::ui_draw::*;
use crate::weather::*;
use windows_sys::Win32::{Graphics::Dwm::*, System::Registry::*, UI::Controls::Dialogs::*};

pub const WIN_W: f32 = 1096.0;
pub const WIN_H: f32 = 674.0;
// Shared settings layout, in logical pixels. Scale once at the drawing / HWND boundary.
const NAV_H: f32 = 64.;
const HEADER_H: f32 = NAV_H + 16.;
const PAD: f32 = 30.;
const BOTTOM_PAD: f32 = 16.0;
const CARD_PAD: f32 = 18.0;
const CARD_GAP: f32 = 12.;
const CARD_RADIUS: f32 = 16.;
const SECTION_H: f32 = 28.0;
const SECTION_OFFSET: f32 = SECTION_H + 12.0;
const CONTROL_H: f32 = 38.0;
const HERO_W: f32 = WIN_W - 2. * PAD;
const QUICK_H: f32 = 160.;
const COMPACT_H: f32 = 32.0;
const CONTROL_RADIUS: f32 = 10.0;
const COMPACT_RADIUS: f32 = 7.0;
const CONTROL_GAP: f32 = 10.0;
const EDIT_H: f32 = 20.0;
const EDIT_INSET: f32 = (CONTROL_H - EDIT_H) * 0.5;
const SEARCH_Y: f32 = 197.;
const DATE_Y: f32 = 96.0;

const PREVIEW_W: f32 = 514.;
const PREVIEW_H: f32 = 226.;
const QUICK_COUNT: usize = 3;
pub const MOTION_TIMER: usize = 2;
const LIBRARY_BASE: usize = 10_000;

const EM_SETCUEBANNER: u32 = 0x1501;
const TME_LEAVE: u32 = 0x0002;
const IDC_HAND_ID: *const u16 = 32649 as *const u16;
const IDC_ARROW_ID: *const u16 = 32512 as *const u16;

// Windows 11 DWM attributes (no-op safely on Windows 10)
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;

#[derive(Clone, PartialEq)]
struct ScreenInfo {
    name: String,
    layer: usize,
    image: Thumbnails,
    reason: String,
    w: i32,
    h: i32,
}

#[derive(Clone, Default, PartialEq)]
struct Snapshot {
    forecast_age: i64,
    net_busy: bool,
    update_status: String,
    update_detail: String,
    update_busy: bool,
    has_update: bool,
    live_package: String,
    forecast: Option<Forecast>,
    battery: bool,
    screens: Vec<ScreenInfo>,
    paused: bool,
    always: bool,
    independent: bool,
    scene: Scene,
    package_name: String,
    has_candidate: bool,
    loading: bool,
    applying: bool,
    city: Option<City>,
    weather_manual: bool,
    declared_location: bool,
    fallback_city: bool,
    supports_frozen: bool,
    frozen_water: bool,
    weather_tag: String,
    net_status: String,
    fps: u32,
    scale: u32,
    battery_full: bool,
    icon_weather: bool,
    taskbar_weather: bool,
    sync_accent: bool,
    autorun: bool,
    disable_update_check: bool,
    favorites: Vec<Scene>,
}

#[derive(Clone, Copy, PartialEq)]
enum HitId {
    Expand,
    Nav(u8),
    QuickPage(bool),
    Open(u8),
    Cmd(usize),
    CmdAt(usize),
    Minimize,
    Close,
    Pane(ScenePane),
    ClearDate,
    ScrollThumb,
    ScrollTrack,
}

#[derive(Clone, Copy)]
struct HitItem {
    rect: BoxF,
    id: HitId,
    enabled: bool,
    cursor_hand: bool,
}

const NAV_ITEMS: [&str; 6] = [
    "我的壁纸",
    "壁纸库",
    "环境模拟",
    "天气与位置",
    "显示器与播放",
    "性能与常规",
];

#[derive(Clone, Copy, PartialEq)]
enum ScenePane {
    Presets,
    Details,
    Favorites,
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

unsafe fn text(h: HWND, id: i32) -> String {
    let mut buf = [0; 256];
    let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), 256);
    String::from_utf16_lossy(&buf[..n as usize])
}

unsafe fn set_text(h: HWND, id: i32, value: &str) {
    SetDlgItemTextW(h, id, w(value).as_ptr());
}

fn reason_colors(reason: &str) -> (u32, u32, u32) {
    match reason {
        "播放中" => (GREEN_FG, GREEN_BG, GREEN_DOT),
        "窗口遮挡" => (AMBER_FG, AMBER_BG, AMBER_DOT),
        "手动暂停" => (SLATE_FG, SLATE_BG, SLATE_DOT),
        "锁屏" | "息屏或休眠" => (PURPLE_FG, PURPLE_BG, PURPLE_DOT),
        _ => (SLATE_FG, SLATE_BG, SLATE_DOT),
    }
}

fn season_label(season: u8) -> &'static str {
    ["自动", "夏季", "春季", "秋季", "冬季"][season.min(4) as usize]
}

fn phase_label(phase: Option<f32>) -> String {
    match phase {
        None => "自动".into(),
        Some(v) => {
            let names = [
                "新月",
                "娥眉月",
                "上弦月",
                "盈凸月",
                "满月",
                "亏凸月",
                "下弦月",
                "残月",
            ];
            let idx = (v * 8.0).round() as usize % 8;
            names[idx].into()
        }
    }
}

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

fn apply_dwm_style(h: HWND) {
    unsafe {
        let dark: u32 = 0;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const u32).cast(),
            4,
        );
        let corner: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            4,
        );
        let bdr = colorref(BORDER);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&bdr as *const u32).cast(), 4);
    }
}

pub type Thumbnails = Rc<[Option<Thumbnail>]>;
pub type PreparedScene = (gpu::Layers, Thumbnails);

// Preserve texture slots even if only part of the scene was decoded.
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

fn thumbnail_layer(sc: &Scene) -> usize {
    match (sc.kind, sc.hour, sc.season) {
        (10..=14, _, _) => 4,
        (5, _, _) => 5,
        (_, Some(v), _) if !(6.0..19.0).contains(&v) => 6,
        (_, _, 2) => 1,
        (_, _, 3) => 2,
        (_, _, 4) => 3,
        _ => 0,
    }
}

pub struct Draft {
    pub scene: Scene,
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
struct Wallpaper {
    id: String,
    name: String,
    cover: Option<Thumbnail>,
    removable: bool,
    installed: bool,
    official: Option<crate::catalog::OfficialScene>,
}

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
fn nav_slot(page: u8) -> (f32, f32) {
    let width = |name: &str| name.chars().count() as f32 * 15.;
    let x = 294.
        + NAV_ITEMS[..page as usize]
            .iter()
            .map(|v| width(v) + 39.)
            .sum::<f32>();
    (x, width(NAV_ITEMS[page as usize]))
}
pub struct Panel {
    pub h: HWND,
    pub index: usize,
    pub preview: Option<gpu::Renderer>,
    pub candidate: Option<Draft>,
    worker: loader::Worker,
    pending_load: Option<ActiveLoad>,
    prepared_preview: Option<PreparedScene>,
    preview_source: Option<loader::Source>,
    preview_variant_target: Option<bool>,
    preview_variant_failed: Option<bool>,
    library: Vec<Wallpaper>,
    library_files: CatalogFiles,
    official_catalog: Vec<crate::catalog::OfficialScene>,
    catalog_sync: crate::catalog::CatalogSync,
    downloader: crate::catalog::SceneDownloader,
    covers: Option<std::sync::mpsc::Receiver<(usize, Thumbnail)>>,
    expanded: bool,
    keyboard: Option<HitId>,
    motion: Option<(Instant, HitId)>,
    notice: Option<(Instant, String)>,
    pub sim: Simulation,
    pub transition: Option<Instant>,
    pub last: Instant,
    // Geocoding only. Live weather requests use the main-loop keyed scheduler.
    pub net: Network,
    pub weather_refresh: Option<City>,
    pub weather_status: String,
    pub updater: crate::update::Updater,
    page: u8,
    pane: ScenePane,
    thumbs: Thumbnails,
    first_frame: Option<Canvas>,
    preview_pending: bool,
    dpi: i32,
    fonts: Fonts,
    logo: HICON,
    snap: Snapshot,
    hits: Vec<HitItem>,
    hover: Option<HitId>,
    pressed: Option<HitId>,
    tracking: bool,
    scroll: [f32; NAV_ITEMS.len()],
    quick_page: usize,
    ratio: f32,
    max_scroll: f32,
    scrollbar_track: BoxF,
    scrollbar_thumb: BoxF,
    dragging_thumb: bool,
    drag_start_y: f32,
    drag_start_scroll: f32,
    hover_scrollbar: bool,
    dropdown_anchor: Option<(usize, POINT)>,
    edit_bg: HBRUSH,
}

impl Panel {
    // The borderless client is the whole window, including its draggable navigation bar.
    unsafe fn size_window(h: HWND, dpi: i32, height: f32, suggested: Option<&RECT>) -> i32 {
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
        let (mut x, mut y) = (0, 0);
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let area = info.rcWork;
            let aw = area.right - area.left;
            let ah = area.bottom - area.top;
            scale = dpi
                .min(aw * 96 / WIN_W as i32)
                .min(ah * 96 / height.ceil() as i32)
                .max(1);
            let dx = aw - (WIN_W * scale as f32 / 96.0).round() as i32;
            let dy = ah - (height * scale as f32 / 96.0).round() as i32;
            x = suggested.map_or(area.left + dx / 2, |r| {
                r.left.clamp(area.left, area.left + dx)
            });
            y = suggested.map_or(area.top + dy / 2, |r| r.top.clamp(area.top, area.top + dy));
        } else {
            flags |= SWP_NOMOVE;
        }
        let px = |v: f32| (v * scale as f32 / 96.0).round() as i32;
        SetWindowPos(h, null_mut(), x, y, px(WIN_W), px(height), flags);
        scale
    }

    pub unsafe fn new(h: HWND) -> Self {
        apply_dwm_style(h);
        let dpi = Self::size_window(h, GetDpiForWindow(h).max(96) as i32, WIN_H, None);
        let fonts = Fonts::new(dpi);
        let edit_bg = CreateSolidBrush(colorref(BG_CARD));
        let px = |n: f32| (n * dpi as f32 / 96.0).round() as i32;

        let preview_h = CreateWindowExW(
            0,
            w("AtmosphereLayer").as_ptr(),
            w("").as_ptr(),
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
            0,
            0,
            px(PREVIEW_W),
            px(PREVIEW_H),
            h,
            80 as _,
            GetModuleHandleW(null()),
            null(),
        );
        let _ = preview_h;

        // Native borderless EDIT controls (for full Chinese IME support)
        let make_edit = |id: i32, cue: &str| {
            let item = CreateWindowExW(
                0,
                w("EDIT").as_ptr(),
                w("").as_ptr(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                px(160.0),
                px(22.0),
                h,
                id as usize as _,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(item, WM_SETFONT, fonts.body as _, 1);
            SendMessageW(item, EM_SETCUEBANNER, 1, w(cue).as_ptr() as isize);
        };
        make_edit(83, "输入城市名，如：无锡、上海、东京");
        make_edit(85, "YYYY-MM-DD（留空为自动）");

        let mut panel = Self {
            h,
            index: 0,
            preview: None,
            candidate: None,
            worker: loader::Worker::new(),
            pending_load: None,
            prepared_preview: None,
            preview_source: None,
            preview_variant_target: None,
            preview_variant_failed: None,
            library: Vec::new(),
            library_files: Vec::new(),
            official_catalog: crate::catalog::initial_catalog(),
            catalog_sync: crate::catalog::CatalogSync::new(),
            downloader: crate::catalog::SceneDownloader::new(),
            covers: None,
            expanded: false,
            keyboard: None,
            motion: None,
            notice: None,
            sim: Simulation::default(),
            transition: None,
            last: Instant::now(),
            net: Network::new(),
            weather_refresh: None,
            weather_status: String::new(),
            updater: crate::update::Updater::new(),
            page: 0,
            pane: ScenePane::Presets,
            thumbs: Rc::default(),
            first_frame: None,
            preview_pending: false,
            dpi,
            fonts,
            logo: load_app_icon(96),
            snap: Snapshot {
                fps: 60,
                scale: 100,
                package_name: "山谷林海".into(),
                weather_tag: "离线模拟".into(),
                autorun: autorun(false),
                ..Default::default()
            },
            hits: Vec::with_capacity(64),
            hover: None,
            pressed: None,
            tracking: false,
            scroll: [0.0; NAV_ITEMS.len()],
            quick_page: 0,
            ratio: HERO_W / (WIN_H - HEADER_H - QUICK_H),
            max_scroll: 0.0,
            scrollbar_track: BoxF::default(),
            scrollbar_thumb: BoxF::default(),
            dragging_thumb: false,
            drag_start_y: 0.0,
            drag_start_scroll: 0.0,
            hover_scrollbar: false,
            dropdown_anchor: None,
            edit_bg,
        };
        panel.sync_child_windows();
        panel
    }

    pub fn edit_bg_brush(&self) -> HBRUSH {
        self.edit_bg
    }

    pub fn first_frame_ready(&self) -> bool {
        self.first_frame.is_some()
    }

    pub fn preview_active(&self) -> bool {
        unsafe {
            IsWindowVisible(self.h) != 0 && IsIconic(self.h) == 0 && matches!(self.page, 0 | 2)
        }
    }

    fn px(&self, logical: f32) -> f32 {
        logical * self.dpi as f32 / 96.0
    }

    fn client_size(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.h, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    }

    fn hero_height(&self) -> f32 {
        (HERO_W / self.ratio).clamp(270., HERO_W * 0.75)
    }

    fn window_height(&self) -> f32 {
        HEADER_H + self.hero_height() + QUICK_H
    }

    fn preview_card_height(&self) -> f32 {
        (PREVIEW_W / self.ratio).clamp(PREVIEW_H, PREVIEW_W * 0.75) + 30.
    }

    fn preview_rect(&self) -> BoxF {
        let (x, y, w, h) = if self.expanded {
            (PAD, HEADER_H, HERO_W, self.window_height() - HEADER_H - 68.)
        } else if self.page == 0 {
            (PAD, HEADER_H, HERO_W, self.hero_height())
        } else {
            (
                PAD + 15.,
                HEADER_H + 15.,
                PREVIEW_W,
                self.preview_card_height() - 30.,
            )
        };
        let pw = w.min(h * self.ratio);
        let ph = pw / self.ratio;
        let px = |n| self.px(n).round();
        BoxF::new(
            px(x + (w - pw) * 0.5),
            px(y + (h - ph) * 0.5),
            px(pw),
            px(ph),
        )
    }

    fn preview_radius(&self) -> f32 {
        self.px(if self.page == 0 { 16. } else { 12. }).round()
    }

    fn scroll_viewport(&self) -> (f32, f32) {
        let top = self.px(HEADER_H
            + match self.page {
                0 => self.hero_height(),
                2 => self.preview_card_height(),
                _ => 0.,
            });
        (top, self.client_size().1 as f32)
    }

    unsafe fn sync_child_windows(&mut self) {
        let r = self.preview_rect();
        let (pw, ph) = (r.w as i32, r.h as i32);
        let preview_h = GetDlgItem(self.h, 80);
        if !preview_h.is_null() {
            if matches!(self.page, 0 | 2) {
                if let Some(preview) = self.preview.as_mut()
                    && preview.resize_preview(pw as _, ph as _).is_err()
                {
                    self.preview = None;
                    self.preview_pending = true;
                }
                let rr = self.preview_radius() as i32;
                SetWindowRgn(
                    preview_h,
                    CreateRoundRectRgn(0, 0, pw + 1, ph + 1, rr * 2, rr * 2),
                    1,
                );
                let (x, y) = (r.x as i32, r.y as i32);
                SetWindowPos(
                    preview_h,
                    null_mut(),
                    x,
                    y,
                    pw,
                    ph,
                    SWP_NOZORDER | SWP_NOACTIVATE,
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

        // City search EDIT (weather)
        let city_edit = GetDlgItem(self.h, 83);
        if !city_edit.is_null() {
            if self.page == 3 {
                let sc = self.scroll[self.page as usize];
                let x = self.px(PAD + CARD_PAD + 26.0).round() as i32;
                let y = (self.px(HEADER_H + SEARCH_Y + EDIT_INSET) - sc).round() as i32;
                let w = self.client_size().0 - self.px(2.0 * PAD + 225.0).round() as i32;
                let h = self.px(EDIT_H).round() as i32;
                SetWindowPos(
                    city_edit,
                    null_mut(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                ShowWindow(city_edit, SW_SHOWNA);
            } else {
                ShowWindow(city_edit, SW_HIDE);
            }
        }

        // Date EDIT (environment, inside scrollable area)
        let date_edit = GetDlgItem(self.h, 85);
        if !date_edit.is_null() {
            if self.page == 2 && !self.expanded && self.pane == ScenePane::Details {
                let (vtop, vbot) = self.scroll_viewport();
                let sc = self.scroll[self.page as usize];
                let x = self.px(PAD + CARD_PAD + 8.0).round() as i32;
                let y_raw = vtop + self.px(CARD_GAP + SECTION_OFFSET + DATE_Y + EDIT_INSET) - sc;
                let h = self.px(EDIT_H).round() as i32;
                let w = self.px(210.0).round() as i32;
                if y_raw >= vtop + 2.0 && y_raw + h as f32 <= vbot - 2.0 {
                    SetWindowPos(
                        date_edit,
                        null_mut(),
                        x,
                        y_raw.round() as i32,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    ShowWindow(date_edit, SW_SHOWNA);
                } else {
                    ShowWindow(date_edit, SW_HIDE);
                }
            } else {
                ShowWindow(date_edit, SW_HIDE);
            }
        }
    }

    pub unsafe fn invalidate(&self) {
        InvalidateRect(self.h, null(), 0);
    }

    pub unsafe fn status(&mut self, cfg: &Config, list: &[Screen], paused: bool) -> bool {
        let mut covers_changed = false;
        if let Some(rx) = &self.covers {
            for (j, cover) in rx.try_iter() {
                if let Some(item) = self.library.get_mut(j) {
                    covers_changed = true;
                    item.cover = Some(cover)
                }
            }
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
        let declared_location = location.is_some();

        let weather_tag = if sc.mode == 2 || sc.kind != 0 && sc.mode != 3 {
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
        if !pack::same_scene(&self.snap.live_package, &cfg.scene(id).package)
            && let Some(j) = self
                .library
                .iter()
                .position(|item| pack::same_scene(&item.id, &cfg.scene(id).package))
        {
            self.quick_page = j / QUICK_COUNT;
        }
        let snapshot = Snapshot {
            forecast_age: forecast.map_or(0, |f| {
                chrono::Utc::now().timestamp().saturating_sub(f.at).max(0) / 60
            }),
            net_busy: self.net.pending.is_some(),
            update_status: self.updater.status.clone(),
            update_detail: self.updater.detail.clone(),
            update_busy: self.updater.busy(),
            has_update: self.updater.has_update(),
            battery,
            forecast: forecast.map(Forecast::display_snapshot),
            live_package: cfg.scene(id).package.clone(),
            screens: list
                .iter()
                .map(|s| ScreenInfo {
                    name: s.gpu.layers.name.clone(),
                    image: s.thumbs.clone(),
                    layer: thumbnail_layer(cfg.scene(&s.mon.id)),
                    reason: s.reason.clone(),
                    w: s.mon.rect.right - s.mon.rect.left,
                    h: s.mon.rect.bottom - s.mon.rect.top,
                })
                .collect(),
            paused,
            always: cfg.always,
            independent: cfg.independent,
            scene: sc,
            package_name,
            has_candidate: self.candidate.is_some(),
            loading: self.load_pending(),
            applying: self.is_applying(),
            city: city.cloned(),
            weather_manual: cfg.weather_manual,
            declared_location,
            fallback_city: cfg.city.is_some(),
            supports_frozen,
            frozen_water,
            weather_tag,
            net_status: if self.net.status.is_empty() {
                self.weather_status.clone()
            } else {
                self.net.status.clone()
            },
            fps: cfg.fps,
            scale: cfg.scale,
            battery_full: cfg.battery_full,
            icon_weather: !cfg.disable_icon_weather,
            taskbar_weather: !cfg.disable_taskbar_weather,
            sync_accent: !cfg.disable_accent_sync,
            autorun: autorun(false),
            disable_update_check: cfg.disable_update_check,
            favorites: cfg.favorites.clone(),
        };
        let changed = covers_changed || self.snap != snapshot;
        if changed {
            self.snap = snapshot;
            self.invalidate();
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
        let rect = screen.mon.rect;
        let ratio = (rect.right - rect.left).max(1) as f32 / (rect.bottom - rect.top).max(1) as f32;
        if self.ratio != ratio {
            self.ratio = ratio;
            let mut bounds = RECT::default();
            let suggested =
                if IsWindowVisible(self.h) != 0 && GetWindowRect(self.h, &mut bounds) != 0 {
                    &bounds as *const RECT
                } else {
                    null()
                };
            self.handle_dpi_changed(GetDpiForWindow(self.h) as i32, suggested);
        }
        if self.candidate.is_none() {
            self.thumbs = screen.thumbs.clone();
        }
        self.preview_pending = true;
        self.sim = Simulation::default();
        self.sync_child_windows();
        self.invalidate();
    }

    pub unsafe fn prepare_preview(&mut self, screen: &Screen) -> Result<(), String> {
        if !screen.gpu.scene_resident() && self.prepared_preview.is_none() {
            return Ok(());
        }
        if !std::mem::take(&mut self.preview_pending) {
            return Ok(());
        }
        let target = GetDlgItem(self.h, 80);
        let mut rect = RECT::default();
        GetClientRect(target, &mut rect);
        let mut preview = screen
            .gpu
            .preview(target, rect.right.max(1) as _, rect.bottom.max(1) as _)
            .map_err(|e| e.to_string())?;
        if let Some((layers, thumbs)) = &self.prepared_preview {
            preview.layers = layers.clone();
            self.thumbs = thumbs.clone();
        } else {
            self.thumbs = screen.thumbs.clone();
        }
        self.preview = Some(preview);
        self.last = Instant::now();
        self.invalidate();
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

        enum CoverTask {
            Installed(String),
            Official(crate::catalog::OfficialScene),
        }

        let mut library = Vec::new();
        let mut tasks = Vec::new();
        for (id, label) in entries {
            let name = label
                .split(" · ")
                .next()
                .unwrap_or(&label)
                .replace("&&", "&");
            let removable = pack::builtin(&id).is_none() || label.contains("本地更新");
            let official = self
                .official_catalog
                .iter()
                .find(|s| pack::same_scene(&s.id, &id))
                .cloned();
            tasks.push(CoverTask::Installed(id.clone()));
            library.push(Wallpaper {
                id,
                name,
                cover: None,
                removable,
                installed: true,
                official,
            });
        }
        for scene in &self.official_catalog {
            if library.iter().any(|w| pack::same_scene(&w.id, &scene.id)) {
                continue;
            }
            tasks.push(CoverTask::Official(scene.clone()));
            library.push(Wallpaper {
                id: scene.id.clone(),
                name: scene.name.clone(),
                cover: None,
                removable: false,
                installed: false,
                official: Some(scene.clone()),
            });
        }

        let (send, recv) = std::sync::mpsc::channel();
        self.covers = Some(recv);
        std::thread::spawn(move || {
            for (j, task) in tasks.into_iter().enumerate() {
                match task {
                    CoverTask::Installed(id) => {
                        let Ok(bytes) = package(&id) else { continue };
                        let Ok((_, layers)) = pack::parse(&bytes) else {
                            continue;
                        };
                        let layer = match id.as_str() {
                            "" => 2,
                            "lighthouse-coast" => 1,
                            _ => 0,
                        };
                        if let Ok((w, h, rgba)) = pack::decode(layers[layer], false)
                            && send.send((j, Thumbnail::sample(w, h, &rgba))).is_err()
                        {
                            break;
                        }
                    }
                    CoverTask::Official(scene) => {
                        let Some(bytes) = crate::catalog::fetch_preview(&scene) else {
                            continue;
                        };
                        if let Ok((w, h, rgba)) = pack::decode_preview(&bytes)
                            && send.send((j, Thumbnail::sample(w, h, &rgba))).is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        self.library = library;
        Ok(())
    }

    // OS-driven minimization/lock can bypass our custom titlebar actions.
    pub unsafe fn cancel_hidden_load(&mut self, screen: &Screen) {
        if self.load_pending() {
            self.cancel_draft();
            self.refresh(screen);
        }
    }
    // The preview shares scene SRVs on the same D3D device; release its references
    // only when the settings window is hidden and there is no draft to preserve.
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

    /// Switch a prepared draft's complete visual/depth variant atomically.
    /// Old textures, metadata and preview remain intact during decoding and on
    /// failure. Fast changes cancel the obsolete variant generation.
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
            },
            vec![LoadTarget::new(self.index, screen)],
        ));
        self.invalidate();
    }
    pub fn load_pending(&self) -> bool {
        self.pending_load.is_some()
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
        self.pending_load = None;
        self.prepared_preview = None;
        self.preview_source = None;
        self.preview_variant_target = None;
        self.preview_variant_failed = None;
        self.candidate = None;
    }
    // The selected monitor's preview is on its own immediate context. Retain the
    // live texture set until the complete new set is ready.
    unsafe fn stage(
        &mut self,
        screen: &Screen,
        scene: Scene,
        import: Option<Vec<u8>>,
    ) -> Result<(), String> {
        self.cancel_draft();
        let imported = import.map(std::sync::Arc::<[u8]>::from);
        let name = if let Some(data) = &imported {
            pack::parse(data)?.0.name
        } else {
            self.library
                .iter()
                .find(|x| pack::same_scene(&x.id, &scene.package))
                .map(|x| x.name.clone())
                .or_else(|| pack::builtin(&scene.package).map(|b| b.name.to_owned()))
                .unwrap_or_else(|| scene.package.clone())
        };
        let fixed_ice = scene.mode == 2 && scene.season == 4 && scene.frozen_water;
        let req = if let Some(data) = &imported {
            loader::Request::ExactFor {
                source: loader::Source::imported(data.clone()).with_frozen(fixed_ice),
                scene: Box::new(scene.clone()),
                cfg: Box::new(Config::default()),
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
        set_text(
            self.h,
            85,
            &scene.date.map(|d| d.to_string()).unwrap_or_default(),
        );
        self.candidate = Some(Draft {
            scene,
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
        self.invalidate();
        Ok(())
    }
    pub fn catalog_busy(&self) -> bool {
        self.catalog_sync.busy() || self.downloader.active_id().is_some()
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
                self.invalidate();
                activity = true;
            }
            crate::catalog::CatalogPoll::Failed { error, manual } => {
                if manual {
                    self.notify(&format!("刷新官方壁纸库失败：{error}"));
                }
                self.invalidate();
                activity = true;
            }
        }
        match self.downloader.poll() {
            crate::catalog::DownloadEvent::None => {}
            crate::catalog::DownloadEvent::Progress => {
                self.invalidate();
                activity = true;
            }
            crate::catalog::DownloadEvent::Finished { id, name } => {
                self.library.clear();
                if let Err(e) = self.reload_library() {
                    eprintln!("刷新壁纸库：{e}");
                }
                self.notify(&format!("已下载「{name}」"));
                if self.candidate.is_none() && !list.is_empty() {
                    let idx = self.index.min(list.len() - 1);
                    let mut scene = cfg.scene(&list[idx].mon.id).clone();
                    scene.package = id;
                    if let Err(e) =
                        wake_device(list, idx).and_then(|()| self.stage(&list[idx], scene, None))
                    {
                        eprintln!("预览已下载壁纸失败：{e}");
                    } else {
                        self.set_page(0);
                    }
                }
                self.invalidate();
                activity = true;
            }
            crate::catalog::DownloadEvent::Cancelled { name } => {
                self.notify(&format!("已取消下载「{name}」"));
                self.invalidate();
                activity = true;
            }
            crate::catalog::DownloadEvent::Failed { name, error } => {
                self.notify(&format!("下载「{name}」失败：{error}"));
                self.invalidate();
                activity = true;
            }
        }
        activity
    }
    // Called from the Win32 loop, after input and desktop draw. Returns immediately
    // when the bounded CPU channel has no ready data.
    pub unsafe fn poll_scene_load(&mut self, cfg: &mut Config, list: &mut [Screen]) -> bool {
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
                            self.preview_pending = true
                        }
                        // Frozen/liquid color, masks and depth switch together,
                        // without the usual preview blend that could ghost ice.
                        self.transition = (kind == LoadKind::Preview).then(Instant::now);
                        if kind == LoadKind::Preview {
                            self.sim = Simulation::default();
                        }
                        self.invalidate();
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
                    // Keep the previous complete preview; a mismatched draft
                    // cannot be committed until its intended variant is ready.
                }
                self.notify(&format!("加载失败：{e}"));
                true
            }
        }
    }

    unsafe fn import(&mut self, screen: &Screen, mut sc: Scene) -> Result<(), String> {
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
        sc.package = pack::selection_id(&manifest.id).to_owned();
        self.stage(screen, sc, Some(data))?;
        self.set_page(0);
        Ok(())
    }

    pub unsafe fn handle_dpi_changed(&mut self, new_dpi: i32, rect: *const RECT) {
        let old_dpi = self.dpi;
        self.dpi = Self::size_window(self.h, new_dpi.max(96), self.window_height(), rect.as_ref());
        for offset in &mut self.scroll {
            *offset *= self.dpi as f32 / old_dpi as f32;
        }
        self.fonts = Fonts::new(self.dpi);
        apply_dwm_style(self.h);
        for id in [83, 85] {
            let e = GetDlgItem(self.h, id);
            if !e.is_null() {
                SendMessageW(e, WM_SETFONT, self.fonts.body as _, 1);
            }
        }
        self.sync_child_windows();
        self.invalidate();
    }

    fn animate(&mut self, id: HitId) {
        self.motion = Some((Instant::now(), id));
        unsafe {
            SetTimer(self.h, MOTION_TIMER, 16, None);
        }
    }
    fn progress(&self, id: HitId) -> f32 {
        if let Some((t, k)) = self.motion
            && k == id
        {
            return 1. - (1. - (t.elapsed().as_secs_f32() / 0.18).min(1.)).powi(3);
        }
        1.
    }
    fn notify(&mut self, msg: &str) {
        self.notice = Some((Instant::now(), msg.into()));
        unsafe {
            SetTimer(self.h, MOTION_TIMER, 80, None);
            self.invalidate();
        }
    }
    pub unsafe fn motion_tick(&mut self) {
        let animated = self.motion.is_some();
        if self
            .motion
            .is_some_and(|(t, _)| t.elapsed().as_millis() >= 180)
        {
            self.motion = None
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed().as_millis() > 1600)
        {
            self.notice = None
        }
        match (&self.motion, &self.notice) {
            (None, None) => {
                KillTimer(self.h, MOTION_TIMER);
            }
            (None, Some(_)) => {
                SetTimer(self.h, MOTION_TIMER, 200, None);
            }
            _ => {}
        }
        if animated || self.notice.is_none() {
            self.invalidate()
        }
    }
    fn set_page(&mut self, p: u8) {
        let p = p.min(NAV_ITEMS.len() as u8 - 1);
        if self.page != p || self.expanded {
            self.expanded = false;
            self.animate(HitId::Nav(self.page));
            self.page = p;
            self.hover = None;
            self.pressed = None;
            self.dragging_thumb = false;
            unsafe {
                self.sync_child_windows();
                self.invalidate();
            }
        }
    }

    pub fn caption_at(&self, x: f32, y: f32) -> bool {
        y >= 0.0 && y < self.px(NAV_H) && self.hit_test(x, y).is_none()
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<HitId> {
        if self.max_scroll > 0.0 {
            if self.scrollbar_thumb.contains(x, y) {
                return Some(HitId::ScrollThumb);
            }
            if self.scrollbar_track.contains(x, y) {
                return Some(HitId::ScrollTrack);
            }
        }
        for item in self.hits.iter().rev() {
            if item.enabled && item.rect.contains(x, y) {
                return Some(item.id);
            }
        }
        None
    }

    pub unsafe fn on_mouse_move(&mut self, x: f32, y: f32) {
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            self.tracking = true;
        }
        if self.dragging_thumb {
            let track_h = (self.scrollbar_track.h - self.scrollbar_thumb.h).max(1.0);
            let dy = y - self.drag_start_y;
            let next = (self.drag_start_scroll + dy * self.max_scroll / track_h)
                .clamp(0.0, self.max_scroll);
            let p = self.page as usize;
            if (self.scroll[p] - next).abs() > 0.1 {
                self.scroll[p] = next;
                self.sync_child_windows();
                self.invalidate();
            }
            return;
        }
        let near_bar = self.max_scroll > 0.0
            && x >= self.scrollbar_track.x - self.px(6.0)
            && y >= self.scrollbar_track.y
            && y <= self.scrollbar_track.bottom();
        let next_hover = self.hit_test(x, y);
        if next_hover != self.hover || near_bar != self.hover_scrollbar {
            self.hover = next_hover;
            self.hover_scrollbar = near_bar;
            self.invalidate();
        }
    }

    pub unsafe fn on_mouse_leave(&mut self) {
        self.tracking = false;
        if self.hover.is_some() || self.hover_scrollbar {
            self.hover = None;
            self.hover_scrollbar = false;
            self.invalidate();
        }
    }

    pub unsafe fn on_mouse_down(&mut self, x: f32, y: f32) {
        self.keyboard = None;
        SetFocus(self.h);
        let hit = self.hit_test(x, y);
        if hit == Some(HitId::ScrollThumb) {
            self.dragging_thumb = true;
            self.drag_start_y = y;
            self.drag_start_scroll = self.scroll[self.page as usize];
            SetCapture(self.h);
            self.invalidate();
            return;
        }
        if hit == Some(HitId::ScrollTrack) {
            let ratio = ((y - self.scrollbar_track.y - self.scrollbar_thumb.h * 0.5)
                / (self.scrollbar_track.h - self.scrollbar_thumb.h).max(1.0))
            .clamp(0.0, 1.0);
            self.scroll[self.page as usize] = ratio * self.max_scroll;
            self.sync_child_windows();
            self.invalidate();
            return;
        }
        self.pressed = hit;
        if hit.is_some() {
            SetCapture(self.h);
            self.invalidate();
        }
    }

    pub unsafe fn on_mouse_up(&mut self, x: f32, y: f32) {
        if self.dragging_thumb {
            self.dragging_thumb = false;
            ReleaseCapture();
            self.invalidate();
            return;
        }
        let pressed = self.pressed.take();
        if pressed.is_some() {
            ReleaseCapture();
        }
        let hit = self.hit_test(x, y);
        if let Some(id) = pressed
            && Some(id) == hit
        {
            self.activate(id);
        }
        self.invalidate();
    }
    unsafe fn activate(&mut self, id: HitId) {
        match id {
            HitId::Expand => {
                self.expanded = !self.expanded;
                self.sync_child_windows();
            }
            HitId::Minimize => {
                PostMessageW(self.h, ACTION, 9, 0);
            }
            HitId::Close => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            HitId::Pane(pane) => {
                self.pane = pane;
                self.scroll[2] = 0.0;
                self.hover = None;
                self.sync_child_windows();
            }
            HitId::QuickPage(next) => {
                let pages = self.library.len().div_ceil(QUICK_COUNT).max(1);
                self.quick_page = (self.quick_page + if next { 1 } else { pages - 1 }) % pages;
            }
            HitId::Nav(p) | HitId::Open(p) => self.set_page(p),
            HitId::Cmd(cmd) => {
                self.dropdown_anchor = None;
                PostMessageW(self.h, ACTION, cmd, 0);
            }
            HitId::CmdAt(cmd) => {
                if let Some(item) = self.hits.iter().find(|h| h.id == id) {
                    let mut pt = POINT {
                        x: item.rect.x.round() as i32,
                        y: (item.rect.bottom() + self.px(3.0)).round() as i32,
                    };
                    ClientToScreen(self.h, &mut pt);
                    self.dropdown_anchor = Some((cmd, pt));
                }
                PostMessageW(self.h, ACTION, cmd, 0);
            }
            HitId::ClearDate => {
                set_text(self.h, 85, "");
                PostMessageW(self.h, ACTION, 26, 0);
            }
            HitId::ScrollThumb | HitId::ScrollTrack => {}
        }
        self.invalidate()
    }

    pub unsafe fn on_wheel(&mut self, delta: i16) {
        if self.max_scroll <= 0.0 {
            return;
        }
        let step = self.px(48.0) * (delta as f32 / 120.0);
        let p = self.page as usize;
        let next = (self.scroll[p] - step).clamp(0.0, self.max_scroll);
        if (self.scroll[p] - next).abs() > 0.1 {
            self.scroll[p] = next;
            self.sync_child_windows();
            self.invalidate();
        }
    }

    pub unsafe fn on_key_down(&mut self, vk: u32) -> bool {
        if vk == 27 && self.expanded {
            self.activate(HitId::Expand);
            return true;
        }
        if vk == 27 && self.candidate.is_some() {
            PostMessageW(self.h, ACTION, 32, 0);
            return true;
        }
        if matches!(vk, 13 | 32)
            && let Some(id) = self.keyboard
            && self.hits.iter().any(|h| h.enabled && h.id == id)
        {
            self.activate(id);
            return true;
        }
        if vk == 9 || matches!(vk, 37 | 39) && self.keyboard.is_some() {
            let keys: Vec<_> = self
                .hits
                .iter()
                .filter(|h| h.enabled && h.rect.h > 0.)
                .map(|h| h.id)
                .collect();
            let len = keys.len();
            if len == 0 {
                return false;
            }
            let backwards = vk == 37 || vk == 9 && GetKeyState(16) < 0;
            let idx = keys.iter().position(|id| Some(*id) == self.keyboard);
            let next = if backwards {
                (idx.unwrap_or(0) + len - 1) % len
            } else {
                idx.map_or(0, |j| (j + 1) % len)
            };
            let edit = match self.page {
                3 => GetDlgItem(self.h, 83),
                2 if self.pane == ScenePane::Details => GetDlgItem(self.h, 85),
                _ => null_mut(),
            };
            if !edit.is_null()
                && IsWindowVisible(edit) != 0
                && GetFocus() != edit
                && (next == 0 && !backwards || next == len - 1 && backwards)
            {
                self.keyboard = None;
                SetFocus(edit);
            } else {
                SetFocus(self.h);
                self.keyboard = Some(keys[next])
            }
            self.invalidate();
            return true;
        }
        if self.max_scroll <= 0.0 {
            return false;
        }
        let (vtop, vbot) = self.scroll_viewport();
        let page_step = (vbot - vtop - self.px(40.0)).max(self.px(80.0));
        let line_step = self.px(44.0);
        let p = self.page as usize;
        let cur = self.scroll[p];
        let next = match vk {
            0x26 => cur - line_step, // VK_UP
            0x28 => cur + line_step, // VK_DOWN
            0x21 => cur - page_step, // VK_PRIOR
            0x22 => cur + page_step, // VK_NEXT
            0x24 => 0.0,             // VK_HOME
            0x23 => self.max_scroll, // VK_END
            _ => return false,
        }
        .clamp(0.0, self.max_scroll);
        if (next - cur).abs() > 0.1 {
            self.scroll[p] = next;
            self.sync_child_windows();
            self.invalidate();
            return true;
        }
        false
    }

    pub unsafe fn on_set_cursor(&self) -> bool {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(self.h, &mut pt) == 0 {
            return false;
        }
        let hand = self
            .hits
            .iter()
            .rev()
            .find(|it| it.enabled && it.rect.contains(pt.x as f32, pt.y as f32))
            .is_some_and(|it| it.cursor_hand)
            || (self.max_scroll > 0.0
                && (self.scrollbar_thumb.contains(pt.x as f32, pt.y as f32)
                    || self.scrollbar_track.contains(pt.x as f32, pt.y as f32)));
        let cursor = LoadCursorW(null_mut(), if hand { IDC_HAND_ID } else { IDC_ARROW_ID });
        SetCursor(cursor);
        true
    }

    pub unsafe fn on_enter_in_edit(&self) -> bool {
        let focus = GetFocus();
        if !focus.is_null() {
            let id = GetDlgCtrlID(focus);
            if id == 83 {
                PostMessageW(self.h, ACTION, 20, 0);
                return true;
            } else if id == 85 {
                PostMessageW(self.h, ACTION, 26, 0);
                return true;
            }
        }
        false
    }

    unsafe fn menu_at(&mut self, cmd: usize, base: usize, titles: &[&str]) -> usize {
        if let Some((saved_cmd, pt)) = self.dropdown_anchor.take()
            && saved_cmd == cmd
        {
            options_at(self.h, base, titles, pt)
        } else {
            options(self.h, base, titles)
        }
    }

    pub unsafe fn city_options(&self, labels: &[&str]) -> usize {
        let mut rc = RECT::default();
        GetWindowRect(GetDlgItem(self.h, 83), &mut rc);
        options_at(
            self.h,
            1,
            labels,
            POINT {
                x: rc.left,
                y: rc.bottom + self.px(12.) as i32,
            },
        )
    }

    pub unsafe fn paint(&mut self, hdc: HDC) {
        if let Some(cv) = self.first_frame.take().or_else(|| self.render(hdc)) {
            cv.blit(hdc);
        }
    }

    unsafe fn render(&mut self, hdc: HDC) -> Option<Canvas> {
        let (cw, ch) = self.client_size();
        let mut cv = Canvas::new(hdc, cw, ch)?;
        self.hits.clear();

        let dpi_s = self.dpi as f32 / 96.0;
        let s = |v: f32| v * dpi_s;
        let hdr_h = s(HEADER_H);
        cv.fill_rect(0.0, 0.0, cw as f32, ch as f32, BG_CANVAS, 1.0);
        self.paint_header(&mut cv, cw as f32, s);
        let content_x = s(PAD);
        let content_w = cw as f32 - 2.0 * content_x;
        let stage = self.preview_rect();
        if matches!(self.page, 0 | 2) {
            if self.expanded {
                if let Some(preview) = &mut self.preview {
                    preview.clear_overlay()
                }
                let scope = self.scope();
                let resolution = self.resolution();
                cv.text_single(
                    &format!(
                        "{}   ·   {}   ·   {}",
                        self.snap.package_name, scope, resolution
                    ),
                    content_x,
                    s(self.window_height() - 62.),
                    s(820.),
                    s(42.),
                    self.fonts.heading,
                    TEXT_PRIMARY,
                    DT_LEFT,
                );
                self.draw_button(
                    &mut cv,
                    BoxF::new(
                        content_x + content_w - s(132.),
                        s(self.window_height() - 60.),
                        s(132.),
                        s(38.),
                    ),
                    "退出预览  Esc",
                    HitId::Expand,
                    BtnKind::Secondary,
                    true,
                    s,
                );
                if self.preview.is_none()
                    && let Some(img) = thumbnail(&self.thumbs, thumbnail_layer(&self.snap.scene))
                {
                    cv.poster(
                        img,
                        stage.x,
                        stage.y,
                        stage.w,
                        stage.h,
                        self.preview_radius(),
                    );
                }
                self.max_scroll = 0.;
                cv.draw_labels(&mut self.fonts);
                return Some(cv);
            }
            if self.page == 2 {
                self.paint_card(
                    &mut cv,
                    content_x,
                    hdr_h,
                    content_w,
                    s(self.preview_card_height()),
                    s,
                );
                self.paint_scene_pinned(
                    &mut cv,
                    content_x + s(15. + PREVIEW_W + 24.),
                    hdr_h + s((self.preview_card_height() - PREVIEW_H - 30.) * 0.5),
                    content_w - s(15. + PREVIEW_W + 50.),
                    s,
                );
            }
            if self.preview.is_none()
                && let Some(img) = thumbnail(&self.thumbs, thumbnail_layer(&self.snap.scene))
            {
                cv.poster(
                    img,
                    stage.x,
                    stage.y,
                    stage.w,
                    stage.h,
                    self.preview_radius(),
                );
                cv.round_rect(
                    stage.x,
                    stage.y,
                    stage.w,
                    stage.h,
                    self.preview_radius(),
                    Some(0x051627),
                    0.42,
                    None,
                    0.,
                );
            } else {
                cv.fill_rect(stage.x, stage.y, stage.w, stage.h, 0, 1.);
            }
            self.paint_stage(&mut cv, stage, s);
        }

        let fixed_hits = self.hits.len();
        let (vtop, vbot) = self.scroll_viewport();
        let view_h = (vbot - vtop).max(1.0);
        let p_idx = self.page as usize;
        let scroll_y = self.scroll[p_idx];

        // Scrollable region clip
        cv.set_clip(0, vtop.floor() as i32, cw, vbot.ceil() as i32);
        let y_start = vtop - scroll_y;
        let mut y = y_start + if self.page == 2 { s(CARD_GAP) } else { 0. };

        match self.page {
            0 | 1 => y = self.paint_wallpapers(&mut cv, content_x, y, content_w, s),
            2 => y = self.paint_page_scene(&mut cv, content_x, y, content_w, s),
            3 => y = self.paint_page_weather(&mut cv, content_x, y, content_w, s),
            4 => y = self.paint_page_display(&mut cv, content_x, y, content_w, s),
            _ => y = self.paint_page_perf(&mut cv, content_x, y, content_w, s),
        }

        let total_content = (y - y_start) + s(BOTTOM_PAD);
        self.max_scroll = if self.page == 0 {
            0.
        } else {
            (total_content - view_h).max(0.0)
        };
        if self.scroll[p_idx] > self.max_scroll {
            self.scroll[p_idx] = self.max_scroll;
            self.sync_child_windows();
            self.invalidate();
        }

        // Only the visible part of a scrolled control may receive clicks.
        for hit in &mut self.hits[fixed_hits..] {
            let bottom = hit.rect.bottom().min(vbot);
            hit.rect.y = hit.rect.y.max(vtop);
            hit.rect.h = (bottom - hit.rect.y).max(0.0);
        }

        cv.reset_clip();
        if let Some(key) = self.keyboard
            && let Some(hit) = self.hits.iter().find(|v| v.enabled && v.id == key)
        {
            let r = hit.rect;
            cv.round_rect(
                r.x + 1.,
                r.y + 1.,
                r.w - 2.,
                r.h - 2.,
                s(9.),
                None,
                1.,
                Some(0x7898FF),
                s(2.),
            );
        }
        if let Some((_, msg)) = &self.notice {
            let width = s(320.);
            let x = (cw as f32 - width) * 0.5;
            cv.round_rect(
                x,
                s(95.),
                width,
                s(36.),
                s(10.),
                Some(0x1B2E4D),
                1.,
                None,
                0.,
            );
            cv.text_single(
                msg,
                x,
                s(95.),
                width,
                s(36.),
                self.fonts.body_semi,
                0xffffff,
                DT_CENTER,
            );
        }
        cv.draw_labels(&mut self.fonts);
        if matches!(self.page, 0 | 2)
            && let Some(preview) = self.preview.as_mut()
        {
            let x = stage.x as i32;
            let y = stage.y as i32;
            if stage.right() <= cw as f32
                && stage.bottom() <= ch as f32
                && preview.size == [stage.w, stage.h]
                && let Err(err) = preview.update_overlay(cv.pixels_at(x, y), cw as u32 * 4)
            {
                eprintln!("预览控件合成失败: {err}");
                self.preview = None;
                ShowWindow(GetDlgItem(self.h, 80), SW_HIDE);
                self.invalidate();
            }
            // Black keys the GPU overlay. Only the parent behind the rounded HWND
            // should show the surrounding background after the upload.
            let radius = self.preview_radius();
            let bg = if self.page == 0 { BG_CANVAS } else { BG_CARD };
            for x in [stage.x, stage.right() - radius] {
                for y in [stage.y, stage.bottom() - radius] {
                    cv.fill_rect(x, y, radius, radius, bg, 1.);
                }
            }
        }

        // Floating overlay scrollbar (does NOT reserve layout width!)
        if self.max_scroll > 0.0 {
            cv.flush();
            let track_pad = s(4.0);
            let track_w = if self.hover_scrollbar || self.dragging_thumb {
                s(8.0)
            } else {
                s(6.0)
            };
            let track_x = cw as f32 - track_w - s(4.0);
            let track_y = vtop + track_pad;
            let track_h = (view_h - track_pad * 2.0).max(s(24.0));
            let thumb_h = (track_h * (view_h / total_content))
                .max(s(34.0))
                .min(track_h);
            let ratio = (self.scroll[p_idx] / self.max_scroll).clamp(0.0, 1.0);
            let thumb_y = track_y + (track_h - thumb_h) * ratio;
            self.scrollbar_track = BoxF::new(track_x - s(6.0), track_y, track_w + s(10.0), track_h);
            self.scrollbar_thumb = BoxF::new(track_x - s(2.0), thumb_y, track_w + s(4.0), thumb_h);

            let alpha = if self.dragging_thumb {
                0.78
            } else if self.hover_scrollbar {
                0.58
            } else {
                0.40
            };
            cv.round_rect(
                track_x,
                thumb_y,
                track_w,
                thumb_h,
                track_w * 0.5,
                Some(0x52657A),
                alpha,
                None,
                0.0,
            );
        } else {
            self.scrollbar_track = BoxF::default();
            self.scrollbar_thumb = BoxF::default();
        }

        Some(cv)
    }

    fn paint_header(&mut self, cv: &mut Canvas, cw: f32, s: impl Fn(f32) -> f32) {
        let nav_h = s(NAV_H);
        cv.fill_rect(0.0, 0.0, cw, nav_h, BG_CARD, 1.0);
        cv.fill_rect(0.0, nav_h - 1.0, cw, 1.0, BORDER, 1.0);
        cv.draw_logo(self.logo, s(46.), nav_h * 0.5, s(32.));
        cv.text_single(
            "Atmosphere",
            s(69.),
            -s(1.0),
            s(160.0),
            nav_h,
            self.fonts.brand,
            TEXT_PRIMARY,
            DT_LEFT,
        );

        let mut x = s(294.);
        for (i, item) in NAV_ITEMS.iter().enumerate() {
            let id = HitId::Nav(i as u8);
            let active = self.page as usize == i;
            let width = s(item.chars().count() as f32 * 15.0);
            let rect = BoxF::new(x - s(14.0), s(10.0), width + s(28.0), nav_h - s(20.0));
            if self.hover == Some(id) {
                cv.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    s(CONTROL_RADIUS),
                    Some(BG_SUBTLE),
                    1.0,
                    None,
                    0.0,
                );
            }
            if active {
                let (mut nx, mut nw) = (x, width);
                if let Some((_, key @ HitId::Nav(prev))) = self.motion {
                    let (old, ow) = nav_slot(prev);
                    let p = self.progress(key);
                    nx = s(old) + (x - s(old)) * p;
                    nw = s(ow) + (width - s(ow)) * p;
                }
                cv.round_rect(
                    nx,
                    nav_h - s(3.),
                    nw,
                    s(3.0),
                    s(1.5),
                    Some(
                        thumbnail(&self.thumbs, thumbnail_layer(&self.snap.scene))
                            .map_or(ACCENT, Thumbnail::accent),
                    ),
                    1.0,
                    None,
                    0.0,
                );
            }
            cv.text_single(
                item,
                rect.x,
                -s(1.0),
                rect.w,
                nav_h,
                if active {
                    self.fonts.nav_active
                } else {
                    self.fonts.nav
                },
                if active { ACCENT } else { TEXT_SECONDARY },
                DT_CENTER,
            );
            self.hits.push(HitItem {
                rect,
                id,
                enabled: true,
                cursor_hand: true,
            });
            x += width + s(39.);
        }

        cv.fill_rect(cw - s(114.0), s(26.0), 1.0, s(20.0), BORDER, 1.0);
        for (offset, id) in [(76.5, HitId::Minimize), (32.5, HitId::Close)] {
            let cx = cw - s(offset);
            let cy = nav_h * 0.5;
            let rect = BoxF::new(cx - s(19.5), cy - s(CONTROL_H * 0.5), s(39.0), s(CONTROL_H));
            let close = id == HitId::Close;
            let hover = self.hover == Some(id);
            if hover {
                let bg = match (close, self.pressed == Some(id)) {
                    (true, true) => 0xB51B29,
                    (true, false) => 0xD92D3B,
                    (false, true) => BG_PRESS,
                    _ => BG_HOVER,
                };
                cv.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    s(8.0),
                    Some(bg),
                    1.0,
                    None,
                    0.0,
                );
            }
            let fg = if hover && close { BG_CARD } else { 0x364961 };
            if close {
                for a in [-5.6, 5.6] {
                    cv.line(
                        cx - s(5.6),
                        cy - s(a),
                        cx + s(5.6),
                        cy + s(a),
                        s(1.4),
                        fg,
                        1.0,
                    );
                }
            } else {
                cv.line(cx - s(6.0), cy, cx + s(6.0), cy, s(1.4), fg, 1.0);
            }
            self.hits.push(HitItem {
                rect,
                id,
                enabled: true,
                cursor_hand: false,
            });
        }
    }

    fn paint_section_title(&self, cv: &mut Canvas, title: &str, x: f32, y: f32, w: f32) {
        cv.text_single(
            title,
            x,
            y,
            w,
            self.px(SECTION_H),
            self.fonts.section,
            TEXT_PRIMARY,
            DT_LEFT,
        );
    }

    fn paint_card(
        &self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: impl Fn(f32) -> f32,
    ) -> BoxF {
        let r = BoxF::new(x, y, w, h);
        let radius = s(CARD_RADIUS);
        cv.round_rect(
            r.x,
            r.y + s(2.0),
            r.w,
            r.h,
            radius,
            Some(0x344972),
            0.025,
            None,
            0.0,
        );
        cv.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            radius,
            Some(BG_CARD),
            1.0,
            Some(BORDER),
            1.0,
        );
        r
    }

    fn badge_width(&self, text: &str, has_dot: bool, s: impl Fn(f32) -> f32) -> f32 {
        let char_w = text.chars().count() as f32 * 12.6;
        s((char_w + if has_dot { 30.0 } else { 20.0 }).max(56.0))
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_badge(
        &self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        text: &str,
        fg: u32,
        bg: u32,
        dot: Option<u32>,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        let w = self.badge_width(text, dot.is_some(), &s);
        let h = s(22.0);
        cv.round_rect(x, y, w, h, h * 0.5, Some(bg), 1.0, None, 0.0);
        let tx = if let Some(d) = dot {
            cv.circle(x + s(10.0), y + h * 0.5, s(3.2), d, 1.0);
            x + s(18.0)
        } else {
            x + s(10.0)
        };
        cv.text_single(
            text,
            tx,
            y,
            w - (tx - x) - s(6.0),
            h,
            self.fonts.badge,
            fg,
            DT_LEFT,
        );
        w
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &mut self,
        cv: &mut Canvas,
        rect: BoxF,
        title: &str,
        id: HitId,
        kind: BtnKind,
        enabled: bool,
        s: impl Fn(f32) -> f32,
    ) {
        self.draw_button_icon(cv, rect, title, None, id, kind, enabled, s);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button_icon(
        &mut self,
        cv: &mut Canvas,
        rect: BoxF,
        title: &str,
        icon: Option<Icon>,
        id: HitId,
        kind: BtnKind,
        enabled: bool,
        s: impl Fn(f32) -> f32,
    ) {
        let hovered = enabled && self.hover == Some(id);
        let pressed = enabled && self.pressed == Some(id);
        let (fill, border, fg) = if !enabled {
            (BG_SUBTLE, Some(BORDER), TEXT_DISABLED)
        } else {
            match kind {
                BtnKind::Primary => (
                    if pressed {
                        ACCENT_PRESS
                    } else if hovered {
                        ACCENT_HOVER
                    } else {
                        ACCENT
                    },
                    None,
                    0xFFFFFF,
                ),
                BtnKind::Secondary => (
                    if pressed {
                        BG_PRESS
                    } else if hovered {
                        BG_HOVER
                    } else {
                        BG_CARD
                    },
                    Some(if hovered { BORDER_STRONG } else { BORDER }),
                    TEXT_PRIMARY,
                ),
                BtnKind::Subtle => (
                    if pressed {
                        BG_PRESS
                    } else if hovered {
                        BG_HOVER
                    } else {
                        BG_CARD
                    },
                    Some(if hovered { BORDER_STRONG } else { BORDER }),
                    TEXT_SECONDARY,
                ),
                BtnKind::AccentSoft => (
                    if pressed || hovered {
                        BG_ACCENT_SOFT_HOVER
                    } else {
                        BG_ACCENT_SOFT
                    },
                    Some(BORDER_ACCENT),
                    ACCENT,
                ),
            }
        };
        let rect = if pressed {
            BoxF::new(
                rect.x + s(1.),
                rect.y + s(1.),
                rect.w - s(2.),
                rect.h - s(2.),
            )
        } else {
            rect
        };
        cv.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            s(CONTROL_RADIUS),
            Some(fill),
            1.0,
            border,
            1.0,
        );
        if let Some(ic) = icon {
            let text_w_log: f32 = title
                .chars()
                .map(|c| if c.is_ascii() { 7.0 } else { 14.0 })
                .sum();
            let text_est = s(text_w_log);
            let total = s(26.0) + text_est;
            let start_x = rect.x + ((rect.w - total) * 0.5).max(s(8.0));
            cv.draw_icon(ic, start_x + s(8.0), rect.y + rect.h * 0.5, s(18.0), fg);
            cv.text_single(
                title,
                start_x + s(26.0),
                rect.y,
                (rect.right() - start_x - s(30.0)).max(s(12.0)),
                rect.h,
                if matches!(kind, BtnKind::Primary | BtnKind::AccentSoft) {
                    self.fonts.body_semi
                } else {
                    self.fonts.body
                },
                fg,
                DT_LEFT,
            );
        } else {
            cv.text_single(
                title,
                rect.x + s(6.0),
                rect.y,
                rect.w - s(12.0),
                rect.h,
                if matches!(kind, BtnKind::Primary | BtnKind::AccentSoft) {
                    self.fonts.body_semi
                } else {
                    self.fonts.body
                },
                fg,
                DT_CENTER,
            );
        }
        self.hits.push(HitItem {
            rect,
            id,
            enabled,
            cursor_hand: enabled,
        });
    }

    fn draw_dropdown(
        &mut self,
        cv: &mut Canvas,
        rect: BoxF,
        caption: &str,
        value: &str,
        cmd: usize,
        s: impl Fn(f32) -> f32,
    ) {
        let id = HitId::CmdAt(cmd);
        let hovered = self.hover == Some(id);
        let pressed = self.pressed == Some(id);
        cv.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            s(CONTROL_RADIUS),
            Some(if pressed {
                BG_PRESS
            } else if hovered {
                BG_HOVER
            } else {
                BG_SUBTLE
            }),
            1.0,
            Some(if hovered { BORDER_STRONG } else { BORDER }),
            1.0,
        );
        cv.text_single(
            caption,
            rect.x + s(12.0),
            rect.y + s(7.0),
            rect.w - s(36.0),
            s(15.0),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        cv.text_single(
            value,
            rect.x + s(12.0),
            rect.y + s(23.0),
            rect.w - s(36.0),
            s(20.0),
            self.fonts.body_semi,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        cv.draw_icon(
            Icon::ChevronDown,
            rect.right() - s(16.0),
            rect.y + rect.h * 0.5,
            s(12.0),
            TEXT_SECONDARY,
        );
        self.hits.push(HitItem {
            rect,
            id,
            enabled: true,
            cursor_hand: true,
        });
    }

    fn paint_choice(&self, cv: &mut Canvas, rect: BoxF, id: Option<HitId>, active: bool) {
        let pressed = id.is_some() && self.pressed == id;
        let hovered = id.is_some() && self.hover == id;
        let fill = match (pressed, hovered, active) {
            (true, _, _) => BG_PRESS,
            (_, true, true) => BG_ACCENT_SOFT_HOVER,
            (_, false, true) => BG_ACCENT_SOFT,
            (_, true, false) => BG_HOVER,
            _ => BG_SUBTLE,
        };
        let radius = if rect.h <= self.px(COMPACT_H) {
            COMPACT_RADIUS
        } else {
            CONTROL_RADIUS
        };
        cv.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            self.px(radius),
            Some(fill),
            1.0,
            active.then_some(BORDER_ACCENT),
            1.0,
        );
    }

    fn draw_segmented(
        &mut self,
        cv: &mut Canvas,
        rect: BoxF,
        items: &[(HitId, &str, bool)],
        s: impl Fn(f32) -> f32,
    ) {
        cv.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            s(CONTROL_RADIUS),
            Some(BG_SUBTLE),
            1.0,
            None,
            1.0,
        );
        if items.is_empty() {
            return;
        }
        let pad = s(4.0);
        let seg_w = (rect.w - pad * 2.0) / items.len() as f32;
        for (i, &(id, label, active)) in items.iter().enumerate() {
            let sr = BoxF::new(
                rect.x + pad + seg_w * i as f32,
                rect.y + pad,
                seg_w,
                rect.h - pad * 2.0,
            );
            let hovered = self.hover == Some(id);
            if active {
                cv.round_rect(
                    sr.x,
                    sr.y + s(1.5),
                    sr.w,
                    sr.h,
                    s(COMPACT_RADIUS),
                    Some(0x243D6A),
                    0.09,
                    None,
                    0.0,
                );
                cv.round_rect(
                    sr.x,
                    sr.y,
                    sr.w,
                    sr.h,
                    s(COMPACT_RADIUS),
                    Some(BG_CARD),
                    1.0,
                    None,
                    0.0,
                );
            } else if hovered {
                cv.round_rect(
                    sr.x,
                    sr.y,
                    sr.w,
                    sr.h,
                    s(COMPACT_RADIUS),
                    Some(BG_HOVER),
                    0.8,
                    None,
                    0.0,
                );
            }
            cv.text_single(
                label,
                sr.x + s(4.0),
                sr.y,
                sr.w - s(8.0),
                sr.h,
                if active {
                    self.fonts.body_semi
                } else {
                    self.fonts.body
                },
                if active { ACCENT } else { TEXT_SECONDARY },
                DT_CENTER,
            );
            self.hits.push(HitItem {
                rect: sr,
                id,
                enabled: !active,
                cursor_hand: !active,
            });
        }
    }

    fn link(&mut self, cv: &mut Canvas, rect: BoxF, label: &str, id: HitId, align: u32) {
        let fg = if self.hover == Some(id) {
            ACCENT_HOVER
        } else if id == HitId::Open(4) {
            TEXT_MUTED
        } else {
            ACCENT
        };
        let back = id == HitId::Pane(ScenePane::Presets);
        let width = self.px(label
            .chars()
            .map(|c| if c.is_ascii() { 7.5 } else { 14. })
            .sum::<f32>()
            + 4.);
        let gap = self.px(19.0);
        let start = if align == DT_RIGHT {
            rect.right() - width - gap
        } else {
            rect.x
        };
        let text_x = if back { start + gap } else { start };
        let arrow = if back {
            start + self.px(7.0)
        } else {
            start + width + self.px(11.0)
        };
        let cy = rect.y + rect.h * 0.5;
        let dx = self.px(if back { -2.0 } else { 2.0 });
        for dy in [-4.0, 4.0] {
            cv.line(
                arrow - dx,
                cy + self.px(dy),
                arrow + dx,
                cy,
                self.px(1.4),
                fg,
                1.0,
            );
        }
        cv.text_single(
            label,
            text_x,
            rect.y,
            width,
            rect.h,
            self.fonts.body,
            fg,
            DT_LEFT,
        );
        self.hits.push(HitItem {
            rect,
            id,
            enabled: true,
            cursor_hand: true,
        });
    }

    fn scope(&self) -> String {
        if self.snap.screens.len() > 1 && !self.snap.independent {
            "全部屏幕".into()
        } else {
            format!("显示器 {}", self.index + 1)
        }
    }
    fn resolution(&self) -> String {
        self.snap
            .screens
            .get(self.index)
            .map(|sc| format!("{} × {}", sc.w, sc.h))
            .unwrap_or_default()
    }
    fn weather_title(&self) -> String {
        let sc = &self.snap.scene;
        if sc.kind > 0 {
            return NAMES[sc.kind.min(14) as usize - 1].into();
        }
        if sc.mode == 1 || sc.mode == 3 {
            return "随机天气".into();
        }
        if sc.mode == 2 {
            return NAMES[0].into();
        }
        self.snap.forecast.as_ref().map_or_else(
            || self.snap.weather_tag.clone(),
            |f| NAMES[f.kind.min(13) as usize].into(),
        )
    }
    fn hit(&mut self, rect: BoxF, id: HitId) {
        self.hits.push(HitItem {
            rect,
            id,
            enabled: true,
            cursor_hand: true,
        })
    }
    fn glass(
        &mut self,
        cv: &mut Canvas,
        mut r: BoxF,
        id: HitId,
        icon: Option<Icon>,
        text: &str,
        light: bool,
    ) {
        let p = self.px(1.);
        self.hit(r, id);
        let hover = self.hover == Some(id);
        if self.pressed == Some(id) {
            r = BoxF::new(r.x + p, r.y + p, r.w - 2. * p, r.h - 2. * p)
        }
        let fill = match (light, hover) {
            (true, true) => 0xe7eeff,
            (true, false) => 0xffffff,
            (false, true) => 0x162845,
            _ => 0x304664,
        };
        let fg = if light { TEXT_PRIMARY } else { 0xffffff };
        cv.round_rect(r.x, r.y, r.w, r.h, 10. * p, Some(fill), 1., None, 0.);
        let vo = if icon.is_some() && !text.is_empty() {
            22. * p
        } else {
            0.
        };
        if let Some(icon) = icon {
            cv.draw_icon(
                icon,
                if text.is_empty() {
                    r.x + r.w * 0.5
                } else {
                    r.x + 19. * p
                },
                r.y + r.h * 0.5,
                18. * p,
                fg,
            );
        }
        if !text.is_empty() {
            cv.text_single(
                text,
                r.x + vo,
                r.y,
                r.w - vo,
                r.h,
                self.fonts.body_semi,
                fg,
                DT_CENTER,
            )
        }
    }
    fn paint_stage(&mut self, cv: &mut Canvas, r: BoxF, s: impl Fn(f32) -> f32 + Copy) {
        let home = self.page == 0;
        let sc = self.snap.scene.clone();
        let draft = self.snap.has_candidate;
        let left = r.x + s(if home { 24. } else { 16. });
        let right = r.right() - s(if home { 24. } else { 16. });
        let top = r.y + s(if home { 20. } else { 14. });
        let bottom = r.bottom() - s(if home { 24. } else { 16. });
        let size = s(if home { 40. } else { 34. });
        let reason = self
            .snap
            .screens
            .get(self.index)
            .map_or("播放中", |sc| sc.reason.as_str());
        let label = if self.snap.loading {
            if self.snap.applying {
                "正在应用".into()
            } else {
                "正在加载".into()
            }
        } else if r.w < s(300.) {
            if draft {
                "仅预览".into()
            } else {
                self.scope()
            }
        } else if draft {
            format!("仅预览 · {}", self.scope())
        } else if home {
            reason.to_string()
        } else {
            self.scope()
        };
        let dot = if draft {
            0xffcb80
        } else if !home || reason == "播放中" {
            0x72edc1
        } else {
            reason_colors(reason).2
        };
        let badge = s(35.
            + label
                .chars()
                .map(|c| if c.is_ascii() { 6.5 } else { 13. })
                .sum::<f32>());
        cv.round_rect(
            left,
            top,
            badge,
            s(31.),
            s(15.5),
            Some(0x314d70),
            1.,
            None,
            0.,
        );
        cv.circle(left + s(15.), top + s(15.5), s(3.5), dot, 1.);
        cv.text_single(
            &label,
            left + s(26.),
            top,
            badge - s(30.),
            s(31.),
            self.fonts.small,
            0xffffff,
            DT_LEFT,
        );
        self.glass(
            cv,
            BoxF::new(right - size, top, size, size),
            HitId::Expand,
            Some(Icon::Expand),
            "",
            false,
        );
        let saved = self.snap.favorites.contains(&sc);
        if !draft {
            self.glass(
                cv,
                BoxF::new(right - size * 2. - s(9.), top, size, size),
                HitId::Cmd(if saved { 401 } else { 400 }),
                Some(if saved { Icon::Check } else { Icon::Heart }),
                "",
                saved,
            );
        }
        let sub = if home {
            format!(
                "{}    |    {}    |    {}",
                scene_title(&sc),
                self.weather_title(),
                time_title(&sc)
            )
        } else {
            scene_title(&sc)
        };
        let stacked = r.w < s(if home { 610. } else { 380. });
        let text_bottom = if stacked && (draft || home) {
            bottom - size - s(10.)
        } else {
            bottom
        };
        let maxw = if stacked {
            right - left
        } else if home {
            r.w - s(430.)
        } else {
            r.w - s(if draft { 270. } else { 40. })
        };
        cv.text_single(
            &self.snap.package_name,
            left,
            text_bottom - s(if home { 75. } else { 52. }),
            maxw,
            s(if home { 44. } else { 28. }),
            if home {
                self.fonts.scene
            } else {
                self.fonts.mode
            },
            0xffffff,
            DT_LEFT,
        );
        cv.text_single(
            &sub,
            left,
            text_bottom - s(22.),
            maxw,
            s(22.),
            if home {
                self.fonts.body_semi
            } else {
                self.fonts.small
            },
            0xffffff,
            DT_LEFT,
        );
        if draft && self.snap.loading {
            self.glass(
                cv,
                BoxF::new(right - s(76.), bottom - size, s(76.), size),
                HitId::Cmd(32),
                None,
                "取消",
                false,
            );
            cv.text_single(
                if self.snap.applying {
                    "准备显示器…"
                } else {
                    "准备高清场景…"
                },
                right - s(224.),
                bottom - size,
                s(140.),
                size,
                self.fonts.small,
                0xffffff,
                DT_RIGHT,
            );
        } else if draft {
            let apply_w = s(129.).min(right - left - s(77.));
            self.glass(
                cv,
                BoxF::new(right - apply_w, bottom - size, apply_w, size),
                HitId::Cmd(23),
                Some(Icon::Check),
                if !self.snap.independent && self.snap.screens.len() > 1 {
                    "应用到全部"
                } else {
                    "应用壁纸"
                },
                true,
            );
            self.glass(
                cv,
                BoxF::new(right - apply_w - s(77.), bottom - size, s(68.), size),
                HitId::Cmd(32),
                None,
                "取消",
                false,
            );
            if home {
                self.glass(
                    cv,
                    BoxF::new(right - s(324.), bottom - size, s(108.), size),
                    HitId::Open(2),
                    None,
                    "调整环境",
                    false,
                )
            }
        } else if home {
            self.glass(
                cv,
                BoxF::new(right - s(126.), bottom - size, s(126.), size),
                HitId::Open(2),
                Some(Icon::Scene),
                "调整环境",
                true,
            );
            self.glass(
                cv,
                BoxF::new(right - s(176.), bottom - size, size, size),
                HitId::Cmd(36),
                Some(Icon::Shuffle),
                "",
                false,
            );
            let multi = self.snap.screens.len() > 1;
            let pause = if !multi {
                ""
            } else if self.snap.paused {
                "继续全部"
            } else {
                "暂停全部"
            };
            let width = if multi { s(107.) } else { size };
            self.glass(
                cv,
                BoxF::new(right - s(186.) - width, bottom - size, width, size),
                HitId::Cmd(3),
                Some(if self.snap.paused {
                    Icon::Play
                } else {
                    Icon::Pause
                }),
                pause,
                false,
            );
        }
    }
    fn paint_wallpapers(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) -> f32 {
        let home = self.page == 0;
        let n = self.library.len();
        let pages = n.div_ceil(QUICK_COUNT);
        self.quick_page = self.quick_page.min(pages.saturating_sub(1));
        self.paint_section_title(
            cv,
            if home { "快速切换" } else { "壁纸库" },
            x,
            y + s(13.),
            s(90.),
        );
        self.paint_badge(
            cv,
            x + s(88.),
            y + s(16.),
            &format!("{n} 张"),
            TEXT_SECONDARY,
            0xe9eef8,
            None,
            s,
        );
        let scope = format!("{}  ·  {}", self.scope(), self.resolution());
        let sw = s(scope
            .chars()
            .map(|c| if c.is_ascii() { 7.5 } else { 14. })
            .sum::<f32>()
            + 50.);
        cv.draw_icon(
            Icon::Monitor,
            x + w - sw + s(9.),
            y + s(27.),
            s(16.),
            TEXT_MUTED,
        );
        self.link(
            cv,
            BoxF::new(x + w - sw, y + s(8.), sw, s(38.)),
            &scope,
            HitId::Open(4),
            DT_RIGHT,
        );
        if home {
            self.link(
                cv,
                BoxF::new(x + s(160.), y + s(8.), s(100.), s(38.)),
                "全部壁纸",
                HitId::Open(1),
                DT_LEFT,
            );
        } else {
            self.link(
                cv,
                BoxF::new(x + s(156.), y + s(8.), s(92.), s(38.)),
                if self.catalog_sync.busy() {
                    "刷新中…"
                } else {
                    "刷新列表"
                },
                HitId::Cmd(37),
                DT_LEFT,
            );
            if !self.snap.has_candidate && self.library.iter().any(|v| v.removable) {
                self.link(
                    cv,
                    BoxF::new(x + s(252.), y + s(8.), s(130.), s(38.)),
                    "移除本地壁纸",
                    HitId::CmdAt(31),
                    DT_LEFT,
                );
            }
        }
        let mut inset = 0.;
        if home && pages > 1 {
            inset = s(38.);
            for (next, cx) in [(false, x + s(15.)), (true, x + w - s(15.))] {
                let id = HitId::QuickPage(next);
                let cy = y + s(99.);
                let dx = s(if next { 3. } else { -3. });
                cv.circle(
                    cx,
                    cy,
                    s(15.),
                    if self.hover == Some(id) {
                        BG_ACCENT_SOFT
                    } else {
                        BG_CARD
                    },
                    1.,
                );
                for dy in [-6., 6.] {
                    cv.line(cx - dx, cy + s(dy), cx + dx, cy, s(1.8), ACCENT, 1.);
                }
                self.hit(BoxF::new(cx - s(18.), cy - s(22.), s(36.), s(44.)), id);
            }
        }
        let tile_w = (w - inset * 2. - s(28.)) / 3.;
        let start = if home {
            self.quick_page * QUICK_COUNT
        } else {
            0
        };
        let end = if home {
            (start + QUICK_COUNT).min(n)
        } else {
            n + 1
        };
        for j in start..end {
            let slot = j - start;
            let r = BoxF::new(
                x + inset + (slot % 3) as f32 * (tile_w + s(14.)),
                y + s(54. + (slot / 3) as f32 * 102.),
                tile_w,
                s(90.),
            );
            let id = if j == n {
                HitId::Cmd(22)
            } else {
                HitId::Cmd(LIBRARY_BASE + j)
            };
            let hover = self.hover == Some(id);
            let active = j < n && pack::same_scene(&self.library[j].id, &self.snap.live_package);
            let test = j < n
                && self.snap.has_candidate
                && pack::same_scene(&self.library[j].id, &self.snap.scene.package);
            let border = if test {
                0xE6AC5C
            } else if active {
                ACCENT
            } else if hover {
                BORDER_ACCENT
            } else {
                BORDER
            };
            cv.round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                s(14.),
                Some(if self.pressed == Some(id) {
                    BG_PRESS
                } else if hover {
                    0xF0F4FF
                } else {
                    BG_CARD
                }),
                1.,
                Some(border),
                s(if active || test { 1.5 } else { 1. }),
            );
            if j == n {
                let cx = r.x + s(96.);
                let cy = r.y + s(45.);
                cv.circle(cx, cy, s(21.), BG_ACCENT_SOFT, 1.);
                cv.draw_icon(Icon::Upload, cx, cy, s(20.), ACCENT);
                cv.text_single(
                    "导入壁纸",
                    cx + s(36.),
                    r.y + s(21.),
                    s(150.),
                    s(23.),
                    self.fonts.heading,
                    TEXT_PRIMARY,
                    DT_LEFT,
                );
                cv.text_single(
                    "支持 .atmos 文件",
                    cx + s(36.),
                    r.y + s(46.),
                    s(154.),
                    s(21.),
                    self.fonts.small,
                    TEXT_MUTED,
                    DT_LEFT,
                );
            } else {
                let entry = &self.library[j];
                let dl_progress = self.downloader.progress(&entry.id);
                if let Some(image) = entry.cover.as_ref().or_else(|| {
                    if active && !self.snap.has_candidate || test {
                        thumbnail(&self.thumbs, 0)
                    } else {
                        None
                    }
                }) {
                    cv.poster(image, r.x + s(10.), r.y + s(10.), s(132.), s(70.), s(9.));
                } else {
                    cv.draw_icon(Icon::Scene, r.x + s(76.), r.y + s(45.), s(27.), ACCENT);
                }
                let tx = r.x + s(156.);
                cv.text_single(
                    &entry.name,
                    tx,
                    r.y + s(21.),
                    r.w - s(204.),
                    s(23.),
                    self.fonts.heading,
                    TEXT_PRIMARY,
                    DT_LEFT,
                );
                let subtitle = if let Some((done, total)) = dl_progress {
                    let pct = ((done.saturating_mul(100)) / total.max(1)).min(100);
                    format!("下载 {pct}% · 取消")
                } else if !entry.installed {
                    let size = entry
                        .official
                        .as_ref()
                        .map(|o| crate::catalog::format_size(o.size))
                        .unwrap_or_default();
                    if size.is_empty() {
                        "官方壁纸".into()
                    } else {
                        format!("官方 · {size}")
                    }
                } else if test {
                    "正在预览".into()
                } else if active {
                    "使用中".into()
                } else if pack::builtin(&entry.id).is_some() {
                    "内置壁纸".into()
                } else if entry.official.is_some() {
                    "官方壁纸".into()
                } else {
                    "本地壁纸".into()
                };
                cv.text_single(
                    &subtitle,
                    tx,
                    r.y + s(47.),
                    r.w - s(204.),
                    s(21.),
                    self.fonts.small,
                    if dl_progress.is_some() {
                        ACCENT
                    } else {
                        TEXT_MUTED
                    },
                    DT_LEFT,
                );
                if let Some((done, total)) = dl_progress {
                    let frac = (done as f32 / total.max(1) as f32).clamp(0.0, 1.0);
                    let bar_w = (r.w - s(172.)).max(s(40.));
                    let bar_y = r.y + s(73.);
                    cv.round_rect(tx, bar_y, bar_w, s(4.), s(2.), Some(0xe4eaf6), 1., None, 0.);
                    cv.round_rect(
                        tx,
                        bar_y,
                        (bar_w * frac).max(s(6.)),
                        s(4.),
                        s(2.),
                        Some(ACCENT),
                        1.,
                        None,
                        0.,
                    );
                } else if active {
                    cv.circle(r.right() - s(28.), r.y + s(45.), s(10.), ACCENT, 1.);
                    cv.draw_icon(
                        Icon::Check,
                        r.right() - s(28.),
                        r.y + s(45.),
                        s(14.),
                        0xffffff,
                    );
                } else if !entry.installed {
                    cv.circle(r.right() - s(28.), r.y + s(45.), s(12.), BG_ACCENT_SOFT, 1.);
                    cv.draw_icon(
                        Icon::Download,
                        r.right() - s(28.),
                        r.y + s(45.),
                        s(14.),
                        ACCENT,
                    );
                }
            }
            self.hit(r, id)
        }
        y + s(144. + 102. * ((end - start).saturating_sub(1) / 3) as f32)
    }
    fn paint_scene_pinned(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) {
        let sc = self.snap.scene.clone();
        self.paint_section_title(cv, "运行模式", x, y + s(28.), s(150.));
        if sc.modified() {
            self.link(
                cv,
                BoxF::new(x + w - s(132.), y + s(22.), s(132.), s(36.)),
                "恢复预设",
                HitId::Cmd(210 + sc.pick as usize - 1),
                DT_RIGHT,
            )
        } else if sc.mode == 3 {
            self.link(
                cv,
                BoxF::new(x + w - s(132.), y + s(22.), s(132.), s(36.)),
                "重新随机",
                HitId::Cmd(7),
                DT_RIGHT,
            )
        } else if sc.mode == 0
            && sc
                != (Scene {
                    package: sc.package.clone(),
                    ..Scene::default()
                })
        {
            self.link(
                cv,
                BoxF::new(x + w - s(132.), y + s(22.), s(132.), s(36.)),
                "恢复实时",
                HitId::Cmd(6),
                DT_RIGHT,
            )
        }
        let modes = std::array::from_fn::<_, 4, _>(|j| {
            (HitId::Cmd(200 + j), MODES[j], sc.mode as usize == j)
        });
        self.draw_segmented(cv, BoxF::new(x, y + s(71.), w, s(40.)), &modes, s);
        let note = match sc.mode {
            1 => "自动流转四季，时间与季节同步推进",
            2 => "固定季节与时刻，可继续微调环境",
            3 => "随机组合季节、天气与时间",
            _ if sc.kind > 0 || sc.hour.is_some() || sc.season > 0 => {
                "实时同步中，手动指定的参数优先生效"
            }
            _ => "跟随本地时间与天气来源",
        };
        cv.text_single(
            note,
            x,
            y + s(119.),
            w,
            s(24.),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        let gap = s(12.);
        let width = (w - 2. * gap) / 3.;
        let field = |col: f32| BoxF::new(x + col * (width + gap), y + s(166.), width, s(57.));
        let season = match sc.mode {
            1 => "流转",
            3 => "随机",
            _ if sc.mode == 2 && sc.season == 4 && sc.frozen_water && self.snap.supports_frozen => {
                "冬季 · 冻河"
            }
            _ => season_label(sc.season),
        };
        self.draw_dropdown(cv, field(0.), "季节", season, 15, s);
        self.draw_dropdown(cv, field(1.), "天气", &self.weather_title(), 14, s);
        self.draw_dropdown(cv, field(2.), "时刻", &time_title(&sc), 16, s);
    }
    fn paint_page_scene(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) -> f32 {
        for (j, (pane, title)) in [
            (ScenePane::Presets, "四季精选"),
            (ScenePane::Favorites, "我的收藏"),
            (ScenePane::Details, "精细调整"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = HitId::Pane(pane);
            let active = pane == self.pane;
            let r = BoxF::new(x + s(j as f32 * 101.), y, s(86.), s(39.));
            cv.text_single(
                title,
                r.x,
                r.y,
                r.w,
                r.h,
                self.fonts.nav_active,
                if active || self.hover == Some(id) {
                    ACCENT
                } else {
                    TEXT_MUTED
                },
                DT_LEFT,
            );
            if active {
                cv.round_rect(
                    r.x + s(12.),
                    r.bottom() - s(2.),
                    s(36.),
                    s(3.),
                    s(1.5),
                    Some(ACCENT),
                    1.,
                    None,
                    0.,
                )
            }
            self.hit(r, id)
        }
        if self.pane == ScenePane::Favorites && !self.snap.has_candidate {
            let saved = self.snap.favorites.contains(&self.snap.scene);
            self.link(
                cv,
                BoxF::new(x + w - s(152.), y, s(152.), s(38.)),
                if saved {
                    "移出收藏"
                } else {
                    "收藏当前环境"
                },
                HitId::Cmd(if saved { 401 } else { 400 }),
                DT_RIGHT,
            );
        } else if self.pane == ScenePane::Presets {
            self.link(
                cv,
                BoxF::new(x + w - s(146.), y, s(146.), s(38.)),
                "随机一个",
                HitId::Cmd(36),
                DT_RIGHT,
            );
        }
        let y = y + s(SECTION_OFFSET);
        match self.pane {
            ScenePane::Details => self.paint_details(cv, x, y, w, s),
            ScenePane::Favorites => self.paint_favorites(cv, x, y, w, s),
            ScenePane::Presets => {
                let card = self.paint_card(cv, x, y, w, s(244.), s);
                let width = (w - s(172.)) / 5.;
                for (j, (label, color, ic)) in [
                    ("春季", 0x258567, Icon::Leaf),
                    ("夏季", 0x267fbc, Icon::Sun),
                    ("秋季", 0xB87329, Icon::Leaf),
                    ("冬季", 0x607CAE, Icon::Weather),
                ]
                .into_iter()
                .enumerate()
                {
                    let yy = card.y + s(15. + j as f32 * 58.);
                    if j > 0 {
                        cv.fill_rect(x + s(18.), yy - s(9.), w - s(36.), 1., BORDER, 0.85)
                    }
                    cv.draw_icon(ic, x + s(34.), yy + s(20.), s(18.), color);
                    cv.text_single(
                        label,
                        x + s(52.),
                        yy,
                        s(52.),
                        s(40.),
                        self.fonts.body_semi,
                        color,
                        DT_LEFT,
                    );
                    for k in 0..5 {
                        let idx = j * 5 + k;
                        let rect =
                            BoxF::new(x + s(106.) + k as f32 * (width + s(12.)), yy, width, s(40.));
                        let id = HitId::Cmd(210 + idx);
                        let active =
                            self.snap.scene.pick as usize == idx + 1 && !self.snap.scene.modified();
                        self.paint_choice(cv, rect, Some(id), active);
                        let ico = match idx {
                            4 | 9 | 14 | 19 => Icon::Moon,
                            2 | 6 | 7 | 8 | 12 | 16 | 17 => Icon::Weather,
                            3 | 11 | 13 => Icon::Leaf,
                            _ => Icon::Sun,
                        };
                        cv.draw_icon(
                            ico,
                            rect.x + s(43.),
                            yy + s(20.),
                            s(17.),
                            if active { ACCENT } else { TEXT_MUTED },
                        );
                        cv.text_single(
                            PICKS[idx],
                            rect.x + s(25.),
                            yy,
                            rect.w - s(25.),
                            rect.h,
                            if active {
                                self.fonts.body_semi
                            } else {
                                self.fonts.body
                            },
                            if active { ACCENT } else { TEXT_SECONDARY },
                            DT_CENTER,
                        );
                        self.hit(rect, id);
                    }
                }
                card.bottom()
            }
        }
    }
    fn paint_details(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        let c2 = self.paint_card(cv, x, y, w, s(154.0), &s);
        let dw = (c2.w - s(2.0 * CARD_PAD + CONTROL_GAP)) * 0.5;
        let dh = s(54.0);
        let mode = self.snap.scene.mode;
        let p_val = phase_label(self.snap.scene.phase);
        let cyc_val = cycle_label(mode, self.snap.scene.day);

        let d2y = c2.y + s(20.0);
        self.draw_dropdown(
            cv,
            BoxF::new(c2.x + s(CARD_PAD), d2y, dw, dh),
            "月相（夜间可见）",
            &p_val,
            17,
            &s,
        );
        self.draw_dropdown(
            cv,
            BoxF::new(c2.x + s(CARD_PAD + CONTROL_GAP) + dw, d2y, dw, dh),
            if mode == 1 {
                "四季流转速度"
            } else if mode == 3 {
                "随机切换间隔"
            } else {
                "播放一天速度"
            },
            &cyc_val,
            18,
            &s,
        );

        // Date input row (matches sync_child_windows y offset!)
        let date_y = c2.y + s(DATE_Y);
        let date_edit_focused = unsafe { GetFocus() == GetDlgItem(self.h, 85) };
        cv.round_rect(
            c2.x + s(CARD_PAD),
            date_y,
            s(226.0),
            s(CONTROL_H),
            s(CONTROL_RADIUS),
            Some(BG_CARD),
            1.0,
            Some(if date_edit_focused {
                ACCENT
            } else {
                BORDER_STRONG
            }),
            if date_edit_focused { 1.5 } else { 1.0 },
        );
        self.draw_button(
            cv,
            BoxF::new(c2.x + s(254.0), date_y, s(96.0), s(CONTROL_H)),
            "应用日期",
            HitId::Cmd(26),
            BtnKind::Secondary,
            true,
            &s,
        );
        self.draw_button(
            cv,
            BoxF::new(c2.x + s(358.0), date_y, s(82.0), s(CONTROL_H)),
            "恢复自动",
            HitId::ClearDate,
            BtnKind::Subtle,
            true,
            &s,
        );
        cv.text_single(
            "模拟日期会影响季节与太阳高度",
            c2.x + s(452.0),
            date_y,
            c2.w - s(468.0),
            s(CONTROL_H),
            self.fonts.small,
            TEXT_MUTED,
            DT_RIGHT,
        );
        c2.bottom()
    }

    fn paint_favorites(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        let fav_count = self.snap.favorites.len();
        let rows = fav_count.div_ceil(3).max(1) as f32;
        let c3_h = s(2.0 * CARD_PAD + rows * CONTROL_H + (rows - 1.0) * CONTROL_GAP);
        let c3 = self.paint_card(cv, x, y, w, c3_h, &s);
        if fav_count == 0 {
            cv.text_single(
                "暂无收藏。点击预览中的爱心即可保存。",
                c3.x + s(CARD_PAD),
                c3.y + (c3.h - s(24.0)) * 0.5,
                c3.w - s(2.0 * CARD_PAD),
                s(24.0),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
        } else {
            let fg = s(CONTROL_GAP);
            let fw = (c3.w - s(2.0 * CARD_PAD) - fg * 2.0) / 3.0;
            let favs = self.snap.favorites.clone();
            for (i, fav) in favs.iter().enumerate() {
                let col = (i % 3) as f32;
                let row = (i / 3) as f32;
                let fr = BoxF::new(
                    c3.x + s(CARD_PAD) + col * (fw + fg),
                    c3.y + s(CARD_PAD) + row * s(CONTROL_H + CONTROL_GAP),
                    fw,
                    s(CONTROL_H),
                );
                let active = *fav == self.snap.scene;
                let wall = self
                    .library
                    .iter()
                    .find(|v| pack::same_scene(&v.id, &fav.package))
                    .map_or(fav.package.as_str(), |v| v.name.as_str());
                let kind = if fav.kind == 0 {
                    "自动"
                } else {
                    NAMES[fav.kind.min(14) as usize - 1]
                };
                let title = format!(
                    "{} · {} · {} · {}",
                    wall,
                    scene_title(fav),
                    kind,
                    time_title(fav)
                );
                self.draw_button(
                    cv,
                    fr,
                    &title,
                    HitId::Cmd(402 + i),
                    if active {
                        BtnKind::AccentSoft
                    } else {
                        BtnKind::Secondary
                    },
                    true,
                    &s,
                );
            }
        }
        c3.bottom()
    }

    fn paint_row(
        &mut self,
        cv: &mut Canvas,
        r: BoxF,
        icon: Icon,
        title: &str,
        sub: &str,
        control: Option<(usize, bool)>,
    ) {
        let u = self.px(1.);
        let mid = r.y + r.h * 0.5;
        let x = r.x + 20. * u;
        let hover = control.is_some_and(|(cmd, _)| self.hover == Some(HitId::Cmd(cmd)));
        cv.round_rect(
            x,
            mid - 19. * u,
            38. * u,
            38. * u,
            11. * u,
            Some(if hover {
                BG_ACCENT_SOFT_HOVER
            } else {
                0xEFF3FF
            }),
            1.,
            None,
            0.,
        );
        cv.draw_icon(icon, x + 19. * u, mid, 19. * u, ACCENT);
        cv.text_single(
            title,
            x + 53. * u,
            mid - 24. * u,
            r.w - 150. * u,
            24. * u,
            self.fonts.heading,
            if hover { ACCENT } else { TEXT_PRIMARY },
            DT_LEFT,
        );
        cv.text_single(
            sub,
            x + 53. * u,
            mid + 3. * u,
            r.w - 150. * u,
            21. * u,
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        if let Some((cmd, on)) = control {
            let id = HitId::Cmd(cmd);
            let p = self.progress(id);
            cv.draw_toggle(
                BoxF::new(r.right() - 64. * u, mid - 12. * u, 44. * u, 24. * u),
                on,
                hover,
                if on { p } else { 1. - p },
            );
            self.hit(r, id)
        }
    }
    fn paint_page_weather(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) -> f32 {
        self.paint_section_title(cv, "当地天气", x, y + s(6.), w);
        self.paint_badge(
            cv,
            x + w - s(172.),
            y + s(9.),
            if self.snap.weather_manual {
                "手动指定 · 共用城市"
            } else if self.snap.declared_location {
                "跟随场景位置"
            } else {
                "跟随场景 · 备用城市"
            },
            ACCENT,
            BG_ACCENT_SOFT,
            None,
            s,
        );
        let card = BoxF::new(x, y + s(50.), w, s(204.));
        let left = x + s(CARD_PAD);
        let right = x + w - s(CARD_PAD);
        cv.round_rect(
            x,
            card.y,
            w,
            card.h,
            s(CARD_RADIUS),
            Some(0xE2EEFF),
            1.,
            Some(0xD3E4FA),
            1.,
        );
        let cx = x + w - s(298.);
        let cy = card.y + s(69.);
        let wet = self.snap.forecast.as_ref().is_some_and(|f| f.kind >= 3);
        if !wet {
            cv.circle(cx + s(38.), cy - s(11.), s(38.), 0xFFC468, 1.)
        }
        if self.snap.forecast.as_ref().is_none_or(|f| f.kind != 0) {
            for (dx, dy, rad) in [(-44., 15., 26.), (-7., 0., 41.), (33., 16., 25.)] {
                cv.circle(cx + s(dx), cy + s(dy), s(rad), 0xFFFFFF, 0.98);
            }
            cv.fill_rect(cx - s(44.), cy + s(9.), s(77.), s(32.), 0xffffff, 1.);
            if wet {
                for j in 0..3 {
                    let xx = cx + s(-28. + j as f32 * 24.);
                    cv.line(
                        xx,
                        cy + s(49.),
                        xx - s(5.),
                        cy + s(60.),
                        s(3.),
                        0x7BA0ED,
                        1.,
                    )
                }
            }
        }
        let city = self.snap.city.as_ref();
        let place = city.map_or("尚未选择城市", |c| c.name.as_str());
        cv.text_single(
            place,
            left + s(6.),
            card.y + s(13.),
            s(550.),
            s(34.),
            self.fonts.mode,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        let desc = if let Some(f) = &self.snap.forecast {
            let age = self.snap.forecast_age;
            format!(
                "{:.0}°  {}     ·    {} 分钟前更新",
                f.temp,
                NAMES[f.kind.min(13) as usize],
                age
            )
        } else if city.is_some() {
            "暂无有效预报".into()
        } else {
            "离线模拟".into()
        };
        cv.text_single(
            &desc,
            left + s(6.),
            card.y + s(51.),
            s(580.),
            s(34.),
            self.fonts.section,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        let note = if !self.snap.net_status.is_empty() {
            self.snap.net_status.clone()
        } else if let Some(c) = city {
            format!(
                "{:.3}°，{:.3}°    ·    {}",
                c.latitude, c.longitude, c.timezone
            )
        } else {
            "场景未声明位置；可手动搜索城市，或使用离线模拟".into()
        };
        cv.text_single(
            &note,
            left + s(6.),
            card.y + s(91.),
            s(580.),
            s(26.),
            self.fonts.small,
            TEXT_SECONDARY,
            DT_LEFT,
        );
        let busy = self.net.pending.is_some();
        let has_city = city.is_some();
        if has_city {
            self.draw_button_icon(
                cv,
                BoxF::new(right - s(133.), card.y + s(19.), s(133.), s(36.)),
                "刷新预报",
                Some(Icon::Refresh),
                HitId::Cmd(28),
                BtnKind::Secondary,
                !busy,
                s,
            )
        }
        let input = y + s(SEARCH_Y);
        let focused = unsafe { GetFocus() == GetDlgItem(self.h, 83) };
        cv.round_rect(
            left,
            input,
            w - s(181.),
            s(CONTROL_H),
            s(10.),
            Some(BG_CARD),
            1.,
            Some(if focused { ACCENT } else { BORDER }),
            1.,
        );
        cv.draw_icon(
            Icon::Search,
            left + s(14.),
            input + s(19.),
            s(13.),
            TEXT_MUTED,
        );
        self.draw_button(
            cv,
            BoxF::new(right - s(132.), input, s(132.), s(38.)),
            "手动选城市",
            HitId::Cmd(20),
            BtnKind::Primary,
            !busy,
            s,
        );
        let section = card.bottom() + s(23.);
        self.paint_section_title(cv, "壁纸天气", x, section, w);
        let scope = format!(
            "{}{}",
            if self.snap.has_candidate {
                "仅预览 · "
            } else {
                ""
            },
            self.scope()
        );
        self.link(
            cv,
            BoxF::new(right - s(234.), section, s(234.), s(28.)),
            &scope,
            HitId::Open(4),
            DT_RIGHT,
        );
        let r = self.paint_card(
            cv,
            x,
            section + s(42.),
            w,
            s(if has_city { 158. } else { 80. }),
            s,
        );
        let follow = self.snap.scene.kind == 0 && self.snap.scene.mode == 0;
        let current = format!("当前画面   ·   {}", self.weather_title());
        let source = format!(
            "{}    ·    {}{}",
            self.snap.weather_tag,
            scene_title(&self.snap.scene),
            if self.snap.supports_frozen {
                if self.snap.frozen_water {
                    " · 河面已结冰"
                } else {
                    " · 河面未结冰"
                }
            } else {
                ""
            }
        );
        self.paint_row(
            cv,
            BoxF::new(x, r.y, w, s(79.)),
            Icon::Weather,
            &current,
            &source,
            None,
        );
        self.link(
            cv,
            BoxF::new(right - s(142.), r.y + s(20.), s(142.), s(39.)),
            "调整环境",
            HitId::Open(2),
            DT_RIGHT,
        );
        if has_city {
            cv.fill_rect(left, r.y + s(79.), right - left, 1., BORDER, 1.);
            let hint = if matches!(self.snap.scene.mode, 1 | 3) {
                "开启后退出流转或随机模式，使用所选城市天气"
            } else if follow {
                "关闭后固定当前天气，保留季节和时刻"
            } else {
                "保留指定的季节和时刻，刷新预报不会自动开启跟随"
            };
            self.paint_row(
                cv,
                BoxF::new(x, r.y + s(79.), w, s(79.)),
                Icon::Refresh,
                "跟随城市天气",
                hint,
                Some((38, follow)),
            );
        }
        let action_y = r.bottom() + s(11.);
        if self.snap.weather_manual {
            self.link(
                cv,
                BoxF::new(right - s(198.), action_y, s(198.), s(32.)),
                "恢复跟随场景",
                HitId::Cmd(21),
                DT_RIGHT,
            );
        } else if self.snap.fallback_city {
            self.link(
                cv,
                BoxF::new(right - s(198.), action_y, s(198.), s(32.)),
                "清除备用城市",
                HitId::Cmd(43),
                DT_RIGHT,
            );
        }
        cv.text_single(
            if self.snap.weather_manual {
                "手动选定的位置适用于所有显示器。"
            } else {
                "各显示器跟随自身场景位置；未声明时使用备用城市。"
            },
            x,
            action_y + s(4.),
            (w - s(210.)).max(s(100.)),
            s(24.),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        cv.text_single(
            "Open-Meteo 提供天气与城市检索；实时天气约每 30 分钟更新。",
            x,
            r.bottom() + s(49.),
            w,
            s(22.),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        cv.text_single(
            if self.snap.supports_frozen {
                "河面冻融根据持续温度历史判断，与积雪和瞬时天气独立。"
            } else {
                "积雪和水珠仍根据近 72 小时天气估算。"
            },
            x,
            r.bottom() + s(73.),
            w,
            s(22.),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        r.bottom() + s(100.)
    }
    fn paint_page_display(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) -> f32 {
        let n = self.snap.screens.len();
        self.paint_section_title(cv, "已连接的显示器", x, y + s(6.), w);
        if n > 1 {
            cv.text_single(
                "选择屏幕以调整壁纸和环境",
                x,
                y + s(6.),
                w,
                s(28.),
                self.fonts.small,
                TEXT_MUTED,
                DT_RIGHT,
            );
        }
        let width = if n > 1 { (w - s(16.)) * 0.5 } else { w };
        for (j, screen) in self.snap.screens.clone().iter().enumerate() {
            let left = x + (j % 2) as f32 * (width + s(16.));
            let top = y + s(50. + (j / 2) as f32 * 152.);
            let id = if j == self.index {
                HitId::Open(0)
            } else {
                HitId::Cmd(100 + j)
            };
            let active = j == self.index && n > 1;
            let card = BoxF::new(left, top, width, s(136.));
            cv.round_rect(
                left,
                top,
                width,
                card.h,
                s(16.),
                Some(if self.hover == Some(id) {
                    BG_HOVER
                } else {
                    BG_CARD
                }),
                1.,
                Some(if active { ACCENT } else { BORDER }),
                1.,
            );
            let cx = left + s(if n > 1 { 95. } else { 126. });
            let cy = top + s(61.);
            let aspect = screen.w.max(1) as f32 / screen.h.max(1) as f32;
            let mw = (s(88.) * aspect).min(s(if n > 1 { 145. } else { 196. }));
            let mh = mw / aspect;
            cv.fill_rect(cx - s(6.), cy + mh * 0.5, s(12.), s(10.), TEXT_MUTED, 1.);
            cv.round_rect(
                cx - s(28.),
                cy + mh * 0.5 + s(9.),
                s(56.),
                s(4.),
                s(2.),
                Some(TEXT_MUTED),
                1.,
                None,
                0.,
            );
            cv.round_rect(
                cx - mw * 0.5,
                cy - mh * 0.5,
                mw,
                mh,
                s(7.),
                Some(TEXT_PRIMARY),
                1.,
                None,
                0.,
            );
            if let Some(img) = thumbnail(&screen.image, screen.layer) {
                cv.poster(
                    img,
                    cx - mw * 0.5 + s(4.),
                    cy - mh * 0.5 + s(4.),
                    mw - s(8.),
                    mh - s(8.),
                    s(4.),
                )
            }
            let tx = left + s(if n > 1 { 185. } else { 252. });
            cv.text_single(
                &format!("显示器 {}", j + 1),
                tx,
                top + s(24.),
                s(104.),
                s(26.),
                self.fonts.section,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            if active {
                self.paint_badge(
                    cv,
                    tx + s(98.),
                    top + s(25.),
                    "当前屏幕",
                    ACCENT,
                    BG_ACCENT_SOFT,
                    None,
                    s,
                );
            }
            cv.text_single(
                &format!("{} × {}   ·   {}", screen.w, screen.h, screen.name),
                tx,
                top + s(52.),
                card.right() - tx - s(18.),
                s(24.),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
            let (fg, bg, dot) = reason_colors(&screen.reason);
            self.paint_badge(cv, tx, top + s(86.), &screen.reason, fg, bg, Some(dot), s);
            self.hit(card, id);
        }
        let y = y + s(50. + 152. * n.div_ceil(2) as f32);
        let multi = self.paint_card(cv, x, y, w, s(80.), s);
        let info = if n < 2 {
            "连接第二块屏幕后可选择复制或独立配置"
        } else if self.snap.independent {
            "每块屏幕可分别设置壁纸、季节、天气和时刻"
        } else {
            "所有屏幕共用壁纸和环境，被遮挡时分别暂停"
        };
        self.paint_row(cv, multi, Icon::Scene, "多屏配置", info, None);
        if n > 1 {
            self.draw_segmented(
                cv,
                BoxF::new(x + w - s(295.), y + s(21.), s(275.), s(38.)),
                &[
                    (HitId::Cmd(39), "复制模式", !self.snap.independent),
                    (HitId::Cmd(40), "独立配置", self.snap.independent),
                ],
                s,
            );
        } else {
            cv.text_single(
                "当前仅一块屏幕",
                x,
                y,
                w - s(20.),
                s(80.),
                self.fonts.small,
                TEXT_MUTED,
                DT_RIGHT,
            )
        }
        let y = multi.bottom() + s(25.);
        self.paint_section_title(cv, "播放策略", x, y, w);
        cv.text_single(
            "对所有显示器生效",
            x,
            y,
            w,
            s(28.),
            self.fonts.small,
            TEXT_MUTED,
            DT_RIGHT,
        );
        let width = (w - s(16.)) * 0.5;
        for (j, (title, sub)) in [
            (
                "遮挡时暂停    推荐",
                "仅暂停被前台窗口遮挡的屏幕，返回桌面后恢复播放。",
            ),
            ("遮挡时继续", "窗口覆盖桌面时继续播放，适合透明窗口。"),
        ]
        .iter()
        .enumerate()
        {
            let r = BoxF::new(x + j as f32 * (width + s(16.)), y + s(42.), width, s(90.));
            let active = self.snap.always == (j == 1);
            let id = HitId::Cmd(41 + j);
            let fg = if active { ACCENT } else { TEXT_PRIMARY };
            cv.round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                s(16.),
                Some(if active {
                    0xEEF2FF
                } else if self.hover == Some(id) {
                    BG_HOVER
                } else {
                    BG_CARD
                }),
                1.,
                Some(if active { BORDER_ACCENT } else { BORDER }),
                1.,
            );
            cv.ring(
                r.x + s(26.),
                r.y + s(30.),
                s(8.),
                s(if active { 4.5 } else { 1.5 }),
                if active { ACCENT } else { BORDER_STRONG },
                1.,
            );
            cv.text_single(
                title,
                r.x + s(46.),
                r.y + s(17.),
                r.w - s(60.),
                s(25.),
                self.fonts.body_semi,
                fg,
                DT_LEFT,
            );
            cv.text_single(
                sub,
                r.x + s(46.),
                r.y + s(47.),
                r.w - s(60.),
                s(23.),
                self.fonts.small,
                TEXT_SECONDARY,
                DT_LEFT,
            );
            self.hit(r, id)
        }
        let pause = self.paint_card(cv, x, y + s(148.), w, s(80.), s);
        self.paint_row(
            cv,
            pause,
            Icon::Pause,
            "暂停全部屏幕",
            "保留当前画面。锁屏、息屏或休眠时也会自动暂停。",
            Some((3, self.snap.paused)),
        );
        pause.bottom()
    }
    fn paint_page_perf(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32 + Copy,
    ) -> f32 {
        self.paint_section_title(cv, "渲染与功耗", x, y + s(6.), w);
        let power = if self.snap.battery {
            "电池供电"
        } else {
            "全局设置"
        };
        cv.text_single(
            power,
            x,
            y + s(6.),
            w,
            s(28.),
            self.fonts.small,
            TEXT_MUTED,
            DT_RIGHT,
        );
        let y = y + s(50.);
        let rh = s(76.);
        let card = self.paint_card(cv, x, y, w, rh * 3., s);
        let right = x + w - s(20.);
        let fps = self.snap.fps;
        let cap = if self.snap.battery && !self.snap.battery_full {
            fps.min(30)
        } else {
            fps
        };
        let status = format!(
            "当前上限 {cap} FPS{}",
            if cap < fps {
                " · 电池限制生效"
            } else {
                ""
            }
        );
        self.paint_row(
            cv,
            BoxF::new(x, y, w, rh),
            Icon::Gauge,
            "帧率上限",
            &status,
            None,
        );
        self.paint_row(
            cv,
            BoxF::new(x, y + rh, w, rh),
            Icon::Expand,
            "渲染比例",
            "降低比例可减轻显卡负载",
            None,
        );
        self.paint_row(
            cv,
            BoxF::new(x, y + 2. * rh, w, rh),
            Icon::Battery,
            "电池供电时限制至 30 FPS",
            "接通电源后恢复所选上限",
            Some((348, !self.snap.battery_full)),
        );
        for j in 1..=2 {
            cv.fill_rect(x + s(20.), y + j as f32 * rh, w - s(40.), 1., BORDER, 1.)
        }
        let rates = std::array::from_fn::<_, 5, _>(|j| {
            (
                HitId::Cmd(340 + j),
                ["15", "30", "60", "90", "120"][j],
                fps == [15, 30, 60, 90, 120][j],
            )
        });
        let scales = std::array::from_fn::<_, 3, _>(|j| {
            (
                HitId::Cmd(345 + j),
                ["50%", "75%", "100%"][j],
                self.snap.scale == [50, 75, 100][j],
            )
        });
        self.draw_segmented(
            cv,
            BoxF::new(right - s(269.), y + s(19.), s(269.), s(38.)),
            &rates,
            s,
        );
        self.draw_segmented(
            cv,
            BoxF::new(right - s(200.), y + rh + s(19.), s(200.), s(38.)),
            &scales,
            s,
        );
        let y = card.bottom() + s(26.);
        let ww = (w - s(18.)) * 0.5;
        let xx = x + ww + s(18.);
        self.paint_section_title(cv, "桌面天气交互", x, y, w);
        let top = y + s(42.);
        let row = s(94.);
        for l in [x, xx] {
            self.paint_card(cv, l, top, ww, row, s);
        }
        self.paint_row(
            cv,
            BoxF::new(x, top, ww, row),
            Icon::Weather,
            "桌面图标天气",
            "雨雪和霜露沿图标边缘显现",
            Some((351, self.snap.icon_weather)),
        );
        self.paint_row(
            cv,
            BoxF::new(xx, top, ww, row),
            Icon::Monitor,
            "任务栏天气",
            "任务栏在侧边时，特效移至屏幕底边",
            Some((352, self.snap.taskbar_weather)),
        );
        let y = top + row + s(26.);
        self.paint_section_title(cv, "系统偏好", x, y, ww);
        self.paint_section_title(cv, "关于与更新", xx, y, ww);
        self.link(
            cv,
            BoxF::new(right - s(130.), y, s(130.), s(28.)),
            "许可与署名",
            HitId::Cmd(29),
            DT_RIGHT,
        );
        let top = y + s(42.);
        for l in [x, xx] {
            self.paint_card(cv, l, top, ww, row * 2., s);
            cv.fill_rect(l + s(20.), top + row, ww - s(40.), 1., BORDER, 1.);
        }
        self.paint_row(
            cv,
            BoxF::new(x, top, ww, row),
            Icon::Scene,
            "联动 Windows 主题色",
            "跟随主屏取色，关闭或退出时恢复原色",
            Some((350, self.snap.sync_accent)),
        );
        self.paint_row(
            cv,
            BoxF::new(x, top + row, ww, row),
            Icon::Power,
            "开机自动启动",
            "登录 Windows 后在托盘运行",
            Some((349, self.snap.autorun)),
        );
        let title = format!("Atmosphere Desktop   {}", env!("CARGO_PKG_VERSION"));
        self.paint_row(
            cv,
            BoxF::new(xx, top, ww - s(60.), row),
            Icon::Info,
            &title,
            &self.updater.status.clone(),
            None,
        );
        let label = self.updater.button().to_string();
        self.draw_button(
            cv,
            BoxF::new(right - s(106.), top + s(28.), s(106.), s(38.)),
            &label,
            HitId::Cmd(33),
            if self.updater.has_update() {
                BtnKind::Primary
            } else {
                BtnKind::Secondary
            },
            !self.updater.busy(),
            s,
        );
        self.paint_row(
            cv,
            BoxF::new(xx, top + row, ww, row),
            Icon::Refresh,
            "自动检查更新",
            "启动后及每天检查一次正式版",
            Some((35, !self.snap.disable_update_check)),
        );
        if !self.updater.detail.is_empty() {
            self.link(
                cv,
                BoxF::new(right - s(170.), top + 2. * row + s(8.), s(170.), s(36.)),
                "查看更新详情",
                HitId::Cmd(34),
                DT_RIGHT,
            )
        }
        top + row * 2. + s(44.)
    }

    unsafe fn start_apply(&mut self, cfg: &mut Config, list: &mut [Screen]) -> Result<(), String> {
        if self.load_pending() {
            self.notify("场景资源仍在加载，请稍候");
            return Ok(());
        }
        let draft = self.candidate.as_ref().ok_or("请先预览")?;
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
        let mut next = cfg.clone();
        *next.edit(&list[selected].mon.id) = draft.scene.clone();
        let targets = list
            .iter()
            .enumerate()
            .filter(|(i, screen)| {
                *i != selected
                    && screen.gpu.device_key() != draft.device
                    && pack::same_scene(&next.scene(&screen.mon.id).package, &draft.scene.package)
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
                    scene: Box::new(draft.scene.clone()),
                    cfg: Box::new(next),
                },
                targets,
            ));
            self.invalidate();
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
        let current = self.prepared_preview.clone().ok_or("场景资源尚未准备")?;
        if self
            .preview_variant_target
            .is_some_and(|target| current.0.frozen_water != target)
            || (current.0.supports_frozen
                && draft.scene.mode == 2
                && current.0.frozen_water != (draft.scene.season == 4 && draft.scene.frozen_water))
        {
            return Err("河面状态已变化，请等待场景准备完毕后再应用".into());
        }
        let mut next = cfg.clone();
        *next.edit(&list[selected].mon.id) = draft.scene.clone();
        prepared.push((selected, current.clone()));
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
            Some((
                pack::builtin(&m.id).map_or(m.id.clone(), |b| b.id.to_owned()),
                data,
            ))
        } else {
            None
        };
        next.store()?;
        let imported = install.is_some();
        let saved_key = if let Some((key, bytes)) = install {
            if let Err(e) = save_scene(&key, bytes) {
                cfg.store()
                    .map_err(|restore| format!("场景保存失败：{e}。配置恢复失败：{restore}"))?;
                return Err(format!("场景文件保存失败：{e}"));
            }
            Some(key)
        } else {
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
        self.expanded = false;
        set_text(
            self.h,
            85,
            &cfg.scene(&list[selected].mon.id)
                .date
                .map(|d| d.to_string())
                .unwrap_or_default(),
        );
        self.set_page(0);
        self.notify("壁纸与环境已应用");
        if imported {
            self.library.clear();
            if let Err(e) = self.reload_library() {
                eprintln!("刷新壁纸库：{e}")
            }
        }
        self.refresh(&list[selected]);
        Ok(())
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
                    MessageBoxW(
                        self.h,
                        w("没有可移除的外部场景或本地更新。内置场景不能移除。").as_ptr(),
                        w("移除场景包").as_ptr(),
                        MB_ICONINFORMATION,
                    );
                    return Ok(());
                }
                let labels: Vec<_> = items.iter().map(|item| item.1.as_str()).collect();
                let choice = self.menu_at(a, 1, &labels);
                if choice == 0 {
                    return Ok(());
                }
                let (key, label) = &items[choice - 1];
                let builtin = pack::builtin(key);
                let question = if let Some(b) = builtin {
                    format!(
                        "移除「{}」的本地更新？\n使用它的显示器和收藏仍使用同名内置场景 v{}，不会移除内置资源。",
                        b.name, b.version
                    )
                } else {
                    format!(
                        "移除本地场景包「{}」？\n使用它的显示器和收藏将改用内置山谷林海，保留模拟参数。只删除本机安装目录中的副本。",
                        label.replace("&&", "&")
                    )
                };
                if MessageBoxW(
                    self.h,
                    w(&question).as_ptr(),
                    w("移除场景包").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                ) != IDYES
                {
                    return Ok(());
                }
                if builtin.is_none() {
                    next.forget_package(key);
                }
                remove = Some(key.clone());
            }
            _ => unreachable!(),
        }

        // Prepare every affected GPU before changing any file or live screen.
        let mut prepared: Vec<(usize, PreparedScene)> = Vec::new();
        for (i, screen) in list.iter().enumerate() {
            let key = &next.scene(&screen.mon.id).package;
            let forced = remove
                .as_ref()
                .is_some_and(|id| pack::same_scene(key, id) && pack::builtin(id).is_some());
            if !forced && key == &cfg.scene(&screen.mon.id).package {
                continue;
            }
            let shared = prepared.iter().find(|(other, _)| {
                screen.gpu.device_key() == list[*other].gpu.device_key()
                    && pack::same_scene(key, &next.scene(&list[*other].mon.id).package)
            });
            let scene = if let Some((_, scene)) = shared {
                scene.clone()
            } else if let Some(remove_id) = &remove
                && pack::same_scene(key, remove_id)
                && let Some(b) = pack::builtin(remove_id)
            {
                prepare_scene(&screen.gpu, b.bytes)?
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
        let result = if let Some(key) = remove {
            remove_scene(&key)
        } else {
            Ok(())
        };
        if let Err(e) = result {
            cfg.store()
                .map_err(|restore| format!("场景保存失败：{e}。配置恢复失败：{restore}"))?;
            return Err(format!("场景文件操作失败，已保留原场景：{e}"));
        }
        for (i, scene) in prepared {
            list[i].apply(scene);
        }
        *cfg = next;
        self.cancel_draft();

        self.expanded = false;
        set_text(
            self.h,
            85,
            &cfg.scene(&list[self.index].mon.id)
                .date
                .map(|d| d.to_string())
                .unwrap_or_default(),
        );
        if a == 31 {
            self.set_page(1);
            self.notify("已移除本地场景包");
            self.library.clear();
            if let Err(e) = self.reload_library() {
                eprintln!("刷新壁纸库：{e}")
            }
        }

        self.refresh(&list[self.index]);
        Ok(())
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
                self.menu_at(
                    10,
                    100,
                    &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            }
            12 => self.menu_at(12, 200, &MODES),
            13 => self.menu_at(13, 210, &PICKS),
            14 => self.menu_at(14, 240, &[&["自动"][..], &NAMES].concat()),
            15 if supports_frozen && sc.mode == 2 => self.menu_at(
                15,
                260,
                &[
                    "自动",
                    "夏季",
                    "春季",
                    "秋季",
                    "冬季（液水）",
                    "冬季（河面冻结）",
                ],
            ),
            15 => self.menu_at(15, 260, &["自动", "夏季", "春季", "秋季", "冬季"]),
            16 => {
                let mut v = vec!["自动".to_string()];
                v.extend((0..24).map(|i| format!("{i:02}:00")));
                self.menu_at(16, 270, &v.iter().map(String::as_str).collect::<Vec<_>>())
            }
            17 => self.menu_at(
                17,
                300,
                &[
                    "自动",
                    "新月",
                    "娥眉月",
                    "上弦月",
                    "盈凸月",
                    "满月",
                    "亏凸月",
                    "下弦月",
                    "残月",
                ],
            ),
            18 if sc.mode == 1 => self.menu_at(
                18,
                321,
                &["一年 1 分钟", "一年 5 分钟", "一年 15 分钟", "一年 60 分钟"],
            ),
            18 if sc.mode == 3 => self.menu_at(
                18,
                320,
                &["仅手动随机", "30 秒", "1 分钟", "5 分钟", "15 分钟"],
            ),
            18 => self.menu_at(18, 320, &["停止", "1 分钟", "5 分钟", "15 分钟", "60 分钟"]),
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
                self.menu_at(19, 400, &v.iter().map(String::as_str).collect::<Vec<_>>())
            }
            25 => self.menu_at(
                25,
                340,
                &[
                    "15 FPS",
                    "30 FPS",
                    "60 FPS",
                    "90 FPS",
                    "120 FPS",
                    "渲染 50%",
                    "渲染 75%",
                    "渲染 100%",
                    if cfg.battery_full {
                        "电池限制到 30 FPS"
                    } else {
                        "取消电池限制"
                    },
                    if autorun(false) {
                        "关闭开机启动"
                    } else {
                        "开机启动"
                    },
                ],
            ),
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
                    self.invalidate();
                } else if self.downloader.active_id().is_some() {
                    self.notify("正在下载其他官方壁纸，请稍候或先点击取消");
                } else if let Some(scene) = official {
                    self.notify(&format!("开始下载「{}」", scene.name));
                    self.downloader.start(scene);
                    self.invalidate();
                }
                return Ok(false);
            }
            if pack::same_scene(&item.id, &cfg.scene(&id).package) {
                if self.candidate.is_none() {
                    self.quick_page = (a - LIBRARY_BASE) / QUICK_COUNT;
                    self.set_page(0);
                    return Ok(false);
                }
                a = 32;
            } else {
                let mut scene = sc;
                scene.package.clone_from(&item.id);
                wake_device(list, self.index)?;
                self.stage(&list[self.index], scene, None)?;
                self.quick_page = (a - LIBRARY_BASE) / QUICK_COUNT;
                self.set_page(0);
                return Ok(false);
            }
        }
        if a >= 402 {
            if let Some(fav) = cfg.favorites.get(a - 402).cloned() {
                if self.candidate.is_some() || !pack::same_scene(&fav.package, &sc.package) {
                    wake_device(list, self.index)?;
                    self.stage(&list[self.index], fav.clone(), None)?;
                    if !matches!(self.page, 0 | 2) {
                        self.set_page(2)
                    }
                } else {
                    *cfg.edit(&id) = fav.clone();
                    set_text(h, 85, &fav.date.map(|d| d.to_string()).unwrap_or_default());
                    self.sim = Simulation::default();
                    self.notify("已应用收藏");
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if self.candidate.is_some() && matches!(a, 11 | 31 | 100..=199 | 400 | 401) {
            self.notify("请先应用或取消当前壁纸预览");
            self.set_page(0);
            return Ok(false);
        }
        if matches!(a, 11 | 23 | 31) {
            self.change_scene(a, cfg, list)?;
            return Ok(false);
        }
        if matches!(a,6|7|26|200..=203|210..=229|240..=254|260..=265|270..=294|300..=308|320..=324)
        {
            if a == 265 && (!supports_frozen || sc.mode != 2) {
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
            let date = if a == 26 { text(h, 85) } else { String::new() };
            edit_environment(&mut next, a, &date)?;
            let changed = next != sc;
            if !changed && a != 7 {
                return Ok(false);
            }
            if matches!(a, 7 | 203) {
                self.sim = Simulation::default()
            } else if (next.day, next.mode) != (sc.day, sc.mode) {
                self.sim.elapsed = 0.
            }
            if matches!(a,6|7|200..=203|210..=229) {
                set_text(h, 85, &next.date.map(|d| d.to_string()).unwrap_or_default());
            }
            if (210..=229).contains(&a) {
                self.transition = Some(Instant::now());
            }
            if let Some(draft) = &mut self.candidate {
                draft.scene = next;
                return Ok(false);
            }
            *cfg.edit(&id) = next;
            return Ok(true);
        }
        if matches!(a, 3 | 35 | 348..=352) {
            self.animate(HitId::Cmd(a))
        }

        match a {
            0 => return Ok(false),
            1 => {
                set_text(h, 85, &sc.date.map(|d| d.to_string()).unwrap_or_default());
                if IsWindowVisible(h) == 0 {
                    self.catalog_sync.ensure_started();
                    if let Err(e) = self.reload_library() {
                        eprintln!("加载壁纸库：{e}")
                    }
                    self.refresh(&list[self.index]);
                    self.status(cfg, list, *paused);
                    // Compose off-screen while DWM still has no visible frame to decorate.
                    self.first_frame = self.render(null_mut());
                }
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                    // A restore requested during the system minimize transition can be ignored.
                    if IsIconic(h) != 0 {
                        SetTimer(h, RESTORE_TIMER, 500, None);
                    }
                } else {
                    ShowWindow(h, SW_SHOWNORMAL);
                }
                self.invalidate();
                SetForegroundWindow(h);
                return Ok(false);
            }
            8 => {
                KillTimer(h, RESTORE_TIMER);
                ShowWindow(h, SW_HIDE);
                self.preview = None;
                self.preview_pending = false;
                self.first_frame = None;
                self.thumbs = Rc::default();
                self.cancel_draft();

                self.expanded = false;
                self.keyboard = None;
                return Ok(false);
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
                return Ok(false);
            }
            4 => cfg.always = !cfg.always,
            5 => PostQuitMessage(0),
            20 => {
                if self.net.pending.is_some() {
                    return Ok(false);
                }

                let q = text(h, 83);
                if q.trim().is_empty() {
                    return Err("请输入城市名".into());
                }
                self.net.request(None, q);
                self.net.status = "正在搜索城市…".into();

                return Ok(false);
            }
            21 => {
                cfg.follow_scene_weather();
                self.weather_refresh = None;
                self.notify("已恢复跟随场景位置");
            }
            43 => {
                if cfg.weather_manual || cfg.city.is_none() {
                    return Ok(false);
                }
                if MessageBoxW(
                    h,
                    w("未声明位置的场景将使用离线模拟；声明位置的场景不受影响。清除备用城市？")
                        .as_ptr(),
                    w("清除备用城市").as_ptr(),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) != IDYES
                {
                    return Ok(false);
                }
                // Clear the legacy fallback, not matching keyed forecasts that
                // declared-location scenes may still currently use.
                cfg.city = None;
                cfg.cache = None;
                self.weather_refresh = None;
            }

            22 => {
                wake_device(list, self.index)?;
                self.import(&list[self.index], sc)?;
                return Ok(false);
            }

            33 => {
                if self.updater.busy() {
                    return Ok(false);
                }
                self.updater.action();
                self.invalidate();
                return Ok(false);
            }
            34 => {
                MessageBoxW(
                    h,
                    w(&self.updater.detail).as_ptr(),
                    w("软件更新").as_ptr(),
                    MB_ICONINFORMATION,
                );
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
                self.invalidate();
                return Ok(false);
            }
            32 => {
                self.cancel_draft();

                set_text(
                    h,
                    85,
                    &cfg.scene(&id)
                        .date
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                );
                self.expanded = false;
                self.set_page(0);
                self.notify("已取消预览，桌面保持不变");

                self.refresh(&list[self.index]);
                return Ok(false);
            }
            27 | 349 => {
                autorun(true);
            }
            28 => {
                if self.net.pending.is_some() {
                    return Ok(false);
                }

                if let Some(city) = active_city {
                    self.weather_refresh = Some(city);
                    self.weather_status = "正在刷新预报…".into();
                }
                return Ok(false);
            }
            29 => {
                MessageBoxW(
                    h,
                    w(&format!(
                        "Atmosphere Desktop {}\r\n\r\n壁纸目录：{}\r\n配置目录：%LOCALAPPDATA%\\Atmosphere\r\n气象与城市检索：© Open-Meteo.com\r\n运行环境：Rust · Win32 · Direct3D 11\r\n\r\n完整第三方依赖许可可通过命令行查看：\r\nAtmosphere.exe --licenses",
                        env!("CARGO_PKG_VERSION"),
                        scenes_dir().display()
                    ))
                    .as_ptr(),
                    w("许可与署名").as_ptr(),
                    MB_ICONINFORMATION,
                );
                return Ok(false);
            }
            100..=199 => {
                self.index = (a - 100).min(list.len() - 1);
                set_text(
                    h,
                    85,
                    &cfg.scene(&list[self.index].mon.id)
                        .date
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                );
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

                    cfg.favorites.push(sc)
                }
            }

            401 => {
                cfg.favorites.retain(|s| s != &sc);
                self.notify("已移出收藏");
            }
            _ => {}
        }
        Ok(true)
    }
}

fn edit_environment(s: &mut Scene, a: usize, date: &str) -> Result<(), String> {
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
                674,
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
                layers_changed: false,
                frames: 0,
                t: 0.,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: "QA hidden".into(),
                sim: Simulation::default(),
            }];
            let initial = list[0].prepare("").unwrap();
            list[0].apply(initial);
            let mut cfg = Config {
                fps: 60,
                scale: 100,
                disable_accent_sync: true,
                disable_update_check: true,
                ..Default::default()
            };
            cfg.common = Scene::preset(1);
            cfg.store().unwrap();
            let mut panel = Panel::new(hwnd);
            panel.refresh(&list[0]);
            panel.reload_library().unwrap();
            assert_eq!(
                panel
                    .library
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect::<Vec<_>>(),
                ["山谷林海", "灯塔海岸", "雪山草甸"]
            );
            assert!(panel.library.iter().all(|x| !x.removable));
            while panel.library.iter().any(|x| x.cover.is_none()) {
                let (i, image) = panel
                    .covers
                    .as_ref()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(20))
                    .unwrap();
                panel.library[i].cover = Some(image);
            }
            let hdc = GetDC(hwnd);
            panel.set_page(1);
            panel.status(&cfg, &list, false);
            assert!(!panel.status(&cfg, &list, false));
            assert!(panel.status(&cfg, &list, true));
            assert!(panel.status(&cfg, &list, false));
            let cv = panel.render(hdc).unwrap();
            for i in 0..3 {
                assert!(
                    panel.hits.iter().any(|x| x.enabled
                        && x.id == HitId::Cmd(LIBRARY_BASE + i)
                        && x.rect.h > 0.)
                );
            }
            let mut buf = format!("P6\n{} {}\n255\n", cv.w, cv.h).into_bytes();
            for pix in cv.pixels_at(0, 0).chunks_exact(4) {
                buf.extend_from_slice(&[pix[2], pix[1], pix[0]]);
            }
            std::fs::write(out.join("native-three-library.ppm"), buf).unwrap();
            drop(cv);
            let mut paused = false;
            let rounds = if std::env::var_os("ATMOSPHERE_SWITCH_PERF").is_some() {
                9
            } else {
                3
            };
            for i in [1, 2, 0].into_iter().cycle().take(rounds) {
                let expected = &pack::BUILTINS[i];
                let old = list[0].gpu.layers.name.clone();
                let t = Instant::now();
                panel
                    .command(LIBRARY_BASE + i, &mut cfg, &mut list, &mut paused)
                    .unwrap();
                let stage_ms = t.elapsed().as_secs_f64() * 1000.;
                assert!(panel.load_pending() && panel.preview_waiting());
                panel.status(&cfg, &list, false);
                drop(panel.render(hdc).unwrap());
                let response_ms = t.elapsed().as_secs_f64() * 1000.;
                let mut polls = Vec::new();
                let mut prev = Instant::now();
                let mut sim = Simulation::default();
                while panel.load_pending() {
                    let q = Instant::now();
                    panel.poll_scene_load(&mut cfg, &mut list);
                    polls.push(q.elapsed().as_secs_f64() * 1000.);
                    assert_eq!(list[0].gpu.layers.name, old);
                    assert!(t.elapsed() < Duration::from_secs(30));
                    if prev.elapsed() >= Duration::from_millis(33) && panel.preview_waiting() {
                        sim.tick(&cfg.common, &cfg, 0.033);
                        let mut params = sim.params;
                        params[22] = -1.;
                        panel.preview.as_mut().unwrap().draw(params, false).unwrap();
                        prev = Instant::now();
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                let ready_ms = t.elapsed().as_secs_f64() * 1000.;
                assert_eq!(panel.candidate.as_ref().unwrap().name, expected.name);
                assert_eq!(panel.preview.as_ref().unwrap().layers.name, expected.name);
                panel.status(&cfg, &list, false);
                drop(panel.render(hdc).unwrap());
                let mut simulation = Simulation::default();
                simulation.tick(&panel.candidate.as_ref().unwrap().scene, &cfg, 0.);
                let mut params = simulation.params;
                params[22] = -1.;
                let p = panel.preview.as_mut().unwrap();
                let key = p.texture_key();
                p.draw(params, false).unwrap();
                let frame = p.capture_rgba8().unwrap();
                assert!(frame.iter().any(|&x| x > 10));
                let first_ms = t.elapsed().as_secs_f64() * 1000.;
                let a = Instant::now();
                panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
                let apply_ms = a.elapsed().as_secs_f64() * 1000.;
                assert!(panel.candidate.is_none());
                assert_eq!(list[0].gpu.layers.name, expected.name);
                assert_eq!(
                    list[0].gpu.texture_key(),
                    key,
                    "selected screen reuses exact prepared preview texture"
                );
                assert_eq!(list[0].gpu.layers.depth.is_some(), i != 0);
                assert_eq!(
                    Config::load().common.package,
                    pack::selection_id(expected.id)
                );
                assert_eq!(cfg.common.pick, 2);
                let mut uploads: Vec<f64> = polls.iter().copied().filter(|&x| x >= 0.15).collect();
                uploads.sort_by(f64::total_cmp);
                polls.sort_by(f64::total_cmp);
                eprintln!(
                    "SWITCH_ASYNC_UI {} stage_ms={stage_ms:.3} first_response_ms={response_ms:.3} ready_ms={ready_ms:.3} first_ms={first_ms:.3} apply_ms={apply_ms:.3} poll_p95={:.3} poll_max={:.3} upload_p95={:.3} uploads={}",
                    expected.id,
                    polls[(polls.len() - 1) * 95 / 100],
                    polls.last().unwrap(),
                    uploads
                        .get(uploads.len().saturating_sub(1) * 95 / 100)
                        .copied()
                        .unwrap_or(0.),
                    uploads.len()
                );
            }
            // Fast alternation: only latest accepted draft may publish, with no
            // mutation of active wallpaper or settings until explicit Apply.
            let live = cfg.common.package.clone();
            for i in [1, 2, 1] {
                panel
                    .command(LIBRARY_BASE + i, &mut cfg, &mut list, &mut paused)
                    .unwrap();
                assert!(panel.load_pending());
                panel.poll_scene_load(&mut cfg, &mut list);
            }
            let start = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8))
            }
            assert_eq!(
                panel.candidate.as_ref().unwrap().name,
                panel.library[1].name
            );
            assert_eq!(cfg.common.package, live);
            panel.command(32, &mut cfg, &mut list, &mut paused).unwrap();
            assert!(panel.candidate.is_none() && !panel.load_pending());
            panel
                .command(LIBRARY_BASE + 2, &mut cfg, &mut list, &mut paused)
                .unwrap();
            std::thread::sleep(Duration::from_millis(100));
            panel.poll_scene_load(&mut cfg, &mut list);
            panel.command(8, &mut cfg, &mut list, &mut paused).unwrap();
            assert!(panel.candidate.is_none() && !panel.load_pending());
            assert_eq!(cfg.common.package, live);
            println!("latest request wins; cancel and close leave old settings/textures unchanged");
            // OS-driven hide/lock cancels bounded pending work as well.
            panel
                .command(LIBRARY_BASE + 2, &mut cfg, &mut list, &mut paused)
                .unwrap();
            panel.cancel_hidden_load(&list[0]);
            assert!(panel.candidate.is_none() && !panel.load_pending());
            // A local newer version may have a valid CRC and manifest but invalid WebP.
            // The original builtin must be used without committing partially decoded layers.
            let base = pack::LIGHTHOUSE;
            let e = base[4..].iter().position(|&x| x == 10).unwrap() + 4;
            let mut manifest: serde_json::Value = serde_json::from_slice(&base[4..e]).unwrap();
            manifest["version"] = 5.into();
            let mut broken = vec![0; 4];
            broken.extend(serde_json::to_vec(&manifest).unwrap());
            broken.push(10);
            let data_start = broken.len();
            broken.extend(&base[e + 1..]);
            broken[data_start] = b'X';
            let crc = crc32fast::hash(&broken[4..]);
            broken[..4].copy_from_slice(&crc.to_le_bytes());
            assert_eq!(pack::parse(&broken).unwrap().0.version, 5);
            save("scene-lighthouse-coast.atmos", &broken).unwrap();
            let mut scene = cfg.common.clone();
            scene.package = "lighthouse-coast".into();
            panel.stage(&list[0], scene, None).unwrap();
            let started = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert!(started.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8))
            }
            assert_eq!(panel.preview.as_ref().unwrap().layers.name, "灯塔海岸");
            assert_eq!(
                panel.preview_source.as_ref().unwrap().bytes(),
                pack::LIGHTHOUSE
            );
            panel.command(32, &mut cfg, &mut list, &mut paused).unwrap();
            std::fs::remove_file(path("scene-lighthouse-coast.atmos")).unwrap();
            // Same corrupt payload as explicit new import: fail closed rather than silently substituting.
            manifest["id"] = "qa-bad-import".into();
            manifest["name"] = "bad fixture".into();
            let mut imported = vec![0; 4];
            imported.extend(serde_json::to_vec(&manifest).unwrap());
            imported.push(10);
            imported.extend(&broken[data_start..]);
            let crc = crc32fast::hash(&imported[4..]);
            imported[..4].copy_from_slice(&crc.to_le_bytes());
            assert!(validate_import(&pack::parse(&imported).unwrap().0).is_ok());
            let mut scene = cfg.common.clone();
            scene.package = "qa-bad-import".into();
            panel.stage(&list[0], scene, Some(imported)).unwrap();
            let started = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert!(started.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8))
            }
            assert!(panel.candidate.is_none());
            assert_eq!(cfg.common.package, live);
            assert!(!path("scene-qa-bad-import.atmos").exists());
            println!(
                "bad local override resets staged data to builtin; explicit malformed import leaves old wallpaper intact"
            );

            assert!(installed().unwrap().is_empty());
            println!(
                "3 BUILTINS native library + preview + apply + storage + depth/legacy transitions passed"
            );
            ReleaseDC(hwnd, hdc);
            drop(panel);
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
            let hwnd = window(1096, 674);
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
                    None => screen.prepare("").unwrap(),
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
            cfg.common = Scene::preset(1);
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
            let start = Instant::now();
            panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
            assert_eq!(panel.is_applying(), !shared);
            let mut max = 0.0f64;
            while panel.load_pending() {
                let t = Instant::now();
                panel.poll_scene_load(&mut cfg, &mut list);
                max = max.max(t.elapsed().as_secs_f64() * 1000.);
                if panel.load_pending() {
                    assert!(cfg.common.package.is_empty());
                    assert!(
                        list.iter()
                            .all(|s| s.gpu.layers.name == pack::BUILTINS[0].name)
                    )
                }
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(8));
            }
            let applied_ms = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(cfg.common.package, "alpine-meadow");
            assert!(
                list.iter()
                    .all(|s| s.gpu.layers.name == "雪山草甸" && s.gpu.layers.depth.is_some())
            );
            assert_eq!(list[0].gpu.texture_key(), key);
            assert_eq!(
                list[1].gpu.texture_key() == list[0].gpu.texture_key(),
                shared
            );
            // Applying the new scene did not draw/present on the frozen viewport.
            assert_eq!(list[1].gpu.capture_rgba8().unwrap(), old_frame);
            list[1].gpu.draw(params, false).unwrap();
            assert_ne!(list[1].gpu.capture_rgba8().unwrap(), old_frame);
            println!(
                "shared={shared} atomic apply {:.2}ms max UI poll {max:.3}ms, frozen backbuffer exactly retained",
                applied_ms
            );
            if shared {
                // Compare to the next uninterrupted frame, not the previous
                // frame: weather can advance even on its first zero-dt tick.
                let frozen = list[1].gpu.capture_rgba8().unwrap();
                let mut next = params;
                next[2] += 1. / 60.;
                list[1].gpu.draw(next, false).unwrap();
                let expected = list[1].gpu.capture_rgba8().unwrap();
                list[1].gpu.reset_weather_for_scene();
                list[1].gpu.draw(params, false).unwrap();
                assert!(list[1].gpu.capture_rgba8().unwrap() == frozen);
                list[1].gpu.park_scene();
                let h = list[1].h;
                assert!(list[1].gpu.sleep(h));
                list[0].gpu.draw(params, false).unwrap();
                assert_eq!(list[0].gpu.texture_key(), key);
                wake_device(&mut list, 1).unwrap();
                let mut wake = WakeLoad::new(1, &list[1], false, &cfg, &panel);
                let timer = Instant::now();
                loop {
                    if let Some(scene) = wake.poll(&list).unwrap() {
                        list[1].restore(scene);
                        break;
                    }
                    assert!(timer.elapsed() < Duration::from_secs(5));
                    std::thread::sleep(Duration::from_millis(2));
                }
                assert_eq!(list[1].gpu.texture_key(), key);
                assert!(list[1].gpu.has_still());
                list[1].gpu.draw(next, false).unwrap();
                assert!(!list[1].gpu.has_still());
                assert!(list[1].gpu.capture_rgba8().unwrap() == expected);
            }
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
    // Isolated native test only. Insert into ui.rs::tests in the test checkout.
    #[test]
    #[ignore = "Actual external format6 pack, isolated LOCALAPPDATA and hidden D3D11 windows"]
    fn actual_format6_weather_ice_native_import_preview_apply() {
        use std::path::PathBuf;
        let root = std::env::var_os("ATMOSPHERE_PALACE_UI_SANDBOX").expect("isolated root");
        assert_eq!(std::env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
        let root = PathBuf::from(root);
        assert!(root.ends_with("format6-ui-sandbox"));
        assert_eq!(
            std::fs::read_to_string(root.join("qa-marker.txt"))
                .unwrap()
                .trim(),
            "atmosphere-format6-native-qa"
        );
        let out = PathBuf::from(
            std::env::var_os("ATMOSPHERE_PALACE_UI_OUTPUT").expect("isolated actual output"),
        );
        assert!(out.is_dir() && std::fs::read_dir(&out).unwrap().next().is_none());
        assert!(installed().unwrap().is_empty() && !path("settings.json").exists());
        let pack_file = PathBuf::from(
            std::env::var_os("ATMOSPHERE_PALACE_PACK").expect("actual format6 package"),
        );
        let imported = read_package(&pack_file.to_string_lossy()).unwrap();
        let manifest = pack::parse(&imported).unwrap().0;
        let expected = std::env::var("ATMOSPHERE_PALACE_EXPECTED_ID").expect("candidate ID");
        assert_eq!(manifest.format, 6);
        assert_eq!(manifest.id, expected);
        assert!(pack::builtin(&manifest.id).is_none());
        validate_import(&manifest).unwrap();
        let city = manifest
            .location
            .clone()
            .expect("declared Beijing palace location");
        assert_eq!(city.timezone, "Asia/Shanghai");
        assert!((city.latitude - 39.9207918361198).abs() < 1e-7);
        assert!((city.longitude - 116.38632237911224).abs() < 1e-7);
        let frozen = pack::frozen_package(&imported, &manifest).expect("validated frozen variant");
        let fm = pack::parse(frozen).unwrap().0;
        assert_eq!(fm.format, 5);
        assert_eq!(fm.id, manifest.id);
        let maps_for = |data: &[u8], m: &pack::Manifest| {
            let a = pack::depth_attachments(data, m);
            assert!(a.iter().all(Option::is_some));
            a.iter()
                .map(|x| {
                    let (blob, crc) = x.unwrap();
                    crate::depth::DepthMap::parse(blob, crc).unwrap()
                })
                .collect::<Vec<_>>()
        };
        let liquid_maps = maps_for(&imported, &manifest);
        let frozen_maps = maps_for(frozen, &fm);
        assert!(
            liquid_maps
                .iter()
                .chain(&frozen_maps)
                .all(|x| x.width == 960 && x.height == 540 && x.same_calibration(&liquid_maps[0]))
        );
        assert!(
            liquid_maps
                .iter()
                .all(|m| m.semantic.iter().any(|&x| x == 4))
        );
        assert!(
            frozen_maps
                .iter()
                .all(|m| !m.semantic.iter().any(|&x| x == 4) && m.semantic.iter().any(|&x| x == 2))
        );
        let viewport = std::env::var("ATMOSPHERE_PALACE_VIEWPORT").expect("960x540 or 3440x1440");
        let (ww, hh): (u32, u32) = match viewport.as_str() {
            "960x540" => (960, 540),
            "3440x1440" => (3440, 1440),
            _ => panic!("unapproved viewport"),
        };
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
                674,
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
                ww as i32,
                hh as i32,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!background.is_null());
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsWindowVisible(background), 0);
            let mut list = [Screen {
                h: background,
                mon: Monitor {
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: ww as i32,
                        bottom: hh as i32,
                    },
                    id: "format6-native-qa".into(),
                },
                gpu: gpu::Renderer::new(background, ww, hh).unwrap(),
                thumbs: Rc::default(),
                layers_changed: false,
                frames: 0,
                t: 0.,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: "QA hidden isolated format6 import".into(),
                sim: Simulation::default(),
            }];
            let initial = list[0].prepare("").unwrap();
            list[0].apply(initial);
            let old_texture = list[0].gpu.texture_key();
            let mut cfg = Config {
                fps: 60,
                scale: 100,
                disable_accent_sync: true,
                disable_icon_weather: true,
                disable_taskbar_weather: true,
                disable_update_check: true,
                ..Default::default()
            };
            cfg.common = Scene::preset(5);
            cfg.store().unwrap();
            let old_settings = std::fs::read(path("settings.json")).unwrap();
            let mut panel = Panel::new(hwnd);
            panel.refresh(&list[0]);
            panel.reload_library().unwrap();
            let mut staged = cfg.common.clone();
            staged.package = pack::selection_id(&manifest.id).to_owned();
            let installed_file = path(&format!("scene-{}.atmos", manifest.id));
            assert!(!installed_file.exists());
            let start = Instant::now();
            panel
                .stage(&list[0], staged, Some(imported.clone()))
                .unwrap();
            panel.set_page(0);
            assert!(panel.load_pending());
            let wait = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert_eq!(list[0].gpu.texture_key(), old_texture);
                assert!(wait.elapsed() < Duration::from_secs(90));
                std::thread::sleep(Duration::from_millis(8));
            }
            let layers = panel.draft_layers().expect("prepared liquid preview");
            assert!(layers.supports_frozen && !layers.frozen_water);
            assert!(layers.location.as_ref().unwrap().same_site(&city));
            assert_eq!(
                panel.preview_source.as_ref().unwrap().bytes(),
                imported.as_slice()
            );
            assert_eq!(cfg.common.package, "");
            assert_eq!(std::fs::read(path("settings.json")).unwrap(), old_settings);
            assert!(!installed_file.exists());

            // UI location state is from the actual draft's validated manifest.
            let mut paused = false;
            panel.status(&cfg, &list, false);
            assert!(!panel.snap.weather_manual && panel.snap.declared_location);
            assert!(panel.snap.city.as_ref().unwrap().same_site(&city));
            let wuxi = City {
                name: "无锡 · 江苏".into(),
                latitude: 31.57,
                longitude: 120.3,
                timezone: "Asia/Shanghai".into(),
            };
            cfg.set_manual_city(wuxi.clone()); // real geocoding selection uses this same Config method.
            panel.status(&cfg, &list, false);
            assert!(panel.snap.weather_manual);
            assert!(panel.snap.city.as_ref().unwrap().same_site(&wuxi));
            assert!(panel.command(21, &mut cfg, &mut list, &mut paused).unwrap());
            panel.status(&cfg, &list, false);
            assert!(!panel.snap.weather_manual);
            assert!(panel.snap.city.as_ref().unwrap().same_site(&city));

            // Select fixed ice through the actual environment command; Apply
            // before complete variant preparation cannot publish old liquid.
            panel
                .command(265, &mut cfg, &mut list, &mut paused)
                .unwrap();
            assert!(panel.candidate.as_ref().unwrap().scene.frozen_water);
            panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
            assert!(panel.candidate.is_some() && !installed_file.exists());
            let previous = panel.preview.as_ref().unwrap().texture_key();
            panel.ensure_preview_variant(&list[0], true);
            assert!(panel.load_pending() && !panel.draft_layers().unwrap().frozen_water);
            // Rapid reversal before that generation completes must cancel it.
            panel
                .command(264, &mut cfg, &mut list, &mut paused)
                .unwrap();
            panel.ensure_preview_variant(&list[0], false);
            assert!(!panel.load_pending() && !panel.draft_layers().unwrap().frozen_water);
            assert_eq!(panel.preview.as_ref().unwrap().texture_key(), previous);
            panel
                .command(265, &mut cfg, &mut list, &mut paused)
                .unwrap();
            panel.ensure_preview_variant(&list[0], true);
            let wait = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert_eq!(list[0].gpu.texture_key(), old_texture);
                if panel.load_pending() {
                    assert_eq!(panel.preview.as_ref().unwrap().texture_key(), previous);
                    assert!(!panel.draft_layers().unwrap().frozen_water);
                }
                assert!(wait.elapsed() < Duration::from_secs(90));
                std::thread::sleep(Duration::from_millis(8));
            }
            let layers = panel
                .draft_layers()
                .expect("prepared actual frozen preview");
            assert!(layers.supports_frozen && layers.frozen_water);
            assert!(layers.location.as_ref().unwrap().same_site(&city));
            assert!(
                !layers
                    .depth
                    .as_ref()
                    .unwrap()
                    .semantic
                    .iter()
                    .any(|&x| x == 4)
            );
            assert!(
                panel.transition.is_none(),
                "liquid/ice preview must not crossfade"
            );
            assert_eq!(
                panel.preview_source.as_ref().unwrap().bytes(),
                imported.as_slice()
            );
            panel.status(&cfg, &list, false);
            assert!(panel.snap.frozen_water);
            panel.set_page(3);
            let hdc = GetDC(hwnd);
            assert!(!hdc.is_null());
            let cv = panel.render(hdc).unwrap();
            let mut ppm = format!("P6\n{} {}\n255\n", cv.w, cv.h).into_bytes();
            for px in cv.pixels_at(0, 0).chunks_exact(4) {
                ppm.extend_from_slice(&[px[2], px[1], px[0]])
            }
            std::fs::write(out.join("native-location-ice-panel.ppm"), ppm).unwrap();
            drop(cv);
            panel.set_page(0);
            let mut sim = Simulation::default();
            sim.tick_for(
                &panel.candidate.as_ref().unwrap().scene,
                &cfg,
                Some(&city),
                0.,
            );
            let mut p = sim.params;
            p[22] = -1.;
            let preview = panel.preview.as_mut().unwrap();
            let ice_key = preview.texture_key();
            preview.draw(p, false).unwrap();
            let shot = preview.capture_rgba8().unwrap();
            assert!(!shot.is_empty() && shot.iter().any(|&x| x > 10));
            std::fs::write(out.join("native-frozen-preview.rgba"), shot).unwrap();

            // Apply reuses exact complete frozen texture set, but saves the WHOLE
            // format6 outer package (never the selected internal format5 payload).
            panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
            assert!(panel.candidate.is_none() && !panel.load_pending());
            assert_eq!(list[0].gpu.texture_key(), ice_key);
            assert!(list[0].gpu.layers.frozen_water);
            assert_eq!(cfg.common.package, manifest.id);
            let restored = Config::load();
            assert!(restored.common.frozen_water && !restored.weather_manual);
            assert!(
                restored
                    .effective_city(Some(&city))
                    .unwrap()
                    .same_site(&city)
            );
            assert_eq!(std::fs::read(&installed_file).unwrap(), imported);
            assert!(
                installed()
                    .unwrap()
                    .iter()
                    .any(|(id, _)| id == &manifest.id)
            );

            let render_roles = |screen: &mut Screen, cfg: &Config, ice: bool| {
                let mut bare = Scene::preset(15);
                bare.pick = 0;
                bare.season = 4;
                bare.kind = 1;
                bare.hour = Some(12.);
                bare.absolute_hour = true;
                bare.weather_override = true;
                let roles = if ice {
                    vec![
                        ("winter-ice", bare, 0.),
                        ("ice-thin", Scene::preset(17), 0.25),
                        ("ice-mid", Scene::preset(16), 0.5),
                        ("ice-thick", Scene::preset(15), 1.),
                    ]
                } else {
                    vec![
                        ("clear", Scene::preset(5), 0.),
                        ("winter-liquid", bare, 0.),
                        ("liquid-thin", Scene::preset(17), 0.25),
                        ("liquid-mid", Scene::preset(16), 0.5),
                        ("liquid-thick", Scene::preset(15), 1.),
                    ]
                };
                let mut hashes = Vec::new();
                for (label, mut scene, amount) in roles {
                    scene.package = manifest.id.clone();
                    scene.frozen_water = ice;
                    screen.gpu.reset_weather_for_scene();
                    let mut sim = Simulation::default();
                    sim.tick_for(&scene, cfg, Some(&city), 0.);
                    let mut p = sim.params;
                    p[22] = -1.;
                    assert!(
                        (p[11] - amount).abs() < 1e-5,
                        "unexpected snow amount: {label}"
                    );
                    screen.gpu.draw(p, false).unwrap();
                    let frame = screen.gpu.capture_rgba8().unwrap();
                    assert_eq!(frame.len(), ww as usize * hh as usize * 4);
                    assert!(
                        frame
                            .chunks_exact(4)
                            .any(|x| x[0] > 20 || x[1] > 20 || x[2] > 20)
                    );
                    assert!(
                        frame
                            .chunks_exact(4)
                            .any(|x| x[0] < 100 || x[1] < 100 || x[2] < 100)
                    );
                    hashes.push(crc32fast::hash(&frame));
                    std::fs::write(out.join(format!("{viewport}-{label}.rgba")), frame).unwrap();
                }
                assert!(hashes.windows(2).all(|x| x[0] != x[1]));
                hashes
            };
            let ih = render_roles(&mut list[0], &cfg, true);

            // Reload the installed whole pack in the opposite fixed state;
            // desktop retains complete frozen frame/resources until actual Apply.
            let mut liquid = cfg.common.clone();
            liquid.frozen_water = false;
            panel.stage(&list[0], liquid, None).unwrap();
            let wait = Instant::now();
            while panel.load_pending() {
                panel.poll_scene_load(&mut cfg, &mut list);
                assert_eq!(list[0].gpu.texture_key(), ice_key);
                assert!(wait.elapsed() < Duration::from_secs(90));
                std::thread::sleep(Duration::from_millis(8));
            }
            let layers = panel.draft_layers().unwrap();
            assert!(!layers.frozen_water && layers.supports_frozen);
            assert!(
                layers
                    .depth
                    .as_ref()
                    .unwrap()
                    .semantic
                    .iter()
                    .any(|&x| x == 4)
            );
            assert_eq!(
                panel.preview_source.as_ref().unwrap().bytes(),
                imported.as_slice()
            );
            let liquid_key = panel.preview.as_ref().unwrap().texture_key();
            panel.command(23, &mut cfg, &mut list, &mut paused).unwrap();
            assert_eq!(list[0].gpu.texture_key(), liquid_key);
            assert!(!list[0].gpu.layers.frozen_water);
            assert!(!Config::load().common.frozen_water);
            assert_eq!(std::fs::read(&installed_file).unwrap(), imported);
            let lh = render_roles(&mut list[0], &cfg, false);
            assert!(ih.iter().zip(&lh[1..]).all(|(a, b)| a != b));

            // Exercise the production runtime WakeLoad path (not just the explicit
            // UI preview) on controlled chronological cold -> warm history.
            let mut live = Scene::default();
            live.package = manifest.id.clone();
            live.season = 4;
            cfg.common = live;
            let policy = manifest.freeze_policy().unwrap();
            let key = crate::freeze::location_key(&manifest.id, &city, policy);
            let stamp = chrono::Utc::now().timestamp();
            let last = stamp.div_euclid(3600) * 3600 - 3600;
            let cold = (0..policy.freeze_hours)
                .map(|i| crate::weather::TemperatureHour {
                    at: last - (policy.freeze_hours - 1 - i) as i64 * 3600,
                    temp: -5.,
                })
                .collect::<Vec<_>>();
            let mut state = crate::freeze::State::default();
            assert!(state.update(&key, policy, &cold, stamp));
            cfg.freeze_states.insert(key.clone(), state.clone());
            cfg.store().unwrap();
            cfg = Config::load();
            assert!(crate::scene_runtime::desired_frozen(
                &cfg.common,
                &cfg,
                &list[0].gpu.layers.meta(),
                stamp
            ));
            let previous_frame = list[0].gpu.capture_rgba8().unwrap();
            let previous_key = list[0].gpu.texture_key();
            let mut wake = crate::WakeLoad::new(0, &list[0], true, &cfg, &panel);
            assert!(wake.valid(&list[0], &manifest.id, true));
            let wait = Instant::now();
            loop {
                if let Some(prepared) = wake.poll(&list).unwrap() {
                    assert!(prepared.0.frozen_water);
                    assert_ne!(prepared.0.source_key, list[0].gpu.layers.source_key);
                    assert_eq!(list[0].gpu.capture_rgba8().unwrap(), previous_frame);
                    list[0].restore(prepared);
                    break;
                }
                assert_eq!(list[0].gpu.texture_key(), previous_key);
                assert!(wait.elapsed() < Duration::from_secs(90));
                std::thread::sleep(Duration::from_millis(8));
            }
            assert!(!wake.valid(&list[0], &manifest.id, true));
            assert!(list[0].gpu.layers.frozen_water);
            assert!(
                !list[0]
                    .gpu
                    .layers
                    .depth
                    .as_ref()
                    .unwrap()
                    .semantic
                    .contains(&4)
            );
            drop(wake);
            // The existing state is stable on missing history and survives restart;
            // only a complete warm window switches it back.
            assert!(state.update(&key, policy, &[], stamp + 3600));
            let warm = (1..=policy.thaw_hours)
                .map(|i| crate::weather::TemperatureHour {
                    at: last + i as i64 * 3600,
                    temp: 7.,
                })
                .collect::<Vec<_>>();
            let later = stamp + policy.thaw_hours as i64 * 3600;
            assert!(!state.update(&key, policy, &warm, later));
            cfg.freeze_states.insert(key.clone(), state);
            cfg.store().unwrap();
            cfg = Config::load();
            assert!(!crate::scene_runtime::desired_frozen(
                &cfg.common,
                &cfg,
                &list[0].gpu.layers.meta(),
                later
            ));
            let mut wake = crate::WakeLoad::new(0, &list[0], false, &cfg, &panel);
            assert!(wake.valid(&list[0], &manifest.id, false));
            let old_key = list[0].gpu.texture_key();
            let wait = Instant::now();
            loop {
                if let Some(prepared) = wake.poll(&list).unwrap() {
                    assert!(!prepared.0.frozen_water);
                    list[0].restore(prepared);
                    break;
                }
                assert_eq!(list[0].gpu.texture_key(), old_key);
                assert!(wait.elapsed() < Duration::from_secs(90));
                std::thread::sleep(Duration::from_millis(8));
            }
            assert!(
                list[0]
                    .gpu
                    .layers
                    .depth
                    .as_ref()
                    .unwrap()
                    .semantic
                    .contains(&4)
            );
            println!(
                "FORMAT6_AUTO_STATE actual runtime atomic cold/thaw WakeLoad, restart and cache gap OK"
            );
            println!(
                "FORMAT6_NATIVE_UI {} {}x{}: location follow/manual/restore, canceled stale ice draft, atomic complete variant swap, exact preview/apply+whole package, restart flag, 4+5 actual GPU frames, elapsed {:?}",
                manifest.id,
                ww,
                hh,
                start.elapsed()
            );
            ReleaseDC(hwnd, hdc);
            drop(panel);
            drop(list);
            DestroyWindow(background);
            DestroyWindow(hwnd);
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            if !self.logo.is_null() {
                DestroyIcon(self.logo);
            }
            if !self.edit_bg.is_null() {
                DeleteObject(self.edit_bg as _);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum BtnKind {
    Primary,
    Secondary,
    Subtle,
    AccentSoft,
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
