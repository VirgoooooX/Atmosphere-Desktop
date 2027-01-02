//! Desktop-only, click-through decorations. The shell owns the icons and their labels.
use super::*;
use particles::{RainHit, taskbar::SnowStep};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        System::{Com::*, Variant::VARIANT},
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            Shell::{self, IFolderView2, IShellBrowser, IShellWindows},
        },
    },
    core::{Interface, Result as WinResult},
};

unsafe fn desktop_view() -> WinResult<(HWND, IFolderView2)> {
    let shell: IShellWindows = CoCreateInstance(&Shell::ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let desktop = shell.FindWindowSW(
        &VARIANT::from(0i32),
        &VARIANT::default(),
        Shell::SWC_DESKTOP,
        &mut 0,
        Shell::SWFO_NEEDDISPATCH,
    )?;
    let services: IServiceProvider = desktop.cast()?;
    let browser: IShellBrowser = services.QueryService(&Shell::SID_STopLevelBrowser)?;
    let sv = browser.QueryActiveShellView()?;
    Ok((sv.GetWindow()?.0, sv.cast()?))
}

// The icon size and accessibility interface belong to the list. Fetch them
// once per layout pass rather than once per icon.
unsafe fn icon_size(view: &IFolderView2) -> WinResult<i32> {
    let mut size = 0;
    view.GetViewModeAndIconSize(&mut Shell::FOLDERVIEWMODE::default(), &mut size)?;
    Ok(size)
}

unsafe fn accessible_list(list: HWND) -> WinResult<IAccessible> {
    let mut raw = null_mut();
    AccessibleObjectFromWindow(
        windows::Win32::Foundation::HWND(list),
        OBJID_CLIENT as u32,
        &IAccessible::IID,
        &mut raw,
    )?;
    if raw.is_null() {
        return Err(windows::core::Error::new(
            E_FAIL,
            "桌面没有可访问的图标列表",
        ));
    }
    Ok(IAccessible::from_raw(raw))
}

// Use the Shell icon center only to identify the item. MSAA returns the
// complete selection rectangle, including label and transparent margins.
unsafe fn bounds(
    list: HWND,
    acc: &IAccessible,
    mut origin: POINT,
    side: i32,
) -> WinResult<(POINT, [i32; 2])> {
    if ClientToScreen(list, &mut origin) == 0 || !(16..=256).contains(&side) {
        return Err(windows::core::Error::new(
            E_FAIL,
            "无法确定图标尺寸或屏幕坐标",
        ));
    }
    let child = acc.accHitTest(origin.x + side / 2, origin.y + side / 2)?;
    if i32::try_from(&child)? <= 0 {
        return Err(windows::core::Error::new(E_FAIL, "图标中心未命中桌面项目"));
    }
    let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
    acc.accLocation(&mut x, &mut y, &mut width, &mut height, &child)?;
    let inset = GetSystemMetricsForDpi(SM_CYEDGE, GetDpiForWindow(list));
    if width < side
        || height < side
        || (x + width / 2 - origin.x - side / 2).abs() > inset + 1
        || (y - origin.y).abs() > inset * 4
    {
        return Err(windows::core::Error::new(
            E_FAIL,
            "图标布局与项目边界不一致",
        ));
    }
    Ok((POINT { x, y }, [width, height]))
}

// Explorer exposes the rectangle, but not the corner radius. Use 3 DIPs
// independent of icon zoom, converted to our 66-unit horizontal coordinate.
fn corner(width: i32, dpi: u32) -> f32 {
    (3. * dpi as f32 / 96. * 66. / width as f32).clamp(0.5, 16.)
}

#[cfg(test)]
fn cap(side: usize, snow: &[f32; 12]) -> Vec<u32> {
    snow_pixels(side, snow, corner(side as i32, 96))
}

fn snow_pixels(side: usize, snow: &[f32; 12], radius: f32) -> Vec<u32> {
    let mut pixels = vec![0; side * side];
    paint_snow(&mut pixels, side, side, snow, radius);
    pixels
}

fn paint_snow(pixels: &mut [u32], stride: usize, side: usize, snow: &[f32; 12], radius: f32) {
    let scale = side as f32 / 66.;
    for x in 0..side {
        let u = (x as f32 + 0.5) / side as f32;
        let taper = taper_at(u * 66., radius);
        if taper == 0. {
            continue;
        }
        let bottom = (side / 4) as f32 + scale * shoulder(u * 66., radius);
        let depth = sample_snow(snow, u);
        if depth < 0.05 {
            continue;
        }
        let thick = depth * scale * taper;
        let top = bottom - thick;
        for y in (top - 1.).max(0.) as usize
            ..side
                .min(pixels.len().div_ceil(stride))
                .min(bottom as usize + 1)
        {
            let py = y as f32 + 0.5;
            if py < top - 0.5 || py > bottom + 0.5 {
                continue;
            }
            let fill = (py - top + 0.5).min(bottom - py + 0.5).clamp(0., 1.);
            let grain = ((x * 73 + y * 131 + x * y * 19) % 29) as f32 / 29.;
            let shade = ((py - top) / (bottom - top).max(1.)).clamp(0., 1.).powi(2) + 0.10 * grain;
            let alpha = fill * depth.min(1.) * taper;
            let channel = |v: f32| (v * alpha).round() as u32;
            pixels[y * stride + x] = ((alpha * 255.).round() as u32) << 24
                | channel(255. - 78. * shade) << 16
                | channel(255. - 48. * shade) << 8
                | channel(255. - 21. * shade);
        }
    }
}

// Queue a refresh outside Explorer's accessibility callback.
static CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if matches!(
        event,
        EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_CREATE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_REORDER
            | EVENT_OBJECT_SELECTION
            | EVENT_OBJECT_FOCUS
            | EVENT_OBJECT_NAMECHANGE
    ) && class(h) == "SysListView32"
    {
        CHANGED.store(true, Relaxed);
        DIRTY.store(1, Relaxed);
    }
}

unsafe extern "system" fn layer_proc(h: HWND, msg: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    DefWindowProcW(h, msg, a, b)
}

struct Layer {
    h: HWND,
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

unsafe fn create_layer(def: HWND) -> Result<Layer, String> {
    let name = w("AtmosphereIconSnow");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(layer_proc),
        hInstance: GetModuleHandleW(null()),
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // A sibling of Progman's DefView can be hidden by the entire icon plane.
    // Stay inside DefView, immediately over its list, never over applications.
    let h = CreateWindowExW(
        WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE,
        name.as_ptr(),
        null(),
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        0,
        0,
        0,
        def,
        null_mut(),
        wc.hInstance,
        null_mut(),
    );
    if h.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(Layer { h })
}

struct Hook(HWINEVENTHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            UnhookWinEvent(self.0);
        }
    }
}

