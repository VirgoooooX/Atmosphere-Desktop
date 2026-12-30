//! Weather on a bottom taskbar or the screen bottom when the bar is vertical.
use super::{RainHit, Sprite, Weather, depth_jitter, desktop_particles};
use crate::depth::DepthMap;

// The wallpaper blends between authored stages in two seconds. Desktop snow
// follows those stages at a slower pace, in fractions of local full depth.
pub(crate) struct SnowStep {
    cover: f32,
    falling: bool,
    settled_scene: bool,
    rise: f32,
    thaw: f32,
}

impl SnowStep {
    pub fn new(p: &[f32; 32], dt: f32) -> Self {
        let kind = p[12] as usize;
        // p[27] is smoothstep(-12, 36, temperature); 0.15625 = freezing.
        let warmth = (p[27] - 0.15625).max(0.);
        let rain = if matches!(kind, 5..=8 | 13) {
            0.007
        } else {
            0.
        };
        Self {
            cover: p[11].clamp(0., 1.),
            falling: matches!(kind, 10..=12) && p[27] <= 0.22,
            // Don't grow snow during the brief crossfade to a warmer scene.
            settled_scene: kind <= 3 && matches!(p[11], 0.25 | 0.5 | 1.),
            rise: dt / 150.,
            thaw: dt * ((warmth * (1. + p[25]) * 0.016).min(0.012) + rain),
        }
    }

    pub fn apply(&self, depth: &mut f32, deposited: &mut f32, full: f32) {
        let stage = full * self.cover;
        if self.falling {
            // A few flakes can settle before the first ground stage appears.
            let goal = deposited.min(stage.max(full * 0.125));
            *depth = depth.max((*depth + self.rise * full).min(goal));
        } else {
            // A snow-covered scene can already have settled snow under a clear
            // sky. Discard unrendered impacts on thaw so they cannot rebound.
            if self.settled_scene && *depth < stage {
                *depth = (*depth + self.rise * full).min(stage);
            } else if *depth > stage {
                *depth = (*depth - self.thaw * full).max(stage);
            }
            *deposited = *depth;
        }
    }
}

pub(crate) fn dew_and_frost(p: &[f32; 32]) -> (f32, f32) {
    if p[12] > 4. {
        return (0., 0.);
    }
    let damp = ((p[10] - 0.78) / 0.2).clamp(0., 1.);
    let cold = ((0.23 - p[27]) / 0.05).clamp(0., 1.);
    let dawn = p[26] * (1. - p[25] * 5.).max(0.) * (1. - p[8]);
    let calm = (1.4 - p[14] * 1.5).clamp(0., 1.);
    (damp * calm * dawn * (1. - cold), damp * calm * cold)
}

pub(crate) fn hidden_at(map: &DepthMap, uv: [f32; 2], z: f32) -> bool {
    let col = ((uv[0] * map.width as f32) as u32).min(map.width - 1);
    let row = ((uv[1] * map.height as f32) as u32).min(map.height - 1);
    let depth = map.codes[(row * map.width + col) as usize];
    z > depth as f32 / 65535. + 0.0003
}

#[derive(Default)]
pub(super) struct Edge {
    pub top: f32,
    width: f32,
    snow: Vec<f32>,
    deposited: Vec<f32>,
    profile: Vec<f32>,
    previous: Vec<[f32; 2]>,
    impacts: Vec<RainHit>,
    resting: Vec<(Sprite, f32)>,
}

impl Edge {
    pub fn new(top: f32) -> Self {
        Self {
            top,
            ..Self::default()
        }
    }

    pub fn reset_flights(&mut self) {
        self.previous.clear();
    }

    #[cfg(test)]
    pub(crate) fn mean_depth(&self) -> f32 {
        self.snow.iter().sum::<f32>() / self.snow.len() as f32
    }

    fn height(&self, x: f32) -> f32 {
        let i = x.clamp(0., self.width) / self.width * (self.snow.len() - 1) as f32;
        let left = (i as usize).min(self.snow.len() - 2);
        self.snow[left] + (self.snow[left + 1] - self.snow[left]) * (i - left as f32)
    }

    // A soft footprint around the impact, with a stable, slowly undulating
    // ceiling. A change to lighter snow never truncates an existing drift.
    fn deposit(&mut self, x: f32, diameter: f32, kind: usize) {
        let gain = match kind {
            10 => 0.52,
            11 => 0.84,
            12 => 1.24,
            _ => return,
        };
        let dx = self.width / (self.snow.len() - 1) as f32;
        let j = (x / dx).round() as usize;
        let radius = 9. + diameter;
        let span = (radius / dx).ceil() as usize;
        let low = j.saturating_sub(span);
        let high = (j + span).min(self.snow.len() - 1);
        for (offset, h) in self.deposited[low..=high].iter_mut().enumerate() {
            let i = low + offset;
            let pos = dx * i as f32;
            let weight = (1. - ((pos - x) / radius).powi(2)).max(0.);
            *h = (*h + gain * weight * weight).min(self.profile[i]);
        }
    }

