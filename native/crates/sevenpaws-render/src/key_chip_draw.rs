use std::collections::BTreeMap;
use std::mem::size_of;

use bytemuck::{Pod, Zeroable};
use glam::Vec4;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R32G32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::core::{PCSTR, s};

use crate::key_chip_atlas::{Atlas, CHIP_HEIGHT, Glyph, INSET};
use crate::scene_render::{Frame, MAX_KEY_CHIPS};

const SHADER: &str = r#"
Texture2D<float> mask : register(t1);
SamplerState glyph_sampler : register(s1);
struct Vertex {
    float2 position : POSITION;
    float2 uv : TEXCOORD0;
    float2 local : TEXCOORD1;
    float2 width_alpha : TEXCOORD2;
};
struct Pixel {
    float4 position : SV_POSITION;
    float2 uv : TEXCOORD0;
    float2 local : TEXCOORD1;
    nointerpolation float2 width_alpha : TEXCOORD2;
};
Pixel vs_main(Vertex v) {
    Pixel p;
    p.position = float4(v.position, 0.0, 1.0);
    p.uv = v.uv;
    p.local = v.local;
    p.width_alpha = v.width_alpha;
    return p;
}
float rounded_distance(float2 p, float2 half_size) {
    float2 q = abs(p) - half_size + 7.0;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 7.0;
}
float4 ps_main(Pixel p) : SV_TARGET {
    float2 half_size = float2(p.width_alpha.x, 11.0);
    float d = rounded_distance(p.local, half_size);
    float aa = max(0.001, fwidth(d));
    float cover = saturate(0.5 - d / aa);
    float inside = saturate(0.5 - (d + 1.0) / aa);
    float shadow = 0.14 * (1.0 - smoothstep(-8.0, 8.0, rounded_distance(p.local - float2(0, 3), half_size)));
    float a = cover + shadow * (1.0 - cover);
    float3 paper = float3(255, 253, 246) / 255.0;
    float3 edge = lerp(paper, float3(20, 20, 18) / 255.0, 0.12);
    float2 glyph_extent = float2(half_size.x - 7.0, 10.0);
    float glyph = 0.0;
    if (all(abs(p.local) < glyph_extent)) {
        glyph = mask.SampleLevel(glyph_sampler, p.uv, 0);
    }
    float3 ink = float3(34, 33, 29) / 255.0;
    return float4(lerp(edge * (cover - inside) + paper * inside, ink, glyph), lerp(a, 1.0, glyph)) * p.width_alpha.y;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    local: [f32; 2],
    width_alpha: [f32; 2],
}

pub(super) struct KeyChipDraw {
    glyphs: BTreeMap<&'static str, Glyph>,
    mask: ID3D11ShaderResourceView,
    sampler: ID3D11SamplerState,
    layout: ID3D11InputLayout,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    blend: ID3D11BlendState,
    vertex_buffer: ID3D11Buffer,
    vertices: Vec<Vertex>,
}

