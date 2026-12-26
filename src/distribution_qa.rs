//! CPU audit of particle distribution. Uses the real visible R16 depth data and native
//! Weather batch, but approximates sprite footprints; no GPU shader timing or native pixels.
use crate::{depth::DepthMap, particles::Weather};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default)]
struct Bin {
    active: f64,
    onscreen: f64,
    visible: f64,
    pre_alpha: f64,
    visible_alpha: f64,
    visible_area_alpha: f64,
    r_sum: f64,
    r_min: f64,
    r_max: f64,
}
impl Bin {
    fn observe(&mut self, radius: f64, on: bool, visible: f64, a: f64, v: f64, area: f64) {
        self.active += 1.;
        self.onscreen += usize::from(on) as f64;
        self.visible += usize::from(visible >= 0.10 && v > 0.005) as f64;
        self.pre_alpha += a;
        self.visible_alpha += v;
        self.visible_area_alpha += area;
        self.r_sum += radius;
        if self.active == 1. {
            self.r_min = radius;
        } else {
            self.r_min = self.r_min.min(radius);
        }
        self.r_max = self.r_max.max(radius);
    }
    fn report(&self, n: f64) -> Value {
        json!({
            "active_mean":self.active/n,
            "onscreen_mean":self.onscreen/n,
            "visible_equiv_count_mean":self.visible/n,
            "pre_alpha_mean":self.pre_alpha/n,
            "visible_alpha_mean":self.visible_alpha/n,
            "alpha_retained":ratio(self.visible_alpha,self.pre_alpha),
            "visible_area_alpha_css_px2_mean":self.visible_area_alpha/n,
            "rect_equivalent_radius_css_px_mean":ratio(self.r_sum,self.active),
            "rect_equivalent_radius_css_px_min":self.r_min,
            "rect_equivalent_radius_css_px_max":self.r_max,
        })
    }
}

fn ratio(a: f64, b: f64) -> f64 {
    if b > 1e-8 { a / b } else { 0. }
}
fn visibility(map: &DepthMap, uv: [f32; 2], z: f32) -> (f64, f64) {
    let (x, y) = (
        uv[0] * map.width as f32 - 0.5,
        uv[1] * map.height as f32 - 0.5,
    );
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let mut visible = 0.0;
    let mut missing = 0.0;
    for dy in 0..2 {
        for dx in 0..2 {
            let px = (i + dx).clamp(0, map.width as i32 - 1) as usize;
            let py = (j + dy).clamp(0, map.height as i32 - 1) as usize;
            let q = map.codes[py * map.width as usize + px];
            let weight =
                (if dx == 0 { 1. - fx } else { fx }) * (if dy == 0 { 1. - fy } else { fy });
            // Independently compare each texel, matching D3D threshold. Missing depth
            // denotes no sampled visible geometry, NOT necessarily physical sky.
            let v = z <= 0. || q == 65535 || z <= q as f32 / 65535. + 0.0003;
            if v {
                visible += weight;
            }
            if q == 65535 {
                missing += weight;
            }
        }
    }
    (visible as f64, missing as f64)
}

fn footprint(tile: i32, x: f32, y: f32, s: &[f32; 8]) -> f32 {
    let r = x.hypot(y);
    match tile {
        -1 => {
            let tail = y < 0.04;
            let width = s[7] * (if tail { 0.58 } else { 1. });
            width.min((0.5 + (width - x.abs() * s[2]) * 0.5).clamp(0., 1.))
                * (if tail { 0.38 } else { 1. })
                * 0.64
                * 0.92
        }
        -2 | -3 => {
            let r = if tile == -2 { r * 0.92 } else { r };
            let (aa, bb, cc, l, h) = if tile == -2 {
                (0.96, 0.72, 0.18, 0.42, 0.75)
            } else {
                (0.50, 0.28, 0.05, 0.45, 0.82)
            };
            let q = (r / l).clamp(0., 1.);
            let t = ((r - l) / (h - l)).clamp(0., 1.);
            ((aa * (1. - q) + bb * q) * (1. - t) + cc * t) * ((1. - r) / (1. - h)).clamp(0., 1.)
        }
        -9 | -10 => {
            // bounded oval leaf/petal approximation; native HLSL shape more complex.
            ((1. - (x / 0.95).powi(2) - (y / 0.72).powi(2)) * 4.).clamp(0., 1.)
        }
        _ => 0.,
    }
}
fn matches_mode(mode: &str, tile: i32) -> bool {
    match mode {
        "spring" => tile == -9,
        "autumn" => tile == -10,
        "rain" => tile == -1,
        "snow" => matches!(tile, -2 | -3),
        _ => false,
    }
}
fn cv(a: &[f64]) -> f64 {
    let mean = a.iter().sum::<f64>() / a.len() as f64;
    ratio(
        (a.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / a.len() as f64).sqrt(),
        mean,
    )
}

