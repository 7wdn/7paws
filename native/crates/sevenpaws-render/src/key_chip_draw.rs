use std::collections::BTreeMap;
use std::mem::size_of;

use bytemuck::{Pod, Zeroable};
use glam::Vec4;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT,
    DXGI_SAMPLE_DESC,
};
use windows::core::{PCSTR, s};

use crate::key_chip_atlas::{Atlas, CHIP_HEIGHT, Glyph, INSET, SleepGlyph};
use crate::scene_render::{Frame, MAX_KEY_CHIPS};

const MAX_SLEEP_QUADS: usize = 9;
const MAX_VERTICES: usize = (MAX_KEY_CHIPS + MAX_SLEEP_QUADS) * 6;
const QUAD: [[f32; 2]; 6] = [
    [-1.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
    [-1.0, -1.0],
    [1.0, 1.0],
    [-1.0, 1.0],
];

const SHADER: &str = r#"
Texture2D<float> mask : register(t1);
SamplerState glyph_sampler : register(s1);
struct Vertex {
    float2 position : POSITION;
    float2 uv : TEXCOORD0;
    float2 local : TEXCOORD1;
    float2 width_alpha : TEXCOORD2;
    float4 glyph_bounds : TEXCOORD3;
};
struct Pixel {
    float4 position : SV_POSITION;
    float2 uv : TEXCOORD0;
    float2 local : TEXCOORD1;
    nointerpolation float2 width_alpha : TEXCOORD2;
    nointerpolation float4 glyph_bounds : TEXCOORD3;
};
Pixel vs_main(Vertex v) {
    Pixel p;
    p.position = float4(v.position, 0.0, 1.0);
    p.uv = v.uv;
    p.local = v.local;
    p.width_alpha = v.width_alpha;
    p.glyph_bounds = v.glyph_bounds;
    return p;
}
float sleep_mask(float2 uv, float4 bounds) {
    if (any(uv < bounds.xy) || any(uv > bounds.xy + bounds.zw)) {
        return 0.0;
    }
    return mask.SampleLevel(glyph_sampler, uv, 0);
}
float rounded_distance(float2 p, float2 half_size) {
    float2 q = abs(p) - half_size + 7.0;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 7.0;
}
float4 ps_main(Pixel p) : SV_TARGET {
    if (p.width_alpha.x < 0.0) {
        float glyph = sleep_mask(p.uv, p.glyph_bounds);
        float a = glyph * p.width_alpha.y;
        if (p.width_alpha.x < -1.0) {
            float2 offset = p.width_alpha.x == -2.0 ? float2(0, 2) : float2(1, 0);
            float text = sleep_mask(p.uv + offset * p.local, p.glyph_bounds);
            float top_shadow = p.width_alpha.x == -2.0 ? glyph * 0.22 :
                sleep_mask(p.uv + float2(1, -2) * p.local, p.glyph_bounds) * 0.22;
            float later = text;
            float coverage = top_shadow * (1.0 - text);
            if (p.width_alpha.x == -3.0) {
                coverage = glyph * 0.12 * (1.0 - top_shadow) * (1.0 - text);
                later += top_shadow * (1.0 - text);
            }
            // Preserve grouped CSS opacity across the three premultiplied quads.
            a = coverage * p.width_alpha.y / max(0.00001, 1.0 - later * p.width_alpha.y);
        }
        float3 ink = (p.width_alpha.x == -1.0 ? float3(247, 230, 168) : float3(30, 24, 10)) / 255.0;
        return float4(ink * a, a);
    }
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
    glyph_bounds: [f32; 4],
}

pub(super) struct KeyChipDraw {
    glyphs: BTreeMap<&'static str, Glyph>,
    sleep_z: SleepGlyph,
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
                ByteWidth: (MAX_VERTICES * size_of::<Vertex>()) as u32,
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
                D3D11_INPUT_ELEMENT_DESC {
                    Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                    ..element(s!("TEXCOORD"), 3, 32)
                },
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
                    sleep_z: atlas.sleep_z,
                    mask: mask.unwrap(),
                    sampler: sampling.unwrap(),
                    blend: blending.unwrap(),
                    layout: layout.unwrap(),
                    vertex_buffer: vertex_buffer.unwrap(),
                    vs: vs.unwrap(),
                    ps: ps.unwrap(),
                    vertices: Vec::with_capacity(MAX_VERTICES),
                })
            }
        };
        create().map_err(|err| format!("could not initialize key label drawing: {err}"))
    }

    #[cfg(test)]
    pub(super) fn cache_snapshot(&self) -> ([usize; 4], usize) {
        use windows::core::Interface;
        (
            [
                self.mask.as_raw() as usize,
                self.vertex_buffer.as_raw() as usize,
                self.vs.as_raw() as usize,
                self.ps.as_raw() as usize,
            ],
            self.vertices.len(),
        )
    }

    pub fn draw(
        &mut self,
        context: &ID3D11DeviceContext,
        target: &ID3D11RenderTargetView,
        frame: &Frame<'_>,
        (width, height): (u32, u32),
        opacity: f32,
    ) {
        build_vertices(
            &mut self.vertices,
            &self.glyphs,
            self.sleep_z,
            frame,
            (width, height),
            opacity,
        );
        if self.vertices.is_empty() || self.vertices.len() > MAX_VERTICES {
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

fn build_vertices(
    vertices: &mut Vec<Vertex>,
    glyphs: &BTreeMap<&'static str, Glyph>,
    sleep_glyph: SleepGlyph,
    frame: &Frame<'_>,
    (width, height): (u32, u32),
    opacity: f32,
) {
    let projection = crate::scene::view_proj(width, height);
    let viewport = [width as f32, height as f32];
    let dpi = frame.chip_dpi;
    vertices.clear();
    for chip in frame.chips.iter().take(MAX_KEY_CHIPS) {
        let Some(glyph) = glyphs.get(chip.label) else {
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
        for [dx, dy] in QUAD {
            let [lx, ly] = [dx * extent[0], dy * extent[1]];
            vertices.push(Vertex {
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
                glyph_bounds: [0.0; 4],
            });
        }
    }
    if let Some(sleep) = frame.sleep_z {
        let [u, v, w, h] = sleep_glyph.uv;
        for span in
            crate::sleep_z::spans([width, height], frame.anim, sleep, dpi, sleep_glyph.metrics)
        {
            let [x, y, glyph_width, glyph_height] = span.bounds(sleep_glyph.metrics);
            for (offset, mode) in [([1.0, 0.0], -3.0), ([0.0, 2.0], -2.0), ([0.0, 0.0], -1.0)] {
                for [dx, dy] in QUAD {
                    let tx = (dx + 1.0) * 0.5;
                    let ty = (dy + 1.0) * 0.5;
                    vertices.push(Vertex {
                        position: [
                            (x + tx * glyph_width + offset[0] * dpi) * 2.0 / viewport[0] - 1.0,
                            1.0 - (y + ty * glyph_height + offset[1] * dpi) * 2.0 / viewport[1],
                        ],
                        uv: [u + tx * w, v + ty * h],
                        local: [w * dpi / glyph_width, h * dpi / glyph_height],
                        width_alpha: [mode, span.opacity * opacity],
                        glyph_bounds: sleep_glyph.uv,
                    });
                }
            }
        }
    }
    debug_assert!(vertices.len() <= MAX_VERTICES);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_render::{Anim, KeyChip, SleepZ};
    use crate::sleep_z::FontMetrics;

    fn glyphs() -> (BTreeMap<&'static str, Glyph>, SleepGlyph) {
        (
            BTreeMap::from([(
                "Z",
                Glyph {
                    uv: [0.0, 0.0, 0.1, 0.1],
                    half_width: 12.0,
                },
            )]),
            SleepGlyph {
                uv: [0.2, 0.3, 0.15, 0.2],
                metrics: FontMetrics {
                    advance: 0.6,
                    ascent: 1.0,
                    descent: 0.25,
                    ink: [0.0, -0.7, 0.6, 0.7],
                },
            },
        )
    }

    fn frame(chips: &[KeyChip], sleep_z: Option<SleepZ>) -> Frame<'_> {
        Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips,
            chip_dpi: 2.0,
            sleep_z,
            rebuild: false,
        }
    }

    fn chip() -> KeyChip {
        KeyChip {
            label: "Z",
            anchor: [0.0, 1.0],
            rise: 0.0,
            scale: 1.0,
            opacity: 1.0,
        }
    }

    #[test]
    fn sleep_quads_are_glyph_only_without_key_chips_and_clear_on_wake() {
        let (glyphs, sleep) = glyphs();
        let mut vertices = Vec::with_capacity(MAX_VERTICES);
        let mut frame = frame(&[], Some(SleepZ { elapsed: 0.0 }));
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 0.4);
        assert_eq!(vertices.len(), MAX_SLEEP_QUADS * 6);
        for span in vertices.chunks(18) {
            for (quad, mode) in span.chunks(6).zip([-3.0, -2.0, -1.0]) {
                for vertex in quad {
                    assert_eq!(vertex.width_alpha[0], mode);
                    assert!((vertex.width_alpha[1] - 0.55 * 0.4).abs() < 0.00001);
                    assert!(vertex.local.iter().all(|&step| step > 0.0));
                    assert_eq!(vertex.glyph_bounds, sleep.uv);
                }
            }
        }
        frame.sleep_z = None;
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 1.0);
        assert!(vertices.is_empty());
        let chip = chip();
        frame.chips = std::slice::from_ref(&chip);
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 1.0);
        assert_eq!(vertices.len(), 6);
        assert!(vertices.iter().all(|v| v.width_alpha[0] > 0.0));
        frame.sleep_z = Some(SleepZ { elapsed: 0.0 });
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 1.0);
        assert_eq!(vertices.len(), 6 + MAX_SLEEP_QUADS * 6);
    }

    #[test]
    fn sleep_shadow_offsets_are_css_pixels_and_all_spans_share_the_sharp_mask() {
        let (glyphs, sleep) = glyphs();
        let mut vertices = Vec::new();
        let frame = frame(&[], Some(SleepZ { elapsed: 0.0 }));
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 1.0);
        for span in vertices.chunks(18) {
            let text = span[12];
            assert!(((span[0].position[0] - text.position[0]) * 330.0 - 2.0).abs() < 0.0001);
            assert!(((text.position[1] - span[6].position[1]) * 240.0 - 4.0).abs() < 0.0001);
            assert_eq!(span[0].uv, text.uv);
            assert_eq!(text.uv, [sleep.uv[0], sleep.uv[1]]);
            assert_eq!(
                span[14].uv,
                [sleep.uv[0] + sleep.uv[2], sleep.uv[1] + sleep.uv[3]]
            );
        }
    }

    #[test]
    fn max_key_chips_plus_nine_sleep_quads_fit_and_reuse_fixed_capacity() {
        let (glyphs, sleep) = glyphs();
        let chips = vec![chip(); MAX_KEY_CHIPS + 1];
        let mut vertices = Vec::with_capacity(MAX_VERTICES);
        let allocation = vertices.as_ptr();
        let frame = frame(&chips, Some(SleepZ { elapsed: 1.2 }));
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 1.0);
        assert_eq!(vertices.len(), MAX_VERTICES);
        assert_eq!(vertices.as_ptr(), allocation);
        assert_eq!(
            vertices.iter().filter(|v| v.width_alpha[0] > 0.0).count(),
            MAX_KEY_CHIPS * 6
        );
        assert_eq!(
            vertices.iter().filter(|v| v.width_alpha[0] < 0.0).count(),
            MAX_SLEEP_QUADS * 6
        );
        build_vertices(&mut vertices, &glyphs, sleep, &frame, (660, 480), 0.1);
        assert_eq!(vertices.as_ptr(), allocation);
        assert_eq!(vertices.len(), MAX_VERTICES);
    }
}
