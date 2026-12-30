use crate::pack;
use crate::{freeze::Policy, weather::City};
use std::{cell::RefCell, ffi::c_void, rc::Rc, sync::Arc};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Result,
};

// Lightweight scene identity travels with the immutable, selected texture set.
// It remains available while textures are parked, and is prepared on the CPU worker.
#[derive(Clone, Default)]
pub struct SceneMeta {
    pub source_key: (usize, u32),
    pub scene_id: String,
    pub location: Option<City>,
    pub freeze_policy: Option<Policy>,
    pub frozen_water: bool,
}
impl SceneMeta {
    pub fn new(data: &[u8], manifest: &pack::Manifest, frozen_water: bool) -> Self {
        let crc = u32::from_le_bytes(data[..4].try_into().unwrap());
        Self {
            // Preserve all old source keys; the same outer revision has a distinct ice key.
            source_key: (data.len(), crc ^ if frozen_water { 0xa4e6_7b31 } else { 0 }),
            scene_id: manifest.id.clone(),
            location: manifest
                .location
                .clone()
                .or_else(|| pack::default_location(&manifest.id)),
            freeze_policy: manifest.freeze_policy(),
            frozen_water,
        }
    }
}

struct LayerPool {
    id: usize,
    views: [Option<ID3D11ShaderResourceView>; pack::PARTS],
    depths: [Option<Arc<crate::depth::DepthMap>>; 4],
    depth_views: [Option<ID3D11ShaderResourceView>; 4],
    last_used: [u64; pack::PARTS],
    depth_last_used: [u64; 4],
    backing: Option<Arc<pack::SceneBacking>>,
    available_layers: u32,
    available_depths: u8,
    scene_scale: f32,
    scene_far_start: f32,
    tick: u64,
    resident: bool,
    pending_layers: u32,
    pending_depths: u8,
}

impl Default for LayerPool {
    fn default() -> Self {
        Self {
            id: 0,
            views: std::array::from_fn(|_| None),
            depths: std::array::from_fn(|_| None),
            depth_views: std::array::from_fn(|_| None),
            last_used: [0; pack::PARTS],
            depth_last_used: [0; 4],
            backing: None,
            available_layers: 0,
            available_depths: 0,
            scene_scale: 1.,
            scene_far_start: 30.,
            tick: 0,
            resident: false,
            pending_layers: 0,
            pending_depths: 0,
        }
    }
}

#[derive(Clone)]
pub struct Layers {
    legacy: bool,
    rich_snow: bool,
    pub single_image: bool,
    image_aspect: f32,
    pool: Rc<RefCell<LayerPool>>,
    exposure: f32,
    pub name: String,
    pub source_key: (usize, u32),
    pub scene_id: String,
    pub location: Option<City>,
    pub freeze_policy: Option<Policy>,
    pub supports_frozen: bool,
    pub frozen_water: bool,
    pub depth: Option<Arc<crate::depth::DepthMap>>,
    multi_depth: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            legacy: false,
            rich_snow: false,
            single_image: false,
            image_aspect: 16. / 9.,
            pool: Rc::new(RefCell::new(LayerPool::default())),
            exposure: 0.,
            name: String::new(),
            source_key: (0, 0),
            scene_id: String::new(),
            location: None,
            freeze_policy: None,
            supports_frozen: false,
            frozen_water: false,
            depth: None,
            multi_depth: false,
        }
    }
}

impl Layers {
    pub fn meta(&self) -> SceneMeta {
        SceneMeta {
            source_key: self.source_key,
            scene_id: self.scene_id.clone(),
            location: self.location.clone(),
            freeze_policy: self.freeze_policy,
            frozen_water: self.frozen_water,
        }
    }
    // Rebuilt/parked screens retain only identity, never old device resources.
    pub fn set_meta(&mut self, meta: &SceneMeta) {
        self.source_key = meta.source_key;
        self.scene_id.clone_from(&meta.scene_id);
        self.location.clone_from(&meta.location);
        self.freeze_policy = meta.freeze_policy;
        self.supports_frozen = meta.freeze_policy.is_some();
        self.frozen_water = meta.frozen_water;
    }
    pub fn pool_id(&self) -> usize {
        self.pool.borrow().id
    }
    pub fn resident(&self) -> bool {
        self.pool.borrow().resident
    }
    pub fn backing(&self) -> Option<Arc<pack::SceneBacking>> {
        self.pool.borrow().backing.clone()
    }
    pub fn rebind_backing_file(&self, path: &std::path::Path) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        let mut pool = self.pool.borrow_mut();
        if let Some(old) = &pool.backing
            && matches!(old.data, pack::BackingData::Owned(_))
        {
            let mut updated = (**old).clone();
            updated.data = pack::BackingData::File {
                path: path.to_path_buf(),
                len: meta.len(),
                modified: meta.modified().ok(),
            };
            pool.backing = Some(Arc::new(updated));
        }
    }
    #[cfg(test)]
    pub fn resident_layers_mask(&self) -> u32 {
        let pool = self.pool.borrow();
        let mut mask = 0u32;
        for (i, view) in pool.views.iter().enumerate() {
            if view.is_some() {
                mask |= 1u32 << i;
            }
        }
        mask
    }
    pub fn available_layers(&self) -> u32 {
        self.pool.borrow().available_layers
    }
    fn pending_masks(&self) -> (u32, u8) {
        let pool = self.pool.borrow();
        (pool.pending_layers, pool.pending_depths)
    }
    fn mark_pending(&self, layers: u32, depths: u8) {
        let mut pool = self.pool.borrow_mut();
        pool.pending_layers |= layers;
        pool.pending_depths |= depths;
    }
    pub fn finish_pending(&self, part: &crate::scene_loader::StreamPart) {
        use crate::scene_loader::StreamPart;
        let mut pool = self.pool.borrow_mut();
        match part {
            StreamPart::Layer { index, .. } => pool.pending_layers &= !(1 << index),
            StreamPart::Depth { anchor, .. } => pool.pending_depths &= !(1 << anchor),
        }
    }
    pub fn depth_at(&self, index: usize) -> Option<Arc<crate::depth::DepthMap>> {
        self.pool.borrow().depths.get(index).and_then(Clone::clone)
    }
    pub fn depth_view_at(&self, index: usize) -> Option<ID3D11ShaderResourceView> {
        self.pool
            .borrow()
            .depth_views
            .get(index)
            .and_then(Clone::clone)
    }
    fn any_depth(&self) -> bool {
        let pool = self.pool.borrow();
        pool.available_depths != 0 || pool.depths.iter().any(Option::is_some)
    }
}

pub const ALL_LAYERS_MASK: u32 = ((1u32 << pack::PARTS) - 1) & !(1u32 << pack::ATLAS);
pub const ALL_DEPTHS_MASK: u8 = 0b1111;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Exact layer masks sampled by scene.hlsl for the given frame parameters.
/// Returns `(color_layers_mask, mask_layers_mask)` intersected with `available_layers`.
pub fn required_layers_for_params(
    params: &[f32; 32],
    rich_snow: bool,
    legacy: bool,
    frozen_water: bool,
    available_layers: u32,
    has_depth: bool,
) -> (u32, u32) {
    let mut season = [params[4], params[5], params[6], params[7]];
    if frozen_water {
        season = [0., 0., 0., 1.];
    }
    let covered = params[0];
    let night = params[8];
    let mist_alpha = params[9];
    let damp = params[10];
    let pack_amt = params[11].clamp(0., 1.);
    let kind = params[12];
    let glow = params[17];
    let rainbow = params[23];
    let gold = params[24];
    let noon = params[25];
    let cover = params[28];
    let fog = params[29];

    let mut color = 0u32;
    let mut masks = 0u32;

    let add_base_season = |m: &mut u32, season: [f32; 4], full_mix: bool| {
        if full_mix {
            *m |= 1 << 0;
            if season[3] != 0. {
                *m |= 1 << 3;
            }
            if season[1] != 0. {
                *m |= 1 << 1;
            }
            if season[2] != 0. {
                *m |= 1 << 2;
            }
            return;
        }
        if season[2] >= 0.999 {
            *m |= 1 << 2;
            return;
        }
        if season[1] >= 0.999 && season[2] == 0. {
            *m |= 1 << 1;
            return;
        }
        *m |= 1 << 0;
        if season[3] != 0. {
            *m |= 1 << 3;
        }
        if season[1] != 0. {
            *m |= 1 << 1;
        }
        if season[2] != 0. {
            *m |= 1 << 2;
        }
    };

    if rich_snow {
        let cloud = covered
            .max(smoothstep(0.10, 0.50, mist_alpha))
            .clamp(0., 1.);
        let add_weather = |m: &mut u32, sunny: usize, cloudy: usize, evening: usize| {
            if night >= 0.999 {
                *m |= 1 << evening;
            } else {
                if cloud >= 0.999 {
                    *m |= 1 << cloudy;
                } else {
                    *m |= 1 << sunny;
                    if cloud > 0.001 {
                        *m |= 1 << cloudy;
                    }
                }
                if night > 0.001 {
                    *m |= 1 << evening;
                }
            }
        };
        let add_stage = |m: &mut u32, stage: u8| match stage {
            1 => add_weather(m, 10, 14, 16),
            2 => add_weather(m, 11, 15, 17),
            _ => add_weather(m, 4, 12, 13),
        };
        if pack_amt >= 1. {
            add_stage(&mut color, 3);
        } else if pack_amt == 0.5 {
            add_stage(&mut color, 2);
        } else if pack_amt == 0.25 {
            add_stage(&mut color, 1);
        } else if pack_amt > 0.5 {
            add_stage(&mut color, 2);
            add_stage(&mut color, 3);
        } else if pack_amt > 0.25 {
            add_stage(&mut color, 1);
            add_stage(&mut color, 2);
        } else {
            let ww = (season[3] * (1. - season[1]) * (1. - season[2])).clamp(0., 1.);
            if ww >= 0.999 {
                color |= 1 << 3;
            } else {
                add_base_season(&mut color, season, false);
            }
            if cloud > 0.001 {
                if ww >= 0.999 {
                    color |= 1 << 19;
                } else {
                    color |= 1 << 18;
                    if ww > 0.001 {
                        color |= 1 << 19;
                    }
                }
            }
            if kind == 4. && ww < 0.999 {
                color |= 1 << 5;
            }
            if night > 0.001 {
                if ww >= 0.999 {
                    color |= 1 << 20;
                } else {
                    color |= 1 << 6;
                    if ww > 0.001 {
                        color |= 1 << 20;
                    }
                }
            }
            if pack_amt > 0. {
                add_stage(&mut color, 1);
            }
        }
    } else {
        let full_mix = params[5..=9].iter().all(|&w| w != 0.);
        if full_mix {
            color |= 0b0111_1111;
        } else {
            add_base_season(&mut color, season, false);
            if mist_alpha != 0. {
                color |= 1 << 5;
            }
            if night != 0. {
                color |= 1 << 6;
            }
        }
        if pack_amt > 0. {
            color |= 1 << 4;
            masks |= (1 << pack::FIELD) | (1 << pack::SKY);
        }
    }

    let cloud_amt = fog
        .max(0.30 * damp * damp)
        .max(smoothstep(0., 1., cover) * (0.56 + 0.34 * damp))
        .clamp(0., 1.);
    let direct = (1. - covered) * (1. - smoothstep(0., 1., cloud_amt));
    let sun_factor = direct * (1. - night) * (0.64 + 0.36 * noon);
    let twilight = (glow + gold * 0.38) * direct;
    let need_sky = cover > 0.01
        || (night > 0.01 && (kind <= 2. || params[20] > 0.))
        || twilight + params[16] * (1. - covered) > 0.001
        || fog > 0.025
        || kind == 8.
        || (rainbow > 0.08 && sun_factor > 0.01)
        || has_depth;
    if need_sky {
        if available_layers & (1 << pack::SKY) != 0 {
            masks |= 1 << pack::SKY;
            if pack_amt > 0. && available_layers & (1 << pack::SNOW_SKY) != 0 {
                masks |= 1 << pack::SNOW_SKY;
            }
        } else if legacy {
            masks |= 1 << pack::FIELD;
        }
    }

    (color & available_layers, masks & available_layers)
}

#[test]
fn humidity_alone_does_not_require_a_fog_mask() {
    let mut p = [0.; 32];
    p[4] = 1.;
    p[10] = 1.;
    let mask = |p: &[f32; 32]| required_layers_for_params(p, true, false, false, u32::MAX, false).1;
    assert_eq!(mask(&p) & (1 << pack::SKY), 0);
    p[29] = 0.5;
    assert_ne!(mask(&p) & (1 << pack::SKY), 0);
}

pub fn required_depths_for_params(
    params: &[f32; 32],
    multi_depth: bool,
    available_depths: u8,
) -> u8 {
    let Some((a, b, mix)) = pack::depth_anchor_mix(params[11], multi_depth) else {
        return 0;
    };
    let mut mask = 0u8;
    if available_depths & (1 << a) != 0 {
        mask |= 1 << a;
    }
    if a != b && mix > 0. && available_depths & (1 << b) != 0 {
        mask |= 1 << b;
    }
    mask
}

pub fn needs_atlas(params: &[f32; 32], has_glass_drops: bool) -> bool {
    let k = params[12] as u8;
    (5..=8).contains(&k) || k == 13 || params[15] > 0. || has_glass_drops
}

/// Compute the minimal initial `(layers_mask, depths_mask)` for a scene configuration
/// so startup, wake, and scene-switch only decode/upload the active subset.
pub fn initial_masks_for_scene(
    scene: &crate::model::Scene,
    cfg: &crate::model::Config,
    meta: &SceneMeta,
    format: u32,
    available_layers: u32,
    available_depths: u8,
) -> (u32, u8) {
    if format == pack::CUSTOM_SINGLE_FORMAT {
        return (available_layers & 1, 0);
    }
    let mut sim = crate::model::Simulation::default();
    sim.tick_for(scene, cfg, meta.location.as_ref(), 0.);
    let (color, masks) = required_layers_for_params(
        &sim.params,
        (3..=6).contains(&format),
        format == 1,
        meta.frozen_water,
        available_layers,
        available_depths != 0,
    );
    let mut depths =
        required_depths_for_params(&sim.params, (5..=6).contains(&format), available_depths);
    // Keep clear anchor 0 when available so scene calibration and clear depth tests are ready.
    if available_depths & 1 != 0 {
        depths |= 1;
    }
    (color | masks, depths)
}

