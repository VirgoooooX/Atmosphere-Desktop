use super::*;
use crate::model::*;
use crate::ui_draw::*;
use crate::weather::*;
use windows_sys::Win32::{Graphics::Dwm::*, System::Registry::*, UI::Controls::Dialogs::*};

pub const WIN_W: f32 = 1096.0;
pub const WIN_H: f32 = 674.0;
// Shared settings layout, in logical pixels. Scale once at the drawing / HWND boundary.
const NAV_H: f32 = 72.0;
const HEADER_H: f32 = NAV_H + 84.0;
const PAD: f32 = 40.0;
const BOTTOM_PAD: f32 = 16.0;
const CARD_PAD: f32 = 18.0;
const CARD_GAP: f32 = 18.0;
const CARD_RADIUS: f32 = 18.0;
const SECTION_H: f32 = 28.0;
const SECTION_OFFSET: f32 = SECTION_H + 12.0;
const CONTROL_H: f32 = 38.0;
const ACTION_H: f32 = 44.0;
const COMPACT_H: f32 = 32.0;
const CONTROL_RADIUS: f32 = 10.0;
const COMPACT_RADIUS: f32 = 7.0;
const CONTROL_GAP: f32 = 10.0;
const EDIT_H: f32 = 20.0;
const EDIT_INSET: f32 = (CONTROL_H - EDIT_H) * 0.5;
const SEARCH_Y: f32 = 50.0;
const DATE_Y: f32 = 96.0;

// Both preview tabs leave room for all four preset rows at the default window size.
const PREVIEW_W: f32 = 432.0;
const PREVIEW_H: f32 = PREVIEW_W * 9.0 / 16.0;
const PREVIEW_CARD_H: f32 = PREVIEW_H + 2.0 * CARD_PAD;
const PREVIEW_GAP: f32 = 28.0;

const EM_SETCUEBANNER: u32 = 0x1501;
const TME_LEAVE: u32 = 0x0002;
const IDC_HAND_ID: *const u16 = 32649 as *const u16;
const IDC_ARROW_ID: *const u16 = 32512 as *const u16;

// Windows 11 DWM attributes (no-op safely on Windows 10)
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;

#[derive(Clone)]
struct ScreenInfo {
    id: String,
    reason: String,
    w: i32,
    h: i32,
}

#[derive(Clone, Default)]
struct Snapshot {
    screens: Vec<ScreenInfo>,
    index: usize,
    paused: bool,
    always: bool,
    independent: bool,
    scene: Scene,
    package_name: String,
    has_candidate: bool,
    city: Option<City>,
    weather_tag: String,
    net_status: String,
    fps: u32,
    scale: u32,
    battery_full: bool,
    sync_accent: bool,
    autorun: bool,
    disable_update_check: bool,
    favorites: Vec<Scene>,
}

