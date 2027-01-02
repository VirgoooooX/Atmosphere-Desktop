//! Read-only, per-monitor Windows wallpaper. Paths never leave this module.
use crate::{Screen, gpu, model::Config, pack, ui, wake_device};
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::{Interface, PCWSTR, PWSTR},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
type Rect = [i32; 4];
type Image = (u32, u32, Vec<u8>);
static CHANGE: AtomicU64 = AtomicU64::new(1);
static VERSION: AtomicU64 = AtomicU64::new(1);
static COVERS: Mutex<Vec<(u64, Vec<u8>)>> = Mutex::new(Vec::new());
pub fn changed() {
    CHANGE.fetch_add(1, Ordering::Relaxed);
}
pub fn cover(rev: u64) -> Option<Vec<u8>> {
    COVERS
        .lock()
        .ok()?
        .iter()
        .find(|(n, _)| *n == rev)
        .map(|x| x.1.clone())
}

#[cfg(test)]
pub fn test_cover(bytes: &[u8]) -> State {
    let mut state = State::default();
    state.version = VERSION.fetch_add(1, Ordering::Relaxed);
    COVERS.lock().unwrap().push((state.version, bytes.to_vec()));
    state
}

#[derive(Clone, PartialEq)]
struct Stamp {
    file: Option<(PathBuf, u64, SystemTime)>,
    color: u32,
    position: i32,
    device: String,
    rect: Rect,
    desktop: Rect,
}
struct TaskString(PWSTR);
impl Drop for TaskString {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) }
    }
}
struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
// An original may have been moved after Windows transcoded it. Never reuse
// a historical photo unless Windows independently identifies the exact source.
unsafe fn verified_cache(name: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::*;
    let key = crate::w(r"Control Panel\Desktop");
    let read = |value: &str, kind: u32| {
        let mut buf = vec![0u16; 32768];
        let mut len = (buf.len() * 2) as u32;
        let code = RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            crate::w(value).as_ptr(),
            kind,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        );
        if code != 0 || len % 2 != 0 {
            return None;
        }
        buf.truncate(len as usize / 2);
        Some(buf)
    };
    let source = crate::w(name);
    if read("Wallpaper", RRF_RT_REG_SZ)? != source {
        return None;
    }
    let history = read("TranscodedImageCache", RRF_RT_REG_BINARY)?;
    // Windows stores a 24-byte binary header before the UTF-16 path.
    if !history.get(12..)?.starts_with(&source) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join(r"Microsoft\Windows\Themes\TranscodedWallpaper"),
    )
}
unsafe fn query(api: &IDesktopWallpaper, rect: Rect, desktop: Rect, one: bool) -> Option<Stamp> {
    for i in 0..api.GetMonitorDevicePathCount().ok()? {
        let Ok(dev) = api.GetMonitorDevicePathAt(i) else {
            continue;
        };
        let dev = TaskString(dev);
        if dev.0.is_null() {
            continue;
        }
        let id = PCWSTR(dev.0.0);
        let Ok(r) = api.GetMonitorRECT(id) else {
            continue;
        };
        #[cfg(test)]
        eprintln!(
            "COM {:?}, native {:?}",
            [r.left, r.top, r.right, r.bottom],
            rect
        );
        if [r.left, r.top, r.right, r.bottom] != rect {
            continue;
        }
        let mut p = PWSTR::null();
        let hr = (api.vtable().GetWallpaper)(api.as_raw(), id, &mut p);
        let path = TaskString(p);
        #[cfg(test)]
        eprintln!(
            "GetWallpaper result {}, null={}, status={:?},position={:?}",
            hr.0,
            p.is_null(),
            api.GetStatus(),
            api.GetPosition()
        );
        if hr.0 != 0 || p.is_null() {
            return None;
        }
        let name = path.0.to_string().ok()?;
        let file = if name.is_empty() {
            if api.GetStatus().ok()?.0 & DSS_SLIDESHOW.0 != 0 {
                return None;
            }
            None
        } else {
            let mut p = PathBuf::from(&name);
            if one
                && matches!(p.try_exists(), Ok(false))
                && api.GetStatus().ok()?.0 & DSS_SLIDESHOW.0 == 0
            {
                p = verified_cache(&name)?;
            }
            Some(file_stamp(p)?)
        };
        return Some(Stamp {
            file,
            color: api.GetBackgroundColor().ok()?.0,
            position: api.GetPosition().ok()?.0,
            device: id.to_string().ok()?,
            rect,
            desktop,
        });
    }
    None
}
fn file_stamp(p: PathBuf) -> Option<(PathBuf, u64, SystemTime)> {
    #[cfg(test)]
    eprintln!("file exists {}", p.exists());
    let meta = p.metadata().ok()?;
    if !meta.is_file() || meta.len() > 128 << 20 {
        return None;
    }
    Some((p, meta.len(), meta.modified().ok()?))
}
unsafe fn single(rect: Rect) -> Option<Stamp> {
    use windows_sys::Win32::{
        Graphics::Gdi::{COLOR_DESKTOP, GetSysColor},
        UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW},
    };
    let mut buf = [0u16; 32768];
    if SystemParametersInfoW(
        SPI_GETDESKWALLPAPER,
        buf.len() as _,
        buf.as_mut_ptr().cast(),
        0,
    ) == 0
    {
        return None;
    }
    let path = String::from_utf16(&buf[..buf.iter().position(|c| *c == 0)?]).ok()?;
    Some(Stamp {
        file: Some(file_stamp(path.into())?),
        color: GetSysColor(COLOR_DESKTOP),
        position: 4,
        device: String::new(),
        rect,
        desktop: rect,
    })
}

