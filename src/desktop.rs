use super::*;
use windows_sys::Win32::Graphics::Dwm::*;
pub unsafe fn class(h: HWND) -> String {
    let mut s = [0u16; 256];
    let n = GetClassNameW(h, s.as_mut_ptr(), 256);
    String::from_utf16_lossy(&s[..n as usize])
}
unsafe fn child(h: HWND, after: HWND, name: &str) -> HWND {
    FindWindowExW(h, after, w(name).as_ptr(), null())
}
pub unsafe fn host() -> Result<(HWND, HWND), String> {
    let p = child(null_mut(), null_mut(), "Progman");
    if p.is_null() {
        return Err("找不到 Explorer 桌面".into());
    }
    SendMessageTimeoutW(p, 0x052c, 13, 1, SMTO_ABORTIFHUNG, 1000, null_mut());
    let def = child(p, null_mut(), "SHELLDLL_DefView");
    if !def.is_null() && !child(p, def, "WorkerW").is_null() {
        return Ok((p, def));
    }
    let mut h = GetTopWindow(null_mut());
    while !h.is_null() {
        if !child(h, null_mut(), "SHELLDLL_DefView").is_null() {
            let worker = child(null_mut(), h, "WorkerW");
            if !worker.is_null() && child(worker, null_mut(), "SHELLDLL_DefView").is_null() {
                return Ok((worker, null_mut()));
            }
        }
        h = GetWindow(h, GW_HWNDNEXT);
    }
    Err("未检测到图标下方的壁纸层，请检查 Explorer".into())
}
#[derive(Clone)]
pub struct Monitor {
    pub rect: RECT,
    pub id: String,
}
pub unsafe fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> i32 {
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as _;
            if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
                (*(p as *mut Vec<Monitor>)).push(Monitor {
                    rect: info.monitorInfo.rcMonitor,
                    id: String::from_utf16_lossy(&info.szDevice)
                        .trim_end_matches('\0')
                        .into(),
                });
            }
            1
        }
    }
    let mut v = vec![];
    EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut v as *mut _ as _);
    v
}
pub unsafe fn mount(parent: HWND, def: HWND, r: RECT) -> Result<HWND, String> {
    let mut pt = POINT {
        x: r.left,
        y: r.top,
    };
    ScreenToClient(parent, &mut pt);
    let raised = !def.is_null();
    let h = CreateWindowExW(
        WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | if raised { WS_EX_LAYERED } else { 0 },
        w("AtmosphereLayer").as_ptr(),
        null(),
        WS_CHILD | WS_CLIPSIBLINGS,
        pt.x,
        pt.y,
        r.right - r.left,
        r.bottom - r.top,
        parent,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if (raised && SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA) == 0)
        || SetWindowPos(
            h,
            def,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        ) == 0
        || GetParent(h) != parent
    {
        DestroyWindow(h);
        return Err("无法在图标下方显示".into());
    }
    Ok(h)
}
pub fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right
        && a.right > b.left
        && a.top < b.bottom
        && a.bottom > b.top
        && b.left < b.right
        && b.top < b.bottom
}
fn bottom_edge(screen: RECT, bar: RECT, viewport_height: f32) -> Option<f32> {
    // An auto-hidden bar may leave only a narrow activation strip on screen.
    let height = bar.bottom - bar.top;
    let width = bar.right - bar.left;
    // Side bars leave the bottom of the wallpaper exposed. Keep the same
    // horizontal contact surface, scoped to the monitor that owns this bar.
    if bar.top == screen.top
        && bar.bottom == screen.bottom
        && (8..height).contains(&width)
        && width < screen.right - screen.left
        && (bar.left == screen.left || bar.right == screen.right)
    {
        return Some(viewport_height);
    }
    if bar.left != screen.left
        || bar.right != screen.right
        || bar.bottom != screen.bottom
        || bar.top <= screen.top
        || height < 8
        || height >= width
    {
        return None;
    }
    Some((bar.top - screen.top) as f32 * viewport_height / (screen.bottom - screen.top) as f32)
}