// CPU-only layer transforms. D3D11 device is intentionally SINGLETHREADED;
// decoding/depth processing may run off-thread, but every upload stays here.
pub fn prepare_pixels(i: usize, format: u32, w: u32, h: u32, p: &mut Vec<u8>) {
    if i == pack::FIELD && format == 1 {
        for x in 0..w as usize {
            let mut depth = 0;
            for px in p.chunks_exact_mut(w as usize * 4) {
                px[x * 4 + 3] = 0;
                if px[x * 4] != 0 || depth > 0 {
                    px[x * 4 + 3] = (depth * 255 / h) as u8;
                    depth += 1;
                }
            }
        }
    }
    if i == pack::SKY || i == pack::SNOW_SKY {
        let n = p.len() / 4;
        for j in 0..n {
            p[j] = p[j * 4];
        }
        p.truncate(n);
    }
}
pub type DepthMaps = [Option<Arc<crate::depth::DepthMap>>; 4];
pub fn prepare_depth_masked(data: &[u8], m: &pack::Manifest, mask: u8) -> DepthMaps {
    let mut maps: [Option<crate::depth::DepthMap>; 4] = [None, None, None, None];
    for (i, entry) in pack::depth_attachments(data, m).into_iter().enumerate() {
        if mask & (1u8 << i) == 0 {
            continue;
        }
        maps[i] = entry.and_then(|(blob, crc)| crate::depth::DepthMap::parse(blob, crc).ok());
    }
    let first = maps.iter().position(Option::is_some);
    let mut out: DepthMaps = [None, None, None, None];
    if let Some(ref_idx) = first {
        let reference = Arc::new(maps[ref_idx].take().unwrap());
        out[ref_idx] = Some(reference.clone());
        for i in 0..4 {
            if let Some(mut map) = maps[i].take() {
                if map.same_calibration(&reference) {
                    map.share_lut(&reference);
                    out[i] = Some(Arc::new(map));
                }
            }
        }
    }
    out
}
pub struct SceneUpload {
    format: u32,
    exposure: f32,
    name: String,
    pub source_key: (usize, u32),
    meta: SceneMeta,
    backing: Option<Arc<pack::SceneBacking>>,
    views: [Option<ID3D11ShaderResourceView>; pack::PARTS],
    image_aspect: f32,
}
impl SceneUpload {
    pub fn new(format: u32, exposure: f32, name: String) -> Self {
        Self {
            format,
            exposure,
            name,
            source_key: (0, 0),
            meta: SceneMeta::default(),
            backing: None,
            views: std::array::from_fn(|_| None),
            image_aspect: 16. / 9.,
        }
    }
    pub fn bind_meta(&mut self, meta: &SceneMeta) {
        self.source_key = meta.source_key;
        self.meta = meta.clone();
    }
    pub fn bind_backing(&mut self, backing: Arc<pack::SceneBacking>) {
        self.backing = Some(backing);
    }
    pub unsafe fn layer(
        &mut self,
        r: &Renderer,
        i: usize,
        w: u32,
        h: u32,
        p: &[u8],
    ) -> std::result::Result<(), String> {
        if self.format >= 3 && i == pack::FIELD {
            return Ok(());
        }
        if i == 0 && w > 0 && h > 0 {
            self.image_aspect = w as f32 / h as f32;
        }
        self.views[i] = r
            .upload_layer_texture(self.format, i, w, h, p)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub unsafe fn finish(
        self,
        r: &Renderer,
        mut maps: DepthMaps,
    ) -> std::result::Result<Layers, String> {
        let mut depth_views: [Option<ID3D11ShaderResourceView>; 4] = [None, None, None, None];
        for i in 0..4 {
            if let Some(map) = maps[i].as_deref() {
                depth_views[i] = r.upload_depth_texture(map).ok().flatten();
                if depth_views[i].is_none() {
                    maps[i] = None;
                }
            }
        }
        // A declared frozen capability is never allowed to silently lose true depth
        // during upload and then expose mutually inconsistent ice/particle surfaces.
        if self.meta.freeze_policy.is_some()
            && self
                .backing
                .as_ref()
                .map_or(maps.iter().any(Option::is_none), |b| {
                    b.available_depths() != ALL_DEPTHS_MASK || maps.iter().all(Option::is_none)
                })
        {
            return Err("冻结场景所需的真实深度上传失败".into());
        }
        let available_layers = self.backing.as_ref().map_or_else(
            || {
                let mut m = 0u32;
                for (i, v) in self.views.iter().enumerate() {
                    if v.is_some() {
                        m |= 1u32 << i;
                    }
                }
                m
            },
            |b| b.available_layers(),
        );
        let available_depths = self.backing.as_ref().map_or_else(
            || {
                let mut m = 0u8;
                for (i, d) in maps.iter().enumerate() {
                    if d.is_some() {
                        m |= 1u8 << i;
                    }
                }
                m
            },
            |b| b.available_depths(),
        );
        let first_depth = maps.iter().flatten().next();
        let scene_scale = first_depth.map_or(1., |m| m.particle_scale());
        let scene_far_start = first_depth.map_or(30., |m| m.weather_far_start());
        let clear_depth = maps[0].clone();
        // A delayed decode can outlive its pool and a new allocation may reuse its address.
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT_POOL: AtomicUsize = AtomicUsize::new(1);
        let pool = Rc::new(RefCell::new(LayerPool {
            id: NEXT_POOL.fetch_add(1, Ordering::Relaxed),
            views: self.views,
            depths: maps,
            depth_views,
            last_used: [0; pack::PARTS],
            depth_last_used: [0; 4],
            backing: self.backing,
            available_layers,
            available_depths,
            scene_scale,
            scene_far_start,
            tick: 0,
            resident: true,
            pending_layers: 0,
            pending_depths: 0,
        }));
        Ok(Layers {
            depth: clear_depth,
            multi_depth: (5..=6).contains(&self.format),
            scene_id: self.meta.scene_id,
            location: self.meta.location,
            freeze_policy: self.meta.freeze_policy,
            supports_frozen: self.meta.freeze_policy.is_some(),
            frozen_water: self.meta.frozen_water,
            pool,
            legacy: self.format == 1,
            rich_snow: (3..=6).contains(&self.format),
            single_image: self.format == pack::CUSTOM_SINGLE_FORMAT,
            image_aspect: self.image_aspect,
            exposure: self.exposure,
            name: self.name,
            source_key: self.source_key,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct BgKey([u32; 22]);

struct BgCache {
    key: BgKey,
    size: [u32; 2],
    valid: bool,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

struct Pipeline {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    chain: IDXGISwapChain,
    constants: ID3D11Buffer,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sprite_vs: ID3D11VertexShader,
    sprite_ps: ID3D11PixelShader,
    full_mix_ps: ID3D11PixelShader,
    full_mix_sprite_ps: ID3D11PixelShader,
    bg_ps: ID3D11PixelShader,
    ps_cached: ID3D11PixelShader,
    sprite_ps_cached: ID3D11PixelShader,
    bc7_cs: ID3D11ComputeShader,
    bc4_cs: ID3D11ComputeShader,
    compress_cb: ID3D11Buffer,
    atlas: Rc<RefCell<Option<ID3D11ShaderResourceView>>>,
    lunar: Option<ID3D11ShaderResourceView>,
    blend: ID3D11BlendState,
    buffer: ID3D11Buffer,
    depth_buffer: ID3D11Buffer,
    target: Option<ID3D11RenderTargetView>,
    overlay: Option<(ID3D11PixelShader, ID3D11ShaderResourceView)>,
    bg_cache: Option<BgCache>,
    bg_key: BgKey,
    bg_stable_frames: u32,
}
pub struct Renderer {
    pipeline: Option<Pipeline>,
    still: Option<crate::desktop::Still>,
    #[cfg(test)]
    pub depth_enabled: bool,
    weather: crate::particles::Weather,
    last_flash: f32,
    pub layers: Layers,
    pub viewport: [f32; 2],
    pub size: [f32; 2],
    custom_tint: bool,
    custom_sky: bool,
    #[cfg(test)]
    pub qa_spatial_override: Option<bool>,
    #[cfg(test)]
    qa_perceptual_override: Option<u8>,
    #[cfg(test)]
    qa_layer_filter: Option<i8>,
}
fn asleep() -> windows::core::Error {
    windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
}

impl Renderer {
    pub unsafe fn new(hwnd: *mut c_void, width: u32, height: u32) -> Result<Self> {
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: HWND(hwnd),
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_SEQUENTIAL,
            ..Default::default()
        };
        let (mut chain, mut dev, mut ctx) = (None, None, None);
        D3D11CreateDeviceAndSwapChain(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_SINGLETHREADED,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&desc),
            Some(&mut chain),
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?;
        let (device, ctx, chain) = (dev.unwrap(), ctx.unwrap(), chain.unwrap());
        let back: ID3D11Texture2D = chain.GetBuffer(0)?;
        let (mut target, mut vs, mut ps, mut cb, mut sampler) = (None, None, None, None, None);
        device.CreateRenderTargetView(&back, None, Some(&mut target))?;
        device.CreateVertexShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/vs")),
            None,
            Some(&mut vs),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/ps")),
            None,
            Some(&mut ps),
        )?;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: 224,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
            None,
            Some(&mut cb),
        )?;
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxAnisotropy: 1,
                MaxLOD: f32::MAX,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(vs.as_ref(), None);
        ctx.PSSetShader(ps.as_ref(), None);
        ctx.PSSetSamplers(0, Some(&[sampler]));
        ctx.PSSetConstantBuffers(0, Some(std::slice::from_ref(&cb)));
        let (mut sprite_vs, mut sprite_ps, mut blend, mut buffer) = (None, None, None, None);
        device.CreateVertexShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/spriteVS")),
            None,
            Some(&mut sprite_vs),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/spritePS")),
            None,
            Some(&mut sprite_ps),
        )?;
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ZERO,
            DestBlendAlpha: D3D11_BLEND_ONE,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        device.CreateBlendState(&desc, Some(&mut blend))?;
        let mut full_mix_ps = None;
        let mut full_mix_sprite_ps = None;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/ps-full-mix")),
            None,
            Some(&mut full_mix_ps),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/spritePS-full-mix")),
            None,
            Some(&mut full_mix_sprite_ps),
        )?;
        let mut bg_ps = None;
        let mut ps_cached = None;
        let mut sprite_ps_cached = None;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/bgPS")),
            None,
            Some(&mut bg_ps),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/ps-cached")),
            None,
            Some(&mut ps_cached),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/spritePS-cached")),
            None,
            Some(&mut sprite_ps_cached),
        )?;
        let mut bc7_cs = None;
        let mut bc4_cs = None;
        device.CreateComputeShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/bc7CS")),
            None,
            Some(&mut bc7_cs),
        )?;
        device.CreateComputeShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/bc4CS")),
            None,
            Some(&mut bc4_cs),
        )?;
        let mut compress_cb = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: 16,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
            None,
            Some(&mut compress_cb),
        )?;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: 65536,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
            None,
            Some(&mut buffer),
        )?;
        let mut depth_buffer = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: 8192,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
            None,
            Some(&mut depth_buffer),
        )?;
        ctx.VSSetConstantBuffers(0, Some(&[cb.clone(), buffer.clone(), depth_buffer.clone()]));
        Ok(Self {
            pipeline: Some(Pipeline {
                target,
                overlay: None,
                vs: vs.unwrap(),
                ps: ps.unwrap(),
                sprite_vs: sprite_vs.unwrap(),
                sprite_ps: sprite_ps.unwrap(),
                full_mix_ps: full_mix_ps.unwrap(),
                full_mix_sprite_ps: full_mix_sprite_ps.unwrap(),
                bg_ps: bg_ps.unwrap(),
                ps_cached: ps_cached.unwrap(),
                sprite_ps_cached: sprite_ps_cached.unwrap(),
                bc7_cs: bc7_cs.unwrap(),
                bc4_cs: bc4_cs.unwrap(),
                compress_cb: compress_cb.unwrap(),
                atlas: Rc::new(RefCell::new(None)),
                lunar: None,
                blend: blend.unwrap(),
                buffer: buffer.unwrap(),
                depth_buffer: depth_buffer.unwrap(),
                bg_cache: None,
                bg_key: BgKey::default(),
                bg_stable_frames: 0,
                device,
                ctx,
                chain,
                constants: cb.unwrap(),
            }),
            still: None,
            layers: Layers::default(),
            viewport: [width as _, height as _],
            custom_tint: true,
            custom_sky: false,
            #[cfg(test)]
            qa_spatial_override: None,
            #[cfg(test)]
            qa_perceptual_override: None,
            #[cfg(test)]
            qa_layer_filter: None,
            weather: Default::default(),
            last_flash: 0.,
            #[cfg(test)]
            depth_enabled: true,
            size: [width as _, height as _],
        })
    }
    pub fn set_taskbar_top(&mut self, top: Option<f32>) {
        self.weather.set_taskbar_top(top);
    }
    pub(crate) fn icons(&mut self) -> &mut crate::icon_snow::Field {
        &mut self.weather.icons
    }
    // Scene contacts are tied to geometry; never carry them to a different scene.
    pub fn reset_weather_for_scene(&mut self) {
        let icons = std::mem::take(&mut self.weather.icons);
        self.weather = Default::default();
        self.weather.icons = icons.reset_flights();
        self.weather.icons.reset_snow();
        self.last_flash = 0.;
        // Bound old SRVs otherwise retain full prior scenes indefinitely when a
        // monitor is frozen. Unbinding changes only pipeline state, not its last
        // presented buffer; every draw binds its own layers again.
        if let Some(gpu) = &mut self.pipeline {
            gpu.bg_cache = None;
            gpu.bg_stable_frames = 0;
            unsafe {
                gpu.ctx.PSSetShaderResources(0, Some(&[const { None }; 27]));
            }
        }
    }
    #[cfg(test)]
    pub fn texture_key(&self) -> usize {
        if self.layers.resident() {
            self.layers.pool_id()
        } else {
            0
        }
    }
    // The settings preview runs on the desktop render thread. Share the device and
    // immutable scene textures, but keep a separate back buffer and particle state.
    pub unsafe fn preview(&self, hwnd: *mut c_void, width: u32, height: u32) -> Result<Self> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let factory: IDXGIFactory = gpu.chain.GetParent()?;
        let mut desc = gpu.chain.GetDesc()?;
        desc.OutputWindow = HWND(hwnd);
        desc.BufferDesc.Width = width;
        desc.BufferDesc.Height = height;
        let mut chain = None;
        factory
            .CreateSwapChain(&gpu.device, &desc, &mut chain)
            .ok()?;
        let chain = chain.unwrap();
        let back: ID3D11Texture2D = chain.GetBuffer(0)?;
        let mut target = None;
        gpu.device
            .CreateRenderTargetView(&back, None, Some(&mut target))?;
        Ok(Self {
            pipeline: Some(Pipeline {
                device: gpu.device.clone(),
                ctx: gpu.ctx.clone(),
                chain,
                target,
                overlay: None,
                constants: gpu.constants.clone(),
                vs: gpu.vs.clone(),
                ps: gpu.ps.clone(),
                sprite_vs: gpu.sprite_vs.clone(),
                sprite_ps: gpu.sprite_ps.clone(),
                full_mix_ps: gpu.full_mix_ps.clone(),
                full_mix_sprite_ps: gpu.full_mix_sprite_ps.clone(),
                bg_ps: gpu.bg_ps.clone(),
                ps_cached: gpu.ps_cached.clone(),
                sprite_ps_cached: gpu.sprite_ps_cached.clone(),
                bc7_cs: gpu.bc7_cs.clone(),
                bc4_cs: gpu.bc4_cs.clone(),
                compress_cb: gpu.compress_cb.clone(),
                atlas: gpu.atlas.clone(),
                lunar: gpu.lunar.clone(),
                blend: gpu.blend.clone(),
                buffer: gpu.buffer.clone(),
                depth_buffer: gpu.depth_buffer.clone(),
                bg_cache: None,
                bg_key: BgKey::default(),
                bg_stable_frames: 0,
            }),
            still: None,
            layers: self.layers.clone(),
            #[cfg(test)]
            depth_enabled: self.depth_enabled,
            weather: Default::default(),
            last_flash: 0.,
            viewport: self.viewport,
            size: [width as _, height as _],
            custom_tint: self.custom_tint,
            custom_sky: self.custom_sky,
            #[cfg(test)]
            qa_spatial_override: self.qa_spatial_override,
            #[cfg(test)]
            qa_perceptual_override: self.qa_perceptual_override,
            #[cfg(test)]
            qa_layer_filter: self.qa_layer_filter,
        })
    }
    pub unsafe fn resize_preview(&mut self, width: u32, height: u32) -> Result<()> {
        let gpu = self.pipeline.as_mut().ok_or_else(asleep)?;
        let size = [width as f32, height as f32];
        if self.size == size && gpu.target.is_some() {
            return Ok(());
        }
        gpu.ctx.OMSetRenderTargets(None, None);
        gpu.target = None;
        gpu.overlay = None;
        gpu.bg_cache = None;
        gpu.bg_stable_frames = 0;
        gpu.chain.ResizeBuffers(
            0,
            width,
            height,
            DXGI_FORMAT_UNKNOWN,
            DXGI_SWAP_CHAIN_FLAG(0),
        )?;
        let back: ID3D11Texture2D = gpu.chain.GetBuffer(0)?;
        gpu.device
            .CreateRenderTargetView(&back, None, Some(&mut gpu.target))?;
        self.size = size;
        Ok(())
    }
    // Configure hardware-antialiased rounded preview corners against the surrounding bezel color.
    pub unsafe fn set_preview_corners(&mut self, bezel_rgb: u32, radius_px: f32) -> Result<()> {
        let gpu = self.pipeline.as_mut().ok_or_else(asleep)?;
        if gpu.overlay.is_none() {
            let mut shader = None;
            gpu.device.CreatePixelShader(
                include_bytes!(concat!(env!("OUT_DIR"), "/previewPS")),
                None,
                Some(&mut shader),
            )?;
            let mut tex = None;
            gpu.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: 1,
                    Height: 1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
                    ..Default::default()
                },
                None,
                Some(&mut tex),
            )?;
            let mut view = None;
            gpu.device
                .CreateShaderResourceView(tex.as_ref().unwrap(), None, Some(&mut view))?;
            gpu.overlay = Some((shader.unwrap(), view.unwrap()));
        }
        let px = [
            ((bezel_rgb >> 16) & 0xFF) as u8,
            ((bezel_rgb >> 8) & 0xFF) as u8,
            (bezel_rgb & 0xFF) as u8,
            radius_px.round().clamp(0.0, 255.0) as u8,
        ];
        let resource = gpu.overlay.as_ref().unwrap().1.GetResource()?;
        gpu.ctx
            .UpdateSubresource(&resource, 0, None, px.as_ptr().cast(), 4, 0);
        Ok(())
    }
    unsafe fn texture(
        &self,
        w: u32,
        h: u32,
        data: &[u8],
        mips: bool,
        sky: bool,
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let mut tex = None;
        let mut view = None;
        let initial = D3D11_SUBRESOURCE_DATA {
            pSysMem: data.as_ptr().cast(),
            SysMemPitch: if sky { w } else { w * 4 },
            SysMemSlicePitch: 0,
        };
        gpu.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: if mips { 0 } else { 1 },
                ArraySize: 1,
                Format: if sky {
                    DXGI_FORMAT_R8_UNORM
                } else {
                    DXGI_FORMAT_R8G8B8A8_UNORM
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: if mips {
                    D3D11_USAGE_DEFAULT
                } else {
                    D3D11_USAGE_IMMUTABLE
                },
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0
                    | if mips { D3D11_BIND_RENDER_TARGET.0 } else { 0 })
                    as _,
                MiscFlags: if mips {
                    D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
                } else {
                    0
                },
                ..Default::default()
            },
            if mips { None } else { Some(&initial) },
            Some(&mut tex),
        )?;
        let tex = tex.unwrap();
        if mips {
            gpu.ctx
                .UpdateSubresource(&tex, 0, None, initial.pSysMem, initial.SysMemPitch, 0);
        }
        gpu.device
            .CreateShaderResourceView(&tex, None, Some(&mut view))?;
        if mips {
            gpu.ctx.GenerateMips(view.as_ref().unwrap());
        }
        Ok(view)
    }

    // Each UAV texel is one 4x4 compressed block. A GPU-side reinterpret
    // copy avoids waiting for the compute shader and reading its result back.
    unsafe fn compress_blocks(
        &self,
        w: u32,
        h: u32,
        data: &[u8],
        sky: bool,
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let (shader, blocks_format, format) = if sky {
            (&gpu.bc4_cs, DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_BC4_UNORM)
        } else {
            (
                &gpu.bc7_cs,
                DXGI_FORMAT_R32G32B32A32_UINT,
                DXGI_FORMAT_BC7_UNORM,
            )
        };
        // The compressor reads the input once. Avoid the driver's extra
        // staging copy for a device-local immutable 4K input texture.
        let mut input = None;
        gpu.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: if sky {
                    DXGI_FORMAT_R8_UNORM
                } else {
                    DXGI_FORMAT_R8G8B8A8_UNORM
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DYNAMIC,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as _,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: data.as_ptr().cast(),
                SysMemPitch: if sky { w } else { w * 4 },
                SysMemSlicePitch: 0,
            }),
            Some(&mut input),
        )?;
        let mut src = None;
        gpu.device
            .CreateShaderResourceView(&input.unwrap(), None, Some(&mut src))?;
        let mut blocks = None;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w / 4,
            Height: h / 4,
            MipLevels: 1,
            ArraySize: 1,
            Format: blocks_format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as _,
            ..Default::default()
        };
        gpu.device.CreateTexture2D(&desc, None, Some(&mut blocks))?;
        let blocks = blocks.unwrap();
        let mut uav = None;
        gpu.device
            .CreateUnorderedAccessView(&blocks, None, Some(&mut uav))?;
        let mut dest = None;
        gpu.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                Format: format,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
                ..desc
            },
            None,
            Some(&mut dest),
        )?;
        let dest = dest.unwrap();
        let params = [w, h, desc.Width, desc.Height];
        gpu.ctx
            .UpdateSubresource(&gpu.compress_cb, 0, None, params.as_ptr().cast(), 0, 0);
        gpu.ctx.CSSetShader(shader, None);
        gpu.ctx
            .CSSetConstantBuffers(0, Some(&[Some(gpu.compress_cb.clone())]));
        gpu.ctx.CSSetShaderResources(0, Some(&[src]));
        gpu.ctx.CSSetUnorderedAccessViews(0, 1, Some(&uav), None);
        gpu.ctx
            .Dispatch(desc.Width.div_ceil(8), desc.Height.div_ceil(8), 1);
        gpu.ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
        gpu.ctx.CSSetShaderResources(0, Some(&[None]));
        gpu.ctx.CSSetShader(None, None);
        gpu.ctx.CopyResource(&dest, &blocks);
        // Start work while the CPU is decoding the next layer instead of
        // retaining several full-sized input textures until the first Present.
        gpu.ctx.Flush();
        let mut view = None;
        gpu.device
            .CreateShaderResourceView(&dest, None, Some(&mut view))?;
        Ok(view)
    }

    pub unsafe fn upload_layer_texture(
        &self,
        format: u32,
        index: usize,
        w: u32,
        h: u32,
        data: &[u8],
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let sky = index == pack::SKY || index == pack::SNOW_SKY;
        if sky {
            // Legacy format < 3 samples sky mip 7 in snowMask(); richSnow only samples mip 0.
            if format >= 3 && w >= 4 && h >= 4 && w % 4 == 0 && h % 4 == 0 {
                if let Ok(view) = self.compress_blocks(w, h, data, true) {
                    return Ok(view);
                }
                return self.texture(w, h, data, false, true);
            }
            return self.texture(w, h, data, format < 3, true);
        }
        if index != pack::FIELD && w >= 4 && h >= 4 && w % 4 == 0 && h % 4 == 0 {
            if let Ok(view) = self.compress_blocks(w, h, data, false) {
                return Ok(view);
            }
        }
        self.texture(w, h, data, false, false)
    }

    pub unsafe fn upload_depth_texture(
        &self,
        map: &crate::depth::DepthMap,
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let mut tex = None;
        let mut view = None;
        gpu.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: map.width,
                Height: map.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R16_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: map.codes.as_ptr().cast(),
                SysMemPitch: map.width * 2,
                SysMemSlicePitch: 0,
            }),
            Some(&mut tex),
        )?;
        gpu.device
            .CreateShaderResourceView(tex.as_ref().unwrap(), None, Some(&mut view))?;
        Ok(view)
    }

    pub unsafe fn trim(&self) {
        use windows::core::Interface;
        if let Some(gpu) = &self.pipeline {
            gpu.ctx.Flush();
            if let Ok(dxgi) = gpu.device.cast::<IDXGIDevice3>() {
                dxgi.Trim();
            }
        }
    }

    // Synchronous startup/legacy maintenance path uses the same transforms and upload
    // as the responsive settings loader; no separate quality or depth policy.
    #[cfg(test)]
    pub unsafe fn prepare_layers(
        &self,
        data: &[u8],
        on_layer: impl FnMut(usize, u32, u32, &[u8]),
    ) -> std::result::Result<Layers, String> {
        self.prepare_layers_variant(data, false, on_layer)
    }
    pub unsafe fn prepare_layers_variant(
        &self,
        data: &[u8],
        frozen: bool,
        on_layer: impl FnMut(usize, u32, u32, &[u8]),
    ) -> std::result::Result<Layers, String> {
        self.prepare_layers_masked(
            data,
            pack::BackingData::Owned(Arc::from(data)),
            frozen,
            ALL_LAYERS_MASK,
            ALL_DEPTHS_MASK,
            on_layer,
        )
    }
    pub unsafe fn prepare_layers_masked(
        &self,
        data: &[u8],
        backing_data: pack::BackingData,
        frozen: bool,
        layer_mask: u32,
        depth_mask: u8,
        mut on_layer: impl FnMut(usize, u32, u32, &[u8]),
    ) -> std::result::Result<Layers, String> {
        let (outer, primary) = pack::parse(data)?;
        let ice = if frozen {
            pack::frozen_package(data, &outer)
        } else {
            None
        };
        let meta = SceneMeta::new(data, &outer, ice.is_some());
        let (selected, m, layers) = if let Some(ice) = ice {
            let (m, layers) = pack::parse(ice)?;
            (ice, m, layers)
        } else {
            (data, outer, primary)
        };
        let backing = Arc::new(pack::SceneBacking::build(
            data,
            selected,
            &m,
            &layers,
            backing_data,
        ));
        let mut building = SceneUpload::new(m.format, m.exposure, m.name.clone());
        building.bind_meta(&meta);
        building.bind_backing(backing);
        for (i, b) in layers.into_iter().enumerate() {
            if b.is_empty() || (m.format >= 3 && i == pack::FIELD) {
                continue;
            }
            if layer_mask & (1u32 << i) == 0 {
                continue;
            }
            let (w, h, mut p) = pack::decode_for_format(m.format, b, i == pack::FIELD)?;
            on_layer(i, w, h, &p);
            prepare_pixels(i, m.format, w, h, &mut p);
            building.layer(self, i, w, h, &p)?;
        }
        let result = building.finish(self, prepare_depth_masked(selected, &m, depth_mask));
        self.trim();
        result
    }
    pub fn scene_resident(&self) -> bool {
        self.layers.resident()
    }
    // Drop immutable scene inputs only. Keep the last submitted image and the
    // complete weather state; never Present while the scene is parked.
    pub unsafe fn park_scene(&mut self) {
        if !self.scene_resident() {
            return;
        }
        if let Some(gpu) = &mut self.pipeline {
            gpu.bg_cache = None;
            gpu.bg_stable_frames = 0;
            gpu.ctx.PSSetShaderResources(0, Some(&[const { None }; 27]));
        }
        // Detach this renderer's Rc<LayerPool> without clobbering any sibling
        // monitor or preview still sharing the pool. When the last holder
        // detaches, all GPU SRVs and CPU DepthMaps drop immediately.
        self.layers.pool = Rc::new(RefCell::new(LayerPool::default()));
        self.layers.depth = None;
        self.trim();
    }
    pub fn has_still(&self) -> bool {
        self.still.is_some()
    }

    pub fn icons_idle(&self) -> bool {
        !self.weather.icons.visible()
    }

    pub fn set_custom_options(&mut self, tint: bool, sky: bool) {
        self.custom_tint = tint;
        self.custom_sky = sky;
    }

    pub fn is_frame_static(&self) -> bool {
        // Only on a settled clear day (checked by StaticState) may the
        // daylight motes and faint humidity wisps hold their current pose.
        self.weather.batch.iter().all(|s| s[5] == -8.)
            && !self.weather.icons.visible()
            && self.last_flash <= 0.004
    }

    pub fn has_glass_drops(&self) -> bool {
        self.weather.batch.iter().any(|s| s[5] >= 0.)
    }

    fn compute_bg_key(&self, params: &[f32; 32]) -> BgKey {
        let mut season = [params[4], params[5], params[6], params[7]];
        if self.layers.frozen_water {
            season = [0., 0., 0., 1.];
        }
        let [w, h] = self.size.map(|n| n as u32);
        let avail = self.layers.available_layers();
        let flags = (self.layers.rich_snow as u32)
            | ((self.layers.legacy as u32) << 1)
            | ((self.layers.frozen_water as u32) << 2)
            | (((avail & (1 << pack::FIELD) != 0) as u32) << 3)
            | (((avail & (1 << pack::SKY) != 0) as u32) << 4)
            | ((self.layers.single_image as u32) << 5)
            | ((self.custom_tint as u32) << 6)
            | ((self.custom_sky as u32) << 7);
        BgKey([
            w,
            h,
            self.layers.source_key.0 as u32,
            self.layers.source_key.1,
            flags,
            self.layers.exposure.to_bits(),
            season[0].to_bits(),
            season[1].to_bits(),
            season[2].to_bits(),
            season[3].to_bits(),
            params[8].to_bits(),  // night
            params[9].to_bits(),  // mistAlpha
            params[11].to_bits(), // pack
            params[12].to_bits(), // kind
            params[0].to_bits(),  // covered
            params[29].to_bits(), // fog
            params[17].to_bits(), // glow
            params[24].to_bits(), // gold
            params[26].to_bits(), // morning
            if self.layers.rich_snow {
                0
            } else {
                params[10].to_bits()
            }, // damp (legacy)
            if self.layers.rich_snow {
                0
            } else {
                params[28].to_bits()
                    ^ params[1].to_bits().rotate_left(7)
                    ^ params[16].to_bits().rotate_left(13)
            },
            if self.layers.rich_snow {
                0
            } else {
                params[27].to_bits() ^ params[25].to_bits().rotate_left(11)
            },
        ])
    }

    fn bg_cache_ready(&self, key: &BgKey) -> bool {
        let [w, h] = self.size.map(|n| n as u32);
        self.pipeline.as_ref().is_some_and(|gpu| {
            gpu.bg_cache
                .as_ref()
                .is_some_and(|c| c.valid && c.key == *key && c.size == [w, h])
        })
    }

    fn should_use_bg_cache(&self, color_mask: u32, has_glass: bool) -> bool {
        let [w, h] = self.size.map(|n| n as u32);
        if w == 0 || h == 0 {
            return false;
        }
        let color_count = color_mask.count_ones() as u64;
        if color_count == 0 {
            return false;
        }
        if has_glass {
            return true;
        }
        let screen_bytes = w as u64 * h as u64 * 4;
        let bc7_bytes = color_count * (3840 * 2160); // 1 byte/px for BC7
        color_count >= 2 && screen_bytes < bc7_bytes
    }

    /// Return `(missing_layers_mask, missing_depths_mask)` needed for `params`
    /// that are present in `backing` but not currently resident on the GPU.
    pub fn missing_for(&self, params: &[f32; 32]) -> (u32, u8) {
        if !self.scene_resident() {
            return (0, 0);
        }
        let pool = self.layers.pool.borrow();
        if pool.backing.is_none() {
            return (0, 0);
        }
        let (color_need, mask_need) = required_layers_for_params(
            params,
            self.layers.rich_snow,
            self.layers.legacy,
            self.layers.frozen_water,
            pool.available_layers,
            self.layers.any_depth(),
        );
        let bg_key = self.compute_bg_key(params);
        let need_layers = if self.bg_cache_ready(&bg_key) {
            mask_need
        } else {
            color_need | mask_need
        };
        let mut resident_layers = 0u32;
        for (i, v) in pool.views.iter().enumerate() {
            if v.is_some() {
                resident_layers |= 1u32 << i;
            }
        }
        let need_depths =
            required_depths_for_params(params, self.layers.multi_depth, pool.available_depths);
        let mut resident_depths = 0u8;
        for i in 0..4 {
            if pool.depths[i].is_some() && pool.depth_views[i].is_some() {
                resident_depths |= 1u8 << i;
            }
        }
        let mut missing = need_layers & !resident_layers;
        if needs_atlas(params, self.has_glass_drops())
            && self
                .pipeline
                .as_ref()
                .is_some_and(|p| p.atlas.borrow().is_none())
        {
            missing |= 1 << pack::ATLAS;
        }
        (missing, need_depths & !resident_depths)
    }

    /// Compute the exact masks currently required by this renderer for `params`,
    /// taking `bg_cache` into account so cached screens don't pin cold source layers.
    pub fn active_keep_masks(&self, params: &[f32; 32]) -> (u32, u8, bool) {
        if !self.scene_resident() {
            return (0, 0, false);
        }
        let pool = self.layers.pool.borrow();
        let (color_need, mask_need) = required_layers_for_params(
            params,
            self.layers.rich_snow,
            self.layers.legacy,
            self.layers.frozen_water,
            pool.available_layers,
            self.layers.any_depth(),
        );
        let bg_key = self.compute_bg_key(params);
        let layers = if self.bg_cache_ready(&bg_key) {
            mask_need
        } else {
            color_need | mask_need
        };
        let depths =
            required_depths_for_params(params, self.layers.multi_depth, pool.available_depths);
        let atlas = needs_atlas(params, self.has_glass_drops());
        (layers, depths, atlas)
    }

    pub fn request_missing(
        &self,
        params: &[f32; 32],
        streamer: &crate::scene_loader::LayerStreamer,
    ) -> bool {
        let (layers, depths) = self.missing_for(params);
        if layers == 0 && depths == 0 {
            return false;
        }
        let (pl, pd) = self.layers.pending_masks();
        let (layers, depths) = (layers & !pl, depths & !pd);
        if (layers != 0 || depths != 0)
            && let Some(backing) = self.layers.backing()
        {
            self.layers.mark_pending(layers, depths);
            streamer.request(crate::scene_loader::StreamRequest {
                pool_id: self.layers.pool_id(),
                source_key: self.layers.source_key,
                backing,
                layers,
                depths,
            });
        }
        true
    }

    pub unsafe fn upload_part(
        &mut self,
        part: crate::scene_loader::StreamPart,
    ) -> std::result::Result<(), String> {
        use crate::scene_loader::StreamPart;
        self.layers.finish_pending(&part);
        match part {
            StreamPart::Layer {
                index,
                w,
                h,
                pixels,
            } => {
                if index == pack::ATLAS {
                    let gpu = self.pipeline.as_ref().ok_or("图形设备已休眠")?;
                    if gpu.atlas.borrow().is_none() {
                        let view = self
                            .texture(w, h, &pixels, true, false)
                            .map_err(|e| e.to_string())?;
                        *gpu.atlas.borrow_mut() = view;
                    }
                } else {
                    let format = self.layers.backing().ok_or("缺失场景索引")?.format;
                    let view = self
                        .upload_layer_texture(format, index, w, h, &pixels)
                        .map_err(|e| e.to_string())?
                        .ok_or("图层上传失败")?;
                    let mut pool = self.layers.pool.borrow_mut();
                    pool.views[index] = Some(view);
                    pool.last_used[index] = pool.tick;
                }
            }
            StreamPart::Depth { anchor, mut map } => {
                if let Some(reference) = self.layers.pool.borrow().depths.iter().flatten().next() {
                    if !map.same_calibration(reference) {
                        return Err("深度图相机参数不一致".into());
                    }
                    map.share_lut(reference);
                }
                let view = self
                    .upload_depth_texture(&map)
                    .map_err(|e| e.to_string())?
                    .ok_or("深度图上传失败")?;
                let arc = Arc::new(map);
                let mut pool = self.layers.pool.borrow_mut();
                pool.scene_scale = arc.particle_scale();
                pool.scene_far_start = arc.weather_far_start();
                pool.depths[anchor] = Some(arc.clone());
                pool.depth_views[anchor] = Some(view);
                pool.depth_last_used[anchor] = pool.tick;
                if anchor == 0 {
                    self.layers.depth = Some(arc);
                }
            }
        }
        Ok(())
    }

    // Direct renderer tests have no message loop or streaming worker.
    #[cfg(test)]
    unsafe fn ensure_resident_sync(&mut self, params: &[f32; 32]) {
        let (layers, depths) = self.missing_for(params);
        if layers == 0 && depths == 0 {
            return;
        }
        let request = crate::scene_loader::StreamRequest {
            pool_id: self.layers.pool_id(),
            source_key: self.layers.source_key,
            backing: self.layers.backing().unwrap(),
            layers,
            depths,
        };
        for i in 0..pack::PARTS + 4 {
            if (layers | ((depths as u32) << pack::PARTS)) & (1 << i) != 0 {
                self.upload_part(request.decode(i).unwrap()).unwrap();
            }
        }
    }

    /// Release GPU SRVs and CPU DepthMaps that have not been sampled for `max_idle_ticks`
    /// and are not in `keep_layers` / `keep_depths`. Immediately trims DXGI memory on eviction.
    pub unsafe fn evict_cold(
        &mut self,
        keep_layers: u32,
        keep_depths: u8,
        keep_atlas: bool,
        max_idle_ticks: u64,
    ) -> bool {
        if !self.scene_resident() {
            return false;
        }
        let mut evicted = false;
        {
            let mut pool = self.layers.pool.borrow_mut();
            if pool.backing.is_none() {
                return false;
            }
            let tick = pool.tick;
            for i in 0..pack::PARTS {
                if i == pack::ATLAS || keep_layers & (1u32 << i) != 0 {
                    continue;
                }
                if pool.views[i].is_some()
                    && tick.saturating_sub(pool.last_used[i]) > max_idle_ticks
                {
                    pool.views[i] = None;
                    evicted = true;
                }
            }
            for a in 0..4 {
                if keep_depths & (1u8 << a) != 0 {
                    continue;
                }
                if (pool.depths[a].is_some() || pool.depth_views[a].is_some())
                    && tick.saturating_sub(pool.depth_last_used[a]) > max_idle_ticks
                {
                    pool.depths[a] = None;
                    pool.depth_views[a] = None;
                    if a == 0 {
                        self.layers.depth = None;
                    }
                    evicted = true;
                }
            }
        }
        if !keep_atlas
            && let Some(gpu) = &self.pipeline
            && gpu.atlas.borrow().is_some()
        {
            *gpu.atlas.borrow_mut() = None;
            evicted = true;
        }
        if evicted {
            if let Some(gpu) = &self.pipeline {
                gpu.ctx.PSSetShaderResources(0, Some(&[const { None }; 27]));
            }
            self.trim();
        }
        evicted
    }

    pub unsafe fn keep_frame(&mut self, hwnd: *mut c_void, old: &Self) {
        let (size, image) = if let Some(still) = &old.still {
            (still.size(), still.rgba())
        } else if let Ok(pixels) = old.capture_rgba8() {
            (old.size.map(|v| v as i32), pixels)
        } else {
            return;
        };
        self.still = crate::desktop::Still::show(hwnd, size, image);
    }

    // Retain the swap chain if capture or static presentation fails.
    pub unsafe fn sleep(&mut self, hwnd: *mut c_void) -> bool {
        if self.scene_resident() || self.pipeline.is_none() {
            return false;
        }
        if self.still.is_none() {
            let Ok(pixels) = self.capture_rgba8() else {
                return false;
            };
            self.still = crate::desktop::Still::show(hwnd, self.size.map(|n| n as i32), pixels);
            if self.still.is_none() {
                return false;
            }
        }
        self.trim();
        self.pipeline = None;
        true
    }

    pub unsafe fn wake(&mut self, hwnd: *mut c_void, peer: Option<&Self>) -> Result<()> {
        if self.pipeline.is_none() {
            let [w, h] = self.size.map(|n| n as u32);
            self.pipeline = Self::for_screen(hwnd, w, h, peer)?.pipeline;
        }
        Ok(())
    }

    pub unsafe fn for_screen(
        hwnd: *mut c_void,
        w: u32,
        h: u32,
        peer: Option<&Self>,
    ) -> Result<Self> {
        if let Some(first) = peer
            && let Ok(mut other) = first.preview(hwnd, w, h)
        {
            other.layers = Layers::default();
            other.viewport = [w as f32, h as f32];
            return Ok(other);
        }
        Self::new(hwnd, w, h)
    }

    pub fn device_key(&self) -> usize {
        use windows::core::Interface;
        self.pipeline
            .as_ref()
            .map_or(0, |gpu| gpu.device.as_raw() as usize)
    }
    // Readback only on long idle or during GPU validation.
    pub unsafe fn capture_rgba8(&self) -> Result<Vec<u8>> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let back: ID3D11Texture2D = gpu.chain.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        back.GetDesc(&mut desc);
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut staging = None;
        gpu.device
            .CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        gpu.ctx.CopyResource(&staging, &back);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.ctx
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pitch = desc.Width as usize * 4;
        let mut result = Vec::with_capacity(pitch * desc.Height as usize);
        for row in 0..desc.Height as usize {
            result.extend_from_slice(std::slice::from_raw_parts(
                map.pData.byte_add(row * map.RowPitch as usize).cast::<u8>(),
                pitch,
            ));
        }
        gpu.ctx.Unmap(&staging, 0);
        Ok(result)
    }

    // Read a sparse grid from the finished landscape, before transient particles.
    unsafe fn sample(&self) -> Result<[[u8; 4]; 512]> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        let back: ID3D11Texture2D = gpu.chain.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        back.GetDesc(&mut desc);
        let (w, h) = (desc.Width, desc.Height);
        desc.Height = 16;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut staging = None;
        gpu.device
            .CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        for row in 0..16 {
            let y = (2 * row + 1) * h / 32;
            let area = D3D11_BOX {
                left: 0,
                top: y,
                front: 0,
                right: w,
                bottom: y + 1,
                back: 1,
            };
            gpu.ctx
                .CopySubresourceRegion(&staging, 0, 0, row, 0, &back, 0, Some(&area));
        }
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.ctx
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pixels = std::array::from_fn(|i| {
            let x = (2 * (i % 32) + 1) * w as usize / 64;
            *map.pData
                .byte_add(i / 32 * map.RowPitch as usize + 4 * x)
                .cast::<[u8; 4]>()
        });
        gpu.ctx.Unmap(&staging, 0);
        Ok(pixels)
    }

    #[cfg(test)]
    pub fn depth_stats(&self) -> (u64, u64, usize) {
        self.weather.depth_stats()
    }

    // Ordinary rendering never allocates queries or waits for GPU completion.
    pub unsafe fn draw(&mut self, params: [f32; 32], sample: bool) -> Result<Option<u32>> {
        self.draw_impl(params, sample, None)
    }

    // Candidate QA: bracket landscape + particle Draw calls, excluding Present.
    // The caller must not pass sample=true, because staging readback would contaminate timings.
    #[cfg(test)]
    pub unsafe fn draw_timed(
        &mut self,
        params: [f32; 32],
        sample: bool,
    ) -> Result<(Option<u32>, Option<f64>)> {
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        use windows::core::Interface;
        let make = |kind| -> Result<ID3D11Query> {
            let mut query = None;
            gpu.device.CreateQuery(
                &D3D11_QUERY_DESC {
                    Query: kind,
                    MiscFlags: 0,
                },
                Some(&mut query),
            )?;
            Ok(query.unwrap())
        };
        let disjoint = make(D3D11_QUERY_TIMESTAMP_DISJOINT)?;
        let start = make(D3D11_QUERY_TIMESTAMP)?;
        let end = make(D3D11_QUERY_TIMESTAMP)?;
        let accent = self.draw_impl(params, sample, Some((&disjoint, &start, &end)))?;
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        gpu.ctx.Flush();
        // windows-rs GetData wraps both S_OK and S_FALSE as Ok(()), so retain
        // the original HRESULT via the generated interface vtable.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let poll = |query: &ID3D11Query, ptr: *mut c_void, size: u32| -> Result<bool> {
            loop {
                let hr = (Interface::vtable(&gpu.ctx).GetData)(
                    Interface::as_raw(&gpu.ctx),
                    Interface::as_raw(query),
                    ptr,
                    size,
                    D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
                );
                if hr.0 == 0 {
                    return Ok(true);
                }
                if hr.0 != 1 {
                    hr.ok()?;
                    return Ok(false);
                }
                if std::time::Instant::now() >= deadline {
                    return Ok(false);
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let mut data = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let mut a = 0u64;
        let mut b = 0u64;
        if !poll(
            &disjoint,
            (&mut data as *mut D3D11_QUERY_DATA_TIMESTAMP_DISJOINT).cast(),
            std::mem::size_of_val(&data) as u32,
        )? || !poll(&start, (&mut a as *mut u64).cast(), 8)?
            || !poll(&end, (&mut b as *mut u64).cast(), 8)?
            || data.Disjoint.as_bool()
            || data.Frequency == 0
            || b < a
            || sample
        {
            return Ok((accent, None));
        }
        Ok((
            accent,
            Some((b - a) as f64 * 1000.0 / data.Frequency as f64),
        ))
    }

    unsafe fn draw_impl(
        &mut self,
        mut params: [f32; 32],
        sample: bool,
        timing: Option<(&ID3D11Query, &ID3D11Query, &ID3D11Query)>,
    ) -> Result<Option<u32>> {
        // The selected ice texture set never samples a liquid warm-season image.
        // This also gives particles the same winter material/season as the depth set.
        // Snow, light, fog and time retain their ordinary independent interpolation.
        if self.layers.frozen_water {
            params[4..8].copy_from_slice(&[0., 0., 0., 1.]);
            // Explicit warm-season preset flags can survive a manual season
            // selection. A real winter ice set must not emit summer fireflies
            // or spring petals/autumn leaf wind on the bare winter crowns.
            params[30] = 0.;
            params[31] = 0.;
        }
        let bg_key = self.compute_bg_key(&params);
        let bg_cached_ready = self.bg_cache_ready(&bg_key);
        let (avail_layers, avail_depths) = {
            let pool = self.layers.pool.borrow();
            (pool.available_layers, pool.available_depths)
        };
        let (color_need, mask_need) = required_layers_for_params(
            &params,
            self.layers.rich_snow,
            self.layers.legacy,
            self.layers.frozen_water,
            avail_layers,
            self.layers.any_depth(),
        );
        #[cfg(test)]
        let depth_allowed = self.depth_enabled;
        #[cfg(not(test))]
        let depth_allowed = true;
        let need_depths = if depth_allowed {
            required_depths_for_params(&params, self.layers.multi_depth, avail_depths)
        } else {
            0
        };
        let need_layers = if bg_cached_ready {
            mask_need
        } else {
            color_need | mask_need
        };
        #[cfg(test)]
        self.ensure_resident_sync(&params);

        let selection = pack::depth_anchor_mix(params[11], self.layers.multi_depth);
        #[cfg(test)]
        let selection = selection.filter(|_| self.depth_enabled);
        let (a, b, mix) = selection.unwrap_or((0, 0, 0.));
        let view_a = selection.and_then(|_| self.layers.depth_view_at(a));
        let view_b = selection
            .filter(|_| a != b)
            .and_then(|_| self.layers.depth_view_at(b));
        let has_a = view_a.is_some();
        let has_b = view_b.is_some();
        let enable_depth = has_a || has_b;
        let (contact, secondary_index) = pack::depth_contact_pair(a, b, mix, has_a, has_b);
        let secondary_depth = secondary_index.and_then(|i| self.layers.depth_at(i));
        let enabled_depth = if let Some(index) = contact {
            self.layers.depth_at(index)
        } else if has_a {
            self.layers.depth_at(a)
        } else if has_b {
            self.layers.depth_at(b)
        } else {
            None
        };
        let contact_anchor = contact.map(|index| index as u8);

        let any_depth = self.layers.any_depth();
        let clear_calibration = (0..4).find_map(|i| self.layers.depth_at(i));
        let (cached_scale, cached_far_start) = {
            let pool = self.layers.pool.borrow();
            (pool.scene_scale, pool.scene_far_start)
        };
        self.weather.distribution_v2 = any_depth;
        self.weather.leaf_size_v21 = any_depth;
        self.weather.scene_scale = clear_calibration
            .as_ref()
            .map_or(cached_scale, |map| map.particle_scale());
        self.weather.scene_far_start = clear_calibration
            .as_ref()
            .map_or(cached_far_start, |map| map.weather_far_start());
        self.weather.spatial_distribution = any_depth;
        #[cfg(test)]
        if let Some(enabled) = self.qa_spatial_override {
            self.weather.spatial_distribution = enabled && any_depth;
        }
        self.weather.perceptual_density = if self.weather.spatial_distribution {
            1
        } else {
            0
        };
        #[cfg(test)]
        if let Some(level) = self.qa_perceptual_override {
            self.weather.perceptual_density = if self.weather.spatial_distribution {
                level.min(2)
            } else {
                0
            };
        }

        let mut frame = [0f32; 56];
        frame[44] = enable_depth as u8 as f32;
        frame[45] = mix;
        frame[46] = has_a as u8 as f32;
        frame[47] = has_b as u8 as f32;
        frame[52] = self.layers.single_image as u8 as f32;
        frame[53] = self.custom_tint as u8 as f32;
        frame[54] = self.custom_sky as u8 as f32;
        frame[55] = self.layers.image_aspect;
        frame[39] = params[0]; // diffuse overcast light
        frame[40] = params[1]; // wet-weather exposure
        params[..2].copy_from_slice(&self.size);
        params[3] = self.layers.exposure;
        frame[..32].copy_from_slice(&params);
        frame[32..36].copy_from_slice(&self.weather.update_with_anchor_depth(
            &params,
            self.viewport,
            enabled_depth.as_deref(),
            contact_anchor,
            secondary_depth.as_deref(),
            if any_depth && !enable_depth && params[11] > 0. {
                Some((params[11] / 0.05).clamp(0., 1.))
            } else {
                None
            },
        ));
        self.last_flash = frame[32];
        frame[48..50].copy_from_slice(&self.weather.flash_center);
        if let Some(map) = &enabled_depth {
            frame[50] = map.near / self.weather.scene_scale.max(0.01);
            frame[51] = (map.far / map.near).log2() * (65535. / 65534.);
        }
        if params[20] > 0.
            && self
                .pipeline
                .as_ref()
                .is_some_and(|gpu| gpu.lunar.is_none())
        {
            let pixels: &[u8; 512 * 256] = include_bytes!("../assets/lroc.r8");
            let view = self.texture(512, 256, pixels, true, true)?;
            self.pipeline.as_mut().unwrap().lunar = view;
        }
        frame[41] = self.weather.glass_opacity();
        frame[42] = self.layers.rich_snow as u8 as f32;

        let has_glass = self.has_glass_drops();
        let need_atlas = needs_atlas(&params, has_glass);
        let atlas_view = if need_atlas {
            self.pipeline
                .as_ref()
                .ok_or_else(asleep)?
                .atlas
                .borrow()
                .clone()
        } else {
            None
        };

        // Mark touched layers/depths in the shared pool for LRU cold eviction.
        let (bind_views, has_field, has_sky, has_snow_sky) = {
            let mut pool = self.layers.pool.borrow_mut();
            pool.tick = pool.tick.wrapping_add(1);
            let tick = pool.tick;
            for i in 0..pack::PARTS {
                if need_layers & (1u32 << i) != 0 && pool.views[i].is_some() {
                    pool.last_used[i] = tick;
                }
            }
            for d in 0..4 {
                if need_depths & (1u8 << d) != 0 && pool.depth_views[d].is_some() {
                    pool.depth_last_used[d] = tick;
                }
            }
            let mut views = pool.views.clone();
            views[pack::ATLAS] = atlas_view;
            let hf = views[pack::FIELD].is_some();
            let hs = views[pack::SKY].is_some();
            let hss = views[pack::SNOW_SKY].is_some();
            (views, hf, hs, hss)
        };
        frame[36] = has_field as u8 as f32;
        frame[37] = has_sky as u8 as f32;
        frame[38] = self.layers.legacy as u8 as f32;
        frame[43] = has_snow_sky as u8 as f32;

        // Legacy fully blended frames have no inactive color image to skip.
        let full_mix = !self.layers.rich_snow && params[5..=9].iter().all(|&w| w != 0.);
        let want_bg_cache =
            !full_mix && self.should_use_bg_cache(color_need, has_glass) && timing.is_none();

        // Update steady-state screen-resolution background cache (10-bit RGB) when it
        // saves VRAM (multi-layer blends) or accelerates raindrop refraction.
        let [w_u32, h_u32] = self.size.map(|n| n as u32);
        let use_cached = {
            let gpu = self.pipeline.as_mut().ok_or_else(asleep)?;
            if gpu.bg_key == bg_key {
                gpu.bg_stable_frames = gpu.bg_stable_frames.saturating_add(1);
            } else {
                gpu.bg_key = bg_key;
                gpu.bg_stable_frames = 1;
                if let Some(cache) = &mut gpu.bg_cache {
                    cache.valid = false;
                }
            }
            // missing_for() may have omitted every color layer because this
            // cache was valid before Weather::update removed the last drop.
            // Finish the frame from that same cache before retiring it.
            let mut cached_now = bg_cached_ready;
            if !bg_cached_ready && want_bg_cache && gpu.bg_stable_frames >= 3 {
                // Populate the 10-bit RGB background cache with a single bgPS pass.
                let needs_alloc = gpu
                    .bg_cache
                    .as_ref()
                    .is_none_or(|c| c.size != [w_u32, h_u32]);
                if needs_alloc {
                    gpu.bg_cache = None;
                    let mut tex = None;
                    if gpu
                        .device
                        .CreateTexture2D(
                            &D3D11_TEXTURE2D_DESC {
                                Width: w_u32,
                                Height: h_u32,
                                MipLevels: 1,
                                ArraySize: 1,
                                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                                SampleDesc: DXGI_SAMPLE_DESC {
                                    Count: 1,
                                    Quality: 0,
                                },
                                Usage: D3D11_USAGE_DEFAULT,
                                BindFlags: (D3D11_BIND_RENDER_TARGET.0
                                    | D3D11_BIND_SHADER_RESOURCE.0)
                                    as _,
                                ..Default::default()
                            },
                            None,
                            Some(&mut tex),
                        )
                        .is_ok()
                        && let Some(tex) = tex
                    {
                        let mut rtv = None;
                        let mut srv = None;
                        if gpu
                            .device
                            .CreateRenderTargetView(&tex, None, Some(&mut rtv))
                            .is_ok()
                            && gpu
                                .device
                                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                                .is_ok()
                            && let (Some(rtv), Some(srv)) = (rtv, srv)
                        {
                            gpu.bg_cache = Some(BgCache {
                                key: BgKey::default(),
                                size: [w_u32, h_u32],
                                valid: false,
                                rtv,
                                srv,
                            });
                        }
                    }
                }
                if let Some(cache) = &mut gpu.bg_cache {
                    gpu.ctx.PSSetShaderResources(25, Some(&[None]));
                    gpu.ctx.PSSetShaderResources(0, Some(&bind_views));
                    gpu.ctx
                        .UpdateSubresource(&gpu.constants, 0, None, frame.as_ptr().cast(), 0, 0);
                    gpu.ctx
                        .OMSetRenderTargets(Some(&[Some(cache.rtv.clone())]), None);
                    gpu.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                        Width: self.size[0],
                        Height: self.size[1],
                        MaxDepth: 1.,
                        ..Default::default()
                    }]));
                    gpu.ctx.VSSetShader(&gpu.vs, None);
                    gpu.ctx.PSSetShader(&gpu.bg_ps, None);
                    gpu.ctx.OMSetBlendState(None, None, u32::MAX);
                    gpu.ctx.Draw(3, 0);
                    cache.key = bg_key;
                    cache.valid = true;
                    cached_now = true;
                }
            } else if !bg_cached_ready && !want_bg_cache {
                gpu.bg_cache = None;
            }
            cached_now
        };

        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        gpu.ctx
            .OMSetRenderTargets(Some(std::slice::from_ref(&gpu.target)), None);
        gpu.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: self.size[0],
            Height: self.size[1],
            MaxDepth: 1.,
            ..Default::default()
        }]));
        gpu.ctx.PSSetShaderResources(0, Some(&bind_views));
        gpu.ctx.PSSetShaderResources(22, Some(&[view_a, view_b]));
        gpu.ctx
            .PSSetShaderResources(26, Some(std::slice::from_ref(&gpu.lunar)));
        if use_cached && let Some(cache) = &gpu.bg_cache {
            gpu.ctx
                .PSSetShaderResources(25, Some(&[Some(cache.srv.clone())]));
        } else {
            gpu.ctx.PSSetShaderResources(25, Some(&[None]));
        }
        if let Some((q, start, _)) = timing {
            gpu.ctx.Begin(q);
            gpu.ctx.End(start);
        }
        gpu.ctx
            .UpdateSubresource(&gpu.constants, 0, None, frame.as_ptr().cast(), 0, 0);
        gpu.ctx.VSSetShader(&gpu.vs, None);
        gpu.ctx.PSSetShader(
            if use_cached {
                &gpu.ps_cached
            } else if full_mix {
                &gpu.full_mix_ps
            } else {
                &gpu.ps
            },
            None,
        );
        gpu.ctx.OMSetBlendState(None, None, u32::MAX);
        gpu.ctx.Draw(3, 0);
        let accent = if sample && frame[32] < 0.01 {
            self.sample()
                .map(|pixels| crate::accent::color(&pixels, &params))
                .inspect_err(|e| eprintln!("场景取色失败: {e}"))
                .ok()
        } else {
            None
        };
        if !self.weather.batch.is_empty() {
            let count = self.weather.batch.len();
            self.weather
                .batch
                .resize(count.div_ceil(2048) * 2048, [0.; 8]);
            gpu.ctx.VSSetShader(&gpu.sprite_vs, None);
            gpu.ctx.PSSetShader(
                if use_cached {
                    &gpu.sprite_ps_cached
                } else if full_mix {
                    &gpu.full_mix_sprite_ps
                } else {
                    &gpu.sprite_ps
                },
                None,
            );
            gpu.ctx.OMSetBlendState(&gpu.blend, None, u32::MAX);
            let sprites = self.weather.batch.as_slice();
            #[cfg(test)]
            let qa_filtered = self.qa_layer_filter.map(|filter| {
                let mut copy = sprites.to_vec();
                let (near, mid) = clear_calibration.as_ref().map_or((0., 0.), |map| {
                    (
                        map.encode_z(6. * self.weather.scene_scale),
                        map.encode_z(30. * self.weather.scene_scale),
                    )
                });
                for (i, s) in copy.iter_mut().enumerate() {
                    if !matches!(s[5] as i32, -1 | -2 | -3 | -9 | -10) {
                        continue;
                    }
                    let z = self.weather.depths.get(i).copied().unwrap_or(-1.);
                    let band = if z < near {
                        0
                    } else if z <= mid {
                        1
                    } else {
                        2
                    };
                    if filter < 0 || band != filter {
                        s[6] = 0.;
                    }
                }
                copy
            });
            #[cfg(test)]
            let sprites = qa_filtered.as_deref().unwrap_or(sprites);
            for (i, chunk) in sprites.as_chunks::<2048>().0.iter().enumerate() {
                gpu.ctx
                    .UpdateSubresource(&gpu.buffer, 0, None, chunk.as_ptr().cast(), 0, 0);
                if enable_depth {
                    let mut depths = [-1f32; 2048];
                    let start = i * 2048;
                    let available = self.weather.depths.len().saturating_sub(start).min(2048);
                    if available > 0 {
                        depths[..available]
                            .copy_from_slice(&self.weather.depths[start..start + available]);
                    }
                    gpu.ctx.UpdateSubresource(
                        &gpu.depth_buffer,
                        0,
                        None,
                        depths.as_ptr().cast(),
                        0,
                        0,
                    );
                }
                gpu.ctx
                    .DrawInstanced(6, (count - i * 2048).min(2048) as u32, 0, 0);
            }
            self.weather.batch.truncate(count);
        }

        if let Some((q, _, end)) = timing {
            gpu.ctx.End(end);
            gpu.ctx.End(q);
        }
        if let Some((shader, view)) = &gpu.overlay {
            gpu.ctx.VSSetShader(&gpu.vs, None);
            gpu.ctx.PSSetShader(shader, None);
            gpu.ctx
                .PSSetShaderResources(24, Some(&[Some(view.clone())]));
            gpu.ctx.OMSetBlendState(&gpu.blend, None, u32::MAX);
            gpu.ctx.Draw(3, 0);
            gpu.ctx.PSSetShaderResources(24, Some(&[None]));
        }
        gpu.chain.Present(0, DXGI_PRESENT(0)).ok()?;
        gpu.ctx.PSSetShaderResources(25, Some(&[None]));
        if use_cached && !want_bg_cache {
            self.pipeline.as_mut().unwrap().bg_cache = None;
        }
        self.still = None;
        Ok(accent)
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx
                .PSSetShaderResources(0, Some(&[const { None }; 27]));
        }
    }
}

