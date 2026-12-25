use std::f32::consts::TAU;
#[derive(Default)]
struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}
// engine.js buildNormalAtlas. Generated once per process, no dependency on the Web project.
pub fn atlas() -> &'static [u8] {
    static MAP: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        let mut data = vec![0; 1024 * 1024 * 4];
        let mut rng = Random(133742);
        let mut rand = || rng.next();
        for i in 0..16 {
            let slide = i >= 12;
            let a2 = if slide {
                0.04 + rand() * 0.04
            } else {
                0.05 + rand() * 0.11
            };
            let p2 = rand() * TAU;
            let a3 = if slide {
                0.03 + rand() * 0.04
            } else {
                0.04 + rand() * 0.09
            };
            let p3 = rand() * TAU;
            let a4 = 0.02 + rand() * 0.05;
            let p4 = rand() * TAU;
            let sx = if slide {
                0.70 + rand() * 0.08
            } else {
                0.86 + rand() * 0.24
            };
            let sy = if slide {
                1.06 + rand() * 0.06
            } else {
                0.86 + rand() * 0.24
            };
            let base = if slide { 0.37 } else { 0.34 + rand() * 0.05 };
            for y in 0..256 {
                let dy = ((y as f32 + 0.5) / 256. - if slide { 0.54 } else { 0.5 }) / (base * sy);
                for x in 0..256 {
                    let mut dx = ((x as f32 + 0.5) / 256. - 0.5) / (base * sx);
                    if slide {
                        dx /= (1. - (-dy).max(0.) * 0.34).max(0.42)
                    }
                    let angle = dy.atan2(dx);
                    let len = dx.hypot(dy);
                    let r = len
                        / (1.
                            + a2 * (2. * angle + p2).cos()
                            + a3 * (3. * angle + p3).cos()
                            + a4 * (4. * angle + p4).cos());
                    let j = ((i / 4 * 256 + y) * 1024 + i % 4 * 256 + x) * 4;
                    if r >= 1.03 {
                        data[j..j + 4].copy_from_slice(&[128, 128, 255, 0]);
                        continue;
                    }
                    let rc = r.min(0.995);
                    let factor = rc.powf(0.85) / len.max(0.00001);
                    let nx = dx * factor;
                    let ny = (dy * factor + 0.08 * (1. - rc * rc)).clamp(-1., 1.);
                    let scale = 0.99 / nx.hypot(ny).max(0.99);
                    let nz = (1. - (nx * nx + ny * ny) * scale * scale).max(0.01).sqrt();
                    let enc = |n: f32| ((n + 1.) * 127.5).round() as u8;
                    data[j..j + 4].copy_from_slice(&[
                        enc(nx * scale),
                        enc(ny * scale),
                        enc(nz),
                        ((1.015 - r) / 0.055 * 255.).round() as u8,
                    ]);
                }
            }
        }
        data
    })
}
fn noise(x: f32, y: f32) -> f32 {
    let hash = |a: f32, b: f32| {
        (((a as f64 * 127.1 + b as f64 * 311.7).sin() * 43758.5453123).rem_euclid(1.)) as f32
    };
    let (i, j) = (x.floor(), y.floor());
    let smooth = |v: f32| v * v * (3. - 2. * v);
    let (u, v) = (smooth(x - i), smooth(y - j));
    let row = |b| hash(i, b) * (1. - u) + hash(i + 1., b) * u;
    row(j) * (1. - v) + row(j + 1.) * v
}
fn fbm(x: f32, y: f32) -> f32 {
    noise(x, y) * 0.65 + noise(x * 2.03 + 11.7, y * 2.07 + 5.3) * 0.35
}
#[derive(Default)]
struct Drop {
    group: u8,
    x: f32,
    y: f32,
    sz: f32,
    vy: f32,
    seed: f32,
    tile: f32,
    age: f32,
    life: f32,
    trail: f32,
    alpha: f32,
    refract: f32,
}
impl Drop {
    fn new(group: u8, lvl: usize, w: f32, h: f32, warm: bool, rng: &mut Random) -> Self {
        let mut r = || rng.next();
        let heavy = lvl == 3;
        let mut d = Self {
            group,
            x: r() * w,
            y: r() * h,
            seed: r() * TAU,
            tile: (r() * 12.).floor(),
            ..Self::default()
        };
        match group {
            0 if lvl <= 1 => {
                d.life = 10. + r() * 10.;
                d.sz = 3.5 + r().powf(1.9) * 7.5;
                d.vy = 0.4 + r() * 2.2;
                d.alpha = 0.38 + r() * 0.56;
                d.refract = 0.036 + d.sz / 16. * 0.018;
            }
            0 => {
                d.life = 3.5 + r() * 4.5;
                d.sz = if heavy {
                    6. + r().powf(1.45) * 18.
                } else {
                    5. + r().powf(1.55) * 12.
                };
                d.alpha = 0.52 + r() * 0.44;
                d.refract = 0.044 + d.sz * 0.001;
            }
            1 => {
                d.life = 6.5 + r() * 6.5;
                d.sz = if heavy {
                    14. + r().powf(1.4) * 14.
                } else {
                    12. + r().powf(1.5) * 9.
                };
                if !warm {
                    d.y = d.y * 0.55 - 20.
                }
                d.trail = 12. + r() * 16.;
                d.alpha = 0.94;
                d.refract = 0.068 + d.sz * 0.001;
            }
            2 => {
                d.life = 3.2 + r() * 2.4;
                d.sz = if heavy {
                    19. + r() * 13.
                } else {
                    16. + r() * 7.
                };
                d.y = if warm { d.y * 0.85 } else { d.y * 0.25 - 24. };
                d.vy = 55. + r() * 45.;
                d.trail = 7. + r() * 9.;
                d.alpha = 0.96;
                d.refract = if heavy { 0.094 } else { 0.08 };
            }
            _ => {
                d.life = 1.8 + r() * 1.8;
                d.alpha = 0.84;
                d.refract = 0.044;
            }
        }
        if group == 1 || group == 2 {
            d.tile = 12. + (r() * 4.).floor();
            d.seed = r() * 100.;
        }
        if warm {
            d.age = r() * d.life * [1., 0.7, 0.6][group as usize]
        }
        d
    }
}
type Sprite = [f32; 8];
#[derive(Default)]
pub struct Weather {
    key: Option<(usize, usize, usize, bool, bool)>,
    rng: Random,
    previous: f32,
    drops: Vec<Drop>,
    children: Vec<Drop>,
    rain: Vec<Sprite>,
    snow: Vec<[f32; 10]>,
    fog: Vec<Sprite>,
    splashes: Vec<Sprite>,
    lights: Vec<Sprite>,
    leaves: Vec<[f32; 12]>,
    next_flash: f32,
    echo: f32,
    flash: f32,
    drift: f32,
    shoot: Sprite,
    next_shoot: f32,
    pub batch: Vec<Sprite>,
    previous_sprites: Vec<Sprite>,
    fade_start: f32,
    active_count: usize,
}
impl Weather {
    pub fn glass_opacity(&self) -> f32 {
        crate::model::layer_ease(self.previous - self.fade_start, 0.48)
    }