pub unsafe fn taskbar_top(screen: RECT, viewport_height: f32) -> Option<f32> {
    // The work area can also be reserved by other programs. Only trust the shell bar itself.
    for name in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let mut h = null_mut();
        loop {
            h = child(null_mut(), h, name);
            if h.is_null() {
                break;
            }
            let mut bar = RECT::default();
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 || GetWindowRect(h, &mut bar) == 0 {
                continue;
            }
            if let Some(top) = bottom_edge(screen, bar, viewport_height) {
                let mut cloak = 0u32;
                if DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, (&mut cloak as *mut u32).cast(), 4)
                    >= 0
                    && cloak == 0
                {
                    return Some(top);
                }
            }
        }
    }
    None
}

pub unsafe fn foreground_bounds() -> Option<RECT> {
    let h = GetForegroundWindow();
    if h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == std::process::id() {
        return None;
    }
    let mut cloak = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, (&mut cloak as *mut u32).cast(), 4);
    if cloak != 0 {
        return None;
    }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TRANSPARENT != 0 && ex & WS_EX_LAYERED != 0 {
        return None;
    }
    if ex & WS_EX_LAYERED != 0 {
        let (mut alpha, mut flags) = (255, 0);
        if GetLayeredWindowAttributes(h, null_mut(), &mut alpha, &mut flags) != 0
            && flags & LWA_ALPHA != 0
            && alpha == 0
        {
            return None;
        }
    }
    match class(h).as_str() {
        "Progman"
        | "WorkerW"
        | "Shell_TrayWnd"
        | "Shell_SecondaryTrayWnd"
        | "#32768"
        | "Microsoft.UI.Content.PopupWindowSiteBridge"
        | "tooltips_class32"
        | "TaskListThumbnailWnd"
        | "NotifyIconOverflowWindow"
        | "TopLevelWindowForOverflowXamlIsland"
        | "ThumbnailDeviceHelperWnd"
        | "Windows.UI.Composition.DesktopWindowContentBridge"
        | "XamlExplorerHostIslandWindow_WASDK"
        | "NarratorHelperWindow"
        | "EdgeUiInputTopWndClass"
        | "PseudoConsoleWindow" => return None,
        _ => {}
    }
    let mut r = RECT::default();
    if DwmGetWindowAttribute(
        h,
        DWMWA_EXTENDED_FRAME_BOUNDS as _,
        (&mut r as *mut RECT).cast(),
        16,
    ) < 0
        && GetWindowRect(h, &mut r) == 0
    {
        return None;
    }
    Some(r)
}
#[test]
fn taskbar_edge_follows_monitor_and_dpi() {
    let screen = RECT {
        left: -3440,
        top: -1440,
        right: 0,
        bottom: 0,
    };
    let bar = RECT { top: -48, ..screen };
    assert_eq!(bottom_edge(screen, bar, 1440.), Some(1392.));
    assert_eq!(bottom_edge(screen, bar, 960.), Some(928.));
    for side in [
        RECT {
            right: -3392,
            ..screen
        },
        RECT {
            left: -48,
            ..screen
        },
    ] {
        assert_eq!(bottom_edge(screen, side, 1440.), Some(1440.));
        assert_eq!(bottom_edge(screen, side, 960.), Some(960.));
    }
    for other in [
        RECT {
            right: -3438,
            ..screen
        },
        RECT { left: -2, ..screen },
        RECT {
            left: 0,
            right: 48,
            ..screen
        },
        RECT {
            left: -200,
            right: -150,
            ..screen
        },
        RECT {
            bottom: -1392,
            ..screen
        },
        RECT { top: -2, ..bar },
        RECT {
            top: -2,
            bottom: 46,
            ..bar
        },
        RECT {
            left: 0,
            right: 3440,
            ..bar
        },
    ] {
        assert_eq!(bottom_edge(screen, other, 1440.), None);
    }
}
#[test]
fn pixel() {
    let r = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    assert!(!intersects(
        r,
        RECT {
            left: 100,
            right: 200,
            ..r
        }
    ));
    assert!(intersects(
        r,
        RECT {
            left: 99,
            right: 200,
            ..r
        }
    ));
}
