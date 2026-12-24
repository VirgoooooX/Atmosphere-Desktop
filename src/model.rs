use crate::weather::*;
use chrono::{Datelike, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};
pub const NAMES: [&str; 14] = [
    "晴朗",
    "少云",
    "多云",
    "阴天",
    "浓雾",
    "小雨",
    "中雨",
    "大雨",
    "雷雨",
    "小雪",
    "中雪",
    "大雪",
    "暴雪",
    "雨夹雪",
];
pub const PICKS: [&str; 20] = [
    "春日晨露",
    "春日暖阳",
    "春雨绵绵",
    "春风花落",
    "春山月夜",
    "夏日晴空",
    "夏日多云",
    "盛夏雷雨",
    "雨后彩虹",
    "夏夜流萤",
    "深秋薄霜",
    "漫山金秋",
    "秋雨萧瑟",
    "秋风落叶",
    "中秋满月",
    "雪山日出",
    "冬日飘雪",
    "冬日雾凇",
    "晨光融霜",
    "雪夜静谧",
];
pub const MODES: [&str; 4] = ["实时同步", "四季流转", "固定场景", "完全随机"];
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Scene {
    pub mode: u8,
    pub pick: u8,
    pub season: u8,
    pub kind: u8,
    pub hour: Option<f32>,
    pub phase: Option<f32>,
    pub date: Option<NaiveDate>,
    pub day: u32,
    pub package: String,
}
impl Scene {
    pub fn preset(i: usize) -> Self {
        let (k, h) = [
            (0, 6.),
            (0, 11.),
            (5, 13.),
            (0, 15.),
            (0, 22.),
            (0, 12.),
            (2, 14.),
            (8, 15.),
            (0, 16.),
            (0, 21.),
            (0, 7.),
            (0, 17.),
            (6, 13.),
            (0, 17.),
            (0, 21.),
            (0, 7.),
            (10, 12.),
            (4, 10.),
            (0, 8.),
            (0, 22.),
        ][i];
        Self {
            mode: 2,
            pick: i as u8 + 1,
            season: [2, 1, 3, 4][i / 5],
            kind: k + 1,
            hour: Some(h),
            phase: Some(match i {
                4 => 0.25,
                9 => 0.125,
                19 => 0.625,
                _ => 0.5,
            }),
            ..Self::default()
        }
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub always: bool,
    pub independent: bool,
    pub common: Scene,
    pub screens: BTreeMap<String, Scene>,
    pub favorites: Vec<Scene>,
    pub city: Option<City>,
    pub cache: Option<Forecast>,
    pub fps: u32,
    pub scale: u32,
    pub battery_full: bool,
}
pub fn path(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Atmosphere")
        .join(file)
}
pub fn read_package(name: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(name).map_err(|e| e.to_string())?;
    use std::io::Read;
    let mut data = vec![];
    file.take((64 << 20) + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    crate::pack::parse(&data)?;
    Ok(data)
}
pub fn package(id: &str) -> Result<Vec<u8>, String> {
    if id.is_empty() || id.len() > 48 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == 45) {
        return Err("场景 ID 无效".into());
    }
    read_package(&path(&format!("scene-{id}.atmos")).to_string_lossy())
}
pub fn save(file: &str, data: &[u8]) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::*;
    fs::create_dir_all(path(""))?;
    let tmp = path(&format!("{file}.tmp"));
    fs::write(&tmp, data)?;
    unsafe {
        if MoveFileExW(
            crate::w(&tmp.to_string_lossy()).as_ptr(),
            crate::w(&path(file).to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
impl Config {
    pub fn load() -> Self {
        let mut cfg: Self = fs::read(path("settings.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        if ![15, 30, 60, 90, 120].contains(&cfg.fps) {
            cfg.fps = 60
        }
        if ![50, 75, 100].contains(&cfg.scale) {
            cfg.scale = 100
        }
        cfg
    }
    pub fn scene(&self, id: &str) -> &Scene {
        if self.independent {
            self.screens.get(id).unwrap_or(&self.common)
        } else {
            &self.common
        }
    }
    pub fn edit(&mut self, id: &str) -> &mut Scene {
        if self.independent {
            self.screens
                .entry(id.to_owned())
                .or_insert_with(|| self.common.clone())
        } else {
            &mut self.common
        }
    }
    pub fn forecast(&self) -> Option<&Forecast> {
        self.cache.as_ref().filter(|c| {
            Some(&c.city) == self.city.as_ref()
                && Utc::now().timestamp().saturating_sub(c.at) < 86400
        })
    }
}
#[derive(Default, Clone)]
pub struct Simulation {
    pub elapsed: f64,
    pub params: [f32; 24],
    pub initialized: bool,
    seed: u32,
}
impl Simulation {
    pub fn tick(&mut self, scene: &Scene, cfg: &Config, dt: f32) {
        if !self.initialized {
            self.seed = Utc::now().timestamp() as u32;
        }
        self.elapsed += dt as f64;
        let t = self.elapsed as f32;
        let mut target = [0.; 24];
        let forecast = cfg.forecast();
        let offset = cfg
            .cache
            .as_ref()
            .filter(|c| Some(&c.city) == cfg.city.as_ref())
            .map(|f| f.offset)
            .unwrap_or_else(|| Local::now().offset().local_minus_utc())
            .clamp(-50400, 50400);
        let now = Utc::now().naive_utc() + chrono::Duration::seconds(offset as _);
        let date = scene.date.unwrap_or(now.date());
        let random = scene.mode == 3;
        let seed = ((self.elapsed / 300.) as u32)
            .wrapping_add(self.seed)
            .wrapping_mul(2654435761);
        let flow = scene.mode == 1;
        let season = if random {
            seed % 4
        } else if scene.season > 0 {
            (scene.season - 1).min(3) as u32
        } else {
            [3, 3, 1, 1, 1, 0, 0, 0, 2, 2, 2, 3][date.month0() as usize]
        };
        if flow {
            let f = (t / 90.) % 4.;
            let i = f.floor() as usize;
            let order = [1, 0, 2, 3, 1];
            target[4 + order[i]] = 1. - f.fract();
            target[4 + order[i + 1]] = f.fract();
        } else if scene.season == 0 && !random && scene.mode == 0 {
            let ramp = |a, b| {
                let day =
                    |md: u32| NaiveDate::from_ymd_opt(date.year(), md / 100, md % 100).unwrap();
                let u = ((date - day(a)).num_days() as f32 / (day(b) - day(a)).num_days() as f32)
                    .clamp(0., 1.);
                u * u * (3. - 2. * u)
            };
            target[5] = ramp(210, 405) * (1. - ramp(420, 601));
            target[6] = ramp(901, 1028) * (1. - ramp(1112, 1231));
            let winter = date.month() * 100 + date.day();
            target[if !(405..1112).contains(&winter) { 7 } else { 4 }] = 1. - target[5] - target[6];
        } else {
            target[4 + season as usize] = 1.
        }
        let hour = if random {
            ((seed >> 8) % 24) as f32
        } else {
            scene.hour.unwrap_or_else(|| {
                if scene.mode == 2 {
                    12.
                } else {
                    now.num_seconds_from_midnight() as f32 / 3600.
                }
            })
        };
        let hour = if scene.day > 0 {
            (scene.hour.unwrap_or(0.) + t * 24. / scene.day as f32) % 24.
        } else {
            hour
        };
        let (lat, lon) = cfg
            .city
            .as_ref()
            .map(|c| (c.latitude as f32, c.longitude as f32))
            .unwrap_or((31.5, offset as f32 / 240.));
        let solar = hour + lon / 15. - offset as f32 / 3600.;
        let decl = (23.44 * ((date.ordinal() as f32 - 81.) * 0.0172).sin()).to_radians();
        let angle = (solar - 12.) * std::f32::consts::PI / 12.;
        let lat = lat.to_radians();
        let elevation = lat.sin() * decl.sin() + lat.cos() * decl.cos() * angle.cos();
        target[8] = ((0.08 - elevation) * 5.).clamp(0., 1.);
        target[16] = 0.5 + angle.sin() * 0.43;
        target[17] = 0.45 - elevation * 0.38;
        let phase = scene.phase.unwrap_or_else(|| {
            ((date
                .signed_duration_since(NaiveDate::from_ymd_opt(2000, 1, 6).unwrap())
                .num_days() as f64
                / 29.53059)
                .rem_euclid(1.)) as f32
        });
        target[20] = phase;
        let ma = if scene.pick != 0 && target[8] > 0.5 {
            angle - std::f32::consts::PI
        } else {
            angle - phase * std::f32::consts::TAU
        };
        target[18] = 0.5 + ma.sin() * 0.43;
        target[19] = 0.45 - 0.36 * (lat.sin() * decl.sin() + lat.cos() * decl.cos() * ma.cos());
        let k = if random {
            ((seed >> 16) % 14) as u8
        } else if scene.kind != 0 {
            (scene.kind - 1).min(13)
        } else if scene.mode == 2 {
            0
        } else {
            forecast.map(|f| f.kind.min(13)).unwrap_or_else(|| {
                [0, 1, 2, 3, 4, if season == 3 { 10 } else { 5 }]
                    [(date.ordinal() as usize + now.hour() as usize / 4) % 6]
            })
        };
        target[9] = [
            0., 0.10, 0.20, 0.35, 0.22, 0.40, 0.45, 0.50, 0.56, 0.40, 0.45, 0.50, 0.58, 0.48,
        ][k as usize];
        target[10] = if k == 4 { 1. } else { 0. };
        target[12] = match k {
            5 => 0.22,
            6 => 0.5,
            7 | 8 => 1.,
            13 => 0.42,
            _ => 0.,
        };
        target[13] = match k {
            9 => 0.17,
            10 => 0.42,
            11 | 13 => 0.72,
            12 => 1.,
            _ => 0.,
        };
        target[14] = if k == 12 {
            0.78
        } else {
            0.12 + 0.08 * (t * 0.18).sin()
        };
        target[15] = match scene.pick {
            1 | 19 => 0.75,
            9 => 0.68,
            _ => target[12],
        };
        target[21] = if k == 8 { 1. } else { 0. };
        target[23] = scene.pick as f32;
        let depth = match scene.pick {
            16 => 0.85,
            20 => 1.,
            18 => 0.5,
            19 => 0.24,
            _ if scene.kind == 0 && !random => forecast.map(|f| f.depth).unwrap_or(target[13]),
            _ => target[13],
        };
        target[11] = depth;
        if self.initialized {
            for i in 4..22 {
                let rate = match i {
                    11 if scene.pick != 0 => 1.0,
                    11 => 0.035,
                    15 => 0.19,
                    _ => 1.6,
                };
                target[i] = self.params[i] + (target[i] - self.params[i]) * (dt * rate).min(1.);
            }
        }
        self.params = target;
        self.initialized = true;
    }
}
#[test]
fn snow_at_night() {
    let mut sim = Simulation::default();
    let mut scene = Scene::preset(16);
    let cfg = Config::default();
    sim.tick(&scene, &cfg, 0.);
    let snow = sim.params[11];
    scene.hour = Some(23.);
    sim.tick(&scene, &cfg, 0.04);
    assert_eq!(sim.params[11], snow);
    for i in 0..20 {
        sim.tick(&Scene::preset(i), &cfg, 0.02);
        assert!(sim.params.iter().all(|v| v.is_finite()));
    }
}