unsafe fn watch(list: HWND) -> Result<Hook, String> {
    let tid = GetWindowThreadProcessId(list, null_mut());
    if tid == 0 {
        return Err("桌面图标列表已失效".into());
    }
    let hook = SetWinEventHook(
        EVENT_OBJECT_CREATE,
        EVENT_OBJECT_NAMECHANGE,
        null_mut(),
        Some(changed),
        0,
        tid,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    if hook.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(Hook(hook))
}

unsafe fn track(
    def: HWND,
    list: HWND,
    view: &IFolderView2,
    pidl: *const Shell::Common::ITEMIDLIST,
) -> Result<(), String> {
    let _hook = watch(list)?;
    let layer = create_layer(def)?;
    let mut size = (0, 0);
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            DispatchMessageW(&msg);
        }
        if Instant::now() >= end {
            return Ok(());
        }
        if IsWindowVisible(list) == 0 || GetParent(list) != def || GetParent(layer.h) != def {
            return Err("桌面图标已隐藏或视图已失效".into());
        }
        if CHANGED.swap(false, Relaxed) {
            let pos = view.GetItemPosition(pidl).map_err(|e| e.to_string())?;
            let pt = POINT { x: pos.x, y: pos.y };
            let acc = accessible_list(list).map_err(|e| e.to_string())?;
            let side = icon_size(view).map_err(|e| e.to_string())?;
            let (mut pt, [width, height]) =
                bounds(list, &acc, pt, side).map_err(|e| e.to_string())?;
            let dpi = GetDpiForWindow(list);
            println!("item={width}x{height} at {},{} dpi={dpi}", pt.x, pt.y);
            pt.y -= width / 4;
            if ScreenToClient(def, &mut pt) == 0 {
                return Err("坐标转换失败".into());
            }
            if size != (width, dpi) {
                let pixels = snow_pixels(width as usize, &[7.5; 12], corner(width, dpi));
                let mut canvas =
                    ui_draw::Canvas::new(null_mut(), width, width).ok_or("雪帽画布创建失败")?;
                if !canvas.present_alpha(layer.h, &pixels) {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                size = (width, dpi);
            }
            if SetWindowPos(
                layer.h,
                HWND_TOP,
                pt.x,
                pt.y,
                width,
                width,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        if MsgWaitForMultipleObjects(0, null(), 0, 500, QS_ALLINPUT) == WAIT_FAILED {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
}

unsafe fn sample() -> Result<(), String> {
    let (def, view) = desktop_view().map_err(|e| format!("桌面视图 {e}"))?;
    let list = FindWindowExW(def, null_mut(), w("SysListView32").as_ptr(), null());
    if !matches!(class(GetParent(def)).as_str(), "Progman" | "WorkerW")
        || class(def) != "SHELLDLL_DefView"
        || IsWindowVisible(list) == 0
        || view.GetCurrentFolderFlags().map_err(|e| e.to_string())? & Shell::FWF_NOICONS.0 as u32
            != 0
        || view
            .ItemCount(Shell::SVGIO_ALLVIEW)
            .map_err(|e| e.to_string())?
            == 0
    {
        return Err("桌面没有可见的图标视图".into());
    }
    // Keep the original item's identity across reordering, never its grid slot.
    let pidl = view.Item(0).map_err(|e| e.to_string())?;
    let result = track(def, list, &view, pidl);
    CoTaskMemFree(Some(pidl.cast()));
    result
}

pub unsafe fn probe() -> Result<(), String> {
    CoInitializeEx(None, COINIT_APARTMENTTHREADED)
        .ok()
        .map_err(|e| e.to_string())?;
    let result = sample();
    CoUninitialize();
    result
}

// The twelve snow samples span the entire native item width. Height is independent.
fn sample_snow(snow: &[f32; 12], u: f32) -> f32 {
    let x = u.clamp(0., 1.) * 11.;
    let i = (x as usize).min(10);
    snow[i] + (snow[i + 1] - snow[i]) * (x - i as f32)
}

// Padding belongs only to the transparent drawing surface.
const GLOW: usize = 3;
fn shoulder(x: f32, radius: f32) -> f32 {
    let d = (radius - x.min(66. - x)).clamp(0., radius);
    radius - (radius * radius - d * d).max(0.).sqrt()
}

fn taper_at(x: f32, radius: f32) -> f32 {
    let t = ((x.min(66. - x) / radius - 0.18) / 1.65).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Default)]
struct Icon {
    origin: [f32; 2],
    extent: [f32; 2],
    pixels: [i32; 2],
    dpi: u32,
    position: POINT,
    snow: [f32; 12],
    deposited: [f32; 12],
    phase: f32,
    drops: Vec<RainHit>,
    frost: f32,
    dew: f32,
    shell_position: [i32; 2],
    dirty: bool,
}

impl Icon {
    // Keep the contact line fixed even at the top of the monitor.
    fn relief(&self) -> f32 {
        let available = (self.origin[1] * 66. / self.extent[0] - 1.) / 13.;
        available.clamp(0., 1.).min(66. / self.pixels[0] as f32)
    }

    fn surface(&self, x: f32) -> f32 {
        let r = corner(self.pixels[0], self.dpi);
        shoulder(x, r) - sample_snow(&self.snow, x / 66.) * taper_at(x, r) * self.relief()
    }

    fn full_depth(i: usize, phase: f32) -> f32 {
        let wave = 0.13 * (i as f32 * 1.6 + phase).sin() + 0.08 * (i as f32 * 2.3 - phase).cos();
        12. * (0.86 + wave + 0.07 * (i as f32 * 0.64 + phase * 3.).cos())
    }

    fn condensation_site(&self, i: usize) -> (f32, f32) {
        let k = (i as f32 * 4.63 + self.phase).sin();
        let x = 2. + i as f32 * 3. + (i as f32 * 2.21 - self.phase).cos();
        (x, k)
    }

    fn impact(&mut self, x: f32, kind: usize, slant: f32) {
        let gain = match kind {
            5..=8 | 13 => {
                if self.drops.len() < 10 {
                    self.drops.push(RainHit::new(x, kind, slant));
                    self.dirty = true;
                }
                return;
            }
            10 => 0.75,
            11 => 1.2,
            12 => 1.68,
            _ => return,
        };
        for (i, h) in self.deposited.iter_mut().enumerate() {
            let d = (i as f32 * 6. - x) / 22.;
            let amount = gain * (1. - d * d).max(0.).powi(2);
            // Spread a little snow into the native item's wider margins.
            // SnowStep still limits the visible growth rate.
            *h = (*h + amount + 0.05 * gain).min(Self::full_depth(i, self.phase));
        }
    }

    fn advance(&mut self, step: &SnowStep, (dew, frost): (f32, f32), dt: f32) {
        let mut peak = 0f32;
        for (i, h) in self.snow.iter_mut().enumerate() {
            let before = *h;
            step.apply(h, &mut self.deposited[i], Self::full_depth(i, self.phase));
            self.dirty |= before != *h;
            peak = peak.max(*h);
        }
        if !self.drops.is_empty() {
            self.drops.retain_mut(|hit| hit.advance(dt));
            self.dirty = true;
        }
        let uncovered = (1. - peak).max(0.);
        let prev_frost = self.frost;
        self.frost += (frost * uncovered - self.frost).clamp(-dt * 0.5, dt);
        let new_dew = (dew * uncovered).max(self.dew - 0.25 * dt);
        let prev_dew = self.dew;
        self.dew = (new_dew + (prev_frost - self.frost).max(0.)).min(uncovered);
        self.dirty |= self.frost != prev_frost || self.dew != prev_dew;
    }

    fn dimensions(&self) -> (usize, usize, usize) {
        let [w, h] = self.pixels.map(|v| v as usize);
        (w + 2 * GLOW, h + w / 4 + GLOW, GLOW)
    }

    #[cfg(test)]
    fn paint(&self) -> Vec<u32> {
        let mut pixels = Vec::new();
        self.paint_into(&mut pixels);
        pixels
    }
    fn paint_into(&self, pixels: &mut Vec<u32>) {
        let n = self.pixels[0] as usize;
        let scale = n as f32 / 66.;
        let r = corner(self.pixels[0], self.dpi);
        let (width, height, pad) = self.dimensions();
        pixels.clear();
        pixels.resize(width * height, 0);
        if self.snow.iter().any(|&v| v > 0.05) {
            paint_snow(
                &mut pixels[pad..],
                width,
                n,
                &self.snow.map(|v| v * self.relief()),
                r,
            );
        }
        let mut dot = |x: f32, y: f32, radius: f32, strength: f32, ice: bool| {
            let (cx, cy, r) = (
                pad as f32 + x * scale,
                (n / 4) as f32 + y * scale,
                (radius * scale).max(0.75),
            );
            let min = |c: f32| (c - r - 1.).max(0.) as usize;
            let max = |c: f32| (c + r + 1.) as usize;
            for j in min(cy)..max(cy).min(height) {
                for i in min(cx)..max(cx).min(width) {
                    let u = (i as f32 + 0.5 - cx) / r;
                    let v = (j as f32 + 0.5 - cy) / r;
                    let dist = if ice { u.abs() + v.abs() } else { u.hypot(v) };
                    let a = (strength * ((1. - dist) * r + 0.5).clamp(0., 1.) * 255.) as u32;
                    let px = &mut pixels[j * width + i];
                    if a > *px >> 24 {
                        let light = if ice || u + v < -0.35 { 238 } else { 118 };
                        *px = a << 24 | (light * a / 255) << 16 | ((light + 16) * a / 255) << 8 | a;
                    }
                }
            }
        };
        for i in 0..21 {
            let (x, k) = self.condensation_site(i);
            if self.frost > 0. {
                dot(
                    x,
                    shoulder(x, r),
                    (2.6 + k) * self.frost.sqrt(),
                    self.frost * 0.85,
                    true,
                );
            }
            if self.dew > 0. && i % 4 == 1 {
                dot(
                    x,
                    shoulder(x, r) + 0.6,
                    (2.2 + k) * self.dew.sqrt(),
                    self.dew * 0.86,
                    false,
                );
            }
        }
        // Short tapered streaks use premultiplied source-over, including on the
        // frame itself. The fine darker edge keeps the jet legible against sky.
        let mut streak = |[x, y, len, thick, angle, _, opacity, _]: [f32; 8]| {
            let cx = pad as f32 + x * scale;
            let cy = (n / 4) as f32 + y * scale;
            let rx = (0.5 * len * scale).max(1.);
            let ry = (0.5 * thick * scale).max(0.86);
            let (sin, cos) = angle.sin_cos();
            let dx = rx * cos.abs() + ry * sin.abs();
            let dy = rx * sin.abs() + ry * cos.abs();
            for j in (cy - dy).max(0.) as usize..((cy + dy).ceil() as usize).min(height) {
                for i in (cx - dx).max(0.) as usize..((cx + dx).ceil() as usize).min(width) {
                    let u = i as f32 + 0.5 - cx;
                    let v = j as f32 + 0.5 - cy;
                    let along = (cos * u + sin * v) / rx;
                    let across = (cos * v - sin * u) / ry;
                    let a = opacity * ((1. - along * along - across * across) * 1.5).clamp(0., 1.);
                    if a <= 0. {
                        continue;
                    }
                    let shade = 1. - 0.72 * ((across - 0.1) * 2.).clamp(0., 1.);
                    let px = &mut pixels[j * width + i];
                    let blend = |shift: u32, value: f32| {
                        let old = ((*px >> shift) & 255) as f32;
                        let v = old + (value - old) * a;
                        (if v < 0.5 { 0 } else { (v + 0.5) as u32 }) << shift
                    };
                    *px = blend(24, 255.)
                        | blend(16, 244. * shade)
                        | blend(8, 249. * shade)
                        | blend(0, 251. * shade);
                }
            }
        };
        // Signed arc length from the middle of the top edge. Draw only
        // touched sections, tapering both ends into the untouched glass.
        let flat = 33. - r;
        let dip = self.dpi as f32 / 96. / scale;
        let arc_end = flat + r * std::f32::consts::FRAC_PI_2;
        let down = (self.pixels[1] as f32 / scale - 2. * r).max(0.);
        let arc = |x: f32| {
            let offset = (x - 33.).abs();
            (x - 33.).signum() * (offset.min(flat) + r * ((offset - flat) / r).clamp(0., 1.).asin())
        };
        let mut glint = |center: f32, radius: f32, strength: f32| {
            if strength < 0.01 {
                return;
            }
            let count = (radius * scale).ceil().max(1.) as i32;
            for i in -count..=count {
                let u = i as f32 / (count + 1) as f32;
                let s = center + u * radius;
                let d = s.abs();
                if d > arc_end + down {
                    continue;
                }
                let bend = ((d - flat) / r).clamp(0., std::f32::consts::FRAC_PI_2);
                let x = 33. + s.signum() * (d.min(flat) + r * bend.sin());
                let y = r * (1. - bend.cos()) + (d - arc_end).max(0.);
                let angle = s.signum() * bend;
                let a = strength * (1. - u * u).powi(2);
                let span = 2.6 / scale;
                streak([x, y, span, 4.8 * dip, angle, 0., a * 0.15, 0.]);
                streak([x, y, span, 2.4 * dip, angle, 0., a, 0.]);
            }
        };
        for (i, &h) in self.snow.iter().enumerate() {
            if h > 0.05 {
                glint(arc(i as f32 * 6.), 6., 0.54 * h.min(1.));
            }
        }
        for i in 0..21 {
            let wet = if i % 4 == 1 { self.dew } else { 0. };
            glint(
                arc(self.condensation_site(i).0),
                3.5,
                self.frost.max(wet) * 0.42,
            );
        }
        for hit in &self.drops {
            let start = arc(hit.x);
            let flash = (1. - hit.age / 0.42).max(0.);
            glint(start, 5. + 5. * (1. - flash), 0.92 * flash);
            if hit.age >= 0.14 {
                let t = (hit.age - 0.14) / 1.01;
                let head = start + (start.signum() * (arc_end + down) - start) * t.powf(1.65);
                glint(head, 6., 0.88 * (1. - t.powi(3)));
            }
        }
        for hit in &self.drops {
            hit.spray(self.surface(hit.x), &mut streak);
        }
    }
}

// Share an upload only across adjacent, non-overlapping decorations. Retain
// the actual Shell positions, including free placement and gaps between icons.
#[derive(Default)]
struct Row {
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    members: Vec<(Vec<u8>, usize)>,
    pixels: Vec<u32>,
    layer: Option<Layer>,
    canvas: Option<ui_draw::Canvas>,
}

impl Row {
    fn update(
        &mut self,
        items: &mut std::collections::BTreeMap<Vec<u8>, Icon>,
        scratch: &mut Vec<u32>,
    ) -> bool {
        let fresh = self.pixels.is_empty();
        let mut changed = false;
        for (id, offset) in &self.members {
            let icon = items.get_mut(id).unwrap();
            if !icon.dirty && !fresh {
                continue;
            }
            icon.dirty = false;
            icon.paint_into(scratch);
            let (width, _, _) = icon.dimensions();
            self.pixels.resize(self.width * self.height, 0);
            for (src, dst) in scratch
                .chunks_exact(width)
                .zip(self.pixels.chunks_exact_mut(self.width))
            {
                let target = &mut dst[*offset..*offset + width];
                if target != src {
                    target.copy_from_slice(src);
                    changed = true;
                }
            }
        }
        changed
    }

    unsafe fn present(&mut self, def: HWND) -> Result<(), String> {
        if !self.pixels.iter().any(|&p| p != 0) {
            if let Some(layer) = &self.layer {
                ShowWindow(layer.h, SW_HIDE);
            }
            return Ok(());
        }
        if self.layer.is_none() {
            self.layer = Some(create_layer(def)?);
            eprintln!(
                "icon weather row {}x{} at {},{} count={}",
                self.width,
                self.height,
                self.x,
                self.y,
                self.members.len()
            );
        }
        let h = self.layer.as_ref().unwrap().h;
        // Snow and frost typically touch just the top. Keep all rows for
        // running drops, and grow the DIB as soon as a lower pixel is used.
        let half = self.height.div_ceil(2);
        let height = if self
            .canvas
            .as_ref()
            .is_some_and(|c| c.h as usize == self.height)
            || self.pixels[self.width * half..].iter().any(|&px| px != 0)
        {
            self.height
        } else {
            half
        };
        if self.canvas.as_ref().is_none_or(|c| c.h as usize != height) {
            self.canvas = ui_draw::Canvas::new(null_mut(), self.width as _, height as _);
        }
        let canvas = self.canvas.as_mut().ok_or("图标画布创建失败")?;
        if !canvas.present_alpha(h, &self.pixels[..self.width * height]) {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if IsWindowVisible(h) == 0
            && SetWindowPos(
                h,
                HWND_TOP,
                self.x,
                self.y,
                self.width as _,
                height as _,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Field {
    def: HWND,
    items: std::collections::BTreeMap<Vec<u8>, Icon>,
    flights: Vec<Option<([f32; 2], bool)>>,
    kind: usize,
    rows: Vec<Row>,
    scratch: Vec<u32>,
}

impl Field {
    pub fn visible(&self) -> bool {
        self.rows.iter().any(|row| {
            row.layer
                .as_ref()
                .is_some_and(|l| unsafe { IsWindowVisible(l.h) != 0 })
        })
    }
    fn arrange(&mut self, def: HWND) {
        let mut icons = self.items.iter().collect::<Vec<_>>();
        icons.sort_by_key(|(_, icon)| (icon.position.y, icon.position.x));
        let mut rows: Vec<Row> = Vec::new();
        for (id, icon) in icons {
            let (width, height, pad) = icon.dimensions();
            let x = icon.position.x - pad as i32;
            let y = icon.position.y - icon.pixels[0] / 4;
            // An icon's glow extends just past its cell. Interleave two
            // strips on a tight grid so neighbours never overwrite each other.
            let index = rows
                .iter()
                .enumerate()
                .rev()
                .take(2)
                .find_map(|(i, r)| {
                    let gap = x - (r.x + r.width as i32);
                    (y == r.y && height == r.height && gap >= 0 && gap <= width as i32).then_some(i)
                })
                .unwrap_or_else(|| {
                    rows.push(Row {
                        x,
                        y,
                        height,
                        ..Default::default()
                    });
                    rows.len() - 1
                });
            let row = &mut rows[index];
            let offset = (x - row.x) as usize;
            row.width = offset + width;
            row.members.push((id.clone(), offset));
        }
        // A periodic verification normally changes nothing. Retain windows,
        // DIBs and the unmodified parts of the image across those scans.
        if def == self.def {
            for (row, old) in rows.iter_mut().zip(&mut self.rows) {
                if row.x == old.x
                    && row.y == old.y
                    && row.width == old.width
                    && row.height == old.height
                    && row.members == old.members
                {
                    std::mem::swap(row, old);
                }
            }
        }
        self.def = def;
        self.rows = rows;
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn reset_flights(mut self) -> Self {
        self.flights.clear();
        self
    }
    pub fn reset_snow(&mut self) {
        for icon in self.items.values_mut() {
            icon.snow.fill(0.);
            icon.deposited.fill(0.);
            icon.dirty = true;
        }
    }
    pub fn advance(&mut self, p: &[f32; 32], dt: f32) {
        self.kind = p[12] as usize;
        let step = SnowStep::new(p, dt);
        let moisture = particles::taskbar::dew_and_frost(p);
        for icon in self.items.values_mut() {
            icon.advance(&step, moisture, dt);
        }
    }

    pub fn collide(
        &mut self,
        slot: usize,
        tip: [f32; 2],
        active: bool,
        visible: impl Fn([f32; 2]) -> bool,
    ) -> bool {
        if slot >= self.flights.len() {
            self.flights.resize(slot + 1, None);
        }
        let track = &mut self.flights[slot];
        let (prev, spent) = track.unwrap_or((tip, false));
        let dy = tip[1] - prev[1];
        let dx = tip[0] - prev[0];
        let wrapped = dy < -5. || dx.abs() > 120.;
        if spent && !wrapped {
            *track = Some((tip, true));
            return true;
        }
        *track = Some((tip, false));
        if !active || wrapped {
            return false;
        }
        for icon in self.items.values_mut() {
            let [left, top] = icon.origin;
            let [width, height] = icon.extent;
            if tip[0].max(prev[0]) < left
                || tip[0].min(prev[0]) > left + width
                || tip[1] < top - width * 0.25
                || prev[1] > top + height
            {
                continue;
            }
            let scale = width / 66.;
            let mut x = ((tip[0] - left) / scale).clamp(0., 66.);
            let mut surface = top;
            for _ in 0..2 {
                surface = top + scale * icon.surface(x);
                if dy > 0. {
                    x = (prev[0] + dx * ((surface - prev[1]) / dy).clamp(0., 1.) - left) / scale;
                }
            }
            let hit = [left + x * scale, surface];
            let crosses =
                dy > 0. && prev[1] < surface && tip[1] >= surface && (0.0..=66.).contains(&x);
            let bottom = top + height
                - scale * shoulder((tip[0] - left) / scale, corner(icon.pixels[0], icon.dpi));
            let inside =
                (left..left + width).contains(&tip[0]) && (surface..bottom).contains(&tip[1]);
            if (crosses || inside) && visible(if crosses { hit } else { tip }) {
                if crosses {
                    icon.impact(x, self.kind, dx / dy);
                }
                *track = Some((tip, true));
                return true;
            }
        }
        false
    }

    pub unsafe fn present(&mut self) {
        for row in &mut self.rows {
            if row.update(&mut self.items, &mut self.scratch)
                && let Err(e) = row.present(self.def)
            {
                row.layer = None;
                row.pixels.clear();
                eprintln!("图标特效已撤下：{e}");
            }
        }
    }
}

struct LayoutProbe {
    list: usize,
    side: i32,
    positions: Vec<(Vec<u8>, [i32; 2])>,
}

struct LayoutItem {
    id: Vec<u8>,
    position: [i32; 2],
    pt: POINT,
    pixels: [i32; 2],
}

struct Layout {
    list: usize,
    side: i32,
    count: i32,
    items: Vec<LayoutItem>,
}

// Explorer can block for hundreds of milliseconds on a large desktop. Keep
// COM, PIDL enumeration and MSAA on this worker. Only owned data crosses back.
unsafe fn read_layout(probe: Option<LayoutProbe>) -> WinResult<Option<Layout>> {
    let (def, view) = desktop_view()?;
    let list = FindWindowExW(def, null_mut(), w("SysListView32").as_ptr(), null());
    if list.is_null()
        || class(def) != "SHELLDLL_DefView"
        || !matches!(class(GetParent(def)).as_str(), "Progman" | "WorkerW")
    {
        return Err(windows::core::Error::new(E_FAIL, "无法确认桌面图标层"));
    }
    let hidden = IsWindowVisible(list) == 0
        || view.GetCurrentFolderFlags()? & Shell::FWF_NOICONS.0 as u32 != 0;
    let count = if hidden {
        0
    } else {
        view.ItemCount(Shell::SVGIO_ALLVIEW)?
    };
    let side = if count > 0 { icon_size(&view)? } else { 0 };
    if let Some(previous) = probe
        && previous.list == list as usize
        && side == previous.side
        && previous.positions.len() == count as usize
        && previous.positions.iter().all(|(id, pos)| {
            view.GetItemPosition(id.as_ptr().cast())
                .is_ok_and(|p| [p.x, p.y] == *pos)
        })
    {
        return Ok(None);
    }
    let mut layout = Layout {
        list: list as usize,
        side,
        count,
        items: Vec::new(),
    };
    if count == 0 {
        return Ok(Some(layout));
    }
    let acc = accessible_list(list)?;
    for i in 0..count {
        let Ok(pidl) = view.Item(i) else { continue };
        if pidl.is_null() {
            continue;
        }
        let id =
            std::slice::from_raw_parts(pidl.cast::<u8>(), Shell::ILGetSize(Some(pidl)) as usize)
                .to_vec();
        let pos = view.GetItemPosition(pidl);
        CoTaskMemFree(Some(pidl.cast()));
        let Ok(pos) = pos else { continue };
        let Ok((pt, pixels)) = bounds(list, &acc, POINT { x: pos.x, y: pos.y }, side) else {
            continue;
        };
        layout.items.push(LayoutItem {
            id,
            position: [pos.x, pos.y],
            pt,
            pixels,
        });
    }
    Ok(Some(layout))
}

pub(crate) struct Tracker {
    list: HWND,
    hook: Option<Hook>,
    side: i32,
    last: Option<Instant>,
    last_input: u32,
    verify_until: Instant,
    refresh: Instant,
    requests: std::sync::mpsc::Sender<Option<LayoutProbe>>,
    replies: std::sync::mpsc::Receiver<WinResult<Option<Layout>>>,
    pending: bool,
}

impl Tracker {
    pub unsafe fn new() -> Option<Self> {
        let (requests, rx) = std::sync::mpsc::channel();
        let (tx, replies) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("icon-layout".into())
            .spawn(move || {
                // The worker owns no windows or COM interfaces between requests.
                while let Ok(probe) = rx.recv() {
                    let result = CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                        .ok()
                        .and_then(|_| {
                            let layout = read_layout(probe);
                            CoUninitialize();
                            layout
                        });
                    if tx.send(result).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            list: null_mut(),
            hook: None,
            side: 0,
            last: None,
            last_input: 0,
            verify_until: Instant::now(),
            refresh: Instant::now(),
            requests,
            replies,
            pending: false,
        })
    }
    // Explorer can notify before the final rearrangement, or omit the
    // location event entirely on Ctrl+wheel. No polling of individual keys.
    unsafe fn desktop_input(&mut self) -> bool {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as _,
            ..Default::default()
        };
        if GetLastInputInfo(&mut info) == 0 || info.dwTime == self.last_input {
            return false;
        }
        self.last_input = info.dwTime;
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 || self.list.is_null() {
            return false;
        }
        let target = WindowFromPoint(pt);
        let def = GetParent(self.list);
        target == self.list || (!def.is_null() && (target == def || GetParent(target) == def))
    }

    pub unsafe fn sync(&mut self, screens: &mut [Screen], now: Instant) -> Option<Instant> {
        // One outstanding scan. A change arriving during it remains queued
        // in CHANGED, so an outdated snapshot never replaces the new layout.
        let poll = now + Duration::from_millis(16);
        if self.pending {
            use std::sync::mpsc::TryRecvError;
            match self.replies.try_recv() {
                Err(TryRecvError::Empty) => return Some(poll),
                Err(TryRecvError::Disconnected) => {
                    for s in screens {
                        *s.gpu.icons() = Field::default();
                    }
                    return None;
                }
                Ok(result) => {
                    self.pending = false;
                    match result {
                        Ok(Some(layout)) if !CHANGED.load(Relaxed) => {
                            self.apply_layout(screens, layout);
                        }
                        Ok(_) => {}
                        Err(e) => {
                            self.list = null_mut();
                            self.hook = None;
                            self.refresh = now + Duration::from_millis(750);
                            self.verify_until = now;
                            for s in screens.iter_mut() {
                                *s.gpu.icons() = Field::default();
                            }
                            eprintln!("读取桌面图标失败：{e}");
                        }
                    }
                }
            }
        }
        let event = CHANGED.load(Relaxed);
        let checking = now < self.verify_until;
        if let Some(last) = self.last {
            let due = last + Duration::from_millis(if event { 16 } else { 48 });
            if now < due {
                return (event || checking).then_some(due);
            }
        }
        let full = now >= self.refresh || (!self.list.is_null() && IsWindow(self.list) == 0);
        let input = self.desktop_input();
        if !event && !full && !checking && !input {
            return None;
        }
        self.last = Some(now);
        CHANGED.store(false, Relaxed);
        if event || input {
            self.verify_until = now + Duration::from_millis(320);
        }
        if full {
            self.refresh = now + Duration::from_secs(5);
        }
        let probe = self.probe(screens, !(event || full));
        self.pending = self.requests.send(probe).is_ok();
        self.pending.then_some(poll)
    }

    fn probe(&self, screens: &mut [Screen], check: bool) -> Option<LayoutProbe> {
        (check && self.hook.is_some() && screens.iter().all(|s| !s.layers_changed)).then(|| {
            LayoutProbe {
                list: self.list as usize,
                side: self.side,
                positions: screens
                    .iter_mut()
                    .flat_map(|s| {
                        s.gpu
                            .icons()
                            .items
                            .iter()
                            .map(|(id, icon)| (id.clone(), icon.shell_position))
                    })
                    .collect(),
            }
        })
    }

    unsafe fn apply_layout(&mut self, screens: &mut [Screen], layout: Layout) {
        let list = layout.list as HWND;
        let def = GetParent(list);
        if class(list) != "SysListView32" || class(def) != "SHELLDLL_DefView" {
            self.refresh = Instant::now();
            return;
        }
        if self.list != list || self.hook.is_none() {
            self.list = list;
            self.hook = watch(list).ok();
        }
        self.side = layout.side;
        let count = layout.count;
        let mut old = std::collections::BTreeMap::new();
        for s in screens.iter_mut() {
            let field = s.gpu.icons();
            old.append(&mut field.items);
        }
        let before = old.len();
        let mut found = 0;
        for LayoutItem {
            id,
            position,
            mut pt,
            pixels,
        } in layout.items
        {
            let Some(screen) = screens.iter_mut().find(|s| {
                let r = s.mon.rect;
                (r.left..r.right).contains(&(pt.x + pixels[0] / 2))
                    && (r.top..r.bottom).contains(&(pt.y + pixels[1] / 2))
            }) else {
                continue;
            };
            let r = screen.mon.rect;
            let dpi = GetDpiForWindow(screen.h);
            let ratio = screen.gpu.viewport[1] / (r.bottom - r.top) as f32;
            let origin = [
                (pt.x - r.left) as f32 * ratio,
                (pt.y - r.top) as f32 * ratio,
            ];
            if ScreenToClient(def, &mut pt) == 0 {
                continue;
            }
            let mut icon = old.remove(&id).unwrap_or_else(|| Icon {
                phase: (crc32fast::hash(&id) % 628) as f32 * 0.01,
                ..Default::default()
            });
            icon.shell_position = position;
            let extent = pixels.map(|v| v as f32 * ratio);
            let moved = icon.position.x != pt.x
                || icon.position.y != pt.y
                || pixels != icon.pixels
                || icon.dpi != dpi
                || icon.origin != origin
                || icon.extent != extent;
            icon.origin = origin;
            icon.extent = extent;
            icon.dpi = dpi;
            if moved {
                icon.dirty = true;
                icon.pixels = pixels;
                icon.position = pt;
            }
            screen.gpu.icons().items.insert(id, icon);
            found += 1;
        }
        for screen in screens {
            let field = screen.gpu.icons();
            field.arrange(def);
            // A paused wallpaper may not draw another frame after a move.
            field.present();
        }
        if found != before || found != count as usize {
            eprintln!("desktop icons: {found}/{count}");
        }
    }

    #[cfg(test)]
    unsafe fn read_layout(&mut self, screens: &mut [Screen], check: bool) -> WinResult<()> {
        let probe = self.probe(screens, check);
        self.requests.send(probe).unwrap();
        if let Some(layout) = self
            .replies
            .recv_timeout(Duration::from_secs(15))
            .unwrap()?
        {
            self.apply_layout(screens, layout);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon_at(y: f32) -> Icon {
        Icon {
            origin: [14., y],
            extent: [75., 83.],
            pixels: [75, 83],
            dpi: 96,
            ..Default::default()
        }
    }

    #[test]
    fn tight_rows_retain_every_icon_pixel_after_relayout() {
        let mut field = Field::default();
        for i in 0..200u8 {
            let mut icon = icon_at(120.);
            icon.position = POINT {
                x: (i as i32 % 16) * 75,
                y: (i as i32 / 16) * 108,
            };
            icon.snow.fill(0.25 + (i % 10) as f32);
            field.items.insert(vec![i], icon);
        }
        for moved in [false, true] {
            if moved {
                field.items.remove(&vec![1]);
                field.items.get_mut(&vec![3]).unwrap().position.x += 1200;
            }
            field.arrange(null_mut());
            assert!(field.rows.len() < 30);
            let mut count = 0;
            for row in &mut field.rows {
                row.update(&mut field.items, &mut field.scratch);
                assert!(!row.update(&mut field.items, &mut field.scratch));
                for (id, offset) in &row.members {
                    count += 1;
                    let icon = &field.items[id];
                    let (width, _, pad) = icon.dimensions();
                    assert_eq!(row.x + *offset as i32, icon.position.x - pad as i32);
                    assert_eq!(row.y, icon.position.y - icon.pixels[0] / 4);
                    for (want, line) in icon
                        .paint()
                        .chunks_exact(width)
                        .zip(row.pixels.chunks_exact(row.width))
                    {
                        assert_eq!(want, &line[*offset..*offset + width]);
                    }
                }
            }
            assert_eq!(count, field.items.len());
        }
    }

    #[test]
    fn reuse_icon_buffer_clears_old_weather() {
        let mut icon = icon_at(120.);
        icon.snow.fill(6.);
        let mut pixels = Vec::new();
        icon.paint_into(&mut pixels);
        let ptr = pixels.as_ptr();
        assert!(pixels.iter().any(|&x| x != 0));
        icon.snow.fill(0.);
        icon.paint_into(&mut pixels);
        assert_eq!(pixels.as_ptr(), ptr);
        assert!(pixels.iter().all(|&x| x == 0));
    }

    #[test]
    fn weather_frame_only_marks_contact_and_fades_while_rain_continues() {
        for n in [18, 53, 59, 88, 135, 282] {
            let mut icon = Icon {
                pixels: [n, n + 8],
                extent: [n as f32, n as f32 + 8.],
                ..icon_at(120.)
            };
            let (width, height, pad) = icon.dimensions();
            let y = n as usize / 4;
            let p = crate::depth_demo_params("rain", 0.);
            icon.advance(&SnowStep::new(&p, 0.4), (0., 0.), 0.4);
            assert!(icon.paint().iter().all(|&p| p == 0));
            icon.impact(21., 6, 0.);
            let px = icon.paint();
            assert_eq!(px.len(), width * height);
            assert!(px[y * width..(y + 2) * width].iter().any(|&v| v != 0));
            assert!(
                px.chunks_exact(width)
                    .all(|row| row[pad + n as usize * 2 / 3..].iter().all(|&v| v == 0))
            );
            assert!(px[(y + n as usize / 2) * width..].iter().all(|&v| v == 0));
            icon.advance(&SnowStep::new(&p, 1.2), (0., 0.), 1.2);
            assert!(icon.paint().iter().all(|&p| p == 0));
        }
    }

    #[test]
    #[ignore = "Read-only Explorer layout probe with a hidden test renderer"]
    fn desktop_layout_refresh() {
        unsafe {
            let mut tracker = Tracker::new().unwrap();
            let mon = monitors()
                .into_iter()
                .find(|m| m.rect.left == 0 && m.rect.top == 0)
                .unwrap();
            let r = mon.rect;
            let h = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                r.right,
                r.bottom,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!h.is_null());
            let mut screens = [Screen {
                h,
                mon,
                gpu: gpu::Renderer::new(h, r.right as u32, r.bottom as u32).unwrap(),
                thumbs: Rc::default(),
                wallpaper: Default::default(),
                layers_changed: false,
                frames: 0,
                t: 0.,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: String::new(),
                sim: Simulation::default(),
            }];
            tracker.read_layout(&mut screens, false).unwrap();
            let items = &screens[0].gpu.icons().items;
            println!("Desktop items: {}", items.len());
            let (id, icon) = items.first_key_value().expect("visible desktop icon");
            let id = id.clone();
            let expected = (icon.origin, icon.extent, icon.pixels);
            for item in items.values() {
                println!(
                    "item {}x{} at {},{}",
                    item.pixels[0], item.pixels[1], item.position.x, item.position.y
                );
            }
            for probe in [false, true] {
                let mut samples = Vec::new();
                for _ in 0..20 {
                    let begin = Instant::now();
                    tracker.read_layout(&mut screens, probe).unwrap();
                    samples.push(begin.elapsed());
                }
                samples.sort();
                println!(
                    "probe={probe} median={:?} p95={:?}",
                    samples[10], samples[18]
                );
            }
            // Simulate stale dimensions and coordinates only in our private
            // collision data. Never move or resize any shell item.
            for resize in [false, true] {
                let icon = screens[0].gpu.icons().items.get_mut(&id).unwrap();
                if resize {
                    tracker.side += 8;
                    icon.extent[0] += 8.;
                    icon.pixels[0] += 8;
                    icon.pixels[1] += 8;
                } else {
                    icon.shell_position[0] += 150;
                    icon.origin[0] += 150.;
                }
                tracker.read_layout(&mut screens, true).unwrap();
                let icon = &screens[0].gpu.icons().items[&id];
                assert_eq!((icon.origin, icon.extent, icon.pixels), expected);
                assert!(
                    screens[0]
                        .gpu
                        .icons()
                        .rows
                        .iter()
                        .all(|row| row.layer.is_none())
                );
            }
        }
    }

    #[test]
    fn shell_mask_includes_native_label_and_excludes_grid_spacing() {
        let mut field = Field {
            kind: 12,
            ..Default::default()
        };
        field.items.insert(vec![0], icon_at(203.));
        for (i, x) in [13., 14.5, 38., 88.5, 90.].into_iter().enumerate() {
            assert!(!field.collide(i, [x, 185.], true, |_| true));
            assert_eq!(
                field.collide(i, [x, 220.], true, |_| true),
                (14.0..89.).contains(&x)
            );
        }
        assert!(field.collide(5, [38., 283.], true, |_| true));
        assert!(!field.collide(7, [38., 286.], true, |_| true));
        assert!(!field.collide(8, [14.1, 285.9], true, |_| true));
        assert!(!field.collide(9, [38., 290.], true, |_| true));
        assert!(field.collide(6, [38., 222.], true, |_| true));
        let snow = field.items[&vec![0]].deposited;
        assert!(snow.iter().any(|&h| h > 0.));
        assert!(field.collide(6, [38., 345.], true, |_| true));
        assert!(!field.collide(6, [38., 155.], true, |_| true));
        assert!(!field.collide(6, [38., 212.], true, |_| false));
        assert_eq!(field.items[&vec![0]].deposited, snow);
    }

    #[test]
    fn contact_line_is_fixed_across_snow_depths_and_icon_sizes() {
        for side in [32, 48, 66, 123, 256] {
            let thin = cap(side, &[3.; 12]);
            let uneven = cap(side, &[8., 7., 5., 10., 8., 12., 6., 10., 7., 5., 7., 6.]);
            let end = |pixels: &[u32], x: usize| {
                pixels.chunks_exact(side).rposition(|row| row[x] >> 24 != 0)
            };
            let base = end(&thin, side / 2);
            for x in side / 4..side * 3 / 4 {
                assert_eq!(end(&thin, x), base);
                assert_eq!(end(&uneven, x), base);
            }
            assert_eq!(base, Some(side / 4 - 1));
            assert_eq!(end(&uneven, side / 10), base);
        }
    }

    #[test]
    fn large_icons_keep_full_width_and_limited_vertical_relief() {
        let mut icon = icon_at(198.);
        icon.pixels = [123, 146];
        icon.extent = [123., 146.];
        icon.snow.fill(13.);
        let pixels = icon.paint();
        let w = icon.dimensions().0;
        let center = pixels
            .chunks_exact(w)
            .map(|row| row[w / 2])
            .collect::<Vec<_>>();
        let start = center.iter().position(|&px| px != 0).unwrap();
        let end = center.iter().rposition(|&px| px != 0).unwrap();
        assert_eq!(start, 123 / 4 - 13);
        assert!(end <= 123 / 4 + 3, "{start}..{end}");
        for x in [10, 112] {
            assert!(pixels.chunks_exact(w).any(|row| row[GLOW + x] != 0));
        }
    }

    #[test]
    fn snow_keeps_shape_when_moved_and_scales_to_top_row() {
        let mut icon = icon_at(203.);
        assert!(icon.paint().iter().all(|&v| v == 0));
        icon.impact(24., 9, 0.);
        assert!(icon.paint().iter().all(|&v| v == 0));
        for _ in 0..50 {
            icon.impact(24., 12, 0.);
        }
        let mut p = crate::depth_demo_params("snow", 0.);
        p[11] = 1.;
        p[12] = 12.;
        icon.advance(&SnowStep::new(&p, 150.), (0., 0.), 150.);
        let full = icon.paint();
        icon.origin[1] = 7.;
        let top = icon.paint();
        let cutoff = (75 / 4 - 7) * icon.dimensions().0;
        assert!(top[..cutoff].iter().all(|&v| v == 0));
        assert!(top[cutoff..].iter().any(|&v| v != 0));
        icon.origin[1] = 301.;
        assert_eq!(icon.paint(), full);
        icon.advance(&SnowStep::new(&[0.; 32], 1.), (0., 1.), 1.);
        assert_eq!(icon.paint(), full);
        p[11] = 0.;
        p[12] = 0.;
        p[27] = 1.;
        icon.advance(&SnowStep::new(&p, 120.), (0., 0.), 120.);
        assert!(icon.paint().iter().all(|&v| v == 0));
    }

    #[test]
    fn settled_wallpaper_builds_from_zero_and_only_resets_on_scene_change() {
        let mut sim = crate::Simulation::default();
        sim.tick(&crate::Scene::preset(15), &crate::Config::default(), 0.);
        let mut field = Field::default();
        field.items.insert(vec![0], icon_at(105.));
        field.advance(&sim.params, 0.);
        assert_eq!(field.items[&vec![0]].snow, [0.; 12]);
        field.advance(&sim.params, 75.);
        let half = field.items[&vec![0]].snow;
        field = field.reset_flights();
        field.advance(&sim.params, 0.);
        assert_eq!(field.items[&vec![0]].snow, half);
        field.advance(&sim.params, 75.);
        let full = field.items[&vec![0]].snow;
        assert!(full.iter().all(|&h| h > 7.));
        assert_eq!(half.map(|h| h * 2.), full);
        field.advance(&sim.params, 180.);
        assert_eq!(field.items[&vec![0]].snow, full);
        field.reset_snow();
        assert_eq!(field.items[&vec![0]].snow, [0.; 12]);
        assert_eq!(field.items[&vec![0]].deposited, [0.; 12]);
    }

    #[test]
    #[ignore = "Simulate the desktop icon column against the built-in scene depths"]
    fn foreground_snow_on_desktop_icons() {
        use crate::depth::DepthMap;
        for scene in &crate::pack::BUILTINS {
            let (m, _) = crate::pack::parse(scene.bytes).unwrap();
            let layers = crate::pack::depth_attachments(scene.bytes, &m);
            let clear = layers[0].map(|(blob, crc)| DepthMap::parse(blob, crc).unwrap());
            let snow = layers[3].map(|(blob, crc)| DepthMap::parse(blob, crc).unwrap());
            let mut w = particles::Weather::default();
            w.scene_scale = clear.as_ref().map_or(1., DepthMap::particle_scale);
            w.scene_far_start = clear.as_ref().map_or(30., DepthMap::weather_far_start);
            w.spatial_distribution = clear.is_some();
            w.distribution_v2 = clear.is_some();
            w.perceptual_density = u8::from(clear.is_some());
            w.set_taskbar_top(Some(1392.));
            for i in 0..7 {
                let mut icon = icon_at(5. + 113. * i as f32);
                icon.origin[0] = 0.;
                w.icons.items.insert(vec![i], icon);
            }
            let depths = |w: &particles::Weather| {
                let caps = w
                    .icons
                    .items
                    .values()
                    .map(|c| c.snow.iter().sum::<f32>())
                    .sum::<f32>();
                (caps / (7. * 12.), w.taskbar_snow_depth())
            };
            let mut p = crate::depth_demo_params("snow", 0.);
            p[11] = 1.;
            p[12] = 12.;
            p[13] = 3.;
            p[14] = 2.1;
            p[27] = 0.08;
            for frame in 0..=2700 {
                p[2] = frame as f32 / 15.;
                w.update_with_depth(&p, [3440., 1440.], snow.as_ref());
                if matches!(frame, 0 | 450 | 1800 | 2700) {
                    let (icons, bar) = depths(&w);
                    println!("{} {}s icons {icons:.2} bar {bar:.2}", scene.id, p[2]);
                    match frame {
                        0 => assert_eq!((icons, bar), (0., 0.)),
                        450 => assert!((0.1..2.5).contains(&icons) && (0.1..3.).contains(&bar)),
                        1800 => assert!((4.0..9.).contains(&icons) && (5.0..11.).contains(&bar)),
                        _ => assert!(icons > 8. && bar > 10.),
                    }
                }
            }
            assert!(
                w.icons
                    .items
                    .values()
                    .all(|c| c.snow.iter().any(|&h| h > 0.))
            );
            let mut sim = crate::Simulation::default();
            sim.tick(&crate::Scene::preset(1), &crate::Config::default(), 0.);
            let mut thaw = sim.params;
            let mut previous = depths(&w);
            for frame in 1..=2700 {
                thaw[2] = 180. + frame as f32 / 15.;
                w.update_with_depth(&thaw, [3440., 1440.], clear.as_ref());
                let (icons, bar) = depths(&w);
                assert!(icons <= previous.0 && bar <= previous.1);
                previous = (icons, bar);
                if frame == 450 {
                    assert!(icons > 0. && bar > 0.);
                }
                if previous == (0., 0.) {
                    assert!(frame > 450);
                    println!("{} thawed in {:.1}s", scene.id, thaw[2] - 180.);
                    break;
                }
            }
            assert_eq!(previous, (0., 0.));
            if scene.id == "lighthouse-coast" {
                // Preset 17 is a blizzard over the medium ground layer.
                let mid = layers[2].map(|(blob, crc)| DepthMap::parse(blob, crc).unwrap());
                let mut sim = crate::Simulation::default();
                sim.tick(&crate::Scene::preset(16), &crate::Config::default(), 0.);
                let mut p = sim.params;
                assert_eq!((p[11], p[12]), (0.5, 12.));
                for frame in 0..=2700 {
                    p[2] = thaw[2] + frame as f32 / 15.;
                    w.update_with_depth(&p, [3440., 1440.], mid.as_ref());
                    if matches!(frame, 1125 | 1800 | 2700) {
                        let (icons, bar) = depths(&w);
                        println!("preset 17 {}s icons {icons:.2} bar {bar:.2}", frame / 15);
                        assert!(icons <= 5.2 && bar <= 6.6);
                    }
                }
                let (icons, bar) = depths(&w);
                assert!(icons > 4.8 && bar > 6.);
            }
        }
    }

    #[test]
    fn all_seven_shell_boxes_receive_weather_from_the_live_particle_path() {
        for mode in ["snow", "rain"] {
            let mut weather = particles::Weather::default();
            for i in 0..7 {
                weather
                    .icons
                    .items
                    .insert(vec![i], icon_at(7. + 98. * i as f32));
            }
            let mut seen = [false; 7];
            for frame in 0..1800 {
                let mut p = crate::depth_demo_params(mode, frame as f32 / 30.);
                if mode == "snow" {
                    p[11] = 1.;
                    p[12] = 12.;
                    p[13] = 3.;
                    p[14] = 2.1;
                }
                weather.update_with_depth(&p, [1280., 720.], None);
                for (key, icon) in &weather.icons.items {
                    seen[key[0] as usize] |=
                        !icon.drops.is_empty() || icon.snow.iter().any(|&h| h > 0.);
                }
                if seen.iter().all(|&hit| hit) {
                    break;
                }
            }
            assert!(seen.iter().all(|&hit| hit), "{mode} {seen:?}");
        }
    }

    #[test]
    fn rain_spray_clears_and_runs_down_the_rounded_frame() {
        let mut icon = icon_at(200.);
        let dry = icon.paint();
        let w = icon.dimensions().0;
        icon.impact(24., 6, 0.);
        let step = SnowStep::new(&[0.; 32], 0.);
        icon.advance(&step, (0., 0.), 0.075);
        let spray = icon.paint();
        assert_ne!(&spray[..w * 16], &dry[..w * 16]);
        icon.advance(&step, (0., 0.), 0.86);
        let wet = icon.paint();
        assert_eq!(&wet[..w * 14], &dry[..w * 14]);
        let mut side = false;
        for (i, (a, b)) in wet.iter().zip(&dry).enumerate() {
            if i / w > 75 / 4 + 40 && a != b {
                assert!(i % w <= GLOW + 1);
                side = true;
            }
        }
        assert!(side);
        icon.advance(&step, (0., 0.), 0.3);
        assert_eq!(dry, icon.paint());
    }

    #[test]
    #[ignore = "Actual lighthouse rain and three columns of desktop icons at native resolution"]
    fn foreground_rain_on_desktop_icons() {
        let map = crate::real_lighthouse_depth();
        let mut w = particles::Weather::default();
        w.scene_scale = map.particle_scale();
        w.scene_far_start = map.weather_far_start();
        w.spatial_distribution = true;
        w.distribution_v2 = true;
        w.perceptual_density = 1;
        w.set_taskbar_top(Some(1392.));
        // Compare uninterrupted vertical shadows with staggered icons in
        // the same shower. No changes to trajectories or impact probability.
        for i in 0..7 {
            for (col, x) in [0., 480., 960. + 130. * (i % 2) as f32]
                .into_iter()
                .enumerate()
            {
                let mut icon = icon_at(5. + 113. * i as f32);
                icon.origin[0] = x;
                w.icons.items.insert(vec![i, col as u8], icon);
            }
        }
        let mut scene = crate::Scene::preset(16);
        scene.kind = 7;
        scene.weather_override = true;
        let mut sim = crate::Simulation::default();
        sim.tick(&scene, &crate::Config::default(), 0.);
        let mut p = sim.params;
        let mut hits = [[0; 7]; 3];
        let mut spray = 0;
        for frame in 0..3600 {
            p[2] = frame as f32 / 60.;
            w.update_with_depth(&p, [3440., 1440.], Some(&map));
            for (key, icon) in &w.icons.items {
                hits[key[1] as usize][key[0] as usize] +=
                    icon.drops.iter().filter(|d| d.age == 0.).count();
            }
            spray += usize::from(w.batch.iter().any(|s| s[5] == -16. && s[1] < 1389.));
        }
        println!("lighthouse 60s top hits {hits:?} taskbar spray frames {spray}/3600");
        assert!(hits.iter().flatten().all(|&h| h > 0) && spray > 0);
    }

    #[test]
    fn ice_thaws_into_dew_and_drops_evaporate() {
        let mut icon = icon_at(105.);
        let dry = SnowStep::new(&[0.; 32], 1.);
        icon.advance(&dry, (0., 1.), 1.);
        let ice = icon.paint();
        assert!(ice.iter().any(|&v| v != 0));
        icon.advance(&dry, (0., 0.), 2.);
        assert!(icon.dew > 0. && icon.frost == 0.);
        assert_ne!(ice, icon.paint());
        icon.impact(33., 6, 0.);
        assert!(!icon.drops.is_empty());
        icon.advance(&dry, (0., 0.), 5.);
        assert!(icon.paint().iter().all(|&v| v == 0));
    }

    #[test]
    fn selection_corners_follow_dpi_independently_of_icon_zoom() {
        for width in [48, 75, 128, 256] {
            let scale = width as f32 / 66.;
            let r = corner(width, 96);
            assert!((shoulder(0., r) * scale - 3.).abs() < 0.001);
            assert!((shoulder(66., r) * scale - 3.).abs() < 0.001);
            assert!((corner(width, 144) * scale - 4.5).abs() < 0.001);
            assert_eq!(shoulder(4. / scale, r), 0.);
            assert_eq!(shoulder(66. - 4. / scale, r), 0.);
        }
    }

    #[test]
    fn only_the_snow_strip_has_visible_pixels() {
        for side in [16, 32, 48, 64, 96, 256] {
            let snow = cap(side, &[7.5; 12]);
            assert!(snow[(side / 4 - 1) * side + side / 2] >> 24 > 128);
            assert!(snow[side / 2 * side..].iter().all(|&p| p == 0));
            for row in snow.chunks_exact(side) {
                assert_eq!((row[0], row[side - 1]), (0, 0));
                for &p in row {
                    for shift in [0, 8, 16] {
                        assert!((p >> shift) & 255 <= p >> 24, "non-premultiplied alpha");
                    }
                }
            }
        }
    }
}
