//! Optional canvas-silhouette shadows, composed entirely on the GPU.

const COLOR: [f32; 3] = [241.0 / 255.0, 238.0 / 255.0, 226.0 / 255.0];

#[cfg(windows)]
use bytemuck::{Pod, Zeroable};
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader,
};

#[cfg(windows)]
const SHADER: &str = r#"
Texture2D<float4> outline_source : register(t2);
SamplerState outline_sampler : register(s2);

cbuffer OutlineUniforms : register(b2) {
    float2 inv_size;
    float2 offset;
    float4 color_opacity;
    float4 backdrop;
};

float4 vs_main(uint id : SV_VertexID) : SV_POSITION {
    float2 p = float2((id << 1) & 2, id & 2);
    return float4(p * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
}

float transmittance(float2 uv) {
    return 1.0 - outline_source.SampleLevel(outline_sampler, uv, 0.0).a;
}

float4 ps_main(float4 position : SV_POSITION) : SV_TARGET {
    float2 uv = position.xy * inv_size;
    // Load the center exactly so opaque interiors retain their original bytes.
    float4 source = outline_source.Load(int3(position.xy, 0));
    float center = 1.0 - source.a;
    float axes = transmittance(uv + float2(offset.x, 0.0))
               * transmittance(uv - float2(offset.x, 0.0))
               * transmittance(uv + float2(0.0, offset.y))
               * transmittance(uv - float2(0.0, offset.y));
    float corners = transmittance(uv + offset)
                  * transmittance(uv - offset)
                  * transmittance(uv + float2(offset.x, -offset.y))
                  * transmittance(uv + float2(-offset.x, offset.y));
    // Subset sums of +X, -X, +Y, -Y: center 4, axes 2, corners 1.
    float alpha = 1.0 - center * center * center * center * axes * axes * corners;
    float3 rgb = source.rgb + color_opacity.rgb * max(alpha - source.a, 0.0);
    float4 group = float4(rgb, alpha) * color_opacity.a;
    return group + backdrop * (1.0 - group.a);
}
"#;

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    inv_size: [f32; 2],
    offset: [f32; 2],
    color_opacity: [f32; 4],
    backdrop: [f32; 4],
}

#[cfg(windows)]
impl Uniforms {
    fn new(width: u32, height: u32, dpi: f32, opacity: f32, backdrop: Option<[f32; 3]>) -> Self {
        let inv_size = [1.0 / width as f32, 1.0 / height as f32];
        Self {
            inv_size,
            offset: inv_size.map(|value| value * dpi),
            color_opacity: [COLOR[0], COLOR[1], COLOR[2], opacity],
            backdrop: backdrop.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]),
        }
    }
}

#[cfg(windows)]
pub(crate) struct OutlineSource {
    pub(crate) texture: ID3D11Texture2D,
    pub(crate) view: ID3D11RenderTargetView,
    input: ID3D11ShaderResourceView,
}

#[cfg(windows)]
impl OutlineSource {
    pub(crate) fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
        };

        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        // Safety: the views own references to this single-sample device-local texture.
        unsafe {
            let mut texture = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .map_err(|err| format!("white outline source failed: {err}"))?;
            let texture = texture.ok_or("white outline source missing")?;
            let mut view = None;
            device
                .CreateRenderTargetView(&texture, None, Some(&mut view))
                .map_err(|err| format!("white outline target view failed: {err}"))?;
            let mut input = None;
            device
                .CreateShaderResourceView(&texture, None, Some(&mut input))
                .map_err(|err| format!("white outline input view failed: {err}"))?;
            Ok(Self {
                texture,
                view: view.ok_or("white outline target view missing")?,
                input: input.ok_or("white outline input view missing")?,
            })
        }
    }
}

#[cfg(windows)]
pub(crate) struct WhiteOutline {
    pub(crate) source: OutlineSource,
    uniforms: ID3D11Buffer,
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    depth: ID3D11DepthStencilState,
}

