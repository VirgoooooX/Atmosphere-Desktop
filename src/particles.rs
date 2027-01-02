use std::f32::consts::TAU;
pub(crate) mod taskbar;
use crate::icon_snow::Field;
#[derive(Default)]
struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}
// engine.js buildNormalAtlas. Generated on demand and released immediately after GPU upload
// so it does not pin 4 MiB of CPU RAM permanently when no raindrops are active.
pub fn build_atlas() -> Vec<u8> {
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
// Crosswind and vertical lift share the same moving vortices. Position is
// in logical pixels so adjacent objects respond together across render scales.
fn eddy(x: f32, y: f32, time: f32, drift: f32) -> (f32, f32) {
    let a = (x - drift * 1.6) * 0.009 + (y * 0.003 + time * 0.39).sin();
    let b = y * 0.012 + time * 0.57;
    let (ax, ay) = a.sin_cos();
    let (bx, by) = b.sin_cos();
    (ax * by, -0.75 * ay * bx)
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
fn residual_count(residue: f32) -> usize {
    (90. + 180. * residue.clamp(0.2, 1.)).round() as usize
}

impl Drop {
    const MAX_BEAD_SIZE: f32 = 24.;

    // Movers and stationary drops are contiguous by group. Consume at most one
    // bead per mover per frame, then let the usual lifetime path replace it.
    fn merge(drops: &mut [Self], dt: f32) {
        let n = drops.partition_point(|d| d.group == 0);
        let (beads, movers) = drops.split_at_mut(n);
        for d in movers.iter_mut().filter(|d| d.vy > 18. && d.age < d.life) {
            let mid_y = d.y + d.vy * dt * 0.5;
            let reach = (d.sz + Self::MAX_BEAD_SIZE) * 0.32;
            if let Some(bead) = beads.iter_mut().find(|b| {
                let dx = d.x - b.x;
                if dx.abs() >= reach {
                    return false;
                }
                let dy = b.y - mid_y;
                let r = (d.sz + b.sz) * 0.32;
                dx * dx + dy * dy < r * r && b.age > 0.1 && b.age < b.life
            }) {
                d.sz = d.sz.hypot(bead.sz * 0.8).min(36.);
                d.vy += bead.sz * 1.7;
                bead.age = bead.life;
            }
        }
    }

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
                // In drizzle only the fuller beads creep down the glass.
                if lvl == 1 {
                    d.vy *= (d.sz - 8.).max(0.) / 3.;
                }
                d.alpha = 0.38 + r() * 0.56;
                d.refract = 0.036 + d.sz / 16. * 0.018;
            }
            0 => {
                d.life = 3.5 + r() * 4.5;
                d.sz = if heavy {
                    6. + r().powf(1.45) * (Self::MAX_BEAD_SIZE - 6.)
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

const NEAR_RAIN_RANK: f32 = 0.74;

// Always yield a slot for each emitter, including those behind the desktop.
// This keeps swept contacts tied to their own prior tip across depth changes.
fn desktop_particles<'a>(
    batch: &'a mut [Sprite],
    depths: &'a [f32],
    near_end: Option<f32>,
    rain_rank: &'a [f32],
    leaf_layers: &'a [u8],
) -> impl Iterator<Item = (usize, &'a mut Sprite, [f32; 2], bool)> {
    let mut rain = rain_rank.iter();
    let mut foliage = leaf_layers.iter();
    batch.iter_mut().enumerate().filter_map(move |(idx, s)| {
        let (tip, optical) = match s[5] as i32 {
            -1 => (
                rain_tip(s),
                rain.next().is_some_and(|&d| d > NEAR_RAIN_RANK),
            ),
            -2 | -3 => ([s[0], s[1] + s[3] * 0.32], s[5] == -3.),
            -9 | -10 => ([s[0], s[1] + s[3] * 0.30], foliage.next() == Some(&2)),
            _ => return None,
        };
        let near = match near_end {
            Some(end) => depths.get(idx).is_some_and(|&z| z > 0. && z < end),
            None => optical,
        };
        Some((idx, s, tip, near))
    })
}

#[test]
fn desktop_particles_use_projected_depth_before_optical_class() {
    let mut batch = [-1., -1., -2., -3., -9., -10., -9., -10., -5.].map(|tile| {
        let mut s = [0.; 8];
        s[5] = tile;
        s
    });
    let mut flags = |z: &[f32], end| {
        desktop_particles(&mut batch, z, end, &[0.74, 0.75], &[0, 2, 2, 1])
            .map(|(_, _, _, near)| near)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        flags(&[], None),
        [false, true, false, true, false, true, true, false]
    );
    assert_eq!(flags(&[0.29; 9], Some(0.30)), [true; 8]);
    assert_eq!(
        flags(&[0.30, 0.65, 0., -1., 0.4, 0.5], Some(0.30)),
        [false; 8]
    );
}

// Desktop rain uses the same trajectories on CPU icon layers and GPU edges.
pub(crate) struct RainHit {
    pub x: f32,
    pub age: f32,
    strength: f32,
    slant: f32,
}

impl RainHit {
    pub fn new(x: f32, kind: usize, slant: f32) -> Self {
        let speed = match kind {
            5 | 13 => 0.77,
            7 | 8 => 1.12,
            _ => 1.,
        };
        Self {
            x,
            age: 0.,
            slant: slant.clamp(-0.85, 0.85),
            strength: speed * (0.85 + 0.3 * depth_jitter(x.to_bits() as usize, 4)),
        }
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.age += dt;
        self.age < 1.15
    }

    pub fn splash(&self, surface: f32, mut emit: impl FnMut(Sprite)) {
        let t = self.age;
        let seed = self.x.to_bits() as usize;
        let power = self.strength;
        // The impact flattens into an asymmetric glint that stays on the edge.
        let spread = 1. - (1. - t / 0.14).max(0.).powi(3);
        let flash = (1. - t / 0.16).max(0.);
        let drift = (depth_jitter(seed, 5) - 0.5 + self.slant) * spread * 5.;
        let width = (4. + 12. * spread) * power * (1. - t * 0.38);
        let alpha = (0.40 * (1. - t / 1.15) + 0.48 * flash) * power;
        emit([
            self.x + drift,
            surface - 0.72,
            width,
            2.1 + flash * 2.,
            0.,
            -16.,
            alpha.min(1.),
            surface,
        ]);
        self.spray(surface, emit);
    }

    // Curved icon rims supply their own contact highlight instead of the
    // straight wet mark used by the taskbar.
    pub fn spray(&self, surface: f32, mut emit: impl FnMut(Sprite)) {
        let t = self.age;
        if t > 0.36 {
            return;
        }
        let seed = self.x.to_bits() as usize;
        let power = self.strength;
        let flash = (1. - t / 0.16).max(0.);
        // A small fan of jets separates into individual streaks. Orient each
        // streak along its velocity and retire it as it meets the edge again.
        for i in 0..if power > 1. { 4 } else { 3 } {
            let age = t - i as f32 * 0.009;
            if age < 0. {
                continue;
            }
            let side = if i % 2 == 0 { -1. } else { 1. };
            let vx = (side * (17. + 40. * depth_jitter(seed, 6 + i)) + self.slant * 75.) * power;
            let up = (52. + 63. * depth_jitter(seed, 10 + i)) * power;
            let fraction = age * 440. / up;
            if fraction >= 1. {
                continue;
            }
            let vy = 880. * age - up;
            let x = self.x + vx * (age + 0.015);
            let y = surface - 1. - age * (up - 440. * age);
            let length = 2.1 + vx.hypot(vy) * (0.014 + flash * 0.028);
            let opacity = (0.84 - 0.52 * fraction) * (1. - fraction.powi(4));
            emit([
                x,
                y,
                length,
                1.75 + 0.6 * power,
                vy.atan2(vx),
                -16.,
                opacity,
                surface,
            ]);
        }
    }
}

fn rain_tip(s: &Sprite) -> [f32; 2] {
    [
        s[0] - s[4].sin() * s[3] * 0.5,
        s[1] + s[4].cos() * s[3] * 0.5,
    ]
}

fn depth_jitter(i: usize, group: usize) -> f32 {
    let mut x = (i as u32)
        .wrapping_mul(0x9e3779b9)
        .wrapping_add((group as u32 + 1).wrapping_mul(0x85ebca6b));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^= x >> 16;
    (x >> 8) as f32 / 16777216.
}
struct Distribution<'a> {
    leaf_size_v21: bool,
    spatial: bool,
    perceptual: u8,
    base_counts: [usize; 3],
    rain_rank: &'a [f32],
    snow: &'a [[f32; 10]],
    leaf_layers: &'a [u8],
    snow_far: usize,
    snow_mid: usize,
    snow_near: usize,
    leaf_near: usize,
    leaf_far: usize,
    leaf_mid: usize,
}
impl Distribution<'_> {
    // In a snow-covered version without an authored snow-depth attachment,
    // retain V2.1 foreground snow appearance, but do not infer occlusion or
    // collision. Additional foreground assignments compensate for the absence
    // of actual occlusion. The selected cohorts are stable; easing snow cover
    // gradually fades extra sprites through the near/far shape transition.
    fn optical_snow(&self, i: usize, s: &mut Sprite, mix: f32) {
        let Some(flake) = self.snow.get(i) else {
            return;
        };
        let layer = flake[9] as usize;
        if self.snow_near == 0 || layer > 1 {
            return;
        }
        let (n, k, base_n) = if layer == 0 {
            (
                self.snow_far,
                i,
                (self.snow_far as f32 * 0.12).round() as usize,
            )
        } else {
            (
                self.snow_mid,
                i.saturating_sub(self.snow_far),
                (self.snow_mid as f32 * 0.28).round() as usize,
            )
        };
        if n == 0 || k >= n {
            return;
        }
        let spread = |i: usize, n: usize, m: usize| n > 0 && (i + 1) * m / n != i * m / n;
        let base = spread(k, n, base_n);
        let target = (self.snow.len() + 1) / 3;
        let far_base = (self.snow_far as f32 * 0.12).round() as usize;
        let mid_base = (self.snow_mid as f32 * 0.28).round() as usize;
        let needed = target.saturating_sub(self.snow_near + far_base + mid_base);
        // Keep the old true-depth foreground cohort as a subset, then distribute
        // the remaining promotions to equalize the residual distant pools.
        let far_remaining = self.snow_far.saturating_sub(far_base);
        let mid_remaining = self.snow_mid.saturating_sub(mid_base);
        let far_extra = ((far_remaining as i64 - mid_remaining as i64 + needed as i64) / 2)
            .clamp(0, needed as i64) as usize;
        let extra = if layer == 0 {
            far_extra
        } else {
            needed - far_extra
        };
        let rank = k - k * base_n / n;
        let alternate = !base && spread(rank, n - base_n, extra);
        let amount = if base {
            1.
        } else if alternate {
            let phase = depth_jitter(i, 1) * 0.55;
            let t = ((mix - phase) / 0.45).clamp(0., 1.);
            t * t * (3. - 2. * t)
        } else {
            0.
        };
        if amount <= 0. {
            return;
        }
        let original = s[2];
        let near = (original * if layer == 0 { 2.35 } else { 1.55 }).min(17.);
        s[2] = original + (near - original) * amount;
        s[3] = s[2];
        if amount >= 0.5 {
            s[5] = -3.;
            s[6] *= 0.48 * (amount * 2. - 1.);
        } else {
            s[6] *= 1. - amount * 2.;
        }
    }

    fn assigned(&self, group: usize, i: usize, s: &mut Sprite) -> Option<f32> {
        let j = depth_jitter(i, group);
        let original = [s[2], s[3]];
        if self.spatial && self.perceptual > 0 && i >= self.base_counts[group] {
            // An independent, sparse middle/remote-air cohort. Its nearest
            // possible depth is well beyond the foreground; never promote
            // these extras into the legacy near allocation.
            let middle = depth_jitter(i, group + 19) < 0.24;
            let z = if middle {
                19. + 10. * j
            } else {
                match group {
                    0 => 38. + 50. * j,
                    1 => 48. + 42. * j,
                    _ => 33. + 23. * j,
                }
            };
            if group == 2 && s[5] == -10. {
                // Same biological size distribution as original foliage,
                // with a restrained far-readability floor. Far leaves still
                // have clearly smaller typical projected dimensions than near.
                let factor =
                    1.18 / (1. + z / 23.).powf(0.7) * (1. + 0.20 * ((z - 27.) / 10.).clamp(0., 1.));
                s[2] *= factor / 0.48;
                s[3] *= factor / 0.48;
            }
            return Some(z);
        }
        let z = match group {
            0 => {
                let d = *self.rain_rank.get(i)?;
                // Existing size/velocity quantile authored by the weather generator.
                // Keep the foreground cohort, width, opacity and velocity exactly.
                // Redistribute distant visual weight out of the middle cohort.
                let mid = if self.spatial { 0.52 } else { 0.40 };
                if d > NEAR_RAIN_RANK {
                    2.8 + 3.0 * j
                } else if d > mid {
                    8. + 20. * j
                } else {
                    // Preserve the authored rain alpha and narrow water streak;
                    // a small length floor helps distant falling rain register.
                    if self.spatial {
                        s[3] *= 1.10;
                    }
                    38. + 57. * j
                }
            }
            1 => {
                let layer = self.snow.get(i)?[9] as usize;
                // Allocate the same total pool against the measured visibility loss:
                // foreground ~70 at medium snow, not the old twelve. Far and mid
                // retain more raw particles because real geometry obscures them.
                let far_extra = (self.snow_far as f32 * 0.12).round() as usize;
                let mid_extra = (self.snow_mid as f32 * 0.28).round() as usize;
                let spread = |k: usize, n: usize, m: usize| n > 0 && (k + 1) * m / n != k * m / n;
                let mid_i = i.saturating_sub(self.snow_far);
                let promote = self.snow_near > 0
                    && ((layer == 0 && spread(i, self.snow_far, far_extra))
                        || (layer == 1 && spread(mid_i, self.snow_mid, mid_extra)));
                if promote {
                    // Soft foreground flakes retain their original trajectories.
                    // Convert a selected source cohort once per spawn slot; no extra
                    // particles or alpha gain and no position-conditioned snapping.
                    s[5] = -3.;
                    s[2] = (s[2] * if layer == 0 { 2.35 } else { 1.55 }).min(17.);
                    s[3] = s[2];
                    s[6] *= 0.48;
                    2.6 + 2.8 * j
                } else {
                    let remaining = self.snow_mid.saturating_sub(mid_extra);
                    let rank = mid_i.saturating_sub(mid_i * mid_extra / self.snow_mid.max(1));
                    let deeper = self.spatial
                        && layer == 1
                        && spread(rank, remaining, (remaining as f32 * 0.28).round() as usize);
                    if deeper {
                        // Move some optically dominant mid flakes away. Keep the
                        // soft foreground exactly as authored and the far flakes
                        // visibly smaller than the middle ones.
                        s[2] *= 0.78;
                        s[3] = s[2];
                        48. + 47. * j
                    } else {
                        match layer {
                            0 => {
                                if self.spatial {
                                    s[2] *= 1.14;
                                    s[3] = s[2];
                                }
                                48. + 47. * j
                            }
                            1 => 12. + 17. * j,
                            _ => 1.7 + 2.3 * j,
                        }
                    }
                }
            }
            2 => {
                let layer = *self.leaf_layers.get(i)?;
                let petal = s[5] == -9.;
                let ordinal =
                    i.saturating_sub(self.leaf_layers.len().saturating_sub(self.leaf_near));
                // Autumn near layer has large leaves; move only alternating near
                // originals into genuine mid distance, optically reduce their size.
                // Spring petal size remains the approved narrow range.
                let mid_ordinal = i.saturating_sub(self.leaf_far);
                if layer == 2 && !petal && ordinal != 0 {
                    // Only one original extra-large leaf stays foreground. The
                    // others become medium leaves, reducing near visual dominance.
                    s[2] *= 0.52;
                    s[3] *= 0.52;
                    if self.spatial && ordinal.is_multiple_of(3) {
                        32. + 25. * j
                    } else {
                        10. + 12. * j
                    }
                } else if layer == 1 && mid_ordinal.is_multiple_of(if petal { 4 } else { 2 }) {
                    // Normal medium-size leaves or petals also cross the near
                    // space; near count is balanced but no large-leaf flood.
                    if !petal {
                        s[2] *= 0.72;
                        s[3] *= 0.72;
                    }
                    if petal { 3.6 + 1.9 * j } else { 2.8 + 2.8 * j }
                } else if layer == 1
                    && self.spatial
                    && mid_ordinal % 4 == (if petal { 2 } else { 1 })
                {
                    // Stable independent depth cohort. Flowers retain their
                    // deliberately narrow authored size; leaves use the same
                    // individual biological size sample and perspective below.
                    32. + 25. * j
                } else if layer == 1 && petal && mid_ordinal + 1 == self.leaf_mid {
                    32. + 13. * j
                } else {
                    match layer {
                        0 => {
                            if !petal {
                                s[2] *= 1.15;
                                s[3] *= 1.15;
                            }
                            32. + 25. * j
                        }
                        1 => {
                            if !petal {
                                s[2] *= 0.83;
                                s[3] *= 0.83;
                            }
                            9. + 12. * j
                        }
                        _ => {
                            if !petal {
                                s[2] *= 0.85;
                                s[3] *= 0.85;
                            }
                            if petal { 3.5 + 1.9 * j } else { 2.5 + 2.8 * j }
                        }
                    }
                }
            }
            _ => return None,
        };
        if group == 2 && self.leaf_size_v21 && s[5] == -10. {
            // Restore the independent biological size sample by removing the
            // generator's original layer scale, then apply smooth bounded
            // perspective to the already-balanced distance. No arbitrary quota
            // for large leaves: every original leaf has its own physical size.
            let serial_layer = *self.leaf_layers.get(i)? as usize;
            let near_limit = 0.88 + 0.12 * ((z - 6.) / 6.).clamp(0., 1.);
            let readability = if self.spatial {
                1. + 0.20 * ((z - 27.) / 10.).clamp(0., 1.)
            } else {
                1.
            };
            let factor = near_limit * 1.18 / (1. + z / 23.).powf(0.7) * readability;
            let scale = factor / [0.48, 0.92, 1.52][serial_layer];
            s[2] = original[0] * scale;
            s[3] = original[1] * scale;
        }
        Some(z)
    }
}

#[derive(Default)]
struct ContactTrack {
    last: Option<([f32; 2], f32)>,
    flight: Option<[f32; 3]>,
    contact: Option<crate::depth::Contact>,
    velocity: [f32; 3],
    age: f32,
    expired: bool,
    released: Option<([f32; 3], [f32; 3], f32)>,
}

#[derive(Default)]
struct RainRipple {
    position: [f32; 3],
    age: f32,
}

#[derive(Default)]
struct SurfaceParticles {
    tracks: [Vec<ContactTrack>; 3],
    ripples: Vec<RainRipple>,
    flight_time: f32,
    hits: u64,
    #[cfg(test)]
    hit_classes: [[u64; 7]; 3],
    #[cfg(test)]
    ended: [[u64; 7]; 3],
    slides: u64,
    peak: usize,
}

impl SurfaceParticles {
    fn clear_contact_state(&mut self) {
        for track in self.tracks.iter_mut().flatten() {
            track.contact = None;
            track.released = None;
            track.age = 0.;
            track.expired = false;
        }
        self.ripples.clear();
        self.hits = 0;
        self.slides = 0;
        self.peak = 0;
        #[cfg(test)]
        {
            self.hit_classes = [[0; 7]; 3];
            self.ended = [[0; 7]; 3];
        }
    }
    fn apply(
        &mut self,
        map: &crate::depth::DepthMap,
        batch: &mut [Sprite],
        depths: &mut Vec<f32>,
        viewport: [f32; 2],
        dt: f32,
        distribution: Option<&Distribution>,
        allow_contact: bool,
        secondary: Option<&crate::depth::DepthMap>,
        scene_scale: f32,
        far_start: f32,
    ) {
        use crate::depth::ContactKind;
        self.flight_time += dt;
        depths.resize(batch.len(), -1.);
        let mut counts = [0usize; 3];
        let mut occupied = self
            .tracks
            .iter()
            .flat_map(|v| v.iter())
            .filter(|t| t.contact.is_some() || t.released.is_some())
            .count();
        for (index, s) in batch.iter_mut().enumerate() {
            let tile = s[5] as i32;
            let group = match tile {
                -1 => 0,
                -2 | -3 => 1,
                -9 | -10 => 2,
                _ => continue,
            };
            let i = counts[group];
            counts[group] += 1;
            // Botanical mid/far layers intentionally stay closer than precipitation.
            // Fixed deterministic assignment, independent of original opacity/size RNG.
            let legacy_z = match group {
                0 if i % 12 == 0 => [6., 12., 40., 55., 18., 28., 80.][(i / 12) % 7],
                0 => [90., 28., 1.5, 28., 90., 28., 1.5][i % 7],
                1 if tile == -3 => 1.5,
                1 => {
                    if i % 2 == 0 {
                        90.
                    } else {
                        28.
                    }
                }
                _ => [55., 12., 18., 1.5, 38., 9., 24.][i % 7],
            };
            let nominal_ref = distribution
                .and_then(|d| d.assigned(group, i, s))
                .unwrap_or(legacy_z);
            let scale = if scene_scale.is_finite() && scene_scale > 0. {
                scene_scale
            } else {
                map.particle_scale()
            };
            // A stable majority of distant particles occupies genuine air
            // beyond visible mid-distance geometry. Retain a bridging cohort
            // in the original depth band; never force a trajectory toward a
            // landmark. Optical sizes still refer to the species/cohort scale.
            let deep_far = nominal_ref > 30.
                && distribution.is_some_and(|d| d.spatial)
                && depth_jitter(i, group + 11) > 0.22;
            let start = if deep_far { far_start.max(30.) } else { 30. };
            let reference = if deep_far {
                start + (nominal_ref - 30.) * 0.82
            } else {
                nominal_ref
            };
            let nominal = (reference * scale).clamp(map.near, map.far);
            if distribution.is_none() {
                depths[index] = map.encode_z(nominal);
            }
            if self.tracks[group].len() <= i {
                self.tracks[group].resize_with(i + 1, ContactTrack::default);
            }
            let track = &mut self.tracks[group][i];
            // The original emitter still owns identity, size, opacity, rotation, wind and
            // lifetime. Its screen velocity is a calibrated wind/terminal fall input;
            // integrate physical world positions and a small independent optical-axis
            // component, then project, rather than assigning a fixed screen-plane depth.
            let tip = [s[0], s[1]];
            let uv = map.screen_uv(tip, viewport);
            let phase =
                i as f32 * 1.618_034 + self.flight_time * (0.23 + 0.17 * depth_jitter(i, group));
            let fraction = match group {
                0 => 0.10,
                1 => 0.18,
                _ => 0.28,
            };
            let (lo, hi) = if nominal_ref < 6. {
                (0.5 * scale, 5.999 * scale)
            } else if nominal_ref <= 30. {
                (6.001 * scale, 29.999 * scale)
            } else {
                ((start + 0.001) * scale, (start + 120.) * scale)
            };
            let lo = lo.max(map.near);
            let hi = hi.min(map.far);
            let amplitude = (nominal * fraction)
                .min((nominal - lo).max(0.))
                .min((hi - nominal).max(0.));
            let z = if distribution.is_some() {
                nominal + amplitude * phase.sin()
            } else {
                nominal
            };
            let previous = track.last.replace((uv, z));
            let mut wrapped = previous.is_some_and(|(p, z0)| {
                (p[0] - uv[0]).abs() > 0.15
                    || (p[1] - uv[1]).abs() > 0.18
                    || (z0 - z).abs() > z * 0.15
            });
            let old_world = track.flight;
            let mut world = if !wrapped
                && let Some((prev, z0)) = previous
                && let Some(position) = old_world
            {
                let a = map.unproject(prev, nominal);
                let b = map.unproject(uv, nominal);
                let u = map.unproject([0.5, 0.5], z0);
                let v = map.unproject([0.5, 0.5], z);
                std::array::from_fn(|q| position[q] + b[q] - a[q] + v[q] - u[q])
            } else {
                map.unproject(uv, z)
            };
            // Recycle only after the actual projected flight leaves the viewport.
            // Spawn just outside a natural upstream edge, with no target/geometry bias.
            if distribution.is_some()
                && track.contact.is_none()
                && track.released.is_none()
                && let Some([u, v, _]) = map.project(world)
            {
                let sc = map.uv_screen([u, v], viewport);
                let margin = 45.;
                let rnd = (depth_jitter(i, group) + 0.618_034 * self.flight_time).fract();
                let spawn = if sc[1] > viewport[1] + margin {
                    Some([rnd * viewport[0] * 0.85, -margin])
                } else if sc[0] > viewport[0] + margin {
                    Some([-margin, rnd * viewport[1] * 0.85])
                } else {
                    None
                };
                if let Some(pos) = spawn {
                    world = map.unproject(map.screen_uv(pos, viewport), z);
                    wrapped = true;
                }
            }
            track.flight = Some(world);
            if let Some([u, v, cz]) = map.project(world) {
                let screen = map.uv_screen([u, v], viewport);
                s[0] = screen[0];
                s[1] = screen[1];
                let ratio = (nominal / cz).powf(0.45).clamp(0.86, 1.16);
                if group != 0 {
                    s[2] *= ratio;
                    s[3] *= ratio;
                }
                depths[index] = map.encode_z(cz);
            } else {
                depths[index] = map.encode_z(nominal);
            }
            if wrapped || previous.is_none() {
                if track.contact.take().is_some() || track.released.take().is_some() {
                    occupied = occupied.saturating_sub(1);
                }
                track.expired = false;
                track.age = 0.;
            }
            // A finite contact subset keeps weather costs bounded; every particle shares
            // the same world projection and independent per-pixel depth occlusion.
            if !allow_contact
                || nominal_ref <= 1.5
                || (group == 0 && i % 8 != 0)
                || (group == 1 && i % 6 != 0)
            {
                continue;
            }
            if track.expired {
                s[6] = 0.;
                continue;
            }
            let kind = match tile {
                -1 => ContactKind::Rain,
                -2 | -3 => ContactKind::Snow,
                -9 => ContactKind::Petal,
                _ => ContactKind::Leaf,
            };
            if let Some((mut pos, mut vel, elapsed)) = track.released.take() {
                let e = elapsed + dt;
                vel[2] -= 9.81 * dt;
                for q in 0..3 {
                    pos[q] += vel[q] * dt;
                }
                if e < 0.45
                    && let Some([u, v, cz]) = map.project(pos)
                {
                    let screen = map.uv_screen([u, v], viewport);
                    s[0] = screen[0];
                    s[1] = screen[1];
                    s[6] *= (1. - e / 0.45).clamp(0., 1.);
                    depths[index] = map.encode_z(cz);
                    track.released = Some((pos, vel, e));
                    continue;
                }
                occupied = occupied.saturating_sub(1);
                track.expired = true;
                s[6] = 0.;
                continue;
            }
            if let Some(mut contact) = track.contact.take() {
                track.age += dt;
                let life = if group == 0 {
                    0.75
                } else if contact.class == 4 {
                    2.2
                } else {
                    4.2
                };
                let good = track.age < life
                    && map.advance_contact(&mut contact, &mut track.velocity, kind, dt)
                    && secondary.is_none_or(|m| m.confirm_support(&contact, 0.16));
                if good && let Some([u, v, cz]) = map.project(contact.position) {
                    let screen = map.uv_screen([u, v], viewport);
                    s[0] = screen[0];
                    s[1] = screen[1];
                    s[6] *= ((life - track.age) / 0.35).clamp(0., 1.);
                    if group == 0 {
                        s[3] = s[3].min(7.);
                        s[2] = s[2].min(2.5);
                        s[4] = 0.;
                    } else {
                        s[3] = (s[2] * 0.42).max(1.);
                        s[4] *= 0.35;
                    }
                    // Slightly in front of the supporting surface, not a depth-test bypass.
                    depths[index] = map.encode_z(cz * 0.985);
                    track.contact = Some(contact);
                    continue;
                }
                if track.age < life
                    && let Some([u, v, cz]) = map.project(contact.position)
                {
                    let screen = map.uv_screen([u, v], viewport);
                    s[0] = screen[0];
                    s[1] = screen[1];
                    depths[index] = map.encode_z(cz * 0.985);
                    track.released = Some((contact.position, track.velocity, 0.));
                    continue;
                }
                occupied = occupied.saturating_sub(1);
                track.expired = true;
                s[6] = 0.;
                continue;
            }
            if !wrapped
                && let Some(a) = old_world
                && occupied < 32
            {
                let (a, b) = if group == 0 {
                    let offset = [-s[4].sin() * s[3] * 0.5, s[4].cos() * s[3] * 0.5];
                    let tip = |point| {
                        if let Some([u, v, z]) = map.project(point) {
                            let sc = map.uv_screen([u, v], viewport);
                            map.unproject(
                                map.screen_uv([sc[0] + offset[0], sc[1] + offset[1]], viewport),
                                z,
                            )
                        } else {
                            point
                        }
                    };
                    (tip(a), tip(world))
                } else {
                    (a, world)
                };
                if let Some(contact) = map.swept(a, b)
                    && secondary.is_none_or(|m| m.confirm_support(&contact, 0.16))
                {
                    self.hits += 1;
                    #[cfg(test)]
                    {
                        self.hit_classes[group][contact.class as usize] += 1;
                    }
                    if group == 1 || (group == 0 && contact.class == 4) {
                        // Only an actual visible water surface can receive a world ripple.
                        if group == 0 && self.ripples.len() < 16 {
                            self.ripples.push(RainRipple {
                                position: contact.position,
                                age: 0.,
                            });
                        }
                        #[cfg(test)]
                        {
                            self.ended[group][contact.class as usize] += 1;
                        }
                        track.expired = true;
                        s[6] = 0.;
                        continue;
                    }
                    if let Some([u, v, cz]) = map.project(contact.position) {
                        let screen = map.uv_screen([u, v], viewport);
                        s[0] = screen[0];
                        s[1] = screen[1];
                        if group == 0 {
                            s[3] = s[3].min(7.);
                            s[2] = s[2].min(2.5);
                            s[4] = 0.;
                        } else {
                            s[3] = (s[2] * 0.42).max(1.);
                            s[4] *= 0.35;
                        }
                        depths[index] = map.encode_z(cz * 0.985);
                        track.velocity = [0.; 3];
                        track.contact = Some(contact);
                        track.age = 0.;
                        occupied += 1;
                        self.slides += 1;
                        self.peak = self.peak.max(occupied);
                    }
                }
            }
        }
    }

    fn draw_ripples(
        &mut self,
        map: &crate::depth::DepthMap,
        viewport: [f32; 2],
        dt: f32,
        batch: &mut Vec<Sprite>,
        depths: &mut Vec<f32>,
    ) {
        self.ripples.retain_mut(|r| {
            r.age += dt;
            if r.age >= 0.55 {
                return false;
            }
            let mut center = r.position;
            center[2] += 0.008;
            let Some([u, v, z]) = map.project(center) else {
                return false;
            };
            let pos = map.uv_screen([u, v], viewport);
            // A small true horizontal ring, projected rather than painted at screen bottom.
            let radius = 0.025 + 0.19 * r.age / 0.55;
            let offset = |axis: usize| {
                let mut p = center;
                p[axis] += radius;
                let [u, v, _] = map.project(p)?;
                let q = map.uv_screen([u, v], viewport);
                Some([q[0] - pos[0], q[1] - pos[1]])
            };
            let (Some(a), Some(b)) = (offset(0), offset(1)) else {
                return false;
            };
            let (xx, xy, yy) = (
                a[0] * a[0] + b[0] * b[0],
                a[0] * a[1] + b[0] * b[1],
                a[1] * a[1] + b[1] * b[1],
            );
            let spread = ((xx - yy).powi(2) + 4. * xy * xy).sqrt();
            let major = ((xx + yy + spread) * 0.5).max(0.).sqrt() * 2.;
            let minor = ((xx + yy - spread) * 0.5).max(0.).sqrt() * 2.;
            if major >= 1.
                && minor >= 0.20
                && pos[0] >= -major
                && pos[0] <= viewport[0] + major
                && pos[1] >= -major
                && pos[1] <= viewport[1] + major
            {
                // Keep the original thin-ring appearance. All fragments use scene depth.
                batch.push([
                    pos[0],
                    pos[1],
                    major.min(60.),
                    minor.clamp(0.8, 40.),
                    0.5 * (2. * xy).atan2(xx - yy),
                    -5.,
                    0.22 * (1. - r.age / 0.55),
                    0.,
                ]);
                depths.push(map.encode_z(z * 0.995));
            }
            true
        });
    }
}

#[derive(Default)]
struct AmbientTrack {
    position: Option<[f32; 3]>,
    last_uv: Option<[f32; 2]>,
    last_z: f32,
    habitat: Option<[f32; 3]>,
}

#[derive(Default)]
struct AmbientParticles {
    tracks: Vec<AmbientTrack>,
    habitat: Option<Vec<[f32; 3]>>,
}

impl AmbientParticles {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn apply(
        &mut self,
        map: &crate::depth::DepthMap,
        batch: &mut [Sprite],
        depths: &mut [f32],
        slots: &[(usize, usize)],
        viewport: [f32; 2],
        frame: (f32, f32),
    ) {
        let (animation_time, scene_scale) = frame;
        for &(index, id) in slots {
            let s = &mut batch[index];
            if self.tracks.len() <= id {
                self.tracks.resize_with(id + 1, AmbientTrack::default);
            }
            let track = &mut self.tracks[id];
            let j = depth_jitter(id, 3);
            let phase = TAU * j;
            let old = track.position;
            let world = if s[5] == -7. {
                // Low, independent 3-D flight around visible vegetation/ground.
                // No gravity, sticking, or artificial contacts with an occluding silhouette.
                // The scene switch already clears ambient tracks and their habitat.
                let habitat = self.habitat.get_or_insert_with(|| map.ambient_habitat());
                if habitat.is_empty() {
                    s[6] = 0.;
                    continue;
                }
                let origin = *track.habitat.get_or_insert_with(|| {
                    habitat[(j * habitat.len() as f32).floor() as usize % habitat.len()]
                });
                // Ease into a different hover point after each short, irregular flight.
                let cycle = animation_time * (0.21 + 0.14 * j) + phase;
                let n = cycle.floor() as usize;
                let u = (cycle.fract() * (1.28 + 0.72 * j)).min(1.);
                let ease = u * u * (3. - 2. * u);
                let wander = |axis| {
                    let a = depth_jitter(id + axis, n);
                    let b = depth_jitter(id + axis, n + 1);
                    2. * (a + (b - a) * ease) - 1.
                };
                let radius = 0.32 + 0.75 * j;
                let candidate = [
                    origin[0] + radius * wander(2) + 0.044 * (cycle * 9.).sin(),
                    origin[1] + radius * wander(90),
                    origin[2] + 0.42 + 0.25 * j + 0.31 * wander(180) + 0.04 * (cycle * 11.).sin(),
                ];
                // Conservative avoidance of actual visible upward-facing surfaces only.
                // Unknown/hidden obstacles are not inferred from screen-depth crossing.
                if let Some(prev) = old
                    && let Some(c) = map.swept(prev, candidate)
                {
                    [
                        c.position[0] + c.normal[0] * 0.14,
                        c.position[1] + c.normal[1] * 0.14,
                        c.position[2] + c.normal[2] * 0.14 + 0.12,
                    ]
                } else {
                    candidate
                }
            } else {
                // Airborne pollen/motes: maintain a free world trajectory from the legacy
                // gentle wind, including a slowly changing optical-axis component.
                let uv = map.screen_uv([s[0], s[1]], viewport);
                let nominal = ((2.8 + 17. * j) * scene_scale).clamp(map.near, map.far);
                let z = (nominal * (1. + 0.12 * (animation_time * 0.31 + phase).sin()))
                    .clamp(map.near, map.far);
                let next = if let (Some(prev), Some(last)) = (old, track.last_uv)
                    && (last[0] - uv[0]).abs() < 0.16
                    && (last[1] - uv[1]).abs() < 0.16
                {
                    let a = map.unproject(last, nominal);
                    let b = map.unproject(uv, nominal);
                    let c = map.unproject([0.5, 0.5], track.last_z);
                    let d = map.unproject([0.5, 0.5], z);
                    std::array::from_fn(|i| prev[i] + b[i] - a[i] + d[i] - c[i])
                } else {
                    map.unproject(uv, z)
                };
                track.last_uv = Some(uv);
                track.last_z = z;
                next
            };
            track.position = Some(world);
            if let Some([u, v, z]) = map.project(world) {
                let pos = map.uv_screen([u, v], viewport);
                s[0] = pos[0];
                s[1] = pos[1];
                // Small freely floating highlights soften with distance; keep the
                // existing authored blinking and optical glow rather than increasing alpha.
                if s[5] == -7. {
                    let factor = (6. * scene_scale / z).sqrt().clamp(0.35, 1.15);
                    s[2] *= factor;
                    s[3] *= factor;
                }
                depths[index] = map.encode_z(z);
            } else {
                s[6] = 0.;
            }
        }
    }
}

#[derive(Default)]
pub struct Weather {
    key: Option<(usize, usize, usize, bool, bool, bool, bool)>,
    pub effects: crate::pack::SceneEffects,
    rng: Random,
    extra_rng: Random,
    base_counts: [usize; 3],
    #[cfg(test)]
    seed_override: u32,
    previous: f32,
    drops: Vec<Drop>,
    children: Vec<Drop>,
    rain: Vec<Sprite>,
    snow: Vec<[f32; 10]>,
    pub(crate) flash_center: [f32; 2],
    glass_start: f32,
    last_wind: f32,
    taskbar: Option<taskbar::Edge>,
    pub(crate) icons: Field,
    lights: Vec<Sprite>,
    leaves: Vec<[f32; 12]>,
    next_flash: f32,
    echo: f32,
    flash: f32,
    drift: f32,
    shoot: Sprite,
    next_shoot: f32,
    pub batch: Vec<Sprite>,
    previous_sprites: Vec<(Sprite, [f32; 2])>,
    previous_depths: Vec<f32>,
    pub depths: Vec<f32>,
    surface: SurfaceParticles,
    ambient: AmbientParticles,
    ambient_slots: Vec<(usize, usize)>,
    depth_enabled: bool,
    contact_anchor: Option<u8>,
    depth_identity: Option<(u32, u32)>,
    secondary_identity: Option<(u32, u32)>,
    pub scene_scale: f32,
    pub scene_far_start: f32,
    pub spatial_distribution: bool,
    pub perceptual_density: u8,
    pub distribution_v2: bool,
    pub leaf_size_v21: bool,
    rain_rank: Vec<f32>,
    leaf_layers: Vec<u8>,
    fade_start: f32,
    active_count: usize,
}
impl Weather {
    #[cfg(test)]
    pub(crate) fn taskbar_snow_depth(&self) -> f32 {
        self.taskbar.as_ref().unwrap().mean_depth()
    }
    /// Local viewport units, matching the particle projection, never render-target pixels.
    pub fn set_taskbar_top(&mut self, top: Option<f32>) {
        match (&mut self.taskbar, top) {
            (Some(edge), Some(y)) if edge.top != y => {
                // Accumulation, wet traces and resting leaves are edge-relative.
                // Discard just the crossings from the previous position.
                edge.top = y;
                edge.reset_flights();
            }
            (None, Some(y)) => self.taskbar = Some(taskbar::Edge::new(y)),
            (_, None) => self.taskbar = None,
            _ => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn qa_seed(&mut self, seed: u32) {
        self.seed_override = seed;
    }
    pub fn glass_opacity(&self) -> f32 {
        if self.effects.glass_drops == crate::pack::GlassDropsMode::Off {
            return 0.;
        }
        crate::model::layer_ease(self.previous - self.glass_start, 0.48)
    }

    #[cfg(test)]
    pub fn update_with_depth(
        &mut self,
        p: &[f32; 32],
        viewport: [f32; 2],
        map: Option<&crate::depth::DepthMap>,
    ) -> [f32; 4] {
        self.update_with_scene_depth(p, viewport, map, None)
    }
    #[cfg(test)]
    pub fn update_with_scene_depth(
        &mut self,
        p: &[f32; 32],
        viewport: [f32; 2],
        map: Option<&crate::depth::DepthMap>,
        optical_snow: Option<f32>,
    ) -> [f32; 4] {
        self.update_with_anchor_depth(p, viewport, map, map.map(|_| 0), None, optical_snow)
    }
    /// Encode all selected particles for visibility. Contacts are only permitted
    /// on one exact authored geometry; mixed or missing anchors must not invent
    /// a surface between visibly blended original pictures.
    pub fn update_with_anchor_depth(
        &mut self,
        p: &[f32; 32],
        viewport: [f32; 2],
        map: Option<&crate::depth::DepthMap>,
        contact_anchor: Option<u8>,
        secondary: Option<&crate::depth::DepthMap>,
        optical_snow: Option<f32>,
    ) -> [f32; 4] {
        let old_time = self.previous;
        let mode = map.is_some();
        let contact_anchor = contact_anchor.filter(|_| mode);
        let depth_identity = map.map(crate::depth::DepthMap::identity);
        let secondary_identity = secondary.map(crate::depth::DepthMap::identity);
        self.secondary_identity = secondary_identity;
        if self.contact_anchor != contact_anchor || self.depth_identity != depth_identity {
            // Shared pack/camera keeps the native airborne weather pool stable across snow
            // weights. Revoke old contacts at anchor changes, but do not pop the batch.
            let scene_changed = self.depth_identity.map(|id| id.0) != depth_identity.map(|id| id.0);
            if scene_changed {
                self.surface = Default::default();
                self.ambient.clear();
            } else {
                self.surface.clear_contact_state();
            }
            self.contact_anchor = contact_anchor;
            self.depth_identity = depth_identity;
            if scene_changed {
                // No transformed previous sprite may survive a different scene.
                self.icons = std::mem::take(&mut self.icons).reset_flights();
                if let Some(bar) = &mut self.taskbar {
                    bar.reset_flights();
                }
                self.depths.clear();
                self.batch.clear();
                self.active_count = 0;
                self.previous_depths.clear();
                self.previous_sprites.clear();
            }
        }
        if self.depth_enabled != mode {
            self.surface = Default::default();
            self.ambient.clear();
            self.depth_enabled = mode;
            self.depths.clear();
            self.previous_depths.clear();
        }
        let frame = self.update(p, viewport);
        self.depths.clear();
        // Flat scenes have only 5–22 native foreground flakes. Use the same
        // optical foreground allocation as depth scenes for desktop interaction.
        let flat_desktop = !mode
            && !self.distribution_v2
            && !self.snow.is_empty()
            && (self.taskbar.is_some() || !self.icons.is_empty());
        let distribution = (self.distribution_v2 || flat_desktop).then(|| Distribution {
            leaf_size_v21: self.leaf_size_v21,
            spatial: self.spatial_distribution && mode,
            perceptual: self.perceptual_density,
            base_counts: self.base_counts,
            rain_rank: &self.rain_rank[..self.base_counts[0]],
            snow: &self.snow[..self.base_counts[1]],
            leaf_layers: &self.leaf_layers[..self.base_counts[2]],
            snow_far: self.snow[..self.base_counts[1]]
                .iter()
                .filter(|d| d[9] == 0.)
                .count(),
            snow_mid: self.snow[..self.base_counts[1]]
                .iter()
                .filter(|d| d[9] == 1.)
                .count(),
            snow_near: self.snow[..self.base_counts[1]]
                .iter()
                .filter(|d| d[9] == 2.)
                .count(),
            leaf_near: self.leaf_layers[..self.base_counts[2]]
                .iter()
                .filter(|&&z| z == 2)
                .count(),
            leaf_far: self.leaf_layers[..self.base_counts[2]]
                .iter()
                .filter(|&&z| z == 0)
                .count(),
            leaf_mid: self.leaf_layers[..self.base_counts[2]]
                .iter()
                .filter(|&&z| z == 1)
                .count(),
        });
        let dt = (p[2] - old_time).clamp(0., crate::MAX_STEP);
        let mut near_end = None;
        if let Some(map) = map {
            let scale = if self.scene_scale.is_finite() && self.scene_scale > 0. {
                self.scene_scale
            } else {
                map.particle_scale()
            };
            near_end = Some(map.encode_z(6. * scale));
            self.surface.apply(
                map,
                &mut self.batch[..self.active_count],
                &mut self.depths,
                viewport,
                dt,
                distribution.as_ref(),
                contact_anchor.is_some(),
                secondary,
                scale,
                if self.scene_far_start.is_finite() && self.scene_far_start >= 30. {
                    self.scene_far_start
                } else {
                    map.weather_far_start()
                },
            );
            self.depths.resize(self.batch.len(), -1.);
            for (d, old) in self
                .depths
                .iter_mut()
                .skip(self.active_count)
                .zip(&self.previous_depths)
            {
                *d = *old;
            }
            self.ambient.apply(
                map,
                &mut self.batch[..self.active_count],
                &mut self.depths[..self.active_count],
                &self.ambient_slots,
                viewport,
                (p[2], scale),
            );
            self.surface
                .draw_ripples(map, viewport, dt, &mut self.batch, &mut self.depths);
        } else if let (Some(mix), Some(d)) = (
            optical_snow.or(flat_desktop.then_some(0.)),
            distribution.as_ref(),
        ) {
            for (i, s) in self
                .batch
                .iter_mut()
                .take(self.active_count)
                .filter(|s| matches!(s[5] as i32, -2 | -3))
                .enumerate()
            {
                d.optical_snow(i, s, mix.clamp(0., 1.));
            }
        }
        // Screen-space collisions need the final projected positions, while
        // each emitter still has a stable index within its original group.
        if !self.icons.is_empty() {
            self.icons.advance(p, dt);
        }
        if !self.icons.is_empty() && (!self.rain.is_empty() || !self.snow.is_empty()) {
            for (slot, (idx, s, tip, near)) in desktop_particles(
                &mut self.batch[..self.active_count],
                &self.depths,
                near_end,
                &self.rain_rank,
                &self.leaf_layers,
            )
            .enumerate()
            {
                if matches!(s[5], -9. | -10.) {
                    continue; // Petals and leaves currently rest only on the taskbar.
                }
                let visible = |hit| {
                    let hidden = |m: &crate::depth::DepthMap| {
                        taskbar::hidden_at(m, m.screen_uv(hit, viewport), self.depths[idx])
                    };
                    !map.is_some_and(hidden) || secondary.is_some_and(|m| !hidden(m))
                };
                // Track every emitter even when it leaves the foreground.
                if self.icons.collide(slot, tip, near && s[6] > 0., visible) && near {
                    s[6] = 0.;
                }
            }
        }
        if let Some(mut bar) = self.taskbar.take() {
            bar.update(self, p, viewport, dt, (map, secondary), near_end);
            self.taskbar = Some(bar);
        }
        if map.is_some() {
            // Additional far/mid sprites are appended for stable simulation
            // slot identity. Draw them before their respective original group,
            // so they cannot visually paint over the original near cohort.
            // Rotate only complete contiguous weather segments; previous
            // transitions, atmosphere and detached ripples keep their order.
            if self.perceptual_density > 0 {
                for g in 0..3 {
                    let base = self.base_counts[g];
                    let actual = [self.rain.len(), self.snow.len(), self.leaves.len()][g];
                    if actual <= base || base == 0 {
                        continue;
                    }
                    let same_group = |s: &Sprite| match g {
                        0 => s[5] == -1.,
                        1 => matches!(s[5] as i32, -2 | -3),
                        _ => matches!(s[5] as i32, -9 | -10),
                    };
                    if let Some(begin) = self.batch[..self.active_count].iter().position(same_group)
                    {
                        let end = begin + actual;
                        if end <= self.active_count && self.batch[begin..end].iter().all(same_group)
                        {
                            self.batch[begin..end].rotate_left(base);
                            self.depths[begin..end].rotate_left(base);
                        }
                    }
                }
            }
            self.depth_enabled = true;
        }
        frame
    }
    #[cfg(test)]
    pub(crate) fn qa_water_ripples(&self) -> usize {
        self.surface.ripples.len()
    }
    #[cfg(test)]
    pub(crate) fn qa_depth_binding(&self) -> (Option<(u32, u32)>, Option<u8>, Option<(u32, u32)>) {
        (
            self.depth_identity,
            self.contact_anchor,
            self.secondary_identity,
        )
    }
    #[cfg(test)]
    pub fn depth_stats(&self) -> (u64, u64, usize) {
        (self.surface.hits, self.surface.slides, self.surface.peak)
    }
    #[cfg(test)]
    pub fn depth_hit_classes(&self) -> ([[u64; 7]; 3], [[u64; 7]; 3]) {
        (self.surface.hit_classes, self.surface.ended)
    }
    #[cfg(test)]
    pub fn depth_contact_samples(&self) -> Vec<(usize, usize, u8, f32, [f32; 3])> {
        self.surface
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(g, tr)| {
                tr.iter()
                    .enumerate()
                    .filter_map(move |(i, t)| t.contact.map(|c| (g, i, c.class, t.age, c.position)))
            })
            .collect()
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
        let glass_on = self.effects.glass_drops != crate::pack::GlassDropsMode::Off;
        let botanical = match p[31] as usize {
            4 if !self.effects.petals => 0,
            1..=3 if !self.effects.leaves => 0,
            b => b,
        };
        let flies_on = p[30] > 0. && self.effects.fireflies;
        let lingering = glass_on && !rain && residue > 0.06;
        let dust_on = self.effects.dust;
        let key = (k, l, botanical, flies_on, lingering, dust_on, glass_on);
        let init = self.key != Some(key) || t < self.previous;
        if init {
            let mut previous_sprites = Vec::new();
            let mut previous_depths = Vec::new();
            for (i, v) in std::mem::take(&mut self.batch)
                .into_iter()
                .take(self.active_count)
                .enumerate()
            {
                if v[5] < 0. && !(matches!(v[5], -6. | -8.) && k <= 2) {
                    // Snapshot motion before the old emitters are reset. Use the
                    // projected streak direction and the wind of the outgoing scene.
                    let velocity = match v[5] as i32 {
                        -1 => [-v[4].sin() * v[3] * 23., v[4].cos() * v[3] * 23.],
                        -11 => [self.shoot[2], self.shoot[3]],
                        -2 | -3 | -9 | -10 => [self.last_wind * (12. + v[2] * 2.), 25. + v[2] * 4.],
                        -7 | -8 => [6., 0.],
                        _ => [0.; 2],
                    };
                    previous_sprites.push((v, velocity));
                    if self.depth_enabled {
                        previous_depths.push(self.depths.get(i).copied().unwrap_or(-1.));
                    }
                }
            }
            // Keep stationary beads in place as rain becomes residual condensation.
            let drying = key.4 && self.key.is_some_and(|(kind, ..)| (5..=8).contains(&kind));
            let keep_glass = glass_on
                && self
                    .key
                    .is_some_and(|(kind, level, _, _, lingering, _, prev_glass)| {
                        if !prev_glass {
                            return false;
                        }
                        if rain {
                            (5..=8).contains(&kind) && level == lvl
                        } else {
                            (lingering && key.4) || drying
                        }
                    });
            let mut drops = if keep_glass {
                std::mem::take(&mut self.drops)
            } else {
                Vec::new()
            };
            if drying {
                drops.retain(|d| d.group == 0);
                drops.truncate(residual_count(residue));
            }
            let children = if keep_glass && !drying {
                std::mem::take(&mut self.children)
            } else {
                Vec::new()
            };
            *self = Self {
                #[cfg(test)]
                rng: Random(self.seed_override),
                #[cfg(test)]
                seed_override: self.seed_override,
                #[cfg(test)]
                extra_rng: Random(self.seed_override ^ 0x4593d27a),
                #[cfg(not(test))]
                extra_rng: Random(0x4593d27a),
                drops,
                children,
                effects: self.effects,
                icons: std::mem::take(&mut self.icons).reset_flights(),
                taskbar: self.taskbar.take().map(|mut bar| {
                    bar.reset_flights();
                    bar
                }),
                distribution_v2: self.distribution_v2,
                leaf_size_v21: self.leaf_size_v21,
                depth_enabled: self.depth_enabled,
                contact_anchor: self.contact_anchor,
                depth_identity: self.depth_identity,
                secondary_identity: self.secondary_identity,
                scene_scale: self.scene_scale,
                scene_far_start: self.scene_far_start,
                spatial_distribution: self.spatial_distribution,
                perceptual_density: self.perceptual_density,
                previous_sprites,
                previous_depths,
                fade_start: if self.key.is_some() { t } else { t - 0.95 },
                glass_start: if keep_glass {
                    self.glass_start
                } else if self.key.is_some() {
                    t
                } else {
                    t - 0.48
                },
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
        self.last_wind = wind;
        let step = dt * 60.;
        self.drift += dt * wind * 19.;
        let sleet = k == 13;
        // Change the balance continuously without reallocating emitters on every temperature sample.
        let wet_mix = ((p[27] - 0.11) / 0.15).clamp(0., 1.);
        let heavy = lvl == 3;
        let rng = &mut self.rng;
        let extra_rng = &mut self.extra_rng;
        let mut er = || extra_rng.next();
        let out = &mut self.batch;
        out.clear();
        self.ambient_slots.clear();
        if init && glass_on && self.drops.is_empty() && (rain || residue > 0.06) {
            for (g, count) in [
                [residual_count(residue), 580, 380, 440][lvl],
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
        if rain && lvl >= 2 {
            Drop::merge(&mut self.drops, dt);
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
        let drying = !rain && !sleet;
        self.drops.retain_mut(|d| {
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
            if !drying {
                d.y += d.vy * dt;
            }
            if d.age >= d.life || d.y > h + 24. + 6. * d.group as f32 {
                if drying {
                    return false;
                }
                *d = Drop::new(d.group, lvl, w, h, false, rng);
                return true;
            }
            let u = d.age / d.life;
            let a = if drying {
                // Leftover moisture evaporates in place, with no new impacts.
                d.sz = d.sz.min(11.);
                d.alpha * (1. - u)
            } else {
                d.alpha
                    * (u / if fast { 0.06 } else { 0.08 }).min(1.)
                    * ((1. - u) / [0.14, 0.16, 0.15][d.group as usize]).min(1.)
            };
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
            true
        });
        // Static beads, shrinking trails, then sliding drops.
        out[..trails + beads].rotate_left(trails);
        let glass_count = out.len();
        let mut r = || rng.next();
        if k == 8 && self.effects.lightning {
            if t > self.next_flash {
                self.flash = 0.2 + r() * 0.12;
                self.flash_center = [0.12 + 0.76 * r(), 0.025 + 0.25 * r()];
                self.echo = if r() < 0.72 {
                    t + 0.09 + r() * 0.19
                } else {
                    0.
                };
                self.next_flash = t + 7. + r() * 11.;
            }
            if self.echo > 0. && t >= self.echo {
                self.flash = self.flash.max(0.12 + r() * 0.08);
                self.echo = 0.;
            }
            self.flash *= 0.81f32.powf(step);
        } else if !self.effects.lightning {
            self.flash = 0.;
            self.echo = 0.;
        }

        if init {
            self.next_shoot = t + 8. + r() * 14.;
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
                    self.rain_rank.push(d);
                    self.rain
                        .push([r() * (w + 80.) - 40., r() * h, wid, len, vx, vy, a, 0.]);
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
            // A stable sky independent of precipitation and leaf generation.
            let density = ((w * h / (1920. * 1080.)).sqrt()).clamp(0.64, 1.85);
            let mut sky_rng = Random(8528);
            let mut sky = || sky_rng.next();
            if k <= 2 {
                for _ in 0..(240. * density) as usize {
                    let magnitude = sky().powi(5);
                    self.lights.push([
                        sky() * w,
                        sky() * h * 0.68,
                        1.35 + 2.65 * magnitude,
                        0.45 + sky() * 1.42,
                        sky() * TAU,
                        -6.,
                        0.16 + 0.72 * magnitude,
                        sky(),
                    ]);
                }
            }
            if k <= 2 && dust_on {
                for _ in 0..(22. * density) as usize {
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
                for _ in 0..(23. * density) as usize {
                    self.lights.push([
                        r() * w,
                        h * (0.64 + r() * 0.33),
                        5.2 + r() * 7.6,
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
                        self.leaf_layers.push(z as u8);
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
            // Snapshot original emitter identities before appending any
            // extras. Separate RNG and these boundaries preserve every
            // original spawn/respawn and foreground promotion slot.
            self.base_counts = [self.rain.len(), self.snow.len(), self.leaves.len()];
            if self.spatial_distribution && self.perceptual_density > 0 {
                let stronger = self.perceptual_density >= 2;
                let rain_n = (self.base_counts[0] as f32 * if stronger { 0.16 } else { 0.10 })
                    .round() as usize;
                for _ in 0..rain_n {
                    let d = 0.10 + er() * 0.40;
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
                    let alpha = if sleet {
                        (0.14 + d * 0.25) * 1.05
                    } else {
                        (0.14 + d * 0.28) * [0., 0.92, 1.18, 1.42][l]
                    };
                    self.rain_rank.push(d);
                    self.rain.push([
                        er() * (w + 80.) - 40.,
                        er() * h,
                        wid,
                        len * 1.06,
                        vx,
                        vy,
                        alpha,
                        0.,
                    ]);
                }
                let snow_n = (self.base_counts[1] as f32 * if stronger { 0.18 } else { 0.12 })
                    .round() as usize;
                for _ in 0..snow_n {
                    // Keep genuinely fine distant flakes; middle sample is
                    // somewhat larger, with snow's existing soft white shader.
                    let mid = depth_jitter(self.snow.len(), 20) < 0.24;
                    let diameter = (if mid { 4.0 } else { 3.2 }) + er() * 2.1;
                    self.snow.push([
                        er() * w,
                        er() * h,
                        diameter * [0., 0.78, 1.05, 1.45][l],
                        (0.38 + er() * 0.38) * [0., 0.78, 1.15, 1.85][l],
                        0.16 * [0., 0.6, 1.2, 2.65][l] * (0.7 + er() * 0.6),
                        0.2 * if l == 3 { 1.4 } else { 1. },
                        0.6 + er() * 1.1,
                        er() * TAU,
                        0.50 + er() * 0.23,
                        0.,
                    ]);
                }
                let petal = key.2 == 4;
                let n = (self.base_counts[2] as f32 * if stronger { 0.65 } else { 0.40 }).round()
                    as usize;
                let n = n.min(if petal {
                    if stronger { 18 } else { 12 }
                } else {
                    if stronger { 22 } else { 14 }
                });
                let f = ((wind * 20. - 5.) / 22.).clamp(0.25, 1.);
                for _ in 0..n {
                    let mid = depth_jitter(self.leaves.len(), 21) < 0.24;
                    let speed = if mid { 0.86 } else { 0.58 };
                    let sz = if petal {
                        (6.4 + er() * 1.8) * 0.90
                    } else {
                        (6.6 + er().powf(1.25) * 7.6) * 0.48
                    };
                    let vx = (0.95 + er() * 1.35) * (0.65 + f * 1.15) * speed;
                    let opacity = if er() < if petal { 0.30 } else { 0.34 } {
                        1.
                    } else if petal {
                        0.52 + er() * 0.39
                    } else {
                        0.52 + er() * 0.30
                    };
                    self.leaf_layers.push(0);
                    self.leaves.push([
                        er() * w,
                        er() * h,
                        sz,
                        vx,
                        (0.45 + er() * 0.72) * if petal { 0.85 } else { 1.05 } * speed,
                        er() * TAU,
                        (er() - 0.5) * 0.045,
                        er() * TAU,
                        0.03 + er() * 0.045,
                        er() * TAU,
                        opacity,
                        vx,
                    ]);
                }
            }
        }
        let stars = if k <= 2 {
            let v = ((night - 0.64) / 0.36).clamp(0., 1.);
            v * v * (3. - 2. * v)
        } else {
            0.
        };
        if stars > 0.65 && t > self.next_shoot {
            let lifetime = 0.43 + r() * 0.54;
            let vx = (330. + r() * 530.) * if r() < 0.42 { -1. } else { 1. };
            self.shoot = [
                w * (0.24 + r() * 0.52),
                h * (0.04 + r() * 0.16),
                vx,
                125. + r() * 210.,
                lifetime,
                lifetime,
                0.085 + r() * 0.13,
                0.55 + r() * 0.38,
            ];
            self.next_shoot = t + 39. + r() * 77.;
        }
        let a = &mut self.shoot;
        if a[4] > 0. {
            a[4] -= dt;
            a[0] += dt * a[2];
            a[1] += dt * a[3];
            let life = (1. - a[4] / a[5]).clamp(0., 1.);
            let trail = a[6].min(life * a[5]);
            let alpha = stars * a[7] * (life * 6.).min(1.) * ((1. - life) * 2.8).min(1.);
            out.push([
                a[0] - a[2] * trail * 0.5,
                a[1] - a[3] * trail * 0.5,
                a[2].hypot(a[3]) * trail,
                5.,
                a[3].atan2(a[2]),
                -11.,
                alpha,
                life,
            ]);
        }
        let cloud = p[29]
            .max(0.3 * p[10] * p[10])
            .max(p[28] * p[28] * (3. - 2. * p[28]) * (0.56 + 0.34 * p[10]));
        let sun = (1. - cloud * cloud * (3. - 2. * cloud)) * (1. - night) * (0.64 + 0.36 * p[25]);
        // Wrap along the sky rather than rotating a rectangular star field
        // off the screen over a long night.
        let travel = t * 0.00007292 * h;
        for (id, m) in self.lights.iter_mut().enumerate() {
            let alpha = match m[5] as i32 {
                -6 => {
                    if stars > 0. {
                        let x = (m[0] + travel + 5.).rem_euclid(w + 10.) - 5.;
                        let height =
                            m[1] / h + 0.06 * ((x / w - 0.5).powi(2) - (m[0] / w - 0.5).powi(2));
                        let phase = t * m[3] + m[4];
                        let scintillation = 0.65 * phase.sin() + 0.35 * (phase * 2.74 + m[4]).sin();
                        let fading = ((0.63 - height) / 0.30).clamp(0., 1.);
                        let brightness =
                            stars * m[6] * fading * (0.87 + (0.08 + 0.21 * height) * scintillation);
                        if brightness > 0.005 {
                            out.push([
                                x,
                                height * h,
                                m[2] * 2.,
                                m[2] * 2.,
                                0.,
                                -6.,
                                brightness,
                                m[7],
                            ]);
                        }
                    }
                    continue;
                }
                -7 if stars <= 0. => continue,
                -7 => {
                    // Depth scenes project their own flight around a habitat in apply().
                    if !self.depth_enabled {
                        let flight = noise(t * 0.5, m[4]) * 1.65;
                        m[0] += (m[3] + (noise(t * 0.52, m[4] + 21.) - 0.5) * 0.85) * step * flight;
                        m[1] += (m[7] + (noise(t * 0.43, m[4] + 12.) - 0.5) * 0.43) * step * flight;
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
                    }
                    let cycle = t * (0.15 + 0.115 * m[6]) + m[4] + 0.19 * noise(t * 0.46, m[4]);
                    let phase = cycle.fract();
                    let pulse = (phase / 0.09).min(1.)
                        * (-4.6 * (phase - 0.21).max(0.)).exp()
                        * ((1. - phase) / 0.13).min(1.);
                    let chorus = 0.76 + 0.24 * noise(t * 0.5, (id / 5) as f32);
                    stars * pulse * chorus * (0.72 + 0.38 * depth_jitter(id, cycle as usize))
                }
                _ if sun <= 0. => continue,
                _ => {
                    let (gust, lift) = eddy(m[0], m[1], t, self.drift);
                    m[0] += (m[3] * wind + gust * 0.13) * step;
                    m[1] += lift * 0.12 * step;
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
                    m[6] * (0.31 + 0.69 * noise(t * 0.56, m[4])) * sun
                }
            };
            let airborne = self.depth_enabled && matches!(m[5] as i32, -7 | -8);
            if alpha > 0.001 || airborne {
                if airborne {
                    self.ambient_slots.push((out.len() - glass_count, id));
                }
                out.push([m[0], m[1], m[2] * 2., m[2] * 2., 0., m[5], alpha, 0.])
            }
        }
        let shift = if sleet {
            (t * 0.5).sin() * 0.6
        } else {
            (t * 0.55).sin() * if heavy { 1.2 } else { 0.5 }
        };
        for (i, d) in self.rain.iter_mut().enumerate() {
            let extra = i >= self.base_counts[0];
            if extra && !self.depth_enabled {
                continue;
            }
            let (gust, _) = eddy(d[0], d[1], t, self.drift);
            let vx = (shift + d[4] * (1. + 0.19 * gust)) * wind;
            d[0] += vx * step;
            d[1] += d[5] * step;
            if d[1] > h + 30. {
                // Recycling at the screen edge is not a surface impact.
                let dy = if extra { er() } else { r() };
                d[1] = -30. - dy * if sleet { 60. } else { 80. };
                let spawn = if extra { er() } else { r() };
                // Sample the whole wrap interval. Starting at x=0 leaves an
                // upwind gap across the first column of desktop icons.
                d[0] = spawn * (w + 80.) - 40.;
            }
            if d[0] > w + 40. || d[0] < -40. {
                d[0] = (d[0] + 40.).rem_euclid(w + 80.) - 40.;
            }
            let dx = vx * d[3] / d[5];
            out.push([
                d[0] - dx * 0.5,
                d[1] - d[3] * 0.5,
                d[2] + 1.,
                dx.hypot(d[3]),
                -dx.atan2(d[3]),
                -1.,
                d[6] * if sleet { 0.45 + 0.8 * wet_mix } else { 1. },
                d[2],
            ]);
        }
        let gust = ((t * 0.32).sin() * 0.7 + (t * 0.83).sin() * 0.3) * [0., 0.32, 0.62, 1.35][l];
        for (i, d) in self.snow.iter_mut().enumerate() {
            let extra = i >= self.base_counts[1];
            if extra && !self.depth_enabled {
                continue;
            }
            let z = d[9] as usize;
            let g = if sleet {
                shift * 0.5
            } else {
                gust * [0.35, 0.85, 1.35][z]
            };
            let (cross, lift) = eddy(d[0], d[1], t, self.drift);
            let force = if k == 12 {
                2.2
            } else if sleet {
                0.24
            } else {
                0.64
            };
            let swirl = force * (0.4 + 0.6 * wind);
            d[1] += (d[3] + lift * swirl) * step;
            let vx = (d[4] + g) * wind + cross * swirl + (t * d[6] + d[7]).sin() * d[5];
            d[0] += vx * step;
            if d[1] > h + 24. {
                d[1] = -24.;
                d[0] = (if extra { er() } else { r() }) * w;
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
                diameter * (1. + if k == 12 { 0.06 * vx.abs().min(6.) } else { 0. }),
                if k == 12 {
                    -vx.atan2(d[3])
                } else {
                    d[7] + t * d[6] * 0.58
                },
                if z == 2 { -3. } else { -2. },
                d[8] * if sleet { 1. - 0.62 * wet_mix } else { 1. },
                d[7] / TAU,
            ]);
        }
        let gust = 0.5 + 0.5 * (t * 0.52).sin() * (t * 0.23 + 0.6).sin();
        for (i, b) in self.leaves.iter_mut().enumerate() {
            let extra = i >= self.base_counts[2];
            if extra && !self.depth_enabled {
                continue;
            }
            let (cross, lift) = eddy(b[0], b[1], t, self.drift);
            let gust = (gust + 0.32 * cross).clamp(0., 1.);
            b[11] += (b[3] * (0.65 + gust * 1.45) * (0.24 + 0.76 * wind) - b[11])
                * (1. - 0.965f32.powf(step));
            let petal = key.2 == 4;
            let horizontal = if self.depth_enabled && petal {
                0.83
            } else {
                1.
            };
            b[0] += (b[11] + (t * 1.1 + b[9]).sin() * 0.42) * step * horizontal;
            b[1] += (b[4]
                * if self.depth_enabled {
                    if petal { 2.35 } else { 1.55 }
                } else {
                    1.
                }
                + (t * 1.4 + b[9]).cos() * 0.34
                + lift * (0.65 + 0.42 * wind)
                - if gust > 0.8 { 0.32 } else { 0. })
                * step;
            b[5] += b[6] * (0.32 + wind * 0.53 + gust * 0.85) * step;
            b[7] += b[8] * step * (0.84 + 0.38 * gust + 0.22 * lift);
            if b[0] > w + 38. {
                b[0] = -30. - (if extra { er() } else { r() }) * 40.;
                b[1] = (if extra { er() } else { r() }) * h * 0.85;
                b[11] = b[3]
            }
            if b[1] > h + 38. {
                b[1] = -26. - (if extra { er() } else { r() }) * 30.;
                b[0] = (if extra { er() } else { r() }) * w * 0.85;
                b[11] = b[3]
            }
            let petal = key.2 == 4;
            out.push([
                b[0],
                b[1],
                b[2] * 2.,
                b[2] * 2. * (0.28 + 0.72 * b[7].cos().abs()),
                b[5] + 0.31 * b[7].sin(),
                if petal { -9. } else { -10. },
                b[10],
                (if petal { i % 3 } else { 3 + i % 4 }) as f32 + 0.5 + b[7].cos() * 0.49,
            ]);
        }
        // Glass is the last optical layer, in front of the falling drops.
        out.rotate_left(glass_count);
        self.active_count = out.len();
        let age = t - self.fade_start;
        if age < 0.95 {
            let u = (age / 0.95).clamp(0., 1.);
            let opacity = 1. - u * u * (3. - 2. * u);
            // Stars and motes already follow the smoothed sunlight and night factors.
            // Crossfade incoming weather as outgoing emitters continue to move.
            for s in out.iter_mut().take(self.active_count - glass_count) {
                if !matches!(s[5], -6. | -8.) {
                    s[6] *= 1. - opacity;
                }
            }
            out.extend(
                self.previous_sprites
                    .iter()
                    .copied()
                    .map(|(mut v, velocity)| {
                        let elapsed = age.max(0.);
                        v[0] += elapsed * velocity[0];
                        v[1] += elapsed * velocity[1];
                        if matches!(v[5], -2. | -3. | -9. | -10.) {
                            v[4] += elapsed;
                        }
                        v[6] *= opacity;
                        v
                    }),
            );
        } else {
            self.previous_sprites.clear();
            self.previous_depths.clear();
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
    let bead_x = weather.drops[0].x;
    p[12] = 7.;
    p[15] = 0.1;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.drops[0].life, life);
    assert_eq!(weather.glass_opacity(), 1.);
    p[2] = 0.24;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.glass_opacity(), 1.);
    p[2] = 0.48;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.glass_opacity(), 1.);
    p[12] = 0.;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.drops.len(), 126);
    assert_eq!(weather.drops[0].x, bead_x);
    assert_eq!(weather.glass_opacity(), 1.);
    assert!(weather.children.is_empty());
    p[15] = 0.;
    weather.update(&p, [1720., 720.]);
    assert!(weather.batch.iter().all(|v| v[5] < 0.));
    p[12] = 5.;
    weather.update(&p, [1720., 720.]);
    assert_eq!(weather.glass_opacity(), 0.);
}

#[test]
fn drizzle_marks_stay_put_and_dry_without_respawning() {
    let mut w = Weather::default();
    let mut p = [0.; 32];
    p[12] = 5.;
    p[13] = 1.;
    let viewport = [3440., 1440.];
    w.update(&p, viewport);
    let still = w.drops.iter().filter(|d| d.vy == 0.).count();
    assert!(still > w.drops.len() / 2 && still < w.drops.len());
    assert!(w.drops.iter().all(|d| d.group == 0 && d.sz <= 11.));

    p[12] = 0.;
    p[15] = 0.65;
    let positions: Vec<_> = w.drops.iter().map(|d| (d.x, d.y)).collect();
    for i in 1..=630 {
        p[2] = i as f32 / 30.;
        w.update(&p, viewport);
        if i == 30 {
            assert!(!w.drops.is_empty());
            assert!(w.drops.iter().all(|d| positions.contains(&(d.x, d.y))));
        }
    }
    assert!(w.drops.is_empty());
    assert!(w.batch.iter().all(|s| s[5] < 0.));
}

#[test]
fn outgoing_particles_keep_moving_while_new_weather_fades_in() {
    let mut w = Weather::default();
    let mut p = crate::depth_demo_params("rain", 0.);
    w.update(&p, [960., 540.]);
    p = crate::depth_demo_params("snow", 0.1);
    w.update(&p, [960., 540.]);
    let first = *w.batch.iter().find(|s| s[5] == -1.).unwrap();
    assert!(w.batch.iter().filter(|s| s[5] == -2.).all(|s| s[6] == 0.));
    p[2] += 0.1;
    w.update(&p, [960., 540.]);
    let moved = w.batch.iter().find(|s| s[5] == -1.).unwrap();
    assert!(moved[1] > first[1] && moved[6] < first[6]);
    assert!(w.batch.iter().any(|s| s[5] == -2. && s[6] > 0.));
    p[2] += 1.;
    w.update(&p, [960., 540.]);
    assert!(w.batch.iter().all(|s| s[5] != -1.));
}

#[test]
fn sliding_drop_collects_each_bead_only_once() {
    let make = |group, vy| Drop {
        group,
        vy,
        sz: 10.,
        age: 1.,
        life: 4.,
        ..Default::default()
    };
    let mut drops = [make(0, 0.), make(1, 32.), make(2, 64.)];
    Drop::merge(&mut drops, 1. / 60.);
    assert_eq!(drops[0].age, drops[0].life);
    assert!(drops[1].sz > 10. && drops[1].vy > 32.);
    assert_eq!(drops[2].sz, 10.);

    // Pass a near miss and collect the largest bead near the swept boundary.
    let mut drops = [make(0, 0.), make(0, 0.), make(1, 120.)];
    drops[0].x = 6.;
    drops[0].y = 7.;
    drops[1].sz = Drop::MAX_BEAD_SIZE;
    drops[1].x = 10.8;
    drops[1].y = 2.;
    Drop::merge(&mut drops, 1. / 30.);
    assert_ne!(drops[0].age, drops[0].life);
    assert_eq!(drops[1].age, drops[1].life);

    // A large sliding drop can still collect a bead at the size limit.
    let mut drops = [make(0, 0.), make(2, 90.)];
    drops[0].sz = Drop::MAX_BEAD_SIZE;
    drops[1].sz = 32.;
    Drop::merge(&mut drops, 1. / 30.);
    assert_eq!(drops[1].sz, 36.);
    assert!(drops[1].vy > 90.);
}

#[test]
fn residual_glass_does_not_displace_ambient_depth_slots() {
    let mut w = Weather {
        depth_enabled: true,
        ..Default::default()
    };
    let mut p = [0.; 32];
    p[8] = 1.;
    p[15] = 0.4;
    p[30] = 1.;
    w.update(&p, [960., 540.]);
    assert!(w.batch.last().unwrap()[5] >= 0.);
    assert!(!w.ambient_slots.is_empty());
    for &(idx, id) in &w.ambient_slots {
        assert_eq!(w.batch[idx][5], w.lights[id][5]);
        assert!(matches!(w.batch[idx][5], -7. | -8.));
    }
}

#[test]
fn ambient_motion_follows_light_and_projection() {
    let map = crate::real_lighthouse_depth();
    let mut w = Weather::default();
    let mut p = [0.; 32];
    p[30] = 1.;
    let viewport = [960., 540.];
    w.update_with_depth(&p, viewport, Some(&map));
    assert!(w.ambient.habitat.is_none());
    assert!(!w.batch.iter().any(|s| s[5] == -7.));
    let positions = |w: &Weather| {
        w.lights
            .iter()
            .filter(|s| matches!(s[5], -7. | -8.))
            .map(|s| [s[0], s[1]])
            .collect::<Vec<_>>()
    };
    let start = positions(&w);
    p[8] = 1.;
    for i in 1..=5 {
        p[2] = i as f32 / 30.;
        w.update_with_depth(&p, viewport, Some(&map));
        assert!(!w.batch.iter().any(|s| s[5] == -8.));
    }
    assert!(w.ambient.habitat.is_some());
    assert_eq!(
        positions(&w),
        start,
        "no hidden dust or duplicate flat flight"
    );
    p[2] += 0.03;
    p[8] = 0.5;
    w.update_with_depth(&p, viewport, Some(&map));
    assert!(w.batch.iter().any(|s| s[5] == -8. && s[6] > 0.));
    p[2] += 0.03;
    p[8] = 1.;
    let before = positions(&w);
    w.update_with_depth(&p, viewport, None);
    assert_ne!(
        positions(&w),
        before,
        "flat scenes still move their fireflies"
    );
}

#[test]
fn night_sky_remains_populated_and_sleet_tracks_temperature() {
    let mut w = Weather::default();
    let mut p = [0.; 32];
    p[8] = 1.;
    p[12] = 2.;
    for t in [0., 21600., 43200.] {
        p[2] = t;
        w.update(&p, [3440., 1440.]);
        for col in 0..4 {
            let n = w
                .batch
                .iter()
                .filter(|s| s[5] == -6. && (s[0] / 860.) as i32 == col)
                .count();
            assert!(n > 35);
        }
    }
    let mut mix = |temp| {
        let mut w = Weather::default();
        p[12] = 13.;
        p[27] = temp;
        w.update(&p, [960., 540.]);
        let energy = |tile| {
            w.batch
                .iter()
                .filter(|s| s[5] == tile)
                .map(|s| s[6])
                .sum::<f32>()
        };
        (energy(-1.), energy(-2.))
    };
    let (cold, warm) = (mix(0.1), mix(0.3));
    assert!(cold.0 < warm.0 && cold.1 > warm.1);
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

#[test]
fn depth_candidate_natural_batch_and_legacy_regression() {
    let map = crate::real_lighthouse_depth();
    for mode in ["spring", "autumn", "rain", "snow"] {
        let mut legacy = Weather::default();
        let mut disabled = Weather {
            distribution_v2: true,
            leaf_size_v21: true,
            ..Default::default()
        };
        let mut depth = Weather {
            distribution_v2: true,
            leaf_size_v21: true,
            ..Default::default()
        };
        let mut timings = [Vec::new(), Vec::new()];
        for n in 0..360 {
            let p = crate::depth_demo_params(mode, n as f32 / 30.);
            let start = std::time::Instant::now();
            legacy.update(&p, [960., 540.]);
            timings[0].push(start.elapsed().as_secs_f64() * 1000.);
            disabled.update_with_depth(&p, [960., 540.], None);
            assert_eq!(legacy.batch, disabled.batch);
            assert!(disabled.depths.is_empty());
            let start = std::time::Instant::now();
            depth.update_with_depth(&p, [960., 540.], Some(&map));
            timings[1].push(start.elapsed().as_secs_f64() * 1000.);
            assert_eq!(depth.depths.len(), depth.batch.len());
            // Ambient lights now keep stable slots even between blinks; water
            // rings are generated only by real contacts, not by screen wrap.
            assert!(legacy.batch.iter().all(|s| s[5] != -5.));
            let primary = |b: &[Sprite]| {
                b.iter()
                    .filter(|v| matches!(v[5] as i32, -1 | -2 | -3 | -9 | -10))
                    .count()
            };
            assert_eq!(primary(&depth.batch), primary(&legacy.batch));
            assert!(depth.batch.iter().flatten().all(|v| v.is_finite()));
            assert!(depth.depth_stats().2 <= 32);
        }
        for t in &mut timings {
            t.sort_by(|a, b| a.total_cmp(b));
        }
        println!(
            "{mode}: CPU Update old p50 {:.4} p95 {:.4}ms; depth p50 {:.4} p95 {:.4}ms; natural stats {:?}",
            timings[0][180],
            timings[0][342],
            timings[1][180],
            timings[1][342],
            depth.depth_stats()
        );
        assert!(depth.depth_stats().0 > 0);
    }
}

#[test]
fn autumn_size_v21_preserves_randomness_and_alpha() {
    let map = crate::real_lighthouse_depth();
    let stats = |values: &[f32]| {
        if values.is_empty() {
            return serde_json::json!({"n":0});
        }
        let mut a = values.to_vec();
        a.sort_by(f32::total_cmp);
        serde_json::json!({"n":a.len(),"min":a[0],"p25":a[a.len()/4],"median":a[a.len()/2],"p75":a[a.len()*3/4],"max":a[a.len()-1],"small_lt6":a.iter().filter(|&&v|v<6.).count(),"medium_6_10":a.iter().filter(|&&v|(6.0..=10.0).contains(&v)).count(),"large_gt10":a.iter().filter(|&&v|v>10.).count()})
    };
    for viewport in [[1920., 1080.], [3440., 1440.]] {
        let mut v1 = Weather::default();
        let mut v2 = Weather::default();
        let mut v21 = Weather::default();
        v2.distribution_v2 = true;
        v21.distribution_v2 = true;
        v21.leaf_size_v21 = true;
        let p = crate::depth_demo_params("autumn", 0.);
        v1.update_with_depth(&p, viewport, Some(&map));
        v2.update_with_depth(&p, viewport, Some(&map));
        v21.update_with_depth(&p, viewport, Some(&map));
        assert_eq!(v1.leaves, v2.leaves);
        assert_eq!(v2.leaves, v21.leaves);
        let raw: Vec<_> = v1
            .leaves
            .iter()
            .zip(&v1.leaf_layers)
            .map(|(b, z)| b[2] / [0.48, 0.92, 1.52][*z as usize])
            .collect();
        let alpha: Vec<_> = v1.leaves.iter().map(|b| b[10]).collect();
        let original: Vec<_> = v1.leaves.iter().map(|b| b[2]).collect();
        println!(
            "LEAF_SIZE {}",
            serde_json::json!({"viewport":viewport,"variant":"authored","source_pool":stats(&original),"physical_size":stats(&raw),"alpha":stats(&alpha),"opaque":alpha.iter().filter(|&&v|v==1.).count()})
        );
        for (name, w) in [("V1", &v1), ("V2", &v2), ("V2.1", &v21)] {
            let mut sizes = [Vec::new(), Vec::new(), Vec::new()];
            let mut alphas = [Vec::new(), Vec::new(), Vec::new()];
            for (i, s) in w.batch.iter().enumerate() {
                if s[5] != -10. {
                    continue;
                }
                let z = map.decode((w.depths[i] * 65535.).round() as u16).unwrap();
                let b = if z < 6. {
                    0
                } else if z <= 30. {
                    1
                } else {
                    2
                };
                sizes[b].push(s[2] * 0.5);
                alphas[b].push(s[6]);
            }
            println!(
                "LEAF_SIZE {}",
                serde_json::json!({"viewport":viewport,"variant":name,"size":sizes.iter().map(|v|stats(v)).collect::<Vec<_>>(),"alpha_min_max":alphas.iter().map(|v|[v.iter().copied().fold(1.,f32::min),v.iter().copied().fold(0.,f32::max)]).collect::<Vec<_>>(),"opaque_by_layer":alphas.iter().map(|v|v.iter().filter(|&&a|a==1.).count()).collect::<Vec<_>>() })
            );
        }
        for n in 1..360 {
            let p = crate::depth_demo_params("autumn", n as f32 / 30.);
            v2.update_with_depth(&p, viewport, Some(&map));
            v21.update_with_depth(&p, viewport, Some(&map));
            assert_eq!(v2.depths, v21.depths);
            assert_eq!(v2.leaves, v21.leaves);
            assert_eq!(v2.depth_stats(), v21.depth_stats());
            assert_eq!(v2.batch.len(), v21.batch.len());
            for (a, b) in v2.batch.iter().zip(&v21.batch) {
                // Only botanical quad dimensions differ, exact path, colour/alpha and depth unaffected.
                if a[5] == -10. {
                    for i in [0, 1, 4, 5, 6, 7] {
                        assert_eq!(a[i], b[i]);
                    }
                } else {
                    assert_eq!(a, b);
                }
            }
        }
    }
}

#[test]
fn formal_optical_snow_fallback_is_bounded_and_no_fake_depth() {
    let map = crate::real_lighthouse_depth();
    for level in 1..=3 {
        let mut old = Weather::default();
        let mut styled = Weather {
            distribution_v2: true,
            leaf_size_v21: true,
            ..Default::default()
        };
        let mut p = crate::depth_demo_params("snow", 0.);
        p[13] = level as f32;
        // True no-snow geometry at first, followed by a weather/cover transition.
        styled.update_with_scene_depth(&p, [1920., 1080.], Some(&map), None);
        let mut last = 0usize;
        for step in 1..=60 {
            p[2] = step as f32 / 30.;
            p[11] = step as f32 / 60. * 0.5;
            let m = (p[11] / 0.05).clamp(0., 1.);
            styled.update_with_scene_depth(&p, [1920., 1080.], None, Some(m));
            old.update(&p, [1920., 1080.]);
            assert!(styled.depths.is_empty());
            assert_eq!(styled.depth_stats(), (0, 0, 0));
            assert_eq!(styled.snow.len(), old.snow.len());
            assert!(styled.batch.iter().flatten().all(|v| v.is_finite()));
            let near = styled
                .batch
                .iter()
                .take(styled.active_count)
                .filter(|s| s[5] == -3.)
                .count();
            assert!(near >= last || step == 1);
            last = near;
        }
        let total = styled.snow.len();
        // At full optical style, roughly a third of original flakes are near,
        // without increasing the total or invoking any true-depth contact.
        assert!(
            (last as i32 - total as i32 / 3).abs() <= 4,
            "{level}: {last}/{total}"
        );
        println!("OPTICAL snow level {level}: near {last}, total {total}, depth/contact disabled");
    }
}

#[test]
fn formal_depth_legacy_depth_does_not_reuse_old_contacts() {
    let map = crate::real_lighthouse_depth();
    let mut w = Weather::default();
    let mut legacy = Weather::default();
    w.distribution_v2 = true;
    w.leaf_size_v21 = true;
    let viewport = [960., 540.];
    for i in 0..360 {
        let p = crate::depth_demo_params("rain", i as f32 / 30.);
        w.update_with_scene_depth(&p, viewport, Some(&map), None);
        legacy.update(&p, viewport);
    }
    assert!(w.depth_stats().0 > 0);
    for i in 360..400 {
        let p = crate::depth_demo_params("rain", i as f32 / 30.);
        w.update_with_scene_depth(&p, viewport, None, None);
        legacy.update(&p, viewport);
        assert!(w.depths.is_empty());
        assert_eq!(w.depth_stats(), (0, 0, 0));
        assert_eq!(
            legacy.batch, w.batch,
            "legacy no-depth pool must not retain transformed sprites"
        );
    }
    let p = crate::depth_demo_params("rain", 400. / 30.);
    w.update_with_scene_depth(&p, viewport, Some(&map), None);
    assert_eq!(w.depths.len(), w.batch.len());
    assert_eq!(
        w.depth_stats(),
        (0, 0, 0),
        "first depth frame may not reuse stale sweeps or contacts"
    );
}

#[test]
fn mixed_anchor_visibility_never_uses_phantom_contact() {
    let (m, _) = crate::pack::parse(crate::pack::LIGHTHOUSE).unwrap();
    let (raw, crc) = crate::pack::depth_attachments(crate::pack::LIGHTHOUSE, &m)[0].unwrap();
    let map = crate::depth::DepthMap::parse(raw, crc).unwrap();
    let mut w = Weather {
        distribution_v2: true,
        leaf_size_v21: true,
        ..Default::default()
    };
    for step in 0..360 {
        let p = crate::depth_demo_params("rain", step as f32 / 30.);
        w.update_with_anchor_depth(&p, [960., 540.], Some(&map), Some(0), None, None);
    }
    assert!(w.depth_stats().0 > 0);
    let mut p = crate::depth_demo_params("rain", 12.);
    p[11] = 0.125;
    // Shared code range allows per-particle depth for both geometry textures,
    // but CPU must not use either surface in an intermediate blend.
    for i in 0..30 {
        p[2] = 12. + i as f32 / 30.;
        w.update_with_anchor_depth(&p, [960., 540.], Some(&map), None, None, None);
        assert!(w.depths.iter().any(|d| *d > 0.));
        assert_eq!(w.depth_stats(), (0, 0, 0));
    }
    // The following uses the SAME clear map solely to test track reset,
    // not to assert that snow geometry exists or is equivalent to clear.
    p[2] = 13.;
    p[11] = 0.25;
    w.update_with_anchor_depth(&p, [960., 540.], Some(&map), Some(1), None, None);
    assert_eq!(w.depth_stats(), (0, 0, 0));
}

#[test]
fn depth_scene_switch_resets_contact_identity() {
    let map = crate::real_lighthouse_depth();
    let other = crate::depth::second_fixture_depth();
    let mut w = Weather {
        distribution_v2: true,
        leaf_size_v21: true,
        ..Default::default()
    };
    for step in 0..360 {
        let p = crate::depth_demo_params("rain", step as f32 / 30.);
        w.update_with_anchor_depth(&p, [960., 540.], Some(&map), Some(0), None, None);
    }
    assert!(w.depth_stats().0 > 0);
    let p = crate::depth_demo_params("rain", 12.);
    w.update_with_anchor_depth(&p, [3440., 1440.], Some(&other), Some(0), None, None);
    assert_eq!(w.depth_stats(), (0, 0, 0));
    assert_eq!(w.depth_identity, Some(other.identity()));
    assert!(w.depths.iter().any(|d| *d > 0.));
    let p = crate::depth_demo_params("rain", 12.1);
    w.update_with_anchor_depth(&p, [3440., 1440.], None, None, None, None);
    assert!(w.depths.is_empty());
    assert!(w.depth_identity.is_none());
    let p = crate::depth_demo_params("rain", 12.2);
    w.update_with_anchor_depth(&p, [960., 540.], Some(&map), Some(0), None, None);
    assert_eq!(w.depth_stats(), (0, 0, 0));
    assert_eq!(w.depth_identity, Some(map.identity()));
    assert!(w.depths.iter().any(|d| *d > 0.));
}

#[test]
fn diagnostic_natural_autumn_180s() {
    let map = crate::real_lighthouse_depth();
    for (name, preset, tile) in [("autumn", 13, -10.), ("spring", 3, -9.)] {
        let mut scene = crate::model::Scene::preset(preset);
        scene.package = "lighthouse-coast".into();
        let cfg = crate::model::Config::default();
        let vis = |s: &Sprite, z: f32, size: [f32; 2]| -> f32 {
            let uv = crate::depth::DepthMap::screen_to_uv([s[0], s[1]], size);
            let px = uv[0] * map.width as f32 - 0.5;
            let py = uv[1] * map.height as f32 - 0.5;
            let x = px.floor() as i32;
            let y = py.floor() as i32;
            let mut out = 0.;
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = (y + dy).clamp(0, map.height as i32 - 1) as usize * map.width as usize
                        + (x + dx).clamp(0, map.width as i32 - 1) as usize;
                    let code = map.codes[i];
                    let visible = code == 65535 || z <= code as f32 / 65535. + 0.0003;
                    let fx = px - px.floor();
                    let fy = py - py.floor();
                    out += if visible {
                        (if dx == 0 { 1. - fx } else { fx }) * (if dy == 0 { 1. - fy } else { fy })
                    } else {
                        0.
                    };
                }
            }
            out
        };
        let mut sem_counts = [0usize; 7];
        for &c in &map.semantic {
            sem_counts[c as usize] += 1;
        }
        println!("SEM {:?}", sem_counts);
        for (size, fps) in [
            ([1920., 1080.], 60),
            ([3440., 1440.], 60),
            ([3440., 1440.], 30),
            ([3440., 1440.], 15),
        ] {
            let mut sim = crate::model::Simulation::default();
            let mut w = Weather {
                distribution_v2: true,
                leaf_size_v21: true,
                ..Default::default()
            };
            let dt = 1. / fps as f32;
            let mut active =
                std::collections::BTreeMap::<usize, (f32, u8, f32, f32, f32, u32, u32)>::new();
            let mut hit_class = [0usize; 7];
            let mut completed = Vec::new();
            let mut frames = 0;
            let mut visible = 0;
            let mut hidden = 0;
            let mut screen = 0;
            let mut active_frames = 0;
            let mut n_contact = 0;
            let mut visible_contact = 0;
            let mut last_hits = 0;
            let mut max_count = 0;
            let mut n_depth = [0usize; 3];
            for _ in 0..(180 * fps) {
                sim.tick(&scene, &cfg, dt);
                let mut p = sim.params;
                p[2] = sim.elapsed as f32;
                if frames == 0 {
                    println!(
                        "PARAM {name} size={size:?} fps={fps} snow={} wind={} weather={} seasonAutumn={} pick={}",
                        p[11], p[14], p[12], p[6], p[31]
                    );
                }
                w.update_with_scene_depth(&p, size, Some(&map), None);
                frames += 1;
                max_count = max_count.max(w.leaves.len());
                let leaf_batch: Vec<_> = w
                    .batch
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s[5] == tile)
                    .collect();
                let mut frame_visible_contacts = 0;
                let mut seen = std::collections::BTreeSet::new();
                for (i, (index, s)) in leaf_batch.iter().enumerate() {
                    let z = w.depths[*index];
                    let ons = s[0] >= 0. && s[1] >= 0. && s[0] < size[0] && s[1] < size[1];
                    let raw_vis = vis(s, z, size);
                    let cv = ons && s[6] * raw_vis > 0.05;
                    if ons && s[6] > 0.05 {
                        screen += 1;
                        if cv {
                            visible += 1;
                        } else {
                            hidden += 1;
                        }
                    }
                    if frames == 1 {
                        let metric = map.decode((z * 65535.).round() as u16).unwrap();
                        let d = if metric < 6. {
                            0
                        } else if metric <= 30. {
                            1
                        } else {
                            2
                        };
                        n_depth[d] += 1;
                    }
                    let c = w.surface.tracks[2].get(i).and_then(|tr| tr.contact);
                    if let Some(contact) = c {
                        seen.insert(i);
                        let entry=active.entry(i).or_insert_with(||{
                        hit_class[contact.class as usize]+=1;
                        println!("START {:?} {} i={} t={:.3} class={} xy={:.2},{:.2} z={:.3} size={:.2} alpha={:.3} centerVis={:.3}",size,fps,i,p[2],contact.class,s[0],s[1],map.project(contact.position).unwrap()[2],s[2],s[6],raw_vis);
                        (p[2],contact.class,s[0],s[1],s[2],0,0)
                    });
                        entry.5 += 1;
                        n_contact += 1;
                        if cv {
                            entry.6 += 1;
                            visible_contact += 1;
                            frame_visible_contacts += 1;
                        }
                    }
                }
                for i in active
                    .keys()
                    .filter(|k| !seen.contains(*k))
                    .copied()
                    .collect::<Vec<_>>()
                {
                    let e = active.remove(&i).unwrap();
                    completed.push((e.5 as f32 * dt, e.6 as f32 * dt, e.1));
                    println!(
                        "END {:?} {} i={} t0={:.3} class={} duration={:.3} visible={:.3}",
                        size,
                        fps,
                        i,
                        e.0,
                        e.1,
                        e.5 as f32 * dt,
                        e.6 as f32 * dt
                    );
                }
                if frame_visible_contacts > 0 {
                    active_frames += 1;
                }
                let h = w.surface.hits;
                if h != last_hits {
                    last_hits = h;
                }
            }
            println!(
                "SUMMARY {name} {:?} fps={} frames={} leaves={} depths={:?} hits={} attachments={} peak={} class={:?} center_on_screen={} visible_center={} hidden_center={} contact_leaf_frames={} visible_contact_leaf_frames={} frames_with_visible_contact={} unfinished={} completed={:?}",
                size,
                fps,
                frames,
                max_count,
                n_depth,
                w.surface.hits,
                w.surface.slides,
                w.surface.peak,
                hit_class,
                screen,
                visible,
                hidden,
                n_contact,
                visible_contact,
                active_frames,
                active.len(),
                completed
            );
        }
    }
}

#[test]
fn actual_world_particle_presets_and_modes() {
    use crate::model::{Config, Scene, Simulation};
    let (m, _) = crate::pack::parse(crate::pack::LIGHTHOUSE).unwrap();
    let raw = crate::pack::depth_attachments(crate::pack::LIGHTHOUSE, &m);
    let maps = raw.map(|v| v.map(|(b, c)| crate::depth::DepthMap::parse(b, c).unwrap()));
    assert!(maps.iter().all(Option::is_some));
    let scale = maps[0].as_ref().unwrap().particle_scale();
    let cfg = Config::default();
    let select = |p: &[f32; 32]| {
        let (a, b, mix) = crate::pack::depth_anchor_mix(p[11], true).unwrap();
        let (primary, secondary) = crate::pack::depth_contact_pair(a, b, mix, true, true);
        (primary.unwrap(), secondary)
    };
    for viewport in [[960., 540.], [3440., 1440.]] {
        for (n, name) in [
            (2, "rain"),
            (12, "moderate-rain"),
            (16, "winter-blizzard"),
            (3, "spring"),
            (13, "autumn"),
        ] {
            let scene = Scene::preset(n);
            let mut sim = Simulation::default();
            let mut w = Weather {
                distribution_v2: true,
                leaf_size_v21: true,
                scene_scale: scale,
                ..Default::default()
            };
            let mut times = Vec::new();
            let mut active_frames = 0u32;
            let mut near_counts = [0usize; 3];
            for k in 0..2700 {
                sim.tick(&scene, &cfg, if k == 0 { 0. } else { 1. / 30. });
                let mut p = sim.params;
                p[2] = sim.elapsed as f32;
                let (i, j) = select(&p);
                let t = std::time::Instant::now();
                w.update_with_anchor_depth(
                    &p,
                    viewport,
                    maps[i].as_ref(),
                    Some(i as u8),
                    j.and_then(|j| maps[j].as_ref()),
                    None,
                );
                times.push(t.elapsed().as_secs_f64() * 1000.);
                assert!(w.batch.iter().flatten().all(|x| x.is_finite()));
                assert_eq!(w.depths.len(), w.batch.len());
                assert!(w.depth_stats().2 <= 32);
                if !w.depth_contact_samples().is_empty() {
                    active_frames += 1;
                }
                if k == 900 {
                    for &z in &w.depths {
                        if z <= 0. {
                            continue;
                        }
                        let d = maps[i]
                            .as_ref()
                            .unwrap()
                            .decode((z * 65535.).round() as u16)
                            .unwrap()
                            / scale;
                        near_counts[if d < 6. {
                            0
                        } else if d <= 30. {
                            1
                        } else {
                            2
                        }] += 1;
                    }
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "ACTUAL_PRESET {name} {viewport:?} snow={} scale={scale:.4} hits={:?} class={:?} active_contact_frames={active_frames}/2700 approx_depth_counts={near_counts:?} cpu_p95_ms={:.4}",
                sim.params[11],
                w.depth_stats(),
                w.depth_hit_classes(),
                times[2565]
            );
            if n == 16 {
                assert_eq!(sim.params[11], 0.5);
                assert_eq!(w.qa_depth_binding().1, Some(2));
                assert!(w.depth_stats().0 > 0);
            }
        }
    }
    for mode in 0..=3 {
        let mut scene = Scene::preset(16);
        scene.mode = mode;
        if mode != 2 {
            scene.pick = 0;
            scene.season = 4;
            scene.kind = 13;
        }
        let mut sim = Simulation::default();
        let mut w = Weather {
            distribution_v2: true,
            leaf_size_v21: true,
            scene_scale: scale,
            ..Default::default()
        };
        let mut pairs = std::collections::BTreeSet::new();
        for k in 0..180 {
            sim.tick(&scene, &cfg, if k == 0 { 0. } else { 1. / 30. });
            let mut p = sim.params;
            p[2] = sim.elapsed as f32;
            let (a, b) = select(&p);
            pairs.insert((a, b));
            w.update_with_anchor_depth(
                &p,
                [3440., 1440.],
                maps[a].as_ref(),
                Some(a as u8),
                b.and_then(|b| maps[b].as_ref()),
                None,
            );
            assert_eq!(
                w.qa_depth_binding().0,
                Some(maps[a].as_ref().unwrap().identity())
            );
            assert_eq!(w.depths.len(), w.batch.len());
        }
        println!(
            "MODE {mode}: bindings={pairs:?} snow={} weather={} particles={}",
            sim.params[11],
            sim.params[12],
            w.depths.iter().filter(|z| **z > 0.).count()
        );
    }
}

#[test]
fn actual_spring_petals_three_seeds() {
    let map = crate::real_lighthouse_depth();
    let scale = map.particle_scale();
    let scene = crate::model::Scene::preset(3);
    let cfg = crate::model::Config::default();
    for viewport in [[1920., 1080.], [3440., 1440.]] {
        for seed in [0, 17, 1337] {
            let mut sim = crate::model::Simulation::default();
            let mut w = Weather {
                distribution_v2: true,
                leaf_size_v21: true,
                scene_scale: scale,
                seed_override: seed,
                ..Default::default()
            };
            let mut frames_visible = 0;
            let mut ground_visible = 0;
            let mut water_visible = 0;
            let mut bins = [0.; 3];
            let mut alpha_counts = [0usize; 3];
            let mut seed_class = [0usize; 7];
            let mut seen = std::collections::BTreeSet::new();
            for step in 0..10800 {
                sim.tick(&scene, &cfg, 1. / 60.);
                let mut p = sim.params;
                p[2] = sim.elapsed as f32;
                w.update_with_anchor_depth(&p, viewport, Some(&map), Some(0), None, None);
                let mut has = false;
                let mut ground = false;
                let mut water = false;
                let mut track_now = std::collections::BTreeSet::new();
                let mut indices = 0;
                for (idx, s) in w.batch.iter().enumerate() {
                    if s[5] != -9. {
                        continue;
                    }
                    let i = indices;
                    indices += 1;
                    let uv = crate::depth::DepthMap::screen_to_uv([s[0], s[1]], viewport);
                    let x = (uv[0] * map.width as f32)
                        .floor()
                        .clamp(0., map.width as f32 - 1.) as usize;
                    let y = (uv[1] * map.height as f32)
                        .floor()
                        .clamp(0., map.height as f32 - 1.) as usize;
                    let q = map.codes[y * map.width as usize + x];
                    let visible = s[0] >= 0.
                        && s[1] >= 0.
                        && s[0] < viewport[0]
                        && s[1] < viewport[1]
                        && s[6] > 0.05
                        && (q == 65535 || w.depths[idx] <= q as f32 / 65535. + 0.0003);
                    if visible {
                        let z =
                            map.decode((w.depths[idx] * 65535.).round() as u16).unwrap() / scale;
                        bins[if z < 6. {
                            0
                        } else if z <= 30. {
                            1
                        } else {
                            2
                        }] += 1.;
                    }
                    if let Some(c) = w.surface.tracks[2].get(i).and_then(|t| t.contact) {
                        track_now.insert(i);
                        if !seen.contains(&i) {
                            seed_class[c.class as usize] += 1;
                        }
                        if visible {
                            has = true;
                            ground |= c.class == 2;
                            water |= c.class == 4
                        }
                    }
                    if step == 0 {
                        alpha_counts[if s[6] == 1. {
                            0
                        } else if s[6] > 0.6 {
                            1
                        } else {
                            2
                        }] += 1;
                    }
                }
                seen = track_now;
                frames_visible += u32::from(has);
                ground_visible += u32::from(ground);
                water_visible += u32::from(water);
            }
            println!(
                "PETAL_SEED {viewport:?} seed={seed} hit={:?} actual_class={:?} visible_frames={frames_visible}/10800 ground_frames={ground_visible} water_frames={water_visible} mean_visible={:?} original_alpha_counts={alpha_counts:?}",
                w.depth_stats(),
                seed_class,
                bins.map(|x| x / 10800.)
            );
        }
    }
}

#[test]
fn ambient_lights_use_world_depth_and_legacy_fallback() {
    let map = crate::real_lighthouse_depth();
    let habitats = map.ambient_habitat();
    assert!(!habitats.is_empty());
    for viewport in [[1920., 1080.], [3440., 1440.]] {
        let mut w = Weather {
            distribution_v2: true,
            scene_scale: map.particle_scale(),
            ..Default::default()
        };
        let mut timings = Vec::new();
        let mut maximum = 0;
        let mut flying = 0;
        let mut motion = 0f32;
        let mut initial = None;
        for n in 0..900 {
            let mut p = [0.; 32];
            p[2] = n as f32 / 30.;
            p[8] = 1.;
            p[30] = 1.;
            p[14] = 0.15;
            let start = std::time::Instant::now();
            w.update_with_depth(&p, viewport, Some(&map));
            timings.push(start.elapsed().as_secs_f64() * 1000.);
            assert_eq!(w.batch.len(), w.depths.len());
            let mut count = 0;
            for (s, z) in w.batch.iter().zip(&w.depths) {
                if s[5] == -7. && s[6] > 0.001 {
                    assert!(*z > 0.);
                    count += 1;
                    if s[0] >= 0. && s[0] < viewport[0] && s[1] >= 0. && s[1] < viewport[1] {
                        flying += 1;
                    }
                } else if matches!(s[5] as i32, -6 | -11) {
                    assert_eq!(*z, -1., "sky is not terrestrial geometry");
                }
                assert!(s.iter().all(|v| v.is_finite()));
            }
            maximum = maximum.max(count);
            let flight = w
                .ambient
                .tracks
                .iter()
                .find_map(|t| t.habitat.zip(t.position));
            if let Some((h, x)) = flight {
                assert!(x[2] > h[2] - 0.1 && x[2] < h[2] + 2., "bounded low flight");
                if let Some(old) = initial {
                    let old: [f32; 3] = old;
                    motion = motion.max((x[0] - old[0]).abs() + (x[1] - old[1]).abs());
                } else {
                    initial = Some(x);
                }
            }
            assert_eq!(
                w.depth_stats(),
                (0, 0, 0),
                "insects are not gravity/contact particles"
            );
        }
        timings.sort_by(f64::total_cmp);
        assert!(maximum >= 8 && flying > 100 && motion > 0.1);
        println!(
            "AMBIENT {:?} habitat={} max={} flying={} motion={:.3} CPU p95={:.4} ms",
            viewport,
            habitats.len(),
            maximum,
            flying,
            motion,
            timings[855]
        );
        // Daylight motes also share real depth and remain independent of glass/sun.
        let mut p = [0.; 32];
        p[2] = 31.;
        p[25] = 1.;
        p[14] = 0.4;
        w.update_with_depth(&p, viewport, Some(&map));
        assert!(
            w.batch
                .iter()
                .zip(&w.depths)
                .any(|(s, z)| s[5] == -8. && s[6] > 0.001 && *z > 0.)
        );
        w.update_with_depth(&p, viewport, None);
        assert!(w.depths.is_empty() && w.ambient.tracks.is_empty());
        let mut legacy = Weather::default();
        legacy.update(&p, viewport);
        assert!(legacy.batch.iter().any(|s| s[5] == -8.));
    }
}

#[test]
fn true_water_ripples_only_on_real_contacts() {
    let map = crate::real_lighthouse_depth();
    let viewport = [1920., 1080.];
    let mut w = Weather {
        distribution_v2: true,
        scene_scale: map.particle_scale(),
        ..Default::default()
    };
    let mut count = 0;
    let mut frames = 0;
    for n in 0..900 {
        let p = crate::depth_demo_params("rain", n as f32 / 30.);
        w.update_with_depth(&p, viewport, Some(&map));
        for (s, z) in w.batch.iter().zip(&w.depths) {
            if s[5] == -5. && s[6] > 0. {
                assert!(*z > 0., "no old screen-bottom rings in a depth scene");
                count += 1;
            }
        }
        assert!(w.surface.ripples.len() <= 16);
        if !w.surface.ripples.is_empty() {
            frames += 1;
        }
    }
    println!("RIPPLE natural water hit frames={frames}, visible-size ring sprites={count}");
    // Far open water may legitimately be too remote for a resolvable ring.
    assert!(frames > 0);
}

#[test]
#[ignore = "Real candidate format5 scene required; CPU only, no configuration changes"]
fn alpine_foreground_scale_distribution() {
    use crate::depth::DepthMap;
    let map = if let Some(path) = std::env::var_os("ATMOSPHERE_MEADOW_PACK") {
        let bytes = std::fs::read(path).unwrap();
        let (m, _) = crate::pack::parse(&bytes).unwrap();
        let (raw, crc) = crate::pack::depth_attachments(&bytes, &m)[0].unwrap();
        DepthMap::parse(raw, crc).unwrap()
    } else {
        // Isolated early scale QA: actual Blender raw depth+semantic+camera,
        // geometry CRC=0 solely for this explicit raw-sidecar test (not a pack).
        let raw = std::fs::read(
            std::env::var_os("ATMOSPHERE_MEADOW_RAW_ATDP")
                .expect("actual R31 candidate raw sidecar"),
        )
        .unwrap();
        DepthMap::parse(&raw, 0).unwrap()
    };
    let lighthouse = crate::real_lighthouse_depth();
    let other = crate::depth::second_fixture_depth();
    assert!(
        (lighthouse.particle_scale() - 0.9935).abs() < 0.002,
        "approved lighthouse baseline preserved"
    );
    assert!(other.particle_scale().is_finite() && (0.15..=40.).contains(&other.particle_scale()));
    assert!((0.7..=3.).contains(&map.particle_scale()));
    println!(
        "SCALE lighthouse={} alpine={} second={}",
        lighthouse.particle_scale(),
        map.particle_scale(),
        other.particle_scale()
    );
    for vp in [[1920., 1080.], [3440., 1440.]] {
        for mode in ["spring", "autumn", "rain", "snow"] {
            for sc in [40., map.particle_scale()] {
                let mut w = Weather {
                    distribution_v2: true,
                    leaf_size_v21: true,
                    scene_scale: sc,
                    ..Default::default()
                };
                let mut visible = [0usize; 3];
                let mut total = [0usize; 3];
                let mut foreground = 0usize;
                let mut foreground_visible = 0usize;
                let mut absolute_near_visible = 0usize;
                for n in 0..360 {
                    let p = crate::depth_demo_params(mode, n as f32 / 30.);
                    w.update_with_depth(&p, vp, Some(&map));
                    for (v, z) in w.batch.iter().zip(&w.depths) {
                        if !matches!(v[5] as i32, -1 | -2 | -3 | -9 | -10)
                            || *z <= 0.
                            || v[6] <= 0.001
                            || v[0] < 0.
                            || v[0] > vp[0]
                            || v[1] < 0.
                            || v[1] > vp[1]
                        {
                            continue;
                        }
                        let uv = DepthMap::screen_to_uv([v[0], v[1]], vp);
                        let x = (uv[0] * map.width as f32)
                            .floor()
                            .clamp(0., map.width as f32 - 1.)
                            as usize;
                        let y = (uv[1] * map.height as f32)
                            .floor()
                            .clamp(0., map.height as f32 - 1.)
                            as usize;
                        let oc = map.codes[y * map.width as usize + x];
                        let show = oc == 65535 || *z <= (oc as f32 / 65535.) + 0.0003;
                        let physical = map
                            .decode((*z * 65535.).round().min(65534.) as u16)
                            .unwrap();
                        let relative = physical / sc;
                        let bin = if relative < 6. {
                            0
                        } else if relative < 30. {
                            1
                        } else {
                            2
                        };
                        total[bin] += 1;
                        visible[bin] += usize::from(show);
                        if v[1] > vp[1] * 0.6 {
                            foreground += 1;
                            foreground_visible += usize::from(show);
                        }
                        if physical < 20. && show {
                            absolute_near_visible += 1;
                        }
                    }
                    assert!(w.surface.ripples.is_empty(), "alpine has no water");
                    assert!(w.depth_stats().2 <= 32);
                }
                println!(
                    "ALPINE_SCALE {:?} {} scale={:.4} visible={:?} total={:?} foreground={}/{} actual_near={} contacts={:?}",
                    vp,
                    mode,
                    sc,
                    visible,
                    total,
                    foreground_visible,
                    foreground,
                    absolute_near_visible,
                    w.depth_stats()
                );
                if sc != 40. {
                    assert!(
                        foreground_visible > 0
                            && absolute_near_visible > 0
                            && visible.iter().all(|v| *v > 0),
                        "weather should be visible through near/middle/far"
                    );
                }
            }
        }
    }
    // Legacy preserves its 2-D fallback and different valid camera must not inherit the R31.
    let mut w = Weather::default();
    w.update_with_depth(
        &crate::depth_demo_params("snow", 0.),
        [960., 540.],
        Some(&other),
    );
    assert!(w.depths.iter().any(|v| *v > 0.));
    w.update_with_depth(&crate::depth_demo_params("snow", 1.), [960., 540.], None);
    assert!(w.depths.is_empty());
}

#[test]
#[ignore = "Real R31 raw snow anchors (or complete actual pack) required; CPU only"]
fn alpine_true_snow_contacts_with_foreground_scale() {
    use crate::depth::DepthMap;
    let maps = if let Some(path) = std::env::var_os("ATMOSPHERE_MEADOW_PACK") {
        let bytes = std::fs::read(path).unwrap();
        let (m, _) = crate::pack::parse(&bytes).unwrap();
        crate::pack::depth_attachments(&bytes, &m).map(|v| {
            let (b, c) = v.unwrap();
            DepthMap::parse(b, c).unwrap()
        })
    } else {
        let root = std::path::PathBuf::from(
            std::env::var_os("ATMOSPHERE_MEADOW_RAW_ROOT").expect("real anchors"),
        );
        [
            "actual-r31-clear-scale-qa.atdp",
            "actual-r31-snow25-scale-qa.atdp",
            "actual-r31-snow50-scale-qa.atdp",
            "actual-r31-snow100-scale-qa.atdp",
        ]
        .map(|name| DepthMap::parse(&std::fs::read(root.join(name)).unwrap(), 0).unwrap())
    };
    let sc = maps[0].particle_scale();
    let mut hits = 0;
    for vp in [[1920., 1080.], [3440., 1440.]] {
        for (i, map) in maps.iter().enumerate().skip(1) {
            assert!(map.same_calibration(&maps[0]));
            for mode in ["rain", "snow", "autumn"] {
                let mut w = Weather {
                    distribution_v2: true,
                    leaf_size_v21: true,
                    scene_scale: sc,
                    ..Default::default()
                };
                for n in 0..900 {
                    let mut p = crate::depth_demo_params(mode, n as f32 / 30.);
                    p[11] = [0., 0.25, 0.5, 1.][i];
                    w.update_with_depth(&p, vp, Some(map));
                    assert!(w.surface.ripples.is_empty());
                    assert!(w.depth_stats().2 <= 32);
                    for (_, _, class, _, _) in w.depth_contact_samples() {
                        assert!(
                            matches!(class, 2 | 5),
                            "only genuine visible solid terrain/rock"
                        );
                    }
                }
                hits += w.depth_stats().0;
                println!(
                    "ALPINE_SNOW_CONTACT {:?} anchor={} mode={mode} hits={:?} classes={:?}",
                    vp,
                    i,
                    w.depth_stats(),
                    w.depth_hit_classes()
                );
            }
        }
    }
    assert!(
        hits > 0,
        "expected naturally visible solid snow surface contacts"
    );
}

#[test]
#[ignore = "Actual R31 source depth/semantic; natural trajectory, no targeted contacts"]
fn alpine_clear_natural_landing_180s() {
    use crate::depth::DepthMap;
    let map = if let Some(path) = std::env::var_os("ATMOSPHERE_MEADOW_PACK") {
        let bytes = std::fs::read(path).unwrap();
        let (m, _) = crate::pack::parse(&bytes).unwrap();
        let (b, c) = crate::pack::depth_attachments(&bytes, &m)[0].unwrap();
        DepthMap::parse(b, c).unwrap()
    } else {
        let raw =
            std::fs::read(std::env::var_os("ATMOSPHERE_MEADOW_RAW_ATDP").expect("actual R31"))
                .unwrap();
        DepthMap::parse(&raw, 0).unwrap()
    };
    let sc = map.particle_scale();
    for vp in [[1920., 1080.], [3440., 1440.]] {
        for mode in ["spring", "autumn"] {
            let mut w = Weather {
                distribution_v2: true,
                leaf_size_v21: true,
                scene_scale: sc,
                ..Default::default()
            };
            let mut attached_frames = 0usize;
            let mut visible_contact_frames = 0usize;
            let (mut vis, mut hidden) = (0usize, 0usize);
            for n in 0..5400 {
                w.update_with_depth(
                    &crate::depth_demo_params(mode, n as f32 / 30.),
                    vp,
                    Some(&map),
                );
                let contact = w.depth_contact_samples();
                if !contact.is_empty() {
                    attached_frames += 1;
                }
                if contact.iter().any(|(_, _, class, _, p)| {
                    assert!(matches!(*class, 2 | 5));
                    map.project(*p).is_some_and(|[u, v, z]| {
                        let q = DepthMap::uv_to_screen([u, v], vp);
                        if q[0] < 0. || q[0] >= vp[0] || q[1] < 0. || q[1] >= vp[1] {
                            return false;
                        }
                        let x = (u * map.width as f32)
                            .floor()
                            .clamp(0., map.width as f32 - 1.)
                            as usize;
                        let y = (v * map.height as f32)
                            .floor()
                            .clamp(0., map.height as f32 - 1.)
                            as usize;
                        let oc = map.codes[y * map.width as usize + x];
                        map.encode_z(z * 0.985) <= oc as f32 / 65535. + 0.0003 || oc == 65535
                    })
                }) {
                    visible_contact_frames += 1;
                }
                for (s, z) in w.batch.iter().zip(&w.depths) {
                    if !matches!(s[5] as i32, -9 | -10)
                        || s[6] <= 0.001
                        || *z <= 0.
                        || s[0] < 0.
                        || s[0] >= vp[0]
                        || s[1] < 0.
                        || s[1] >= vp[1]
                    {
                        continue;
                    }
                    let uv = DepthMap::screen_to_uv([s[0], s[1]], vp);
                    let x = (uv[0] * map.width as f32)
                        .floor()
                        .clamp(0., map.width as f32 - 1.) as usize;
                    let y = (uv[1] * map.height as f32)
                        .floor()
                        .clamp(0., map.height as f32 - 1.) as usize;
                    let oc = map.codes[y * map.width as usize + x];
                    if oc == 65535 || *z <= oc as f32 / 65535. + 0.0003 {
                        vis += 1;
                    } else {
                        hidden += 1;
                    }
                }
            }
            println!(
                "ALPINE_CLEAR_180S {:?} {mode} hits={:?} attached_frames={attached_frames} approx_visible_contact_frames={visible_contact_frames} airborne_visible={vis} airborne_hidden={hidden}",
                vp,
                w.depth_stats()
            );
            assert!(vis > 0 && hidden > 0);
        }
    }
}

#[test]
fn scene_effects_toggle_particles_and_glass_cleanly() {
    let mut p = [0f32; 32];
    p[2] = 10.0;
    p[12] = 8.0; // Thunderstorm
    p[13] = 3.0; // Heavy
    p[14] = 1.0;
    p[15] = 1.0; // Residue
    let mut w = Weather::default();
    w.effects.glass_drops = crate::pack::GlassDropsMode::Off;
    w.effects.lightning = false;
    let out = w.update(&p, [1920., 1080.]);
    assert_eq!(w.glass_opacity(), 0.);
    assert!(
        !w.batch.iter().any(|s| s[5] >= 0.),
        "glass drops should be disabled"
    );
    assert!(
        w.batch.iter().any(|s| s[5] == -1.),
        "rain streaks should still render"
    );
    assert_eq!(out[0], 0., "lightning flash should be suppressed");

    // Spring petals disabled
    let mut p_spring = [0f32; 32];
    p_spring[2] = 1.0;
    p_spring[12] = 0.0;
    p_spring[14] = 0.6;
    p_spring[31] = 4.0;
    let mut w2 = Weather::default();
    w2.effects.petals = false;
    w2.effects.dust = false;
    w2.update(&p_spring, [1920., 1080.]);
    assert!(!w2.batch.iter().any(|s| s[5] == -9.), "petals disabled");
    assert!(!w2.batch.iter().any(|s| s[5] == -8.), "dust disabled");

    // Autumn leaves disabled
    let mut p_autumn = p_spring;
    p_autumn[31] = 2.0;
    let mut w3 = Weather::default();
    w3.effects.leaves = false;
    w3.update(&p_autumn, [1920., 1080.]);
    assert!(!w3.batch.iter().any(|s| s[5] == -10.), "leaves disabled");

    // Summer night fireflies disabled
    let mut p_night = [0f32; 32];
    p_night[2] = 1.0;
    p_night[8] = 1.0;
    p_night[12] = 0.0;
    p_night[30] = 1.0;
    let mut w4 = Weather::default();
    w4.effects.fireflies = false;
    w4.update(&p_night, [1920., 1080.]);
    assert!(!w4.batch.iter().any(|s| s[5] == -7.), "fireflies disabled");
}