#[cfg(test)]
unsafe fn sample_background(r: &Renderer, srv: ID3D11ShaderResourceView) -> Vec<u8> {
    let [w, h] = r.size;
    // Render pure background via bgPS (no weather particles) 1:1 on a 16:9 viewport.
    let gpu = r.pipeline.as_ref().unwrap();
    let mut frame = [0f32; 56];
    frame[0] = w as f32;
    frame[1] = h as f32;
    frame[3] = 1.0; // exposure
    frame[4] = 1.0; // pure summer
    frame[42] = 1.0; // richSnow
    gpu.ctx
        .OMSetRenderTargets(Some(std::slice::from_ref(&gpu.target)), None);
    gpu.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
        Width: w as f32,
        Height: h as f32,
        MaxDepth: 1.,
        ..Default::default()
    }]));
    gpu.ctx
        .UpdateSubresource(&gpu.constants, 0, None, frame.as_ptr().cast(), 0, 0);
    gpu.ctx.PSSetShaderResources(0, Some(&[Some(srv)]));
    gpu.ctx.VSSetShader(&gpu.vs, None);
    gpu.ctx.PSSetShader(&gpu.bg_ps, None);
    gpu.ctx.OMSetBlendState(None, None, u32::MAX);
    gpu.ctx.Draw(3, 0);
    r.capture_rgba8().unwrap()
}

