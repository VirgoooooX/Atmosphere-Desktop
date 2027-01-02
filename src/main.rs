#![allow(unsafe_op_in_unsafe_fn)]
#![windows_subsystem = "windows"]
mod accent;
mod catalog;
mod depth;
mod desktop;
#[cfg(test)]
mod distribution_qa;
mod freeze;
mod icon_snow;
mod migration;
mod model;
mod moon;
mod particles;
mod scene_loader;
mod scene_runtime;
mod ui;
mod ui_draw;
mod update;
mod wallpaper;
mod weather;
mod webview;
use model::*;
use weather::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
mod gpu;
mod pack;
use desktop::*;
use std::{
    ptr::{null, null_mut},
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::*, Power::*, RemoteDesktop::*, Threading::*},
    UI::{Accessibility::*, HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
// Allow a full 15 FPS frame plus scheduling jitter, but never replay a long stall.
const MAX_STEP: f32 = 0.1;

fn frame_step(now: Instant, last: Option<Instant>) -> f32 {
    last.map_or(0., |p| {
        now.saturating_duration_since(p).as_secs_f32().min(MAX_STEP)
    })
}

#[test]
fn low_fps_clock() {
    let start = Instant::now();
    assert_eq!(frame_step(start, None), 0.);
    assert_eq!(
        frame_step(start + Duration::from_secs(60), Some(start)),
        MAX_STEP
    );
    for fps in [15, 30, 60, 90, 120] {
        let frame = |n| start + Duration::from_secs_f64(n as f64 / fps as f64);
        let elapsed: f64 = (1..=fps * 60)
            .map(|i| frame_step(frame(i), Some(frame(i - 1))) as f64)
            .sum();
        assert!((elapsed - 60.).abs() < 0.001);
    }
}

const TRAY: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
const WEB_MSG: u32 = WM_APP + 3;
const RESTORE_TIMER: usize = 1;
static FLAGS: AtomicU32 = AtomicU32::new(0);
static DIRTY: AtomicU32 = AtomicU32::new(1);
static TASKBAR: AtomicU32 = AtomicU32::new(0);
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn alert(s: &str) {
    MessageBoxW(
        null_mut(),
        w(s).as_ptr(),
        w("Atmosphere").as_ptr(),
        MB_ICONWARNING,
    );
}
fn flag(bit: u32, on: bool) {
    if on {
        FLAGS.fetch_or(bit, Relaxed);
    } else {
        if FLAGS.fetch_and(!bit, Relaxed) & bit != 0 {
            wallpaper::changed();
        }
    }
    DIRTY.store(1, Relaxed);
}
unsafe fn panel_ptr(h: HWND) -> Option<&'static mut ui::Panel> {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut ui::Panel;
    if p.is_null() { None } else { Some(&mut *p) }
}
struct UserDataGuard(HWND);
impl Drop for UserDataGuard {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
        }
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    unsafe {
        match msg {
            WM_TIMER if a == RESTORE_TIMER => {
                KillTimer(h, RESTORE_TIMER);
                if IsWindowVisible(h) != 0 && IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                    SetForegroundWindow(h);
                }
            }
            WM_NCCALCSIZE if a != 0 => {
                let params = &mut *(b as *mut NCCALCSIZE_PARAMS);
                if IsZoomed(h) != 0 {
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as _,
                        ..Default::default()
                    };
                    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    if GetMonitorInfoW(mon, &mut info) != 0 {
                        params.rgrc[0] = info.rcWork;
                    }
                }
                return 0;
            }
            WM_GETMINMAXINFO => {
                let mmi = &mut *(b as *mut MINMAXINFO);
                let dpi =
                    panel_ptr(h).map_or_else(|| GetDpiForWindow(h).max(96) as i32, |p| p.dpi());
                mmi.ptMinTrackSize.x = (920.0 * dpi as f32 / 96.0).round() as i32;
                mmi.ptMinTrackSize.y = (600.0 * dpi as f32 / 96.0).round() as i32;
                return 0;
            }
            WM_ENTERSIZEMOVE => {
                if let Some(p) = panel_ptr(h) {
                    p.begin_size_move();
                }
            }
            WM_EXITSIZEMOVE => {
                if let Some(p) = panel_ptr(h) {
                    p.end_size_move();
                }
                PostMessageW(h, ACTION, 50, 0);
            }
            WM_SIZE => {
                if let Some(p) = panel_ptr(h) {
                    let w = (b & 0xFFFF) as i16 as i32;
                    let h_px = ((b >> 16) & 0xFFFF) as i16 as i32;
                    if a != SIZE_MINIMIZED as usize {
                        p.on_resize(w, h_px);
                    }
                }
            }
            WM_ERASEBKGND => {
                if panel_ptr(h).is_some() {
                    return 1;
                }
                return DefWindowProcW(h, msg, a, b);
            }
            WM_PAINT => {
                if panel_ptr(h).is_some() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(h, &mut ps);
                    if !hdc.is_null() {
                        // Match Windows 11 Mica Light (#F3F3F3) before WebView2 attaches.
                        let brush = CreateSolidBrush(0x00F3F3F3);
                        FillRect(hdc, &ps.rcPaint, brush);
                        DeleteObject(brush as _);
                    }
                    EndPaint(h, &ps);
                    return 0;
                }
                return DefWindowProcW(h, msg, a, b);
            }
            WM_SETTINGCHANGE => wallpaper::changed(),
            WM_DPICHANGED => {
                wallpaper::changed();
                if let Some(p) = panel_ptr(h) {
                    let new_dpi = (a & 0xFFFF) as i32;
                    p.handle_dpi_changed(new_dpi, b as *const RECT);
                }
            }
            WM_CLOSE => {
                PostMessageW(h, ACTION, 8, 0);
            }
            WM_DISPLAYCHANGE => {
                PostMessageW(h, ACTION, 99, 0);
            }
            WM_WTSSESSION_CHANGE => match a {
                7 => flag(1, true),
                8 => flag(1, false),
                _ => {}
            },
            WM_POWERBROADCAST => {
                match a {
                    4 => flag(2, true),
                    7 | 18 => flag(2, false),
                    0x8013 if b != 0 => flag(4, *((b as *const u8).add(20)) == 0),
                    _ => {}
                }
                return 1;
            }
            TRAY => match b as u32 {
                WM_LBUTTONUP => {
                    PostMessageW(h, ACTION, 1, 0);
                }
                WM_RBUTTONUP => {
                    PostMessageW(h, ACTION, 2, 0);
                }
                _ => {}
            },
            WM_COMMAND if a >> 16 == 0 => {
                PostMessageW(h, ACTION, a & 65535, 0);
            }
            _ if msg == TASKBAR.load(Relaxed) && msg != 0 => {
                PostMessageW(h, ACTION, 99, 0);
            }
            _ => return DefWindowProcW(h, msg, a, b),
        }
        0
    }
}
unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    id: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if id == 0 {
        DIRTY.store(1, Relaxed)
    }
}
const APP_ICON: *const u16 = 101 as *const u16; // app.rc

unsafe fn load_app_icon(size: i32) -> HICON {
    LoadImageW(
        GetModuleHandleW(null()),
        APP_ICON,
        IMAGE_ICON,
        size,
        size,
        LR_DEFAULTCOLOR,
    )
}

unsafe fn tray(h: HWND, op: u32) -> bool {
    let icon = if op == NIM_ADD {
        load_app_icon(GetSystemMetrics(SM_CXSMICON))
    } else {
        null_mut()
    };
    let mut n = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: if icon.is_null() {
            GetClassLongPtrW(h, GCLP_HICON) as _
        } else {
            icon
        },
        ..Default::default()
    };
    let tip = w("Atmosphere");
    n.szTip[..tip.len()].copy_from_slice(&tip);
    let ok = Shell_NotifyIconW(op, &n) != 0;
    if !icon.is_null() {
        DestroyIcon(icon);
    }
    ok
}

