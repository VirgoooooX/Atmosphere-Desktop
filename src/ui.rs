use super::*;
use crate::model::*;
use crate::weather::*;
use windows_sys::Win32::{System::Registry::*, UI::Controls::Dialogs::*};
pub unsafe fn choose(h: HWND, items: &[(usize, &str)]) -> usize {
    let menu = CreatePopupMenu();
    for &(id, title) in items {
        AppendMenuW(
            menu,
            if id == 0 { MF_SEPARATOR } else { MF_STRING },
            id,
            w(title).as_ptr(),
        );
    }
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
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
    choose(
        h,
        &titles
            .iter()
            .enumerate()
            .map(|(i, s)| (base + i, *s))
            .collect::<Vec<_>>(),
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
        }
    }
    enabled
}
unsafe fn text(h: HWND, id: i32) -> String {
    let mut buf = [0; 256];
    let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), 256);
    String::from_utf16_lossy(&buf[..n as usize])
}
unsafe fn label(h: HWND, id: i32, value: &str) {
    SetDlgItemTextW(h, id, w(value).as_ptr());
}
pub struct Panel {
    pub h: HWND,
    pub index: usize,
    pub preview: Option<gpu::Renderer>,
    pub candidate: Option<Vec<u8>>,
    pub sim: Simulation,
    pub last: Instant,
    pub net: Network,
}
impl Panel {
    pub unsafe fn new(h: HWND) -> Self {
        let dpi = GetDpiForWindow(h) as i32;
        let px = |n: i32| n * dpi / 96;
        let font = CreateFontW(
            -px(15),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w("Microsoft YaHei UI").as_ptr(),
        );
        let mut r = RECT {
            right: px(686),
            bottom: px(426),
            ..Default::default()
        };
        AdjustWindowRectExForDpi(
            &mut r,
            GetWindowLongW(h, GWL_STYLE) as _,
            0,
            WS_EX_TOOLWINDOW,
            dpi as _,
        );
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let control =
            |class: &str, title: &str, id: i32, x: i32, y: i32, width: i32, height: i32| {
                let style = match class {
                    "EDIT" => WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    "BUTTON" => WS_TABSTOP,
                    _ => 0,
                };
                let item = CreateWindowExW(
                    0,
                    w(class).as_ptr(),
                    w(title).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    px(x),
                    px(y),
                    px(width),
                    px(height),
                    h,
                    id as usize as _,
                    GetModuleHandleW(null()),
                    null(),
                );
                SendMessageW(item, WM_SETFONT, font as _, 1);
            };
        control("AtmosphereLayer", "", 80, 20, 20, 320, 180);
        control("STATIC", "", 81, 20, 212, 328, 56);
        control("STATIC", "", 82, 20, 274, 328, 52);
        control("EDIT", "", 83, 20, 332, 183, 30);
        control("BUTTON", "搜索城市", 20, 210, 330, 130, 34);
        control("BUTTON", "离线模拟", 21, 20, 376, 122, 32);
        control("STATIC", "© Open-Meteo.com", 84, 152, 382, 194, 26);
        for (i, (id, title)) in [
            (10, "显示器"),
            (11, "复制模式"),
            (12, "模式"),
            (13, "精选"),
            (14, "天气"),
            (15, "季节"),
            (16, "时刻"),
            (17, "月相"),
            (18, "播放一天"),
            (19, "收藏"),
            (22, "导入预览"),
            (23, "应用场景"),
            (24, "内置山林"),
            (25, "高级设置"),
            (3, "暂停"),
            (4, "播放策略"),
        ]
        .into_iter()
        .enumerate()
        {
            control(
                "BUTTON",
                title,
                id,
                360 + (i as i32 % 2) * 155,
                18 + (i as i32 / 2) * 43,
                150,
                36,
            );
        }
        control("EDIT", "", 85, 360, 373, 150, 32);
        control("BUTTON", "日期 YYYY-MM-DD", 26, 515, 372, 150, 34);
        Self {
            h,
            index: 0,
            preview: None,
            candidate: None,
            sim: Simulation::default(),
            last: Instant::now(),
            net: Network::new(),
        }
    }
    pub unsafe fn status(&self, cfg: &Config, list: &[Screen], paused: bool) {
        let h = self.h;
        let id = &list[self.index].mon.id;
        let sc = cfg.scene(id);
        label(
            h,
            81,
            &list
                .iter()
                .enumerate()
                .map(|(i, s)| format!("屏 {} · {}", i + 1, s.reason))
                .collect::<Vec<_>>()
                .join("    "),
        );
        let source = if sc.kind != 0 && sc.mode != 3 {
            format!("固定天气 · {}", NAMES[sc.kind.min(14) as usize - 1])
        } else if sc.mode == 3 {
            "随机天气".into()
        } else if let Some(ref city) = cfg.city {
            format!(
                "{} · {}",
                city.name,
                match cfg.forecast() {
                    Some(f) if chrono::Utc::now().timestamp().saturating_sub(f.at) < 1800 => "实时",
                    Some(_) => "缓存",
                    None => "模拟",
                }
            )
        } else {
            "本机时间 · 离线模拟天气".into()
        };
        let name = self
            .candidate
            .as_ref()
            .and_then(|d| pack::parse(d).ok())
            .map(|p| format!("预览 · {}", p.0.name))
            .unwrap_or_else(|| {
                if sc.package.is_empty() {
                    "山林".into()
                } else {
                    sc.package.clone()
                }
            });
        label(
            h,
            82,
            &format!(
                "{name}    {} FPS · {}%\r\n{}",
                cfg.fps,
                cfg.scale,
                if self.net.status.is_empty() {
                    source
                } else {
                    format!("{} · {source}", self.net.status)
                }
            ),
        );
        label(h, 10, &format!("显示器  {}", self.index + 1));
        label(
            h,
            11,
            if cfg.independent {
                "独立配置"
            } else {
                "复制模式"
            },
        );
        label(h, 12, MODES[sc.mode.min(3) as usize]);
        label(
            h,
            13,
            if sc.pick == 0 {
                "精选场景"
            } else {
                PICKS[sc.pick.min(20) as usize - 1]
            },
        );
        label(
            h,
            14,
            if sc.kind == 0 {
                "天气 · 自动"
            } else {
                NAMES[sc.kind.min(14) as usize - 1]
            },
        );
        label(
            h,
            15,
            ["季节 · 自动", "夏季", "春季", "秋季", "冬季"][sc.season.min(4) as usize],
        );
        label(
            h,
            16,
            &sc.hour
                .map(|v| format!("{v:02.0}:00"))
                .unwrap_or("时刻 · 自动".into()),
        );
        label(
            h,
            17,
            &sc.phase
                .map(|v| format!("月相 · {:.0}%", v * 100.))
                .unwrap_or("月相 · 自动".into()),
        );
        label(
            h,
            18,
            &match sc.day {
                0 => "播放一天".to_string(),
                n => format!("一天 · {} 分钟", n / 60),
            },
        );
        label(h, 3, if paused { "继续" } else { "暂停" });
        label(
            h,
            4,
            if cfg.always {
                "始终播放"
            } else {
                "仅桌面前台播放"
            },
        );
        EnableWindow(GetDlgItem(h, 23), self.candidate.is_some() as _);
    }
    pub unsafe fn refresh(&mut self, sc: &Scene) -> Result<(), String> {
        if IsWindowVisible(self.h) == 0 {
            return Ok(());
        }
        let target = GetDlgItem(self.h, 80);
        let mut rect = RECT::default();
        GetClientRect(target, &mut rect);
        if self.preview.is_none() {
            self.preview = Some(
                gpu::Renderer::new(target, rect.right as _, rect.bottom as _)
                    .map_err(|e| e.to_string())?,
            )
        }
        let gpu = self.preview.as_mut().unwrap();
        if let Some(bytes) = &self.candidate {
            gpu.load(bytes)?
        } else if let Ok(data) = package(&sc.package) {
            gpu.load(&data)?
        } else {
            gpu.load(pack::BUILTIN)?
        }
        self.sim = Simulation::default();
        self.last = Instant::now();
        Ok(())
    }
    pub unsafe fn import(&mut self) -> Result<(), String> {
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
        self.preview.as_mut().ok_or("预览不可用")?.load(&data)?;
        self.candidate = Some(data);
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
                    (5, "退出"),
                ],
            );
        }
        let id = list[self.index].mon.id.clone();
        let sc = cfg.scene(&id).clone();
        a = match a {
            10 => {
                let labels = list
                    .iter()
                    .map(|s| format!("{} · {}", s.mon.id, s.reason))
                    .collect::<Vec<_>>();
                options(
                    h,
                    100,
                    &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            }
            12 => options(h, 200, &MODES),
            13 => options(h, 210, &PICKS),
            14 => options(h, 240, &[&["自动"][..], &NAMES].concat()),
            15 => options(h, 260, &["自动", "夏季", "春季", "秋季", "冬季"]),
            16 => {
                let mut v = vec!["自动".to_string()];
                v.extend((0..24).map(|i| format!("{i:02}:00")));
                options(h, 270, &v.iter().map(String::as_str).collect::<Vec<_>>())
            }
            17 => options(
                h,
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
            18 => options(h, 320, &["停止", "1 分钟", "5 分钟", "15 分钟", "60 分钟"]),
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
                options(h, 400, &v.iter().map(String::as_str).collect::<Vec<_>>())
            }
            25 => options(
                h,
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
        let mut reload = false;
        if matches!(a, 240..=308) && sc.mode == 3 {
            cfg.edit(&id).mode = 0;
        }
        match a {
            0 => return Ok(false),
            1 => {
                ShowWindow(h, SW_SHOWNORMAL);
                SetForegroundWindow(h);
                label(h, 85, &sc.date.map(|d| d.to_string()).unwrap_or_default());
                if self.preview.is_none() {
                    self.refresh(&sc)?
                }
                return Ok(false);
            }
            8 => {
                ShowWindow(h, SW_HIDE);
                self.preview = None;
                self.candidate = None;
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
            11 => {
                if cfg.independent {
                    cfg.common = sc
                } else {
                    for s in list.iter() {
                        cfg.screens
                            .entry(s.mon.id.clone())
                            .or_insert_with(|| sc.clone());
                    }
                }
                cfg.independent = !cfg.independent;
                reload = true;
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
            22 => self.import()?,
            23 => {
                let data = self.candidate.as_ref().ok_or("请先预览")?;
                let m = pack::parse(data)?.0;
                save(&format!("scene-{}.atmos", m.id), data).map_err(|e| e.to_string())?;
                cfg.edit(&id).package = m.id;
                self.candidate = None;
                reload = true;
            }
            24 => {
                cfg.edit(&id).package.clear();
                self.candidate = None;
                reload = true;
            }
            26 => {
                let v = text(h, 85);
                cfg.edit(&id).date = if v.is_empty() {
                    None
                } else {
                    Some(
                        v.parse()
                            .map_err(|_| "日期格式应为 YYYY-MM-DD，清空恢复自动")?,
                    )
                };
            }
            27 | 349 => {
                autorun(true);
            }
            100..=199 => {
                self.index = (a - 100).min(list.len() - 1);
                label(
                    h,
                    85,
                    &cfg.scene(&list[self.index].mon.id)
                        .date
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                );
                if self.candidate.is_none() {
                    self.refresh(cfg.scene(&list[self.index].mon.id))?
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
            320..=324 => cfg.edit(&id).day = [0, 60, 300, 900, 3600][a - 320],
            340..=344 => cfg.fps = [15, 30, 60, 90, 120][a - 340],
            345..=347 => {
                cfg.scale = [50, 75, 100][a - 345];
                PostMessageW(h, ACTION, 99, 0);
            }
            348 => cfg.battery_full = !cfg.battery_full,
            400 => {
                if !cfg.favorites.contains(&sc) {
                    cfg.favorites.push(sc)
                }
            }
            401 => cfg.favorites.retain(|s| s != &sc),
            402.. => {
                if let Some(s) = cfg.favorites.get(a - 402).cloned() {
                    *cfg.edit(&id) = s;
                    reload = true;
                }
            }
            _ => {}
        }
        if matches!(a,6|7|200..=229|320..=324) {
            self.sim = Simulation::default();
        }
        if reload {
            for s in list {
                s.load(cfg)?
            }
            self.refresh(cfg.scene(&id))?;
        }
        Ok(true)
    }
}