#[cfg(test)]
fn rgb_error(src: &[u8], decoded: &[u8]) -> (f64, u8) {
    assert_eq!(src.len(), decoded.len());
    let mut sum = 0u64;
    let mut max = 0;
    for (a, b) in src.chunks_exact(4).zip(decoded.chunks_exact(4)) {
        for i in 0..3 {
            let error = a[i].abs_diff(b[i]);
            max = max.max(error);
            sum += u64::from(error).pow(2);
        }
    }
    let mse = sum as f64 / (src.len() / 4 * 3) as f64;
    (10. * (255. * 255. / mse).log10(), max)
}

#[test]
fn bc7_and_bc4_gpu_compression_quality() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let (w, h) = (768u32, 432u32);
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            w as i32,
            h as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null());
        let r = Renderer::new(hwnd, w, h).unwrap();

        // Build a challenging color pattern: smooth sky gradient, solid color bands,
        // warm sunset tones, and crisp high-frequency foliage edges.
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let (cr, cg, cb) = if y < 128 {
                    // Solid color blocks testing exact 0-error path (including odd/even mix & 0/255).
                    match x / 128 {
                        0 => (100u8, 101u8, 100u8),
                        1 => (0, 128, 255),
                        2 => (255, 254, 253),
                        _ => (42, 73, 119),
                    }
                } else if y < 320 {
                    // Smooth sunset/sky gradient (sensitive to banding).
                    let u = x as f32 / (w - 1) as f32;
                    let v = (y - 128) as f32 / 191.0;
                    (
                        (40. + 210. * u * (1. - v * 0.4)).round() as u8,
                        (70. + 130. * (1. - v) + 40. * u).round() as u8,
                        (180. - 110. * u + 60. * (1. - v)).round() as u8,
                    )
                } else {
                    // High-contrast organic pattern.
                    let s = (x as f32 * 0.17).sin() * (y as f32 * 0.13).cos() * 0.5 + 0.5;
                    let edge = if ((x + y) / 7) % 2 == 0 { 1.0 } else { 0.35 };
                    (
                        (30. + 190. * s * edge).round() as u8,
                        (50. + 170. * (1. - s * 0.6) * edge).round() as u8,
                        (40. + 150. * edge).round() as u8,
                    )
                };
                src[i] = cr;
                src[i + 1] = cg;
                src[i + 2] = cb;
                src[i + 3] = 255;
            }
        }

        let bc7_srv = r.compress_blocks(w, h, &src, false).unwrap().unwrap();
        // Verify the created resource is genuinely DXGI_FORMAT_BC7_UNORM.
        let res = bc7_srv.GetResource().unwrap();
        let tex: ID3D11Texture2D = windows::core::Interface::cast(&res).unwrap();
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        assert_eq!(desc.Format, DXGI_FORMAT_BC7_UNORM);
        let decoded = sample_background(&r, bc7_srv);
        let (psnr, max) = rgb_error(&src, &decoded);
        let (_, solid) = rgb_error(
            &src[..128 * w as usize * 4],
            &decoded[..128 * w as usize * 4],
        );
        println!(
            "BC7 solids, gradients and high-frequency edges: {psnr:.2} dB, max {max}, solid {solid}"
        );
        assert!(psnr >= 40. && solid <= 1);

        // Verify BC4 format creation on sky mask (solid 0, solid 255, and smooth silhouette).
        let mut mask = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                mask[(y * w + x) as usize] = if y < 96 {
                    255
                } else if y > 192 {
                    0
                } else {
                    (((192 - y) as f32 / 96.0) * 255.0).round() as u8
                };
            }
        }
        let t4 = std::time::Instant::now();
        let bc4_srv = r.compress_blocks(w, h, &mask, true).unwrap().unwrap();
        let bc4_ms = t4.elapsed().as_secs_f64() * 1000.0;
        let bc4_res = bc4_srv.GetResource().unwrap();
        let bc4_tex: ID3D11Texture2D = windows::core::Interface::cast(&bc4_res).unwrap();
        let mut bc4_desc = D3D11_TEXTURE2D_DESC::default();
        bc4_tex.GetDesc(&mut bc4_desc);
        assert_eq!(bc4_desc.Format, DXGI_FORMAT_BC4_UNORM);
        println!("BC4 GPU test: format=BC4_UNORM, CPU submit={bc4_ms:.2}ms");

        let red = sample_background(&r, bc4_srv);
        assert!(
            red.chunks_exact(4)
                .zip(mask)
                .all(|(px, m)| px[0].abs_diff(m) <= 1)
        );
        drop(r);
        DestroyWindow(hwnd);
    }
}

#[test]
#[ignore = "Real 4K D3D11 image comparison with uncompressed reference textures"]
fn real_bc7_quality() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            3840,
            2160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null());
        let r = Renderer::new(hwnd, 3840, 2160).unwrap();
        for (bytes, indexes) in [
            (pack::BUILTIN, &[0][..]),
            (pack::ALPINE_MEADOW, &[0, 18, 4][..]),
            (pack::LIGHTHOUSE, &[0][..]),
        ] {
            let (manifest, layers) = pack::parse(bytes).unwrap();
            for &index in indexes {
                let (w, h, src) = pack::decode(layers[index], false).unwrap();
                let direct =
                    sample_background(&r, r.texture(w, h, &src, false, false).unwrap().unwrap());
                let start = std::time::Instant::now();
                let view = r.compress_blocks(w, h, &src, false).unwrap().unwrap();
                let submit = start.elapsed();
                let decoded = sample_background(&r, view);
                let (psnr, max) = rgb_error(&direct, &decoded);
                println!(
                    "{} {index}: PSNR {psnr:.2} dB, max {max}/255, CPU submit {submit:?}",
                    manifest.id
                );
                assert!(psnr >= 40.);
            }
        }
        drop(r);
        DestroyWindow(hwnd);
    }
}