#[cfg(windows)]
fn compile_shader(
    entry: windows::core::PCSTR,
    profile: windows::core::PCSTR,
) -> Result<windows::Win32::Graphics::Direct3D::ID3DBlob, String> {
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};

    let mut blob = None;
    let mut errors = None;
    let source = SHADER.as_bytes();
    // Safety: source and entry strings outlive the synchronous compiler call.
    unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            None,
            None,
            None,
            entry,
            profile,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut blob,
            Some(&mut errors),
        )
        .map_err(|err| {
            let diagnostic = errors.as_ref().map_or(String::new(), |errors| {
                String::from_utf8_lossy(std::slice::from_raw_parts(
                    errors.GetBufferPointer().cast::<u8>(),
                    errors.GetBufferSize(),
                ))
                .trim_end_matches('\0')
                .to_owned()
            });
            format!("white outline shader compile failed: {err} {diagnostic}")
        })?;
    }
    blob.ok_or_else(|| "white outline shader bytecode missing".into())
}

#[cfg(windows)]
impl WhiteOutline {
    pub(crate) fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::core::s;

        let source = OutlineSource::new(device, width, height)?;
        let vs = compile_shader(s!("vs_main"), s!("vs_5_0"))?;
        let ps = compile_shader(s!("ps_main"), s!("ps_5_0"))?;
        // Safety: shader blobs and descriptors stay alive throughout device creation.
        unsafe {
            let mut vertex_shader = None;
            device
                .CreateVertexShader(
                    std::slice::from_raw_parts(
                        vs.GetBufferPointer().cast::<u8>(),
                        vs.GetBufferSize(),
                    ),
                    None,
                    Some(&mut vertex_shader),
                )
                .map_err(|err| format!("white outline vertex shader failed: {err}"))?;
            let mut pixel_shader = None;
            device
                .CreatePixelShader(
                    std::slice::from_raw_parts(
                        ps.GetBufferPointer().cast::<u8>(),
                        ps.GetBufferSize(),
                    ),
                    None,
                    Some(&mut pixel_shader),
                )
                .map_err(|err| format!("white outline pixel shader failed: {err}"))?;
            let mut uniforms = None;
            device
                .CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        ByteWidth: std::mem::size_of::<Uniforms>() as u32,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut uniforms),
                )
                .map_err(|err| format!("white outline constants failed: {err}"))?;
            let mut sampler = None;
            device
                .CreateSamplerState(
                    &D3D11_SAMPLER_DESC {
                        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                        AddressU: D3D11_TEXTURE_ADDRESS_BORDER,
                        AddressV: D3D11_TEXTURE_ADDRESS_BORDER,
                        AddressW: D3D11_TEXTURE_ADDRESS_BORDER,
                        BorderColor: [0.0; 4],
                        MaxAnisotropy: 1,
                        ComparisonFunc: D3D11_COMPARISON_NEVER,
                        MaxLOD: f32::MAX,
                        ..Default::default()
                    },
                    Some(&mut sampler),
                )
                .map_err(|err| format!("white outline sampler failed: {err}"))?;
            let mut raster = None;
            device
                .CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        DepthClipEnable: true.into(),
                        ..Default::default()
                    },
                    Some(&mut raster),
                )
                .map_err(|err| format!("white outline raster state failed: {err}"))?;
            let mut depth = None;
            device
                .CreateDepthStencilState(
                    &D3D11_DEPTH_STENCIL_DESC {
                        DepthEnable: false.into(),
                        DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
                        DepthFunc: D3D11_COMPARISON_ALWAYS,
                        ..Default::default()
                    },
                    Some(&mut depth),
                )
                .map_err(|err| format!("white outline depth state failed: {err}"))?;
            Ok(Self {
                source,
                uniforms: uniforms.ok_or("white outline constants missing")?,
                vertex_shader: vertex_shader.ok_or("white outline vertex shader missing")?,
                pixel_shader: pixel_shader.ok_or("white outline pixel shader missing")?,
                sampler: sampler.ok_or("white outline sampler missing")?,
                raster: raster.ok_or("white outline raster state missing")?,
                depth: depth.ok_or("white outline depth state missing")?,
            })
        }
    }

    pub(crate) fn draw(
        &self,
        context: &ID3D11DeviceContext,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        dpi: f32,
        opacity: f32,
        backdrop: Option<[f32; 3]>,
    ) {
        use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
        use windows::Win32::Graphics::Direct3D11::{D3D11_VIEWPORT, ID3D11InputLayout};

        let uniforms = Uniforms::new(size.0, size.1, dpi, opacity, backdrop);
        // Safety: the caller unbinds/resolves the source before it is sampled here.
        unsafe {
            context.UpdateSubresource(
                &self.uniforms,
                0,
                None,
                bytemuck::bytes_of(&uniforms).as_ptr().cast(),
                0,
                0,
            );
            context.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            context.OMSetDepthStencilState(&self.depth, 0);
            context.OMSetBlendState(None, None, u32::MAX);
            context.RSSetState(&self.raster);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: size.0 as f32,
                Height: size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.IASetInputLayout(None::<&ID3D11InputLayout>);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetShader(&self.pixel_shader, None);
            context.PSSetConstantBuffers(2, Some(&[Some(self.uniforms.clone())]));
            context.PSSetSamplers(2, Some(&[Some(self.sampler.clone())]));
            context.PSSetShaderResources(2, Some(&[Some(self.source.input.clone())]));
            context.Draw(3, 0);
        }
        Self::unbind(context);
    }

    /// Release context references too, not just the resource cache on disable.
    pub(crate) fn unbind(context: &ID3D11DeviceContext) {
        unsafe {
            context.PSSetShaderResources(2, Some(&[None]));
            context.PSSetSamplers(2, Some(&[None]));
            context.PSSetConstantBuffers(2, Some(&[None]));
            context.VSSetShader(None::<&ID3D11VertexShader>, None);
            context.PSSetShader(None::<&ID3D11PixelShader>, None);
            context.OMSetDepthStencilState(None::<&ID3D11DepthStencilState>, 0);
            context.RSSetState(None::<&ID3D11RasterizerState>);
        }
    }

    #[cfg(test)]
    pub(crate) fn cache_snapshot(&self) -> [usize; 9] {
        use windows::core::Interface;
        [
            self.source.texture.as_raw() as usize,
            self.source.view.as_raw() as usize,
            self.source.input.as_raw() as usize,
            self.uniforms.as_raw() as usize,
            self.vertex_shader.as_raw() as usize,
            self.pixel_shader.as_raw() as usize,
            self.sampler.as_raw() as usize,
            self.raster.as_raw() as usize,
            self.depth.as_raw() as usize,
        ]
    }
}

