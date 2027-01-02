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
    let mut v: Vec<Monitor> = vec![];
    EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut v as *mut _ as _);
    v.sort_by_key(|m| m.rect.left != 0 || m.rect.top != 0);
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
        DestroyWindow(h);
        return Err("无法在图标下方显示".into());
    }
    Ok(h)
}
// A child above the swap chain keeps the last frame visible during device
// teardown, repaint and asynchronous reload. Never cover desktop icons.
pub struct Still {
    h: HWND,
    image: Box<StillImage>,
}

struct StillImage {
    info: BITMAPINFO,
    bgr: Vec<u8>,
    stride: usize,
}

impl StillImage {
    unsafe fn draw(&self, h: HWND, dc: HDC) -> bool {
        let mut rect = RECT::default();
        if dc.is_null() || GetClientRect(h, &mut rect) == 0 {
            return false;
        }
        StretchDIBits(
            dc,
            0,
            0,
            rect.right,
            rect.bottom,
            0,
            0,
            self.info.bmiHeader.biWidth,
            -self.info.bmiHeader.biHeight,
            self.bgr.as_ptr().cast(),
            &self.info,
            DIB_RGB_COLORS,
            SRCCOPY,
        ) > 0
    }
}

unsafe extern "system" fn still_proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    if msg == WM_PAINT {
        let image = GetWindowLongPtrW(h, GWLP_USERDATA) as *const StillImage;
        if !image.is_null() {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            (*image).draw(h, dc);
            EndPaint(h, &ps);
            return 0;
        }
    }
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, msg, a, b)
}

impl Still {
    pub unsafe fn show(parent: HWND, [w0, h0]: [i32; 2], rgba: Vec<u8>) -> Option<Self> {
        let mut rect = RECT::default();
        if GetClientRect(parent, &mut rect) == 0
            || rect.right <= 0
            || rect.bottom <= 0
            || w0 <= 0
            || h0 <= 0
            || rgba.len() != w0 as usize * h0 as usize * 4
        {
            return None;
        }
        let name = w("AtmosphereStill");
        let instance = GetModuleHandleW(null());
        if RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(still_proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        }) == 0
            && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
        {
            return None;
        }
        // Store 24-bit BGR (opaque desktop wallpaper needs no alpha channel),
        // saving 25% RAM (~4.7 MB at 3440x1440, ~7.9 MB at 4K) while parked.
        let w_u = w0 as usize;
        let h_u = h0 as usize;
        let stride = (w_u * 3 + 3) & !3;
        let mut bgr = vec![0u8; stride * h_u];
        for y in 0..h_u {
            let src_row = &rgba[y * w_u * 4..(y + 1) * w_u * 4];
            let dst_row = &mut bgr[y * stride..y * stride + w_u * 3];
            for (src, dst) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(3)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
            }
        }
        drop(rgba);
        let image = Box::new(StillImage {
            info: BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w0,
                    biHeight: -h0,
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            },
            bgr,
            stride,
        });
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE,
            name.as_ptr(),
            null(),
            WS_CHILD | WS_DISABLED,
            0,
            0,
            rect.right,
            rect.bottom,
            parent,
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return None;
        }
        let still = Self { h, image };
        let ptr = &*still.image as *const StillImage as isize;
        SetWindowLongPtrW(h, GWLP_USERDATA, ptr);
        if GetWindowLongPtrW(h, GWLP_USERDATA) != ptr {
            DestroyWindow(h);
            return None;
        }
        ShowWindow(h, SW_SHOWNA);
        let dc = GetDC(h);
        let ok = still.image.draw(h, dc);
        ReleaseDC(h, dc);
        if !ok || GdiFlush() == 0 {
            return None;
        }
        Some(still)
    }

    pub fn size(&self) -> [i32; 2] {
        [
            self.image.info.bmiHeader.biWidth,
            -self.image.info.bmiHeader.biHeight,
        ]
    }
    pub fn rgba(&self) -> Vec<u8> {
        let w_u = self.image.info.bmiHeader.biWidth as usize;
        let h_u = (-self.image.info.bmiHeader.biHeight) as usize;
        let mut pixels = vec![255u8; w_u * h_u * 4];
        for y in 0..h_u {
            let src_row = &self.image.bgr[y * self.image.stride..y * self.image.stride + w_u * 3];
            let dst_row = &mut pixels[y * w_u * 4..(y + 1) * w_u * 4];
            for (src, dst) in src_row.chunks_exact(3).zip(dst_row.chunks_exact_mut(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
        }
        pixels
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        unsafe {
            if GetWindowLongPtrW(self.h, GWLP_USERDATA)
                == &*self.image as *const StillImage as isize
            {
                SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
                DestroyWindow(self.h);
            }
        }
    }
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