#[derive(Clone, Copy, PartialEq)]
enum HitId {
    Nav(u8),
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

const NAV_ITEMS: [&str; 5] = [
    "概览与壁纸",
    "场景模拟",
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

pub type PreparedScene = (gpu::Layers, Rc<[Thumbnail]>);

pub unsafe fn prepare_scene(gpu: &gpu::Renderer, bytes: &[u8]) -> Result<PreparedScene, String> {
    let mut thumbs = Vec::with_capacity(7);
    let layers = gpu.prepare_layers(bytes, |i, w, h, rgba| {
        if i < 7 {
            thumbs.push(Thumbnail::sample(w, h, rgba));
        }
    })?;
    Ok((layers, thumbs.into()))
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

pub struct Panel {
    pub h: HWND,
    pub index: usize,
    pub preview: Option<gpu::Renderer>,
    pub candidate: Option<Vec<u8>>,
    pub sim: Simulation,
    pub last: Instant,
    pub net: Network,
    pub updater: crate::update::Updater,
    page: u8,
    pane: ScenePane,
    thumbs: Rc<[Thumbnail]>,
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
    scroll: [f32; 5],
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
        let (mut x, mut y) = (0, 0);
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let area = info.rcWork;
            let aw = area.right - area.left;
            let ah = area.bottom - area.top;
            scale = dpi
                .min(aw * 96 / WIN_W as i32)
                .min(ah * 96 / WIN_H as i32)
                .max(1);
            let dx = aw - (WIN_W * scale as f32 / 96.0).round() as i32;
            let dy = ah - (WIN_H * scale as f32 / 96.0).round() as i32;
            x = suggested.map_or(area.left + dx / 2, |r| {
                r.left.clamp(area.left, area.left + dx)
            });
            y = suggested.map_or(area.top + dy / 2, |r| r.top.clamp(area.top, area.top + dy));
        } else {
            flags |= SWP_NOMOVE;
        }
        let px = |v: f32| (v * scale as f32 / 96.0).round() as i32;
        SetWindowPos(h, null_mut(), x, y, px(WIN_W), px(WIN_H), flags);
        scale
    }

    pub unsafe fn new(h: HWND) -> Self {
        apply_dwm_style(h);
        let dpi = Self::size_window(h, GetDpiForWindow(h).max(96) as i32, None);
        let fonts = Fonts::new(dpi);
        let edit_bg = CreateSolidBrush(colorref(BG_CARD));
        let px = |n: f32| (n * dpi as f32 / 96.0).round() as i32;

        let preview_h = CreateWindowExW(
            0,
            w("AtmosphereLayer").as_ptr(),
            w("").as_ptr(),
            WS_CHILD | WS_CLIPSIBLINGS,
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
            sim: Simulation::default(),
            last: Instant::now(),
            net: Network::new(),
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
                package_name: "山林".into(),
                weather_tag: "离线模拟".into(),
                autorun: autorun(false),
                ..Default::default()
            },
            hits: Vec::with_capacity(64),
            hover: None,
            pressed: None,
            tracking: false,
            scroll: [0.0; 5],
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
        unsafe { IsWindowVisible(self.h) != 0 && IsIconic(self.h) == 0 && self.page <= 1 }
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

    fn scroll_viewport(&self) -> (f32, f32) {
        let (_, ch) = self.client_size();
        let top = self.px(match self.page {
            0 | 1 => HEADER_H + PREVIEW_CARD_H,
            _ => HEADER_H,
        });
        (top, ch as f32)
    }

    unsafe fn sync_child_windows(&mut self) {
        let pw = self.px(PREVIEW_W).round() as i32;
        let ph = self.px(PREVIEW_H).round() as i32;
        let preview_h = GetDlgItem(self.h, 80);
        if !preview_h.is_null() {
            let rr = self.px(12.0).round() as i32;
            let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, rr * 2, rr * 2);
            SetWindowRgn(preview_h, rgn, 1);
            if self.page <= 1 {
                let x = self.px(PAD + CARD_PAD).round() as i32;
                let y = self.px(HEADER_H + CARD_PAD).round() as i32;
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

        // City search EDIT (page 2)
        let city_edit = GetDlgItem(self.h, 83);
        if !city_edit.is_null() {
            if self.page == 2 {
                let sc = self.scroll[2];
                let x = self.px(PAD + CARD_PAD + 26.0).round() as i32;
                let y = (self.px(HEADER_H + SEARCH_Y + EDIT_INSET) - sc).round() as i32;
                let w = self.client_size().0 - self.px(2.0 * PAD + 320.0).round() as i32;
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

        // Date EDIT (page 1, inside scrollable area)
        let date_edit = GetDlgItem(self.h, 85);
        if !date_edit.is_null() {
            if self.page == 1 && self.pane == ScenePane::Details {
                let (vtop, vbot) = self.scroll_viewport();
                let sc = self.scroll[1];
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

    pub unsafe fn status(&mut self, cfg: &Config, list: &[Screen], paused: bool) {
        let idx = self.index.min(list.len().saturating_sub(1));
        self.index = idx;
        let id = &list[idx].mon.id;
        let sc = cfg.scene(id).clone();

        let weather_tag = if sc.kind != 0 && sc.mode != 3 {
            "固定天气"
        } else if sc.mode == 3 {
            "随机天气"
        } else if cfg.city.is_some() {
            match cfg.forecast() {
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
            .and_then(|d| pack::parse(d).ok())
            .map(|p| format!("预览 · {}", p.0.name))
            .unwrap_or_else(|| list[idx].gpu.layers.name.clone());

        self.snap = Snapshot {
            screens: list
                .iter()
                .map(|s| ScreenInfo {
                    id: s.mon.id.clone(),
                    reason: s.reason.clone(),
                    w: s.mon.rect.right - s.mon.rect.left,
                    h: s.mon.rect.bottom - s.mon.rect.top,
                })
                .collect(),
            index: idx,
            paused,
            always: cfg.always,
            independent: cfg.independent,
            scene: sc,
            package_name,
            has_candidate: self.candidate.is_some(),
            city: cfg.city.clone(),
            weather_tag,
            net_status: self.net.status.clone(),
            fps: cfg.fps,
            scale: cfg.scale,
            battery_full: cfg.battery_full,
            sync_accent: !cfg.disable_accent_sync,
            autorun: autorun(false),
            disable_update_check: cfg.disable_update_check,
            favorites: cfg.favorites.clone(),
        };
        self.invalidate();
    }

    pub unsafe fn refresh(&mut self, screen: &Screen) {
        self.preview = None;
        if self.candidate.is_none() {
            self.thumbs = screen.thumbs.clone();
        }
        self.preview_pending = true;
        self.sim = Simulation::default();
        self.sync_child_windows();
        self.invalidate();
    }

    pub unsafe fn prepare_preview(&mut self, screen: &Screen) -> Result<(), String> {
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
        if let Some(bytes) = &self.candidate {
            (preview.layers, self.thumbs) = prepare_scene(&preview, bytes)?;
        }
        self.preview = Some(preview);
        self.last = Instant::now();
        Ok(())
    }

    pub unsafe fn import(&mut self, screen: &Screen) -> Result<(), String> {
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
        validate_import(&pack::parse(&data)?.0)?;
        if self.preview.is_none() {
            self.preview_pending = true;
            self.prepare_preview(screen)?;
        }
        let preview = self.preview.as_mut().ok_or("预览不可用")?;
        (preview.layers, self.thumbs) = prepare_scene(preview, &data)?;
        preview.reset_weather_for_scene();
        self.candidate = Some(data);
        Ok(())
    }

    pub unsafe fn handle_dpi_changed(&mut self, new_dpi: i32, rect: *const RECT) {
        let old_dpi = self.dpi;
        self.dpi = Self::size_window(self.h, new_dpi.max(96), rect.as_ref());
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

    fn set_page(&mut self, p: u8) {
        let p = p.min(4);
        if self.page != p {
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
            match id {
                HitId::Minimize => {
                    PostMessageW(self.h, ACTION, 9, 0);
                }
                HitId::Close => {
                    PostMessageW(self.h, WM_CLOSE, 0, 0);
                }
                HitId::Pane(pane) => {
                    self.pane = pane;
                    self.scroll[1] = 0.0;
                    self.hover = None;
                    self.sync_child_windows();
                }
                HitId::Nav(p) => self.set_page(p),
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
        }
        self.invalidate();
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
        if self.page <= 1 {
            let card = self.paint_card(&mut cv, content_x, hdr_h, content_w, s(PREVIEW_CARD_H), s);
            if self.preview.is_none()
                && let Some(image) = self.thumbs.get(thumbnail_layer(&self.snap.scene))
            {
                cv.poster(
                    image,
                    card.x + s(CARD_PAD),
                    card.y + s(CARD_PAD),
                    s(PREVIEW_W),
                    s(PREVIEW_H),
                    s(12.0),
                );
            }
            let rx = card.x + s(CARD_PAD + PREVIEW_W + PREVIEW_GAP);
            let rw = card.right() - rx - s(PREVIEW_GAP);
            if self.page == 0 {
                self.paint_overview_preview(&mut cv, rx, hdr_h, rw, s);
            } else {
                self.paint_scene_pinned(&mut cv, rx, hdr_h, rw, s);
            }
        }

        let fixed_hits = self.hits.len();
        let (vtop, vbot) = self.scroll_viewport();
        let view_h = (vbot - vtop).max(1.0);
        let p_idx = self.page as usize;
        let scroll_y = self.scroll[p_idx];

        // Scrollable region clip
        cv.set_clip(0, vtop.floor() as i32, cw, vbot.ceil() as i32);
        let y_start = vtop - scroll_y;
        let mut y = y_start + if self.page <= 1 { s(CARD_GAP) } else { 0.0 };

        match self.page {
            0 => y = self.paint_page_overview(&mut cv, content_x, y, content_w, s),
            1 => y = self.paint_page_scene(&mut cv, content_x, y, content_w, s),
            2 => y = self.paint_page_weather(&mut cv, content_x, y, content_w, s),
            3 => y = self.paint_page_display(&mut cv, content_x, y, content_w, s),
            _ => y = self.paint_page_perf(&mut cv, content_x, y, content_w, s),
        }

        let total_content = (y - y_start) + s(BOTTOM_PAD);
        self.max_scroll = (total_content - view_h).max(0.0);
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
        cv.draw_labels(&mut self.fonts);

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
        cv.draw_logo(self.logo, s(52.0), nav_h * 0.5, s(36.0));
        cv.text_single(
            "Atmosphere",
            s(79.0),
            -s(1.0),
            s(160.0),
            nav_h,
            self.fonts.brand,
            TEXT_PRIMARY,
            DT_LEFT,
        );

        let mut x = s(291.0);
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
                cv.round_rect(
                    x,
                    nav_h - s(3.0),
                    width,
                    s(3.0),
                    s(1.5),
                    Some(ACCENT),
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
            x += width + s(41.0);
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

        let title = if self.page == 0 {
            "我的壁纸"
        } else {
            NAV_ITEMS[self.page as usize]
        };
        let h = s(HEADER_H) - nav_h;
        let cy = nav_h + h * 0.5;
        cv.text_single(
            title,
            s(PAD),
            nav_h,
            s(300.0),
            h,
            self.fonts.title,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        let rect = BoxF::new(
            cw - s(PAD + 142.0),
            cy - s(CONTROL_H * 0.5),
            s(142.0),
            s(CONTROL_H),
        );
        let id = HitId::CmdAt(10);
        cv.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            s(CONTROL_RADIUS),
            Some(if self.hover == Some(id) {
                BG_HOVER
            } else {
                BG_CARD
            }),
            1.0,
            Some(BORDER),
            1.0,
        );
        cv.draw_icon(Icon::Monitor, rect.x + s(24.0), cy, s(18.0), TEXT_PRIMARY);
        cv.text_single(
            &format!("显示器 {}", self.snap.index + 1),
            rect.x + s(43.0),
            rect.y,
            s(73.0),
            rect.h,
            self.fonts.body,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        cv.draw_icon(
            Icon::ChevronDown,
            rect.right() - s(23.0),
            cy,
            s(14.0),
            TEXT_SECONDARY,
        );
        self.hits.push(HitItem {
            rect,
            id,
            enabled: true,
            cursor_hand: true,
        });

        if let Some(sc) = self.snap.screens.get(self.snap.index) {
            let (fg, _, dot) = reason_colors(&sc.reason);
            let width = s(sc.reason.chars().count() as f32 * 13.0 + 4.0);
            let start = rect.x - s(23.0) - width;
            cv.circle(start - s(10.0), cy, s(7.5), dot, 0.09);
            cv.circle(start - s(10.0), cy, s(3.5), dot, 1.0);
            cv.text_single(
                &sc.reason,
                start,
                rect.y,
                width,
                rect.h,
                self.fonts.small,
                fg,
                DT_RIGHT,
            );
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

    fn paint_card_title(&self, cv: &mut Canvas, card: BoxF, title: &str) {
        let pad = self.px(CARD_PAD);
        cv.text_single(
            title,
            card.x + pad,
            card.y + self.px(16.0),
            card.w - 2.0 * pad,
            self.px(22.0),
            self.fonts.heading,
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
        } else {
            ACCENT
        };
        let back = id == HitId::Pane(ScenePane::Presets);
        let width = self.px(label.chars().count() as f32 * 14.0 + 3.0);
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

    fn paint_overview_preview(
        &mut self,
        cv: &mut Canvas,
        rx: f32,
        y: f32,
        rw: f32,
        s: impl Fn(f32) -> f32,
    ) {
        let scene = &self.snap.scene;
        let preset = (1..=20).contains(&scene.pick) && !self.snap.has_candidate;
        let (name, category) = if preset {
            let index = scene.pick as usize - 1;
            let season = ["春季", "夏季", "秋季", "冬季"][index / 5];
            (
                PICKS[index],
                format!("{}  ·  {season}精选", self.snap.package_name),
            )
        } else {
            (
                self.snap.package_name.as_str(),
                if self.snap.has_candidate {
                    "待应用预览"
                } else if pack::builtin(&scene.package).is_some() {
                    "内置场景包"
                } else {
                    "已导入场景包"
                }
                .to_string(),
            )
        };
        cv.draw_icon(Icon::Leaf, rx + s(9.0), y + s(35.0), s(18.0), 0xC97629);
        cv.text_single(
            &category,
            rx + s(27.0),
            y + s(24.0),
            rw - s(28.0),
            s(22.0),
            self.fonts.body,
            TEXT_MUTED,
            DT_LEFT,
        );
        cv.text_single(
            name,
            rx,
            y + s(49.0),
            rw - s(102.0),
            s(46.0),
            self.fonts.scene,
            TEXT_PRIMARY,
            DT_LEFT,
        );

        let (weather_label, weather) = if scene.kind > 0 && scene.mode != 3 {
            ("指定天气", NAMES[scene.kind.min(14) as usize - 1])
        } else if let Some(city) = &self.snap.city
            && scene.mode != 3
        {
            (self.snap.weather_tag.as_str(), city.name.as_str())
        } else {
            ("天气来源", self.snap.weather_tag.as_str())
        };
        let output = format!("{} FPS · {}%", self.snap.fps, self.snap.scale);
        for (offset, width, icon, label, value) in [
            (
                0.0,
                128.0,
                Icon::Scene,
                "运行模式",
                MODES[scene.mode.min(3) as usize],
            ),
            (
                174.0,
                120.0,
                if weather == "晴朗" {
                    Icon::Sun
                } else {
                    Icon::Weather
                },
                weather_label,
                weather,
            ),
            (330.0, 160.0, Icon::Gauge, "帧率与渲染", output.as_str()),
        ] {
            let sx = rx + s(offset);
            if offset > 0.0 {
                cv.fill_rect(sx - s(26.0), y + s(125.0), 1.0, s(51.0), BORDER, 1.0);
            }
            cv.draw_icon(icon, sx + s(8.0), y + s(135.0), s(16.0), TEXT_MUTED);
            cv.text_single(
                label,
                sx + s(22.0),
                y + s(125.0),
                s(width - 22.0),
                s(20.0),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
            cv.text_single(
                value,
                sx,
                y + s(152.0),
                s(width),
                s(24.0),
                self.fonts.value,
                TEXT_PRIMARY,
                DT_LEFT,
            );
        }
        self.link(
            cv,
            BoxF::new(rx + rw - s(94.0), y + s(52.0), s(94.0), s(40.0)),
            "切换场景",
            HitId::Nav(1),
            DT_RIGHT,
        );
        let actions = [
            (
                if self.snap.paused {
                    "继续播放"
                } else {
                    "暂停壁纸"
                },
                if self.snap.paused {
                    Icon::Play
                } else {
                    Icon::Pause
                },
                3,
            ),
            ("随机场景", Icon::Shuffle, 7),
            ("恢复实时", Icon::Refresh, 6),
        ];
        let gap = s(12.0);
        let bw = (rw - 2.0 * gap) / 3.0;
        for (i, (label, icon, cmd)) in actions.into_iter().enumerate() {
            let r = BoxF::new(
                rx + i as f32 * (bw + gap),
                y + s(PREVIEW_CARD_H - CARD_PAD - ACTION_H),
                bw,
                s(ACTION_H),
            );
            self.draw_button_icon(
                cv,
                r,
                label,
                Some(icon),
                HitId::Cmd(cmd),
                if i == 0 {
                    BtnKind::Primary
                } else {
                    BtnKind::Secondary
                },
                true,
                &s,
            );
        }
    }

    fn paint_page_overview(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        self.paint_section_title(cv, "壁纸管理", x, y, w);
        let width = (w - s(CARD_GAP)) * 0.5;
        let left = self.paint_card(cv, x, y + s(SECTION_OFFSET), width, s(106.0), &s);
        let right = self.paint_card(cv, x + w - width, left.y, width, left.h, &s);
        let cy = left.y + left.h * 0.5;
        let sc = &self.snap.scene;
        let candidate = self.snap.has_candidate;
        let custom = pack::builtin(&sc.package).is_none();
        if self.thumbs.len() == 7 {
            cv.thumbnail(
                &self.thumbs[1],
                left.x + s(55.0),
                cy - s(4.0),
                s(70.0),
                s(47.0),
                -11.0,
                BG_CARD,
            );
            cv.thumbnail(
                &self.thumbs[0],
                left.x + s(63.0),
                cy + s(1.0),
                s(70.0),
                s(47.0),
                4.0,
                BG_CARD,
            );
            let layer = thumbnail_layer(sc);
            cv.fill_rect(
                right.x + s(58.0),
                cy + s(18.0),
                s(4.0),
                s(8.0),
                0x495975,
                1.0,
            );
            cv.line(
                right.x + s(49.0),
                cy + s(26.0),
                right.x + s(71.0),
                cy + s(26.0),
                s(3.0),
                0x495975,
                1.0,
            );
            cv.thumbnail(
                &self.thumbs[layer],
                right.x + s(60.0),
                cy,
                s(73.0),
                s(43.0),
                0.0,
                0x35415A,
            );
        }
        let tag = if candidate {
            "预览中，尚未应用"
        } else if custom {
            "已导入场景包"
        } else {
            "内置场景包"
        };
        let layout = if self.snap.independent {
            "独立配置"
        } else {
            "复制模式"
        };
        let detail = self
            .snap
            .screens
            .get(self.snap.index)
            .map(|sc| format!("{} × {}   ·   {layout}", sc.w, sc.h))
            .unwrap_or_default();
        for (r, title, description) in [
            (left, self.snap.package_name.clone(), tag),
            (
                right,
                format!("显示器 {}", self.snap.index + 1),
                detail.as_str(),
            ),
        ] {
            cv.text_single(
                &title,
                r.x + s(119.0),
                cy - s(25.0),
                s(198.0),
                s(24.0),
                self.fonts.heading,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            cv.text_single(
                description,
                r.x + s(119.0),
                cy + s(5.0),
                s(218.0),
                s(20.0),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
        }
        self.draw_button_icon(
            cv,
            BoxF::new(
                left.right() - s(149.0),
                cy - s(CONTROL_H * 0.5),
                s(127.0),
                s(CONTROL_H),
            ),
            "导入场景包",
            Some(Icon::Upload),
            HitId::Cmd(22),
            BtnKind::Secondary,
            true,
            &s,
        );
        self.link(
            cv,
            BoxF::new(right.right() - s(151.0), cy - s(20.0), s(129.0), s(40.0)),
            "显示器与播放",
            HitId::Nav(3),
            DT_RIGHT,
        );
        let by = left.bottom() + s(10.0);
        let mut bx = left.x;
        for (label, cmd, show) in [
            ("切换场景包", 30, true),
            ("移除场景包", 31, true),
            ("取消预览", 32, candidate),
            (
                if self.snap.independent {
                    "应用到当前屏"
                } else {
                    "应用到全部屏"
                },
                23,
                candidate,
            ),
        ] {
            if show {
                self.draw_button(
                    cv,
                    BoxF::new(bx, by, s(142.0), s(CONTROL_H)),
                    label,
                    if cmd == 30 || cmd == 31 {
                        HitId::CmdAt(cmd)
                    } else {
                        HitId::Cmd(cmd)
                    },
                    if cmd == 23 {
                        BtnKind::Primary
                    } else {
                        BtnKind::Secondary
                    },
                    true,
                    &s,
                );
                bx += s(152.0);
            }
        }
        by + s(CONTROL_H)
    }

    fn paint_scene_pinned(
        &mut self,
        cv: &mut Canvas,
        rx: f32,
        y: f32,
        rw: f32,
        s: impl Fn(f32) -> f32,
    ) {
        let right = rx + rw;
        let sc = &self.snap.scene;
        let random = sc.mode == 3;
        cv.text_single(
            "运行模式",
            rx,
            y + s(22.0),
            rw,
            s(30.0),
            self.fonts.mode,
            TEXT_PRIMARY,
            DT_LEFT,
        );
        let id = HitId::Cmd(if random { 7 } else { 6 });
        let label = if random {
            "换一组随机"
        } else {
            "恢复实时"
        };
        let bw = if random { s(95.0) } else { s(80.0) };
        let fg = if self.hover == Some(id) {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        cv.draw_icon(
            if random { Icon::Shuffle } else { Icon::Refresh },
            right - bw + s(8.0),
            y + s(37.0),
            s(17.0),
            fg,
        );
        cv.text_single(
            label,
            right - bw,
            y + s(20.0),
            bw,
            s(34.0),
            self.fonts.body,
            fg,
            DT_RIGHT,
        );
        self.hits.push(HitItem {
            rect: BoxF::new(right - bw, y + s(20.0), bw, s(34.0)),
            id,
            enabled: true,
            cursor_hand: true,
        });

        let mw = (rw - s(CONTROL_GAP)) * 0.5;
        for (i, mode) in MODES.iter().enumerate() {
            let rect = BoxF::new(
                rx + (i % 2) as f32 * (mw + s(CONTROL_GAP)),
                y + s(67.0 + (i / 2) as f32 * (CONTROL_H + CONTROL_GAP)),
                mw,
                s(CONTROL_H),
            );
            let id = HitId::Cmd(200 + i);
            let on = i == sc.mode as usize;
            self.paint_choice(cv, rect, Some(id), on);
            cv.text_single(
                mode,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                if on {
                    self.fonts.body_semi
                } else {
                    self.fonts.body
                },
                if on { ACCENT } else { TEXT_SECONDARY },
                DT_CENTER,
            );
            self.hits.push(HitItem {
                rect,
                id,
                enabled: true,
                cursor_hand: true,
            });
        }
        let hour = sc
            .hour
            .map(|v| format!("{v:02.0}:00"))
            .unwrap_or_else(|| "自动".into());
        let weather = if sc.kind == 0 {
            "自动"
        } else {
            NAMES[sc.kind.min(14) as usize - 1]
        };
        let mut sx = rx;
        for (key, value, cmd) in [
            ("季节", season_label(sc.season), 15),
            ("天气", weather, 14),
            ("时刻", hour.as_str(), 16),
        ] {
            let id = HitId::CmdAt(cmd);
            let tw = s(if value.is_ascii() {
                43.0
            } else {
                value.chars().count() as f32 * 14.0
            });
            let rect = BoxF::new(sx, y + s(164.0), s(60.0) + tw, s(34.0));
            let fg = if self.hover == Some(id) {
                ACCENT
            } else {
                TEXT_PRIMARY
            };
            cv.text_single(
                key,
                sx,
                rect.y,
                s(32.0),
                rect.h,
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
            cv.text_single(
                value,
                sx + s(35.0),
                rect.y,
                tw + s(4.0),
                rect.h,
                self.fonts.body,
                fg,
                DT_LEFT,
            );
            cv.draw_icon(
                Icon::ChevronDown,
                rect.right() - s(10.0),
                rect.y + rect.h * 0.5,
                s(14.0),
                TEXT_MUTED,
            );
            self.hits.push(HitItem {
                rect,
                id,
                enabled: true,
                cursor_hand: true,
            });
            sx = rect.right() + s(22.0);
        }
        let saved = self.snap.favorites.contains(sc);
        let details = self.pane == ScenePane::Details;
        self.link(
            cv,
            BoxF::new(
                rx,
                y + s(PREVIEW_CARD_H - CARD_PAD - CONTROL_H),
                s(142.0),
                s(CONTROL_H),
            ),
            if details {
                "返回四季精选"
            } else {
                "环境与时间微调"
            },
            HitId::Pane(if details {
                ScenePane::Presets
            } else {
                ScenePane::Details
            }),
            DT_LEFT,
        );
        self.draw_button_icon(
            cv,
            BoxF::new(
                right - s(147.0),
                y + s(PREVIEW_CARD_H - CARD_PAD - CONTROL_H),
                s(147.0),
                s(CONTROL_H),
            ),
            if saved {
                "取消收藏"
            } else {
                "收藏当前场景"
            },
            Some(Icon::Heart),
            HitId::Cmd(if saved { 401 } else { 400 }),
            BtnKind::Secondary,
            true,
            &s,
        );
    }

    fn paint_page_scene(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        mut y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        let title = match self.pane {
            ScenePane::Presets => "四季精选",
            ScenePane::Details => "环境与时间微调",
            ScenePane::Favorites => "我的收藏",
        };
        self.paint_section_title(cv, title, x, y, w);
        let favorites = self.pane == ScenePane::Favorites;
        if !favorites {
            cv.draw_icon(
                Icon::Heart,
                x + w - s(94.0),
                y + s(SECTION_H * 0.5),
                s(17.0),
                ACCENT,
            );
        }
        self.link(
            cv,
            BoxF::new(x + w - s(116.0), y, s(116.0), s(SECTION_H)),
            if favorites {
                "返回四季精选"
            } else {
                "我的收藏"
            },
            HitId::Pane(if favorites {
                ScenePane::Presets
            } else {
                ScenePane::Favorites
            }),
            DT_RIGHT,
        );
        y += s(SECTION_OFFSET);
        match self.pane {
            ScenePane::Presets => self.paint_presets(cv, x, y, w, s),
            ScenePane::Details => self.paint_details(cv, x, y, w, s),
            ScenePane::Favorites => self.paint_favorites(cv, x, y, w, s),
        }
    }

    fn paint_presets(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        let row_gap = 4.0;
        let inset = 12.0;
        let height = 2.0 * inset + 4.0 * COMPACT_H + 3.0 * row_gap;
        let c1 = self.paint_card(cv, x, y, w, s(height), &s);
        let seasons = [
            ("春", 0x2F855A, 0xE6F4EA),
            ("夏", 0x1D6E96, 0xE5F2F8),
            ("秋", 0xB45309, 0xFEF3C7),
            ("冬", 0x475569, 0xE8EEF4),
        ];
        let mut ry = c1.y + s(inset);
        let chip_gap = s(12.0);
        let avail_w = c1.w - s(2.0 * CARD_PAD + 50.0);
        let chip_w = (avail_w - chip_gap * 4.0) / 5.0;
        for (si, (sname, sfg, sbg)) in seasons.iter().enumerate() {
            cv.round_rect(
                c1.x + s(CARD_PAD),
                ry + s(1.0),
                s(30.0),
                s(30.0),
                s(COMPACT_RADIUS),
                Some(*sbg),
                1.0,
                None,
                0.0,
            );
            cv.text_single(
                sname,
                c1.x + s(CARD_PAD),
                ry + s(1.0),
                s(30.0),
                s(30.0),
                self.fonts.body,
                *sfg,
                DT_CENTER,
            );
            for ci in 0..5 {
                let idx = si * 5 + ci;
                let cr = BoxF::new(
                    c1.x + s(CARD_PAD + 50.0) + ci as f32 * (chip_w + chip_gap),
                    ry,
                    chip_w,
                    s(COMPACT_H),
                );
                let active = self.snap.scene.pick as usize == idx + 1;
                let id = HitId::Cmd(210 + idx);
                self.paint_choice(cv, cr, Some(id), active);
                cv.text_single(
                    PICKS[idx],
                    cr.x + s(4.0),
                    cr.y,
                    cr.w - s(8.0),
                    cr.h,
                    if active {
                        self.fonts.body_semi
                    } else {
                        self.fonts.body
                    },
                    if active { ACCENT } else { TEXT_SECONDARY },
                    DT_CENTER,
                );
                self.hits.push(HitItem {
                    rect: cr,
                    id,
                    enabled: true,
                    cursor_hand: true,
                });
            }
            ry += s(COMPACT_H + row_gap);
        }
        c1.bottom()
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
            "月相（晴夜可见）",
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
                "暂无收藏。点击上方「收藏当前场景」即可保存。",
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
                let title = format!(
                    "{} · {}",
                    MODES[fav.mode.min(3) as usize],
                    if fav.pick > 0 {
                        PICKS[fav.pick.min(20) as usize - 1]
                    } else {
                        season_label(fav.season)
                    }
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

    fn paint_page_weather(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        mut y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        // Card 1: City Search
        let c1_h = s(134.0);
        let c1 = self.paint_card(cv, x, y, w, c1_h, &s);
        self.paint_card_title(cv, c1, "搜索并设置城市");
        let bar_y = c1.y + s(SEARCH_Y);
        let focused = unsafe { GetFocus() == GetDlgItem(self.h, 83) };
        cv.round_rect(
            c1.x + s(CARD_PAD),
            bar_y,
            c1.w - s(286.0),
            s(CONTROL_H),
            s(CONTROL_RADIUS),
            Some(BG_CARD),
            1.0,
            Some(if focused { ACCENT } else { BORDER_STRONG }),
            if focused { 1.5 } else { 1.0 },
        );
        cv.draw_icon(
            Icon::Search,
            c1.x + s(32.0),
            bar_y + s(CONTROL_H * 0.5),
            s(14.0),
            TEXT_MUTED,
        );
        self.draw_button(
            cv,
            BoxF::new(c1.right() - s(258.0), bar_y, s(112.0), s(CONTROL_H)),
            "搜索城市",
            HitId::Cmd(20),
            BtnKind::Primary,
            true,
            &s,
        );
        self.draw_button(
            cv,
            BoxF::new(c1.right() - s(136.0), bar_y, s(118.0), s(CONTROL_H)),
            "离线模拟",
            HitId::Cmd(21),
            BtnKind::Secondary,
            true,
            &s,
        );
        let hint = if self.snap.net_status.is_empty() {
            "支持中英文城市名。选定城市后，按当地时间和位置计算日出日落。"
        } else {
            &self.snap.net_status
        };
        cv.text_single(
            hint,
            c1.x + s(CARD_PAD),
            c1.y + s(98.0),
            c1.w - s(2.0 * CARD_PAD),
            s(20.0),
            self.fonts.small,
            if self.snap.net_status.is_empty() {
                TEXT_MUTED
            } else {
                AMBER_FG
            },
            DT_LEFT,
        );
        y += c1_h + s(CARD_GAP);

        // Card 2: Current weather source
        let c2_h = s(154.0);
        let c2 = self.paint_card(cv, x, y, w, c2_h, &s);
        self.paint_card_title(cv, c2, "当前气象来源");
        let (tfg, tbg) = match self.snap.weather_tag.as_str() {
            "实时预报" => (GREEN_FG, GREEN_BG),
            "本地缓存" => (AMBER_FG, AMBER_BG),
            "固定天气" => (ACCENT, BG_ACCENT_SOFT),
            _ => (SLATE_FG, SLATE_BG),
        };
        self.paint_badge(
            cv,
            c2.x + s(138.0),
            c2.y + s(16.0),
            &self.snap.weather_tag,
            tfg,
            tbg,
            None,
            &s,
        );
        if self.snap.city.is_some() {
            self.draw_button_icon(
                cv,
                BoxF::new(
                    c2.right() - s(150.0),
                    c2.y + s(11.0),
                    s(132.0),
                    s(COMPACT_H),
                ),
                "立即刷新天气",
                Some(Icon::Refresh),
                HitId::Cmd(28),
                BtnKind::AccentSoft,
                true,
                &s,
            );
        }

        if let Some(ref city) = self.snap.city {
            cv.text_single(
                &city.name,
                c2.x + s(CARD_PAD),
                c2.y + s(54.0),
                c2.w - s(2.0 * CARD_PAD),
                s(24.0),
                self.fonts.mode,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            cv.text_single(
                &format!(
                    "经纬度：{:.3}°, {:.3}°    时区：{}",
                    city.latitude, city.longitude, city.timezone
                ),
                c2.x + s(CARD_PAD),
                c2.y + s(84.0),
                c2.w - s(2.0 * CARD_PAD),
                s(20.0),
                self.fonts.body,
                TEXT_SECONDARY,
                DT_LEFT,
            );
        } else {
            cv.text_single(
                "未选择城市",
                c2.x + s(CARD_PAD),
                c2.y + s(54.0),
                c2.w - s(2.0 * CARD_PAD),
                s(24.0),
                self.fonts.mode,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            cv.text_single(
                "可离线使用。应用不会自动定位或通过 IP 推断位置。",
                c2.x + s(CARD_PAD),
                c2.y + s(84.0),
                c2.w - s(2.0 * CARD_PAD),
                s(20.0),
                self.fonts.small,
                TEXT_SECONDARY,
                DT_LEFT,
            );
        }
        cv.text_single(
            "真实天气每 30 分钟更新一次。积雪和水珠根据近 72 小时的降雪记录估算。",
            c2.x + s(CARD_PAD),
            c2.y + s(116.0),
            c2.w - s(2.0 * CARD_PAD),
            s(20.0),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        y += c2_h + s(CARD_GAP);

        // Card 3: Privacy & attribution
        let c3_h = s(96.0);
        let c3 = self.paint_card(cv, x, y, w, c3_h, &s);
        self.paint_card_title(cv, c3, "隐私与数据来源");
        cv.text_single(
            "仅在你主动搜索城市或启用真实天气时向 Open-Meteo 发送请求。切换「离线模拟」会立即清除已选城市与天气缓存。",
            c3.x + s(CARD_PAD),
            c3.y + s(44.0),
            c3.w - s(2.0 * CARD_PAD),
            s(20.0),
            self.fonts.small,
            TEXT_SECONDARY,
            DT_LEFT,
        );
        cv.text_single(
            "气象数据来源：© Open-Meteo.com",
            c3.x + s(CARD_PAD),
            c3.y + s(66.0),
            c3.w - s(2.0 * CARD_PAD),
            s(18.0),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        y += c3_h;
        y
    }

    fn paint_page_display(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        mut y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        // Card 1: Connected monitors
        let count = self.snap.screens.len().max(1);
        let row_h = s(56.0);
        let c1_h = s(50.0) + count as f32 * row_h + s(12.0);
        let c1 = self.paint_card(cv, x, y, w, c1_h, &s);
        self.paint_card_title(cv, c1, "已连接显示器");
        let mut my = c1.y + s(46.0);
        for (i, sc) in self.snap.screens.iter().enumerate() {
            let active = i == self.snap.index;
            let row = BoxF::new(
                c1.x + s(CARD_PAD),
                my,
                c1.w - s(2.0 * CARD_PAD),
                row_h - s(8.0),
            );
            let id = HitId::Cmd(100 + i);
            self.paint_choice(cv, row, Some(id), active);
            cv.draw_icon(
                Icon::Monitor,
                row.x + s(24.0),
                row.y + row.h * 0.5,
                s(18.0),
                if active { ACCENT } else { TEXT_SECONDARY },
            );
            cv.text_single(
                &format!("显示器 {}  ·  {}", i + 1, sc.id.trim_start_matches(r"\\.\")),
                row.x + s(44.0),
                row.y + s(6.0),
                s(310.0),
                s(19.0),
                self.fonts.body_semi,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            cv.text_single(
                &format!("分辨率 {} × {}", sc.w, sc.h),
                row.x + s(44.0),
                row.y + s(25.0),
                s(250.0),
                s(16.0),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
            let (fg, bg, dot) = reason_colors(&sc.reason);
            let bw = self.badge_width(&sc.reason, true, &s);
            self.paint_badge(
                cv,
                row.right() - bw - s(10.0),
                row.y + (row.h - s(22.0)) * 0.5,
                &sc.reason,
                fg,
                bg,
                Some(dot),
                &s,
            );
            if active {
                cv.draw_icon(
                    Icon::Check,
                    row.right() - bw - s(26.0),
                    row.y + row.h * 0.5,
                    s(14.0),
                    ACCENT,
                );
            }
            self.hits.push(HitItem {
                rect: row,
                id,
                enabled: true,
                cursor_hand: true,
            });
            my += row_h;
        }
        y += c1_h + s(CARD_GAP);

        // Card 2: Multi-monitor config mode
        let c2_h = s(82.0);
        let c2 = self.paint_card(cv, x, y, w, c2_h, &s);
        self.paint_card_title(cv, c2, "多屏配置模式");
        cv.text_single(
            if self.snap.independent {
                "每台显示器可独立设置场景包、天气、时间和模拟进度。"
            } else {
                "各屏同步场景与时间，遮挡时分别暂停。"
            },
            c2.x + s(CARD_PAD),
            c2.y + s(40.0),
            s(410.0),
            s(20.0),
            self.fonts.small,
            TEXT_SECONDARY,
            DT_LEFT,
        );
        let seg_items = [
            (HitId::Cmd(11), "复制模式", !self.snap.independent),
            (HitId::Cmd(11), "独立配置", self.snap.independent),
        ];
        self.draw_segmented(
            cv,
            BoxF::new(
                c2.right() - s(298.0),
                c2.y + (c2.h - s(CONTROL_H)) * 0.5,
                s(280.0),
                s(CONTROL_H),
            ),
            &seg_items,
            &s,
        );
        y += c2_h + s(CARD_GAP);

        // Card 3: Playback policy (2 radio cards)
        let c3_h = s(134.0);
        let c3 = self.paint_card(cv, x, y, w, c3_h, &s);
        self.paint_card_title(cv, c3, "遮挡与播放策略");
        let pw = (c3.w - s(2.0 * CARD_PAD) - s(12.0)) * 0.5;
        let policies = [
            (
                !self.snap.always,
                "仅桌面前台播放（推荐）",
                "前台应用窗口遮挡该屏时定格，点击桌面恢复播放。",
            ),
            (
                self.snap.always,
                "始终播放",
                "窗口遮挡时继续播放。手动暂停、锁屏、息屏和休眠时仍会暂停。",
            ),
        ];
        for (i, (selected, title, desc)) in policies.iter().enumerate() {
            let pr = BoxF::new(
                c3.x + s(CARD_PAD) + i as f32 * (pw + s(12.0)),
                c3.y + s(46.0),
                pw,
                s(72.0),
            );
            let id = HitId::Cmd(4);
            self.paint_choice(cv, pr, (!*selected).then_some(id), *selected);
            // Radio dot
            let cx = pr.x + s(18.0);
            let cy = pr.y + s(22.0);
            cv.ring(
                cx,
                cy,
                s(6.5),
                s(1.5),
                if *selected { ACCENT } else { BORDER_STRONG },
                1.0,
            );
            if *selected {
                cv.circle(cx, cy, s(3.4), ACCENT, 1.0);
            }
            cv.text_single(
                title,
                pr.x + s(32.0),
                pr.y + s(12.0),
                pr.w - s(44.0),
                s(20.0),
                self.fonts.body_semi,
                if *selected { ACCENT } else { TEXT_PRIMARY },
                DT_LEFT,
            );
            cv.text(
                desc,
                BoxF::new(pr.x + s(32.0), pr.y + s(35.0), pr.w - s(44.0), s(32.0)),
                self.fonts.small,
                TEXT_SECONDARY,
                DT_LEFT | DT_WORDBREAK,
            );
            self.hits.push(HitItem {
                rect: pr,
                id,
                enabled: !*selected,
                cursor_hand: !*selected,
            });
        }
        y += c3_h + s(CARD_GAP);

        // Card 4: Manual Pause toggle row
        let c4_h = s(76.0);
        let c4 = self.paint_card(cv, x, y, w, c4_h, &s);
        self.paint_card_title(cv, c4, "手动暂停播放");
        cv.text_single(
            "所有屏幕保留当前画面。继续播放后，仍被遮挡的屏幕将按上方策略处理。",
            c4.x + s(CARD_PAD),
            c4.y + s(40.0),
            c4.w - s(100.0),
            s(20.0),
            self.fonts.small,
            TEXT_MUTED,
            DT_LEFT,
        );
        let tr = BoxF::new(
            c4.right() - s(CARD_PAD + 44.0),
            c4.y + (c4.h - s(24.0)) * 0.5,
            s(44.0),
            s(24.0),
        );
        let tid = HitId::Cmd(3);
        cv.draw_toggle(tr, self.snap.paused, self.hover == Some(tid));
        self.hits.push(HitItem {
            rect: tr,
            id: tid,
            enabled: true,
            cursor_hand: true,
        });
        y += c4_h;
        y
    }

    fn paint_page_perf(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        mut y: f32,
        w: f32,
        s: impl Fn(f32) -> f32,
    ) -> f32 {
        self.paint_section_title(cv, "渲染与功耗", x, y, w);
        let rh = s(77.0);
        let render = self.paint_card(cv, x, y + s(SECTION_OFFSET), w, 3.0 * rh + s(2.0), &s);
        y = render.bottom() + s(CARD_GAP);
        self.paint_section_title(cv, "常规", x, y, w);
        let general = self.paint_card(cv, x, y + s(SECTION_OFFSET), w, 5.0 * rh + s(2.0), &s);
        let right = x + w - s(CARD_PAD);
        let update_status = self.updater.status.clone();
        let rows = [
            (Icon::Gauge, "帧率上限", "桌面播放时的最高帧率（FPS）"),
            (Icon::Expand, "渲染比例", "降低比例可减轻显卡负载"),
            (
                Icon::Battery,
                "电池供电时限制至 30 FPS",
                "接通电源后恢复原帧率上限",
            ),
            (
                Icon::Scene,
                "联动 Windows 主题色",
                "跟随主屏场景取色，关闭或退出时恢复原色",
            ),
            (Icon::Power, "开机自动启动", "登录 Windows 后在托盘运行"),
            (
                Icon::Info,
                "Atmosphere Desktop",
                concat!("版本 ", env!("CARGO_PKG_VERSION")),
            ),
            (Icon::Info, "软件更新", update_status.as_str()),
            (
                Icon::Info,
                "自动检查新版本",
                "启动后及每天检查一次，仅检查正式版",
            ),
        ];
        for (i, &(icon, title, desc)) in rows.iter().enumerate() {
            let ry = if i < 3 {
                render.y + i as f32 * rh
            } else {
                general.y + (i - 3) as f32 * rh
            };
            if i != 0 && i != 3 {
                cv.fill_rect(x + s(CARD_PAD), ry, w - s(2.0 * CARD_PAD), 1.0, BORDER, 1.0);
            }
            cv.round_rect(
                x + s(CARD_PAD),
                ry + (rh - s(42.0)) * 0.5,
                s(42.0),
                s(42.0),
                s(12.0),
                Some(BG_SUBTLE),
                1.0,
                None,
                0.0,
            );
            cv.draw_icon(icon, x + s(CARD_PAD + 21.0), ry + rh * 0.5, s(22.0), ACCENT);
            cv.text_single(
                title,
                x + s(CARD_PAD + 58.0),
                ry + s(14.0),
                w - s(410.0),
                s(24.0),
                self.fonts.heading,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            cv.text_single(
                desc,
                x + s(CARD_PAD + 58.0),
                ry + s(43.0),
                w - s(410.0),
                s(20.0),
                self.fonts.small,
                TEXT_MUTED,
                DT_LEFT,
            );
        }
        let fps = [
            (HitId::Cmd(340), "15", self.snap.fps == 15),
            (HitId::Cmd(341), "30", self.snap.fps == 30),
            (HitId::Cmd(342), "60", self.snap.fps == 60),
            (HitId::Cmd(343), "90", self.snap.fps == 90),
            (HitId::Cmd(344), "120", self.snap.fps == 120),
        ];
        let scale = [
            (HitId::Cmd(345), "50%", self.snap.scale == 50),
            (HitId::Cmd(346), "75%", self.snap.scale == 75),
            (HitId::Cmd(347), "100%", self.snap.scale == 100),
        ];
        let inset = (rh - s(CONTROL_H)) * 0.5;
        self.draw_segmented(
            cv,
            BoxF::new(right - s(269.0), render.y + inset, s(269.0), s(CONTROL_H)),
            &fps,
            &s,
        );
        self.draw_segmented(
            cv,
            BoxF::new(
                right - s(202.0),
                render.y + rh + inset,
                s(202.0),
                s(CONTROL_H),
            ),
            &scale,
            &s,
        );
        for (ry, on, id) in [
            (
                render.y + 2.0 * rh,
                !self.snap.battery_full,
                HitId::Cmd(348),
            ),
            (general.y, self.snap.sync_accent, HitId::Cmd(350)),
            (general.y + rh, self.snap.autorun, HitId::Cmd(349)),
            (
                general.y + 4.0 * rh,
                !self.snap.disable_update_check,
                HitId::Cmd(35),
            ),
        ] {
            let rect = BoxF::new(right - s(44.0), ry + (rh - s(24.0)) * 0.5, s(44.0), s(24.0));
            cv.draw_toggle(rect, on, self.hover == Some(id));
            self.hits.push(HitItem {
                rect,
                id,
                enabled: true,
                cursor_hand: true,
            });
        }
        self.link(
            cv,
            BoxF::new(
                right - s(116.0),
                general.y + 2.0 * rh + inset,
                s(116.0),
                s(CONTROL_H),
            ),
            "许可与署名",
            HitId::Cmd(29),
            DT_RIGHT,
        );
        let label = self.updater.button().to_string();
        let enabled = !self.updater.busy();
        let available = self.updater.has_update();
        self.draw_button(
            cv,
            BoxF::new(
                right - s(162.0),
                general.y + 3.0 * rh + inset,
                s(162.0),
                s(CONTROL_H),
            ),
            &label,
            HitId::Cmd(33),
            if available {
                BtnKind::Primary
            } else {
                BtnKind::Secondary
            },
            enabled,
            &s,
        );
        if !self.updater.detail.is_empty() {
            self.link(
                cv,
                BoxF::new(
                    right - s(262.0),
                    general.y + 3.0 * rh + inset,
                    s(90.0),
                    s(CONTROL_H),
                ),
                "详情",
                HitId::Cmd(34),
                DT_RIGHT,
            );
        }
        general.bottom()
    }

    unsafe fn change_scene(
        &mut self,
        a: usize,
        cfg: &mut Config,
        list: &mut [Screen],
    ) -> Result<(), String> {
        let id = &list[self.index].mon.id;
        let mut next = cfg.clone();
        let mut install = None;
        let mut remove = None;
        match a {
            11 => {
                let sc = cfg.scene(id);
                if cfg.independent {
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
            23 => {
                let data = self.candidate.as_deref().ok_or("请先预览")?;
                let m = pack::parse(data)?.0;
                validate_import(&m)?;
                let key = pack::builtin(&m.id).map_or_else(|| m.id.clone(), |b| b.id.to_owned());
                next.edit(id).package = pack::selection_id(&key).to_owned();
                install = Some((key, data));
            }
            24 => next.edit(id).package.clear(),
            30 | 31 => {
                let items = if a == 30 { available()? } else { removable()? };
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
                if a == 30 {
                    next.edit(id).package = key.clone();
                } else {
                    let builtin = pack::builtin(key);
                    let question = if let Some(b) = builtin {
                        format!(
                            "移除「{}」的本地更新？\n使用它的显示器和收藏仍使用同名内置场景 v{}，不会移除内置资源。",
                            b.name, b.version
                        )
                    } else {
                        format!(
                            "移除本地场景包「{}」？\n使用它的显示器和收藏将改用内置山林，保留模拟参数。只删除本机安装目录中的副本。",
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
            }
            402.. => {
                let Some(sc) = cfg.favorites.get(a - 402) else {
                    return Ok(());
                };
                *next.edit(id) = sc.clone();
            }
            _ => unreachable!(),
        }

        // Prepare every affected GPU before changing any file or live screen.
        let mut prepared = Vec::new();
        for (i, screen) in list.iter().enumerate() {
            let key = &next.scene(&screen.mon.id).package;
            let scene = if let Some((install_id, data)) = &install
                && pack::same_scene(key, install_id)
            {
                prepare_scene(&screen.gpu, data)?
            } else if let Some(remove_id) = &remove
                && pack::same_scene(key, remove_id)
                && let Some(b) = pack::builtin(remove_id)
            {
                prepare_scene(&screen.gpu, b.bytes)?
            } else if key != &cfg.scene(&screen.mon.id).package {
                screen.prepare(key)?
            } else {
                continue;
            };
            prepared.push((i, scene));
        }
        next.store()?;
        let result = if let Some((key, data)) = install {
            save(&format!("scene-{key}.atmos"), data)
        } else if let Some(key) = remove {
            std::fs::remove_file(path(&format!("scene-{key}.atmos")))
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
        self.candidate = None;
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
        let sc = cfg.scene(&id).clone();
        let timing = (sc.day, sc.mode);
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
            _ => a,
        };
        if matches!(a, 11 | 23 | 24 | 30 | 31 | 402..) {
            self.change_scene(a, cfg, list)?;
            return Ok(false);
        }
        if matches!(a, 240..=308) && sc.mode == 3 {
            cfg.edit(&id).mode = 0;
        }
        match a {
            0 => return Ok(false),
            1 => {
                set_text(h, 85, &sc.date.map(|d| d.to_string()).unwrap_or_default());
                if IsWindowVisible(h) == 0 {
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
                self.candidate = None;
                return Ok(false);
            }
            9 => {
                KillTimer(h, RESTORE_TIMER);
                ShowWindow(h, SW_MINIMIZE);
                return Ok(false);
            }
            3 => *paused = !*paused,
            4 => cfg.always = !cfg.always,
            5 => PostQuitMessage(0),
            6 | 7 | 200..=203 => {
                let mode = match a {
                    6 => 0,
                    7 => 3,
                    _ => (a - 200) as u8,
                };
                let s = cfg.edit(&id);
                if mode == 2 {
                    s.mode = 2;
                    s.hour.get_or_insert(12.);
                } else {
                    *s = Scene {
                        mode,
                        package: sc.package,
                        ..Scene::default()
                    }
                }
            }
            20 => {
                let q = text(h, 83);
                if q.trim().is_empty() {
                    return Err("请输入城市名".into());
                }
                self.net.request(None, q);
            }
            21 => {
                cfg.city = None;
                cfg.cache = None;
                self.net = Network::new();
            }
            22 => self.import(&list[self.index])?,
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
            32 => {
                self.candidate = None;
                self.refresh(&list[self.index]);
                return Ok(false);
            }
            26 => {
                let v = text(h, 85);
                cfg.edit(&id).date = if v.trim().is_empty() {
                    None
                } else {
                    Some(
                        v.trim()
                            .parse()
                            .map_err(|_| "日期格式应为 YYYY-MM-DD，清空恢复自动")?,
                    )
                };
            }
            27 | 349 => {
                autorun(true);
            }
            28 => {
                if cfg.city.is_some() {
                    self.net.request(cfg.city.clone(), String::new());
                    self.net.next = chrono::Utc::now().timestamp() + 1800;
                }
                return Ok(false);
            }
            29 => {
                MessageBoxW(
                    h,
                    w(&format!(
                        "Atmosphere Desktop {}\r\n\r\n本地数据目录：%LOCALAPPDATA%\\Atmosphere\r\n气象与城市检索：© Open-Meteo.com\r\n运行环境：Rust · Win32 · Direct3D 11\r\n\r\n完整第三方依赖许可可通过命令行查看：\r\nAtmosphere.exe --licenses",
                        env!("CARGO_PKG_VERSION")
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
            210..=229 => {
                *cfg.edit(&id) = Scene {
                    package: sc.package,
                    ..Scene::preset(a - 210)
                }
            }
            240..=254 => {
                let s = cfg.edit(&id);
                s.kind = (a - 240) as _;
                s.pick = 0;
                if a == 240 && s.mode == 2 {
                    s.mode = 0;
                }
            }
            260..=264 => {
                let s = cfg.edit(&id);
                s.season = (a - 260) as _;
                if s.mode == 1 {
                    s.mode = 0;
                }
            }
            270..=294 => {
                let s = cfg.edit(&id);
                if a == 270 && s.mode == 2 {
                    s.mode = 0;
                }
                s.hour = (a > 270).then(|| (a - 271) as _);
                s.day = 0;
            }
            300..=308 => cfg.edit(&id).phase = (a > 300).then(|| (a - 301) as f32 / 8.),
            320..=324 => {
                cfg.edit(&id).day = if sc.mode == 3 {
                    [0, 30, 60, 300, 900][a - 320]
                } else {
                    [0, 60, 300, 900, 3600][a - 320]
                }
            }
            340..=344 => cfg.fps = [15, 30, 60, 90, 120][a - 340],
            345..=347 => {
                cfg.scale = [50, 75, 100][a - 345];
                PostMessageW(h, ACTION, 99, 0);
            }
            348 => cfg.battery_full = !cfg.battery_full,
            350 => cfg.disable_accent_sync = !cfg.disable_accent_sync,
            400 => {
                if !cfg.favorites.contains(&sc) {
                    cfg.favorites.push(sc)
                }
            }
            401 => cfg.favorites.retain(|s| s != &sc),
            _ => {}
        }
        if matches!(a, 7 | 203) {
            self.sim = Simulation::default();
        } else if timing != (cfg.scene(&id).day, cfg.scene(&id).mode) {
            self.sim.elapsed = 0.;
        }
        Ok(true)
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
