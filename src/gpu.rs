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
                ByteWidth: 176,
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
        ctx.VSSetConstantBuffers(0, Some(&[cb.clone(), buffer.clone()]));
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
            device,
            ctx,
            chain,
            constants: cb.unwrap(),
            size: [width as _, height as _],
        })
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
        Ok(Layers {
            views,
            legacy: m.format == 1,
            rich_snow: m.format == 3,
            exposure: m.exposure,
            name: m.name,
        })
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

    pub unsafe fn draw(&mut self, mut params: [f32; 32], sample: bool) -> Result<Option<u32>> {
        self.ctx
            .OMSetRenderTargets(Some(std::slice::from_ref(&self.target)), None);
        self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: self.size[0],
            Height: self.size[1],
            MaxDepth: 1.,
            ..Default::default()
        }]));
        self.ctx.PSSetShaderResources(0, Some(&self.layers.views));
        let mut frame = [0f32; 44];
        frame[39] = params[0]; // diffuse overcast light
        frame[40] = params[1]; // wet-weather exposure
        params[..2].copy_from_slice(&self.size);
        params[3] = self.layers.exposure;
        frame[36] = self.layers.views[pack::FIELD].is_some() as u8 as f32;
        frame[37] = self.layers.views[pack::SKY].is_some() as u8 as f32;
        frame[38] = self.layers.legacy as u8 as f32;
        frame[..32].copy_from_slice(&params);
        frame[32..36].copy_from_slice(&self.weather.update(&params, self.viewport));
        frame[41] = self.weather.glass_opacity();
        frame[42] = self.layers.rich_snow as u8 as f32;
        frame[43] = self.layers.views[pack::SNOW_SKY].is_some() as u8 as f32;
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
                self.ctx
                    .DrawInstanced(6, (count - i * 2048).min(2048) as u32, 0, 0);
            }
            self.weather.batch.truncate(count);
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
        }
    }
}