    pub fn update(&mut self, p: &[f32; 32], [w, h]: [f32; 2]) -> [f32; 4] {
        let (t, night, k, l, wind, residue) = (
            p[2],
            p[8],
            p[12] as usize,
            p[13].clamp(1., 3.) as usize,
            p[14],
            p[15],
        );
        let rain = (5..=8).contains(&k);
        let lvl = if rain { l } else { 0 };
        let key = (k, l, p[31] as usize, p[30] > 0., !rain && residue > 0.06);
        let init = self.key != Some(key) || t < self.previous;
        if init {
            let mut previous_sprites = std::mem::take(&mut self.batch);
            previous_sprites.truncate(self.active_count);
            previous_sprites.retain(|v| v[5] < 0.);
            // The Web glass only rebuilds for a different rain level.
            let keep_glass = self.key.is_some_and(|(kind, level, _, _, lingering)| {
                if rain {
                    (5..=8).contains(&kind) && level == lvl
                } else {
                    lingering && key.4
                }
            });
            let drops = if keep_glass {
                std::mem::take(&mut self.drops)
            } else {
                Vec::new()
            };
            let children = if keep_glass {
                std::mem::take(&mut self.children)
            } else {
                Vec::new()
            };
            *self = Self {
                drops,
                children,
                previous_sprites,
                fade_start: if self.key.is_some() { t } else { t - 0.95 },
                drift: self.drift,
                key: Some(key),
                next_flash: t + 7.,
                ..Default::default()
            };
        }
        let dt = if init {
            1. / 60.
        } else {
            (t - self.previous).clamp(0., crate::MAX_STEP)
        };
        self.previous = t;
        let step = dt * 60.;
        self.drift += dt * wind * 19.;
        let sleet = k == 13;
        let heavy = lvl == 3;
        let rng = &mut self.rng;
        let out = &mut self.batch;
        out.clear();
        if init && self.drops.is_empty() && (rain || residue > 0.06) {
            for (g, count) in [
                [
                    (90. + 180. * residue.clamp(0.2, 1.)).round() as usize,
                    580,
                    380,
                    440,
                ][lvl],
                [0, 0, 18, 54][lvl],
                [0, 0, 3, 9][lvl],
            ]
            .into_iter()
            .enumerate()
            {
                for _ in 0..count {
                    self.drops.push(Drop::new(g as u8, lvl, w, h, true, rng))
                }
            }
        }
        self.children.retain_mut(|d| {
            d.age += dt;
            let u = d.age / d.life;
            let sz = d.sz * (1. - 0.78 * u);
            if u >= 1. {
                return false;
            }
            out.push([
                d.x,
                d.y,
                sz,
                sz,
                d.seed,
                d.tile,
                0.84 * (u / 0.04).min(1.) * ((1. - u) / 0.25).min(1.),
                d.refract,
            ]);
            true
        });
        let trails = out.len();
        let mut beads = 0;
        for d in &mut self.drops {
            let fast = d.group == 2;
            let mut angle = d.seed;
            let mut stretch = 1.;
            d.age += dt;
            if d.group > 0 {
                let (target, rate, sway) = if fast {
                    let burst = fbm(d.seed + t * 0.65, d.y * 0.008);
                    let sway = noise(d.seed * 2.3 + d.y * 0.018, t * 0.35) * 2. - 1.;
                    (
                        if heavy {
                            110. + burst * 210.
                        } else {
                            80. + burst * 120.
                        },
                        6.,
                        sway,
                    )
                } else {
                    let gate = ((fbm(d.seed + t * 0.42, d.y * 0.006) - 0.46) / 0.54).max(0.);
                    let sway = noise(d.seed * 1.7 + d.y * 0.015, t * 0.25) * 2. - 1.;
                    (gate * gate * if heavy { 165. } else { 95. }, 5., sway)
                };
                d.vy += (target - d.vy) * dt * rate;
                let vx = sway
                    * if fast {
                        22. + d.vy * 0.22
                    } else {
                        12. + d.vy * 0.26
                    };
                d.x += vx * dt;
                angle = (-vx).atan2(d.vy.max(if fast { 60. } else { 40. })) * 0.45;
                stretch = if fast {
                    1.15 + (d.vy / 300.).min(0.55)
                } else {
                    1. + (d.vy / 260.).min(0.45)
                };
                if fast || d.vy > 28. {
                    d.trail -= d.vy * dt;
                }
                if d.trail <= 0. {
                    d.trail = if fast {
                        7. + rng.next() * 10.
                    } else {
                        13. + rng.next() * 18.
                    };
                    if self.children.len() < 340 {
                        let mut child = Drop::new(3, lvl, w, h, false, rng);
                        child.x = d.x + (rng.next() - 0.5) * 2.5;
                        child.y = d.y + d.vy * dt - d.sz * if fast { 0.52 } else { 0.45 };
                        child.sz = (d.sz * 0.4).min(if heavy {
                            4. + rng.next() * 6.
                        } else {
                            3.2 + rng.next() * 4.2
                        });
                        self.children.push(child);
                    }
                }
            }
            d.y += d.vy * dt;
            if d.age >= d.life || d.y > h + 24. + 6. * d.group as f32 {
                *d = Drop::new(d.group, lvl, w, h, false, rng);
                continue;
            }
            let u = d.age / d.life;
            let a = d.alpha
                * (u / if fast { 0.06 } else { 0.08 }).min(1.)
                * ((1. - u) / [0.14, 0.16, 0.15][d.group as usize]).min(1.);
            if a > 0.01 {
                beads += usize::from(d.group == 0);
                out.push([
                    d.x,
                    d.y,
                    d.sz * if fast { 0.96 } else { 1. },
                    d.sz * stretch,
                    angle,
                    d.tile,
                    a,
                    d.refract,
                ])
            }
        }
        // Static beads, shrinking trails, then sliding drops.
        out[..trails + beads].rotate_left(trails);
        let mut r = || rng.next();
        if k == 8 {
            if t > self.next_flash {
                self.flash = 0.2 + r() * 0.12;
                self.echo = t + 0.15 + r() * 0.08;
                self.next_flash = t + 7. + r() * 11.;
            }
            if self.echo > 0. && t >= self.echo {
                self.flash = self.flash.max(0.12 + r() * 0.08);
                self.echo = 0.;
            }
            self.flash *= 0.81f32.powf(step);
        }

        if init {
            self.next_shoot = t + 8. + r() * 14.;
            if k >= 4 {
                for i in 0..if k == 4 {
                    if p[10] > 0.85 || l == 3 { 24 } else { 16 }
                } else {
                    [0, 4, 7, 11][l]
                } {
                    let b = i % 3;
                    self.fog.push([
                        r() * (w + 600.) - 300.,
                        h * ([0.08, 0.36, 0.64][b] + r() * [0.22, 0.24, 0.28][b]),
                        (if k == 4 { 280. } else { 230. }) + r() * 340.,
                        (if k == 4 { 70. } else { 58. }) + r() * 90.,
                        (0.14 + r() * 0.26) * (0.75 + l as f32 * 0.25),
                        r() * TAU,
                        (if k == 4 {
                            if b == 2 { 0.44 } else { 0.32 }
                        } else {
                            0.12 + l as f32 * 0.06
                        }) * (0.75 + r() * 0.45),
                        0.,
                    ]);
                }
            }
            if rain || sleet {
                for _ in 0..[210, 175, 380, 720][lvl] {
                    let d = r();
                    let wid = [
                        0.65 + d * 0.65,
                        0.55 + d * 0.5,
                        0.85 + d * 0.8,
                        0.72 + d.powf(1.35) * 1.78,
                    ][lvl];
                    let len = [
                        18. + d * 30.,
                        14. + d * 20.,
                        24. + d * 36.,
                        26. + d.powf(1.15) * 69.,
                    ][lvl];
                    let vx = if sleet {
                        1.6 + d * 1.5
                    } else {
                        [0., 1.15, 2.45, 4.6][l] * (1. + d * 0.9)
                    };
                    let vy = if sleet {
                        (10.5 + d * 11.) * 1.05
                    } else {
                        (11.5 + d * 13.5) * [0., 0.92, 1.22, 1.62][l]
                    };
                    let a = if sleet {
                        (0.14 + d * 0.25) * 1.05
                    } else {
                        (0.14 + d * 0.28) * [0., 0.92, 1.18, 1.42][l]
                    };
                    self.rain
                        .push([r() * (w + 420.), r() * h, wid, len, vx, vy, a, 0.]);
                }
            }
            if sleet {
                for _ in 0..95 {
                    let d = r();
                    self.snow.push([
                        r() * w,
                        r() * h,
                        3. + d * 4.5,
                        2.2 + d * 2.4,
                        0.9 + d * 1.2,
                        0.35,
                        1. + r() * 0.9,
                        r() * TAU,
                        0.42 + d * 0.36,
                        0.,
                    ]);
                }
            } else if (9..=12).contains(&k) {
                for (z, n) in [
                    [0, 73, 168, 400][l],
                    [0, 52, 150, 378][l],
                    [0, 5, 12, 22][l],
                ]
                .into_iter()
                .enumerate()
                {
                    for _ in 0..n {
                        let sz = ([2.3, 4.7, 11.5][z] + r() * [2.4, 4.4, 10.5][z])
                            * if z == 2 {
                                [0., 0.78, 1.08, 1.52][l]
                            } else {
                                [0., 0.78, 1.05, 1.45][l]
                            };
                        let vy = ([0.38, 0.9, 1.55][z] + r() * [0.38, 0.68, 0.85][z])
                            * [0., 0.78, 1.15, 1.85][l];
                        let vx =
                            [0.16, 0.38, 0.68][z] * [0., 0.6, 1.2, 2.65][l] * (0.7 + r() * 0.6);
                        self.snow.push([
                            r() * w,
                            r() * h,
                            sz,
                            vy,
                            vx,
                            [0.2, 0.48, 0.9][z] * if l == 3 { 1.4 } else { 1. },
                            0.6 + r() * 1.1,
                            r() * TAU,
                            [0.38, 0.64, 0.22][z] + r() * [0.28, 0.32, 0.2][z],
                            z as f32,
                        ]);
                    }
                }
            }
            if k == 0 {
                for _ in 0..58 {
                    self.lights.push([
                        r() * w,
                        r() * h * 0.44,
                        0.65 + r().powf(1.8) * 1.35,
                        0.8 + r() * 1.8,
                        r() * TAU,
                        -6.,
                        0.26 + r() * 0.56,
                        0.,
                    ])
                }
            }
            if k <= 2 {
                for _ in 0..18 {
                    let d = r();
                    self.lights.push([
                        r() * w,
                        r() * h * 0.62,
                        1.1 + d * 1.9,
                        0.08 + d * 0.14,
                        r() * TAU,
                        -8.,
                        0.16 + d * 0.26,
                        r() * 0.1 - 0.05,
                    ])
                }
            }
            if key.3 {
                for _ in 0..15 {
                    self.lights.push([
                        r() * w,
                        h * (0.64 + r() * 0.33),
                        (1.8 + r() * 1.8) * 5.2,
                        (r() - 0.5) * 0.35,
                        r() * TAU,
                        -7.,
                        0.7 + r() * 1.1,
                        (r() - 0.5) * 0.22,
                    ])
                }
            }
            if key.2 > 0 {
                let petal = key.2 == 4;
                let f = ((wind * 20. - 5.) / 22.).clamp(0.25, 1.);

                let counts = if petal {
                    [
                        (5. + f * 7.).round() as usize,
                        (5. + f * 8.).round() as usize,
                        if f > 0.6 { 4 } else { 3 },
                    ]
                } else {
                    [
                        (5. + f * 8.).round() as usize,
                        (5. + f * 9.).round() as usize,
                        if f > 0.6 { 5 } else { 3 },
                    ]
                };
                for (z, n) in counts.into_iter().enumerate() {
                    for _ in 0..n {
                        let speed = [0.58, 1., 1.48][z];
                        let sz = if petal {
                            (6.4 + r() * 1.8) * [0.90, 1., 1.10][z]
                        } else {
                            (6.6 + r().powf(1.25) * 7.6) * [0.48, 0.92, 1.52][z]
                        };
                        let vx = (0.95 + r() * 1.35) * (0.65 + f * 1.15) * speed;
                        self.leaves.push([
                            r() * w,
                            r() * h,
                            sz,
                            vx,
                            (0.45 + r() * 0.72) * if petal { 0.85 } else { 1.05 } * speed,
                            r() * TAU,
                            (r() - 0.5) * 0.045,
                            r() * TAU,
                            0.03 + r() * 0.045,
                            r() * TAU,
                            if petal {
                                let u = r();
                                let solid = [0.24, 0.39, 0.30][z];
                                if u < solid {
                                    1.
                                } else {
                                    let x = (u - solid) / (1. - solid);
                                    [0.48, 0.62, 0.50][z] + x * [0.43, 0.32, 0.40][z]
                                }
                            } else {
                                // Stable per-leaf depth/opacity. A real subset has a fully opaque
                                // interior; the rest are translucent at varying distances.
                                let u = r();
                                let solid = [0.19, 0.44, 0.32][z];
                                if u < solid {
                                    1.
                                } else {
                                    let x = (u - solid) / (1. - solid);
                                    [0.42, 0.67, 0.34][z] + x * [0.34, 0.28, 0.50][z]
                                }
                            },
                            vx,
                        ]);
                    }
                }
            }
        }
        let stars = if k == 0 {
            let v = ((night - 0.64) / 0.36).clamp(0., 1.);
            v * v * (3. - 2. * v)
        } else {
            0.
        };
        if stars > 0.65 && t > self.next_shoot {
            self.shoot = [
                w * (0.2 + r() * 0.55),
                h * (0.04 + r() * 0.16),
                460. + r() * 200.,
                150. + r() * 90.,
                0.62,
                0.,
                0.,
                0.,
            ];
            self.next_shoot = t + 14. + r() * 16.;
        }
        let a = &mut self.shoot;
        if a[4] > 0. {
            a[4] -= dt;
            a[0] += dt * a[2];
            a[1] += dt * a[3];
            out.push([
                a[0] - a[2] * 0.07,
                a[1] - a[3] * 0.07,
                a[2].hypot(a[3]) * 0.14,
                1.5,
                a[3].atan2(a[2]),
                -11.,
                stars * 0.72 * (a[4] / 0.62 * TAU * 0.5).sin().max(0.),
                0.,
            ]);
        }
        let cloud = p[29]
            .max(0.3 * p[10] * p[10])
            .max(p[28] * p[28] * (3. - 2. * p[28]) * (0.56 + 0.34 * p[10]));
        let sun = (1. - cloud * cloud * (3. - 2. * cloud)) * (1. - night) * (0.64 + 0.36 * p[25]);
        if k <= 2 && sun > 0.01 && p[28] > 0. {
            for i in [0., 1.] {
                let rx = w * (0.34 + i * 0.08);
                let x = (i * w * 0.65 - w * 0.15
                    + self.drift * 60. / 19. * (0.18 + i * 0.10)
                    + rx
                    + 120.)
                    % (w + rx * 2. + 240.)
                    - rx
                    - 120.;
                out.push([
                    x,
                    h * (0.28 + i * 0.22),
                    rx * 2.,
                    h * (0.36 + i * 0.10),
                    0.,
                    -12.,
                    (0.055 + i * 0.02) * sun * p[28],
                    0.,
                ])
            }
        }
        for m in &mut self.lights {
            let alpha = match m[5] as i32 {
                -6 => m[6] * (0.45 + 0.55 * (t * m[3] + m[4]).sin()) * stars,
                -7 => {
                    m[0] += (m[3] + (t * 0.7 + m[4]).sin() * 0.25) * step;
                    m[1] += (m[7] + (t * 0.55 + m[4]).cos() * 0.16) * step;
                    if m[0] < -15. {
                        m[0] = w + 15.
                    }
                    if m[0] > w + 15. {
                        m[0] = -15.
                    }
                    if m[1] < h * 0.6 {
                        m[7] = m[7].abs()
                    }
                    if m[1] > h * 0.98 {
                        m[7] = -m[7].abs()
                    }
                    stars * (0.5 + 0.5 * (t * m[6] + m[4]).sin()).powf(2.2)
                }
                _ => {
                    m[0] += (m[3] * wind + (t * 0.45 + m[4]).sin() * 0.08) * step;
                    m[1] += (m[7] + (t * 0.38 + m[4]).cos() * 0.06) * step;
                    if m[0] > w + 12. {
                        m[0] = -12.
                    }
                    if m[1] < -12. {
                        m[1] = h * 0.6
                    }
                    if m[1] > h * 0.64 {
                        m[1] = -10.
                    }
                    m[6] * (0.5 + 0.5 * (t * 1.1 + m[4]).sin()) * sun
                }
            };
            if alpha > 0.001 {
                out.push([m[0], m[1], m[2] * 2., m[2] * 2., 0., m[5], alpha, 0.])
            }
        }
        if p[10] > 0.01 {
            for i in 0..6 {
                let b = (i % 2) as f32;
                let x = ((i as f32 * 0.57 + self.drift * (0.22 + 0.16 * b) / w) % 2. - 0.5) * w;
                let y = h * (0.48 + 0.1 * b + 0.023 * (t * 0.11 + i as f32).sin());
                out.push([
                    x,
                    y,
                    w * 0.96,
                    h * 0.2,
                    0.,
                    -4.,
                    p[10] * (1. - night * 0.7) * if b > 0. { 0.52 } else { 0.85 },
                    0.,
                ]);
            }
        }
        for c in &mut self.fog {
            c[0] += c[4] * wind * step;
            if c[0] - c[2] > w + 120. {
                c[0] = -c[2] - 120.
            }
            let a = c[6]
                * (0.85 + 0.15 * (t * 0.35 + c[5]).sin())
                * (0.45 + p[10] * 0.75)
                * (1. - night * 0.68);
            out.push([
                c[0],
                c[1] + (t * 0.28 + c[5]).sin() * 10.,
                c[2] * 2.,
                c[3] * 2.,
                0.,
                -4.,
                a,
                0.,
            ])
        }

        let shift = if sleet {
            (t * 0.5).sin() * 0.6
        } else {
            (t * 0.55).sin() * if heavy { 1.2 } else { 0.5 }
        };
        for d in &mut self.rain {
            let vx = (shift + d[4]) * wind;
            d[0] += vx * step;
            d[1] += d[5] * step;
            if d[1] > h + 30. {
                if rain
                    && r() < [0., 0.08, 0.22, 0.38][l]
                    && self.splashes.len() < [0, 8, 24, 64][l]
                {
                    self.splashes.push([
                        d[0],
                        h - 4. - r() * 16.,
                        1.,
                        0.,
                        0.,
                        -5.,
                        if heavy { 0.32 } else { 0.22 },
                        [0., 5., 7., 9.][l] + r() * if heavy { 12. } else { 7. },
                    ]);
                }
                d[1] = -30. - r() * if sleet { 60. } else { 80. };
                d[0] = r() * w;
            }
            if d[0] > w + 40. {
                d[0] = -40.
            }
            let dx = vx * d[3] / d[5];
            out.push([
                d[0] - dx * 0.5,
                d[1] - d[3] * 0.5,
                d[2] + 1.,
                dx.hypot(d[3]),
                -dx.atan2(d[3]),
                -1.,
                d[6],
                d[2],
            ]);
        }
        self.splashes.retain_mut(|d| {
            d[2] += 0.44 * step;
            d[6] *= 0.89f32.powf(step);
            if d[2] >= d[7] || d[6] < 0.015 {
                return false;
            }
            out.push([d[0], d[1], 2. * d[2], 0.64 * d[2], 0., -5., d[6], 0.]);
            true
        });
        let gust = ((t * 0.32).sin() * 0.7 + (t * 0.83).sin() * 0.3) * [0., 0.32, 0.62, 1.35][l];
        for d in &mut self.snow {
            let z = d[9] as usize;
            let g = if sleet {
                shift * 0.5
            } else {
                gust * [0.35, 0.85, 1.35][z]
            };
            d[1] += d[3] * step;
            d[0] += ((d[4] + g) * wind + (t * d[6] + d[7]).sin() * d[5]) * step;
            if d[1] > h + 24. {
                d[1] = -24.;
                d[0] = r() * w;
            }
            if d[0] > w + 28. {
                d[0] = -28.
            }
            if d[0] < -28. {
                d[0] = w + 28.
            }
            // Let the mid-distance flakes stand out from the forest, keeping near flakes soft.
            let diameter = d[2] * if z == 1 { 1.10 } else { 1. };
            out.push([
                d[0],
                d[1],
                diameter,
                diameter,
                0.,
                if z == 2 { -3. } else { -2. },
                d[8],
                0.,
            ]);
        }
        let gust = 0.5 + 0.5 * (t * 0.52).sin() * (t * 0.23 + 0.6).sin();
        for (i, b) in self.leaves.iter_mut().enumerate() {
            b[11] += (b[3] * (0.65 + gust * 1.45) * (0.24 + 0.76 * wind) - b[11])
                * (1. - 0.965f32.powf(step));
            b[0] += (b[11] + (t * 1.1 + b[9]).sin() * 0.42) * step;
            b[1] +=
                (b[4] + (t * 1.4 + b[9]).cos() * 0.34 - if gust > 0.8 { 0.32 } else { 0. }) * step;
            b[5] += b[6] * (0.32 + wind * 0.53 + gust * 0.85) * step;
            b[7] += b[8] * step;
            if b[0] > w + 38. {
                b[0] = -30. - r() * 40.;
                b[1] = r() * h * 0.85;
                b[11] = b[3]
            }
            if b[1] > h + 38. {
                b[1] = -26. - r() * 30.;
                b[0] = r() * w * 0.85;
                b[11] = b[3]
            }
            let petal = key.2 == 4;
            out.push([
                b[0],
                b[1],
                b[2] * 2.,
                b[2] * 2. * (0.28 + 0.72 * b[7].cos().abs()),
                b[5],
                if petal { -9. } else { -10. },
                b[10],
                if petal { i % 3 } else { 3 + i % 4 } as f32,
            ]);
        }
        self.active_count = out.len();
        let age = t - self.fade_start;
        if age < 0.95 {
            let u = (age / 0.95).clamp(0., 1.);
            let opacity = 1. - u * u * (3. - 2. * u);
            out.extend(self.previous_sprites.iter().copied().map(|mut v| {
                v[6] *= opacity;
                v
            }));
        } else {
            self.previous_sprites.clear();
        }
        [self.flash, self.drift, w, h]
    }
}

