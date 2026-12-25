use crate::model::Scene;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::{LibraryLoader::*, Registry::*},
};

// Weight foliage over sky, retaining the rendered light and weather. Windows uses ABGR.
pub fn color(pixels: &[[u8; 4]], p: &[f32; 32]) -> u32 {
    let snow = p[11].max(p[7] * (1. - p[6])).clamp(0., 1.);
    let mut sum = [0.; 3];
    let mut total = 0.;
    for (i, &[r, g, b, _]) in pixels.iter().enumerate() {
        let rgb = [r as f32, g as f32, b as f32];
        let [r, g, b] = rgb;
        let chroma = (r.max(g).max(b) - r.min(g).min(b)) / 64.;
        let leaf = ((r - b.max(g)).max(0.) * p[6] + (g - b.max(r)).max(0.) * (p[4] + p[5])) / 4.;
        let weight = if i * 3 < pixels.len() { 0.25 } else { 1. }
            * ((1. - snow) * (0.25 + chroma + leaf * leaf)
                + snow * (0.1 + ((r + g + b) / 260.).powi(4)));
        total += weight;
        for j in 0..3 {
            sum[j] += rgb[j] * weight;
        }
    }
    let rgb = sum.map(|v| v / total);
    let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
    let scale = luma.clamp(62. + (1. - p[8]) * (45. + snow * 43.), 165.) / luma.max(1.);
    let [r, g, b] = rgb.map(|v| ((luma + (v - luma) * (1.85 - snow * 0.85)) * scale).round() as u8);
    u32::from_le_bytes([r, g, b, 255])
}

type Preference = [u32; 2];
type Get = unsafe extern "system" fn(*mut Preference, i32) -> i32;
type Set = unsafe extern "system" fn(*const Preference, i32) -> i32;

// UxTheme may reset the high byte of these two colors even when restoring the same RGB.
const DWM: *const u16 = windows_sys::core::w!("Software\\Microsoft\\Windows\\DWM");
const COLORS: [*const u16; 2] = [
    windows_sys::core::w!("ColorizationColor"),
    windows_sys::core::w!("ColorizationAfterglow"),
];
unsafe fn dwm_colors() -> [Option<u32>; 2] {
    COLORS.map(|name| {
        let mut color = 0u32;
        (RegGetValueW(
            HKEY_CURRENT_USER,
            DWM,
            name,
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut color).cast(),
            &mut 4,
        ) == 0)
            .then_some(color)
    })
}

pub struct Sync {
    module: HMODULE,
    set: Set,
    original: Preference,
    dwm: [Option<u32>; 2],
    last: Option<u32>,
    scene: Option<Scene>,
    params: [f32; 32],
    next: Instant,
    settled: Option<f32>,
}