impl KeyChipDraw {
    pub fn new(device: &ID3D11Device) -> Result<Self, String> {
        let atlas = Atlas::build()?;
        let create = || -> windows::core::Result<Self> {
            let texture = D3D11_TEXTURE2D_DESC {
                Width: atlas.width,
                Height: atlas.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA {
                pSysMem: atlas.pixels.as_ptr().cast(),
                SysMemPitch: atlas.width,
                SysMemSlicePitch: 0,
            };
            let sampler = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut blend = D3D11_BLEND_DESC::default();
            const BLEND_OVER: D3D11_RENDER_TARGET_BLEND_DESC = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: windows::core::BOOL(1),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            blend.RenderTarget[0] = BLEND_OVER;
            let vertices = D3D11_BUFFER_DESC {
                ByteWidth: (MAX_KEY_CHIPS * 6 * size_of::<Vertex>()) as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let elements = [
                element(s!("POSITION"), 0, 0),
                element(s!("TEXCOORD"), 0, 8),
                element(s!("TEXCOORD"), 1, 16),
                element(s!("TEXCOORD"), 2, 24),
            ];
            unsafe {
                let mut image = None;
                let mut mask = None;
                let mut sampling = None;
                let mut blending = None;
                let mut layout = None;
                let mut vertex_buffer = None;
                let mut vs = None;
                let mut ps = None;
                device.CreateTexture2D(&texture, Some(&data), Some(&mut image))?;
                device.CreateShaderResourceView(&image.unwrap(), None, Some(&mut mask))?;
                device.CreateSamplerState(&sampler, Some(&mut sampling))?;
                device.CreateBlendState(&blend, Some(&mut blending))?;
                device.CreateBuffer(&vertices, None, Some(&mut vertex_buffer))?;
                let vertex = compile(s!("vs_main"), s!("vs_5_0"))?;
                let fragment = compile(s!("ps_main"), s!("ps_5_0"))?;
                let vs_code = std::slice::from_raw_parts(
                    vertex.GetBufferPointer().cast(),
                    vertex.GetBufferSize(),
                );
                let ps_code = std::slice::from_raw_parts(
                    fragment.GetBufferPointer().cast(),
                    fragment.GetBufferSize(),
                );
                device.CreateInputLayout(&elements, vs_code, Some(&mut layout))?;
                device.CreateVertexShader(vs_code, None, Some(&mut vs))?;
                device.CreatePixelShader(ps_code, None, Some(&mut ps))?;
                Ok(Self {
                    glyphs: atlas.glyphs,
                    mask: mask.unwrap(),
                    sampler: sampling.unwrap(),
                    blend: blending.unwrap(),
                    layout: layout.unwrap(),
                    vertex_buffer: vertex_buffer.unwrap(),
                    vs: vs.unwrap(),
                    ps: ps.unwrap(),
                    vertices: Vec::new(),
                })
            }
        };
        create().map_err(|err| format!("could not initialize key label drawing: {err}"))
    }

    pub fn draw(
        &mut self,
        context: &ID3D11DeviceContext,
        target: &ID3D11RenderTargetView,
        frame: &Frame<'_>,
        (width, height): (u32, u32),
        opacity: f32,
    ) {
        let projection = crate::scene::view_proj(width, height);
        let viewport = [width as f32, height as f32];
        let dpi = frame.chip_dpi;
        self.vertices.clear();
        for chip in frame.chips.iter().take(MAX_KEY_CHIPS) {
            let Some(glyph) = self.glyphs.get(chip.label) else {
                continue;
            };
            let [x, z] = chip.anchor;
            let clip = projection * Vec4::new(x, 0.75, z, 1.0);
            let center = [
                clip.x / clip.w,
                clip.y / clip.w + chip.rise * dpi * 2.0 / viewport[1],
            ];
            let scale = chip.scale * dpi;
            let [u, v, w, h] = glyph.uv;
            let half_w = glyph.half_width;
            let extent = [half_w + 12.0, CHIP_HEIGHT / 2.0 + 12.0];
            for [dx, dy] in [
                [-1.0, -1.0],
                [1.0, -1.0],
                [1.0, 1.0],
                [-1.0, -1.0],
                [1.0, 1.0],
                [-1.0, 1.0],
            ] {
                let [lx, ly] = [dx * extent[0], dy * extent[1]];
                self.vertices.push(Vertex {
                    position: [
                        center[0] + lx * scale * 2.0 / viewport[0],
                        center[1] - ly * scale * 2.0 / viewport[1],
                    ],
                    uv: [
                        u + w * (lx / (2.0 * (half_w - INSET)) + 0.5),
                        v + h * (ly / 20.0 + 0.5),
                    ],
                    local: [lx, ly],
                    width_alpha: [half_w, chip.opacity * opacity],
                });
            }
        }
        if self.vertices.is_empty() {
            return;
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            if context
                .Map(
                    &self.vertex_buffer,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .is_err()
            {
                return;
            }
            std::ptr::copy_nonoverlapping(
                self.vertices.as_ptr(),
                mapped.pData.cast(),
                self.vertices.len(),
            );
            context.Unmap(&self.vertex_buffer, 0);
            context.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.IASetInputLayout(&self.layout);
            let buffers = [Some(self.vertex_buffer.clone())];
            let stride = size_of::<Vertex>() as u32;
            context.IASetVertexBuffers(0, 1, Some(buffers.as_ptr()), Some(&stride), Some(&0));
            context.VSSetShader(&self.vs, None);
            context.PSSetShader(&self.ps, None);
            context.PSSetShaderResources(1, Some(&[Some(self.mask.clone())]));
            context.PSSetSamplers(1, Some(&[Some(self.sampler.clone())]));
            context.Draw(self.vertices.len() as u32, 0);
            context.OMSetRenderTargets(None, None);
        }
    }
}

fn element(name: PCSTR, index: u32, offset: u32) -> D3D11_INPUT_ELEMENT_DESC {
    D3D11_INPUT_ELEMENT_DESC {
        SemanticName: name,
        SemanticIndex: index,
        Format: DXGI_FORMAT_R32G32_FLOAT,
        AlignedByteOffset: offset,
        ..Default::default()
    }
}

fn compile(
    entry: PCSTR,
    target: PCSTR,
) -> windows::core::Result<windows::Win32::Graphics::Direct3D::ID3DBlob> {
    let mut blob = None;
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            None,
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut blob,
            None,
        )?;
    }
    Ok(blob.unwrap())
}
