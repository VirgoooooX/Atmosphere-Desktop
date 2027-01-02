//! Isolated visible-surface depth sidecar, ATDP version 1 (raw, bounded).
//! Geometry is sampled at pixel centers; this cannot represent hidden/back faces.
//! The CRC binds this file to the exact original scene pack, not a guessed scene name.
pub type Vec3 = [f32; 3];
const MAGIC: &[u8; 8] = b"ATDP\x01\0\0\0";
const HEADER: usize = 96;
const MAX_PIXELS: usize = 3840 * 2160;
const MAX_SWEEP_CELLS: usize = 900;
pub const UNKNOWN: u8 = 0;
#[cfg(test)]
pub const VEGETATION: u8 = 1;
pub const GROUND: u8 = 2;
pub const BUILDING: u8 = 3;
pub const WATER: u8 = 4;
pub const ROCK: u8 = 5;
pub const GLASS: u8 = 6;

#[derive(Clone)]
pub struct DepthMap {
    pub width: u32,
    pub height: u32,
    pub crop_centered: bool,
    pub near: f32,
    pub far: f32,
    pub codes: Vec<u16>,
    pub semantic: Vec<u8>,
    fx: f32,
    fy: f32,
    cx: f32,
    cy: f32,
    camera: [[f32; 4]; 3],
    lut: std::sync::Arc<[f32]>,
    log_range: f32,
    identity: (u32, u32),
    particle_scale: f32,
    weather_far_start: f32,
    outdoor: Option<std::sync::Arc<[u8]>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub position: Vec3,
    pub normal: Vec3,
    pub class: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactKind {
    Leaf,
    Petal,
    Rain,
    Snow,
}

#[derive(Clone, Copy)]
struct Triangle {
    a: Vec3,
    u: Vec3,
    v: Vec3,
    n: Vec3,
    class: u8,
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: Vec3, s: f32) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}

