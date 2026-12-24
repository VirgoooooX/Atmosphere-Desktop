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

pub struct Renderer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    chain: IDXGISwapChain,
    constants: ID3D11Buffer,
    pub size: [f32; 2],
    pub exposure: f32,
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
                ByteWidth: 96,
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
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        ctx.OMSetRenderTargets(Some(&[target]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: width as _,
            Height: height as _,
            MaxDepth: 1.,
            ..Default::default()
        }]));
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(vs.as_ref(), None);
        ctx.PSSetShader(ps.as_ref(), None);
        ctx.PSSetSamplers(0, Some(&[sampler]));
        ctx.PSSetConstantBuffers(0, Some(std::slice::from_ref(&cb)));
        Ok(Self {
            device,
            ctx,
            chain,
            constants: cb.unwrap(),
            size: [width as _, height as _],
            exposure: 1.,
        })
    }
    unsafe fn texture(
        &self,
        w: u32,
        h: u32,
        data: &[u8],
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let mut tex = None;
        let mut view = None;
        self.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as _,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: data.as_ptr().cast(),
                SysMemPitch: w * 4,
                SysMemSlicePitch: 0,
            }),
            Some(&mut tex),
        )?;
        self.device
            .CreateShaderResourceView(&tex.unwrap(), None, Some(&mut view))?;
        Ok(view)
    }
    pub unsafe fn load(&mut self, data: &[u8]) -> std::result::Result<(), String> {
        let (m, layers) = pack::parse(data)?;
        let mut views = Vec::new();
        for (i, layer) in layers.into_iter().enumerate() {
            let (w, h, p) = pack::decode(layer, i == 7)?;
            views.push(self.texture(w, h, &p).map_err(|e| e.to_string())?);
        }
        self.ctx.PSSetShaderResources(0, Some(&views));
        self.exposure = m.exposure;
        Ok(())
    }
    pub unsafe fn draw(&self, mut params: [f32; 24]) -> Result<()> {
        params[..2].copy_from_slice(&self.size);
        params[3] = self.exposure;
        self.ctx
            .UpdateSubresource(&self.constants, 0, None, params.as_ptr().cast(), 0, 0);
        self.ctx.Draw(3, 0);
        self.chain.Present(0, DXGI_PRESENT(0)).ok()
    }
}