fn layout(st: &Stamp, image: Option<&Image>) -> Option<Image> {
    let [l, t, r, b] = st.rect;
    let (w, h) = ((r - l) as u32, (b - t) as u32);
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w as u64 * h as u64 > 36_000_000 {
        return None;
    }
    let mut bg = st.color.to_le_bytes();
    bg[3] = 255;
    let mut out = bg.repeat((w * h) as usize);
    if let Some((sw, sh, pixels)) = image {
        let (sw, sh) = (*sw, *sh);
        let [x, y, right, bottom] = if st.position == 5 {
            st.desktop
        } else {
            st.rect
        };
        let (dw, dh) = ((right - x) as f64, (bottom - y) as f64);
        let (sx, sy) = (dw / sw as f64, dh / sh as f64);
        let (sx, sy) = match st.position {
            0 | 1 => (1., 1.),
            2 => (sx, sy),
            3 => (sx.min(sy), sx.min(sy)),
            4 | 5 => (sx.max(sy), sx.max(sy)),
            _ => return None,
        };
        let axis = |n: u32, start: i32, origin: i32, len: f64, src: u32, scale: f64| {
            let offset = ((len - src as f64 * scale) * 0.5).round();
            (0..n)
                .map(|i| {
                    let value = start + i as i32;
                    if st.position == 1 {
                        return Some((value.rem_euclid(src as i32) as usize, 0., 0usize));
                    }
                    let pos = ((value - origin) as f64 + 0.5 - offset) / scale;
                    if pos < 0. || pos >= src as f64 {
                        return None;
                    }
                    let a = (pos - 0.5).max(0.);
                    let i = a as usize;
                    Some((i, a.fract() as f32, usize::from(i + 1 < src as usize)))
                })
                .collect::<Vec<_>>()
        };
        let xs = axis(w, l, x, dw, sw, sx);
        let ys = axis(h, t, y, dh, sh, sy);
        for (j, row) in out.chunks_exact_mut(w as usize * 4).enumerate() {
            let Some((y, fy, dy)) = ys[j] else { continue };
            for (pixel, &p) in row.chunks_exact_mut(4).zip(&xs) {
                let Some((x, fx, dx)) = p else { continue };
                let a = (y * sw as usize + x) * 4;
                let b = a + dy * sw as usize * 4;
                let channel = |k| {
                    let lerp = |i: usize| {
                        pixels[i + k] as f32 * (1. - fx) + pixels[i + k + dx * 4] as f32 * fx
                    };
                    lerp(a) * (1. - fy) + lerp(b) * fy
                };
                let alpha = channel(3) / 255.;
                for k in 0..3 {
                    pixel[k] = (channel(k) * alpha + bg[k] as f32 * (1. - alpha)).round() as u8;
                }
            }
        }
    }
    Some((w, h, out))
}
struct Frame {
    stamp: Stamp,
    image: Image,
    thumb: Vec<u8>,
}
unsafe fn upload(
    renderer: &gpu::Renderer,
    version: u64,
    image: &Image,
) -> Result<gpu::Layers, String> {
    let mut b = gpu::SceneUpload::new(7, 1., "跟随系统壁纸".into());
    b.bind_meta(&gpu::SceneMeta {
        source_key: (usize::MAX, version as u32),
        scene_id: pack::SYSTEM.into(),
        rules: crate::model::SeasonRules {
            modern: true,
            snow_mask: 0,
            has_winter: false,
            ..Default::default()
        },
        ..Default::default()
    });
    b.layer(renderer, 0, image.0, image.1, &image.2)?;
    b.finish(renderer, Default::default())
}
fn compose(stamp: Stamp, cache: &mut Option<(PathBuf, Image)>) -> Option<Frame> {
    let src = if let Some((path, len, mtime)) = &stamp.file {
        if cache.as_ref().is_none_or(|v| v.0 != *path) {
            *cache = None;
            let data = crate::model::read_package(path.to_str()?).ok()?;
            if data.len() as u64 != *len || path.metadata().ok()?.modified().ok()? != *mtime {
                return None;
            }
            *cache = Some((path.clone(), pack::desktop_image(&data).ok()?));
        }
        cache.as_ref().map(|v| &v.1)
    } else {
        None
    };
    let image = layout(&stamp, src)?;
    let (w, h, p) = &image;
    let scale = (480. / *w as f32).min(300. / *h as f32).min(1.);
    let (tw, th) = (
        (*w as f32 * scale).max(1.) as u32,
        (*h as f32 * scale).max(1.) as u32,
    );
    let thumb =
        pack::encode_rgba(tw, th, &pack::downscale_rgba_bilinear(p, *w, *h, tw, th)).ok()?;
    Some(Frame {
        stamp,
        image,
        thumb,
    })
}