impl Sync {
    // Resolve both undocumented functions before touching the user's preference.
    pub unsafe fn new() -> Option<Self> {
        let module = LoadLibraryExW(
            windows_sys::core::w!("uxtheme.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let mut original = [0; 2];
        if let (Some(get), Some(set)) = (
            GetProcAddress(module, c"GetUserColorPreference".as_ptr().cast()),
            GetProcAddress(module, 122usize as _),
        ) {
            let get = std::mem::transmute::<_, Get>(get);
            if get(&mut original, 1) >= 0 && original[1] != 0 {
                return Some(Self {
                    module,
                    set: std::mem::transmute::<_, Set>(set),
                    original,
                    dwm: dwm_colors(),
                    last: None,
                    scene: None,
                    params: [0.; 32],
                    next: Instant::now(),
                    settled: None,
                });
            }
        }
        FreeLibrary(module);
        eprintln!("无法读取 Windows 强调色，跳过同步");
        None
    }

    pub fn due(
        &mut self,
        scene: &Scene,
        p: &[f32; 32],
        now: Instant,
        layers_changed: bool,
    ) -> bool {
        // Use playback time for the second sample, so pausing won't consume the fade.
        if layers_changed || self.scene.as_ref() != Some(scene) || self.params[12] != p[12] {
            self.settled = self.scene.is_some().then_some(p[2] + 1.8);
            self.scene = Some(scene.clone());
        } else if self.settled.is_some_and(|t| p[2] >= t) {
            self.settled = None;
        } else if now < self.next
            || ![4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 24, 25, 28, 29]
                .iter()
                .any(|&i| (self.params[i] - p[i]).abs() > 0.1)
        {
            return false;
        }
        self.next = now + Duration::from_secs(3);
        self.params = *p;
        true
    }

    pub fn apply(&mut self, color: u32) {
        if self.last.is_some_and(|old| {
            old.to_le_bytes()
                .into_iter()
                .zip(color.to_le_bytes())
                .all(|(a, b)| a.abs_diff(b) < 10)
        }) {
            return;
        }
        if unsafe { (self.set)(&[color, color], 1) } >= 0 {
            self.last = Some(color);
        } else {
            eprintln!("Windows 强调色提交失败");
        }
    }
}

#[test]
fn seasonal_weight_ignores_dominant_sky() {
    let mut p = [0.; 32];
    let mut pixels = [[90, 150, 220, 255]; 32];
    pixels[24..].fill([210, 90, 35, 255]);
    p[6] = 1.;
    let [r, g, b, _] = color(&pixels, &p).to_le_bytes();
    assert!(r > g && g > b);
    pixels[24..].fill([60, 150, 70, 255]);
    p[6] = 0.;
    p[5] = 1.;
    let [r, g, b, _] = color(&pixels, &p).to_le_bytes();
    assert!(g > r && g > b);
}
impl Drop for Sync {
    fn drop(&mut self) {
        unsafe {
            if self.last.is_some() {
                if (self.set)(&self.original, 1) < 0 {
                    eprintln!("Windows 强调色恢复失败");
                } else {
                    for ((name, old), current) in COLORS.into_iter().zip(self.dwm).zip(dwm_colors())
                    {
                        if let Some(value) = old
                            && old != current
                            && RegSetKeyValueW(
                                HKEY_CURRENT_USER,
                                DWM,
                                name,
                                REG_DWORD,
                                (&raw const value).cast(),
                                4,
                            ) != 0
                        {
                            eprintln!("DWM 颜色恢复失败");
                        }
                    }
                }
            }
            FreeLibrary(self.module);
        }
    }
}

#[test]
#[ignore = "Requires a Windows desktop and D3D11 GPU"]
fn rendered_seasons() {
    use crate::{
        gpu,
        model::{Config, Simulation},
        pack,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            640,
            360,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let mut renderer = gpu::Renderer::new(hwnd, 640, 360).unwrap();
        renderer.layers = renderer
            .prepare_layers(pack::BUILTIN, |_, _, _, _| {})
            .unwrap();
        let cfg = Config::default();
        let mut colors = Vec::new();
        for i in 0..20 {
            let mut sim = Simulation::default();
            sim.tick(&Scene::preset(i), &cfg, 0.);
            let mut p = sim.params;
            p[22] = -1.;
            let color = renderer.draw(p, true).unwrap().unwrap().to_le_bytes();
            println!(
                "{} #{:02X}{:02X}{:02X}",
                i + 1,
                color[0],
                color[1],
                color[2]
            );
            colors.push(color);
        }
        drop(renderer);
        DestroyWindow(hwnd);
        assert!(colors[1][1] > colors[1][0]);
        assert!(colors[11][0] > colors[11][1]);
        assert!(colors[16][2] >= colors[16][0]);
    }
}

#[test]
#[ignore = "Temporarily changes the current Windows accent color"]
fn restore_accent() {
    unsafe {
        let mut sync = Sync::new().unwrap();
        let original = sync.original;
        let dwm = sync.dwm;
        println!("before {original:x?}");
        sync.apply(0xff438c36);
        std::thread::sleep(Duration::from_millis(650));
        let changed = Sync::new().unwrap().original;
        println!("during {changed:x?}");
        drop(sync);
        std::thread::sleep(Duration::from_millis(650));
        let restored = Sync::new().unwrap().original;
        println!("after {restored:x?}");
        assert_ne!(changed, original);
        assert_eq!(restored, original);
        assert_eq!(dwm_colors(), dwm);
    }
}