impl DepthMap {
    pub fn parse(bytes: &[u8], scene_crc: u32) -> Result<Self, String> {
        if bytes.len() < HEADER || &bytes[..8] != MAGIC {
            return Err("depth sidecar magic/version".into());
        }
        let uint = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let float = |i: usize| f32::from_bits(uint(i));
        let (width, height) = (uint(8), uint(12));
        let count = (width as usize)
            .checked_mul(height as usize)
            .ok_or("depth size overflow")?;
        if width < 2
            || height < 2
            || width > 3840
            || height > 2160
            || count > MAX_PIXELS
            || width as u64 * 9 != height as u64 * 16
            || bytes.len() != HEADER + count * 3
        {
            return Err("depth dimensions or raw payload size mismatch".into());
        }
        if uint(16) != scene_crc {
            return Err("depth scene CRC mismatch".into());
        }
        // Check the calibration and payload, not just image samples.
        if crc32fast::hash(&bytes[24..]) != uint(20) {
            return Err("depth payload/calibration CRC mismatch".into());
        }
        let (near, far, fx, fy, cx, cy) = (
            float(24),
            float(28),
            float(32),
            float(36),
            float(40),
            float(44),
        );
        if ![near, far, fx, fy, cx, cy].iter().all(|v| v.is_finite())
            || !(0.001..=10.).contains(&near)
            || far <= near
            || far > 1e6
            || fx < width as f32 * 0.1
            || fx > width as f32 * 10.
            || fy < height as f32 * 0.1
            || fy > height as f32 * 10.
            || cx < 0.
            || cy < 0.
            || cx > width as f32
            || cy > height as f32
        {
            return Err("invalid depth calibration".into());
        }
        let mut camera = [[0.; 4]; 3];
        for (i, row) in camera.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = float(48 + (i * 4 + j) * 4);
            }
        }
        if !camera
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() < 1e6)
        {
            return Err("invalid camera transform".into());
        }
        let [r0, r1, r2] = camera.map(|r| [r[0], r[1], r[2]]);
        if [r0, r1, r2]
            .iter()
            .any(|r| (dot(*r, *r) - 1.).abs() > 0.002)
            || dot(r0, r1).abs() > 0.002
            || dot(r1, r2).abs() > 0.002
            || dot(r2, r0).abs() > 0.002
            || (dot(cross(r0, r1), r2) - 1.).abs() > 0.005
        {
            return Err("camera transform is not a rigid right-handed rotation".into());
        }
        let codes: Vec<u16> = bytes[HEADER..HEADER + count * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| u16::from_le_bytes([v[0], v[1]]))
            .collect();
        let semantic = bytes[HEADER + count * 2..].to_vec();
        // 65535 denotes missing visible geometry, not necessarily sky.
        if semantic
            .iter()
            .zip(&codes)
            .any(|(&s, &d)| s > GLASS || (d == 65535 && s != UNKNOWN))
            || !codes.iter().any(|&d| d < 65535)
        {
            return Err("invalid semantic or missing all valid depths".into());
        }
        let log_range = (far / near).ln();
        let lut: std::sync::Arc<[f32]> = (0..=65534)
            .map(|q| near * (log_range * q as f32 / 65534.).exp())
            .collect::<Vec<_>>()
            .into();
        let (particle_scale, weather_far_start) =
            Self::compute_scales(width, height, near, &codes, &semantic, &lut, None);
        Ok(Self {
            width,
            height,
            crop_centered: false,
            near,
            far,
            codes,
            semantic,
            fx,
            fy,
            cx,
            cy,
            camera,
            lut,
            log_range,
            identity: (scene_crc, uint(20)),
            particle_scale,
            weather_far_start,
            outdoor: None,
        })
    }

    fn compute_scales(
        width: u32,
        height: u32,
        near: f32,
        codes: &[u16],
        semantic: &[u8],
        lut: &[f32],
        outdoor: Option<&[u8]>,
    ) -> (f32, f32) {
        let count = width as usize * height as usize;
        let allowed = |i: usize| outdoor.is_none_or(|m| m[i] != 0);
        // Histogram median avoids sorting millions of samples and excludes
        // sky, vegetation and water from the preferred local solid reference.
        let mut histogram = vec![0u32; 65535];
        let mut n = 0u64;
        for (i, (&q, &class)) in codes.iter().zip(semantic).enumerate() {
            if allowed(i) && q != 65535 && matches!(class, GROUND | BUILDING | ROCK) {
                histogram[q as usize] += 1;
                n += 1;
            }
        }
        if n < 16 {
            histogram.fill(0);
            n = 0;
            for (i, &q) in codes.iter().enumerate() {
                if allowed(i) && q != 65535 && lut[q as usize] < 10000. {
                    histogram[q as usize] += 1;
                    n += 1;
                }
            }
        }
        if n < 16 && outdoor.is_some() {
            return Self::compute_scales(width, height, near, codes, semantic, lut, None);
        }
        let mut sum = 0u64;
        let median = if n == 0 {
            12.
        } else {
            let q = histogram
                .iter()
                .position(|&count| {
                    sum += count as u64;
                    sum * 2 >= n
                })
                .unwrap_or(0);
            lut[q]
        };
        // The global solid median is a useful default, but a mountain/skyline
        // can occupy most solid pixels while nearby vegetation and ground are
        // only tens of metres away. A 40x weather volume then puts essentially
        // every "near" sprite behind that foreground. Use actual calibrated
        // visible depth in a broad lower central band of the original image.
        // This band stays largely inside the centered 16:9 / ultrawide cover
        // crop (including the fixed zoom), and is independent of monitor DPI
        // or scene identity. Do not infer depths from color or screen y.
        histogram.fill(0);
        let (w, h) = (width as usize, height as usize);
        let (x0, x1) = (w * 15 / 100, w * 85 / 100);
        let (y0, y1) = (h * 60 / 100, h * 86 / 100);
        let mut foreground_count = 0u64;
        let mut outdoor_band = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * w + x;
                if !allowed(i) {
                    continue;
                }
                outdoor_band += 1;
                let q = codes[i];
                // Visible foliage is reliable for depth/scale, not solid support.
                // Water, glass and unknown data do not define local-land scale.
                if q != 65535 && matches!(semantic[i], 1 | GROUND | BUILDING | ROCK) {
                    histogram[q as usize] += 1;
                    foreground_count += 1;
                }
            }
        }
        let min_samples = (outdoor_band / 8).max(16);
        let reference = if foreground_count >= min_samples {
            let mut total = 0u64;
            let q = histogram
                .iter()
                .position(|&count| {
                    total += count as u64;
                    total * 2 >= foreground_count
                })
                .unwrap_or(0);
            let local = lut[q];
            // Preserve ordinary established scenes. Blend continuously toward
            // the foreground only when the global solid estimate is strongly
            // dominated by distant terrain. No arbitrary scene-name override.
            let ratio = median / local.max(near);
            let u = ((ratio - 2.) / 3.).clamp(0., 1.);
            median + (local.min(median) - median) * u * u * (3. - 2. * u)
        } else {
            median
        };
        let particle_scale = (reference / 12.).clamp(0.15, 40.);
        // Weather has two different calibration needs: foreground distance
        // (local foliage/ground above), and a meaningful middle-distance
        // occluder volume. Sample actual terrestrial surfaces in the shared
        // cover crop; neither infinitely distant mountains nor water/sky
        // determine the volume. Only enough real pixels may move the far band.
        histogram.fill(0);
        let mut occluders = 0u64;
        for y in h * 14 / 100..h * 86 / 100 {
            for x in w * 5 / 100..w * 95 / 100 {
                let i = y * w + x;
                if !allowed(i) {
                    continue;
                }
                let q = codes[i];
                if q == 65535 || !matches!(semantic[i], 1 | GROUND | BUILDING | ROCK) {
                    continue;
                }
                let z = lut[q as usize] / particle_scale;
                if (20. ..=95.).contains(&z) {
                    histogram[q as usize] += 1;
                    occluders += 1;
                }
            }
        }
        let weather_far_start = if occluders >= (count / 200).max(16) as u64 {
            let mut total = 0u64;
            let q = histogram
                .iter()
                .position(|&n| {
                    total += n as u64;
                    total * 100 >= occluders * 85
                })
                .unwrap_or(0);
            (lut[q] / particle_scale + 3.).clamp(30., 95.)
        } else {
            30.
        };
        (particle_scale, weather_far_start)
    }

    pub fn build_outdoor_mask(
        depth_w: u32,
        depth_h: u32,
        mask_w: u32,
        mask_h: u32,
        pixels: &[u8],
        stride: usize,
    ) -> Option<std::sync::Arc<[u8]>> {
        if depth_w == 0 || depth_h == 0 || mask_w == 0 || mask_h == 0 || stride == 0 {
            return None;
        }
        let needed = (mask_w as usize)
            .checked_mul(mask_h as usize)?
            .checked_mul(stride)?;
        if pixels.len() < needed {
            return None;
        }
        let mut out = vec![0u8; depth_w as usize * depth_h as usize];
        for y in 0..depth_h as usize {
            let sy = (((y as u64 * 2 + 1) * mask_h as u64) / (depth_h as u64 * 2))
                .min(mask_h as u64 - 1) as usize;
            for x in 0..depth_w as usize {
                let sx = (((x as u64 * 2 + 1) * mask_w as u64) / (depth_w as u64 * 2))
                    .min(mask_w as u64 - 1) as usize;
                let v = pixels[(sy * mask_w as usize + sx) * stride];
                out[y * depth_w as usize + x] = u8::from(v >= 128);
            }
        }
        Some(out.into())
    }

    pub fn set_outdoor_mask(&mut self, outdoor: std::sync::Arc<[u8]>) {
        if outdoor.len() != self.width as usize * self.height as usize {
            return;
        }
        let (scale, far_start) = Self::compute_scales(
            self.width,
            self.height,
            self.near,
            &self.codes,
            &self.semantic,
            &self.lut,
            Some(&outdoor),
        );
        self.particle_scale = scale;
        self.weather_far_start = far_start;
        self.outdoor = Some(outdoor);
    }

    pub fn apply_weather_mask(&mut self, mask_w: u32, mask_h: u32, pixels: &[u8], stride: usize) {
        if let Some(outdoor) =
            Self::build_outdoor_mask(self.width, self.height, mask_w, mask_h, pixels, stride)
        {
            self.set_outdoor_mask(outdoor);
        }
    }

    #[inline]
    fn is_outdoor(&self, i: usize) -> bool {
        self.outdoor.as_ref().is_none_or(|m| m[i] != 0)
    }

    /// All authored depth anchors must use an identical calibration and code range.
    pub fn identity(&self) -> (u32, u32) {
        self.identity
    }

    /// Nominal particle distances are authored for a 12m reference scene; use
    /// robust median visible solid depth to scale independently of image resolution.
    pub fn particle_scale(&self) -> f32 {
        self.particle_scale
    }
    /// Scene-calibrated far-air reference, in the same units as particle_scale.
    /// Reuse the clear anchor during accumulation; never infer hidden geometry.
    pub fn weather_far_start(&self) -> f32 {
        self.weather_far_start
    }

    /// A bounded, deterministic set of visible ground/vegetation anchors for
    /// ambient insects. Prefer low vegetation near land, never sky/water/building.
    /// This is strictly sample-based, not a claim of full hidden geometry.
    pub fn ambient_habitat(&self) -> Vec<Vec3> {
        let step_x = (self.width as usize / 40).max(1);
        let step_y = (self.height as usize / 24).max(1);
        let max_z = (24. * self.particle_scale).clamp(12., 80.).min(self.far);
        let mut ground = Vec::new();
        let mut green = Vec::new();
        for y in (step_y / 2..self.height as usize).step_by(step_y) {
            for x in (step_x / 2..self.width as usize).step_by(step_x) {
                let Some((p, z, class)) = self.sample(x, y) else {
                    continue;
                };
                if z > max_z || z < self.near * 2. {
                    continue;
                }
                if class == GROUND {
                    ground.push(p);
                } else if class == 1 {
                    green.push(p);
                }
            }
        }
        // A dense transparent grass/foliage surface can hide nearly all land
        // from the sparse regular grid. Recover only actual valid visible ground
        // in this case; do not invent a floor beneath class-1 occlusion pixels.
        // Select at most one sample nearest each grid-cell centre. This bounded
        // pass executes only when preparing a new scene's habitat, not per frame.
        if ground.len() < 8 {
            let (w, h) = (self.width as usize, self.height as usize);
            let cols = w.div_ceil(step_x);
            let rows = h.div_ceil(step_y);
            let mut tile: Vec<Option<(usize, Vec3)>> = vec![None; cols * rows];
            for (i, &class) in self.semantic.iter().enumerate() {
                if class != GROUND || !self.is_outdoor(i) {
                    continue;
                }
                let Some(z) = self.decode(self.codes[i]) else {
                    continue;
                };
                if z > max_z || z < self.near * 2. {
                    continue;
                }
                let (x, y) = (i % w, i / w);
                let k = y / step_y * cols + x / step_x;
                let d = (x % step_x).abs_diff(step_x / 2).pow(2)
                    + (y % step_y).abs_diff(step_y / 2).pow(2);
                if tile[k].is_none_or(|(old, _)| d < old) {
                    let (p, _, _) = self.sample(x, y).unwrap();
                    tile[k] = Some((d, p));
                }
            }
            ground = tile.into_iter().flatten().map(|(_, p)| p).collect();
        }
        // Trees alone do not imply a grass surface. Restrict vegetation
        // anchors to genuine nearby land at a similar physical elevation.
        let mut near_green = Vec::new();
        for p in green {
            if ground
                .iter()
                .any(|g| (g[2] - p[2]).abs() < 0.7 && (g[0] - p[0]).hypot(g[1] - p[1]) < 1.6)
            {
                near_green.push(p);
            }
        }
        if near_green.len() >= 8 {
            near_green
        } else {
            near_green.extend(ground);
            near_green
        }
    }

    pub fn same_calibration(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.near == other.near
            && self.far == other.far
            && self.fx == other.fx
            && self.fy == other.fy
            && self.cx == other.cx
            && self.cy == other.cy
            && self.camera == other.camera
    }

    pub fn share_lut(&mut self, other: &Self) {
        if self.near == other.near && self.far == other.far {
            self.lut = other.lut.clone();
        }
        if self.outdoor.is_none()
            && self.width == other.width
            && self.height == other.height
            && let Some(outdoor) = &other.outdoor
        {
            self.set_outdoor_mask(outdoor.clone());
        }
    }

    pub fn encode_z(&self, z: f32) -> f32 {
        if !z.is_finite() || z <= 0. {
            return 0.;
        }
        (((z / self.near).ln() / self.log_range).clamp(0., 1.) * (65534. / 65535.)).max(1. / 65535.)
    }

    pub fn decode(&self, q: u16) -> Option<f32> {
        self.lut.get(q as usize).copied()
    }

    pub fn unproject(&self, uv: [f32; 2], z: f32) -> Vec3 {
        let local = [
            (uv[0] * self.width as f32 - self.cx) * z / self.fx,
            -(uv[1] * self.height as f32 - self.cy) * z / self.fy,
            -z,
        ];
        self.camera.map(|r| dot([r[0], r[1], r[2]], local) + r[3])
    }
    pub fn project(&self, p: Vec3) -> Option<[f32; 3]> {
        let d = sub(p, self.camera.map(|r| r[3]));
        let local: [f32; 3] = std::array::from_fn(|i| dot(d, self.camera.map(|r| r[i])));
        let z = -local[2];
        if !z.is_finite() || z < self.near || z > self.far {
            return None;
        }
        let uv = [
            (self.cx + self.fx * local[0] / z) / self.width as f32,
            (self.cy - self.fy * local[1] / z) / self.height as f32,
            z,
        ];
        uv.iter().all(|v| v.is_finite()).then_some(uv)
    }
    pub fn screen_uv(&self, screen: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        if !self.crop_centered {
            return Self::screen_to_uv(screen, viewport);
        }
        let a = viewport[0] / viewport[1] * self.height as f32 / self.width as f32;
        [
            0.5 + (screen[0] / viewport[0] - 0.5) * a.min(1.),
            0.5 + (screen[1] / viewport[1] - 0.5) * (1. / a).min(1.),
        ]
    }
    pub fn uv_screen(&self, uv: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        if !self.crop_centered {
            return Self::uv_to_screen(uv, viewport);
        }
        let a = viewport[0] / viewport[1] * self.height as f32 / self.width as f32;
        [
            (0.5 + (uv[0] - 0.5) / a.min(1.)) * viewport[0],
            (0.5 + (uv[1] - 0.5) / (1. / a).min(1.)) * viewport[1],
        ]
    }
    pub fn screen_to_uv(screen: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        let a = viewport[0] / viewport[1] * 9. / 16.;
        [
            0.5 + (screen[0] / viewport[0] - 0.5) * a.min(1.),
            (1. / 3.) + (screen[1] / viewport[1] - 1. / 3.) * (1. / a).min(1.),
        ]
    }
    pub fn uv_to_screen(uv: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        let a = viewport[0] / viewport[1] * 9. / 16.;
        [
            (0.5 + (uv[0] - 0.5) / a.min(1.)) * viewport[0],
            ((1. / 3.) + (uv[1] - 1. / 3.) / (1. / a).min(1.)) * viewport[1],
        ]
    }
    #[inline]
    fn sample(&self, x: usize, y: usize) -> Option<(Vec3, f32, u8)> {
        let i = y * self.width as usize + x;
        if !self.is_outdoor(i) {
            return None;
        }
        let z = self.decode(self.codes[i])?;
        Some((
            self.unproject(
                [
                    (x as f32 + 0.5) / self.width as f32,
                    (y as f32 + 0.5) / self.height as f32,
                ],
                z,
            ),
            z,
            self.semantic[i],
        ))
    }
    fn triangle(&self, x: usize, y: usize, second: bool) -> Option<Triangle> {
        let (a, za, ca) = if second {
            self.sample(x + 1, y + 1)?
        } else {
            self.sample(x, y)?
        };
        if !matches!(ca, GROUND | BUILDING | WATER | ROCK) {
            return None;
        }
        let (b, _, cb) = if second {
            self.sample(x, y + 1)?
        } else {
            self.sample(x + 1, y)?
        };
        let (c, _, cc) = if second {
            self.sample(x + 1, y)?
        } else {
            self.sample(x, y + 1)?
        };
        if ca != cb || ca != cc {
            return None;
        }
        let u = sub(b, a);
        let v = sub(c, a);
        if length(u).max(length(v)).max(length(sub(b, c))) >= 2.5f32.min(8. * za / self.fx) {
            return None;
        }
        let mut n = cross(u, v);
        let area = length(n);
        if area < 1e-10 {
            return None;
        }
        n = mul(n, if n[2] < 0. { -1. / area } else { 1. / area });
        if n[2] <= 0.12 {
            return None;
        }
        Some(Triangle {
            a,
            u,
            v,
            n,
            class: ca,
        })
    }
    fn bounds(&self, a: Vec3, b: Vec3, pad: i32) -> Option<(usize, usize, usize, usize)> {
        let aa = self.project(a)?;
        let bb = self.project(b)?;
        let axis = |i: usize, dim: u32| {
            let lo = ((aa[i].min(bb[i]) * dim as f32).floor() as i32)
                .saturating_sub(pad)
                .max(0);
            let hi = ((aa[i].max(bb[i]) * dim as f32).ceil() as i32)
                .saturating_add(pad)
                .min(dim as i32 - 2);
            (lo, hi)
        };
        let (x0, x1) = axis(0, self.width);
        let (y0, y1) = axis(1, self.height);
        if x1 < x0 || y1 < y0 || (x1 - x0 + 1) as usize * (y1 - y0 + 1) as usize > MAX_SWEEP_CELLS {
            return None;
        }
        Some((x0 as usize, x1 as usize, y0 as usize, y1 as usize))
    }
    pub fn swept(&self, a: Vec3, b: Vec3) -> Option<Contact> {
        let (x0, x1, y0, y1) = self.bounds(a, b, 2)?;
        let d = sub(b, a);
        let mut best = 1.00001;
        let mut hit = None;
        for y in y0..=y1 {
            for x in x0..=x1 {
                for second in [false, true] {
                    let Some(t) = self.triangle(x, y, second) else {
                        continue;
                    };
                    // Never turn a mere screen-space depth crossing into a hit.
                    if dot(t.n, d) >= -1e-6 {
                        continue;
                    }
                    let h = cross(d, t.v);
                    let det = dot(t.u, h);
                    if det.abs() < 1e-9 {
                        continue;
                    }
                    let inv = 1. / det;
                    let s = sub(a, t.a);
                    let u = dot(s, h) * inv;
                    let q = cross(s, t.u);
                    let v = dot(d, q) * inv;
                    let tau = dot(t.v, q) * inv;
                    if u >= -1e-5
                        && v >= -1e-5
                        && u + v <= 1.00001
                        && (1e-5..=1.).contains(&tau)
                        && tau < best
                    {
                        best = tau;
                        hit = Some(Contact {
                            position: add(a, mul(d, tau)),
                            normal: t.n,
                            class: t.class,
                        });
                    }
                }
            }
        }
        hit
    }
    /// Verify the SAME visible local support in a second real anchor. This never
    /// averages geometry or creates a contact where the other anchor has none.
    pub fn confirm_support(&self, contact: &Contact, tolerance: f32) -> bool {
        if !tolerance.is_finite() || tolerance <= 0. {
            return false;
        }
        self.support(contact.position, contact)
            .is_some_and(|other| {
                other.class == contact.class
                    && dot(other.normal, contact.normal) >= 0.8
                    && length(sub(other.position, contact.position)) <= tolerance.min(0.22)
            })
    }

    fn support(&self, p: Vec3, old: &Contact) -> Option<Contact> {
        let (x0, x1, y0, y1) = self.bounds(p, p, 3)?;
        let mut best = 0.22;
        let mut hit = None;
        for y in y0..=y1 {
            for x in x0..=x1 {
                for second in [false, true] {
                    let Some(t) = self.triangle(x, y, second) else {
                        continue;
                    };
                    if t.class != old.class || dot(t.n, old.normal) <= 0.67 {
                        continue;
                    }
                    let dist = dot(sub(p, t.a), t.n);
                    if dist.abs() >= best {
                        continue;
                    }
                    let s = sub(sub(p, t.a), mul(t.n, dist));
                    let uu = dot(t.u, t.u);
                    let vv = dot(t.v, t.v);
                    let uv = dot(t.u, t.v);
                    let su = dot(s, t.u);
                    let sv = dot(s, t.v);
                    let den = uu * vv - uv * uv;
                    if den < 1e-15 {
                        continue;
                    }
                    let u = (vv * su - uv * sv) / den;
                    let v = (uu * sv - uv * su) / den;
                    if u >= -0.03 && v >= -0.03 && u + v <= 1.03 {
                        best = dist.abs();
                        hit = Some(Contact {
                            position: sub(p, mul(t.n, dist)),
                            normal: t.n,
                            class: t.class,
                        });
                    }
                }
            }
        }
        hit
    }
    /// Update a limited-lifetime attachment. False means it lost the visible support.
    /// Water only supports floating leaves/petals; rain and snow terminate.
    pub fn advance_contact(
        &self,
        c: &mut Contact,
        v: &mut Vec3,
        kind: ContactKind,
        dt: f32,
    ) -> bool {
        if kind == ContactKind::Snow || (c.class == WATER && kind == ContactKind::Rain) {
            return false;
        }
        if !dt.is_finite() || dt <= 0. {
            return true;
        }
        let dt = dt.min(0.05);
        let n = c.normal;
        let g = if c.class == WATER {
            [0.12, 0.04, 0.]
        } else {
            [0., 0., -9.81]
        };
        let gravity_tangent = sub(g, mul(n, dot(g, n)));
        let friction = if kind == ContactKind::Rain { 4. } else { 2.6 };
        let max_speed = if kind == ContactKind::Rain {
            1.25
        } else if c.class == WATER {
            0.15
        } else {
            0.8
        };
        // Flat ground is stable instead of perpetually jittering.
        if c.class != WATER
            && n[2]
                > if kind == ContactKind::Rain {
                    0.985
                } else {
                    0.94
                }
        {
            *v = [0.; 3];
            return true;
        }
        *v = mul(
            add(sub(*v, mul(n, dot(*v, n))), mul(gravity_tangent, dt * 0.45)),
            (-friction * dt).exp(),
        );
        let speed = length(*v);
        if speed > max_speed {
            *v = mul(*v, max_speed / speed);
        }
        let p = add(c.position, mul(*v, dt));
        if let Some(next) = self.support(p, c) {
            *c = next;
            true
        } else {
            false
        }
    }
}

