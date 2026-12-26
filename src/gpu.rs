use crate::pack;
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

#[derive(Clone, Default)]
pub struct Layers {
    legacy: bool,
    rich_snow: bool,
    views: Vec<Option<ID3D11ShaderResourceView>>,
    exposure: f32,
    pub name: String,
    pub depth: Option<std::sync::Arc<crate::depth::DepthMap>>,
    depth_view: Option<ID3D11ShaderResourceView>,
    snow_depths: [Option<std::sync::Arc<crate::depth::DepthMap>>; 3],
    snow_depth_views: [Option<ID3D11ShaderResourceView>; 3],
    multi_depth: bool,
}
impl Layers {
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

pub struct Renderer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    chain: IDXGISwapChain,
    constants: ID3D11Buffer,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sprite_vs: ID3D11VertexShader,
    sprite_ps: ID3D11PixelShader,
    blend: ID3D11BlendState,
    buffer: ID3D11Buffer,
    depth_buffer: ID3D11Buffer,
    #[cfg(test)]
    pub depth_enabled: bool,
    weather: crate::particles::Weather,
    target: Option<ID3D11RenderTargetView>,
    pub layers: Layers,
    pub viewport: [f32; 2],
    pub size: [f32; 2],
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
            target,
            layers: Layers::default(),
            viewport: [width as _, height as _],
            weather: Default::default(),
            vs: vs.unwrap(),
            ps: ps.unwrap(),
            sprite_vs: sprite_vs.unwrap(),
            sprite_ps: sprite_ps.unwrap(),
            blend: blend.unwrap(),
            buffer: buffer.unwrap(),
            depth_buffer: depth_buffer.unwrap(),
            #[cfg(test)]
            depth_enabled: true,
            device,
            ctx,
            chain,
            constants: cb.unwrap(),
            size: [width as _, height as _],
        })
    }
    // Scene contacts are tied to geometry; never carry them to a different scene.
    pub fn reset_weather_for_scene(&mut self) {
        self.weather = Default::default();
    }
    // The settings preview runs on the desktop render thread. Share the device and
    // immutable scene textures, but keep a separate back buffer and particle state.
    pub unsafe fn preview(&self, hwnd: *mut c_void, width: u32, height: u32) -> Result<Self> {
        let factory: IDXGIFactory = self.chain.GetParent()?;
        let mut desc = self.chain.GetDesc()?;
        desc.OutputWindow = HWND(hwnd);
        desc.BufferDesc.Width = width;
        desc.BufferDesc.Height = height;
        let mut chain = None;
        factory
            .CreateSwapChain(&self.device, &desc, &mut chain)
            .ok()?;
        let chain = chain.unwrap();
        let back: ID3D11Texture2D = chain.GetBuffer(0)?;
        let mut target = None;
        self.device
            .CreateRenderTargetView(&back, None, Some(&mut target))?;
        Ok(Self {
            device: self.device.clone(),
            ctx: self.ctx.clone(),
            chain,
            target,
            layers: self.layers.clone(),
            constants: self.constants.clone(),
            vs: self.vs.clone(),
            ps: self.ps.clone(),
            sprite_vs: self.sprite_vs.clone(),
            sprite_ps: self.sprite_ps.clone(),
            blend: self.blend.clone(),
            buffer: self.buffer.clone(),
            depth_buffer: self.depth_buffer.clone(),
            #[cfg(test)]
            depth_enabled: self.depth_enabled,
            weather: Default::default(),
            viewport: [1920., 1080.],
            size: [width as _, height as _],
        })
    }
    unsafe fn texture(
        &self,
        w: u32,
        h: u32,
        data: &[u8],
        mips: bool,
        sky: bool,
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let mut tex = None;
        let mut view = None;
        self.device.CreateTexture2D(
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
                Usage: D3D11_USAGE_DEFAULT,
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
            None,
            Some(&mut tex),
        )?;
        let tex = tex.unwrap();
        self.ctx.UpdateSubresource(
            &tex,
            0,
            None,
            data.as_ptr().cast(),
            if sky { w } else { w * 4 },
            0,
        );
        self.device
            .CreateShaderResourceView(&tex, None, Some(&mut view))?;
        if mips {
            self.ctx.GenerateMips(view.as_ref().unwrap());
        }
        Ok(view)
    }
    // Reuse decoded pixels for the settings thumbnails before uploading each layer.
    pub unsafe fn prepare_layers(
        &self,
        data: &[u8],
        mut on_layer: impl FnMut(usize, u32, u32, &[u8]),
    ) -> std::result::Result<Layers, String> {
        let (m, layers) = pack::parse(data)?;
        let mut views = Vec::with_capacity(pack::PARTS);
        for (i, layer) in layers.into_iter().enumerate() {
            if layer.is_empty() {
                views.push(None);
                continue;
            }
            let (w, h, mut p) = pack::decode(layer, i == pack::FIELD)?;
            on_layer(i, w, h, &p);
            if i == pack::FIELD && m.format == 1 {
                // Preserve the snowfield RGB. Alpha stores distance below the first terrain row.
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
            let sky = i == pack::SKY || i == pack::SNOW_SKY;
            if sky {
                for j in 0..p.len() / 4 {
                    p[j] = p[j * 4];
                }
            }
            views.push(
                self.texture(w, h, &p, sky, sky)
                    .map_err(|e| e.to_string())?,
            );
        }
        views[pack::ATLAS] = self
            .texture(1024, 1024, crate::particles::atlas(), true, false)
            .map_err(|e| e.to_string())?;
        // Optional attachment is authenticated by the geometry payload CRC and
        // its own checked manifest. A failed allocation must keep old visuals usable.
        let mut maps = pack::depth_attachments(data, &m).map(|attachment| {
            attachment
                .and_then(|(blob, geometry_crc)| {
                    crate::depth::DepthMap::parse(blob, geometry_crc).ok()
                })
                .map(std::sync::Arc::new)
        });
        // Same camera, dimensions and encoding required to share sprite depths.
        // If the clear map is absent, the first valid snow anchor is the reference.
        let reference = maps.iter().flatten().next().cloned();
        if let Some(reference) = reference {
            for map in &mut maps {
                if map
                    .as_ref()
                    .is_some_and(|m| !m.same_calibration(&reference))
                {
                    *map = None;
                }
            }
        }
        let upload_depth =
            |map: &crate::depth::DepthMap| -> Result<Option<ID3D11ShaderResourceView>> {
                let mut tex = None;
                let mut view = None;
                self.device.CreateTexture2D(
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
                self.device.CreateShaderResourceView(
                    tex.as_ref().unwrap(),
                    None,
                    Some(&mut view),
                )?;
                Ok(view)
            };
        let mut depth_views = maps.each_ref().map(|map| {
            map.as_deref()
                .and_then(|map| upload_depth(map).ok().flatten())
        });
        for (map, view) in maps.iter_mut().zip(&depth_views) {
            if view.is_none() {
                *map = None;
            }
        }
        let depth = maps[0].take();
        let depth_view = depth_views[0].take();
        Ok(Layers {
            depth,
            depth_view,
            snow_depths: [maps[1].take(), maps[2].take(), maps[3].take()],
            snow_depth_views: [
                depth_views[1].take(),
                depth_views[2].take(),
                depth_views[3].take(),
            ],
            multi_depth: m.format == 5,
            views,
            legacy: m.format == 1,
            rich_snow: m.format >= 3,
            exposure: m.exposure,
            name: m.name,
        })
    }
    // Candidate QA only. Read the actual post-particle RGBA8 back buffer; no call on regular draws.
    #[cfg(test)]
    pub unsafe fn capture_rgba8(&self) -> Result<Vec<u8>> {
        let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        back.GetDesc(&mut desc);
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut staging = None;
        self.device
            .CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        self.ctx.CopyResource(&staging, &back);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pitch = desc.Width as usize * 4;
        let mut result = Vec::with_capacity(pitch * desc.Height as usize);
        for row in 0..desc.Height as usize {
            result.extend_from_slice(std::slice::from_raw_parts(
                map.pData.byte_add(row * map.RowPitch as usize).cast::<u8>(),
                pitch,
            ));
        }
        self.ctx.Unmap(&staging, 0);
        Ok(result)
    }

    // Read a sparse grid from the finished landscape, before transient particles.
    unsafe fn sample(&self) -> Result<[[u8; 4]; 512]> {
        let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        back.GetDesc(&mut desc);
        let (w, h) = (desc.Width, desc.Height);
        desc.Height = 16;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut staging = None;
        self.device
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
            self.ctx
                .CopySubresourceRegion(&staging, 0, 0, row, 0, &back, 0, Some(&area));
        }
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pixels = std::array::from_fn(|i| {
            let x = (2 * (i % 32) + 1) * w as usize / 64;
            *map.pData
                .byte_add(i / 32 * map.RowPitch as usize + 4 * x)
                .cast::<[u8; 4]>()
        });
        self.ctx.Unmap(&staging, 0);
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
        use windows::core::Interface;
        let make = |kind| -> Result<ID3D11Query> {
            let mut query = None;
            self.device.CreateQuery(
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
        self.ctx.Flush();
        // windows-rs GetData wraps both S_OK and S_FALSE as Ok(()), so retain
        // the original HRESULT via the generated interface vtable.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let poll = |query: &ID3D11Query, ptr: *mut c_void, size: u32| -> Result<bool> {
            loop {
                let hr = (Interface::vtable(&self.ctx).GetData)(
                    Interface::as_raw(&self.ctx),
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
        self.ctx
            .OMSetRenderTargets(Some(std::slice::from_ref(&self.target)), None);
        self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: self.size[0],
            Height: self.size[1],
            MaxDepth: 1.,
            ..Default::default()
        }]));
        self.ctx.PSSetShaderResources(0, Some(&self.layers.views));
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
        self.ctx.PSSetShaderResources(22, Some(&[view_a, view_b]));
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
        self.weather.scene_scale = (0..4)
            .find_map(|i| self.layers.depth_at(i))
            .map_or(1., |map| map.particle_scale());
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
            self.ctx.Begin(q);
            self.ctx.End(start);
        }
        self.ctx
            .UpdateSubresource(&self.constants, 0, None, frame.as_ptr().cast(), 0, 0);
        self.ctx.VSSetShader(&self.vs, None);
        self.ctx.PSSetShader(&self.ps, None);
        self.ctx.OMSetBlendState(None, None, u32::MAX);
        self.ctx.Draw(3, 0);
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
            self.ctx.VSSetShader(&self.sprite_vs, None);
            self.ctx.PSSetShader(&self.sprite_ps, None);
            self.ctx.OMSetBlendState(&self.blend, None, u32::MAX);
            for (i, chunk) in self.weather.batch.as_chunks::<2048>().0.iter().enumerate() {
                self.ctx
                    .UpdateSubresource(&self.buffer, 0, None, chunk.as_ptr().cast(), 0, 0);
                if enable_depth {
                    let mut depths = [-1f32; 2048];
                    let start = i * 2048;
                    let available = self.weather.depths.len().saturating_sub(start).min(2048);
                    if available > 0 {
                        depths[..available]
                            .copy_from_slice(&self.weather.depths[start..start + available]);
                    }
                    self.ctx.UpdateSubresource(
                        &self.depth_buffer,
                        0,
                        None,
                        depths.as_ptr().cast(),
                        0,
                        0,
                    );
                }
                self.ctx
                    .DrawInstanced(6, (count - i * 2048).min(2048) as u32, 0, 0);
            }
            self.weather.batch.truncate(count);
        }

        if let Some((q, _, end)) = timing {
            self.ctx.End(end);
            self.ctx.End(q);
        }
        self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
        Ok(accent)
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // A paused desktop may not draw again to release the last preview bindings.
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.layers.views.fill(None);
            self.ctx.PSSetShaderResources(0, Some(&self.layers.views));
            self.ctx.PSSetShaderResources(22, Some(&[None, None]));
        }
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
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(pack::BUILTIN, |_, _, _, _| {}).unwrap();
            assert!(r.layers.depth.is_none() && r.layers.depth_view.is_none());
            r.draw(crate::depth_demo_params("autumn", 0.), false)
                .unwrap();
            assert!(r.weather.depths.is_empty() && r.depth_stats() == (0, 0, 0));
            assert!(!r.weather.distribution_v2 && !r.weather.leaf_size_v21);
            // Returning to the format4 scene must not leave the previous contact state.
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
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
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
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
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
            r.layers = Layers::default();
            r.reset_weather_for_scene();
            r.layers = r.prepare_layers(pack::BUILTIN, |_, _, _, _| {}).unwrap();
            assert!(!r.layers.any_depth() && r.layers.snow_depth_views.iter().all(Option::is_none));
            r.draw(sim.params, false).unwrap();
            assert!(r.weather.depths.is_empty());
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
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
            r.ctx.PSSetShaderResources(0, Some(&[const { None }; 24]));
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