#[test]
fn low_fps_wind() {
    let mut w = Weather::default();
    let mut p = [0.; 32];
    p[14] = 1.;
    w.update(&p, [1920., 1080.]);
    let start = w.drift;
    for i in 1..=15 {
        p[2] = i as f32 / 15.;
        w.update(&p, [1920., 1080.]);
    }
    assert!((w.drift - start - 19.).abs() < 0.001);
}

#[test]
fn web_weather_pools() {
    let mut w = Weather::default();
    for (kind, level, rain, drops, slow, fast, snow) in [
        (5, 1, 175, 580, 0, 0, 0),
        (6, 2, 380, 380, 18, 3, 0),
        (8, 3, 720, 440, 54, 9, 0),
        (9, 1, 0, 0, 0, 0, 130),
        (10, 2, 0, 0, 0, 0, 330),
        (12, 3, 0, 0, 0, 0, 800),
        (13, 2, 210, 220, 0, 0, 95),
    ] {
        let mut params = [0.; 32];
        params[12] = kind as f32;
        params[13] = level as f32;
        if kind == 13 {
            params[15] = 0.72;
        }
        for i in 0..180 {
            params[2] = i as f32 / 60.;
            w.update(&params, [3440., 1440.]);
            assert!(w.batch.iter().flatten().all(|x| x.is_finite()));
        }
        assert_eq!(w.rain.len(), rain);
        assert_eq!(w.snow.len(), snow);
        assert_eq!(w.drops.len(), drops + slow + fast);
        assert_eq!(w.drops.iter().filter(|p| p.group == 1).count(), slow);
        assert_eq!(w.drops.iter().filter(|p| p.group == 2).count(), fast);
        assert_eq!(w.children.is_empty(), fast == 0);
        assert!(w.children.len() <= 340);
    }
}