#[cfg(test)]
pub(crate) fn alpha_after_shadows(neighbors: [[f32; 3]; 3]) -> f32 {
    let weights = [[1, 2, 1], [2, 4, 2], [1, 2, 1]];
    let mut transmittance = 1.0;
    for (row, weights) in neighbors.into_iter().zip(weights) {
        for (alpha, weight) in row.into_iter().zip(weights) {
            for _ in 0..weight {
                transmittance *= 1.0 - alpha;
            }
        }
    }
    1.0 - transmittance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_direction_subset_sums_have_the_nine_sample_multiplicities() {
        let directions = [(1_i32, 0_i32), (-1, 0), (0, 1), (0, -1)];
        let mut weights = [[0; 3]; 3];
        for subset in 0..16 {
            let mut position = (0, 0);
            for (bit, (x, y)) in directions.into_iter().enumerate() {
                if subset & (1 << bit) != 0 {
                    position.0 += x;
                    position.1 += y;
                }
            }
            weights[(position.1 + 1) as usize][(position.0 + 1) as usize] += 1;
        }
        assert_eq!(weights, [[1, 2, 1], [2, 4, 2], [1, 2, 1]]);
    }

    #[test]
    fn nine_sample_alpha_equals_four_successive_source_over_shadows() {
        const SIDE: usize = 11;
        let mut original = [[0.0_f32; SIDE]; SIDE];
        for (y, row) in original.iter_mut().enumerate().take(8).skip(3) {
            for (x, alpha) in row.iter_mut().enumerate().take(8).skip(3) {
                *alpha = [0.0, 0.125, 0.3, 0.5, 0.75, 1.0][(x * 3 + y) % 6];
            }
        }
        let mut composed = original;
        for (dx, dy) in [(1_isize, 0_isize), (-1, 0), (0, 1), (0, -1)] {
            let source = composed;
            for (y, row) in composed.iter_mut().enumerate() {
                for (x, alpha) in row.iter_mut().enumerate() {
                    let (sx, sy) = (x as isize - dx, y as isize - dy);
                    let shadow =
                        if (0..SIDE as isize).contains(&sx) && (0..SIDE as isize).contains(&sy) {
                            source[sy as usize][sx as usize]
                        } else {
                            0.0
                        };
                    *alpha = source[y][x] + shadow * (1.0 - source[y][x]);
                }
            }
        }
        for (y, row) in composed.iter().enumerate().take(SIDE - 1).skip(1) {
            for (x, &alpha) in row.iter().enumerate().take(SIDE - 1).skip(1) {
                let neighbors = std::array::from_fn(|dy| {
                    std::array::from_fn(|dx| original[y + dy - 1][x + dx - 1])
                });
                assert!((alpha_after_shadows(neighbors) - alpha).abs() < 0.000001);
            }
        }
    }

    #[test]
    fn overlapping_shadows_are_not_max_alpha_dilation_or_an_internal_outline() {
        let mut neighbors = [[0.0; 3]; 3];
        neighbors[1][1] = 0.5;
        assert_eq!(alpha_after_shadows(neighbors), 0.9375);
        neighbors = [[0.0; 3]; 3];
        neighbors[1][0] = 0.5;
        assert_eq!(alpha_after_shadows(neighbors), 0.75);
        neighbors = [[0.0; 3]; 3];
        neighbors[0][0] = 0.5;
        assert_eq!(alpha_after_shadows(neighbors), 0.5);
        neighbors[1][1] = 1.0;
        assert_eq!(alpha_after_shadows(neighbors), 1.0);
        assert_eq!(COLOR.map(|v| (v * 255.0).round() as u8), [241, 238, 226]);
    }

    #[cfg(windows)]
    #[test]
    fn uniforms_keep_physical_dpi_offsets_and_hlsl_alignment() {
        for (width, height) in [(660, 480), (650, 520), (740, 520)] {
            for dpi in [0.8, 1.0, 1.25, 2.0] {
                let uniforms = Uniforms::new(width, height, dpi, 0.4, Some([0.0, 1.0, 0.0]));
                assert!((uniforms.offset[0] * width as f32 - dpi).abs() < 0.000001);
                assert!((uniforms.offset[1] * height as f32 - dpi).abs() < 0.000001);
                assert_eq!(uniforms.color_opacity, [COLOR[0], COLOR[1], COLOR[2], 0.4]);
                assert_eq!(uniforms.backdrop, [0.0, 1.0, 0.0, 1.0]);
            }
        }
        assert_eq!(std::mem::offset_of!(Uniforms, offset), 8);
        assert_eq!(std::mem::offset_of!(Uniforms, color_opacity), 16);
        assert_eq!(std::mem::offset_of!(Uniforms, backdrop), 32);
        assert_eq!(std::mem::size_of::<Uniforms>(), 48);
    }
}
