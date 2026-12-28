use crate::pack;
use crate::{freeze::Policy, weather::City};
use std::ffi::c_void;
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
            location: manifest.location.clone(),
            freeze_policy: manifest.freeze_policy(),
            frozen_water,
        }
    }
}

#[derive(Clone, Default)]
pub struct Layers {
    legacy: bool,
    rich_snow: bool,
    views: Vec<Option<ID3D11ShaderResourceView>>,
    exposure: f32,
    pub name: String,
    pub source_key: (usize, u32),
    pub scene_id: String,
    pub location: Option<City>,
    pub freeze_policy: Option<Policy>,
    pub supports_frozen: bool,
    pub frozen_water: bool,
    pub depth: Option<std::sync::Arc<crate::depth::DepthMap>>,
    depth_view: Option<ID3D11ShaderResourceView>,
    snow_depths: [Option<std::sync::Arc<crate::depth::DepthMap>>; 3],
    snow_depth_views: [Option<ID3D11ShaderResourceView>; 3],
    multi_depth: bool,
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
    fn depth_at(&self, index: usize) -> Option<std::sync::Arc<crate::depth::DepthMap>> {
        if index == 0 {
            self.depth.clone()
        } else {
            self.snow_depths.get(index - 1).and_then(Clone::clone)
        }
    }
    fn depth_view_at(&self, index: usize) -> Option<ID3D11ShaderResourceView> {
        if index == 0 {
            self.depth_view.clone()
        } else {
            self.snow_depth_views.get(index - 1).and_then(Clone::clone)
        }
    }
    fn any_depth(&self) -> bool {
        self.depth.is_some() || self.snow_depths.iter().any(Option::is_some)
    }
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
pub type DepthMaps = [Option<std::sync::Arc<crate::depth::DepthMap>>; 4];
pub fn prepare_depth(data: &[u8], m: &pack::Manifest) -> DepthMaps {
    let mut maps = pack::depth_attachments(data, m).map(|a| {
        a.and_then(|(blob, crc)| crate::depth::DepthMap::parse(blob, crc).ok())
            .map(std::sync::Arc::new)
    });
    if let Some(reference) = maps.iter().flatten().next().cloned() {
        for map in &mut maps {
            if map
                .as_ref()
                .is_some_and(|m| !m.same_calibration(&reference))
            {
                *map = None;
            }
        }
    }
    maps
}
pub struct SceneUpload {
    format: u32,
    exposure: f32,
    name: String,
    pub source_key: (usize, u32),
    meta: SceneMeta,
    views: Vec<Option<ID3D11ShaderResourceView>>,
}
impl SceneUpload {
    pub fn new(format: u32, exposure: f32, name: String) -> Self {
        Self {
            format,
            exposure,
            name,
            source_key: (0, 0),
            meta: SceneMeta::default(),
            views: vec![None; pack::PARTS],
        }
    }
    pub fn bind_meta(&mut self, meta: &SceneMeta) {
        self.source_key = meta.source_key;
        self.meta = meta.clone();
    }
    pub unsafe fn layer(
        &mut self,
        r: &Renderer,
        i: usize,
        w: u32,
        h: u32,
        p: &[u8],
    ) -> std::result::Result<(), String> {
        let sky = i == pack::SKY || i == pack::SNOW_SKY;
        self.views[i] = r.texture(w, h, p, sky, sky).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub unsafe fn finish(
        mut self,
        r: &Renderer,
        mut maps: DepthMaps,
    ) -> std::result::Result<Layers, String> {
        self.views[pack::ATLAS] = r
            .texture(1024, 1024, crate::particles::atlas(), true, false)
            .map_err(|e| e.to_string())?;
        let upload_depth =
            |map: &crate::depth::DepthMap| -> Result<Option<ID3D11ShaderResourceView>> {
                let mut tex = None;
                let mut view = None;
                r.pipeline
                    .as_ref()
                    .ok_or_else(asleep)?
                    .device
                    .CreateTexture2D(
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
                r.pipeline
                    .as_ref()
                    .ok_or_else(asleep)?
                    .device
                    .CreateShaderResourceView(tex.as_ref().unwrap(), None, Some(&mut view))?;
                Ok(view)
            };
        let mut depth_views = maps.each_ref().map(|map| {
            map.as_deref()
                .and_then(|map| upload_depth(map).ok().flatten())
        });
        for (map, view) in maps.iter_mut().zip(&depth_views) {
            if view.is_none() {
                *map = None
            }
        }
        // A declared frozen capability is never allowed to silently lose true depth
        // during upload and then expose mutually inconsistent ice/particle surfaces.
        if self.meta.freeze_policy.is_some() && maps.iter().any(Option::is_none) {
            return Err("冻结场景所需的真实深度上传失败".into());
        }
        Ok(Layers {
            depth: maps[0].take(),
            depth_view: depth_views[0].take(),
            snow_depths: [maps[1].take(), maps[2].take(), maps[3].take()],
            snow_depth_views: [
                depth_views[1].take(),
                depth_views[2].take(),
                depth_views[3].take(),
            ],
            multi_depth: self.format >= 5,
            scene_id: self.meta.scene_id,
            location: self.meta.location,
            freeze_policy: self.meta.freeze_policy,
            supports_frozen: self.meta.freeze_policy.is_some(),
            frozen_water: self.meta.frozen_water,
            views: self.views,
            legacy: self.format == 1,
            rich_snow: self.format >= 3,
            exposure: self.exposure,
            name: self.name,
            source_key: self.source_key,
        })
    }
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
    blend: ID3D11BlendState,
    buffer: ID3D11Buffer,
    depth_buffer: ID3D11Buffer,
    target: Option<ID3D11RenderTargetView>,
    overlay: Option<(ID3D11PixelShader, ID3D11ShaderResourceView)>,
}
pub struct Renderer {
    pipeline: Option<Pipeline>,
    still: Option<crate::desktop::Still>,
    #[cfg(test)]
    pub depth_enabled: bool,
    weather: crate::particles::Weather,
    pub layers: Layers,
    pub viewport: [f32; 2],
    pub size: [f32; 2],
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
                ByteWidth: 192,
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
                blend: blend.unwrap(),
                buffer: buffer.unwrap(),
                depth_buffer: depth_buffer.unwrap(),
                device,
                ctx,
                chain,
                constants: cb.unwrap(),
            }),
            still: None,
            layers: Layers::default(),
            viewport: [width as _, height as _],
            #[cfg(test)]
            qa_spatial_override: None,
            #[cfg(test)]
            qa_perceptual_override: None,
            #[cfg(test)]
            qa_layer_filter: None,
            weather: Default::default(),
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
        // Bound old SRVs otherwise retain full prior scenes indefinitely when a
        // monitor is frozen. Unbinding changes only pipeline state, not its last
        // presented buffer; every draw binds its own layers again.
        if let Some(gpu) = &self.pipeline {
            unsafe {
                gpu.ctx.PSSetShaderResources(0, Some(&[const { None }; 25]));
            }
        }
    }
    #[cfg(test)]
    pub fn texture_key(&self) -> usize {
        use windows::core::Interface;
        self.layers.views[0]
            .as_ref()
            .map_or(0, |v| v.as_raw() as usize)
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
                blend: gpu.blend.clone(),
                buffer: gpu.buffer.clone(),
                depth_buffer: gpu.depth_buffer.clone(),
            }),
            still: None,
            layers: self.layers.clone(),
            #[cfg(test)]
            depth_enabled: self.depth_enabled,
            weather: Default::default(),
            viewport: self.viewport,
            size: [width as _, height as _],
            #[cfg(test)]
            qa_spatial_override: self.qa_spatial_override,
            #[cfg(test)]
            qa_perceptual_override: self.qa_perceptual_override,
            #[cfg(test)]
            qa_layer_filter: self.qa_layer_filter,
        })
    }
    pub fn clear_overlay(&mut self) {
        if let Some(gpu) = &mut self.pipeline {
            gpu.overlay = None;
        }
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
    // Upload only when Win32 repaints controls, never read back a live GPU frame.
    pub unsafe fn update_overlay(&mut self, pixels: &[u8], pitch: u32) -> Result<()> {
        let gpu = self.pipeline.as_mut().ok_or_else(asleep)?;
        let [width, height] = self.size.map(|v| v as u32);
        assert!(pitch >= width * 4 && pixels.len() >= ((height - 1) * pitch + width * 4) as usize);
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
                    Width: width,
                    Height: height,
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
        let resource = gpu.overlay.as_ref().unwrap().1.GetResource()?;
        gpu.ctx
            .UpdateSubresource(&resource, 0, None, pixels.as_ptr().cast(), pitch, 0);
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
    // Synchronous startup/legacy maintenance path uses the same transforms and upload
    // as the responsive settings loader; no separate quality or depth policy.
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
        let mut building = SceneUpload::new(m.format, m.exposure, m.name.clone());
        building.bind_meta(&meta);
        for (i, b) in layers.into_iter().enumerate() {
            if b.is_empty() {
                continue;
            }
            let (w, h, mut p) = pack::decode(b, i == pack::FIELD)?;
            on_layer(i, w, h, &p);
            prepare_pixels(i, m.format, w, h, &mut p);
            building.layer(self, i, w, h, &p)?;
        }
        building.finish(self, prepare_depth(selected, &m))
    }
    pub fn scene_resident(&self) -> bool {
        self.layers
            .views
            .get(pack::ATLAS)
            .is_some_and(Option::is_some)
    }
    // Drop immutable scene inputs only. Keep the last submitted image and the
    // complete weather state; never Present while the scene is parked.
    pub unsafe fn park_scene(&mut self) {
        if !self.scene_resident() {
            return;
        }
        let Some(gpu) = &self.pipeline else { return };
        gpu.ctx.PSSetShaderResources(0, Some(&[const { None }; 26]));
        self.layers.views.fill(None);
        self.layers.depth = None;
        self.layers.depth_view = None;
        self.layers.snow_depths.fill(None);
        self.layers.snow_depth_views.fill(None);
        gpu.ctx.Flush();
    }
    pub fn has_still(&self) -> bool {
        self.still.is_some()
    }

    pub fn icons_idle(&self) -> bool {
        !self.weather.icons.visible()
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
        let gpu = self.pipeline.as_ref().ok_or_else(asleep)?;
        gpu.ctx
            .OMSetRenderTargets(Some(std::slice::from_ref(&gpu.target)), None);
        gpu.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: self.size[0],
            Height: self.size[1],
            MaxDepth: 1.,
            ..Default::default()
        }]));
        gpu.ctx.PSSetShaderResources(0, Some(&self.layers.views));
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
        gpu.ctx.PSSetShaderResources(22, Some(&[view_a, view_b]));
        let mut frame = [0f32; 48];
        frame[44] = enable_depth as u8 as f32;
        frame[45] = mix;
        frame[46] = has_a as u8 as f32;
        frame[47] = has_b as u8 as f32;
        frame[39] = params[0]; // diffuse overcast light
        frame[40] = params[1]; // wet-weather exposure
        params[..2].copy_from_slice(&self.size);
        params[3] = self.layers.exposure;
        frame[36] = self.layers.views[pack::FIELD].is_some() as u8 as f32;
        frame[37] = self.layers.views[pack::SKY].is_some() as u8 as f32;
        frame[38] = self.layers.legacy as u8 as f32;
        frame[..32].copy_from_slice(&params);
        self.weather.distribution_v2 = self.layers.any_depth();
        self.weather.leaf_size_v21 = self.layers.any_depth();
        let clear_calibration = (0..4).find_map(|i| self.layers.depth_at(i));
        self.weather.scene_scale = clear_calibration
            .as_ref()
            .map_or(1., |map| map.particle_scale());
        self.weather.scene_far_start = clear_calibration
            .as_ref()
            .map_or(30., |map| map.weather_far_start());
        self.weather.spatial_distribution = self.layers.any_depth();
        #[cfg(test)]
        if let Some(enabled) = self.qa_spatial_override {
            self.weather.spatial_distribution = enabled && self.layers.any_depth();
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
        frame[32..36].copy_from_slice(&self.weather.update_with_anchor_depth(
            &params,
            self.viewport,
            enabled_depth.as_deref(),
            contact_anchor,
            secondary_depth.as_deref(),
            if self.layers.any_depth() && !enable_depth && params[11] > 0. {
                Some((params[11] / 0.05).clamp(0., 1.))
            } else {
                None
            },
        ));
        frame[41] = self.weather.glass_opacity();
        frame[42] = self.layers.rich_snow as u8 as f32;
        frame[43] = self.layers.views[pack::SNOW_SKY].is_some() as u8 as f32;
        if let Some((q, start, _)) = timing {
            gpu.ctx.Begin(q);
            gpu.ctx.End(start);
        }
        gpu.ctx
            .UpdateSubresource(&gpu.constants, 0, None, frame.as_ptr().cast(), 0, 0);
        // Legacy fully blended frames have no inactive color image to skip.
        let full_mix = !self.layers.rich_snow && params[5..=9].iter().all(|&w| w != 0.);
        gpu.ctx.VSSetShader(&gpu.vs, None);
        gpu.ctx
            .PSSetShader(if full_mix { &gpu.full_mix_ps } else { &gpu.ps }, None);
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
                if full_mix {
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
        self.still = None;
        Ok(accent)
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx
                .PSSetShaderResources(0, Some(&[const { None }; 25]));
        }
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
                r.layers.rich_snow && r.layers.depth.is_some() && r.layers.depth_view.is_some()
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
            assert!(r.layers.depth.is_none() && r.layers.depth_view.is_none());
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
            assert!(!r.layers.multi_depth && r.layers.snow_depth_views.iter().all(Option::is_none));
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
            assert!(!r.layers.any_depth() && r.layers.snow_depth_views.iter().all(Option::is_none));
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
            // sky masks using the same centred cover/1.035 crop as the shader.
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
                    if night && meteor > 0 && meteor <= 2 {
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
        for (grace, manual, system) in [(30, true, false), (60, false, true), (120, false, false)] {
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
                session: worker.start(crate::scene_loader::Request::Package(
                    "lighthouse-coast".into(),
                )),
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
