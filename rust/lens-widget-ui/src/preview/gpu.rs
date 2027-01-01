//! Offscreen D3D11 compositor. Shaders are the same compiled bytes used by the desktop glass.
use super::{Frame, HEIGHT, WIDTH};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    },
    core::BOOL,
};

pub(super) struct Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    liquid: ID3D11PixelShader,
    frosted: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    target: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    pub source: Option<ID3D11ShaderResourceView>,
}
fn texture() -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: WIDTH,
        Height: HEIGHT,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    }
}
type Constants = [[f32; 4]; 9];
const _: () = assert!(size_of::<Constants>() == 144);
fn parameters(frame: &Frame, left: u32, top: u32) -> Constants {
    let frosted = frame.material == 2;
    let surface = [0., 0., WIDTH as f32, HEIGHT as f32];
    [
        surface,
        surface,
        [
            left as f32,
            top as f32,
            frame.image.width as f32,
            frame.image.height as f32,
        ],
        if frosted {
            [-1., 0.18, -frame.radius, 1.]
        } else {
            [0.69, 0.18, 1.1, 1.]
        },
        [0., 0., (WIDTH - 1) as f32, (HEIGHT - 1) as f32],
        [0.; 4],
        [0.; 4],
        if frosted { [0.; 4] } else { [1., 1., 0., 0.] },
        [0., -(1. + frame.mix), 1., frame.radius],
    ]
}
fn create(driver: D3D_DRIVER_TYPE) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .ok()?;
    }
    Some((device?, context?))
}
impl Device {
    pub(super) fn new([vs, liquid, frosted]: &[Vec<u8>; 3]) -> Option<Self> {
        let (device, context) =
            create(D3D_DRIVER_TYPE_HARDWARE).or_else(|| create(D3D_DRIVER_TYPE_WARP))?;
        let (mut vertex, mut glass, mut frost) = (None, None, None);
        let (mut constants, mut sampler, mut raster) = (None, None, None);
        let (mut target, mut staging, mut view) = (None, None, None);
        // Each resource remains local until creation of the whole pipeline succeeds.
        unsafe {
            device
                .CreateVertexShader(vs, None, Some(&mut vertex))
                .ok()?;
            device
                .CreatePixelShader(liquid, None, Some(&mut glass))
                .ok()?;
            device
                .CreatePixelShader(frosted, None, Some(&mut frost))
                .ok()?;
            device
                .CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        ByteWidth: size_of::<Constants>() as u32,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut constants),
                )
                .ok()?;
            device
                .CreateSamplerState(
                    &D3D11_SAMPLER_DESC {
                        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                        MaxLOD: f32::MAX,
                        ..Default::default()
                    },
                    Some(&mut sampler),
                )
                .ok()?;
            device
                .CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        DepthClipEnable: BOOL(1),
                        ..Default::default()
                    },
                    Some(&mut raster),
                )
                .ok()?;
            device
                .CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                        ..texture()
                    },
                    None,
                    Some(&mut target),
                )
                .ok()?;
            let target = target?;
            device
                .CreateRenderTargetView(&target, None, Some(&mut view))
                .ok()?;
            device
                .CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..texture()
                    },
                    None,
                    Some(&mut staging),
                )
                .ok()?;
            Some(Self {
                device,
                context,
                vertex: vertex?,
                liquid: glass?,
                frosted: frost?,
                constants: constants?,
                sampler: sampler?,
                raster: raster?,
                target,
                staging: staging?,
                view: view?,
                source: None,
            })
        }
    }
    fn upload(&mut self, bg: &[u32]) -> Option<()> {
        if bg.len() != (WIDTH * HEIGHT) as usize {
            return None;
        }
        let (mut texture_out, mut source) = (None, None);
        unsafe {
            self.device
                .CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Usage: D3D11_USAGE_IMMUTABLE,
                        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                        ..texture()
                    },
                    Some(&D3D11_SUBRESOURCE_DATA {
                        pSysMem: bg.as_ptr().cast(),
                        SysMemPitch: WIDTH * 4,
                        SysMemSlicePitch: 0,
                    }),
                    Some(&mut texture_out),
                )
                .ok()?;
            // The view holds the texture's COM reference after upload.
            self.device
                .CreateShaderResourceView(&texture_out?, None, Some(&mut source))
                .ok()?;
        }
        self.source = Some(source?);
        Some(())
    }
    pub(super) fn compose(
        &mut self,
        out: &mut [u32],
        frame: &Frame,
        left: u32,
        top: u32,
    ) -> Option<()> {
        if self.source.is_none() {
            self.upload(out)?;
        }
        let data = parameters(frame, left, top);
        let ctx = &self.context;
        let viewport = D3D11_VIEWPORT {
            Width: WIDTH as f32,
            Height: HEIGHT as f32,
            MaxDepth: 1.,
            ..Default::default()
        };
        unsafe {
            ctx.UpdateSubresource(&self.constants, 0, None, (&raw const data).cast(), 0, 0);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(
                if frame.material == 2 {
                    &self.frosted
                } else {
                    &self.liquid
                },
                None,
            );
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(std::slice::from_ref(&self.source)));
            ctx.RSSetState(&self.raster);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.OMSetRenderTargets(Some(&[Some(self.view.clone())]), None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.ClearRenderTargetView(&self.view, &[0.; 4]);
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
            ctx.CopyResource(&self.staging, &self.target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            // RowPitch includes driver padding. A successful Map must always pair with Unmap.
            let valid =
                !mapped.pData.is_null() && mapped.RowPitch >= WIDTH * 4 && mapped.RowPitch % 4 == 0;
            if valid {
                for (y, row) in out.chunks_exact_mut(WIDTH as usize).enumerate() {
                    let ptr = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                    let src = std::slice::from_raw_parts(ptr.cast::<u32>(), WIDTH as usize);
                    super::composite(row, src);
                }
            }
            ctx.Unmap(&self.staging, 0);
            valid.then_some(())
        }
    }
}