#[test]
fn glass_transition() {
    let mut weather = Weather::default();
    let mut p = [0.; 32];
    p[12] = 8.;
    p[13] = 3.;
    weather.update(&p, [1720., 720.]);
    let life = weather.drops[0].life;
    p[12] = 7.;
    p[15] = 0.1;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.drops[0].life, life);
    assert_eq!(weather.glass_opacity(), 0.);
    p[2] = 0.24;
    weather.update(&p, [1720., 720.]);
    assert!((0.0..1.).contains(&weather.glass_opacity()));
    p[2] = 0.48;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.glass_opacity(), 1.);
    p[12] = 0.;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.drops.len(), 126);
    assert!(weather.children.is_empty());
    p[15] = 0.;
    weather.update(&p, [1720., 720.]);
    assert!(weather.batch.iter().all(|v| v[5] < 0.));
}

#[test]
fn autumn_leaves_have_stable_mixed_opacity_and_varied_size() {
    let mut w = Weather::default();
    let mut p = [0.; 32];
    p[31] = 14.;
    p[14] = 1.2;
    w.update(&p, [1920., 1080.]);
    let sizes: Vec<f32> = w.leaves.iter().map(|b| b[2]).collect();
    let alpha: Vec<f32> = w.leaves.iter().map(|b| b[10]).collect();
    assert!(sizes.len() >= 25 && sizes.len() <= 35);
    assert!(sizes.iter().copied().fold(f32::INFINITY, f32::min) < 5.);
    assert!(sizes.iter().copied().fold(0., f32::max) > 14.);
    assert!(alpha.contains(&1.));
    assert!(alpha.iter().any(|&a| a < 0.6));
    for i in 1..=60 {
        p[2] = i as f32 / 60.;
        w.update(&p, [1920., 1080.]);
        assert_eq!(w.leaves.iter().map(|b| b[10]).collect::<Vec<_>>(), alpha);
        assert_eq!(w.leaves.iter().map(|b| b[2]).collect::<Vec<_>>(), sizes);
    }
    // Spring has similar-sized petals, a modest count increase and its own stable mixed alpha.
    let mut spring = Weather::default();
    p[31] = 4.;
    p[2] = 0.;
    spring.update(&p, [1920., 1080.]);
    let petals: Vec<_> = spring.leaves.iter().map(|b| (b[2], b[10])).collect();
    assert!(petals.len() >= 25 && petals.len() <= 30);
    let lo = petals.iter().map(|b| b.0).fold(f32::INFINITY, f32::min);
    let hi = petals.iter().map(|b| b.0).fold(0., f32::max);
    assert!(hi / lo < 1.60);
    assert!(petals.iter().any(|b| b.1 == 1.));
    assert!(petals.iter().any(|b| b.1 < 0.7));
    for i in 1..=60 {
        p[2] = i as f32 / 60.;
        spring.update(&p, [1920., 1080.]);
        assert_eq!(
            spring
                .leaves
                .iter()
                .map(|b| (b[2], b[10]))
                .collect::<Vec<_>>(),
            petals
        );
    }
}