#[test]
fn active_set_residency_eviction_and_bg_cache() {
    use crate::model::{Config, Scene, Simulation};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let (w, h) = (640u32, 360u32);
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            w as i32,
            h as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null());
        let mut r = Renderer::new(hwnd, w, h).unwrap();
        let cfg = Config::default();
        // Fixed clear summer preset: only summer(0) should be loaded initially!
        let clear_summer = Scene::preset(5); // 盛夏晴空
        let (outer, primary) = pack::parse(pack::BUILTIN).unwrap();
        let meta = SceneMeta::new(pack::BUILTIN, &outer, false);
        let backing = pack::SceneBacking::build(
            pack::BUILTIN,
            pack::BUILTIN,
            &outer,
            &primary,
            pack::BackingData::Static(pack::BUILTIN),
        );
        let (init_l, init_d) = initial_masks_for_scene(
            &clear_summer,
            &cfg,
            &meta,
            outer.format,
            backing.available_layers(),
            backing.available_depths(),
        );
        assert!(
            init_l.count_ones() <= 2,
            "expected <= 2 layers for clear summer, got mask {init_l:#x}"
        );
        assert_eq!(
            init_l & (1 << pack::FIELD),
            0,
            "richSnow must never load FIELD"
        );

        r.layers = r
            .prepare_layers_masked(
                pack::BUILTIN,
                pack::BackingData::Static(pack::BUILTIN),
                false,
                init_l,
                init_d,
                |_, _, _, _| {},
            )
            .unwrap();
        assert_eq!(
            r.layers.resident_layers_mask().count_ones(),
            init_l.count_ones()
        );

        // Draw clear summer -> still only 1-2 layers resident.
        let mut sim = Simulation::default();
        sim.tick(&clear_summer, &cfg, 0.);
        let mut p_summer = sim.params;
        p_summer[22] = -1.;
        r.draw(p_summer, false).unwrap();
        assert!(r.layers.resident_layers_mask().count_ones() <= 2);

        // Switch to winter blizzard: draw auto-loads required snow layers on demand.
        let blizzard = Scene::preset(16);
        let mut sim_snow = Simulation::default();
        sim_snow.tick(&blizzard, &cfg, 0.);
        let mut p_snow = sim_snow.params;
        p_snow[22] = -1.;
        r.draw(p_snow, false).unwrap();
        let after_snow = r.layers.resident_layers_mask();
        assert!(after_snow.count_ones() > init_l.count_ones());

        // Draw steady-state multi-layer frames to populate 3A BgCache, verify exact parity.
        let mut p_blend = [0f32; 32];
        p_blend[4] = 0.4;
        p_blend[5] = 0.6; // summer + spring blend (2 BC7 layers > 640x360 R10G10B10A2!)
        p_blend[8] = 0.35; // dusk without stars or sunny dust motes
        p_blend[12] = 3.; // overcast kind so no sunny dust or stars
        p_blend[22] = -1.;
        r.reset_weather_for_scene();
        r.draw(p_blend, false).unwrap(); // frame 1 (direct)
        let direct_frame = r.capture_rgba8().unwrap();
        r.draw(p_blend, false).unwrap(); // frame 2 (direct)
        r.draw(p_blend, false).unwrap(); // frame 3 (populates & renders via BgCache!)
        let cached_frame = r.capture_rgba8().unwrap();
        assert!(
            r.bg_cache_ready(&r.compute_bg_key(&p_blend)),
            "BgCache should be active after 3 steady multi-layer frames"
        );
        let max_diff = direct_frame
            .iter()
            .zip(&cached_frame)
            .map(|(&a, &b)| (a as i32 - b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(
            max_diff <= 1,
            "BgCache output diverged from direct render: max_diff={max_diff}"
        );

        // Advance back to clear summer and run cold eviction: snow layers must be freed.
        for _ in 0..10 {
            r.draw(p_summer, false).unwrap();
        }
        let (kl, kd, ka) = r.active_keep_masks(&p_summer);
        assert!(r.evict_cold(kl, kd, ka, 2));
        assert_eq!(
            r.layers.resident_layers_mask(),
            kl,
            "cold eviction should leave only active clear-summer layers"
        );

        // After a shower, the cached background may be the only copy left
        // when the last droplet disappears. Test the real async loading path.
        let streamer = crate::scene_loader::LayerStreamer::new();
        let mut wet = p_summer;
        wet[15] = 0.1;
        let wait = |r: &mut Renderer, p: &[f32; 32]| {
            let start = std::time::Instant::now();
            while r.request_missing(p, &streamer) {
                if let Ok(ev) = streamer.poll() {
                    assert_eq!(ev.pool_id, r.layers.pool_id());
                    r.upload_part(ev.part.unwrap()).unwrap();
                }
                assert!(start.elapsed().as_secs() < 15);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        wait(&mut r, &wet);
        for n in 0..12 {
            wet[2] = n as f32 / 60.;
            r.draw(wet, false).unwrap();
        }
        assert!(r.has_glass_drops());
        assert!(r.bg_cache_ready(&r.compute_bg_key(&wet)));
        let (kl, kd, ka) = r.active_keep_masks(&wet);
        assert!(r.evict_cold(kl, kd, ka, 2));
        assert_eq!(r.layers.resident_layers_mask() & 1, 0);
        wet[15] = 0.05;
        wet[2] += 1. / 60.;
        assert_eq!(r.missing_for(&wet), (0, 0));
        r.draw(wet, false).unwrap();
        assert!(!r.has_glass_drops());
        let held = r.capture_rgba8().unwrap();
        assert_ne!(r.missing_for(&wet).0 & 1, 0);
        wait(&mut r, &wet);
        r.draw(wet, false).unwrap();
        let restored = r.capture_rgba8().unwrap();
        let (psnr, _) = rgb_error(&held, &restored);
        assert!(psnr > 40., "background disappeared on last drop: {psnr} dB");

        drop(r);
        DestroyWindow(hwnd);
    }
}

#[test]
#[ignore = "Live 3440x1440 alpine-meadow memory and VRAM benchmark across active/evicted/sleep states"]
fn benchmark_active_and_sleep_memory() {
    use crate::model::{Config, Scene, Simulation};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let sample_mem = |label: &str| {
        let pid = std::process::id();
        let cmd = format!(
            "$p = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object {{ $_.IDProcess -eq {pid} }}; \
             $g = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like 'pid_{pid}_*' }} | Select-Object -First 1; \
             \"BENCH {label}: WSPriv=$([math]::Round($p.WorkingSetPrivate/1MB,1))MB Commit=$([math]::Round($p.PageFileBytes/1MB,1))MB GPU_Ded=$([math]::Round($g.DedicatedUsage/1MB,1))MB GPU_Shared=$([math]::Round($g.SharedUsage/1MB,1))MB\""
        );
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &cmd])
            .output()
        {
            print!("{}", String::from_utf8_lossy(&out.stdout));
        }
    };
    unsafe {
        let (w, h) = (3440u32, 1440u32);
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            w as i32,
            h as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert!(!hwnd.is_null());
        let mut r = Renderer::new(hwnd, w, h).unwrap();
        let path = std::path::PathBuf::from("assets/scenes/alpine-meadow.atmos");
        let bytes = std::fs::read(&path).unwrap();
        let meta_fs = std::fs::metadata(&path).unwrap();
        let backing_data = pack::BackingData::File {
            path: path.clone(),
            len: meta_fs.len(),
            modified: meta_fs.modified().ok(),
        };
        let cfg = Config::default();
        // Test automatic visible idle and the real wake predicate, not just manual parking.
        let clear = Scene::preset(5);
        let (layers, thumbs) =
            crate::ui::prepare_scene_for_cfg(&r, &bytes, backing_data.clone(), &clear, &cfg, false)
                .unwrap();
        r.layers = layers;
        drop(bytes);
        let mut state = crate::StaticState::default();
        let mut sim = Simulation::default();
        let start = std::time::Instant::now();
        for n in 0..=301 {
            sim.tick(&clear, &cfg, 1. / 60.);
            let mut p = sim.params;
            p[2] = sim.elapsed as f32;
            p[22] = -1.;
            r.draw(p, false).unwrap();
            let now = start + std::time::Duration::from_secs_f64(n as f64 / 60.);
            assert_eq!(
                state.ready(now, &clear, &sim, r.is_frame_static()),
                n == 301
            );
            let next = start + std::time::Duration::from_secs_f64((n + 1) as f64 / 60.);
            std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
        }
        state.snapshot = sim.params;
        r.park_scene();
        assert!(r.sleep(hwnd));
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            assert!(state.unchanged(&clear, &sim, &cfg, None));
            assert_eq!(r.device_key(), 0);
        }
        sample_mem("static_clear_early");
        // Allow the idle graphics runtime to unload. Read the BGR frame
        // and resample; do not force the process working set out of RAM.
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            assert!(state.unchanged(&clear, &sim, &cfg, None));
            assert_eq!(r.device_key(), 0);
        }
        assert_eq!(r.still.as_ref().unwrap().rgba().len(), (w * h * 4) as usize);
        sample_mem("static_clear_after_13s");
        assert!(!state.unchanged(&Scene::preset(6), &sim, &cfg, None));
        drop(thumbs);
        r.wake(hwnd, None).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        // Summer clouds on alpine-meadow.
        let cloudy_summer = Scene::preset(6);
        let (layers, _thumbs) =
            crate::ui::prepare_scene_for_cfg(&r, &bytes, backing_data, &cloudy_summer, &cfg, false)
                .unwrap();
        drop(bytes); // File backing holds < 1 KiB, not 46 MB!
        r.layers = layers;
        let mut sim = Simulation::default();
        sim.tick(&cloudy_summer, &cfg, 0.);
        let mut p = sim.params;
        p[22] = -1.;
        for i in 0..120 {
            p[2] = i as f32 / 60.;
            r.draw(p, false).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        r.trim();
        std::thread::sleep(std::time::Duration::from_millis(500));
        println!(
            "active cloudy-summer resident layers = {}",
            r.layers.resident_layers_mask().count_ones()
        );
        sample_mem("active_cloudy_summer");

        // Switch to blizzard (snow + depth), then evict cold summer layers.
        let blizzard = Scene::preset(16);
        let mut sim_snow = Simulation::default();
        sim_snow.tick(&blizzard, &cfg, 0.);
        let mut ps = sim_snow.params;
        ps[22] = -1.;
        for i in 0..120 {
            ps[2] = i as f32 / 60.;
            r.draw(ps, false).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        let (kl, kd, ka) = r.active_keep_masks(&ps);
        r.evict_cold(kl, kd, ka, 2);
        std::thread::sleep(std::time::Duration::from_millis(500));
        println!(
            "active blizzard resident layers = {}",
            r.layers.resident_layers_mask().count_ones()
        );
        sample_mem("active_blizzard");

        // Enter static sleep (park_scene + sleep into AtmosphereStill).
        r.park_scene();
        assert!(r.sleep(hwnd));
        std::thread::sleep(std::time::Duration::from_millis(500));
        sample_mem("static_sleep_still");
        std::thread::sleep(std::time::Duration::from_secs(12));
        sample_mem("static_sleep_after_12s");

        drop(r);
        DestroyWindow(hwnd);
    }
}

#[test]
#[ignore = "Hidden D3D11 render of bottom taskbar contacts on all built-in scenes"]
fn rendered_taskbar_weather() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let qa = std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").map(std::path::PathBuf::from);
        for mon in crate::monitors() {
            let height = (mon.rect.bottom - mon.rect.top) as f32;
            println!(
                "{} taskbar {:?}",
                mon.id,
                crate::taskbar_top(mon.rect, height)
            );
        }
        let (w, h) = (3440, 1440);
        let bar = 1392.;
        let hwnd = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let mut r = Renderer::new(hwnd, w as _, h as _).unwrap();
        for scene in &pack::BUILTINS {
            r.layers = r.prepare_layers(scene.bytes, |_, _, _, _| {}).unwrap();
            for (mode, steps, top) in [
                ("rain", 60, bar),
                ("snow", 450, bar),
                ("rain", 60, h as f32),
                ("snow", 450, h as f32),
            ] {
                let qa = qa.as_ref().filter(|_| top == bar);
                r.reset_weather_for_scene();
                r.set_taskbar_top(Some(top));
                let mut p = crate::depth_demo_params(mode, 0.);
                if mode == "snow" {
                    p[11] = 1.;
                    p[12] = 12.;
                    p[13] = 3.;
                    p[14] = 2.1;
                    p[27] = 0.08;
                }
                let mut splash_frames = 0;
                for step in 0..=steps {
                    p[2] = step as f32 / 15.;
                    r.draw(p, false).unwrap();
                    if mode == "rain"
                        && r.weather.batch.iter().enumerate().any(|(i, s)| {
                            s[5] == -16.
                                && r.weather.depths.get(i).copied().unwrap_or(-1.) < 0.
                                && s[7] == top
                                && s[1] < top - 3.
                        })
                    {
                        splash_frames += 1;
                    }
                }
                let pixels = r.capture_rgba8().unwrap();
                if let Some(dir) = &qa {
                    std::fs::write(dir.join(format!("{}-{mode}.rgba", scene.id)), &pixels).unwrap();
                }
                if mode == "rain" {
                    println!("{} y={top} splash frames {splash_frames}/{steps}", scene.id);
                    assert!(splash_frames > 0);
                } else {
                    let mut width = 0.;
                    for s in r.weather.batch.iter().filter(|s| s[5] == -13.) {
                        assert!((s[1] + s[3] * 0.5 - top).abs() < 0.01);
                        width += s[2];
                    }
                    println!("{} snow span {width}/{w}", scene.id);
                    assert!(width > w as f32 * 0.8);
                }
                r.set_taskbar_top(None);
                r.draw(p, false).unwrap();
                assert!(
                    !r.weather
                        .batch
                        .iter()
                        .any(|s| matches!(s[5], -13. | -14. | -16.))
                );
                if mode == "snow" {
                    let cleared = r.capture_rgba8().unwrap();
                    if let Some(dir) = &qa {
                        std::fs::write(dir.join(format!("{}-plain.rgba", scene.id)), &cleared)
                            .unwrap();
                    }
                    let row = (top as usize - 1) * w as usize * 4;
                    let band = row..row + w as usize * 4;
                    let changed = pixels[band.clone()]
                        .chunks_exact(4)
                        .zip(cleared[band].chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count();
                    println!(
                        "{} y={top} changed pixels along the edge {changed}/{w}",
                        scene.id
                    );
                    assert!(changed > w as usize / 2);
                }
            }
            for (preset, name) in [(0, "dew"), (10, "frost"), (5, "clear")] {
                let mut sim = crate::Simulation::default();
                sim.tick(&crate::Scene::preset(preset), &crate::Config::default(), 0.);
                r.reset_weather_for_scene();
                r.set_taskbar_top(Some(bar));
                r.draw(sim.params, false).unwrap();
                let pixels = r.capture_rgba8().unwrap();
                if let Some(dir) = &qa {
                    std::fs::write(dir.join(format!("{}-{name}.rgba", scene.id)), &pixels).unwrap();
                }
                r.reset_weather_for_scene();
                r.draw(sim.params, false).unwrap();
                let plain = r.capture_rgba8().unwrap();
                let edge = bar as usize * w as usize * 4;
                assert!(pixels[edge..] == plain[edge..]);
                assert_eq!(pixels == plain, name == "clear", "{} {name}", scene.id);
                r.set_taskbar_top(Some(h as f32));
                r.draw(sim.params, false).unwrap();
                let bottom = r.capture_rgba8().unwrap();
                let last = (h as usize - 1) * w as usize * 4;
                assert_eq!(
                    bottom[last..] == plain[last..],
                    name == "clear",
                    "{} {name} bottom",
                    scene.id
                );
            }
        }
        drop(r);
        DestroyWindow(hwnd);
    }
}

#[test]
#[ignore = "Requires Windows desktop and D3D11; hidden window only, no configuration changes"]
fn rendered_formal_depth_particles() {
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Window(windows_sys::Win32::Foundation::HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    unsafe {
        let qa = std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").map(PathBuf::from);
        if let Some(ref dir) = qa {
            assert!(dir.is_dir(), "QA directory must already exist");
        }
        for (w, h) in [(960, 540), (3440, 1440)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = Window(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            let legacy_format4 = pack::legacy_lighthouse_format4();
            // An actual renderer created from the formal format4 built-in, no standalone shader.
            r.layers = r.prepare_layers(&legacy_format4, |_, _, _, _| {}).unwrap();
            assert!(
                r.layers.rich_snow
                    && r.layers.depth.is_some()
                    && r.layers.depth_view_at(0).is_some()
            );
            let mut hits = 0;
            for mode in ["spring", "autumn", "rain", "snow"] {
                r.reset_weather_for_scene();
                let mut times = Vec::new();
                let mut max_enabled = 0;
                for step in 0..360 {
                    let p = crate::depth_demo_params(mode, step as f32 / 30.);
                    if step % 6 == 0 {
                        if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                            assert!(ms.is_finite() && ms >= 0.);
                            times.push(ms);
                        }
                    } else {
                        r.draw(p, false).unwrap();
                    }
                    assert!(r.weather.distribution_v2 && r.weather.leaf_size_v21);
                    assert_eq!(r.weather.depths.len(), r.weather.batch.len());
                    max_enabled =
                        max_enabled.max(r.weather.depths.iter().filter(|v| **v > 0.).count());
                    assert!(r.depth_stats().2 <= 32);
                }
                assert!(max_enabled > 0, "{mode}: expected true per-particle depth");
                assert!(!times.is_empty(), "{mode}: no reliable GPU timestamps");
                times.sort_by(f64::total_cmp);
                let q =
                    |p: f64| times[((times.len() as f64 * p).ceil() as usize).saturating_sub(1)];
                let stats = r.depth_stats();
                hits += stats.0;
                let pixels = r.capture_rgba8().unwrap();
                assert_eq!(pixels.len(), w as usize * h as usize * 4);
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .step_by(100)
                        .any(|c| c[..3] != pixels[..3]),
                    "non-uniform rendered frame"
                );
                if let Some(ref dir) = qa {
                    std::fs::write(dir.join(format!("formal-{w}x{h}-{mode}.rgba")), pixels)
                        .unwrap();
                }
                println!(
                    "FORMAL_GPU {w}x{h} {mode} true_depth_max_sprites={max_enabled} contacts={} slides={} peak={} valid={} p50_ms={:.4} p95_ms={:.4}",
                    stats.0,
                    stats.1,
                    stats.2,
                    times.len(),
                    q(0.5_f64),
                    q(0.95_f64)
                );
            }
            assert!(
                hits > 0,
                "expected actual natural contacts in a 12s weather run"
            );
            // Married with a snowy background, real no-snow geometry must not be used.
            // Optical snow style remains a visual-only approximation, with around one third near.
            let mut p = crate::depth_demo_params("snow", 12.);
            p[11] = 0.5;
            r.draw(p, false).unwrap();
            assert!(r.weather.depths.is_empty() && r.depth_stats() == (0, 0, 0));
            assert!(r.weather.distribution_v2);
            let total = r
                .weather
                .batch
                .iter()
                .filter(|s| matches!(s[5] as i32, -2 | -3))
                .count();
            let near = r.weather.batch.iter().filter(|s| s[5] == -3.).count();
            assert!(
                total > 0 && (near as i32 - total as i32 / 3).abs() <= 4,
                "optical fallback near {near}/{total}"
            );
            if let Some(ref dir) = qa {
                std::fs::write(
                    dir.join(format!("formal-{w}x{h}-snow-fallback.rgba")),
                    r.capture_rgba8().unwrap(),
                )
                .unwrap();
            }
            println!("FORMAL_GPU {w}x{h} optical snow near={near}/{total}, depth/contact=disabled");

            // Clear actual bound SRVs and release the previous full scene before a second decode.
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(pack::BUILTIN, |_, _, _, _| {}).unwrap();
            assert!(r.layers.depth.is_none() && r.layers.depth_view_at(0).is_none());
            r.draw(crate::depth_demo_params("autumn", 0.), false)
                .unwrap();
            assert!(r.weather.depths.is_empty() && r.depth_stats() == (0, 0, 0));
            assert!(!r.weather.distribution_v2 && !r.weather.leaf_size_v21);
            // Returning to the format4 scene must not leave the previous contact state.
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(&legacy_format4, |_, _, _, _| {}).unwrap();
            assert_eq!(r.depth_stats(), (0, 0, 0));
            r.draw(crate::depth_demo_params("spring", 0.), false)
                .unwrap();
            assert!(r.weather.depths.iter().any(|d| *d > 0.));
            println!("FORMAL_GPU {w}x{h} legacy fallback and scene return verified");
            drop(r);
        }
    }
}