fn format_tray_tip(names: &[&str], active: usize, independent: bool) -> String {
    let cur = names
        .get(active)
        .or_else(|| names.first())
        .copied()
        .unwrap_or("")
        .trim();
    if cur.is_empty() {
        return "Atmosphere".into();
    }
    if independent
        && names.len() > 1
        && names
            .iter()
            .any(|&n| !n.trim().is_empty() && n.trim() != cur)
    {
        format!("Atmosphere · {cur} 等 {} 屏", names.len())
    } else {
        format!("Atmosphere · {cur}")
    }
}

unsafe fn set_tray_tip(h: HWND, text: &str) {
    let mut n = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_TIP,
        ..Default::default()
    };
    let mut units: Vec<u16> = text.encode_utf16().take(n.szTip.len() - 1).collect();
    units.push(0);
    n.szTip[..units.len()].copy_from_slice(&units);
    Shell_NotifyIconW(NIM_MODIFY, &n);
}
unsafe fn update_notice(h: HWND, tag: &str) {
    let mut n = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    let title = w("Atmosphere · 发现新版本");
    let info = w(&format!("{tag} 已发布。打开设置或托盘菜单即可一键更新。"));
    if title.len() <= n.szInfoTitle.len() && info.len() <= n.szInfo.len() {
        n.szInfoTitle[..title.len()].copy_from_slice(&title);
        n.szInfo[..info.len()].copy_from_slice(&info);
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}
pub(crate) const GRACE_PAUSED: u64 = 5;
pub(crate) const GRACE_SUSPENDED: u64 = 10;
pub(crate) const GRACE_OCCLUDED: u64 = 15;
const GRACE_STATIC_CONTENT: u64 = 5;

#[derive(Default, Clone)]
struct StaticState {
    since: Option<Instant>,
    last_params: Option<[f32; 32]>,
    snapshot: [f32; 32],
    asleep: bool,
    last_check: Option<Instant>,
}

fn params_changed(a: &[f32; 32], b: &[f32; 32], eps: f32) -> bool {
    for i in 0..32 {
        // Render time and the debug frame counter are not scene inputs.
        if matches!(i, 2 | 22) {
            continue;
        }
        if (a[i] - b[i]).abs() > eps {
            return true;
        }
    }
    false
}

impl StaticState {
    fn clear_day(scene: &Scene, sim: &Simulation) -> bool {
        let p = &sim.params;
        matches!(scene.mode, 0 | 2)
            && scene.day == 0
            && sim.is_settled()
            && p[12] == 0. // clear weather
            && p[8] <= 0.001 // no stars or moon
            && p[28] <= 0.01 // no moving clouds
            && p[23] <= 0.08 // no rainbow
            && p[15] == 0. // no residual drops
            && p[30] == 0. && p[31] == 0. // no fireflies, leaves or petals
            && (p[11] == 0. || (scene.pick != 0 && !scene.weather_override)
                || (scene.mode == 0 && scene.kind == 0)) // simulated snow may still be melting
    }

    fn ready(&mut self, now: Instant, scene: &Scene, sim: &Simulation, idle: bool) -> bool {
        let previous = self.last_params.replace(sim.params);
        if !idle
            || !Self::clear_day(scene, sim)
            || previous.is_none_or(|p| params_changed(&p, &sim.params, 1e-4))
        {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        now >= since + Duration::from_secs(GRACE_STATIC_CONTENT)
    }

    #[cfg(test)]
    fn unchanged(
        &self,
        scene: &Scene,
        sim: &Simulation,
        cfg: &Config,
        location: Option<&City>,
    ) -> bool {
        self.unchanged_rules(scene, sim, cfg, location, Default::default())
    }
    fn unchanged_rules(
        &self,
        scene: &Scene,
        sim: &Simulation,
        cfg: &Config,
        location: Option<&City>,
        rules: model::SeasonRules,
    ) -> bool {
        // A zero step leaves interpolated sunlight and weather at their old values.
        // Probe the current target on a copy, without advancing the sleeping clock.
        let mut probe = sim.clone();
        probe.tick_for_rules(scene, cfg, location, 1., rules);
        Self::clear_day(scene, &probe) && !params_changed(&probe.params, &self.snapshot, 0.002)
    }
}

#[test]
fn idle_clear_day_wakes_for_light_and_weather_only() {
    let cfg = Config::default();
    let clear = Scene::preset(5);
    let mut sim = Simulation::default();
    sim.tick(&clear, &cfg, 0.);
    let mut state = StaticState::default();
    let now = Instant::now();
    assert!(!state.ready(now, &clear, &sim, true));
    assert!(!state.ready(now, &clear, &sim, true));
    assert!(!state.ready(now + Duration::from_secs(4), &clear, &sim, true));
    assert!(state.ready(now + Duration::from_secs(5), &clear, &sim, true));
    state.snapshot = sim.params;
    state.snapshot[2] = 90.;
    state.snapshot[22] = -1.;
    assert!(state.unchanged(&clear, &sim, &cfg, None));
    assert!(!state.unchanged(&Scene::preset(6), &sim, &cfg, None));
    let morning = Scene {
        hour: Some(7.),
        absolute_hour: true,
        ..clear.clone()
    };
    assert!(!state.unchanged(&morning, &sim, &cfg, None));
    for i in [2, 3, 4, 6, 7, 8, 9, 12, 13, 14, 16, 17, 19] {
        let scene = Scene::preset(i);
        let mut sim = Simulation::default();
        sim.tick(&scene, &cfg, 0.);
        assert!(!StaticState::clear_day(&scene, &sim), "preset {}", i + 1);
    }
}

struct Screen {
    h: HWND,
    mon: Monitor,
    gpu: gpu::Renderer,
    thumbs: ui::Thumbnails,
    wallpaper: wallpaper::State,
    layers_changed: bool,
    frames: u64,
    t: f64,
    last: Option<(Instant, Instant)>, // simulation time and scheduled frame time
    quiet_since: Option<Instant>,
    restore_retry: Option<Instant>,
    reason: String,
    sim: Simulation,
}
impl Screen {
    unsafe fn prepare(&self, id: &str) -> Result<ui::PreparedScene, String> {
        let bytes = package(id)?;
        ui::prepare_scene(&self.gpu, bytes.as_ref())
    }

    unsafe fn prepare_for_cfg(
        &self,
        id: &str,
        scene: &Scene,
        cfg: &Config,
    ) -> Result<ui::PreparedScene, String> {
        let bytes = package(id)?;
        let real = id;
        let backing_data = match &bytes {
            std::borrow::Cow::Borrowed(static_bytes) => pack::BackingData::Static(static_bytes),
            std::borrow::Cow::Owned(owned) => {
                if let Some(path) = find_scene_file(real)
                    && let Ok(meta) = std::fs::metadata(&path)
                {
                    pack::BackingData::File {
                        path,
                        len: meta.len(),
                        modified: meta.modified().ok(),
                    }
                } else {
                    pack::BackingData::Owned(std::sync::Arc::from(owned.as_slice()))
                }
            }
        };
        let manifest = pack::parse(bytes.as_ref())?.0;
        let meta = gpu::SceneMeta::new(bytes.as_ref(), &manifest, false);
        let frozen =
            scene_runtime::desired_frozen(scene, cfg, &meta, chrono::Utc::now().timestamp());
        ui::prepare_scene_for_cfg(&self.gpu, bytes.as_ref(), backing_data, scene, cfg, frozen)
    }

    fn apply(&mut self, scene: ui::PreparedScene) {
        self.wallpaper.fallback = false;
        (self.gpu.layers, self.thumbs) = scene;
        self.gpu.reset_weather_for_scene();
        self.layers_changed = true;
        self.quiet_since = None;
        self.restore_retry = None;
    }
    // Shared production deadline for all pause reasons. No frame or simulation
    // state is touched by reclaim; preview/load ownership can delay it.
    unsafe fn update_residency(
        &mut self,
        now: Instant,
        frozen: bool,
        paused: bool,
        system_suspended: bool,
        can_park: bool,
    ) -> Option<Instant> {
        if !frozen {
            self.quiet_since = None;
            return None;
        }
        let since = *self.quiet_since.get_or_insert(now);
        let grace = if paused {
            GRACE_PAUSED
        } else if system_suspended {
            GRACE_SUSPENDED
        } else {
            GRACE_OCCLUDED
        };
        let deadline = since + Duration::from_secs(grace);
        if self.gpu.scene_resident() && can_park {
            if now >= deadline {
                self.gpu.park_scene();
            } else {
                return Some(deadline);
            }
        }
        None
    }
    fn restore(&mut self, scene: ui::PreparedScene) {
        if self.gpu.layers.source_key == scene.0.source_key && scene.0.source_key.0 > 0 {
            (self.gpu.layers, self.thumbs) = scene;
            self.restore_retry = None;
            self.quiet_since = None;
        } else {
            self.apply(scene);
        }
        self.last = None;
    }
}

// Reuse exactly the v0.5.1 latest-wins worker, with no independent decoder pool.
struct WakeLoad {
    index: usize,
    monitor: String,
    device: usize,
    id: String,
    frozen_water: bool,
    session: scene_loader::Session,
    source: Option<scene_loader::Source>,
    builder: Option<gpu::SceneUpload>,
}
impl WakeLoad {
    fn new(
        index: usize,
        screen: &Screen,
        frozen_water: bool,
        cfg: &Config,
        panel: &ui::Panel,
    ) -> Self {
        let scene = cfg.scene(&screen.mon.id);
        Self {
            index,
            monitor: screen.mon.id.clone(),
            device: screen.gpu.device_key(),
            session: panel.start_restore_for(
                scene.package.clone(),
                frozen_water,
                scene.clone(),
                cfg.clone(),
            ),
            id: scene.package.clone(),
            frozen_water,
            source: None,
            builder: None,
        }
    }
    fn valid(&self, screen: &Screen, id: &str, desired: bool) -> bool {
        self.monitor == screen.mon.id
            && self.device == screen.gpu.device_key()
            && self.id == id
            && self.frozen_water == desired
            && (!screen.gpu.scene_resident() || screen.gpu.layers.frozen_water != desired)
    }
    unsafe fn poll(&mut self, list: &[Screen]) -> Result<Option<ui::PreparedScene>, String> {
        use scene_loader::Event;
        let screen = &list[self.index];
        match self.session.poll() {
            Ok(Event::Begin {
                format,
                exposure,
                name,
                source,
                backing,
            }) => {
                let mut b = gpu::SceneUpload::new(format, exposure, name);
                b.bind_meta(
                    source
                        .meta()
                        .ok_or("restore missing validated scene identity")?,
                );
                b.bind_backing(backing);
                // A peer may still be playing this exact revision. Dropping the
                // session cancels further decoding and leaves its clock untouched.
                if let Some(peer) = list.iter().find(|other| {
                    other.gpu.device_key() == self.device
                        && other.gpu.scene_resident()
                        && other.gpu.layers.source_key == b.source_key
                }) && source.current()
                {
                    return Ok(Some((peer.gpu.layers.clone(), peer.thumbs.clone())));
                }
                self.builder = Some(b);
                self.source = Some(source);
            }
            Ok(Event::Layer {
                index,
                w,
                h,
                pixels,
            }) => self
                .builder
                .as_mut()
                .ok_or("restore missing header")?
                .layer(&screen.gpu, index, w, h, &pixels)?,
            Ok(Event::Done { depth, thumbs }) => {
                if !self
                    .source
                    .take()
                    .ok_or("restore missing source")?
                    .current()
                {
                    return Err("scene changed during restore".into());
                }
                let layers = self
                    .builder
                    .take()
                    .ok_or("restore missing layers")?
                    .finish(&screen.gpu, depth)?;
                screen.gpu.trim();
                return Ok(Some((layers, thumbs.into())));
            }
            Ok(Event::Failed(e)) => return Err(e),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err("scene restore interrupted".into());
            }
        }
        Ok(None)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
unsafe fn wake_device(list: &mut [Screen], i: usize) -> Result<(), String> {
    let (before, rest) = list.split_at_mut(i);
    let (s, after) = rest.split_first_mut().unwrap();
    let peer = before
        .iter()
        .chain(after.iter())
        .find(|s| s.gpu.device_key() != 0);
    s.gpu
        .wake(s.h, peer.map(|s| &s.gpu))
        .map_err(|e| e.to_string())
}

unsafe fn screens(cfg: &mut Config, rebuilding: bool) -> Result<Vec<Screen>, String> {
    let (parent, def) = host()?;
    let mut out: Vec<Screen> = Vec::new();
    let mut fallback = Vec::new();
    for mon in monitors() {
        let r = mon.rect;
        let h = mount(parent, def, r)?;
        let mut gpu = gpu::Renderer::for_screen(
            h,
            (r.right - r.left) as u32,
            (r.bottom - r.top) as u32,
            out.first().map(|s| &s.gpu),
        )
        .map_err(|e| {
            DestroyWindow(h);
            e.to_string()
        })?;
        gpu.weather_scale = cfg.scale;
        // Web particle sizes and velocities are in CSS pixels, independent of render scale.
        let scale = 96. / GetDpiForWindow(h).max(96) as f32;
        gpu.viewport = [
            (r.right - r.left) as f32 * scale,
            (r.bottom - r.top) as f32 * scale,
        ];
        let mut s = Screen {
            h,
            mon,
            gpu,
            thumbs: Rc::default(),
            wallpaper: Default::default(),
            layers_changed: true,
            frames: 0,
            t: 0.,
            last: None,
            quiet_since: None,
            restore_retry: None,
            reason: String::new(),
            sim: Simulation::default(),
        };
        let id = &cfg.scene(&s.mon.id).package;
        if id == pack::SYSTEM || cfg.mountain_pending && id == "mountain" {
            s.wallpaper.fallback = id != pack::SYSTEM;
            s.gpu.layers.name = "跟随系统壁纸".into();
            ShowWindow(h, SW_HIDE);
            out.push(s);
            continue;
        }
        if rebuilding {
            // The ordinary wake worker will upload the first frame without blocking input.
            s.gpu.layers.name = id.clone();
            out.push(s);
            continue;
        }
        if let Some(other) = out.iter().find(|other| {
            other.gpu.device_key() == s.gpu.device_key()
                && pack::same_scene(&cfg.scene(&other.mon.id).package, id)
                && scene_runtime::desired_frozen(
                    cfg.scene(&s.mon.id),
                    cfg,
                    &other.gpu.layers.meta(),
                    chrono::Utc::now().timestamp(),
                ) == other.gpu.layers.frozen_water
                && !fallback.contains(&other.mon.id)
        }) {
            s.apply((other.gpu.layers.clone(), other.thumbs.clone()));
            out.push(s);
            continue;
        }
        let scene = match s.prepare_for_cfg(id, cfg.scene(&s.mon.id), cfg) {
            Ok(scene) => scene,
            Err(e) => {
                eprintln!("{} 场景加载失败：{e}", s.mon.id);
                fallback.push(s.mon.id.clone());
                s.wallpaper.fallback = true;
                ShowWindow(h, SW_HIDE);
                out.push(s);
                continue;
            }
        };
        s.apply(scene);
        eprintln!(
            "{} mounted parent={parent:?} layer={h:?} above={:?} below={:?}",
            s.mon.id,
            GetWindow(h, GW_HWNDPREV),
            GetWindow(h, GW_HWNDNEXT)
        );
        out.push(s);
    }
    if out.is_empty() {
        return Err("未检测到显示器".into());
    }
    Ok(out)
}
fn playback_reason(
    rect: RECT,
    blocker: Option<RECT>,
    always: bool,
    paused: bool,
    state: u32,
) -> &'static str {
    if paused {
        "手动暂停"
    } else if state & 1 != 0 {
        "锁屏"
    } else if state & 6 != 0 {
        "息屏或休眠"
    } else if !always && blocker.is_some_and(|r| intersects(rect, r)) {
        "窗口遮挡"
    } else {
        "播放中"
    }
}

#[test]
fn two_screen_playback() {
    let rect = |left, right| RECT {
        left,
        right,
        top: 0,
        bottom: 1080,
    };
    let monitors = [rect(-1920, 0), rect(0, 1920)];
    let reasons = |window| monitors.map(|r| playback_reason(r, window, false, false, 0));
    assert_eq!(reasons(Some(rect(-50, 0))), ["窗口遮挡", "播放中"]);
    assert_eq!(reasons(Some(rect(-1, 1))), ["窗口遮挡", "窗口遮挡"]);
    assert_eq!(reasons(Some(rect(0, 50))), ["播放中", "窗口遮挡"]);
    assert_eq!(reasons(None), ["播放中", "播放中"]);
    for state in [0, 1, 2, 4] {
        let window = Some(rect(-50, 50));
        assert_eq!(
            playback_reason(monitors[0], window, true, true, state),
            "手动暂停"
        );
        assert_eq!(
            playback_reason(monitors[0], window, true, false, state) == "播放中",
            state == 0
        );
    }
}

unsafe fn run(
    h: HWND,
    probe: bool,
    diagnostic: bool,
    check_updates: bool,
    mut restarting: Option<(std::path::PathBuf, u32)>,
) -> Result<(), String> {
    let mut cfg = if probe {
        // Probe is explicitly diagnostic, never loads or overrides the user's config.
        let mut cfg = Config {
            onboarding_complete: true,
            common: Scene {
                package: pack::SYSTEM.into(),
                ..Default::default()
            },
            fps: 60,
            scale: 100,
            ..Default::default()
        };
        if let Ok(id) = std::env::var("ATMOSPHERE_PROBE_SCENE")
            && valid_id(&id)
        {
            cfg.common = Scene::preset(13);
            cfg.common.package = id;
        }
        cfg
    } else {
        Config::load_upgrade(
            restarting
                .as_ref()
                .map(|(dir, _)| dir.join("backup.exe"))
                .as_deref(),
        )
    };
    cfg.rollback_pending = restarting.is_some();
    if !diagnostic && cfg.mountain_pending {
        migration::restore(
            &mut cfg,
            restarting.as_ref().map(|(dir, _)| dir.join("backup.exe")),
        );
    }
    let mut panel = Box::new(ui::Panel::new(h));
    SetWindowLongPtrW(h, GWLP_USERDATA, (&mut *panel as *mut ui::Panel) as isize);
    let _guard = UserDataGuard(h);
    let mut list = screens(&mut cfg, false)?;
    let mut rebuild_retry: Option<(Instant, u8)> = None;
    let mut icons = None;
    let mut accent = if diagnostic || cfg.disable_accent_sync {
        None
    } else {
        accent::Sync::new()
    };
    let mut weather_queue = scene_runtime::WeatherQueue::new();
    let mut weather_check = Instant::now();
    let mut update = Instant::now();
    let mut shared = Simulation::default();
    let mut playing = None;
    let mut retries = 0;
    let mut prev_mode = cfg.independent;
    let mut paused = false;
    cfg.always |= probe;
    let start = Instant::now();
    let mut check = start;
    let mut last_scan = start;
    let mut blocker = foreground_bounds();

    let timer = CreateWaitableTimerExW(null(), null(), 2, 0x1f0003);
    let mut power = SYSTEM_POWER_STATUS::default();
    let mut stage = 0;
    let mut wake_load: Option<WakeLoad> = None;
    let mut wake_needed = Vec::new();
    let mut wake_variants = Vec::new();
    let streamer = scene_loader::LayerStreamer::new();
    let mut static_states: Vec<StaticState> = Vec::new();
    let mut last_evict = start;
    let mut last_tray_tip = String::new();
    let mut backgrounds = wallpaper::Sync::default();
    if !diagnostic && (!cfg.onboarding_complete || cfg.read_error) {
        PostMessageW(h, ACTION, 1, 0);
    }
    loop {
        let mut msg = MSG::default();
        let mut rebuild = false;
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            if msg.message == ACTION {
                if msg.wParam == 99 {
                    tray(h, NIM_ADD);
                    last_tray_tip.clear();
                    rebuild = true;
                } else {
                    let previewing = panel.candidate.is_some();
                    let id = list[panel.index].mon.id.clone();
                    let before = cfg.scene(&id).clone();
                    let was_disabled = cfg.disable_accent_sync;
                    match panel.command(msg.wParam, &mut cfg, &mut list, &mut paused) {
                        Ok(true) => persist(&cfg),
                        Ok(false) => {}
                        Err(e) => alert(&e),
                    }
                    if !diagnostic && was_disabled != cfg.disable_accent_sync {
                        accent = if cfg.disable_accent_sync {
                            None
                        } else {
                            accent::Sync::new()
                        };
                    }
                    if !previewing
                        && matches!(msg.wParam, 7 | 203)
                        && (msg.wParam == 7 || before.mode != 3)
                    {
                        if cfg.independent {
                            list[panel.index].sim = Simulation::default();
                        } else {
                            shared = Simulation::default();
                            for screen in &mut list {
                                screen.sim = Simulation::default();
                            }
                        }
                    } else if before.day != cfg.scene(&id).day || before.mode != cfg.scene(&id).mode
                    {
                        if cfg.independent {
                            list[panel.index].sim.elapsed = 0.;
                        } else {
                            shared.elapsed = 0.;
                            for screen in &mut list {
                                screen.sim.elapsed = 0.;
                            }
                        }
                    }
                    update = Instant::now();
                }
                DIRTY.store(1, Relaxed);
            } else if msg.message == WEB_MSG {
                for raw in panel.take_web_messages() {
                    let previewing = panel.candidate.is_some();
                    let id = list[panel.index].mon.id.clone();
                    let before = cfg.scene(&id).clone();
                    let was_disabled = cfg.disable_accent_sync;
                    match panel.handle_web_message(&raw, &mut cfg, &mut list, &mut paused) {
                        Ok((save, weather_now)) => {
                            if save {
                                persist(&cfg);
                            }
                            if weather_now {
                                weather_check = Instant::now();
                            }
                        }
                        Err(e) => alert(&e),
                    }
                    if !diagnostic && was_disabled != cfg.disable_accent_sync {
                        accent = if cfg.disable_accent_sync {
                            None
                        } else {
                            accent::Sync::new()
                        };
                    }
                    if !previewing {
                        let after = cfg.scene(&id);
                        if after.mode == 3
                            && (before.mode != 3 || raw.contains("\"reshuffle\":true"))
                        {
                            if cfg.independent {
                                list[panel.index].sim = Simulation::default();
                            } else {
                                shared = Simulation::default();
                                for screen in &mut list {
                                    screen.sim = Simulation::default();
                                }
                            }
                        } else if before.day != after.day || before.mode != after.mode {
                            if cfg.independent {
                                list[panel.index].sim.elapsed = 0.;
                            } else {
                                shared.elapsed = 0.;
                                for screen in &mut list {
                                    screen.sim.elapsed = 0.;
                                }
                            }
                        }
                    }
                    update = Instant::now();
                }
                DIRTY.store(1, Relaxed);
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if rebuild
            || rebuild_retry.is_some()
            || list
                .iter()
                .any(|s| IsWindow(s.h) == 0 || GetParent(s.h).is_null())
        {
            let (due, attempts) = rebuild_retry.unwrap_or((Instant::now(), 0));
            if attempts > 0
                && let Some(wait) = due.checked_duration_since(Instant::now())
            {
                MsgWaitForMultipleObjectsEx(
                    0,
                    null(),
                    wait.as_millis() as u32 + 1,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                continue;
            }
            wake_load = None;
            let mut replacement = match screens(&mut cfg, true) {
                Ok(v) => v,
                Err(e) if attempts < 9 => {
                    eprintln!("桌面重建延后：{e}");
                    rebuild_retry =
                        Some((Instant::now() + Duration::from_millis(500), attempts + 1));
                    continue;
                }
                Err(e) => return Err(format!("桌面重建失败：{e}")),
            };
            rebuild_retry = None;
            let selected = &list[panel.index].mon.id;
            for screen in &mut replacement {
                if let Some(old) = list.iter().find(|old| old.mon.id == screen.mon.id) {
                    screen.sim = old.sim.clone();
                    screen.thumbs = old.thumbs.clone();
                    screen.gpu.layers.set_meta(&old.gpu.layers.meta());
                    screen.gpu.layers.name.clone_from(&old.gpu.layers.name);
                    screen.gpu.keep_frame(screen.h, &old.gpu);
                }
            }
            panel.index = replacement
                .iter()
                .position(|v| &v.mon.id == selected)
                .unwrap_or(0);
            playing = None;
            icons = None;
            list = replacement;
            backgrounds = Default::default();
            static_states.clear();
            panel.refresh(&list[panel.index]);
        }
        let now = Instant::now();
        let seconds = start.elapsed().as_secs_f32();
        if probe {
            match stage {
                0 if seconds >= 3. => {
                    cfg.always = false;
                    paused = true;
                    stage = 1;
                }
                1 if seconds >= 64. => {
                    cfg.always = true;
                    paused = false;
                    stage = 2;
                }
                2 if seconds >= 67. => {
                    eprintln!("final frames {}", list[0].frames);
                    return Ok(());
                }
                _ => {}
            }
        }
        let scan_desktop = now >= check
            || (DIRTY.load(Relaxed) != 0
                && now.duration_since(last_scan) >= Duration::from_millis(40));
        if scan_desktop {
            GetSystemPowerStatus(&mut power);
            DIRTY.store(0, Relaxed);
            blocker = foreground_bounds();
            last_scan = now;
            check = now + Duration::from_millis(750);
        }
        let mut next = check;
        if cfg.disable_icon_weather || !cfg.onboarding_complete || cfg.read_error {
            if icons.take().is_some() {
                for screen in &mut list {
                    *screen.gpu.icons() = Default::default();
                }
            }
        } else if !diagnostic
            && list.iter().any(|s| {
                s.frames == 0
                    || playback_reason(s.mon.rect, blocker, cfg.always, paused, FLAGS.load(Relaxed))
                        == "播放中"
                    || !s.gpu.icons_idle()
            })
        {
            if icons.is_none() && scan_desktop {
                icons = icon_snow::Tracker::new();
            }
            if let Some(tracker) = &mut icons
                && let Some(deadline) = tracker.sync(&mut list, now)
            {
                next = next.min(deadline);
            }
        }

        let interval = Duration::from_secs_f64(
            1. / if power.ACLineStatus == 0 && !cfg.battery_full {
                cfg.fps.min(30) as f64
            } else {
                cfg.fps as f64
            },
        );
        let mut active = false;
        let stamp = chrono::Utc::now().timestamp();
        if prev_mode != cfg.independent {
            shared = list[panel.index].sim.clone();
            prev_mode = cfg.independent;
        }
        let mut shared_updated = false;
        let mut changed = false;
        let mut draw_failed = false;
        let panel_hidden = IsWindowVisible(h) == 0 || IsIconic(h) != 0 || FLAGS.load(Relaxed) != 0;
        if let Some(deadline) = panel.poll_lifecycle(now) {
            next = next.min(deadline);
        }
        if panel_hidden {
            panel.release_idle_preview();
        }
        let wanted: Vec<_> = list
            .iter()
            .map(|s| {
                cfg.onboarding_complete
                    && playback_reason(s.mon.rect, blocker, cfg.always, paused, FLAGS.load(Relaxed))
                        == "播放中"
            })
            .collect();
        changed |= backgrounds.poll(
            &mut list,
            &cfg,
            &mut panel,
            !panel_hidden,
            &wanted,
            &mut next,
        );
        let preview_requested =
            !panel_hidden && panel.preview_active() && panel.candidate.is_none();
        // Service at most one on-demand streamed layer/depth upload per loop tick.
        if let Ok(ev) = streamer.poll() {
            let matches =
                |l: &gpu::Layers| l.pool_id() == ev.pool_id && l.source_key == ev.source_key;
            let index = ev.index;
            let abandoned = ev.abandoned;
            // A shared pool receives one event, even when several screens
            // and the preview use it. Defer once before reporting a failure.
            let deferred = ev.retryable
                && list
                    .iter()
                    .map(|s| &s.gpu.layers)
                    .chain(panel.preview.iter().map(|g| &g.layers))
                    .chain(panel.draft_layers())
                    .find(|l| matches(l))
                    .is_some_and(|l| l.rules.modern && l.defer_stream(index, abandoned, now));
            let result = if deferred {
                Ok(())
            } else if let Some(target) = list
                .iter_mut()
                .map(|s| &mut s.gpu)
                .chain(panel.preview.iter_mut())
                .find(|g| matches(&g.layers))
            {
                ev.part.and_then(|part| target.upload_part(part))
            } else if let Some(layers) = panel.draft_layers().filter(|l| matches(l)) {
                // A DPI/layout refresh may drop the preview but retain its draft.
                // Let the replacement request this slice again if still needed.
                ev.part.map(|part| layers.finish_pending(&part))
            } else {
                Ok(())
            };
            if let Err(error) = result {
                // Keep the last submitted frame. Discard the stale slice index and
                // use the regular validated package restore with a bounded retry rate.
                eprintln!("按需加载失败：{error}");
                for s in list.iter_mut().filter(|s| matches(&s.gpu.layers)) {
                    if s.gpu.layers.rules.modern {
                        // An unavailable new slot is not a reason to destroy
                        // the last full image or retry corrupt data forever.
                        s.gpu.layers.reject_stream(index, abandoned);
                    } else {
                        s.gpu.park_scene();
                        s.last = None;
                        s.restore_retry = Some(now + Duration::from_secs(3));
                    }
                }
                if panel.preview.as_ref().is_some_and(|g| matches(&g.layers))
                    || panel.draft_layers().is_some_and(matches)
                {
                    panel.stream_failed(&list[panel.index], &error);
                }
                changed = true;
            }
            next = next.min(Instant::now() + Duration::from_millis(4));
        }
        wake_needed.resize(list.len(), false);
        wake_needed.fill(false);
        wake_variants.resize(list.len(), false);
        static_states.resize(list.len(), StaticState::default());
        for (i, s) in list.iter_mut().enumerate() {
            let playback =
                playback_reason(s.mon.rect, blocker, cfg.always, paused, FLAGS.load(Relaxed));
            let frozen = playback != "播放中" && s.frames > 0;
            let preview_wants_scene = preview_requested && panel.index == i;
            let can_park = !panel.load_pending()
                && (panel.index != i
                    || (panel_hidden && panel.preview.is_none() && panel.candidate.is_none()));
            let was_resident = s.gpu.scene_resident();
            if frozen {
                static_states[i].since = None;
            }
            if was_resident {
                static_states[i].asleep = false;
            }
            if let Some(deadline) =
                s.update_residency(now, frozen, paused, FLAGS.load(Relaxed) != 0, can_park)
            {
                next = next.min(deadline);
            }
            let resident = s.gpu.scene_resident();
            let desired =
                scene_runtime::desired_layers(cfg.scene(&s.mon.id), &cfg, &s.gpu.layers, stamp);
            wake_variants[i] = desired;
            let variant_needed =
                resident && s.gpu.layers.supports_frozen && s.gpu.layers.frozen_water != desired;
            if static_states[i].asleep && !resident && !frozen {
                let state = &mut static_states[i];
                let scene = cfg.scene(&s.mon.id);
                let due = state
                    .last_check
                    .is_none_or(|t| now >= t + Duration::from_secs(1))
                    || changed;
                if preview_wants_scene
                    || s.layers_changed
                    || diagnostic
                    || s.gpu.layers.frozen_water != desired
                    || (due
                        && !state.unchanged_rules(
                            scene,
                            &s.sim,
                            &cfg,
                            s.gpu.layers.location.as_ref(),
                            s.gpu.layers.rules,
                        ))
                {
                    *state = StaticState::default();
                } else {
                    if due {
                        state.last_check = Some(now);
                    }
                    next = next.min(state.last_check.unwrap_or(now) + Duration::from_secs(1));
                    s.last = None;
                    continue;
                }
            }
            wake_needed[i] = (!resident || variant_needed) && (!frozen || preview_wants_scene);
            if !resident
                && !wake_needed[i]
                && can_park
                && (was_resident || s.gpu.has_still())
                && s.gpu.device_key() != 0
            {
                s.gpu.sleep(s.h);
            }
            let reason = if variant_needed && !frozen {
                if s.restore_retry.is_some_and(|t| t > now) {
                    "冻河状态切换失败 · 等待重试"
                } else if desired {
                    "正在切换冻结河面"
                } else {
                    "正在切换液态河面"
                }
            } else if !resident && !frozen {
                if s.restore_retry.is_some_and(|t| t > now) {
                    "恢复失败 · 等待重试"
                } else {
                    "恢复场景"
                }
            } else {
                playback
            };
            if reason != s.reason {
                eprintln!(
                    "{seconds:.3} {} {reason} frame={} t={:.6} x={:.6}",
                    s.mon.id,
                    s.frames,
                    s.t,
                    0.36 * s.t.sin()
                );
                s.reason = reason.into();
                changed = true;
            }
            // During a geometric water-state transition retain the last submitted
            // complete frame. Never blend the old liquid/ice geometry or draw
            // with a mismatched depth set. Once loaded, resume without dt replay.
            if !cfg.onboarding_complete || frozen || !resident || variant_needed {
                s.last = None;
                continue;
            }
            if scan_desktop || s.last.is_none() || s.layers_changed {
                let edge = if cfg.disable_taskbar_weather {
                    None
                } else {
                    taskbar_top(s.mon.rect, s.gpu.viewport[1])
                };
                s.gpu.set_taskbar_top(edge);
            }
            let scene = cfg.scene(&s.mon.id);
            active = true;
            let mut dt = 0.;
            let mut scheduled = now;
            if let Some((last, previous)) = s.last {
                let due = previous + interval;
                if due > now {
                    next = next.min(due);
                    continue;
                }
                // Do not accumulate timer jitter or try to catch up after a stall.
                if now.duration_since(due) < Duration::from_millis(1) {
                    scheduled = due;
                }
                dt = frame_step(now, Some(last));
                s.t += dt as f64;
            }
            if cfg.independent {
                s.sim.tick_for_rules(
                    scene,
                    &cfg,
                    s.gpu.layers.location.as_ref(),
                    dt,
                    s.gpu.layers.rules,
                );
            } else {
                if !shared_updated {
                    shared.tick_for_rules(
                        scene,
                        &cfg,
                        s.gpu.layers.location.as_ref(),
                        frame_step(now, playing),
                        s.gpu.layers.rules,
                    );
                    playing = Some(now);
                    shared_updated = true;
                }
                if s.gpu.layers.rules.modern
                    || !s.sim.initialized
                    || (shared.elapsed - s.sim.elapsed).abs() <= dt as f64 + 0.005 && dt > 0.
                {
                    s.sim = shared.clone()
                } else {
                    let diff = shared.elapsed - s.sim.elapsed;
                    s.sim.elapsed += diff.min(dt as f64 * 1.25);

                    for i in 0..shared.params.len() {
                        s.sim.params[i] += (shared.params[i] - s.sim.params[i]) * (dt * 5.).min(1.);
                    }
                    for i in [3, 11, 12, 13, 15, 20, 21, 23, 30, 31] {
                        s.sim.params[i] = shared.params[i];
                    }
                }
            }
            let mut params = s.sim.params;
            params[2] = s.sim.elapsed as f32;
            params[22] = if diagnostic { s.frames as f32 } else { -1. };
            // Stream any newly required cold layers/depths off-thread without flashing
            // or blocking UI; retain the previous complete frame until ready (~100 ms).
            s.gpu
                .set_custom_options(!scene.custom_no_tint, scene.custom_sky);
            s.gpu.set_glass_drops_override(scene.glass_drops);
            let Some(params) = s
                .gpu
                .prepare_frame(params, s.sim.scene_snow(), dt, &streamer)
            else {
                // Advance simulation only once per interval while keeping the old image.
                s.last = Some((now, scheduled));
                static_states[i].since = None;
                next = next.min(scheduled + interval);
                continue;
            };
            let primary = s.mon.rect.left == 0 && s.mon.rect.top == 0;
            let sample = primary
                && accent
                    .as_mut()
                    .is_some_and(|sync| sync.due(scene, &params, now, s.layers_changed));
            s.layers_changed = false;
            match s.gpu.draw(params, sample) {
                Ok(Some(color)) => {
                    if let Some(sync) = &mut accent {
                        sync.apply(color);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if retries >= 2 {
                        return Err(e.to_string());
                    }
                    draw_failed = true;
                    retries += 1;
                    PostMessageW(h, ACTION, 99, 0);
                    break;
                }
            }
            if IsWindowVisible(s.h) == 0 {
                ShowWindow(s.h, SW_SHOWNA);
            }
            s.gpu.icons().present();
            s.frames += 1;
            s.last = Some((now, scheduled));
            let state = &mut static_states[i];
            if state.ready(
                now,
                scene,
                &s.sim,
                !diagnostic && can_park && !s.uses_system(&cfg) && s.gpu.is_frame_static(),
            ) {
                state.since = None;
                s.gpu.park_scene();
                if s.gpu.sleep(s.h) {
                    state.asleep = true;
                    state.snapshot = s.sim.params;
                    state.last_check = Some(now);
                    s.last = None;
                }
            }
            next = next.min(scheduled + interval);
        }
        // Only consecutive failed rebuilds exhaust the recovery budget.
        if !draw_failed
            && list.iter().all(|s| {
                s.frames > 0
                    || s.uses_system(&cfg) && IsWindow(s.h) != 0 && IsWindowVisible(s.h) == 0
            })
        {
            retries = 0;
            if !diagnostic {
                panel.recover_mountain(&mut cfg, &list);
            }
            if let Some((dir, pid)) = restarting.take() {
                update::startup_ready(dir, pid)?;
                cfg.rollback_pending = false;
            }
            if cfg.needs_save && !diagnostic {
                cfg.needs_save = false;
                persist(&cfg);
            }
        }
        if !active {
            playing = None;
        }
        // Process the preview only after servicing input and the settings window's first paint.
        // Advance a single GPU upload only after input and existing desktop draw.
        // Never wait for a decoder or submit uploads to an intentionally frozen desktop.
        if panel.poll_catalog(&mut cfg, &mut list) {
            changed = true;
        }
        if panel.catalog_busy() {
            next = next.min(Instant::now() + Duration::from_millis(100));
        }
        if panel.load_pending()
            && (IsWindowVisible(h) == 0 || IsIconic(h) != 0 || FLAGS.load(Relaxed) != 0)
        {
            panel.cancel_hidden_load(&list[panel.index]);
            changed = true;
        }
        if panel.load_pending()
            && IsWindowVisible(h) != 0
            && IsIconic(h) == 0
            && FLAGS.load(Relaxed) == 0
        {
            let before = cfg.scene(&list[panel.index].mon.id).clone();
            if panel.poll_scene_load(&mut cfg, &mut list) {
                changed = true;
                let after = cfg.scene(&list[panel.index].mon.id);
                if before.day != after.day || before.mode != after.mode {
                    if cfg.independent {
                        list[panel.index].sim.elapsed = 0.;
                    } else {
                        shared.elapsed = 0.;
                        for screen in &mut list {
                            screen.sim.elapsed = 0.;
                        }
                    }
                }
                // Apply may have changed package, site, mode and requested
                // water variant in this very iteration. Recompute targets
                // before accepting an older WakeLoad or sharing its views.
                for (i, s) in list.iter().enumerate() {
                    let desired = scene_runtime::desired_layers(
                        cfg.scene(&s.mon.id),
                        &cfg,
                        &s.gpu.layers,
                        stamp,
                    );
                    wake_variants[i] = desired;
                    let paused_frame = s.frames > 0
                        && playback_reason(
                            s.mon.rect,
                            blocker,
                            cfg.always,
                            paused,
                            FLAGS.load(Relaxed),
                        ) != "播放中";
                    let preview_wants = !panel_hidden
                        && panel.index == i
                        && panel.preview_active()
                        && panel.candidate.is_none();
                    wake_needed[i] = (!s.gpu.scene_resident()
                        || s.gpu.layers.frozen_water != desired)
                        && (!paused_frame || preview_wants);
                }
            }
            if panel.load_pending() {
                next = next.min(Instant::now() + Duration::from_millis(8));
            }
        }
        // Restores are subordinate to explicit scene selection. One upload per loop;
        // no desktop frame or simulation update until the complete scene is resident.
        if let Some(mut load) = wake_load.take()
            && !panel.load_pending()
            && wake_needed.get(load.index) == Some(&true)
            && list.get(load.index).is_some_and(|s| {
                load.valid(s, &cfg.scene(&s.mon.id).package, wake_variants[load.index])
            })
        {
            let i = load.index;
            match load.poll(&list) {
                Ok(Some(scene)) => {
                    // Copy only immutable views, never framebuffers or particle state.
                    let device = list[i].gpu.device_key();
                    for (j, &needed) in wake_needed.iter().enumerate() {
                        if needed
                            && wake_variants[j] == load.frozen_water
                            && list[j].gpu.device_key() == 0
                            && pack::same_scene(&cfg.scene(&list[j].mon.id).package, &load.id)
                            && let Err(e) = wake_device(&mut list, j)
                        {
                            eprintln!("显示器设备恢复失败：{e}");
                            list[j].restore_retry = Some(Instant::now() + Duration::from_secs(15));
                        }
                    }
                    for (j, screen) in list.iter_mut().enumerate() {
                        if j != i
                            && wake_needed[j]
                            && wake_variants[j] == load.frozen_water
                            && screen.gpu.device_key() == device
                            && pack::same_scene(&cfg.scene(&screen.mon.id).package, &load.id)
                        {
                            screen.restore(scene.clone());
                            if panel.index == j && panel.candidate.is_none() {
                                panel.refresh(screen);
                            }
                        }
                    }
                    list[i].restore(scene);
                    if panel.index == i && panel.candidate.is_none() {
                        panel.refresh(&list[i]);
                    }
                    changed = true;
                    next = next.min(Instant::now());
                }
                Ok(None) => {
                    wake_load = Some(load);
                }
                Err(e) => {
                    eprintln!("{} restore deferred: {e}", list[i].mon.id);
                    list[i].restore_retry = Some(Instant::now() + Duration::from_secs(15));
                    changed = true;
                }
            }
        }
        if wake_load.is_none() && !panel.load_pending() {
            for i in 0..list.len() {
                let s = &list[i];
                if wake_needed[i] && !s.uses_system(&cfg) {
                    if let Some(retry) = s.restore_retry
                        && retry > now
                    {
                        next = next.min(retry);
                        continue;
                    }
                    if let Err(e) = wake_device(&mut list, i) {
                        eprintln!("图形设备恢复失败：{e}");
                        let retry = Instant::now() + Duration::from_secs(15);
                        list[i].restore_retry = Some(retry);
                        next = next.min(retry);
                        continue;
                    }
                    let s = &list[i];
                    wake_load = Some(WakeLoad::new(i, s, wake_variants[i], &cfg, &panel));
                    break;
                }
            }
        }
        if wake_load.is_some() {
            next = next.min(Instant::now() + Duration::from_millis(8));
        }
        let preview_active = panel.preview_active() && FLAGS.load(Relaxed) == 0;
        if preview_active && let Err(e) = panel.prepare_preview(&list[panel.index]) {
            alert(&e);
        }
        if preview_active
            && let (Some(draft), Some(layers)) = (panel.candidate.as_ref(), panel.draft_layers())
        {
            let wanted = scene_runtime::desired_layers(&draft.scene, &cfg, layers, stamp);
            panel.ensure_preview_variant(&list[panel.index], wanted);
        }
        let waiting = panel.preview_waiting();
        if preview_active && let Some(preview) = &mut panel.preview {
            let sc = if waiting {
                cfg.scene(&list[panel.index].mon.id)
            } else {
                panel
                    .candidate
                    .as_ref()
                    .map_or_else(|| cfg.scene(&list[panel.index].mon.id), |d| &d.scene)
            };
            let preview_variant_pending = preview.layers.supports_frozen
                && preview.layers.frozen_water
                    != scene_runtime::desired_layers(sc, &cfg, &preview.layers, stamp);
            if preview_variant_pending {
                // Preserve previous preview while a full alternate is decoded.
                panel.last = now;
            } else if now >= panel.last + Duration::from_millis(33) || !panel.sim.initialized {
                let preview_dt = frame_step(now, Some(panel.last));
                panel.sim.tick_for_rules(
                    sc,
                    &cfg,
                    preview.layers.location.as_ref(),
                    preview_dt,
                    preview.layers.rules,
                );
                let mut p = panel.sim.params;
                p[2] = panel.sim.elapsed as _;
                // Negative values keep the diagnostic counter off. The overlay fades in over 200 ms.
                let remaining = panel
                    .transition
                    .map_or(0., |t| (1. - t.elapsed().as_secs_f32() * 5.).max(0.));
                if remaining == 0. {
                    panel.transition = None;
                }
                p[22] = -1. - remaining * remaining;
                panel.last = now;
                let (tint, sky) = panel
                    .onboarding_preview
                    .unwrap_or((!sc.custom_no_tint, sc.custom_sky));
                preview.set_custom_options(tint, sky);
                preview.set_glass_drops_override(sc.glass_drops);
                if let Some(p) =
                    preview.prepare_frame(p, panel.sim.scene_snow(), preview_dt, &streamer)
                {
                    let child = GetDlgItem(h, 80);
                    if preview.draw(p, false).is_err() {
                        panel.preview = None;
                        ShowWindow(child, SW_HIDE);
                        panel.invalidate();
                    } else if IsWindowVisible(child) == 0 {
                        ShowWindow(child, SW_SHOWNA);
                    }
                }
            }
            next = next.min(panel.last + Duration::from_millis(33));
        }
        // Periodically evict cold GPU layers, unused snow depth maps, and idle rain atlas.
        if now >= last_evict + Duration::from_secs(3) && !panel.load_pending() {
            last_evict = now;
            let mut keep: std::collections::BTreeMap<usize, (u32, u8, bool)> =
                std::collections::BTreeMap::new();
            let mut any_atlas = false;
            for s in &list {
                if s.gpu.scene_resident() {
                    let (kl, kd, ka) = s.gpu.active_keep_masks(&s.sim.params);
                    any_atlas |= ka;
                    let e = keep.entry(s.gpu.layers.pool_id()).or_insert((0, 0, false));
                    e.0 |= kl;
                    e.1 |= kd;
                    e.2 |= ka;
                }
            }
            if let Some(preview) = &panel.preview
                && preview.scene_resident()
            {
                let (kl, kd, ka) = preview.active_keep_masks(&panel.sim.params);
                any_atlas |= ka;
                let e = keep
                    .entry(preview.layers.pool_id())
                    .or_insert((0, 0, false));
                e.0 |= kl;
                e.1 |= kd;
                e.2 |= ka;
            }
            let mut visited = std::collections::BTreeSet::new();
            for s in &mut list {
                let pid = s.gpu.layers.pool_id();
                if s.gpu.scene_resident() && visited.insert(pid) {
                    let (kl, kd, _) = keep.get(&pid).copied().unwrap_or((0, 0, false));
                    s.gpu.evict_cold(kl, kd, any_atlas, 180);
                }
            }
            if let Some(preview) = &mut panel.preview {
                let pid = preview.layers.pool_id();
                if preview.scene_resident() && visited.insert(pid) {
                    let (kl, kd, _) = keep.get(&pid).copied().unwrap_or((0, 0, false));
                    preview.evict_cold(kl, kd, any_atlas, 180);
                }
            }
        }
        if check_updates {
            panel.updater.check_if_due(!cfg.disable_update_check);
        }
        if let Some(quit) = panel.updater.poll() {
            if quit {
                return Ok(());
            }
            changed = true;
            if let Some(tag) = panel.updater.new_notice() {
                update_notice(h, &tag);
            }
        }
        if let Some(reply) = panel.net.poll() {
            changed = true;
            match reply {
                Reply::Failed => {
                    panel.net.status = "城市搜索网络不可用".into();
                }
                // The panel network only handles the explicit city search.
                Reply::Weather(_) => {}
                Reply::Cities(v) => {
                    panel.set_city_results(v);
                }
            }
        }
        // Resolve only actual loaded scene metadata. Per-location cache and
        // one latest-relevant network request are independent from geocoding.
        if now >= weather_check || changed || panel.weather_refresh.is_some() {
            let mut sites = scene_runtime::Sites::new();
            for s in &list {
                let sc = cfg.scene(&s.mon.id);
                let visible =
                    playback_reason(s.mon.rect, blocker, cfg.always, paused, FLAGS.load(Relaxed))
                        == "播放中";
                scene_runtime::add_site(&mut sites, &cfg, sc, &s.gpu.layers.meta(), visible);
            }
            if let (Some(draft), Some(layers)) = (panel.candidate.as_ref(), panel.draft_layers()) {
                scene_runtime::add_site(
                    &mut sites,
                    &cfg,
                    &draft.scene,
                    &layers.meta(),
                    preview_active,
                );
            } else if preview_active {
                let s = &list[panel.index];
                scene_runtime::add_site(
                    &mut sites,
                    &cfg,
                    cfg.scene(&s.mon.id),
                    &s.gpu.layers.meta(),
                    true,
                );
            }
            let mut saved =
                weather_queue.step(&mut cfg, &sites, panel.weather_refresh.take(), stamp);
            for s in &list {
                let sc = cfg.scene(&s.mon.id).clone();
                saved |= scene_runtime::evaluate_freeze(&mut cfg, &sc, &s.gpu.layers.meta(), stamp);
            }
            if let (Some(draft), Some(layers)) = (panel.candidate.as_ref(), panel.draft_layers()) {
                saved |=
                    scene_runtime::evaluate_freeze(&mut cfg, &draft.scene, &layers.meta(), stamp);
            }
            if saved {
                persist(&cfg);
                changed = true;
            }
            let location = panel
                .draft_layers()
                .unwrap_or(&list[panel.index].gpu.layers)
                .location
                .as_ref();
            let status = weather_queue.status(cfg.effective_city(location));
            changed |= status != panel.weather_status;
            panel.weather_status = status;
            weather_check = now + Duration::from_millis(500);
        }
        next = next.min(weather_check);
        let tip_names: Vec<&str> = list.iter().map(|s| s.gpu.layers.name.as_str()).collect();
        let tip = format_tray_tip(&tip_names, panel.index, cfg.independent);
        if tip != last_tray_tip {
            set_tray_tip(h, &tip);
            last_tray_tip = tip;
        }
        if (!panel_hidden || panel.pending_show()) && (changed || now >= update) {
            panel.status(&cfg, &list, paused);
            update = now + Duration::from_secs(1);
        }
        if DIRTY.load(Relaxed) != 0 {
            next = next.min(last_scan + Duration::from_millis(40))
        }
        let ms = next
            .saturating_duration_since(Instant::now())
            .as_micros()
            .div_ceil(1000) as u32;
        if ms > 0 && ms < 100 && !timer.is_null() {
            let due =
                -((next.saturating_duration_since(Instant::now()).as_nanos() / 100) as i64).max(1);
            SetWaitableTimer(timer, &due, 0, None, null(), 0);
            MsgWaitForMultipleObjectsEx(1, &timer, ms + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        } else {
            MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
fn persist(cfg: &Config) {
    if cfg.read_error || cfg.rollback_pending {
        return;
    }
    if let Err(e) = cfg.store() {
        unsafe { alert(&e) }
    }
}
unsafe fn app() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let arg = args
        .first()
        .map(|a| a.to_string_lossy().into_owned())
        .unwrap_or_default();
    if arg == "--migrate-mountain" {
        return migration::installer(std::path::Path::new(args.get(1).ok_or("缺少旧程序")?));
    }
    if arg == "--apply-update" {
        return update::apply_update(&args[1..]);
    }
    let restarting = if arg == "--update-restarted" {
        Some(update::restarted(&args[1..])?)
    } else {
        None
    };
    if !matches!(
        arg.as_str(),
        "" | "--version"
            | "--licenses"
            | "--probe"
            | "--icon-probe"
            | "--diagnostic"
            | "--dev"
            | "--update-restarted"
    ) {
        return Err("未知启动参数".into());
    }
    if arg == "--licenses" {
        println!(
            "{}\n{}\n{}",
            include_str!("../docs/third-party.txt"),
            include_str!("../docs/scenes/lighthouse-coast-licenses.txt"),
            include_str!("../docs/scenes/alpine-meadow-licenses.txt")
        );
        return Ok(());
    }
    if arg == "--version" {
        println!("Atmosphere Desktop {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if arg == "--icon-probe" {
        return icon_snow::probe();
    }
    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
    let _com = {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            Some(ComGuard)
        } else {
            None
        }
    };
    let name = w("AtmosphereDesktopController");
    let mutex = CreateMutexW(null(), 0, name.as_ptr());
    if mutex.is_null() {
        return Err("无法创建实例锁".into());
    }
    if GetLastError() == ERROR_ALREADY_EXISTS {
        let old = FindWindowW(name.as_ptr(), null());
        if !old.is_null() {
            PostMessageW(old, ACTION, 1, 0);
        }
        return Ok(());
    }
    let instance = GetModuleHandleW(null());
    for (n, cb) in [
        (
            name.clone(),
            Some(proc as unsafe extern "system" fn(_, _, _, _) -> _),
        ),
        (
            w("AtmosphereLayer"),
            Some(DefWindowProcW as unsafe extern "system" fn(_, _, _, _) -> _),
        ),
    ] {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: cb,
            hIcon: if n == name {
                LoadIconW(instance, APP_ICON)
            } else {
                null_mut()
            },
            hbrBackground: if n == name {
                (COLOR_WINDOW + 1) as _
            } else {
                null_mut()
            },
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hInstance: instance,
            lpszClassName: n.as_ptr(),
            ..Default::default()
        });
    }
    TASKBAR.store(
        RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
        Relaxed,
    );
    let h = CreateWindowExW(
        0,
        name.as_ptr(),
        w("Atmosphere · 场景与天气").as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        ui::WIN_W as i32,
        ui::WIN_H as i32,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() || !tray(h, NIM_ADD) {
        return Err("托盘初始化失败".into());
    }
    WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
    let power = RegisterPowerSettingNotification(
        h,
        &windows_sys::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47),
        0,
    );
    for (lo, hi) in [
        (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    ] {
        SetWinEventHook(
            lo,
            hi,
            null_mut(),
            Some(event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }
    let result = run(
        h,
        arg == "--probe",
        arg == "--probe" || arg == "--diagnostic",
        arg.is_empty() || arg == "--update-restarted",
        restarting,
    );
    tray(h, NIM_DELETE);
    UnregisterPowerSettingNotification(power);
    WTSUnRegisterSessionNotification(h);
    DestroyWindow(h);
    CloseHandle(mutex);
    result
}

#[cfg(test)]
fn depth_demo_params(mode: &str, t: f32) -> [f32; 32] {
    let mut p = [0.; 32];
    p[2] = t;
    p[3] = 1.;
    p[4] = 1.;
    p[14] = 1.15;
    p[22] = -1.;
    p[25] = 1.;
    match mode {
        "spring" => {
            p[5] = 1.;
            p[6] = 0.;
            p[31] = 4.;
            p[12] = 1.;
        }
        "rain" => {
            p[12] = 6.;
            p[13] = 2.;
            p[10] = 0.25;
            p[29] = 0.8;
            p[0] = 0.65;
            p[1] = 0.35;
        }
        "snow" => {
            p[7] = 1.;
            p[12] = 10.;
            p[13] = 2.;
            p[10] = 0.22;
            p[29] = 0.7;
            p[0] = 0.6;
        }
        _ => {
            p[6] = 1.;
            p[31] = 14.;
            p[12] = 1.;
        }
    }
    p
}
#[cfg(test)]
fn real_lighthouse_depth() -> depth::DepthMap {
    let (m, _) = pack::parse(pack::LIGHTHOUSE).unwrap();
    let (blob, crc) =
        pack::depth_attachments(pack::LIGHTHOUSE, &m)[0].expect("built-in has true no-snow depth");
    depth::DepthMap::parse(blob, crc).unwrap()
}

fn main() {
    unsafe {
        if let Err(e) = app() {
            eprintln!("{e}");
            if !std::env::args_os().any(|a| {
                a == "--migrate-mountain"
                    || a == "--probe"
                    || a == "--icon-probe"
                    || a == "--update-restarted"
            }) {
                alert(&e)
            }
            std::process::exit(1)
        }
    }
}