    fn condensation(&self, p: &[f32; 32], batch: &mut Vec<Sprite>) {
        // Reuse the scene's smoothed humidity, temperature and morning light.
        // In calm air, exposed surfaces can frost just above freezing.
        let (dew, frost) = dew_and_frost(p);
        for (tile, alpha, spacing) in [(-14., dew, 31.), (-15., frost, 10.)] {
            if alpha < 0.01 {
                continue;
            }
            for i in 0..(self.width / spacing) as usize {
                let x = (i as f32 + depth_jitter(i, 18)) * spacing;
                let k = depth_jitter(i, 19);
                let growth = (alpha * 1.4 - 0.4 * depth_jitter(i, 23)).clamp(0., 1.);
                if growth == 0. {
                    continue;
                }
                let h = (1.5 + 3.5 * k) * growth.sqrt();
                batch.push([
                    x,
                    self.top - self.height(x) - h * 0.5,
                    h * (1.08 + depth_jitter(i, 20)),
                    h,
                    0.,
                    tile,
                    alpha * (0.36 + k * 0.58),
                    k,
                ]);
            }
        }
    }

    pub fn update(
        &mut self,
        w: &mut Weather,
        p: &[f32; 32],
        viewport: [f32; 2],
        dt: f32,
        (map, secondary): (Option<&DepthMap>, Option<&DepthMap>),
        near_end: Option<f32>,
    ) {
        let [width, height] = viewport;
        if !(0. < self.top && self.top <= height && width > 0.) {
            return;
        }
        if self.width != width {
            *self = Self::new(self.top);
            self.width = width;
            self.snow.resize((width / 5.).ceil() as usize + 1, 0.);
            self.deposited.resize(self.snow.len(), 0.);
            let dx = width / (self.snow.len() - 1) as f32;
            self.profile = (0..self.snow.len())
                .map(|i| {
                    let pos = dx * i as f32;
                    10. + 6.
                        * (0.50
                            + 0.56 * (super::noise(pos * 0.011, 3.) - 0.5)
                            + 0.31 * (super::noise(pos * 0.042, 7.) - 0.5)
                            + 0.13 * (depth_jitter(i, 15) - 0.5))
                })
                .collect();
        }
        let kind = p[12] as usize;
        let rain = matches!(kind, 5..=8 | 13);
        let level = p[13].clamp(1., 3.) as usize;
        let step = SnowStep::new(p, dt);
        for (i, h) in self.snow.iter_mut().enumerate() {
            step.apply(h, &mut self.deposited[i], self.profile[i]);
        }
        self.impacts.retain_mut(|hit| hit.advance(dt));
        self.resting.retain_mut(|(leaf, age)| {
            let variation = depth_jitter(leaf[0].to_bits() as usize, 12);
            *age += dt * (0.53 + 0.58 * variation + 0.26 * p[14].min(2.));
            *age < 2.
        });
        for (slot, (idx, s, tip, eligible)) in desktop_particles(
            &mut w.batch[..w.active_count],
            &w.depths,
            near_end,
            &w.rain_rank,
            &w.leaf_layers,
        )
        .enumerate()
        {
            if slot == self.previous.len() {
                self.previous.push(tip);
            }
            let prev = std::mem::replace(&mut self.previous[slot], tip);
            // Keep history tied to the emitter even if its optical layer changes.
            if !eligible || tip[1] < self.top - 16. || s[6] <= 0. {
                continue;
            }
            let y = self.top - self.height(tip[0]);
            if tip[1] < y {
                continue;
            }
            // Suppress the collided particle until its unmodified emitter wraps.
            let opacity = std::mem::take(&mut s[6]);
            if dt == 0. || prev[1] >= y || (tip[0] - prev[0]).abs() > width * 0.5 {
                continue;
            }
            let x = prev[0] + (tip[0] - prev[0]) * ((y - prev[1]) / (tip[1] - prev[1]));
            if !(0.0..width).contains(&x) {
                continue;
            }
            if let Some(map) = map {
                let uv = DepthMap::screen_to_uv([x, y], viewport);
                let hidden = |m: &DepthMap| hidden_at(m, uv, w.depths[idx]);
                if hidden(map) && secondary.is_none_or(hidden) {
                    continue;
                }
            }
            if matches!(s[5], -9. | -10.) {
                let mut leaf = *s;
                leaf[0] = x;
                leaf[4] = 0.;
                leaf[6] = opacity;
                self.resting.push((leaf, 0.));
            } else if rain && s[5] == -1. {
                let chance = depth_jitter(slot + (p[2] * 60.) as usize, 17);
                if self.impacts.len() < [0, 22, 74, 160][level]
                    && chance < [0., 0.36, 0.60, 0.78][level]
                {
                    self.impacts.push(RainHit::new(x, kind, -s[4].tan()));
                }
            } else if step.falling {
                self.deposit(x, s[2], kind);
            }
        }
        let dx = width / (self.snow.len() - 1) as f32;
        for (i, pair) in self.snow.windows(2).enumerate() {
            let h = pair[0].max(pair[1]);
            if h > 0.01 {
                w.batch.push([
                    (i as f32 + 0.5) * dx,
                    self.top - (h + 1.) * 0.5,
                    dx,
                    h + 1.,
                    0.,
                    -13.,
                    pair[0],
                    pair[1],
                ]);
            }
        }
        if kind <= 4 {
            self.condensation(p, &mut w.batch);
        }
        for (mut leaf, age) in self.resting.iter().copied() {
            let lift = (age - 1.).max(0.);
            let flutter = (leaf[0] * 0.08 + lift * 5.).sin();
            leaf[0] += lift * lift * (p[14] * 85. + flutter * 13.);
            leaf[1] =
                self.top - self.height(leaf[0]) - leaf[3] * 0.30 - lift * (25. + 9. * flutter);
            leaf[4] += lift * (3. + flutter);
            leaf[6] *= 1. - lift;
            w.batch.push(leaf);
        }
        for hit in &self.impacts {
            hit.splash(self.top - self.height(hit.x), |mut s| {
                // A jet can return over a taller part of the melting drift.
                s[7] = self.top - self.height(s[0]);
                if s[1] < s[7] {
                    w.batch.push(s);
                }
            });
        }
        if map.is_some() {
            w.depths.resize(w.batch.len(), -1.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_petals_and_leaves_rest_then_leave() {
        for (mode, top) in [
            ("spring", 492.),
            ("autumn", 492.),
            ("spring", 540.),
            ("autumn", 540.),
        ] {
            let mut w = Weather::default();
            w.set_taskbar_top(Some(top));
            let mut settled = false;
            let mut lifted = false;
            for step in 0..300 {
                let p = crate::depth_demo_params(mode, step as f32 / 15.);
                w.update_with_depth(&p, [960., 540.], None);
                let edge = w.taskbar.as_ref().unwrap();
                for (s, age) in &edge.resting {
                    assert!(*age < 2.);
                    settled |= *age < 1.
                        && w.batch.iter().any(|v| {
                            v[0] == s[0] && v[5] == s[5] && (v[1] + v[3] * 0.30 - top).abs() < 0.001
                        });
                    lifted |= *age > 1.5;
                }
            }
            assert!(settled && lifted, "{mode}");
        }
    }

    #[test]
    fn taskbar_splashes_follow_melting_snow() {
        let mut w = Weather::default();
        let mut p = crate::depth_demo_params("rain", 0.);
        let viewport = [960., 540.];
        w.set_taskbar_top(Some(492.));
        w.update_with_depth(&p, viewport, None);
        let edge = w.taskbar.as_mut().unwrap();
        edge.snow.fill(10.);
        edge.impacts.push(RainHit::new(400., 6, 0.));
        let mut splash = false;
        for i in 1..=60 {
            p[2] = i as f32 / 30.;
            w.update_with_depth(&p, viewport, None);
            let edge = w.taskbar.as_ref().unwrap();
            assert!(edge.snow[0] < 10. && edge.snow[0] > 0.);
            assert!(w.batch.iter().any(|s| s[5] == -16.));
            for s in w.batch.iter().filter(|s| s[5] == -16.) {
                let surface = edge.top - edge.height(s[0]);
                assert!((s[7] - surface).abs() < 0.001 && s[1] < surface);
                splash |= s[1] < surface - 3.;
            }
        }
        assert!(splash);
    }

    #[test]
    fn taskbar_snow_levels_melt_and_clear() {
        let mut w = Weather::default();
        let mut p = crate::depth_demo_params("snow", 0.);
        let viewport = [960., 540.];
        w.set_taskbar_top(Some(492.));
        for (k, cover, min, max) in [
            (9, 0., 0., 0.),
            (10, 0.25, 2., 4.),
            (11, 0.5, 5., 8.),
            (12, 1., 10., 16.),
        ] {
            p[11] = cover;
            p[12] = k as f32;
            p[13] = ((k - 8) as f32).min(3.);
            for _ in 0..1500 {
                p[2] += 1. / 15.;
                w.update_with_depth(&p, viewport, None);
            }
            let edge = w.taskbar.as_ref().unwrap();
            let peak = edge.snow.iter().copied().fold(0.0, f32::max);
            assert!((min..=max).contains(&peak), "{k} {peak}");
            assert!(
                w.batch
                    .iter()
                    .filter(|s| s[5] == -13.)
                    .all(|s| s[1] + s[3] * 0.5 == 492.)
            );
        }
        let old = w.taskbar.as_ref().unwrap().snow.clone();
        p[11] = 0.;
        p[12] = 3.;
        p[2] += 1.;
        w.update_with_depth(&p, viewport, None);
        assert_eq!(w.taskbar.as_ref().unwrap().snow, old);
        p[27] = 0.6;
        p[2] += 0.1;
        w.update_with_depth(&p, viewport, None);
        let new = &w.taskbar.as_ref().unwrap().snow;
        assert!(old.iter().zip(new).all(|(a, b)| b <= a));
        assert_ne!(&old, new);
        let depth = new.clone();
        for y in [540., 482.] {
            w.set_taskbar_top(Some(y));
            w.update_with_depth(&p, viewport, None);
            assert_eq!(w.taskbar.as_ref().unwrap().snow, depth);
            assert!(w.batch.iter().any(|s| s[5] == -13.));
            assert!(
                w.batch
                    .iter()
                    .filter(|s| s[5] == -13.)
                    .all(|s| (s[1] + s[3] * 0.5 - y).abs() < 0.001)
            );
        }
        w.set_taskbar_top(None);
        assert!(w.taskbar.is_none());
    }

    #[test]
    fn taskbar_rain_uses_swept_tip_without_bottom_echo() {
        let mut w = Weather::default();
        let mut p = crate::depth_demo_params("rain", 0.);
        let mut count = 0;
        w.set_taskbar_top(Some(492.));
        for i in 0..90 {
            p[2] = i as f32 / 30.;
            w.update_with_depth(&p, [960., 540.], None);
            for s in w.batch.iter().filter(|s| s[5] == -16.) {
                assert!(s[7] == 492. && s[1] < 492.);
                count += 1;
            }
        }
        assert!(count > 0);
        w.set_taskbar_top(None);
        w.update_with_depth(&p, [960., 540.], None);
        assert!(
            !w.batch
                .iter()
                .any(|s| s[5] == -16. || s[5] == -5. && s[1] < 510.)
        );
    }

    #[test]
    #[ignore = "CPU snow coverage for all real depth layers"]
    fn taskbar_profile() {
        for scene in &crate::pack::BUILTINS {
            let (m, _) = crate::pack::parse(scene.bytes).unwrap();
            let layers = crate::pack::depth_attachments(scene.bytes, &m);
            // Renderer keeps the clear scene's calibration across all snow anchors.
            let clear = layers[0].map(|(blob, crc)| DepthMap::parse(blob, crc).unwrap());
            for layer in [0, 3] {
                let map = layers[layer].map(|(blob, crc)| DepthMap::parse(blob, crc).unwrap());
                let mut w = Weather {
                    scene_scale: clear.as_ref().map_or(1., DepthMap::particle_scale),
                    scene_far_start: clear.as_ref().map_or(30., DepthMap::weather_far_start),
                    spatial_distribution: clear.is_some(),
                    distribution_v2: clear.is_some(),
                    perceptual_density: u8::from(clear.is_some()),
                    leaf_size_v21: clear.is_some(),
                    ..Default::default()
                };
                w.set_taskbar_top(Some(1392.));
                let mut p = crate::depth_demo_params("snow", 0.);
                p[12] = 12.;
                p[13] = 3.;
                p[14] = 2.1;
                p[27] = 0.08;
                for step in 0..=450 {
                    p[2] = step as f32 / 15.;
                    w.update_with_depth(&p, [3440., 1440.], map.as_ref());
                }
                let h = &w.taskbar.as_ref().unwrap().snow;
                let cover = h.iter().filter(|&&v| v > 0.1).count();
                let avg = h.iter().sum::<f32>() / h.len() as f32;
                println!(
                    "{} layer={} cover={}/{} avg={:.3} near_end={:?} near_sprites={}",
                    scene.id,
                    layer,
                    cover,
                    h.len(),
                    avg,
                    map.as_ref().map(|_| 6. * w.scene_scale),
                    w.batch.iter().filter(|s| s[5] == -3.).count()
                );
                assert!(cover > h.len() / 2, "{} layer={layer}", scene.id);
            }
        }
    }
}