/// Synthetic second-camera fixture for correctness only; not a production asset.
#[cfg(test)]
pub(crate) fn second_fixture_depth() -> DepthMap {
    let (w, h) = (160u32, 90u32);
    let mut b = Vec::new();
    b.extend_from_slice(MAGIC);
    for v in [w, h, 77, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    // Looking downward from a different world location, yaw=90°, new intrinsics.
    let (near, far) = (0.05f32, 100000f32);
    for v in [
        near, far, 110., 130., 80., 45., 0., -1., 0., 11., 1., 0., 0., -8., 0., 0., 1., 12.,
    ] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    let q = ((10. / near).ln() / (far / near).ln() * 65534.).round() as u16;
    for _ in 0..w * h {
        b.extend_from_slice(&q.to_le_bytes());
    }
    b.extend(std::iter::repeat_n(WATER, (w * h) as usize));
    let crc = crc32fast::hash(&b[24..]);
    b[20..24].copy_from_slice(&crc.to_le_bytes());
    DepthMap::parse(&b, 77).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(class: u8) -> Vec<u8> {
        let (w, h) = (160u32, 90u32);
        let count = (w * h) as usize;
        let mut b = Vec::with_capacity(HEADER + count * 3);
        b.extend_from_slice(MAGIC);
        for v in [w, h, 42, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let (near, far) = (0.05f32, 100000f32);
        for v in [
            near, far, 120., 120., 80., 45., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 10.,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let code = ((10. / near).ln() / (far / near).ln() * 65534.).round() as u16;
        for _ in 0..count {
            b.extend_from_slice(&code.to_le_bytes());
        }
        b.extend(std::iter::repeat_n(class, count));
        let crc = crc32fast::hash(&b[24..]);
        b[20..24].copy_from_slice(&crc.to_le_bytes());
        b
    }
    #[test]
    fn parse_rejects_wrong_scene_corrupt_size_calibration() {
        let b = fixture(GROUND);
        assert!(DepthMap::parse(&b, 42).is_ok());
        assert!(DepthMap::parse(&b, 43).is_err());
        assert!(DepthMap::parse(&b[..b.len() - 1], 42).is_err());
        let mut q = b.clone();
        q[32] ^= 1;
        assert!(DepthMap::parse(&q, 42).is_err());
        let mut q = b;
        q[24..28].copy_from_slice(&f32::NAN.to_le_bytes());
        let crc = crc32fast::hash(&q[24..]);
        q[20..24].copy_from_slice(&crc.to_le_bytes());
        assert!(DepthMap::parse(&q, 42).is_err());
    }
    #[test]
    fn project_roundtrip_crop_and_real_sweep() {
        let d = DepthMap::parse(&fixture(GROUND), 42).unwrap();
        for size in [[1920., 1080.], [3440., 1440.], [390., 844.]] {
            let at = [size[0] * 0.77, size[1] * 0.32];
            let uv = DepthMap::screen_to_uv(at, size);
            let sc = DepthMap::uv_to_screen(uv, size);
            assert!((sc[0] - at[0]).abs() < 0.001 && (sc[1] - at[1]).abs() < 0.001);
            let p = d.unproject(uv, 8.);
            let q = d.project(p).unwrap();
            assert!((uv[0] - q[0]).abs() < 1e-6 && (uv[1] - q[1]).abs() < 1e-6);
        }
        // Windows Fill: 16:9 has no crop; 21:9 crops 1/3 top and 2/3 bottom; portrait centres horizontally.
        assert_eq!(DepthMap::screen_to_uv([0., 0.], [1920., 1080.]), [0., 0.]);
        assert_eq!(
            DepthMap::screen_to_uv([1920., 1080.], [1920., 1080.]),
            [1., 1.]
        );
        let top21 = DepthMap::screen_to_uv([0., 0.], [3440., 1440.]);
        let bot21 = DepthMap::screen_to_uv([3440., 1440.], [3440., 1440.]);
        let excess = 1. - (1440. / 3440.) * (16. / 9.);
        assert!((top21[0] - 0.).abs() < 1e-6 && (bot21[0] - 1.).abs() < 1e-6);
        assert!((top21[1] - excess / 3.).abs() < 1e-6);
        assert!(((1. - bot21[1]) - excess * 2. / 3.).abs() < 1e-6);
        let c = d.swept([0., 0., 1.], [0., 0., -1.]).unwrap();
        assert!(c.position[2].abs() < 0.003);
        assert_eq!(c.class, GROUND);
        assert!(c.normal[2] > 0.999);
        assert!(d.swept([0., 0., -1.], [0., 0., 1.]).is_none());
        assert!(d.swept([0., 0., -2.], [0., 0., -1.]).is_none());
        let mut c = c;
        let mut v = [1., 1., 1.];
        assert!(d.advance_contact(&mut c, &mut v, ContactKind::Leaf, 0.016));
        assert_eq!(v, [0., 0., 0.]);
    }
    #[test]
    fn second_camera_depth_projection_and_surface() {
        let d = second_fixture_depth();
        assert!((d.particle_scale() - 10. / 12.).abs() < 0.001);
        let mut distant = fixture(GROUND);
        let q = ((120f32 / 0.05).ln() / (100000f32 / 0.05).ln() * 65534.).round() as u16;
        let n = (160 * 90) as usize;
        for v in distant[96..96 + n * 2].chunks_exact_mut(2) {
            v.copy_from_slice(&q.to_le_bytes());
        }
        let crc = crc32fast::hash(&distant[24..]);
        distant[20..24].copy_from_slice(&crc.to_le_bytes());
        let distant = DepthMap::parse(&distant, 42).unwrap();
        assert!((distant.particle_scale() - 10.).abs() < 0.002);
        let first = DepthMap::parse(&fixture(GROUND), 42).unwrap();
        assert!(!d.same_calibration(&first));
        assert_ne!(d.identity(), first.identity());
        for uv in [[0.23, 0.71], [0.5, 0.5], [0.83, 0.32]] {
            let p = d.unproject(uv, 10.);
            let q = d.project(p).unwrap();
            assert!((q[0] - uv[0]).abs() < 1e-6 && (q[1] - uv[1]).abs() < 1e-6);
        }
        let c = d.swept([11., -8., 3.], [11., -8., 1.]).unwrap();
        assert_eq!(c.class, WATER);
        assert!((c.position[2] - 2.).abs() < 0.003);
        assert!(d.swept([11., -8., 1.], [11., -8., 3.]).is_none());
        let mut c = c;
        let mut v = [0.; 3];
        assert!(!d.advance_contact(&mut c, &mut v, ContactKind::Rain, 0.016));
        assert!(d.advance_contact(&mut c, &mut v, ContactKind::Leaf, 0.016));
    }
    #[test]
    fn water_and_unknown_rules() {
        let d = DepthMap::parse(&fixture(WATER), 42).unwrap();
        let mut c = d.swept([0., 0., 1.], [0., 0., -1.]).unwrap();
        let mut v = [0.; 3];
        assert!(!d.advance_contact(&mut c, &mut v, ContactKind::Rain, 0.016));
        assert!(!d.advance_contact(&mut c, &mut v, ContactKind::Snow, 0.016));
        assert!(d.advance_contact(&mut c, &mut v, ContactKind::Petal, 0.016));
        assert!(v[0] > 0.);
        let d = DepthMap::parse(&fixture(VEGETATION), 42).unwrap();
        assert!(d.swept([0., 0., 1.], [0., 0., -1.]).is_none());
    }
    #[test]
    fn sparse_visible_land_habitat_not_hidden_floor() {
        let mut b = fixture(VEGETATION);
        let (w, h) = (160usize, 90usize);
        // The original grid (4x3) looks at (2 mod 4, 1 mod 3).
        // Place only exact known ground away from those grid centres.
        for y in (h / 2..h).step_by(9) {
            for x in (0..w).step_by(16) {
                b[96 + 2 * w * h + y * w + x] = GROUND;
            }
        }
        let crc = crc32fast::hash(&b[24..]);
        b[20..24].copy_from_slice(&crc.to_le_bytes());
        let m = DepthMap::parse(&b, 42).unwrap();
        assert!(
            !m.ambient_habitat().is_empty(),
            "real sparse land must not vanish"
        );
        for p in m.ambient_habitat() {
            let uv = m.project(p).unwrap();
            let x = (uv[0] * w as f32).floor() as usize;
            let y = (uv[1] * h as f32).floor() as usize;
            assert!(matches!(m.semantic[y * w + x], GROUND | VEGETATION));
        }
        let no_ground = DepthMap::parse(&fixture(VEGETATION), 42).unwrap();
        assert!(
            no_ground.ambient_habitat().is_empty(),
            "trees alone must never imply unseen ground"
        );
    }
    #[test]
    fn actual_lighthouse_depth_targeted_contacts() {
        let d = crate::real_lighthouse_depth();
        assert_eq!((d.width, d.height), (960, 540));
        assert_eq!(d.codes.iter().filter(|&&q| q < 65535).count(), 262933);
        let mut tests = Vec::new();
        for class in [GROUND, BUILDING, WATER, ROCK] {
            let mut count = 0;
            for y in (0..d.height as usize - 1).step_by(7) {
                for x in (0..d.width as usize - 1).step_by(7) {
                    let Some(t) = d.triangle(x, y, false) else {
                        continue;
                    };
                    if t.class != class || t.n[2] < 0.35 {
                        continue;
                    }
                    let p = add(t.a, mul(add(t.u, t.v), 1. / 3.));
                    let a = add(p, [0., 0., 0.06]);
                    let b = sub(p, [0., 0., 0.06]);
                    // A deliberately targeted trajectory intersects the real visible triangle.
                    let Some(c) = d.swept(a, b) else {
                        panic!("missed true target {x},{y} class{class}");
                    };
                    if c.class != class || length(sub(c.position, p)) > 0.005 {
                        continue;
                    }
                    tests.push((a, b, c));
                    count += 1;
                    if count == 8 {
                        break;
                    }
                }
                if count == 8 {
                    break;
                }
            }
            assert_eq!(count, 8, "class {class}");
        }
        assert_eq!(tests.len(), 32);
        let mut durations = Vec::with_capacity(300);
        for _ in 0..300 {
            let start = std::time::Instant::now();
            for &(a, b, _) in &tests {
                std::hint::black_box(d.swept(a, b).unwrap());
            }
            durations.push(start.elapsed().as_secs_f64() * 1000.);
        }
        durations.sort_by(f64::total_cmp);
        eprintln!(
            "32 real targeted sweeps p50={:.4} p95={:.4} p99={:.4} ms; optimized module only, no D3D",
            durations[150], durations[285], durations[297]
        );
    }

    #[test]
    fn weather_mask_filters_scale_habitat_and_contacts() {
        // Left half: close indoor ground/building at z=1.5m; right half: outdoor ground at z=24m.
        let mut raw = fixture(GROUND);
        let (w, h) = (160usize, 90usize);
        let encode =
            |z: f32| -> u16 { ((z / 0.05).ln() / (100000f32 / 0.05).ln() * 65534.).round() as u16 };
        let q_indoor = encode(1.5);
        let q_outdoor = encode(24.0);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let q = if x < w / 2 { q_indoor } else { q_outdoor };
                raw[96 + i * 2..96 + i * 2 + 2].copy_from_slice(&q.to_le_bytes());
            }
        }
        let crc = crc32fast::hash(&raw[24..]);
        raw[20..24].copy_from_slice(&crc.to_le_bytes());
        let mut d = DepthMap::parse(&raw, 42).unwrap();
        let unmasked_scale = d.particle_scale();
        // Mask out left half (indoor = 0), keep right half (outdoor = 255).
        let mut mask = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in w / 2..w {
                let o = (y * w + x) * 4;
                mask[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        d.apply_weather_mask(w as u32, h as u32, &mask, 4);
        assert!(
            d.particle_scale() > unmasked_scale && (d.particle_scale() - 2.0).abs() < 0.02,
            "expected outdoor scale ~2.0, got {} (unmasked {})",
            d.particle_scale(),
            unmasked_scale
        );
        let habitat = d.ambient_habitat();
        assert!(!habitat.is_empty());
        for p in &habitat {
            let [u, _, _] = d.project(*p).unwrap();
            assert!(
                u >= 0.5,
                "firefly habitat leaked into sheltered indoor half: u={u}"
            );
        }
        // Indoor contact must be ignored; outdoor contact must still hit.
        let indoor_pt = d.unproject([0.25, 0.5], 1.5);
        assert!(
            d.swept(
                [indoor_pt[0], indoor_pt[1], indoor_pt[2] + 0.5],
                [indoor_pt[0], indoor_pt[1], indoor_pt[2] - 0.5]
            )
            .is_none()
        );
        let outdoor_pt = d.unproject([0.75, 0.5], 24.0);
        assert!(
            d.swept(
                [outdoor_pt[0], outdoor_pt[1], outdoor_pt[2] + 1.0],
                [outdoor_pt[0], outdoor_pt[1], outdoor_pt[2] - 1.0]
            )
            .is_some()
        );
    }
}