#[test]
fn native_particle_distribution_metrics() {
    let map = crate::real_lighthouse_depth();
    for viewport in [[1920., 1080.], [3440., 1440.]] {
        let mut missing_fraction = 0.;
        for y in 0..60 {
            for x in 0..120 {
                let uv = DepthMap::screen_to_uv(
                    [
                        (x as f32 + 0.5) * viewport[0] / 120.,
                        (y as f32 + 0.5) * viewport[1] / 60.,
                    ],
                    viewport,
                );
                missing_fraction += visibility(&map, uv, 0.).1 / 7200.;
            }
        }
        for mode in ["spring", "autumn", "rain", "snow"] {
            for (label, depth_enabled, v2, v21) in [
                ("legacy", false, false, false),
                ("depth_v1", true, false, false),
                ("depth_v2", true, true, false),
                ("depth_v21", true, true, true),
                ("depth_v3", true, true, true),
            ] {
                let mut weather = Weather::default();
                weather.distribution_v2 = v2;
                weather.leaf_size_v21 = v21;
                weather.spatial_distribution = label == "depth_v3";
                weather.perceptual_density = if weather.spatial_distribution {
                    std::env::var("ATMOSPHERE_QA_DENSITY")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1)
                } else {
                    0
                };
                let mut bins = [Bin::default(); 4]; // near,mid,far,unassigned (legacy)
                let mut grid = [0.; 12];
                let mut count_grid = [0.; 12];
                let mut miss = 0.;
                let mut sampled = 0.;
                let mut vis_t = vec![];
                let mut alpha_t = vec![];
                let mut area_t = vec![];
                let mut times = vec![];
                let mut n = 0.;
                for frame in 0..360 {
                    let p = crate::depth_demo_params(mode, frame as f32 / 30.);
                    let start = std::time::Instant::now();
                    weather.update_with_depth(&p, viewport, depth_enabled.then_some(&map));
                    times.push(start.elapsed().as_secs_f64() * 1000.);
                    if frame < 60 || frame % 3 != 0 {
                        continue;
                    }
                    n += 1.;
                    let mut visible_count = 0.;
                    let mut alpha_sum = 0.;
                    let mut area_sum = 0.;
                    for (index, s) in weather.batch.iter().enumerate() {
                        let tile = s[5] as i32;
                        if !matches_mode(mode, tile) || s[6] <= 0.001 || s[2] <= 0. || s[3] <= 0. {
                            continue;
                        }
                        assert!(s.iter().all(|v| v.is_finite()));
                        let enc = if depth_enabled {
                            weather.depths.get(index).copied().unwrap_or(-1.)
                        } else {
                            -1.
                        };
                        let depth = if enc > 0. {
                            map.decode((enc * 65535.).round().clamp(0., 65534.) as u16)
                        } else {
                            None
                        };
                        let bin = match depth {
                            Some(z) if z < 6. => 0,
                            Some(z) if z <= 30. => 1,
                            Some(_) => 2,
                            None => 3,
                        };
                        let (sin, cos) = s[4].sin_cos();
                        let (mut shape_weight, mut pre, mut post) = (0.0, 0.0, 0.0);
                        let mut on = false;
                        // Sample the rotated sprite footprint. Each subcell is weighted
                        // by the shape approximation, no depth values are interpolated.
                        for iy in 0..5 {
                            for ix in 0..5 {
                                let qx = (ix as f32 + 0.5) * 0.4 - 1.;
                                let qy = (iy as f32 + 0.5) * 0.4 - 1.;
                                let shape = footprint(tile, qx, qy, s) as f64;
                                shape_weight += shape;
                                if shape <= 1e-6 {
                                    continue;
                                }
                                let (dx, dy) = (qx * s[2] * 0.5, qy * s[3] * 0.5);
                                let x = s[0] + cos * dx - sin * dy;
                                let y = s[1] + sin * dx + cos * dy;
                                if x < 0. || x >= viewport[0] || y < 0. || y >= viewport[1] {
                                    continue;
                                }
                                on = true;
                                let uv = DepthMap::screen_to_uv([x, y], viewport);
                                let (vis, absent) = visibility(&map, uv, enc);
                                pre += shape;
                                let v = shape * vis;
                                post += v;
                                let area = v * s[6] as f64 * s[2] as f64 * s[3] as f64 / 25.;
                                let cell = (y / viewport[1] * 3.).floor() as usize * 4
                                    + (x / viewport[0] * 4.).floor() as usize;
                                grid[cell] += area;
                                sampled += area;
                                miss += area * absent;
                            }
                        }
                        if shape_weight <= 0. {
                            continue;
                        }
                        let a = s[6] as f64 * pre / shape_weight;
                        let v = s[6] as f64 * post / shape_weight;
                        let area = post * s[6] as f64 * s[2] as f64 * s[3] as f64 / 25.;
                        let vis = ratio(post, pre);
                        let visible = vis >= 0.10 && v > 0.005;
                        let r = (s[2] as f64 * s[3] as f64).sqrt() * 0.5;
                        bins[bin].observe(r, on, vis, a, v, area);
                        visible_count += usize::from(visible) as f64;
                        alpha_sum += v;
                        area_sum += area;
                        if visible
                            && s[0] >= 0.
                            && s[0] < viewport[0]
                            && s[1] >= 0.
                            && s[1] < viewport[1]
                        {
                            let cell = (s[1] / viewport[1] * 3.).floor() as usize * 4
                                + (s[0] / viewport[0] * 4.).floor() as usize;
                            count_grid[cell] += 1.;
                        }
                    }
                    vis_t.push(visible_count);
                    alpha_t.push(alpha_sum);
                    area_t.push(area_sum);
                }
                times.sort_by(f64::total_cmp);
                let scene_missing = ratio(miss, sampled);
                let low = grid[8..12].iter().sum::<f64>();
                let upper = grid[..4].iter().sum::<f64>();
                let sum = grid.iter().sum::<f64>();
                let grid_area = grid.map(|x| ratio(x, sum));
                let grid_count = count_grid.map(|x| x / n);
                let report = json!({
                    "mode":mode,"variant":label,"viewport_css_px":viewport,
                    "analysis_frames":n,"bins":[bins[0].report(n),bins[1].report(n),bins[2].report(n),bins[3].report(n)],
                    "bin_defs":["z<6m","6<=z<=30m","z>30m","unassigned"],
                    "visible_center_count_grid_4x3_per_frame":grid_count,
                    "visible_area_alpha_grid_4x3_fraction":grid_area,
                    "visible_area_alpha_grid_cv":cv(&grid),
                    "lower_top_area_alpha_ratio":ratio(low,upper),
                    "visible_area_alpha_mean":sum/n,
                    "scene_missing_depth_area_fraction":missing_fraction,
                    "particle_missing_depth_area_alpha_fraction":scene_missing,
                    "particle_missing_depth_relative_density":ratio(scene_missing,missing_fraction),
                    "particle_valid_depth_relative_density":ratio(1.-scene_missing,1.-missing_fraction),
                    "visible_count_temporal_cv":cv(&vis_t),"visible_alpha_temporal_cv":cv(&alpha_t),
                    "visible_area_alpha_temporal_cv":cv(&area_t),
                    "cpu_weather_update_p50_ms":times[times.len()/2],
                    "cpu_weather_update_p95_ms":times[times.len()*95/100],
                    "contact_stats":weather.depth_stats(),
                    "limitations":"CPU 5x5 rotated sprite approximation; valid/invalid geometry is a proxy, not high-res sky mask. Shape/rain/snow weights approximate; actual renderer additionally maxes depth visibility with true skyWeight. Not GPU measurements."
                });
                println!("DISTRIBUTION {}", report);
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Crossing {
    prev: Option<([f32; 2], u8, bool)>,
    covered: Option<u8>,
}
/// Long native trajectory audit, including uninterrupted entry into and exit
/// from actual visible surface silhouettes. This is a centre/footprint proxy,
/// not a claim of hidden geometry or pixel-exact shader visibility.
#[test]
#[ignore = "Detailed deterministic trajectory A/B over real embedded maps"]
fn spatial_distribution_real_scene_audit() {
    for (id, data) in [
        ("lighthouse-coast", crate::pack::LIGHTHOUSE),
        ("alpine-meadow", crate::pack::ALPINE_MEADOW),
    ] {
        let (m, _) = crate::pack::parse(data).unwrap();
        let maps = crate::pack::depth_attachments(data, &m).map(|a| {
            let (raw, crc) = a.unwrap();
            DepthMap::parse(raw, crc).unwrap()
        });
        let scale = maps[0].particle_scale();
        let far_start = maps[0].weather_far_start();
        for viewport in [[1920., 1080.], [3440., 1440.]] {
            for (mode, anchor) in [
                ("spring", 0),
                ("autumn", 0),
                ("rain", 0),
                ("snow", 0),
                ("snow", 1),
                ("snow", 2),
                ("snow", 3),
            ] {
                let map = &maps[anchor];
                for seed in [0u32, 17, 1337] {
                    for spatial in [false, true] {
                        let mut w = Weather::default();
                        w.qa_seed(seed);
                        w.distribution_v2 = true;
                        w.leaf_size_v21 = true;
                        w.spatial_distribution = spatial;
                        w.perceptual_density = if spatial {
                            std::env::var("ATMOSPHERE_QA_DENSITY")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(1)
                        } else {
                            0
                        };
                        w.scene_scale = scale;
                        w.scene_far_start = far_start;
                        let frames = if mode == "autumn" || mode == "spring" {
                            5400
                        } else {
                            360
                        };
                        let mut bins = [Bin::default(); 3];
                        let mut n = 0.;
                        let mut crossings: Vec<Crossing> = Vec::new();
                        let mut entered = [0u64; 7];
                        let mut emerged = [0u64; 7];
                        let mut times = Vec::new();
                        let mut shape_stats = [(f32::INFINITY, 0.0f32); 3];
                        for frame in 0..frames {
                            let mut p = crate::depth_demo_params(mode, frame as f32 / 30.);
                            if mode == "snow" {
                                p[11] = [0., 0.25, 0.5, 1.][anchor];
                            }
                            let start = std::time::Instant::now();
                            w.update_with_anchor_depth(
                                &p,
                                viewport,
                                Some(map),
                                Some(anchor as u8),
                                None,
                                None,
                            );
                            times.push(start.elapsed().as_secs_f64() * 1000.);
                            let mut slot = 0;
                            let sampling =
                                frame >= 60 && frame % if frames > 1000 { 15 } else { 3 } == 0;
                            if sampling {
                                n += 1.;
                            }
                            for (index, s) in w.batch.iter().enumerate() {
                                let tile = s[5] as i32;
                                if !matches_mode(mode, tile) {
                                    continue;
                                }
                                let j = slot;
                                slot += 1;
                                if crossings.len() <= j {
                                    crossings.push(Crossing::default());
                                }
                                let track = &mut crossings[j];
                                let enc = w.depths.get(index).copied().unwrap_or(-1.);
                                let visible_alpha = s[6] > 0.005;
                                let inside = s[0] >= 0.
                                    && s[0] < viewport[0]
                                    && s[1] >= 0.
                                    && s[1] < viewport[1];
                                if !inside || !visible_alpha || enc <= 0. {
                                    track.prev = None;
                                    track.covered = None;
                                    continue;
                                }
                                let Some(z) =
                                    map.decode((enc * 65535.).round().clamp(0., 65534.) as u16)
                                else {
                                    continue;
                                };
                                let bin = if z / scale < 6. {
                                    0
                                } else if z / scale <= 30. {
                                    1
                                } else {
                                    2
                                };
                                let xy = [s[0], s[1]];
                                let uv = DepthMap::screen_to_uv(xy, viewport);
                                let ix = (uv[0] * map.width as f32).clamp(0., map.width as f32 - 1.)
                                    as usize;
                                let iy = (uv[1] * map.height as f32)
                                    .clamp(0., map.height as f32 - 1.)
                                    as usize;
                                let c = map.semantic[iy * map.width as usize + ix];
                                let (vis, _) = visibility(map, uv, enc);
                                let blocked = vis < 0.10;
                                let direct = track.prev.is_some_and(|(q, _, _)| {
                                    (q[0] - xy[0]).abs() < viewport[0] * 0.07
                                        && (q[1] - xy[1]).abs() < viewport[1] * 0.09
                                });
                                if direct {
                                    if blocked && matches!(c, 1 | 2 | 3 | 5 | 6) {
                                        if track.prev.is_some_and(|(_, _, b)| !b) {
                                            entered[c as usize] += 1;
                                            track.covered = Some(c);
                                        }
                                    } else if vis > 0.90 {
                                        if let Some(old) = track.covered.take() {
                                            // Must leave the previous silhouette, not move
                                            // in front of it along the viewing ray.
                                            if c != old {
                                                emerged[old as usize] += 1;
                                            }
                                        }
                                    }
                                } else {
                                    track.covered = None;
                                }
                                track.prev = Some((xy, c, blocked));
                                if !sampling {
                                    continue;
                                }
                                let (sin, cos) = s[4].sin_cos();
                                let (mut shape_weight, mut pre, mut post) = (0., 0., 0.);
                                let mut on = false;
                                for iy in 0..5 {
                                    for ix in 0..5 {
                                        let (qx, qy) = (
                                            (ix as f32 + 0.5) * 0.4 - 1.,
                                            (iy as f32 + 0.5) * 0.4 - 1.,
                                        );
                                        let shape = footprint(tile, qx, qy, s) as f64;
                                        shape_weight += shape;
                                        let (dx, dy) = (qx * s[2] * 0.5, qy * s[3] * 0.5);
                                        let (x, y) = (
                                            s[0] + cos * dx - sin * dy,
                                            s[1] + sin * dx + cos * dy,
                                        );
                                        if shape <= 1e-6
                                            || x < 0.
                                            || x >= viewport[0]
                                            || y < 0.
                                            || y >= viewport[1]
                                        {
                                            continue;
                                        }
                                        on = true;
                                        pre += shape;
                                        let (v, _) = visibility(
                                            map,
                                            DepthMap::screen_to_uv([x, y], viewport),
                                            enc,
                                        );
                                        post += shape * v;
                                    }
                                }
                                if shape_weight > 1e-6 {
                                    let r = (s[2] as f64 * s[3] as f64).sqrt() * 0.5;
                                    let area = post * s[6] as f64 * s[2] as f64 * s[3] as f64 / 25.;
                                    bins[bin].observe(
                                        r,
                                        on,
                                        ratio(post, pre),
                                        s[6] as f64 * pre / shape_weight,
                                        s[6] as f64 * post / shape_weight,
                                        area,
                                    );
                                    let d = s[2].max(s[3]);
                                    shape_stats[bin].0 = shape_stats[bin].0.min(d);
                                    shape_stats[bin].1 = shape_stats[bin].1.max(d);
                                }
                            }
                        }
                        times.sort_by(f64::total_cmp);
                        println!(
                            "SPATIAL_AUDIT {}",
                            json!({"scene":id,"mode":mode,"anchor":anchor,"viewport":viewport,"seed":seed,"spatial":spatial,"scale":scale,"far_start":far_start,"bins":bins.map(|b|b.report(n)),"entered":entered,"emerged":emerged,"shape":shape_stats.map(|(a,b)|[if a.is_finite(){a}else{0.},b]),"contacts":w.depth_stats(),"hits":w.depth_hit_classes().0,"p95":times[times.len()*95/100]})
                        );
                    }
                }
            }
        }
    }
}
