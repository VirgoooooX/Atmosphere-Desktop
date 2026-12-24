#![allow(unsafe_op_in_unsafe_fn)]
#![windows_subsystem = "windows"]
mod desktop;
mod model;
mod ui;
mod weather;
use model::*;
use weather::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
mod gpu;
mod pack;
use desktop::*;
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::*, Power::*, RemoteDesktop::*, Threading::*},
    UI::{Accessibility::*, HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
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
        FLAGS.fetch_and(!bit, Relaxed);
    }
    DIRTY.store(1, Relaxed);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    unsafe {
        match msg {
            WM_CTLCOLORSTATIC => {
                SetBkMode(a as _, TRANSPARENT as _);
                return GetStockObject(WHITE_BRUSH) as isize;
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
unsafe fn mountain_icon() -> HICON {
    let mut pixels = [0u32; 32 * 32];
    for y in 0i32..32 {
        for x in 0i32..32 {
            let d = (x - 16).pow(2) + (y - 16).pow(2);
            pixels[((31 - y) * 32 + x) as usize] = if d > 238 {
                0
            } else if (x - 22).pow(2) + (y - 10).pow(2) < 16 {
                0xffffdb81
            } else if y > 10 + (x - 12).abs() {
                if y < 16 { 0xfff4fffa } else { 0xff125759 }
            } else if y > 16 + (x - 22).abs() {
                0xff359e89
            } else {
                0xff94d6f8
            };
        }
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        pixels.as_ptr().cast(),
    )
}
unsafe fn tray(h: HWND, op: u32) -> bool {
    let mut n = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: GetClassLongPtrW(h, GCLP_HICON) as _,
        ..Default::default()
    };
    let tip = w("Atmosphere · 山林");
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(op, &n) != 0
}
struct Screen {
    h: HWND,
    mon: Monitor,
    gpu: gpu::Renderer,
    frames: u64,
    t: f64,
    last: Option<Instant>,
    reason: String,
    sim: Simulation,
}
impl Screen {
    unsafe fn load(&mut self, cfg: &Config) -> Result<(), String> {
        let id = &cfg.scene(&self.mon.id).package;
        if !id.is_empty()
            && let Ok(b) = package(id)
            && self.gpu.load(&b).is_ok()
        {
            return Ok(());
        }
        self.gpu.load(pack::BUILTIN)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
unsafe fn screens(cfg: &Config) -> Result<Vec<Screen>, String> {
    let (parent, def) = host()?;
    let mut out = Vec::new();
    for mon in monitors() {
        let r = mon.rect;
        let h = mount(parent, def, r)?;
        let gpu = gpu::Renderer::new(
            h,
            (r.right - r.left) as u32 * cfg.scale / 100,
            (r.bottom - r.top) as u32 * cfg.scale / 100,
        )
        .map_err(|e| e.to_string())?;
        let mut s = Screen {
            h,
            mon,
            gpu,
            frames: 0,
            t: 0.,
            last: None,
            reason: String::new(),
            sim: Simulation::default(),
        };
        s.load(cfg)?;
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
unsafe fn run(h: HWND, probe: bool, diagnostic: bool) -> Result<(), String> {
    let mut cfg = if probe {
        Config {
            fps: 60,
            scale: 100,
            ..Default::default()
        }
    } else {
        Config::load()
    };
    let mut panel = ui::Panel::new(h);
    let mut list = screens(&cfg)?;
    if let Some(f) = cfg.forecast() {
        panel.net.next = f.at.saturating_add(1800);
    }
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
    let mut blockers = windows();

    let timer = CreateWaitableTimerExW(null(), null(), 2, 0x1f0003);
    let mut power = SYSTEM_POWER_STATUS::default();
    let mut stage = 0;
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
                    rebuild = true;
                } else {
                    let id = list[panel.index].mon.id.clone();
                    let before = cfg.scene(&id).clone();
                    match panel.command(msg.wParam, &mut cfg, &mut list, &mut paused) {
                        Ok(true) => persist(&cfg),
                        Ok(false) => {}
                        Err(e) => alert(&e),
                    }
                    if before.day != cfg.scene(&id).day || before.mode != cfg.scene(&id).mode {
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
            } else if IsWindowVisible(h) == 0 || IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if rebuild
            || list
                .iter()
                .any(|s| IsWindow(s.h) == 0 || GetParent(s.h).is_null())
        {
            panel.index = 0;
            let previous = list
                .iter()
                .map(|s| (s.mon.id.clone(), s.sim.clone()))
                .collect::<std::collections::BTreeMap<_, _>>();
            list.clear();
            for _ in 0..10 {
                if let Ok(v) = screens(&cfg) {
                    list = v;
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            if list.is_empty() {
                return Err("桌面重建失败".into());
            }
            for screen in &mut list {
                if let Some(sim) = previous.get(&screen.mon.id) {
                    screen.sim = sim.clone()
                }
            }
            panel.refresh(cfg.scene(&list[0].mon.id))?;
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
        if now >= check
            || (DIRTY.load(Relaxed) != 0
                && now.duration_since(last_scan) >= Duration::from_millis(40))
        {
            GetSystemPowerStatus(&mut power);
            DIRTY.store(0, Relaxed);
            blockers = windows();
            last_scan = now;
            check = now + Duration::from_millis(750);
        }

        let interval = Duration::from_secs_f64(
            1. / if power.ACLineStatus == 0 && !cfg.battery_full {
                cfg.fps.min(30) as f64
            } else {
                cfg.fps as f64
            },
        );
        let mut next = check;
        let mut active = false;
        let mut weather_needed = false;
        if prev_mode != cfg.independent {
            shared = list[panel.index].sim.clone();
            prev_mode = cfg.independent;
        }
        let mut shared_updated = false;
        let mut changed = false;
        for s in &mut list {
            let state = FLAGS.load(Relaxed);
            let reason = if paused {
                "手动暂停"
            } else if state & 1 != 0 {
                "锁屏"
            } else if state & 6 != 0 {
                "息屏或休眠"
            } else if !cfg.always && blockers.iter().any(|b| intersects(s.mon.rect, b.0)) {
                "窗口遮挡"
            } else {
                "播放中"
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
            if reason != "播放中" && s.frames > 0 {
                s.last = None;
                continue;
            }
            let scene = cfg.scene(&s.mon.id);
            active = true;
            weather_needed |= scene.kind == 0 && scene.mode < 2;
            let mut dt = 0.;
            if let Some(last) = s.last {
                if last + interval > now {
                    next = next.min(last + interval);
                    continue;
                }
                dt = (now - last).as_secs_f32().min(0.05);
                s.t += dt as f64;
            }
            if cfg.independent {
                s.sim.tick(scene, &cfg, dt);
            } else {
                if !shared_updated {
                    shared.tick(
                        scene,
                        &cfg,
                        playing.map_or(0., |p: Instant| {
                            now.duration_since(p).as_secs_f32().min(0.05)
                        }),
                    );
                    playing = Some(now);
                    shared_updated = true;
                }
                if !s.sim.initialized || (shared.elapsed - s.sim.elapsed).abs() < 0.06 && dt > 0. {
                    s.sim = shared.clone()
                } else {
                    let diff = shared.elapsed - s.sim.elapsed;
                    s.sim.elapsed += diff.min(dt as f64 * 1.25);

                    for i in 4..24 {
                        s.sim.params[i] += (shared.params[i] - s.sim.params[i]) * (dt * 5.).min(1.);
                    }
                    s.sim.params[23] = shared.params[23];
                }
            }
            let mut params = s.sim.params;
            params[2] = s.sim.elapsed as f32;
            params[22] = if diagnostic { s.frames as f32 } else { -1. };
            if let Err(e) = s.gpu.draw(params) {
                if retries >= 2 {
                    return Err(e.to_string());
                }
                retries += 1;
                PostMessageW(h, ACTION, 99, 0);
                break;
            }
            s.frames += 1;
            s.last = Some(now);
            next = next.min(now + interval);
        }
        if !active {
            playing = None;
        }
        if let Some(preview) = &panel.preview
            && FLAGS.load(Relaxed) == 0
        {
            let sc = cfg.scene(&list[panel.index].mon.id);
            weather_needed |= sc.kind == 0 && sc.mode < 2;
            if now >= panel.last + Duration::from_millis(33) || !panel.sim.initialized {
                panel.sim.tick(
                    sc,
                    &cfg,
                    now.saturating_duration_since(panel.last)
                        .as_secs_f32()
                        .min(0.05),
                );
                let mut p = panel.sim.params;
                p[2] = panel.sim.elapsed as _;
                p[22] = -1.;
                if preview.draw(p).is_err() {
                    panel.preview = None;
                }
                panel.last = now;
            }
            next = next.min(panel.last + Duration::from_millis(33));
        }
        let stamp = chrono::Utc::now().timestamp();
        if let Some(reply) = panel.net.poll() {
            changed = true;
            match reply {
                Reply::Failed => {
                    panel.net.status = "网络不可用 · 使用缓存或模拟".into();
                    panel.net.next = stamp + 300;
                }
                Reply::Weather(f) => {
                    if cfg.city.as_ref() == Some(&f.city) {
                        cfg.cache = Some(f);
                        persist(&cfg);
                    }
                }
                Reply::Cities(v) => {
                    if v.is_empty() {
                        panel.net.status = "没有匹配的城市".into()
                    } else if IsWindowVisible(h) != 0 {
                        let i = ui::options(
                            h,
                            1,
                            &v.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                        );
                        if i != 0 {
                            cfg.city = Some(v[i - 1].clone());
                            cfg.cache = None;
                            panel.net.next = 0;
                            persist(&cfg);
                        }
                    }
                }
            }
        }
        if panel.net.pending.is_none()
            && cfg.city.is_some()
            && weather_needed
            && stamp >= panel.net.next
        {
            panel.net.request(cfg.city.clone(), String::new());
            panel.net.next = stamp + 1800;
        }
        if IsWindowVisible(h) != 0 && (changed || now >= update) {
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
    if let Ok(data) = serde_json::to_vec(cfg)
        && let Err(e) = save("settings.json", &data)
    {
        unsafe { alert(&e.to_string()) }
    }
}
unsafe fn app() -> Result<(), String> {
    let arg = std::env::args().nth(1).unwrap_or_default();
    if !matches!(
        arg.as_str(),
        "" | "--version" | "--licenses" | "--probe" | "--diagnostic" | "--dev"
    ) {
        return Err("未知启动参数".into());
    }
    if arg == "--licenses" {
        println!("{}", include_str!("../docs/third-party.txt"));
        return Ok(());
    }
    if arg == "--version" {
        println!("Atmosphere Desktop {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
                mountain_icon()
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
        WS_EX_TOOLWINDOW,
        name.as_ptr(),
        w("Atmosphere    ·    山林与天气").as_ptr(),
        WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        660,
        450,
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
    );
    tray(h, NIM_DELETE);
    UnregisterPowerSettingNotification(power);
    WTSUnRegisterSessionNotification(h);
    DestroyWindow(h);
    CloseHandle(mutex);
    result
}
fn main() {
    unsafe {
        if let Err(e) = app() {
            eprintln!("{e}");
            if !std::env::args().any(|a| a == "--probe") {
                alert(&e)
            }
            std::process::exit(1)
        }
    }
}