#[derive(Default)]
pub struct State {
    pub cached: Option<ui::PreparedScene>,
    pub version: u64,
    pub failed: bool,
    pub fallback: bool,
    stamp: Option<Stamp>,
}
impl State {
    fn clear(&mut self) {
        self.cached = None;
        self.stamp = None;
        if self.version != 0 {
            if let Ok(mut covers) = COVERS.lock() {
                covers.retain(|x| x.0 != self.version)
            }
            self.version = 0;
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.clear()
    }
}
impl Screen {
    pub fn uses_system(&self, cfg: &Config) -> bool {
        cfg.scene(&self.mon.id).package == pack::SYSTEM || self.wallpaper.fallback
    }
}
type Targets = Vec<(usize, String, Rect, String)>;
#[derive(Default)]
pub struct Sync {
    targets: Targets,
    generation: u64,
    due: Option<Instant>,
    rx: Option<mpsc::Receiver<(usize, Option<Frame>)>>,
    force: bool,
}
impl Sync {
    pub unsafe fn poll(
        &mut self,
        list: &mut [Screen],
        cfg: &Config,
        panel: &mut ui::Panel,
        visible: bool,
        active: &[bool],
        next: &mut Instant,
    ) -> bool {
        let now = Instant::now();
        let mut targets = vec![];
        let mut bounds = [0; 4];
        for (i, s) in list.iter_mut().enumerate() {
            let r = s.mon.rect;
            let rect = [r.left, r.top, r.right, r.bottom];
            for k in 0..4 {
                bounds[k] = if k < 2 {
                    bounds[k].min(rect[k])
                } else {
                    bounds[k].max(rect[k])
                }
            }
            if visible || s.uses_system(cfg) && active[i] {
                targets.push((
                    i,
                    s.mon.id.clone(),
                    rect,
                    cfg.scene(&s.mon.id).package.clone(),
                ));
            } else if !s.uses_system(cfg) || !s.gpu.scene_resident() {
                s.wallpaper.clear();
            }
        }
        let generation = CHANGE.load(Ordering::Relaxed);
        if targets != self.targets || generation != self.generation {
            let force = generation != self.generation;
            self.force |= force;
            self.generation = generation;
            self.targets = targets;
            self.rx = None;
            self.due = Some(now + Duration::from_millis(if force { 150 } else { 0 }));
        }
        if self.targets.is_empty() {
            return false;
        }
        if self.rx.is_none() && self.due.is_none_or(|d| now >= d) {
            let (tx, rx) = mpsc::sync_channel(1);
            self.rx = Some(rx);
            let tasks: Vec<_> = self
                .targets
                .iter()
                .map(|(i, _, r, _)| {
                    (
                        *i,
                        *r,
                        if self.force {
                            None
                        } else {
                            list[*i].wallpaper.stamp.clone()
                        },
                    )
                })
                .collect();
            self.force = false;
            let one = list.len() == 1;
            self.due = Some(now + Duration::from_secs(30));
            panel.worker.wallpaper(move || {
                let _com = CoInitializeEx(None, COINIT_MULTITHREADED)
                    .is_ok()
                    .then(|| Com);
                let api =
                    CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
                        .ok();
                let mut cache = None;
                for (i, rect, prior) in tasks {
                    if generation != CHANGE.load(Ordering::Relaxed) {
                        return;
                    }
                    let stamp = match &api {
                        Some(a) => query(a, rect, bounds, one),
                        None if one => single(rect),
                        _ => None,
                    };
                    if stamp.is_some() && prior == stamp {
                        continue;
                    }
                    let frame = stamp.and_then(|v| compose(v, &mut cache));
                    if tx.send((i, frame)).is_err() {
                        break;
                    }
                }
            });
        }
        *next = (*next).min(self.due.unwrap());
        let Some(rx) = &self.rx else { return false };
        *next = (*next).min(now + Duration::from_millis(16));
        let (i, frame) = match rx.try_recv() {
            Ok(msg) => msg,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => {
                self.rx = None;
                return false;
            }
        };
        let version = VERSION.fetch_add(1, Ordering::Relaxed);
        let result = frame.and_then(|f| {
            if list[i].gpu.device_key() == 0 {
                wake_device(list, i).ok()?
            }
            let layers = upload(&list[i].gpu, version, &f.image).ok()?;
            Some((f, layers))
        });
        let s = &mut list[i];
        if let Some((f, layers)) = result {
            let mut covers = COVERS.lock().unwrap();
            covers.retain(|x| x.0 != s.wallpaper.version);
            covers.push((version, f.thumb));
            drop(covers);
            s.wallpaper.version = version;
            s.wallpaper.failed = false;
            s.wallpaper.stamp = Some(f.stamp);
            s.wallpaper.cached = Some((layers.clone(), Default::default()));
            if s.uses_system(cfg) {
                s.gpu.layers = layers;
                s.thumbs = Default::default();
                s.layers_changed = true;
                s.last = None;
            }
            if i == panel.index {
                panel.system_updated(s);
            }
        } else {
            s.wallpaper.stamp = None;
            if s.wallpaper.failed || s.wallpaper.cached.is_none() {
                if s.uses_system(cfg) {
                    ShowWindow(s.h, SW_HIDE);
                    s.gpu.park_scene();
                }
                s.wallpaper.clear();
                if i == panel.index {
                    panel.system_updated(s);
                }
            }
            s.wallpaper.failed = true;
            self.due = Some(now + Duration::from_secs(4));
        }
        panel.invalidate();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "read-only Windows wallpaper probe"]
    fn actual_monitors() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let _guard = Com;
            let api: IDesktopWallpaper =
                CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).unwrap();
            use windows_sys::Win32::UI::HiDpi::*;
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let monitors = crate::desktop::monitors();
            assert!(!monitors.is_empty());
            let one = monitors.len() == 1;
            for m in monitors {
                let r = m.rect;
                let rect = [r.left, r.top, r.right, r.bottom];
                if let Some(st) = query(&api, rect, rect, one) {
                    eprintln!(
                        "monitor {rect:?}, image={},position={}",
                        st.file.is_some(),
                        st.position
                    );
                    assert!(compose(st, &mut None).is_some());
                } else {
                    panic!("monitor {rect:?} unavailable");
                }
            }
        }
    }
    #[test]
    #[ignore = "requires D3D11, hidden window, synthetic wallpaper only"]
    fn system_wallpaper_d3d() {
        use std::ptr::null_mut;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                72,
                128,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!hwnd.is_null());
            let mut r = gpu::Renderer::new(hwnd, 72, 128).unwrap();
            let mut sim = crate::model::Simulation::default();
            let cfg = Config::fresh();
            sim.tick(&cfg.common, &cfg, 0.);
            let mut p = sim.params;
            p[0..4].fill(0.);
            p[8..].fill(0.);
            p[22] = -1.;
            r.set_custom_options(false, false);
            for version in 1..=3 {
                let mut pixels = vec![];
                for y in 0..128 {
                    for x in 0..72 {
                        pixels.extend_from_slice(&[
                            if x < 36 { 180 } else { 40 },
                            if y < 64 { 52 } else { 198 },
                            version * 40,
                            255,
                        ]);
                    }
                }
                let image = (72, 128, pixels);
                r.layers = upload(&r, version.into(), &image).unwrap();
                assert!(r.layers.single_image);
                for _ in 0..5 {
                    r.draw(p, false).unwrap();
                }
                let out = r.capture_rgba8().unwrap();
                for (x, y) in [(2, 2), (69, 2), (2, 125), (69, 125)] {
                    let i = (y * 72 + x) * 4;
                    let got = &out[i..i + 3];
                    let expected = &image.2[i..i + 3];
                    assert!(
                        got.iter().zip(expected).all(|(&a, &b)| a.abs_diff(b) <= 2),
                        "{version}: {got:?} vs {expected:?}"
                    );
                }
                if version == 2 {
                    r.park_scene();
                }
            }
            drop(r);
            DestroyWindow(hwnd);
        }
    }
    #[test]
    fn six_positions_and_color() {
        let mut st = Stamp {
            file: None,
            color: 0x030201,
            position: 0,
            device: String::new(),
            rect: [-2, 0, 2, 1],
            desktop: [-2, 0, 6, 1],
        };
        let img = (2, 1, vec![10, 0, 0, 255, 20, 0, 0, 255]);
        let line = |st: &Stamp| {
            layout(st, Some(&img))
                .unwrap()
                .2
                .into_iter()
                .step_by(4)
                .collect::<Vec<_>>()
        };
        assert_eq!(line(&st), [1, 10, 20, 1]);
        st.position = 1;
        assert_eq!(line(&st), [10, 20, 10, 20]);
        st.position = 2;
        assert_eq!(line(&st), [10, 13, 18, 20]);
        st.position = 3;
        assert_eq!(line(&st), [1, 10, 20, 1]);
        st.position = 4;
        assert_eq!(line(&st), [10, 13, 18, 20]);
        st.position = 5;
        assert_eq!(line(&st), [10, 10, 11, 14]);
        assert_eq!(&layout(&st, None).unwrap().2[..4], &[1, 2, 3, 255]);
    }
}