#[test]
#[ignore = "Actual format5 pack and local D3D11 test window required; never run by default"]
fn rendered_real_snow_anchor_presets() {
    use crate::model::{Config, Scene, Simulation};
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Window(windows_sys::Win32::Foundation::HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    let package =
        std::fs::read(std::env::var_os("ATMOSPHERE_SNOW_DEPTH_PACK").expect("actual format5 path"))
            .unwrap();
    let output = std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").map(PathBuf::from);
    if let Some(dir) = &output {
        assert!(dir.is_dir());
    }
    let (manifest, _) = pack::parse(&package).unwrap();
    assert_eq!(manifest.format, 5);
    let cfg = Config::default();
    unsafe {
        for (w, h) in [(960, 540), (3440, 1440)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = Window(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            r.layers = r.prepare_layers(&package, |_, _, _, _| {}).unwrap();
            assert!(
                r.layers.multi_depth
                    && (0..4)
                        .all(|i| r.layers.depth_at(i).is_some()
                            && r.layers.depth_view_at(i).is_some())
            );
            let mut total_hits = 0;
            for (preset, label) in [
                (13, "autumn"),
                (3, "spring"),
                (2, "light-rain"),
                (12, "rain"),
                (16, "winter-blizzard-50"),
            ] {
                if std::env::var("ATMOSPHERE_QA_ONLY").is_ok_and(|v| v != label) {
                    continue;
                }
                let scene = Scene::preset(preset);
                let mut sim = Simulation::default();
                r.reset_weather_for_scene();
                let mut times = vec![];
                let mut max_depth = 0;
                let mut capture_at = None;
                for step in 0..if std::env::var("ATMOSPHERE_QA_GROUND").is_ok() && preset == 3 {
                    5400
                } else if preset == 13 || preset == 3 {
                    1800
                } else {
                    360
                } {
                    sim.tick(&scene, &cfg, if step == 0 { 0. } else { 1. / 30. });
                    let mut p = sim.params;
                    p[2] = sim.elapsed as f32;
                    p[22] = -1.;
                    if preset == 16 {
                        assert_eq!(p[11], 0.5);
                        assert_eq!(pack::depth_anchor_mix(p[11], true), Some((2, 2, 0.)));
                    }
                    if step % 6 == 0 {
                        if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                            times.push(ms);
                        }
                    } else {
                        r.draw(p, false).unwrap();
                    }
                    assert!(r.weather.depths.len() == r.weather.batch.len());
                    let expected = if preset == 16 { 2 } else { 0 };
                    assert_eq!(
                        r.weather.qa_depth_binding().0,
                        Some(r.layers.depth_at(expected).unwrap().identity())
                    );
                    assert_eq!(r.weather.qa_depth_binding().1, Some(expected as u8));
                    max_depth = max_depth.max(r.weather.depths.iter().filter(|&&z| z > 0.).count());
                    assert!(r.depth_stats().2 <= 32);
                    if capture_at.is_none()
                        && (if std::env::var("ATMOSPHERE_QA_GROUND").is_ok()
                            && (preset == 3 || preset == 13)
                        {
                            r.weather.depth_contact_samples().iter().any(|c| c.2 == 2)
                        } else {
                            r.depth_stats().0 > 0
                        })
                    {
                        capture_at = Some(step);
                    }
                    if let Some(first) = capture_at
                        && (step == first || step == first + 8 || step == first + 20)
                        && let Some(dir) = &output
                    {
                        std::fs::write(
                            dir.join(format!("snow-anchors-{w}x{h}-{label}-contact-{step}.rgba")),
                            r.capture_rgba8().unwrap(),
                        )
                        .unwrap();
                        let contacts = r.weather.depth_contact_samples();
                        let map = r.layers.depth_at(expected).unwrap();
                        let projected = contacts
                            .into_iter()
                            .filter_map(|(g, i, c, age, pos)| {
                                map.project(pos).map(|v| {
                                    (
                                        g,
                                        i,
                                        c,
                                        age,
                                        crate::depth::DepthMap::uv_to_screen(
                                            [v[0], v[1]],
                                            [w as f32, h as f32],
                                        ),
                                        v[2],
                                    )
                                })
                            })
                            .collect::<Vec<_>>();
                        println!("CAPTURE {w}x{h} {label} {step} {:?}", projected);
                    }
                }
                assert!(max_depth > 0);
                assert!(!times.is_empty());
                times.sort_by(f64::total_cmp);
                total_hits += r.depth_stats().0;
                println!(
                    "HIT_CLASSES {w}x{h} {label} {:?}",
                    r.weather.depth_hit_classes()
                );
                println!(
                    "SNOW_ANCHOR_GPU {w}x{h} {label} snow={} depth_sprites={max_depth} contact={:?} GPU p50={:.4} p95={:.4} ms",
                    sim.params[11],
                    r.depth_stats(),
                    times[times.len() / 2],
                    times[times.len() * 95 / 100]
                );
                if let Some(dir) = &output {
                    std::fs::write(
                        dir.join(format!("snow-anchors-{w}x{h}-{label}.rgba")),
                        r.capture_rgba8().unwrap(),
                    )
                    .unwrap();
                }
            }
            assert!(total_hits > 0);
            // Real model-driven transition: snow cover blend keeps actual visibility,
            // while the primary real contact must be confirmed by the other actual map.
            r.reset_weather_for_scene();
            let mut sim = Simulation::default();
            let mut mixed = 0;
            let mut seen_pair = [false; 4];
            for step in 0..120 {
                sim.tick(
                    &Scene::preset(if step < 10 { 13 } else { 16 }),
                    &cfg,
                    1. / 30.,
                );
                let mut p = sim.params;
                p[2] = sim.elapsed as f32;
                p[22] = -1.;
                let (a, b, mix) = pack::depth_anchor_mix(p[11], true).unwrap();
                r.draw(p, false).unwrap();
                if a != b && mix > 0.000001 && mix < 1. - 0.000001 {
                    mixed += 1;
                    seen_pair[a] = true;
                    let (primary, secondary) = pack::depth_contact_pair(a, b, mix, true, true);
                    assert_eq!(r.weather.qa_depth_binding().1, primary.map(|x| x as u8));
                    assert_eq!(
                        r.weather.qa_depth_binding().2,
                        secondary
                            .and_then(|x| r.layers.depth_at(x))
                            .map(|map| map.identity())
                    );
                    assert!(r.depth_stats().2 <= 32);
                    assert!(r.weather.depths.iter().any(|&z| z > 0.));
                }
                if [30, 60, 119].contains(&step)
                    && let Some(dir) = &output
                {
                    std::fs::write(
                        dir.join(format!("snow-anchors-{w}x{h}-transition-{step}.rgba")),
                        r.capture_rgba8().unwrap(),
                    )
                    .unwrap();
                }
            }
            assert!(mixed > 0 && seen_pair[0] && seen_pair[1]);
            println!(
                "SNOW_ANCHOR_TRANSITION {w}x{h} mixed_frames={mixed} pair_starts={seen_pair:?} end_snow={}",
                sim.params[11]
            );
            // No old depth resource/physics may survive a true scene switch.
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r
                .prepare_layers(&pack::legacy_lighthouse_format4(), |_, _, _, _| {})
                .unwrap();
            assert!(
                !r.layers.multi_depth && (1..4).all(|i| r.layers.depth_view_at(i).is_none())
            );
            let mut sim = Simulation::default();
            sim.tick(&Scene::preset(16), &cfg, 0.);
            r.draw(sim.params, false).unwrap();
            assert!(r.weather.depths.is_empty() && r.depth_stats() == (0, 0, 0));
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(pack::BUILTIN, |_, _, _, _| {}).unwrap();
            assert!(
                !r.layers.any_depth() && (1..4).all(|i| r.layers.depth_view_at(i).is_none())
            );
            // The 2D mountain has twelve authored winter backgrounds but no geometry.
            let mut frames = std::collections::HashSet::new();
            for light in ["day", "cloud", "night"] {
                for (stage, amount) in [0., 0.25, 0.5, 1.].into_iter().enumerate() {
                    let mut p = [0.; 32];
                    p[0] = (light == "cloud") as u8 as f32;
                    p[3] = 1.;
                    p[7] = 1.;
                    p[8] = (light == "night") as u8 as f32;
                    p[11] = amount;
                    p[22] = -1.;
                    r.draw(p, false).unwrap();
                    let pixels = r.capture_rgba8().unwrap();
                    assert!(frames.insert(crc32fast::hash(&pixels)), "{light} {stage}");
                    if let Some(dir) = &output {
                        std::fs::write(
                            dir.join(format!("mountain-{w}x{h}-{light}-{stage}.rgba")),
                            pixels,
                        )
                        .unwrap();
                    }
                }
            }
            r.draw(sim.params, false).unwrap();
            assert!(r.weather.depths.is_empty());
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(&package, |_, _, _, _| {}).unwrap();
            r.draw(sim.params, false).unwrap();
            assert!(r.weather.depths.iter().any(|&z| z > 0.));
            assert_eq!(r.weather.qa_depth_binding().1, Some(2));
            assert_eq!(r.depth_stats(), (0, 0, 0));
        }
    }
}

#[test]
#[ignore = "Actual D3D11 window required; hidden QA only, no desktop/config changes"]
fn rendered_ambient_sky_and_ripple() {
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Window(windows_sys::Win32::Foundation::HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    unsafe {
        let out = std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").map(PathBuf::from);
        for (w, h) in [(960, 540), (3440, 1440)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = Window(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            r.layers = r.prepare_layers(pack::LIGHTHOUSE, |_, _, _, _| {}).unwrap();
            assert!(r.layers.multi_depth);
            for mode in ["summer-night", "daylight", "rainbow", "snow-moon"] {
                r.reset_weather_for_scene();
                let mut p = [0.; 32];
                p[3] = 1.;
                p[4] = 1.;
                p[14] = 0.25;
                p[25] = 1.;
                p[22] = -1.;
                match mode {
                    "summer-night" | "snow-moon" => {
                        p[8] = 1.;
                        p[18] = 0.65;
                        p[19] = 0.20;
                        p[20] = 0.76;
                        if mode == "summer-night" {
                            p[30] = 1.;
                        } else {
                            p[11] = 1.;
                            p[7] = 1.;
                        }
                    }
                    "rainbow" => {
                        p[23] = 0.92;
                        p[28] = 0.2;
                    }
                    _ => {
                        p[28] = 0.18;
                    }
                }
                let mut times = Vec::new();
                let mut max_air = 0;
                for n in 0..48 {
                    p[2] = n as f32 / 30.;
                    if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                        times.push(ms);
                    }
                    assert_eq!(r.weather.batch.len(), r.weather.depths.len());
                    let mut count = 0;
                    for (s, z) in r.weather.batch.iter().zip(&r.weather.depths) {
                        if matches!(s[5] as i32, -7 | -8) && s[6] > 0.001 {
                            assert!(*z > 0.);
                            count += 1;
                        }
                        if matches!(s[5] as i32, -6 | -11 | -12) {
                            assert_eq!(*z, -1.);
                        }
                    }
                    max_air = max_air.max(count);
                }
                if matches!(mode, "summer-night" | "daylight") {
                    assert!(max_air > 0);
                }
                assert_eq!(r.depth_stats(), (0, 0, 0));
                assert!(!times.is_empty());
                times.sort_by(f64::total_cmp);
                let data = r.capture_rgba8().unwrap();
                assert_eq!(data.len(), w as usize * h as usize * 4);
                if let Some(ref dir) = out {
                    std::fs::write(dir.join(format!("{mode}-{w}x{h}.rgba")), data).unwrap();
                }
                println!(
                    "AMBIENT_GPU {mode} {w}x{h} max_air={max_air} p50={:.4} p95={:.4}ms",
                    times[times.len() / 2],
                    times[(times.len() * 95 / 100).min(times.len() - 1)]
                );
            }
            // With no moon or sunlight, humidity alone must not paint a haze.
            r.reset_weather_for_scene();
            let mut clear = [0.; 32];
            clear[4] = 1.;
            clear[8] = 1.;
            clear[22] = -1.;
            r.draw(clear, false).unwrap();
            let dry = r.capture_rgba8().unwrap();
            clear[10] = 1.;
            r.draw(clear, false).unwrap();
            assert!(dry == r.capture_rgba8().unwrap());
            clear[29] = 0.55;
            r.draw(clear, false).unwrap();
            assert!(dry != r.capture_rgba8().unwrap());

            // Put the dark portion of a crescent over an actual bright star.
            // Its entire interior should be stable even when that star twinkles.
            r.reset_weather_for_scene();
            let mut p = [0.; 32];
            p[4] = 1.;
            p[8] = 1.;
            p[22] = -1.;
            r.draw(p, false).unwrap();
            let star = *r
                .weather
                .batch
                .iter()
                .filter(|s| {
                    s[5] == -6.
                        && s[0] > 0.4 * w as f32
                        && s[0] < 0.95 * w as f32
                        && s[1] > 0.04 * h as f32
                        && s[1] < 0.27 * h as f32
                })
                .max_by(|a, b| a[6].total_cmp(&b[6]))
                .unwrap();
            p[18] = star[0] / w as f32;
            p[19] = star[1] / h as f32;
            p[20] = 0.17;
            let mut center = None;
            for i in 0..6 {
                p[2] = i as f32 * 0.6;
                r.draw(p, false).unwrap();
                let pixels = r.capture_rgba8().unwrap();
                let idx = 4 * (star[1] as usize * w as usize + star[0] as usize);
                let rgb = &pixels[idx..idx + 3];
                assert!(rgb.iter().all(|c| *c < 90));
                assert_eq!(center.get_or_insert_with(|| rgb.to_vec()).as_slice(), rgb);
            }
            p[12] = 2.;
            p[28] = 0.55;
            p[18] = 0.65;
            p[19] = 0.2;
            p[20] = 0.76;
            r.draw(p, false).unwrap();
            if let Some(ref dir) = out {
                std::fs::write(
                    dir.join(format!("cloudy-night-{w}x{h}.rgba")),
                    r.capture_rgba8().unwrap(),
                )
                .unwrap();
            }
            // Exercise the actual named presets as well as the isolated effects.
            if w == 960 {
                let video = std::env::var_os("ATMOSPHERE_QA_VIDEO").is_some();
                for (id, label) in [
                    (4, "quarter"),
                    (9, "flies"),
                    (14, "full"),
                    (15, "sunrise"),
                    (10, "frost"),
                    (17, "fog"),
                    (8, "after-rain"),
                    (7, "thunder"),
                    (3, "petals"),
                    (13, "leaves"),
                    (16, "blizzard"),
                ] {
                    r.reset_weather_for_scene();
                    let mut sim = crate::Simulation::default();
                    let sc = crate::Scene::preset(id);
                    sim.tick(&sc, &crate::Config::default(), 0.);
                    let mut p = sim.params;
                    p[22] = -1.;
                    let last = if id == 7 { 211 } else { 64 };
                    let mut clip = out
                        .as_ref()
                        .filter(|_| video && matches!(id, 9 | 17 | 7 | 3 | 13 | 16))
                        .map(|dir| {
                            std::fs::File::create(dir.join(format!("{label}-{w}x{h}.raw"))).unwrap()
                        });
                    let start = if id == 7 { 150 } else { 0 };
                    let end = if clip.is_some() { start + 119 } else { last };
                    let mut peak = 0.0_f32;
                    for i in 0..=end {
                        p[2] = i as f32 / 30.;
                        r.draw(p, false).unwrap();
                        peak = peak.max(r.last_flash);
                        if i >= start
                            && let Some(file) = clip.as_mut()
                        {
                            std::io::Write::write_all(file, &r.capture_rgba8().unwrap()).unwrap();
                        }
                        if i == last
                            && let Some(ref dir) = out
                        {
                            std::fs::write(
                                dir.join(format!("{label}-{w}x{h}.rgba")),
                                r.capture_rgba8().unwrap(),
                            )
                            .unwrap();
                        }
                        if (id == 7 && i == 209 || id == 17 && i == 1)
                            && let Some(ref dir) = out
                        {
                            std::fs::write(
                                dir.join(format!("{label}-before-{w}x{h}.rgba")),
                                r.capture_rgba8().unwrap(),
                            )
                            .unwrap();
                        }
                    }
                    if id == 7 {
                        assert!(peak > 0.05);
                    }
                    if id == 9 {
                        assert!(r.weather.batch.iter().any(|s| s[5] == -7. && s[6] > 0.2));
                    }
                }
            }
            // Natural rainfall through the same format5 renderer, not target coordinates.
            r.reset_weather_for_scene();
            let mut ring_frames = 0;
            for n in 0..300 {
                let p = crate::depth_demo_params("rain", n as f32 / 30.);
                r.draw(p, false).unwrap();
                let rings = r
                    .weather
                    .batch
                    .iter()
                    .zip(&r.weather.depths)
                    .filter(|(s, _)| s[5] == -5. && s[6] > 0.)
                    .collect::<Vec<_>>();
                assert!(rings.iter().all(|(_, z)| **z > 0.));
                if !rings.is_empty() {
                    ring_frames += 1;
                    if ring_frames == 1
                        && let Some(ref dir) = out
                    {
                        std::fs::write(
                            dir.join(format!("rain-ripple-{w}x{h}.rgba")),
                            r.capture_rgba8().unwrap(),
                        )
                        .unwrap();
                    }
                }
            }
            println!(
                "AMBIENT_GPU rain {w}x{h} true ring frames={ring_frames} contacts={:?}",
                r.depth_stats()
            );
            // Old 2-D package still renders original ambient effects without fake depth.
            r.pipeline
                .as_mut()
                .unwrap()
                .ctx
                .PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(pack::BUILTIN, |_, _, _, _| {}).unwrap();
            let mut p = [0.; 32];
            p[8] = 1.;
            p[30] = 1.;
            p[22] = -1.;
            r.draw(p, false).unwrap();
            assert!(r.weather.depths.is_empty());
            assert!(r.weather.batch.iter().any(|s| s[5] == -7.));
            if let Some(ref dir) = out {
                std::fs::write(
                    dir.join(format!("legacy-night-{w}x{h}.rgba")),
                    r.capture_rgba8().unwrap(),
                )
                .unwrap();
            }
        }
    }
}

#[test]
#[ignore = "Actual embedded meadow + hidden D3D11; no live settings or weather requests"]
fn alpine_meadow_render_all_modes_and_optics() {
    use crate::{
        depth::DepthMap,
        model::{Config, Scene, Simulation},
        weather::{City, Forecast},
    };
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct QaWindow(windows_sys::Win32::Foundation::HWND);
    impl Drop for QaWindow {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    let data = pack::ALPINE_MEADOW;
    let (m, parts) = pack::parse(&data).unwrap();
    assert_eq!((m.format, m.id.as_str()), (5, "alpine-meadow"));
    let out = PathBuf::from(std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").unwrap());
    assert!(out.is_dir());
    let (mw, mh, sky0) = pack::decode(parts[pack::SKY], true).unwrap();
    let (sw, sh, sky1) = pack::decode(parts[pack::SNOW_SKY], true).unwrap();
    assert_eq!((mw, mh), (sw, sh));
    // A real cache-shaped forecast exercises the live model path offline. It is
    // a controlled QA fixture, NOT an actual Open-Meteo observation.
    let city = City {
        name: "R31 QA fixture".into(),
        latitude: 43.,
        longitude: 87.,
        timezone: "Asia/Shanghai".into(),
    };
    let cfg = Config {
        city: Some(city.clone()),
        cache: Some(Forecast {
            city,
            at: chrono::Utc::now().timestamp(),
            offset: 8 * 3600,
            kind: 6,
            depth: 0.25,
            residue: 0.3,
            rainbow: 0.,
            temp: 11.,
            air: Some([82., 18., 90., 8000.]),
            daylight: Some([360., 1080.]),
            history: Vec::new(),
            history_attempted: false,
        }),
        disable_accent_sync: true,
        disable_update_check: true,
        ..Default::default()
    };
    unsafe {
        for (w, h) in [(960u32, 540u32), (3440u32, 1440u32)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = QaWindow(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            r.layers = r.prepare_layers(&data, |_, _, _, _| {}).unwrap();
            let maps: [std::sync::Arc<DepthMap>; 4] =
                std::array::from_fn(|i| r.layers.depth_at(i).unwrap());
            assert!(r.layers.multi_depth && (0..4).all(|i| r.layers.depth_view_at(i).is_some()));
            for map in &maps {
                assert!(
                    !map.semantic.contains(&4),
                    "alpine has no authored water surface"
                );
            }
            let clear_scale = maps[0].particle_scale();
            let viewport = [w as f32, h as f32];
            let capture = |r: &Renderer, name: &str| {
                let rgba = r.capture_rgba8().unwrap();
                assert_eq!(rgba.len(), w as usize * h as usize * 4);
                std::fs::write(out.join(format!("r31-{w}x{h}-{name}.rgba")), &rgba).unwrap();
                rgba
            };
            let sky_neighborhood = |u: f32, v: f32, snow: f32| -> (u8, u8) {
                let x = (u * mw as f32 - 0.5).floor() as i32;
                let y = (v * mh as f32 - 0.5).floor() as i32;
                let mut lo = 255u8;
                let mut hi = 0u8;
                // More conservative than actual bilinear samples: exclude edge pixels.
                for j in -1..=2 {
                    for i in -1..=2 {
                        let xi = (x + i).clamp(0, mw as i32 - 1);
                        let yi = (y + j).clamp(0, mh as i32 - 1);
                        let k = (yi as usize * mw as usize + xi as usize) * 4;
                        let s = if snow >= 1. {
                            sky1[k]
                        } else if snow > 0. {
                            sky0[k].min(sky1[k])
                        } else {
                            sky0[k]
                        };
                        lo = lo.min(s);
                        hi = hi.max(s);
                    }
                }
                (lo, hi)
            };
            let bind = |r: &Renderer, amount: f32| {
                let (a, b, mix) = pack::depth_anchor_mix(amount, true).unwrap();
                let (p, s) = pack::depth_contact_pair(a, b, mix, true, true);
                assert_eq!(r.weather.qa_depth_binding().1, p.map(|i| i as u8));
                assert_eq!(
                    r.weather.qa_depth_binding().0,
                    p.map(|i| maps[i].identity())
                );
                assert_eq!(
                    r.weather.qa_depth_binding().2,
                    s.map(|i| maps[i].identity())
                );
                assert_eq!(r.weather.batch.len(), r.weather.depths.len());
                assert!(r.depth_stats().2 <= 32);
            };
            // Actual world depth codes of sprite centres; approximate visibility is
            // conservative nearest-centre sample, not rendered per-pixel area.
            // Bins match scene-scale particle distribution: 0..6,6..30,30+ metres
            // at scale 1, and report physical scene-space range separately.
            let mut bins = [[0u64; 2]; 3];
            let mut range = [f32::INFINITY, 0.];
            let mut measure = |r: &Renderer, amount: f32| {
                let (a, b, _) = pack::depth_anchor_mix(amount, true).unwrap();
                for (s, d) in r.weather.batch.iter().zip(&r.weather.depths) {
                    if s[6] <= 0.001 {
                        continue;
                    }
                    assert_ne!(
                        s[5], -5.,
                        "waterless alpine must never render a fake water ring"
                    );
                    if *d <= 0. || !matches!(s[5] as i32, -1 | -2 | -3 | -7 | -8 | -9 | -10) {
                        continue;
                    }
                    let q = (*d * 65535.).round().clamp(0., 65534.) as u16;
                    let z = maps[0].decode(q).unwrap();
                    range[0] = range[0].min(z);
                    range[1] = range[1].max(z);
                    let relative = z / clear_scale;
                    let ix = if relative < 6. {
                        0
                    } else if relative < 30. {
                        1
                    } else {
                        2
                    };
                    let [u, v] = DepthMap::screen_to_uv([s[0], s[1]], r.viewport);
                    if s[0] < 0. || s[1] < 0. || s[0] >= r.viewport[0] || s[1] >= r.viewport[1] {
                        continue;
                    }
                    bins[ix][0] += 1;
                    let visible = |map: &DepthMap| {
                        let x = (u * map.width as f32)
                            .floor()
                            .clamp(0., map.width as f32 - 1.)
                            as usize;
                        let y = (v * map.height as f32)
                            .floor()
                            .clamp(0., map.height as f32 - 1.)
                            as usize;
                        let q2 = map.codes[y * map.width as usize + x];
                        q2 == 65535 || *d <= q2 as f32 / 65535. + 0.0003
                    };
                    if visible(&maps[a])
                        || visible(&maps[b])
                        || sky_neighborhood(u, v, amount).1 > 0
                    {
                        bins[ix][1] += 1;
                    }
                }
            };
            // Four actual Model Simulation modes, not hand-authored shader data.
            // Use explicit rain in flow/random to reliably exercise same particles;
            // additionally allow natural automatic random/flow for 12s, with no
            // assertions of a particular forecast or deterministic random season.
            for (mode, label, forced, steps) in [
                (0, "realtime-fixture", 0, 240),
                (1, "flow-rain", 7, 600),
                (2, "fixed-rain", 7, 240),
                (3, "random-rain", 7, 240),
                (1, "flow-auto", 0, 180),
                (3, "random-auto", 0, 180),
            ] {
                r.reset_weather_for_scene();
                let mut sim = Simulation::default();
                let mut scene = Scene {
                    package: m.id.clone(),
                    mode,
                    kind: forced,
                    hour: Some(12.),
                    day: if mode == 1 {
                        60
                    } else if mode == 3 {
                        3
                    } else {
                        0
                    },
                    ..Default::default()
                };
                if mode == 2 {
                    scene.season = 1;
                }
                let mut active = 0usize;
                let mut times = Vec::new();
                let mut cpu = Vec::new();
                let mut kinds = std::collections::BTreeSet::new();
                for step in 0..steps {
                    let start = std::time::Instant::now();
                    sim.tick(&scene, &cfg, if step == 0 { 0. } else { 0.1 });
                    let mut p = sim.params;
                    p[2] = sim.elapsed as f32;
                    p[22] = -1.;
                    kinds.insert(p[12] as u8);
                    if step % 12 == 0 {
                        if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                            times.push(ms);
                        }
                        cpu.push(start.elapsed().as_secs_f64() * 1000.);
                        measure(&r, p[11]);
                    } else {
                        r.draw(p, false).unwrap();
                    }
                    bind(&r, p[11]);
                    active = active.max(r.weather.depths.iter().filter(|&&x| x > 0.).count());
                    assert!(!r.weather.batch.iter().any(|s| s[5] == -5. && s[6] > 0.001));
                }
                if label != "flow-auto" && label != "random-auto" {
                    assert!(active > 0);
                }
                assert!(!times.is_empty());
                times.sort_by(f64::total_cmp);
                cpu.sort_by(f64::total_cmp);
                println!(
                    "R31_MODE {w}x{h} {label} kinds={kinds:?} peak_sprites={active} contacts={:?} gpu_p50={:.4} gpu_p95={:.4} timed_submit_wait_ms_p95={:.4}",
                    r.depth_stats(),
                    times[times.len() / 2],
                    times[times.len() * 95 / 100],
                    cpu[cpu.len() * 95 / 100]
                );
                capture(&r, label);
            }
            // Exact 0/25/50/75/100 rendered in both orderings with identical frame
            // seed/time. Reversed snow interpolation must produce identical bytes.
            let base = || {
                let mut p = [0.; 32];
                p[3] = 1.;
                p[4] = 1.;
                p[14] = 0.25;
                p[25] = 1.;
                p[22] = -1.;
                p
            };
            let mut snow_hash = [0u32; 5];
            for direction in [false, true] {
                for n in 0..5 {
                    let i = if direction { 4 - n } else { n };
                    let mut p = base();
                    p[4] = 0.;
                    p[7] = 1.; // real winter bare substrate even at exactly zero snow
                    p[11] = i as f32 / 4.;
                    r.reset_weather_for_scene();
                    r.draw(p, false).unwrap();
                    bind(&r, p[11]);
                    let rgba = r.capture_rgba8().unwrap();
                    let hash = crc32fast::hash(&rgba);
                    if !direction {
                        snow_hash[i] = hash;
                        std::fs::write(out.join(format!("r31-{w}x{h}-snow-{}.rgba", i * 25)), rgba)
                            .unwrap();
                    } else {
                        assert_eq!(
                            snow_hash[i], hash,
                            "snow amount must be independent of order at fixed time"
                        );
                    }
                }
            }
            assert!(snow_hash.windows(2).all(|x| x[0] != x[1]));
            println!("R31_SNOW_REVERSIBLE {w}x{h} {snow_hash:?}");
            // Actual active-snow continuous forward/reverse depth transitions.
            r.reset_weather_for_scene();
            for step in 0..=240 {
                let amount = if step <= 120 {
                    step as f32 / 120.
                } else {
                    (240 - step) as f32 / 120.
                };
                let mut p = base();
                p[2] = step as f32 / 30.;
                p[11] = amount;
                p[12] = 10.;
                p[13] = 2.;
                r.draw(p, false).unwrap();
                bind(&r, amount);
                if step % 30 == 0 {
                    measure(&r, amount);
                }
                assert!(r.weather.depths.iter().any(|&z| z > 0.));
            }
            println!("R31_SNOW_ACTIVE {w}x{h} contacts={:?}", r.depth_stats());
            // A/B actual capture of moon and rainbow. Sample real full-resolution
            // sky masks using the same Windows Fill crop as the shader.
            let optical_diff = |a: &[u8], b: &[u8], amount: f32| {
                let mut clear = 0u64;
                let mut opaque_changed = 0u64;
                let mut sky_changed = 0u64;
                let mut edge_changed = 0u64;
                for y in 0..h {
                    for x in 0..w {
                        let i = (y as usize * w as usize + x as usize) * 4;
                        let [u, v] =
                            DepthMap::screen_to_uv([x as f32 + 0.5, y as f32 + 0.5], viewport);
                        let (lo, hi) = sky_neighborhood(u, v, amount);
                        let diff = a[i..i + 3]
                            .iter()
                            .zip(&b[i..i + 3])
                            .map(|(&a, &b)| a.abs_diff(b))
                            .max()
                            .unwrap();
                        if hi == 0 {
                            clear += 1;
                            if diff > 1 {
                                opaque_changed += 1;
                            }
                        } else if lo == 255 {
                            if diff > 1 {
                                sky_changed += 1;
                            }
                        } else if diff > 1 {
                            edge_changed += 1;
                        }
                    }
                }
                assert!(
                    clear > 0 && opaque_changed == 0,
                    "celestial effect leaked onto fully opaque scene: {opaque_changed}"
                );
                (sky_changed, edge_changed, clear)
            };
            for amount in [0., 1.] {
                let mut moon = base();
                moon[8] = 1.;
                moon[11] = amount;
                moon[25] = 0.;
                // Find a fully visible sky sample in actual cropped image; the
                // test does not assume a hard-coded skyline height.
                let pos = (8..92)
                    .flat_map(|y| (10..90).map(move |x| [x as f32 / 100., y as f32 / 100.]))
                    .find(|p| {
                        let [u, v] =
                            DepthMap::screen_to_uv([p[0] * w as f32, p[1] * h as f32], viewport);
                        sky_neighborhood(u, v, amount).0 == 255
                    })
                    .expect("visible sky in accepted composition");
                moon[18] = pos[0];
                moon[19] = pos[1];
                r.reset_weather_for_scene();
                r.draw(moon, false).unwrap();
                let a = r.capture_rgba8().unwrap();
                moon[20] = 0.76;
                r.reset_weather_for_scene();
                r.draw(moon, false).unwrap();
                let b = capture(
                    &r,
                    if amount == 0. {
                        "moon-clear"
                    } else {
                        "moon-snow"
                    },
                );
                let result = optical_diff(&a, &b, amount);
                assert!(result.0 > 0, "moon not visible");
                println!(
                    "R31_MOON_MASK {w}x{h} amount={amount} sky/edge_changed={}/{} opaque_unchanged={}",
                    result.0, result.1, result.2
                );
            }
            let mut p = base();
            r.reset_weather_for_scene();
            r.draw(p, false).unwrap();
            let a = r.capture_rgba8().unwrap();
            p[23] = 0.92;
            r.reset_weather_for_scene();
            r.draw(p, false).unwrap();
            let b = capture(&r, "rainbow");
            let result = optical_diff(&a, &b, 0.);
            println!(
                "R31_RAINBOW_MASK {w}x{h} sky/edge_changed={}/{} opaque_unchanged={} (zero visible arc is possible behind high mountains)",
                result.0, result.1, result.2
            );
            // Genuine sky/unbound, air depth and meteor scheduling.
            for (night, label) in [(false, "day-air"), (true, "night-firefly-meteor")] {
                r.reset_weather_for_scene();
                let mut p = base();
                if night {
                    p[8] = 1.;
                    p[25] = 0.;
                    p[30] = 1.;
                    p[18] = 0.65;
                    p[19] = 0.2;
                    p[20] = 0.76;
                } else {
                    p[28] = 0.18;
                }
                let mut air = 0usize;
                let mut stars = 0usize;
                let mut meteor = 0usize;
                for n in 0..if night { 650 } else { 60 } {
                    p[2] = n as f32 / 20.;
                    r.draw(p, false).unwrap();
                    let mut count = 0;
                    for (s, d) in r.weather.batch.iter().zip(&r.weather.depths) {
                        if s[6] <= 0.001 {
                            continue;
                        }
                        match s[5] as i32 {
                            -7 | -8 => {
                                assert!(*d > 0.);
                                count += 1;
                            }
                            -6 => {
                                assert_eq!(*d, -1.);
                                stars += 1;
                            }
                            -11 => {
                                assert_eq!(*d, -1.);
                                meteor += 1;
                            }
                            -12 => {
                                assert_eq!(*d, -1.);
                            }
                            -5 => panic!("fake water ring"),
                            _ => {}
                        }
                    }
                    air = air.max(count);
                    if n % 20 == 0 {
                        measure(&r, 0.);
                    }
                    if night && meteor == 4 {
                        capture(&r, "meteor-frame");
                    }
                }
                if night {
                    assert!(
                        stars > 0 && meteor > 0,
                        "celestial pool/meteor not generated"
                    );
                } else {
                    assert!(air > 0, "day dust omitted");
                }
                // An alpine grass scene should have real fly habitat; if not, this
                // intentionally fails instead of silently substituting screen flies.
                assert!(air > 0, "no eligible 3D ambient habitat");
                assert_eq!(
                    r.depth_stats(),
                    (0, 0, 0),
                    "ambient/celestial effects should not create rain or leaf contacts"
                );
                println!(
                    "R31_AMBIENT_SKY {w}x{h} {label} peak_ambient={air} star_instances={stars} meteor_instances={meteor}"
                );
                capture(&r, label);
            }
            // Hidden-window D3D frame retention using the same per-monitor
            // gate as the production loop. Do not manipulate the user's desktop.
            // Staging readback captures the retained image, not a new draw/present.
            let screen = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            let running = crate::playback_reason(screen, None, false, false, 0);
            let blocked = crate::playback_reason(screen, Some(screen), false, false, 0);
            assert_ne!(running, blocked);
            let retained = r.capture_rgba8().unwrap();
            let before = r.weather.depths.clone();
            let mut submit_count = 0;
            for _ in 0..4 {
                if blocked == running {
                    r.draw(base(), false).unwrap();
                    submit_count += 1;
                }
                std::thread::sleep(std::time::Duration::from_millis(125));
            }
            assert_eq!(submit_count, 0);
            assert_eq!(before, r.weather.depths);
            assert_eq!(retained, r.capture_rgba8().unwrap());
            println!(
                "R31_FROZEN {w}x{h}: 500ms, 0 draw/present submissions, retained actual frame matches"
            );
            drop(measure);
            println!(
                "R31_DISTRIBUTION {w}x{h} scene_scale={clear_scale:.4} near_mid_far_sampled_screen_centres_total_possible={bins:?} physical_z_range_m={range:?} (nearest centre visibility proxy, not GPU pixel count)"
            );
            assert!(bins.iter().map(|b| b[0]).sum::<u64>() > 0);
            assert!(range[0].is_finite() && range[1] >= range[0]);
        }
    }
}

/// A/B the actual committed shader and textures using identical simulation
/// times, native backbuffer readback, and the real fixed presets. Test-only
/// filtering isolates RGB delta energy from each actual spatial particle band.
#[test]
#[ignore = "Real hidden D3D11 A/B and optional frame sequence; no wallpaper/config changes"]
fn spatial_distribution_native_gpu_ab() {
    use crate::model::{Config, Scene, Simulation};
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Window(windows_sys::Win32::Foundation::HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    fn delta(a: &[u8], b: &[u8]) -> (u64, u64) {
        let mut energy = 0u64;
        let mut pixels = 0u64;
        for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            let d = (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>();
            energy += d;
            pixels += u64::from(d >= 3);
        }
        (energy, pixels)
    }
    let out = PathBuf::from(std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").unwrap());
    assert!(out.is_dir());
    let video = std::env::var_os("ATMOSPHERE_QA_VIDEO").is_some();
    let native_crop = std::env::var_os("ATMOSPHERE_QA_NATIVE_CROP").is_some();
    let video_step = std::env::var("ATMOSPHERE_QA_VIDEO_STEP")
        .ok()
        .and_then(|x| x.parse::<usize>().ok())
        .unwrap_or(3)
        .clamp(1, 3);
    let video_mode = std::env::var("ATMOSPHERE_QA_VIDEO_MODE").unwrap_or_else(|_| "autumn".into());
    let cfg = Config::default();
    unsafe {
        for (w, h) in if video {
            if native_crop {
                vec![(3440, 1440)]
            } else {
                vec![(1720, 720)]
            }
        } else {
            vec![(1920, 1080), (3440, 1440)]
        } {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = Window(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            for (id, data) in [
                ("lighthouse", pack::LIGHTHOUSE),
                ("meadow", pack::ALPINE_MEADOW),
                ("legacy", pack::BUILTIN),
            ] {
                if video && id != "lighthouse" {
                    continue;
                }
                r.layers = r.prepare_layers(data, |_, _, _, _| {}).unwrap();
                let modes = if video {
                    match video_mode.as_str() {
                        "spring" => vec![(3, "spring")],
                        "rain" => vec![(12, "rain")],
                        "snow" => vec![(16, "snow")],
                        _ => vec![(13, "autumn")],
                    }
                } else if id == "legacy" {
                    vec![(13, "autumn")]
                } else {
                    vec![(3, "spring"), (13, "autumn"), (12, "rain"), (16, "snow")]
                };
                for (preset, mode) in modes {
                    let mut legacy_frame = None;
                    for spatial in [false, true] {
                        r.qa_spatial_override = Some(spatial);
                        r.qa_perceptual_override = Some(
                            std::env::var("ATMOSPHERE_QA_DENSITY")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(1),
                        );
                        r.qa_layer_filter = None;
                        r.reset_weather_for_scene();
                        r.weather.qa_seed(17);
                        let scene = Scene::preset(preset);
                        let mut sim = Simulation::default();
                        let mut times = Vec::new();
                        let mut sum_energy = [0u64; 3];
                        let mut sum_pixels = [0u64; 3];
                        let mut last_p = [0f32; 32];
                        let steps = if video { 360 } else { 360 };
                        for step in 0..steps {
                            sim.tick(&scene, &cfg, if step == 0 { 0. } else { 1. / 30. });
                            let mut p = sim.params;
                            p[2] = sim.elapsed as f32;
                            p[22] = -1.;
                            last_p = p;
                            if step % 24 == 0 {
                                if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                                    times.push(ms);
                                }
                            } else {
                                r.draw(p, false).unwrap();
                            }
                            if video && step % video_step == 0 {
                                let frame = r.capture_rgba8().unwrap();
                                let frame = if native_crop {
                                    // Actual native 3440x1440 backbuffer, unscaled
                                    // 1:1 crop of the lighthouse/adjacent sky. This
                                    // is only for clear viewing, not an emitter target.
                                    let (x0, y0, cw, ch) = (128usize, 0usize, 1280usize, 960usize);
                                    let mut crop = Vec::with_capacity(cw * ch * 4);
                                    for y in y0..y0 + ch {
                                        let offset = (y * w as usize + x0) * 4;
                                        crop.extend_from_slice(&frame[offset..offset + cw * 4]);
                                    }
                                    crop
                                } else {
                                    frame
                                };
                                std::fs::write(
                                    out.join(format!(
                                        "video-{}-{:04}.rgba",
                                        u8::from(spatial),
                                        step / video_step
                                    )),
                                    frame,
                                )
                                .unwrap();
                            }
                            if !video && step % 120 == 119 && id != "legacy" {
                                let full = r.capture_rgba8().unwrap();
                                std::fs::write(
                                    out.join(format!(
                                        "ab-{id}-{w}x{h}-{mode}-{}-{step}.rgba",
                                        u8::from(spatial)
                                    )),
                                    full,
                                )
                                .unwrap();
                                r.qa_layer_filter = Some(-1);
                                r.draw(p, false).unwrap();
                                let blank = r.capture_rgba8().unwrap();
                                for i in 0..3 {
                                    r.qa_layer_filter = Some(i as i8);
                                    r.draw(p, false).unwrap();
                                    let frame = r.capture_rgba8().unwrap();
                                    let (e, pixels) = delta(&frame, &blank);
                                    sum_energy[i] += e;
                                    sum_pixels[i] += pixels;
                                }
                                // Resume normal rendering; filtered constants never modify the simulation.
                                r.qa_layer_filter = None;
                                r.draw(p, false).unwrap();
                            }
                        }
                        assert!(!times.is_empty());
                        times.sort_by(f64::total_cmp);
                        let last = r.capture_rgba8().unwrap();
                        if id == "legacy" {
                            assert!(!r.weather.spatial_distribution && r.weather.depths.is_empty());
                            if let Some(old) = legacy_frame.take() {
                                assert_eq!(last, old, "old 2D changed");
                            } else {
                                legacy_frame = Some(last);
                            }
                        } else {
                            assert!(r.depth_stats().2 <= 32);
                            assert!(r.weather.depths.iter().any(|&z| z > 0.));
                        }
                        // No draw or present while paused; don't clear the actual backbuffer.
                        if !video && id != "legacy" && mode == "autumn" && spatial {
                            let frozen = r.capture_rgba8().unwrap();
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            assert_eq!(frozen, r.capture_rgba8().unwrap(), "frozen frame changed");
                            r.draw(last_p, false).unwrap();
                        }
                        println!(
                            "SPATIAL_GPU {id} {w}x{h} {mode} opt={} area_energy={sum_energy:?} pixel_count={sum_pixels:?} contacts={:?} p95_ms={:.4}",
                            u8::from(spatial),
                            r.depth_stats(),
                            times[times.len() * 95 / 100]
                        );
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "Runtime native D3D11 A/B uses external original shader bytecode"]
fn runtime_exact_shader_ab() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let dir = std::path::PathBuf::from(std::env::var_os("ATMOSPHERE_PERF_BASELINE").unwrap());
    let old_ps = std::fs::read(dir.join("ps")).unwrap();
    let old_sprite = std::fs::read(dir.join("spritePS")).unwrap();
    fn percentile(v: &mut [f64], p: f64) -> f64 {
        v.sort_by(f64::total_cmp);
        v[((v.len() as f64 * p).ceil() as usize).saturating_sub(1)]
    }
    unsafe {
        for (w, h) in [(960u32, 540u32), (3440, 1440)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert!(!hwnd.is_null());
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            let new_ps = r.pipeline.as_mut().unwrap().ps.clone();
            let new_sprite = r.pipeline.as_mut().unwrap().sprite_ps.clone();
            let mut ps = None;
            let mut sprite = None;
            r.pipeline
                .as_mut()
                .unwrap()
                .device
                .CreatePixelShader(&old_ps, None, Some(&mut ps))
                .unwrap();
            r.pipeline
                .as_mut()
                .unwrap()
                .device
                .CreatePixelShader(&old_sprite, None, Some(&mut sprite))
                .unwrap();
            for (id, data) in [
                ("mountain", pack::BUILTIN),
                ("lighthouse", pack::LIGHTHOUSE),
                ("alpine", pack::ALPINE_MEADOW),
            ] {
                r.reset_weather_for_scene();
                r.layers = r.prepare_layers(data, |_, _, _, _| {}).unwrap();
                for mode in [
                    "clear",
                    "spring",
                    "autumn",
                    "night",
                    "mist",
                    "rain",
                    "snow",
                    "transition",
                ] {
                    let mut states: [crate::particles::Weather; 2] =
                        std::array::from_fn(|_| Default::default());
                    let mut gpu: [Vec<f64>; 2] = Default::default();
                    let mut submit: [Vec<f64>; 2] = Default::default();
                    let mut max_diff = 0u8;
                    let mut different = 0usize;
                    let mut total = 0usize;
                    let mut exact_frames = 0usize;
                    let mut compared = 0usize;
                    let mut sums = 0u64;
                    for n in 0..48 {
                        let t = n as f32 / 30.;
                        let mut p = match mode {
                            "spring" | "autumn" | "rain" | "snow" => {
                                crate::depth_demo_params(mode, t)
                            }
                            _ => {
                                let mut p = [0.; 32];
                                p[4] = 1.;
                                p[25] = 1.;
                                p[13] = 2.;
                                p[14] = 0.25;
                                p
                            }
                        };
                        match mode {
                            "night" => {
                                p[8] = 1.;
                                p[20] = 0.65;
                                p[18] = 0.25;
                                p[19] = 0.3;
                                p[30] = 1.;
                                p[26] = 0.10;
                            }
                            "mist" => {
                                p[9] = 0.8;
                                p[12] = 4.;
                                p[27] = 0.4;
                            }
                            "snow" => {
                                p[11] = 0.5;
                                p[12] = 13.;
                                p[13] = 3.;
                                p[7] = 1.;
                            }
                            "transition" => {
                                p[4] = 0.;
                                p[5] = 0.38;
                                p[6] = 0.45;
                                p[7] = 0.8;
                                p[8] = 0.42;
                                p[9] = 0.35;
                                p[11] = 0.39;
                                p[12] = 7.;
                                p[13] = 2.;
                                p[24] = 0.6;
                                p[27] = 0.3;
                                p[28] = 0.42;
                                p[29] = 0.4;
                            }
                            "rain" => {
                                p[28] = 0.65;
                                p[29] = 0.30;
                            }
                            _ => {}
                        }
                        p[2] = t;
                        p[22] = -1.;
                        let capture = n == 0 || n == 24 || n == 47;
                        let mut frames: [Option<Vec<u8>>; 2] = [None, None];
                        for i in [n % 2, 1 - n % 2] {
                            std::mem::swap(&mut r.weather, &mut states[i]);
                            r.pipeline.as_mut().unwrap().ps = if i == 0 {
                                ps.as_ref().unwrap().clone()
                            } else {
                                new_ps.clone()
                            };
                            r.pipeline.as_mut().unwrap().sprite_ps = if i == 0 {
                                sprite.as_ref().unwrap().clone()
                            } else {
                                new_sprite.clone()
                            };
                            if n >= 8 && n % 2 == 0 {
                                if let Some(ms) = r.draw_timed(p, false).unwrap().1 {
                                    gpu[i].push(ms)
                                }
                            } else {
                                let start = std::time::Instant::now();
                                r.draw(p, false).unwrap();
                                if n >= 8 {
                                    submit[i].push(start.elapsed().as_secs_f64() * 1000.)
                                }
                            }
                            if capture {
                                frames[i] = Some(r.capture_rgba8().unwrap());
                            }
                            std::mem::swap(&mut r.weather, &mut states[i]);
                        }
                        if capture {
                            let a = frames[0].take().unwrap();
                            let b = frames[1].take().unwrap();
                            compared += 1;
                            if a == b {
                                exact_frames += 1;
                            }
                            for (&x, &y) in a.iter().zip(&b) {
                                let d = x.abs_diff(y);
                                max_diff = max_diff.max(d);
                                different += usize::from(d > 0);
                                sums += d as u64;
                                total += 1;
                            }
                        }
                    }
                    println!(
                        "PERF_SHADER {id} {w}x{h} {mode} exact={exact_frames}/{compared} max={max_diff} changed={different}/{total} mae={:.7} gpu50={:.5}->{:.5} gpu95={:.5}->{:.5} submit95={:.5}->{:.5}",
                        sums as f64 / total as f64,
                        percentile(&mut gpu[0], 0.5),
                        percentile(&mut gpu[1], 0.5),
                        percentile(&mut gpu[0], 0.95),
                        percentile(&mut gpu[1], 0.95),
                        percentile(&mut submit[0], 0.95),
                        percentile(&mut submit[1], 0.95)
                    );
                    assert!(max_diff == 0, "{id} {mode}: shader must match exactly");
                }
            }
            drop(r);
            DestroyWindow(hwnd);
        }
    }
}

#[test]
#[ignore = "Native hidden D3D11 freeze/reclaim/resume with actual application restore"]
fn runtime_freeze_reclaim_probe() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        for (grace, manual, system) in [
            (crate::GRACE_PAUSED, true, false),
            (crate::GRACE_SUSPENDED, false, true),
            (crate::GRACE_OCCLUDED, false, false),
        ] {
            let (w, h) = (3440u32, 1440u32);
            let window = |w, h| {
                CreateWindowExW(
                    0,
                    windows_sys::core::w!("STATIC"),
                    std::ptr::null(),
                    WS_POPUP,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            let hwnd = window(w, h);
            assert!(!hwnd.is_null());
            let r = Renderer::new(hwnd, w, h).unwrap();
            let mut screen = crate::Screen {
                h: hwnd,
                mon: crate::Monitor {
                    rect: windows_sys::Win32::Foundation::RECT {
                        left: 0,
                        top: 0,
                        right: w as i32,
                        bottom: h as i32,
                    },
                    id: "perf-hidden".into(),
                },
                gpu: r,
                thumbs: std::rc::Rc::default(),
                layers_changed: false,
                frames: 90,
                t: 1.5,
                last: None,
                quiet_since: None,
                restore_retry: None,
                reason: "QA".into(),
                sim: crate::Simulation::default(),
            };
            screen.apply(crate::ui::prepare_scene(&screen.gpu, pack::LIGHTHOUSE).unwrap());
            let sample = |r: &mut Renderer, n| {
                let mut p = crate::depth_demo_params("autumn", n as f32 / 60.);
                p[22] = -1.;
                r.draw(p, false).unwrap();
            };
            for n in 0..=90 {
                sample(&mut screen.gpu, n);
            }
            let expected = screen.gpu.capture_rgba8().unwrap();
            screen.gpu.reset_weather_for_scene();
            for n in 0..90 {
                sample(&mut screen.gpu, n);
            }
            let saved = screen.gpu.capture_rgba8().unwrap();
            let contact = screen.gpu.weather.qa_depth_binding();
            let key = screen.gpu.layers.source_key;
            assert!(screen.gpu.scene_resident() && key.0 > 0);
            let phase = |what: &str| {
                println!(
                    "FREEZE_PHASE {what} epoch_ms={}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis()
                )
            };
            phase("resident");
            let paused_at = Instant::now();
            let expires = paused_at + Duration::from_secs(grace);
            assert_eq!(
                screen.update_residency(paused_at, true, manual, system, true),
                Some(expires)
            );
            // Actual elapsed seconds, not an artificially advanced Instant.
            std::thread::sleep(
                expires
                    .saturating_duration_since(Instant::now())
                    .saturating_sub(Duration::from_secs(1)),
            );
            assert!(screen.gpu.scene_resident());
            assert_eq!(
                screen.update_residency(Instant::now(), true, manual, system, true),
                Some(expires)
            );
            assert_eq!(screen.gpu.capture_rgba8().unwrap(), saved);
            std::thread::sleep(
                expires.saturating_duration_since(Instant::now()) + Duration::from_millis(50),
            );
            // Active preview/load owner must prevent parking even after the deadline.
            assert!(
                screen
                    .update_residency(Instant::now(), true, manual, system, false)
                    .is_none()
            );
            assert!(screen.gpu.scene_resident());
            assert!(
                screen
                    .update_residency(Instant::now(), true, manual, system, true)
                    .is_none()
            );
            println!(
                "FREEZE_GRACE {grace}s elapsed={:.3}s",
                paused_at.elapsed().as_secs_f64()
            );
            assert!(!screen.gpu.scene_resident());
            assert_eq!(screen.gpu.layers.source_key, key);
            assert_eq!(screen.gpu.weather.qa_depth_binding(), contact);
            assert_eq!(screen.gpu.capture_rgba8().unwrap(), saved);
            assert!(screen.gpu.sleep(hwnd));
            assert_eq!(screen.gpu.device_key(), 0);
            assert_eq!(screen.gpu.still.as_ref().unwrap().rgba(), saved);
            phase("parked");
            std::thread::sleep(Duration::from_secs(4));
            let second = window(960, 540);
            let mut secondary = Renderer::new(second, 960, 540).unwrap();
            secondary.layers = secondary
                .prepare_layers(pack::BUILTIN, |_, _, _, _| {})
                .unwrap();
            sample(&mut secondary, 0);
            let sec_before = secondary.capture_rgba8().unwrap();
            let worker = crate::scene_loader::Worker::new();
            let now = Instant::now();
            screen.gpu.wake(hwnd, None).unwrap();
            assert_ne!(screen.gpu.device_key(), 0);
            let mut wake = crate::WakeLoad {
                index: 0,
                monitor: screen.mon.id.clone(),
                device: screen.gpu.device_key(),
                id: "lighthouse-coast".into(),
                frozen_water: false,
                session: worker.start(crate::scene_loader::Request::PackageFor {
                    id: "lighthouse-coast".into(),
                    frozen: false,
                    scene: Box::new(crate::Scene::preset(13)),
                    cfg: Box::default(),
                }),
                source: None,
                builder: None,
            };
            assert!(
                wake.valid(&screen, "lighthouse-coast", false) && !wake.valid(&screen, "", false)
            );
            let mut max_ms = 0.0f64;
            let mut count = 0;
            let mut frozen_checks = 0;
            loop {
                assert!(now.elapsed() < Duration::from_secs(20));
                let start = Instant::now();
                if let Some(scene) = wake.poll(std::slice::from_ref(&screen)).unwrap() {
                    assert_eq!(key, scene.0.source_key);
                    screen.restore(scene);
                    max_ms = max_ms.max(start.elapsed().as_secs_f64() * 1e3);
                    break;
                }
                max_ms = max_ms.max(start.elapsed().as_secs_f64() * 1e3);
                count += 1;
                if (count == 1 || count == 10) && frozen_checks < 2 {
                    assert_eq!(screen.gpu.still.as_ref().unwrap().rgba(), saved);
                    frozen_checks += 1;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            assert!(screen.gpu.scene_resident() && secondary.scene_resident());
            assert!(!wake.valid(&screen, "lighthouse-coast", false));
            assert_eq!(screen.gpu.still.as_ref().unwrap().rgba(), saved);
            assert_eq!(screen.gpu.weather.qa_depth_binding(), contact);
            assert_eq!(screen.frames, 90);
            assert_eq!(screen.t, 1.5);
            assert_eq!(secondary.capture_rgba8().unwrap(), sec_before);
            sample(&mut screen.gpu, 90);
            assert!(screen.gpu.still.is_none());
            let actual = screen.gpu.capture_rgba8().unwrap();
            assert_eq!(
                actual, expected,
                "resumed frame differs from uninterrupted rendering"
            );
            sample(&mut secondary, 1);
            assert_ne!(secondary.capture_rgba8().unwrap(), sec_before);
            println!(
                "FREEZE_RESULT still_crc={:08x} resumed_crc={:08x} expected_crc={:08x} async_ms={:.3} poll_max_ms={:.3} iterations={count} frozen_checks={frozen_checks} separate_device=pass",
                crc32fast::hash(&saved),
                crc32fast::hash(&actual),
                crc32fast::hash(&expected),
                now.elapsed().as_secs_f64() * 1e3,
                max_ms
            );
            phase("restored");
            std::thread::sleep(Duration::from_secs(3));
            drop(secondary);
            DestroyWindow(second);
            drop(screen);
        }
    }
}

#[test]
#[ignore = "Actual private format6 and original format5; hidden D3D11 windows"]
fn actual_format6_ice_particles_and_original_pixels() {
    use crate::model::{Config, Scene, Simulation};
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Window(windows_sys::Win32::Foundation::HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    let full = std::fs::read(std::env::var_os("ATMOSPHERE_PALACE_PACK").expect("format6")).unwrap();
    let old =
        std::fs::read(std::env::var_os("ATMOSPHERE_PALACE_ORIGINAL").expect("original format5"))
            .unwrap();
    let dir = PathBuf::from(std::env::var_os("ATMOSPHERE_DEPTH_QA_DIR").expect("isolated output"));
    assert!(dir.is_dir());
    let m = pack::parse(&full).unwrap().0;
    let cfg = Config::default();
    let city = m.location.as_ref();
    unsafe {
        for (w, h) in [(960, 540), (3440, 1440)] {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                w as i32,
                h as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let _window = Window(hwnd);
            let mut r = Renderer::new(hwnd, w, h).unwrap();
            let mut conditions = vec![];
            for pick in [1, 5, 10, 13, 15, 16, 17, 19] {
                let mut sim = Simulation::default();
                sim.tick_for(&Scene::preset(pick), &cfg, city, 0.);
                let mut p = sim.params;
                p[22] = -1.;
                conditions.push(p);
            }
            r.layers = r.prepare_layers(&old, |_, _, _, _| {}).unwrap();
            let mut reference = vec![];
            for &p in &conditions {
                r.reset_weather_for_scene();
                r.weather.qa_seed(17);
                r.draw(p, false).unwrap();
                reference.push(r.capture_rgba8().unwrap());
            }
            // Format6's primary content and shader path must be byte-identical,
            // including old snow depth/alpha and deterministic weather sprites.
            let start = std::time::Instant::now();
            r.layers = r.prepare_layers(&full, |_, _, _, _| {}).unwrap();
            println!(
                "FORMAT6_PRIMARY_LOAD {w}x{h} ms={:.1}",
                start.elapsed().as_secs_f64() * 1000.
            );
            assert!(r.layers.supports_frozen && !r.layers.frozen_water);
            for (&p, old_frame) in conditions.iter().zip(&reference) {
                r.reset_weather_for_scene();
                r.weather.qa_seed(17);
                r.draw(p, false).unwrap();
                assert!(
                    r.capture_rgba8().unwrap() == *old_frame,
                    "primary image changed"
                );
            }
            drop(reference);
            println!("FORMAT6_LEGACY_PIXEL_EXACT {w}x{h} fixed 8 roles");
            for ice in [false, true] {
                if ice {
                    let t = std::time::Instant::now();
                    r.layers = r
                        .prepare_layers_variant(&full, true, |_, _, _, _| {})
                        .unwrap();
                    println!(
                        "FORMAT6_ICE_LOAD {w}x{h} ms={:.1}",
                        t.elapsed().as_secs_f64() * 1000.
                    );
                    let mut p = conditions[0];
                    p[30] = 0.;
                    p[31] = 0.;
                    r.reset_weather_for_scene();
                    r.weather.qa_seed(17);
                    r.draw(p, false).unwrap();
                    let winter_frame = r.capture_rgba8().unwrap();
                    p[30] = 1.;
                    p[31] = 14.;
                    r.reset_weather_for_scene();
                    r.weather.qa_seed(17);
                    r.draw(p, false).unwrap();
                    assert_eq!(
                        r.capture_rgba8().unwrap(),
                        winter_frame,
                        "warm preset effects leaked into frozen winter"
                    );
                }
                assert_eq!(r.layers.frozen_water, ice);
                let map = r.layers.depth_at(0).unwrap();
                assert_eq!(map.semantic.contains(&4), !ice);
                assert!((0..4).all(|i| r.layers.depth_at(i).unwrap().same_calibration(&map)));
                // Winter rain uses same actual snow/mist/light logic; only
                // vertical collision geometry/class and authored ice differ.
                let mut rain = Scene::preset(15);
                rain.pick = 0;
                rain.mode = 2;
                rain.season = 4;
                rain.kind = 7;
                rain.hour = Some(12.);
                rain.absolute_hour = true;
                rain.weather_override = true;
                rain.frozen_water = ice;
                for (label, scene, anchor) in [
                    ("rain", rain, 0usize),
                    ("blizzard", Scene::preset(16), 2usize),
                ] {
                    let mut sim = Simulation::default();
                    r.reset_weather_for_scene();
                    r.weather.qa_seed(17);
                    let mut max_ripple = 0;
                    let mut times = vec![];
                    for frame in 0..420 {
                        sim.tick_for(&scene, &cfg, city, if frame == 0 { 0. } else { 1. / 30. });
                        let mut p = sim.params;
                        p[2] = sim.elapsed as f32;
                        p[22] = -1.;
                        if frame % 12 == 0 {
                            if let Some(t) = r.draw_timed(p, false).unwrap().1 {
                                times.push(t)
                            }
                        } else {
                            r.draw(p, false).unwrap();
                        }
                        let expected = r.layers.depth_at(anchor).unwrap().identity();
                        assert_eq!(r.weather.qa_depth_binding().0, Some(expected));
                        max_ripple = max_ripple.max(r.weather.qa_water_ripples());
                        if ice {
                            assert_eq!(r.weather.qa_water_ripples(), 0);
                        }
                    }
                    let counts = r.weather.depth_hit_classes().0;
                    let contact = |class: usize| counts.iter().map(|g| g[class]).sum::<u64>();
                    if ice {
                        assert_eq!(contact(4), 0);
                        assert!(contact(2) > 0, "no actual frozen-ground contact");
                    } else {
                        assert!(contact(4) > 0, "no actual liquid-water contact");
                    }
                    if label == "rain" && !ice {
                        assert!(max_ripple > 0);
                    }
                    times.sort_by(f64::total_cmp);
                    let p95 = times[times.len() * 95 / 100];
                    println!(
                        "FORMAT6_PARTICLES {w}x{h} ice={ice} {label} contacts {:?}, max_water_ripples={max_ripple}, gpu_p95_ms={p95:.4}",
                        counts
                    );
                    std::fs::write(
                        dir.join(format!("format6-{w}x{h}-{ice}-{label}.rgba")),
                        r.capture_rgba8().unwrap(),
                    )
                    .unwrap();
                }
            }
        }
    }
}
