//! D3D11 backend: presents premultiplied BGRA through DirectComposition or
//! reads it back for offscreen captures.
//!
//! Chosen for Windows because a D3D11 device costs roughly 30 MB of working set
//! against the D3D12 device's ~150 MB, and the whole scene is flat colours —
//! there is nothing wgpu's abstraction buys us here. The HLSL mirrors the WGSL
//! in `scene.wgsl`; keep the two in sync.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use sevenpaws_platform::head_pick::{HeadGeometry, HeadHitTest};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext,
    ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_D32_FLOAT, DXGI_SAMPLE_DESC,
};

use super::Anim;
use crate::coat::Coat;
use crate::key_chip_draw::KeyChipDraw;
use crate::keys;
use crate::mouse;
use crate::readback;
use crate::scene::{self, Scene};
#[cfg(test)]
use crate::tail;
use crate::texture::CoatTexture;
#[cfg(test)]
use crate::texture::UNTEXTURED;
use crate::white_outline::{OutlineSource, WhiteOutline};

const SHADER: &str = r#"
Texture2DArray<float4> coat_maps : register(t0);
SamplerState coat_sampler : register(s0);

cbuffer Uniforms : register(b0) {
    float4x4 view_proj;
    float4 body;   // x: sideways shear, y: forward shear, z: breath, w: squat
    float4 head;   // x: turn, y: nod, z: tilt, w: head drop
    float4 pivot;  // head rotation pivot (world), w: body widen
    float4 motion;
    float opacity;
};

struct VSIn {
    float3 position : POSITION;
    float3 color : COLOR;
    uint group : GROUP;
    float2 coat_uv : TEXCOORD0;
};

struct VSOut {
    float4 clip : SV_POSITION;
    centroid float3 color : COLOR;
    float2 coat_uv : TEXCOORD0;
    nointerpolation uint layer : TEXCOORD1;
};

VSOut vs_main(VSIn input) {
    float3 p = input.position;
    // Body: shear about the desk line plus breathing.
    if (input.group == 3u) {
        p = float3(p.x * (pivot.w + 0.012 * (1.0 + motion.z) * body.z - 0.03 * motion.x) + body.x * p.y,
                   p.y * body.w * (1.0 - body.y * body.y * 0.35) * (1.0 + 0.012 * body.z + 0.05 * motion.x),
                   p.z * (motion.y + 0.02 * body.z) + body.y * p.y);
    }
    // Head: rides the sheared body but rotates rigidly about its own centre,
    // tilt then turn then nod (the reference's Euler XYZ order).
    if (input.group == 4u) {
        float squash = 1.0 - body.y * body.y * 0.35;
        float3 center = float3(pivot.x + body.x * pivot.y,
                               pivot.y * squash * body.w + head.w,
                               pivot.z + body.y * pivot.y);
        float3 q = p - pivot.xyz;
        float cz = cos(head.z);
        float sz = sin(head.z);
        q = float3(q.x * cz - q.y * sz, q.x * sz + q.y * cz, q.z);
        float cy = cos(head.x);
        float sy = sin(head.x);
        q = float3(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy);
        float cx = cos(head.y);
        float sxr = sin(head.y);
        q = float3(q.x, q.y * cx - q.z * sxr, q.y * sxr + q.z * cx);
        q.y *= squash;
        p = q + center;
    }
    if (input.group == 5u) {
        float3 q = p - float3(0.0, 0.0, 0.08);
        float c = cos(motion.w);
        float s = sin(motion.w);
        p = float3(q.x * c - q.y * s, q.x * s + q.y * c, q.z) + float3(0.0, 0.0, 0.08);
    }
    VSOut output;
    output.clip = mul(view_proj, float4(p, 1.0));
    output.color = input.color;
    output.coat_uv = input.coat_uv;
    output.layer = input.coat_uv.y < 0.0 ? 4u : input.group == 9u ? 3u : input.group == 8u ? 2u : (input.group == 4u || input.group == 7u) ? 1u : 0u;
    return output;
}

float4 ps_main(VSOut input) : SV_TARGET {
    float2 dx = ddx(input.coat_uv), dy = ddy(input.coat_uv);
    float3 color = input.color;
    if (input.layer < 4u) {
        color = coat_maps.SampleGrad(coat_sampler, float3(input.coat_uv, input.layer), dx, dy).rgb;
    }
    return float4(color * opacity, opacity);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    group: u32,
    coat_uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    body: [f32; 4],
    head: [f32; 4],
    pivot: [f32; 4],
    motion: [f32; 4],
    opacity: f32,
    _padding: [f32; 3],
}

impl Uniforms {
    fn new(width: u32, height: u32, anim: Anim, sway: f32, opacity: f32) -> Self {
        Self {
            view_proj: scene::view_proj(width, height).to_cols_array_2d(),
            body: [anim.shear_x, anim.fwd, anim.breath, anim.squat],
            head: [anim.turn, anim.nod, anim.tilt, anim.head_drop],
            pivot: [
                scene::HEAD_PIVOT[0],
                scene::HEAD_PIVOT[1],
                scene::HEAD_PIVOT[2],
                anim.widen,
            ],
            motion: [anim.bounce, anim.depth, anim.loaf, sway],
            opacity,
            _padding: [0.0; 3],
        }
    }
}

pub struct SceneRenderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    geometry: Geometry,
    coat_id: &'static str,
    coat_revision: u64,
    chip_draw: Option<Result<KeyChipDraw, String>>,
    white_outline: Option<WhiteOutline>,
    uniform_buffer: windows::Win32::Graphics::Direct3D11::ID3D11Buffer,
    target: RenderTarget,
    samples: u32,
    multisampled: Option<ColorTarget>,
    depth_view: ID3D11DepthStencilView,
    input_layout: windows::Win32::Graphics::Direct3D11::ID3D11InputLayout,
    vertex_shader: windows::Win32::Graphics::Direct3D11::ID3D11VertexShader,
    pixel_shader: windows::Win32::Graphics::Direct3D11::ID3D11PixelShader,
    /// No culling for the double-sided body, front culling for outline shells.
    raster_any: windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState,
    raster_back: windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState,
    depth_state: windows::Win32::Graphics::Direct3D11::ID3D11DepthStencilState,
    opacity: f32,
    backdrop: Option<[f32; 3]>,
    /// Face patches regenerate per frame, so they live in a dynamic buffer
    /// drawn with the same pipeline after the static scene.
    face_vertex_buffer: Option<windows::Win32::Graphics::Direct3D11::ID3D11Buffer>,
    face_index_buffer: Option<windows::Win32::Graphics::Direct3D11::ID3D11Buffer>,
    face_vertex_capacity: u32,
    face_index_capacity: u32,
    dyn_front_count: u32,
    dyn_back_count: u32,
    dynamic_cache: crate::dynamic_cache::DynamicCache,
    vertices_scratch: Vec<Vertex>,
    indices_scratch: Vec<u32>,
    uploaded_indices: Vec<u32>,
    dynamic_head: Arc<HeadGeometry>,
    handoff_old: Option<crate::handoff::Snapshot>,
    handoff_new: Option<crate::handoff::Snapshot>,
    handoff_pose: Option<super::HandoffPose>,
    handoff_desk: Option<Geometry>,
    handoff_regions: Vec<[f32; 4]>,
    width: u32,
    height: u32,
}

enum RenderTarget {
    Window(SwapTarget),
    Offscreen(OffscreenTarget),
}

impl RenderTarget {
    fn color(&mut self, device: &ID3D11Device) -> Result<&ColorTarget, String> {
        match self {
            Self::Window(swap) => swap.color(device),
            Self::Offscreen(target) => Ok(&target.color),
        }
    }
}

struct OffscreenTarget {
    color: ColorTarget,
    staging: ID3D11Texture2D,
}

struct ColorTarget {
    texture: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
}

fn sample_count(device: &ID3D11Device) -> u32 {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_FORMAT_SUPPORT_MULTISAMPLE_RENDERTARGET, D3D11_FORMAT_SUPPORT_MULTISAMPLE_RESOLVE,
    };
    let required = (D3D11_FORMAT_SUPPORT_MULTISAMPLE_RENDERTARGET.0
        | D3D11_FORMAT_SUPPORT_MULTISAMPLE_RESOLVE.0) as u32;
    unsafe {
        let support = device
            .CheckFormatSupport(DXGI_FORMAT_B8G8R8A8_UNORM)
            .unwrap_or(0);
        if support & required != required {
            return 1;
        }
        [4, 2, 1]
            .into_iter()
            .find(|&count| {
                if count > crate::dynamic_cache::requested_samples() {
                    return false;
                }
                if count == 1 {
                    return true;
                }
                [DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_D32_FLOAT]
                    .into_iter()
                    .all(|format| {
                        device
                            .CheckMultisampleQualityLevels(format, count)
                            .is_ok_and(|levels| levels > 0)
                    })
            })
            .unwrap_or(1)
    }
}

fn texture_desc(
    width: u32,
    height: u32,
    samples: u32,
) -> windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC {
    use windows::Win32::Graphics::Direct3D11::*;
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: samples,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    }
}

impl ColorTarget {
    fn new(device: &ID3D11Device, width: u32, height: u32, samples: u32) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::*;
        let desc = D3D11_TEXTURE2D_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..texture_desc(width, height, samples)
        };
        let mut texture = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .map_err(|err| format!("color target failed ({samples} samples): {err}"))?;
        }
        Self::from_texture(device, texture.ok_or("color target missing")?)
    }

    fn from_texture(device: &ID3D11Device, texture: ID3D11Texture2D) -> Result<Self, String> {
        let mut view = None;
        unsafe {
            device
                .CreateRenderTargetView(&texture, None, Some(&mut view))
                .map_err(|err| format!("target view failed: {err}"))?;
        }
        Ok(Self {
            texture,
            view: view.ok_or("target view missing")?,
        })
    }
}

impl OffscreenTarget {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::*;
        let color = ColorTarget::new(device, width, height, 1)?;
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..texture_desc(width, height, 1)
        };
        unsafe {
            let mut staging = None;
            device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                .map_err(|err| format!("staging texture failed: {err}"))?;
            Ok(Self {
                color,
                staging: staging.ok_or("staging texture missing")?,
            })
        }
    }
}

fn create_depth_view(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    samples: u32,
) -> Result<ID3D11DepthStencilView, String> {
    use windows::Win32::Graphics::Direct3D11::*;
    let desc = D3D11_TEXTURE2D_DESC {
        Format: DXGI_FORMAT_D32_FLOAT,
        BindFlags: D3D11_BIND_DEPTH_STENCIL.0 as u32,
        ..texture_desc(width, height, samples)
    };
    unsafe {
        let mut depth = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut depth))
            .map_err(|err| format!("depth target failed: {err}"))?;
        let mut view = None;
        device
            .CreateDepthStencilView(&depth.ok_or("depth target missing")?, None, Some(&mut view))
            .map_err(|err| format!("depth view failed: {err}"))?;
        view.ok_or_else(|| "depth view missing".into())
    }
}

struct Geometry {
    vertices: ID3D11Buffer,
    indices: ID3D11Buffer,
    front_count: u32,
    back_count: u32,
    hit_regions: Vec<[f32; 4]>,
    head: Arc<HeadGeometry>,
}

impl Geometry {
    fn upload(
        device: &ID3D11Device,
        scene: Scene,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BIND_INDEX_BUFFER, D3D11_BIND_VERTEX_BUFFER,
        };

        let hit_regions = scene.hit_regions(scene::view_proj(width, height));
        let head = crate::head_pick::geometry(
            &scene.positions,
            &scene.groups,
            &scene.indices,
            &scene.back_indices,
        );
        let vertices: Vec<Vertex> = scene
            .positions
            .into_iter()
            .zip(scene.colors)
            .zip(scene.groups)
            .zip(scene.coat_uvs)
            .map(|(((position, color), group), coat_uv)| Vertex {
                position,
                color,
                group,
                coat_uv,
            })
            .collect();
        let front_count = scene.indices.len() as u32;
        let back_count = scene.back_indices.len() as u32;
        let mut indices = scene.indices;
        indices.extend(scene.back_indices);
        unsafe {
            Ok(Self {
                vertices: create_buffer(device, &vertices, D3D11_BIND_VERTEX_BUFFER)?,
                indices: create_buffer(device, &indices, D3D11_BIND_INDEX_BUFFER)?,
                front_count,
                back_count,
                hit_regions,
                head,
            })
        }
    }
}

struct SwapTarget {
    swapchain: windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    color: Option<ColorTarget>,
    _composition: windows::Win32::Graphics::DirectComposition::IDCompositionDevice,
    _visual: windows::Win32::Graphics::DirectComposition::IDCompositionVisual,
    _target: windows::Win32::Graphics::DirectComposition::IDCompositionTarget,
}

impl SwapTarget {
    fn resize(
        &mut self,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        use windows::Win32::Graphics::Dxgi::{Common::DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG};
        unsafe {
            // ResizeBuffers needs all references to the old buffers released.
            context.OMSetRenderTargets(None, None);
            self.color = None;
            context.Flush();
            self.swapchain
                .ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .map_err(|err| format!("ResizeBuffers failed: {err}"))
        }
    }

    fn color(&mut self, device: &ID3D11Device) -> Result<&ColorTarget, String> {
        if self.color.is_none() {
            let back = unsafe {
                self.swapchain
                    .GetBuffer(0)
                    .map_err(|err| format!("swap chain buffer failed: {err}"))?
            };
            self.color = Some(ColorTarget::from_texture(device, back)?);
        }
        Ok(self.color.as_ref().unwrap())
    }
}

impl SceneRenderer {
    /// Offscreen renderer used for screenshots.
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        Self::build(width, height, None)
    }

    /// Window renderer: draws into a DirectComposition swap chain, so frames
    /// go to the desktop without any GPU-to-CPU readback.
    pub fn new_for_window(hwnd_raw: isize, width: u32, height: u32) -> Result<Self, String> {
        Self::build(width, height, Some(hwnd_raw))
    }

    fn build(width: u32, height: u32, window: Option<isize>) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
        use windows::Win32::Graphics::Direct3D::{
            D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0,
        };
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32B32_FLOAT,
        };
        use windows::core::{Interface, s};

        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        let coat = crate::coat::active();
        let scene = Scene::build(&coat);
        println!(
            "[7paws] scene: {} vertices, {} + {} triangles",
            scene.positions.len(),
            scene.indices.len() / 3,
            scene.back_indices.len() / 3
        );

        // Safety: standard D3D11 device creation; all handles are owned here.
        unsafe {
            let mut device = None;
            let mut context = None;
            let mut level = D3D_FEATURE_LEVEL_11_0;
            D3D11CreateDevice(
                None::<&windows::Win32::Graphics::Dxgi::IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
            .map_err(|err| format!("D3D11CreateDevice failed: {err}"))?;
            let device = device.ok_or("D3D11 returned no device")?;
            let context = context.ok_or("D3D11 returned no context")?;
            println!("[7paws] d3d11 device: feature level {:?}", level);
            crate::rss_probe("after d3d11 device");

            let geometry = Geometry::upload(&device, scene, width, height)?;
            init_coat_sampler(&device, &context)?;
            bind_coat(&device, &context, &coat)?;

            let uniform_buffer = {
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Uniforms>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                };
                let mut buffer = None;
                device
                    .CreateBuffer(&desc, None, Some(&mut buffer))
                    .map_err(|err| format!("constant buffer failed: {err}"))?;
                buffer.ok_or("constant buffer missing")?
            };
            let initial_uniforms = Uniforms::new(width, height, Anim::default(), 0.0, 1.0);
            let uniform_bytes = bytemuck::bytes_of(&initial_uniforms);
            context.UpdateSubresource(
                &uniform_buffer,
                0,
                None,
                uniform_bytes.as_ptr() as *const _,
                0,
                0,
            );

            let samples = sample_count(&device);
            println!("[7paws] MSAA samples: {samples}");
            let multisampled = (samples > 1)
                .then(|| ColorTarget::new(&device, width, height, samples))
                .transpose()?;
            let depth_view = create_depth_view(&device, width, height, samples)?;
            let target = match window {
                Some(hwnd_raw) => {
                    RenderTarget::Window(create_swap_target(&device, hwnd_raw, width, height)?)
                }
                None => RenderTarget::Offscreen(OffscreenTarget::new(&device, width, height)?),
            };

            let mut vertex_blob = None;
            let mut pixel_blob = None;
            let mut errors = None;
            let source = SHADER.as_bytes();
            D3DCompile(
                source.as_ptr() as *const _,
                source.len(),
                None,
                None,
                None,
                s!("vs_main"),
                s!("vs_5_0"),
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut vertex_blob,
                Some(&mut errors),
            )
            .map_err(|err| format!("vertex shader compile failed: {err}"))?;
            D3DCompile(
                source.as_ptr() as *const _,
                source.len(),
                None,
                None,
                None,
                s!("ps_main"),
                s!("ps_5_0"),
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut pixel_blob,
                Some(&mut errors),
            )
            .map_err(|err| format!("pixel shader compile failed: {err}"))?;
            let vertex_blob = vertex_blob.ok_or("missing vertex bytecode")?;
            let pixel_blob = pixel_blob.ok_or("missing pixel bytecode")?;
            let vs_bytes = std::slice::from_raw_parts(
                vertex_blob.GetBufferPointer() as *const u8,
                vertex_blob.GetBufferSize(),
            );
            let ps_bytes = std::slice::from_raw_parts(
                pixel_blob.GetBufferPointer() as *const u8,
                pixel_blob.GetBufferSize(),
            );
            let mut vertex_shader = None;
            device
                .CreateVertexShader(vs_bytes, None, Some(&mut vertex_shader))
                .map_err(|err| format!("CreateVertexShader failed: {err}"))?;
            let vertex_shader = vertex_shader.ok_or("vertex shader missing")?;
            let mut pixel_shader = None;
            device
                .CreatePixelShader(ps_bytes, None, Some(&mut pixel_shader))
                .map_err(|err| format!("CreatePixelShader failed: {err}"))?;
            let pixel_shader = pixel_shader.ok_or("pixel shader missing")?;

            let layout_desc = D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("POSITION"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32B32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            };
            let color_desc = D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("COLOR"),
                AlignedByteOffset: 12,
                Format: DXGI_FORMAT_R32G32B32_FLOAT,
                InputSlot: 0,
                SemanticIndex: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            };
            let group_desc = D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("GROUP"),
                AlignedByteOffset: 24,
                Format: DXGI_FORMAT_R32_UINT,
                InputSlot: 0,
                SemanticIndex: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            };
            let uv_desc = D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("TEXCOORD"),
                Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32G32_FLOAT,
                AlignedByteOffset: 28,
                ..Default::default()
            };
            let mut input_layout = None;
            device
                .CreateInputLayout(
                    &[layout_desc, color_desc, group_desc, uv_desc],
                    vs_bytes,
                    Some(&mut input_layout),
                )
                .map_err(|err| format!("CreateInputLayout failed: {err}"))?;
            let input_layout = input_layout.ok_or("input layout missing")?;

            let raster_any = create_rasterizer(&device, D3D11_CULL_NONE, samples > 1)?;
            let raster_back = create_rasterizer(&device, D3D11_CULL_FRONT, samples > 1)?;

            let depth_state = {
                let desc = D3D11_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D11_COMPARISON_LESS,
                    ..Default::default()
                };
                let mut state = None;
                device
                    .CreateDepthStencilState(&desc, Some(&mut state))
                    .map_err(|err| format!("depth state failed: {err}"))?;
                state.ok_or("depth state missing")?
            };

            let _ = device.cast::<windows::core::IUnknown>();
            Ok(Self {
                device,
                context,
                geometry,
                coat_id: coat.id,
                coat_revision: crate::coat::revision(),
                chip_draw: None,
                white_outline: None,
                uniform_buffer,
                target,
                samples,
                multisampled,
                depth_view,
                input_layout,
                vertex_shader,
                pixel_shader,
                raster_any,
                raster_back,
                depth_state,
                opacity: 1.0,
                backdrop: None,
                face_vertex_buffer: None,
                face_index_buffer: None,
                face_vertex_capacity: 0,
                face_index_capacity: 0,
                dyn_front_count: 0,
                dyn_back_count: 0,
                dynamic_cache: crate::dynamic_cache::DynamicCache::default(),
                vertices_scratch: Vec::new(),
                indices_scratch: Vec::new(),
                uploaded_indices: Vec::new(),
                dynamic_head: Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
                handoff_old: None,
                handoff_new: None,
                handoff_pose: None,
                handoff_desk: None,
                handoff_regions: Vec::new(),
                width,
                height,
            })
        }
    }

    /// Window-normalized hit rectangles, head first.
    pub fn hit_regions(&self) -> &[[f32; 4]] {
        if self.handoff_pose.is_some() && !self.handoff_regions.is_empty() {
            return &self.handoff_regions;
        }
        &self.geometry.hit_regions
    }

    pub fn head_hit_test(&self, anim: Anim) -> HeadHitTest {
        if self.handoff_pose.is_some() {
            return crate::head_pick::hit_test(
                self.width,
                self.height,
                Anim::default(),
                [
                    Arc::clone(&self.dynamic_head),
                    Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
                ],
            );
        }
        crate::head_pick::hit_test(
            self.width,
            self.height,
            anim,
            [
                Arc::clone(&self.geometry.head),
                Arc::clone(&self.dynamic_head),
            ],
        )
    }

    /// Rebuilds the selected scene even if only the layout or coat changed.
    pub fn reconfigure(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        let coat = crate::coat::active();
        let geometry = Geometry::upload(&self.device, Scene::build(&coat), width, height)?;
        if (width, height) != (self.width, self.height) {
            let multisampled = (self.samples > 1)
                .then(|| ColorTarget::new(&self.device, width, height, self.samples))
                .transpose()?;
            let depth_view = create_depth_view(&self.device, width, height, self.samples)?;
            let outline_source = self
                .white_outline
                .as_ref()
                .map(|_| OutlineSource::new(&self.device, width, height))
                .transpose()?;
            match &mut self.target {
                RenderTarget::Window(swap) => {
                    swap.resize(&self.context, width, height)?;
                    swap.color(&self.device)?;
                }
                RenderTarget::Offscreen(target) => {
                    *target = OffscreenTarget::new(&self.device, width, height)?
                }
            }
            self.multisampled = multisampled;
            self.depth_view = depth_view;
            if let (Some(outline), Some(source)) = (&mut self.white_outline, outline_source) {
                outline.source = source;
            }
            self.width = width;
            self.height = height;
        }
        if coat.id != self.coat_id || crate::coat::revision() != self.coat_revision {
            bind_coat(&self.device, &self.context, &coat)?;
            self.coat_id = coat.id;
            self.coat_revision = crate::coat::revision();
        }
        self.geometry = geometry;
        if self.handoff_old.is_some() {
            self.handoff_new = Some(crate::handoff::Snapshot::capture());
            self.handoff_desk = Some(Geometry::upload(
                &self.device,
                crate::handoff::desk(),
                width,
                height,
            )?);
            if let (Some(old), Some(new)) = (&self.handoff_old, &self.handoff_new) {
                bind_handoff_coats(&self.device, &self.context, &new.maps, &old.maps)?;
            }
        }
        // Reuse dynamic buffer capacity, but force an upload on the next frame.
        self.dyn_front_count = 0;
        self.dyn_back_count = 0;
        self.dynamic_cache = crate::dynamic_cache::DynamicCache::default();
        Ok(())
    }

    pub fn prepare_handoff(&mut self) {
        self.handoff_old = Some(crate::handoff::Snapshot::capture());
    }

    pub fn set_handoff(&mut self, pose: Option<super::HandoffPose>) {
        let was_active = self.handoff_pose.is_some();
        self.handoff_pose = pose;
        if pose.is_none() && (was_active || self.handoff_old.is_some()) {
            self.handoff_old = None;
            self.handoff_new = None;
            self.handoff_desk = None;
            self.handoff_regions.clear();
            self.dyn_front_count = 0;
            self.dyn_back_count = 0;
            self.dynamic_cache = crate::dynamic_cache::DynamicCache::default();
            if let Err(err) = bind_coat(&self.device, &self.context, &crate::coat::active()) {
                eprintln!("[7paws] cannot restore coat: {err}");
            }
        }
    }

    /// Sets the opacity of the whole scene for the next frame.
    pub fn set_opacity(&mut self, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("opacity must be finite".into());
        }
        self.opacity = value.clamp(0.0, 1.0);
        Ok(())
    }

    pub fn set_white_outline(&mut self, enabled: bool) -> Result<(), String> {
        if enabled {
            if self.white_outline.is_none() {
                self.white_outline =
                    Some(WhiteOutline::new(&self.device, self.width, self.height)?);
            }
        } else if self.white_outline.is_some() {
            WhiteOutline::unbind(&self.context);
            self.white_outline = None;
        }
        Ok(())
    }

    pub fn set_capture_background(&mut self, color: Option<u32>) {
        self.backdrop = color.map(crate::coat::rgb);
    }

    /// Renders one frame and returns tightly packed premultiplied BGRA pixels.
    /// Draws one frame. `rebuild_meshes` is false while only the uniforms move
    /// (breathing, head turn): the previous dynamic vertices are reused, which
    /// is what keeps an idle cat at a few tenths of a percent CPU.
    pub fn render(&mut self, frame: &crate::scene_render::Frame) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::*;

        let pixels_len = (self.width * self.height * 4) as usize;
        let (opacity, clear) = match self.backdrop {
            Some([r, g, b]) => (1.0, [r, g, b, 1.0]),
            None => (self.opacity, [0.0; 4]),
        };
        let (scene_opacity, clear) = if self.white_outline.is_some() {
            (1.0, [0.0; 4])
        } else {
            (opacity, clear)
        };
        // Safety: every handle was created by this renderer on the same device.
        unsafe {
            let uniforms = Uniforms::new(
                self.width,
                self.height,
                frame.anim,
                frame.tail.sway,
                scene_opacity,
            );
            let uniform = bytemuck::bytes_of(&uniforms);
            self.context.UpdateSubresource(
                &self.uniform_buffer,
                0,
                None,
                uniform.as_ptr() as *const _,
                0,
                0,
            );

            let draw_view = if let Some(source) = &self.multisampled {
                &source.view
            } else if let Some(outline) = &self.white_outline {
                &outline.source.view
            } else if let Ok(target) = self.target.color(&self.device) {
                &target.view
            } else {
                return Vec::new();
            };
            self.context.ClearRenderTargetView(draw_view, &clear);
            self.context
                .ClearDepthStencilView(&self.depth_view, D3D11_CLEAR_DEPTH.0, 1.0, 0);
            self.context
                .OMSetRenderTargets(Some(&[Some(draw_view.clone())]), Some(&self.depth_view));
            self.context.OMSetDepthStencilState(&self.depth_state, 0);
            // Only the depth winner supplies premultiplied RGBA, even where meshes overlap.
            self.context.OMSetBlendState(None, None, u32::MAX);
            let viewport = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.width as f32,
                Height: self.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[viewport]));
            self.context.IASetPrimitiveTopology(
                windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            );
            self.context.IASetInputLayout(&self.input_layout);
            self.context.VSSetShader(&self.vertex_shader, None);
            self.context.PSSetShader(&self.pixel_shader, None);
            let constants = [Some(self.uniform_buffer.clone())];
            self.context.VSSetConstantBuffers(0, Some(&constants));
            self.context.PSSetConstantBuffers(0, Some(&constants));
            let geometry = self
                .handoff_desk
                .as_ref()
                .filter(|_| self.handoff_pose.is_some())
                .unwrap_or(&self.geometry);
            let vertex_buffers = [Some(geometry.vertices.clone())];
            let strides = [std::mem::size_of::<Vertex>() as u32];
            let offsets = [0u32];
            self.context.IASetVertexBuffers(
                0,
                1,
                Some(vertex_buffers.as_ptr()),
                Some(strides.as_ptr()),
                Some(offsets.as_ptr()),
            );
            self.context.IASetIndexBuffer(
                &geometry.indices,
                windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
                0,
            );

            self.context.RSSetState(&self.raster_any);
            self.context.DrawIndexed(geometry.front_count, 0, 0);
            if geometry.back_count > 0 {
                self.context.RSSetState(&self.raster_back);
                self.context
                    .DrawIndexed(geometry.back_count, geometry.front_count, 0);
            }

            let has_dynamic = self.dyn_front_count > 0 || self.dyn_back_count > 0;
            let uploaded = (!has_dynamic || frame.rebuild || self.handoff_pose.is_some())
                && self.upload_dynamic(frame);
            if (uploaded || has_dynamic)
                && let (Some(vb), Some(ib)) = (&self.face_vertex_buffer, &self.face_index_buffer)
            {
                let buffers = [Some(vb.clone())];
                let strides = [std::mem::size_of::<Vertex>() as u32];
                let offsets = [0u32];
                self.context.IASetVertexBuffers(
                    0,
                    1,
                    Some(buffers.as_ptr()),
                    Some(strides.as_ptr()),
                    Some(offsets.as_ptr()),
                );
                self.context.IASetIndexBuffer(
                    ib,
                    windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
                    0,
                );
                self.context.RSSetState(&self.raster_any);
                self.context.DrawIndexed(self.dyn_front_count, 0, 0);
                if self.dyn_back_count > 0 {
                    self.context.RSSetState(&self.raster_back);
                    self.context
                        .DrawIndexed(self.dyn_back_count, self.dyn_front_count, 0);
                }
            }

            if self.multisampled.is_some() || self.white_outline.is_some() {
                self.context.OMSetRenderTargets(None, None);
            }
            if let Some(source) = &self.multisampled {
                let destination = if let Some(outline) = &self.white_outline {
                    &outline.source.texture
                } else if let Ok(target) = self.target.color(&self.device) {
                    &target.texture
                } else {
                    return Vec::new();
                };
                // Average coverage and premultiplied color into the single-sample output.
                self.context.ResolveSubresource(
                    destination,
                    0,
                    &source.texture,
                    0,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                );
            }
            if let Some(outline) = &self.white_outline {
                let Ok(target) = self.target.color(&self.device) else {
                    return Vec::new();
                };
                outline.draw(
                    &self.context,
                    &target.view,
                    (self.width, self.height),
                    frame.chip_dpi,
                    opacity,
                    self.backdrop,
                );
            }

            if !frame.chips.is_empty() || frame.sleep_z.is_some() || self.chip_draw.is_some() {
                let draw = self.chip_draw.get_or_insert_with(|| {
                    KeyChipDraw::new(&self.device).inspect_err(|err| eprintln!("[7paws] {err}"))
                });
                if let Ok(draw) = draw
                    && let Ok(target) = self.target.color(&self.device)
                {
                    self.context.RSSetState(&self.raster_any);
                    draw.draw(
                        &self.context,
                        &target.view,
                        frame,
                        (self.width, self.height),
                        opacity,
                    );
                }
            }

            let target = match &self.target {
                RenderTarget::Window(swap) => {
                    // DWM composites the premultiplied surface; the frame loop paces itself.
                    let _ = swap
                        .swapchain
                        .Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
                    return Vec::new();
                }
                RenderTarget::Offscreen(target) => target,
            };

            self.context
                .CopyResource(&target.staging, &target.color.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&target.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_err()
            {
                return vec![0; pixels_len];
            }
            let pixels = readback::tight_rows(
                std::slice::from_raw_parts(
                    mapped.pData as *const u8,
                    mapped.RowPitch as usize * self.height as usize,
                ),
                self.width,
                self.height,
                mapped.RowPitch,
            );
            self.context.Unmap(&target.staging, 0);
            pixels
        }
    }

    /// Rebuilds and uploads everything that moves every frame: face patches
    /// (group CAT, lean) and keycaps (static group). `false` when there is
    /// nothing to draw.
    unsafe fn upload_dynamic(&mut self, frame: &crate::scene_render::Frame) -> bool {
        let mut cache = std::mem::take(&mut self.dynamic_cache);
        let uploaded = unsafe { self.upload_dynamic_cached(frame, &mut cache) };
        self.dynamic_cache = cache;
        uploaded
    }

    unsafe fn upload_dynamic_cached(
        &mut self,
        frame: &crate::scene_render::Frame,
        cache: &mut crate::dynamic_cache::DynamicCache,
    ) -> bool {
        use windows::Win32::Graphics::Direct3D11::*;
        let active = self.handoff_pose.is_some();
        if !active && !cache.update(frame) && (self.dyn_front_count > 0 || self.dyn_back_count > 0)
        {
            return true;
        }
        let handoff_scene;
        let dynamic = if let (Some(pose), Some(old), Some(new)) =
            (self.handoff_pose, &self.handoff_old, &self.handoff_new)
        {
            let mut dynamic = keys::build(scene::keys(), &frame.keys);
            dynamic.extend(&mouse::build(frame.mouse));
            let mut posed = crate::handoff::build(old, new, pose);
            self.handoff_regions = posed.hit_regions(scene::view_proj(self.width, self.height));
            crate::handoff::append_dynamic(
                &mut posed,
                &dynamic,
                glam::Mat4::IDENTITY,
                scene::GROUP_STATIC,
            );
            handoff_scene = posed;
            &handoff_scene
        } else {
            cache.scene()
        };
        let vertices = &mut self.vertices_scratch;
        vertices.clear();
        vertices.extend(
            dynamic
                .positions
                .iter()
                .zip(&dynamic.colors)
                .zip(&dynamic.groups)
                .zip(&dynamic.coat_uvs)
                .map(|(((position, color), group), uv)| Vertex {
                    position: *position,
                    color: *color,
                    group: *group,
                    coat_uv: *uv,
                }),
        );
        let indices = &mut self.indices_scratch;
        indices.clear();
        indices.extend_from_slice(&dynamic.indices);
        let front_count = indices.len() as u32;
        indices.extend_from_slice(&dynamic.back_indices);
        let vertex_bytes = std::mem::size_of_val(vertices.as_slice()) as u32;
        let index_bytes = std::mem::size_of_val(indices.as_slice()) as u32;
        let recreate =
            self.face_vertex_capacity < vertex_bytes || self.face_index_capacity < index_bytes;

        unsafe {
            if recreate {
                let vdesc = D3D11_BUFFER_DESC {
                    ByteWidth: vertex_bytes.max(self.face_vertex_capacity),
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                };
                let mut vb = None;
                if self
                    .device
                    .CreateBuffer(&vdesc, None, Some(&mut vb))
                    .is_err()
                {
                    return false;
                }
                self.face_vertex_buffer = vb;
                self.face_vertex_capacity = vdesc.ByteWidth;

                let idesc = D3D11_BUFFER_DESC {
                    ByteWidth: index_bytes.max(self.face_index_capacity),
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_INDEX_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                };
                let mut ib = None;
                if self
                    .device
                    .CreateBuffer(&idesc, None, Some(&mut ib))
                    .is_err()
                {
                    return false;
                }
                self.face_index_buffer = ib;
                self.face_index_capacity = idesc.ByteWidth;
            }

            let (Some(vb), Some(ib)) = (&self.face_vertex_buffer, &self.face_index_buffer) else {
                return false;
            };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_err()
            {
                return false;
            }
            std::ptr::copy_nonoverlapping(
                vertices.as_ptr() as *const u8,
                mapped.pData as *mut u8,
                vertex_bytes as usize,
            );
            self.context.Unmap(vb, 0);

            if recreate || *indices != self.uploaded_indices {
                if self
                    .context
                    .Map(ib, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                    .is_err()
                {
                    return false;
                }
                std::ptr::copy_nonoverlapping(
                    indices.as_ptr() as *const u8,
                    mapped.pData as *mut u8,
                    index_bytes as usize,
                );
                self.context.Unmap(ib, 0);
                self.uploaded_indices.clear();
                self.uploaded_indices.extend_from_slice(indices);
            }
            self.dyn_front_count = front_count;
            self.dyn_back_count = indices.len() as u32 - front_count;
        }
        if active || cache.head_changed {
            let handoff_groups;
            let groups = if active {
                handoff_groups = dynamic
                    .groups
                    .iter()
                    .map(|g| {
                        if *g == crate::handoff::NEW_HEAD || *g == crate::handoff::OLD_HEAD {
                            scene::GROUP_HEAD
                        } else {
                            scene::GROUP_STATIC
                        }
                    })
                    .collect::<Vec<_>>();
                &handoff_groups
            } else {
                &dynamic.groups
            };
            self.dynamic_head = crate::head_pick::geometry(
                &dynamic.positions,
                groups,
                &dynamic.indices,
                &dynamic.back_indices,
            );
        }
        true
    }
}

fn init_coat_sampler(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<(), String> {
    use windows::Win32::Graphics::Direct3D11::*;
    let sampler = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let mut state = None;
    unsafe {
        device
            .CreateSamplerState(&sampler, Some(&mut state))
            .map_err(|err| format!("coat sampler failed: {err}"))?;
        context.PSSetSamplers(0, Some(&[state]));
    }
    Ok(())
}

fn bind_coat(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    coat: &Coat,
) -> Result<(), String> {
    let maps = CoatTexture::new(coat);
    bind_coat_layers(device, context, maps.size, &maps.layers)
}

fn bind_handoff_coats(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    new: &CoatTexture,
    old: &CoatTexture,
) -> Result<(), String> {
    let (size, layers) = crate::texture::handoff_layers(new, old);
    bind_coat_layers(device, context, size, &layers)
}

fn bind_coat_layers(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    size: u32,
    layers: &[Vec<Vec<u8>>],
) -> Result<(), String> {
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

    let desc = D3D11_TEXTURE2D_DESC {
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        MipLevels: layers[0].len() as u32,
        ArraySize: layers.len() as u32,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..texture_desc(size, size, 1)
    };
    // D3D11 expects all mip levels of one array slice before the next slice.
    let data: Vec<_> = layers
        .iter()
        .flat_map(|layer| {
            layer
                .iter()
                .enumerate()
                .map(|(mip, bytes)| D3D11_SUBRESOURCE_DATA {
                    pSysMem: bytes.as_ptr().cast(),
                    SysMemPitch: (size >> mip) * 4,
                    SysMemSlicePitch: 0,
                })
        })
        .collect();
    let mut texture = None;
    let mut view: Option<ID3D11ShaderResourceView> = None;
    unsafe {
        device
            .CreateTexture2D(&desc, Some(data.as_ptr()), Some(&mut texture))
            .map_err(|err| format!("coat texture failed: {err}"))?;
        device
            .CreateShaderResourceView(
                &texture.ok_or("coat texture missing")?,
                None,
                Some(&mut view),
            )
            .map_err(|err| format!("coat texture view failed: {err}"))?;
        context.PSSetShaderResources(0, Some(&[view]));
    }
    Ok(())
}

unsafe fn create_buffer<T: Pod>(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    data: &[T],
    bind: windows::Win32::Graphics::Direct3D11::D3D11_BIND_FLAG,
) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11Buffer, String> {
    use windows::Win32::Graphics::Direct3D11::*;
    if data.is_empty() {
        return Err("empty buffer".into());
    }
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: std::mem::size_of_val(data) as u32,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: bind.0 as u32,
        ..Default::default()
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: data.as_ptr() as *const _,
        ..Default::default()
    };
    let mut buffer = None;
    unsafe {
        device
            .CreateBuffer(&desc, Some(&init), Some(&mut buffer))
            .map_err(|err| format!("CreateBuffer failed: {err}"))?;
    }
    buffer.ok_or_else(|| "CreateBuffer returned nothing".into())
}

unsafe fn create_rasterizer(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    cull: windows::Win32::Graphics::Direct3D11::D3D11_CULL_MODE,
    multisample: bool,
) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState, String> {
    use windows::Win32::Graphics::Direct3D11::*;
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: cull,
        FrontCounterClockwise: true.into(),
        DepthClipEnable: true.into(),
        MultisampleEnable: multisample.into(),
        ..Default::default()
    };
    let mut state = None;
    unsafe {
        device
            .CreateRasterizerState(&desc, Some(&mut state))
            .map_err(|err| format!("rasterizer state failed: {err}"))?;
    }
    state.ok_or_else(|| "rasterizer state missing".into())
}

/// Builds a premultiplied composition swap chain and roots it in a
/// DirectComposition target for the window.
fn create_swap_target(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    hwnd_raw: isize,
    width: u32,
    height: u32,
) -> Result<SwapTarget, String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::DirectComposition::DCompositionCreateDevice;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE_PREMULTIPLIED;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
        DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
        IDXGIFactory2,
    };
    use windows::core::Interface;
    // Safety: every object here is created on the render thread and owns its
    // own COM reference; the HWND outlives the renderer in the app.
    unsafe {
        let factory: IDXGIFactory2 =
            CreateDXGIFactory1().map_err(|err| format!("CreateDXGIFactory1 failed: {err}"))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
            Stereo: windows::core::BOOL(0),
        };
        let swapchain = factory
            .CreateSwapChainForComposition(device, &desc, None)
            .map_err(|err| format!("CreateSwapChainForComposition failed: {err}"))?;

        let dxgi_device: IDXGIDevice = device
            .cast()
            .map_err(|err| format!("device as IDXGIDevice failed: {err}"))?;
        let composition: windows::Win32::Graphics::DirectComposition::IDCompositionDevice =
            DCompositionCreateDevice(&dxgi_device)
                .map_err(|err| format!("DCompositionCreateDevice failed: {err}"))?;
        let visual = composition
            .CreateVisual()
            .map_err(|err| format!("CreateVisual failed: {err}"))?;
        visual
            .SetContent(&swapchain)
            .map_err(|err| format!("SetContent failed: {err}"))?;
        let target = composition
            .CreateTargetForHwnd(HWND(hwnd_raw as *mut _), true)
            .map_err(|err| format!("CreateTargetForHwnd failed: {err}"))?;
        target
            .SetRoot(&visual)
            .map_err(|err| format!("SetRoot failed: {err}"))?;
        composition
            .Commit()
            .map_err(|err| format!("Composition commit failed: {err}"))?;

        let mut swap = SwapTarget {
            swapchain,
            color: None,
            _composition: composition,
            _visual: visual,
            _target: target,
        };
        swap.color(device)?;
        Ok(swap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_render::{Frame, KeyChip, SleepZ};

    fn frame<'a>() -> Frame<'a> {
        Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        }
    }

    #[test]
    fn handoff_draws_two_actors_and_restores_the_exact_normal_scene() {
        let mut renderer = SceneRenderer::new(660, 480).unwrap();
        let frame = frame();
        let before = renderer.render(&frame);
        renderer.prepare_handoff();
        renderer.reconfigure(660, 480).unwrap();
        renderer.set_handoff(Some(super::super::HandoffPose {
            seconds: 2.2,
            elapsed: 6.0,
        }));
        let during = renderer.render(&frame);
        assert_ne!(during, before);
        assert!(during.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        assert_eq!(renderer.hit_regions().len(), 6);
        let head = renderer.head_hit_test(Anim::default());
        assert!(!head.meshes[0].positions.is_empty());
        renderer.set_handoff(None);
        let after = renderer.render(&frame);
        assert_eq!(
            after, before,
            "normal geometry, face and materials must be restored"
        );
        assert_eq!(renderer.hit_regions().len(), 5);
        assert!(
            renderer.handoff_old.is_none()
                && renderer.handoff_new.is_none()
                && renderer.handoff_desk.is_none()
        );
    }

    fn outline_source_pixels(renderer: &SceneRenderer) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::{D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE};
        let RenderTarget::Offscreen(target) = &renderer.target else {
            panic!("offscreen renderer required");
        };
        let source = &renderer.white_outline.as_ref().unwrap().source.texture;
        unsafe {
            renderer.context.CopyResource(&target.staging, source);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            renderer
                .context
                .Map(&target.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .unwrap();
            let pixels = readback::tight_rows(
                std::slice::from_raw_parts(
                    mapped.pData.cast(),
                    mapped.RowPitch as usize * renderer.height as usize,
                ),
                renderer.width,
                renderer.height,
                mapped.RowPitch,
            );
            renderer.context.Unmap(&target.staging, 0);
            pixels
        }
    }

    fn sample_alpha(pixels: &[[u8; 4]], size: (u32, u32), x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let at = |x: i32, y: i32| {
            if x < 0 || y < 0 || x >= size.0 as i32 || y >= size.1 as i32 {
                0.0
            } else {
                f32::from(pixels[(y as u32 * size.0 + x as u32) as usize][3]) / 255.0
            }
        };
        let top = at(ix, iy) * (1.0 - fx) + at(ix + 1, iy) * fx;
        let bottom = at(ix, iy + 1) * (1.0 - fx) + at(ix + 1, iy + 1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    fn assert_outline_matches(
        source: &[u8],
        actual: &[u8],
        size: (u32, u32),
        dpi: f32,
        opacity: f32,
        backdrop: Option<[f32; 3]>,
    ) {
        assert_eq!(source.len(), (size.0 * size.1 * 4) as usize);
        assert_eq!(actual.len(), source.len());
        let source = source.as_chunks::<4>().0;
        let background =
            backdrop.map_or([0.0; 4], |[r, g, b]| [b * 255.0, g * 255.0, r * 255.0, 1.0]);
        for (index, (before, pixel)) in source.iter().zip(actual.as_chunks::<4>().0).enumerate() {
            let x = (index % size.0 as usize) as f32;
            let y = (index / size.0 as usize) as f32;
            let source_alpha = f32::from(before[3]) / 255.0;
            let alpha = if before[3] == 255 {
                1.0
            } else {
                let neighbors = std::array::from_fn(|dy| {
                    std::array::from_fn(|dx| {
                        sample_alpha(
                            source,
                            size,
                            x + (dx as f32 - 1.0) * dpi,
                            y + (dy as f32 - 1.0) * dpi,
                        )
                    })
                });
                crate::white_outline::alpha_after_shadows(neighbors)
            };
            let group_alpha = alpha * opacity;
            let mut expected = [0.0; 4];
            for channel in 0..3 {
                expected[channel] = (f32::from(before[channel])
                    + [226.0, 238.0, 241.0][channel] * (alpha - source_alpha))
                    * opacity
                    + background[channel] * (1.0 - group_alpha);
            }
            expected[3] = (group_alpha + background[3] * (1.0 - group_alpha)) * 255.0;
            for (channel, (&actual, expected)) in pixel.iter().zip(expected).enumerate() {
                assert!(
                    (f32::from(actual) - expected).abs() <= 2.0,
                    "outline at {x},{y}, DPI {dpi}, opacity {opacity}, channel {channel}: {pixel:?} != {expected} (source {before:?})"
                );
            }
            if before[3] == 255 && opacity == 1.0 {
                assert_eq!(pixel, before, "opaque interior changed at {x},{y}");
            }
            if alpha == 0.0 && backdrop.is_none() {
                assert_eq!(*pixel, [0; 4], "halo outside the contour at {x},{y}");
            }
        }
    }

    fn assert_outline_unbound(renderer: &SceneRenderer) {
        use windows::Win32::Graphics::Direct3D11::{ID3D11SamplerState, ID3D11ShaderResourceView};
        let mut input: [Option<ID3D11ShaderResourceView>; 1] = [None];
        let mut sampler: [Option<ID3D11SamplerState>; 1] = [None];
        let mut constants: [Option<ID3D11Buffer>; 1] = [None];
        unsafe {
            renderer.context.PSGetShaderResources(2, Some(&mut input));
            renderer.context.PSGetSamplers(2, Some(&mut sampler));
            renderer
                .context
                .PSGetConstantBuffers(2, Some(&mut constants));
        }
        assert!(input[0].is_none());
        assert!(sampler[0].is_none());
        assert!(constants[0].is_none());
    }

    fn offscreen_pixels(renderer: &SceneRenderer) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::*;
        let RenderTarget::Offscreen(target) = &renderer.target else {
            panic!("test requires an offscreen target");
        };
        unsafe {
            renderer
                .context
                .CopyResource(&target.staging, &target.color.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            renderer
                .context
                .Map(&target.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .unwrap();
            let pixels = readback::tight_rows(
                std::slice::from_raw_parts(
                    mapped.pData.cast::<u8>(),
                    mapped.RowPitch as usize * renderer.height as usize,
                ),
                renderer.width,
                renderer.height,
                mapped.RowPitch,
            );
            renderer.context.Unmap(&target.staging, 0);
            pixels
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_shader_preserves_overlap_color_and_transparent_texture_borders() {
        let (width, height) = (9, 9);
        let mut renderer = SceneRenderer::new(width, height).unwrap();
        let outline = WhiteOutline::new(&renderer.device, width, height).unwrap();
        let mut source = vec![0_u8; (width * height * 4) as usize];
        for (x, y, pixel) in [
            (0, 0, [40, 70, 90, 128]),
            (4, 4, [15, 25, 35, 255]),
            (7, 7, [30, 15, 20, 64]),
        ] {
            let index = ((y * width + x) * 4) as usize;
            source[index..index + 4].copy_from_slice(&pixel);
        }
        unsafe {
            renderer.context.UpdateSubresource(
                &outline.source.texture,
                0,
                None,
                source.as_ptr().cast(),
                width * 4,
                0,
            );
        }
        let target = renderer
            .target
            .color(&renderer.device)
            .unwrap()
            .view
            .clone();
        for dpi in [0.8, 1.0, 1.25, 2.0] {
            outline.draw(&renderer.context, &target, (width, height), dpi, 1.0, None);
            let pixels = offscreen_pixels(&renderer);
            assert_outline_matches(&source, &pixels, (width, height), dpi, 1.0, None);
            assert_outline_unbound(&renderer);
            if dpi == 1.0 {
                let pixels = pixels.as_chunks::<4>().0;
                assert_eq!(pixels[4 * width as usize + 4], [15, 25, 35, 255]);
                assert_eq!(pixels[4 * width as usize + 3], [226, 238, 241, 255]);
                assert_eq!(pixels[3 * width as usize + 3], [226, 238, 241, 255]);
                assert_eq!(pixels[4 * width as usize + 2], [0; 4]);
                assert_eq!(pixels[2 * width as usize], [0; 4]);
                assert_eq!(pixels[0][3], 239);
                assert_eq!(pixels[1][3], 192);
                assert_eq!(pixels[width as usize + 1][3], 128);
            }
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_is_opt_in_cached_and_disables_without_scene_reconfiguration() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        assert!(renderer.white_outline.is_none());
        let baseline = renderer.render(&frame);
        assert!(renderer.white_outline.is_none());
        assert!(renderer.chip_draw.is_none());
        frame.rebuild = false;
        let geometry = renderer.geometry.vertices.clone();
        let vertices = renderer.face_vertex_buffer.clone().unwrap();
        let head = renderer.head_hit_test(frame.anim);
        let regions = renderer.hit_regions().to_vec();
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
        renderer.set_white_outline(true).unwrap();
        let resources = renderer.white_outline.as_ref().unwrap().cache_snapshot();
        let outlined = renderer.render(&frame);
        if let Some(directory) = std::env::var_os("SEVENPAWS_OUTLINE_FRAMES") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::write(directory.join("outline-off.bgra"), &baseline).unwrap();
            std::fs::write(directory.join("outline-on.bgra"), &outlined).unwrap();
        }
        assert_ne!(outlined, baseline);
        assert_outline_matches(&baseline, &outlined, (396, 288), 1.0, 1.0, None);
        assert_outline_unbound(&renderer);
        let border = baseline
            .as_chunks::<4>()
            .0
            .iter()
            .zip(outlined.as_chunks::<4>().0)
            .filter(|(before, after)| before[3] == 0 && **after == [226, 238, 241, 255])
            .count();
        assert!(border > 20, "no thin near-white border: {border}");
        assert_eq!(renderer.geometry.vertices, geometry);
        assert_eq!(renderer.face_vertex_buffer.as_ref().unwrap(), &vertices);
        let outlined_head = renderer.head_hit_test(frame.anim);
        assert!(Arc::ptr_eq(&head.meshes[0], &outlined_head.meshes[0]));
        assert!(Arc::ptr_eq(&head.meshes[1], &outlined_head.meshes[1]));
        assert_eq!(head.bounds, outlined_head.bounds);
        assert_eq!(renderer.hit_regions(), regions);
        renderer.set_white_outline(true).unwrap();
        assert_eq!(
            renderer.white_outline.as_ref().unwrap().cache_snapshot(),
            resources
        );
        assert_eq!(renderer.render(&frame), outlined);
        assert_eq!(
            renderer.white_outline.as_ref().unwrap().cache_snapshot(),
            resources
        );
        renderer.set_white_outline(false).unwrap();
        assert!(renderer.white_outline.is_none());
        assert_outline_unbound(&renderer);
        assert_eq!(renderer.render(&frame), baseline);
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
        renderer.set_white_outline(true).unwrap();
        assert_eq!(renderer.render(&frame), outlined);
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_single_sample_path_preserves_source_and_restores_original_pixels() {
        let mut renderer = SceneRenderer::new(198, 144).unwrap();
        renderer.samples = 1;
        renderer.multisampled = None;
        renderer.depth_view = create_depth_view(&renderer.device, 198, 144, 1).unwrap();
        let mut frame = frame();
        let baseline = renderer.render(&frame);
        frame.rebuild = false;
        renderer.set_white_outline(true).unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            frame.chip_dpi = dpi;
            let pixels = renderer.render(&frame);
            assert_outline_matches(&baseline, &pixels, (198, 144), dpi, 1.0, None);
            assert_eq!(renderer.render(&frame), pixels);
            assert_outline_unbound(&renderer);
        }
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_resize_layouts_and_fractional_dpi_reuse_the_pipeline() {
        use crate::layout::{self, LayoutId};
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        };
        struct Restore(LayoutId, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                layout::set_active(self.0);
                layout::set_left_mouse(self.1);
            }
        }
        let _restore = Restore(layout::active(), layout::left_mouse());
        layout::set_active(LayoutId::K65);
        layout::set_left_mouse(false);
        let mut renderer = SceneRenderer::new(660, 480).unwrap();
        let mut reference = SceneRenderer::new(660, 480).unwrap();
        renderer.set_white_outline(true).unwrap();
        let pipeline = renderer.white_outline.as_ref().unwrap().cache_snapshot();
        let mut previous = pipeline;
        let mut previous_size = (660, 480);
        let mut frame = frame();
        for (layout_id, width, height) in [
            (LayoutId::K65, 660, 480),
            (LayoutId::K98, 650, 520),
            (LayoutId::K104, 740, 520),
            (LayoutId::K65, 660, 480),
        ] {
            layout::set_active(layout_id);
            for left_mouse in [false, true] {
                layout::set_left_mouse(left_mouse);
                renderer.reconfigure(width, height).unwrap();
                reference.reconfigure(width, height).unwrap();
                let resources = renderer.white_outline.as_ref().unwrap().cache_snapshot();
                assert_eq!(&resources[3..], &pipeline[3..]);
                if previous_size == (width, height) {
                    assert_eq!(resources, previous);
                } else {
                    assert_ne!(&resources[..3], &previous[..3]);
                }
                let mut desc =
                    windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
                unsafe {
                    renderer
                        .white_outline
                        .as_ref()
                        .unwrap()
                        .source
                        .texture
                        .GetDesc(&mut desc);
                }
                assert_eq!(
                    (desc.Width, desc.Height, desc.SampleDesc.Count),
                    (width, height, 1)
                );
                assert_ne!(desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32, 0);
                assert_ne!(desc.BindFlags & D3D11_BIND_RENDER_TARGET.0 as u32, 0);
                frame.rebuild = true;
                let baseline = reference.render(&frame);
                for dpi in [0.8, 1.0, 1.25, 2.0] {
                    frame.chip_dpi = dpi;
                    let pixels = renderer.render(&frame);
                    assert_outline_matches(&baseline, &pixels, (width, height), dpi, 1.0, None);
                    assert_eq!(
                        renderer.white_outline.as_ref().unwrap().cache_snapshot(),
                        resources
                    );
                    frame.rebuild = false;
                }
                assert_outline_unbound(&renderer);
                assert!(renderer.reconfigure(0, height).is_err());
                assert_eq!(
                    renderer.white_outline.as_ref().unwrap().cache_snapshot(),
                    resources
                );
                previous = resources;
                previous_size = (width, height);
            }
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_group_opacity_is_premultiplied_without_alpha_inflation() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        frame.chip_dpi = 1.25;
        let baseline = renderer.render(&frame);
        frame.rebuild = false;
        renderer.set_white_outline(true).unwrap();
        let full = renderer.render(&frame);
        for opacity in [0.0, 0.1, 0.4, 1.0] {
            renderer.set_opacity(opacity).unwrap();
            let faded = renderer.render(&frame);
            assert_outline_matches(&baseline, &faded, (396, 288), 1.25, opacity, None);
            for (opaque, pixel) in full.as_chunks::<4>().0.iter().zip(faded.as_chunks::<4>().0) {
                assert!(pixel[3] <= (255.0 * opacity).ceil() as u8);
                assert!(pixel[..3].iter().all(|&channel| channel <= pixel[3]));
                for (&a, &b) in opaque.iter().zip(pixel) {
                    assert!((f32::from(a) * opacity - f32::from(b)).abs() <= 1.5);
                }
            }
            if opacity == 0.0 {
                assert!(faded.iter().all(|&byte| byte == 0));
            }
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_capture_backdrops_stay_opaque_and_keep_the_contour() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        let baseline = renderer.render(&frame);
        frame.rebuild = false;
        let colors = [0x00ff00, 0x0000ff, 0xff00ff];
        let unoutlined: Vec<_> = colors
            .into_iter()
            .map(|color| {
                renderer.set_capture_background(Some(color));
                renderer.render(&frame)
            })
            .collect();
        renderer.set_capture_background(None);
        renderer.set_white_outline(true).unwrap();
        let foreground = renderer.render(&frame);
        for (color, original) in colors.into_iter().zip(&unoutlined) {
            renderer.set_capture_background(Some(color));
            renderer.set_opacity(0.1).unwrap();
            let capture = renderer.render(&frame);
            assert_outline_matches(
                &baseline,
                &capture,
                (396, 288),
                1.0,
                1.0,
                Some(crate::coat::rgb(color)),
            );
            assert!(
                capture
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[3] == 255)
            );
            assert_ne!(capture, *original);
            let contour = baseline
                .as_chunks::<4>()
                .0
                .iter()
                .zip(foreground.as_chunks::<4>().0)
                .zip(capture.as_chunks::<4>().0)
                .filter(|((before, with_outline), _)| {
                    before[3] == 0 && **with_outline == [226, 238, 241, 255]
                })
                .count();
            assert!(contour > 20);
            for ((before, with_outline), pixel) in baseline
                .as_chunks::<4>()
                .0
                .iter()
                .zip(foreground.as_chunks::<4>().0)
                .zip(capture.as_chunks::<4>().0)
            {
                if before[3] == 0 && *with_outline == [226, 238, 241, 255] {
                    assert_eq!(*pixel, [226, 238, 241, 255]);
                }
            }
            for opacity in [0.0, 0.4, 1.0] {
                renderer.set_opacity(opacity).unwrap();
                assert_eq!(renderer.render(&frame), capture);
            }
        }
        renderer.set_white_outline(false).unwrap();
        assert!(renderer.white_outline.is_none());
        for (color, original) in colors.into_iter().zip(unoutlined) {
            renderer.set_capture_background(Some(color));
            assert_eq!(renderer.render(&frame), original);
        }
        renderer.set_capture_background(None);
        renderer.set_opacity(1.0).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_never_filters_key_chips_or_sleep_z() {
        let mut renderer = SceneRenderer::new(660, 480).unwrap();
        let mut reference = SceneRenderer::new(660, 480).unwrap();
        let mut frame = frame();
        frame.chip_dpi = 1.5;
        let baseline = reference.render(&frame);
        renderer.set_white_outline(true).unwrap();
        let outlined = renderer.render(&frame);
        assert_outline_matches(&baseline, &outlined, (660, 480), 1.5, 1.0, None);
        frame.rebuild = false;
        let (x, z) = crate::key_index("KeyA")
            .and_then(crate::key_position)
            .unwrap();
        let chips = [KeyChip {
            label: "A",
            anchor: [x as f32, z as f32],
            rise: 80.0,
            scale: 1.0,
            opacity: 1.0,
        }];
        for (key, sleep) in [(true, false), (false, true), (true, true)] {
            frame.chips = if key { &chips } else { &[] };
            frame.sleep_z = sleep.then_some(SleepZ { elapsed: 1.2 });
            let original_text = reference.render(&frame);
            let outlined_text = renderer.render(&frame);
            let mut text_pixels = 0;
            for (((before, with_outline), original), actual) in baseline
                .as_chunks::<4>()
                .0
                .iter()
                .zip(outlined.as_chunks::<4>().0)
                .zip(original_text.as_chunks::<4>().0)
                .zip(outlined_text.as_chunks::<4>().0)
            {
                if before[3] == 0 && with_outline[3] == 0 {
                    assert_eq!(
                        actual, original,
                        "text or its transparent neighbors acquired an outline"
                    );
                    if original[3] > 0 {
                        text_pixels += 1;
                    }
                }
            }
            assert!(
                text_pixels > 30,
                "no isolated text pixels: {text_pixels}, key {key}, sleep {sleep}"
            );
            if key {
                assert!(
                    outlined_text
                        .as_chunks::<4>()
                        .0
                        .contains(&[246, 253, 255, 255])
                );
            }
            assert_outline_unbound(&renderer);
        }
        frame.chips = &[];
        frame.sleep_z = None;
        assert_eq!(renderer.render(&frame), outlined);
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), baseline);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn white_outline_tracks_animated_silhouettes_without_changing_head_hits_or_tail_buffers() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut reference = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        let baseline = renderer.render(&frame);
        let head = renderer.head_hit_test(frame.anim);
        let regions = renderer.hit_regions().to_vec();
        reference.render(&frame);
        renderer.set_white_outline(true).unwrap();
        frame.rebuild = false;
        let vertices = renderer.face_vertex_buffer.clone().unwrap();
        let indices = renderer.face_index_buffer.clone().unwrap();
        let vertex_bytes = buffer_bytes(&renderer, &vertices);
        let index_bytes = buffer_bytes(&renderer, &indices);
        for anim in [
            Anim::default(),
            Anim {
                shear_x: -0.4,
                turn: -0.55,
                nod: -0.12,
                tilt: 0.14,
                ..Default::default()
            },
            Anim {
                shear_x: 0.3,
                turn: 0.4,
                nod: 0.2,
                tilt: -0.12,
                breath: 1.0,
                ..Default::default()
            },
        ] {
            frame.anim = anim;
            for sway in [-0.4, 0.35] {
                frame.tail.sway = sway;
                let original = reference.render(&frame);
                let pixels = renderer.render(&frame);
                let source = outline_source_pixels(&renderer);
                // Independent MSAA resolves can differ by one byte at color boundaries.
                assert!(
                    original
                        .iter()
                        .zip(&source)
                        .all(|(&a, &b)| a.abs_diff(b) <= 1)
                );
                assert_outline_matches(&source, &pixels, (396, 288), 1.0, 1.0, None);
                assert_ne!(pixels, baseline);
                assert_eq!(renderer.face_vertex_buffer.as_ref().unwrap(), &vertices);
                assert_eq!(renderer.face_index_buffer.as_ref().unwrap(), &indices);
                assert_eq!(buffer_bytes(&renderer, &vertices), vertex_bytes);
                assert_eq!(buffer_bytes(&renderer, &indices), index_bytes);
                let moved_head = renderer.head_hit_test(anim);
                let original_head = reference.head_hit_test(anim);
                assert!(Arc::ptr_eq(&head.meshes[0], &moved_head.meshes[0]));
                assert!(Arc::ptr_eq(&head.meshes[1], &moved_head.meshes[1]));
                assert_eq!(moved_head.bounds, original_head.bounds);
                assert_eq!(renderer.hit_regions(), regions);
                let mut hits = 0;
                for y in (0..288_usize).step_by(7) {
                    for x in (0..396_usize).step_by(7) {
                        let point = ((x as f32 + 0.5) / 396.0, (y as f32 + 0.5) / 288.0);
                        let side = moved_head.side_at(point);
                        assert_eq!(side, original_head.side_at(point));
                        if side.is_some() {
                            assert!(original[(y * 396 + x) * 4 + 3] > 0);
                            assert!(pixels[(y * 396 + x) * 4 + 3] > 0);
                            hits += 1;
                        }
                    }
                }
                assert!(
                    hits > 40,
                    "head no longer follows the presented pose: {hits}"
                );
            }
        }
        frame.anim = Anim {
            fwd: 0.2,
            squat: 0.55,
            loaf: 1.0,
            head_drop: -0.3,
            ..Default::default()
        };
        frame.face.lid = 1.0;
        frame.ears.flick = 0.28;
        frame.tail.down = 1.0;
        frame.rebuild = true;
        let original = reference.render(&frame);
        let pixels = renderer.render(&frame);
        assert_outline_matches(&original, &pixels, (396, 288), 1.0, 1.0, None);
        let sleeping_head = renderer.head_hit_test(frame.anim);
        assert!(!Arc::ptr_eq(&head.meshes[1], &sleeping_head.meshes[1]));
        assert_eq!(
            sleeping_head.bounds,
            reference.head_hit_test(frame.anim).bounds
        );
        frame.rebuild = false;
        frame.tail.sway = -0.3;
        let original = reference.render(&frame);
        let pixels = renderer.render(&frame);
        assert_outline_matches(&original, &pixels, (396, 288), 1.0, 1.0, None);
        assert!(Arc::ptr_eq(
            &sleeping_head.meshes[1],
            &renderer.head_hit_test(frame.anim).meshes[1]
        ));
        renderer.set_white_outline(false).unwrap();
        assert_eq!(renderer.render(&frame), original);
        assert!(renderer.white_outline.is_none());
    }

    #[test]
    fn motion_uniform_follows_pivot_and_does_not_change_head_pose() {
        let anim = Anim {
            bounce: 0.7,
            depth: 0.8,
            loaf: 0.4,
            head_drop: 0.09 * 0.7,
            ..Default::default()
        };
        let uniforms = Uniforms::new(660, 480, anim, -0.3, 0.6);
        assert_eq!(uniforms.motion, [0.7, 0.8, 0.4, -0.3]);
        assert_eq!(
            uniforms.head,
            [anim.turn, anim.nod, anim.tilt, anim.head_drop]
        );
        assert_eq!(uniforms.opacity, 0.6);
        assert_eq!(std::mem::offset_of!(Uniforms, pivot), 96);
        assert_eq!(std::mem::offset_of!(Uniforms, motion), 112);
        assert_eq!(std::mem::offset_of!(Uniforms, opacity), 128);
        assert_eq!(std::mem::size_of::<Uniforms>(), 144);
    }

    fn isolated_triangle_renderer(group: u32, positions: [[f32; 3]; 3]) -> SceneRenderer {
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BIND_INDEX_BUFFER, D3D11_BIND_VERTEX_BUFFER,
        };
        let mut renderer = SceneRenderer::new(660, 480).unwrap();
        let mut scene = Scene::default();
        scene.positions.extend(positions);
        scene.colors.extend([[0.8, 0.2, 0.6]; 3]);
        scene.groups.extend([group; 3]);
        scene.coat_uvs.extend([UNTEXTURED; 3]);
        scene.indices.extend([0, 1, 2]);
        renderer.geometry = Geometry::upload(&renderer.device, scene, 660, 480).unwrap();
        let degenerate = Vertex {
            position: [0.0, -100.0, 0.0],
            color: [0.0; 3],
            group: scene::GROUP_STATIC,
            coat_uv: UNTEXTURED,
        };
        unsafe {
            renderer.face_vertex_buffer = Some(
                create_buffer(&renderer.device, &[degenerate], D3D11_BIND_VERTEX_BUFFER).unwrap(),
            );
            renderer.face_index_buffer = Some(
                create_buffer(&renderer.device, &[0_u32; 3], D3D11_BIND_INDEX_BUFFER).unwrap(),
            );
        }
        renderer.dyn_front_count = 3;
        renderer
    }

    fn assert_projected_triangle(pixels: &[u8], positions: [[f32; 3]; 3]) {
        let projected = positions.map(|p| {
            let clip = scene::view_proj(660, 480) * glam::Vec3::from_array(p).extend(1.0);
            [
                (clip.x / clip.w + 1.0) * 330.0,
                (1.0 - clip.y / clip.w) * 240.0,
            ]
        });
        let expected = [
            projected.iter().map(|p| p[0]).fold(f32::MAX, f32::min),
            projected.iter().map(|p| p[1]).fold(f32::MAX, f32::min),
            projected.iter().map(|p| p[0]).fold(f32::MIN, f32::max),
            projected.iter().map(|p| p[1]).fold(f32::MIN, f32::max),
        ];
        let mut actual = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut covered = 0;
        for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] > 0 {
                let (x, y) = ((i % 660) as f32, (i / 660) as f32);
                actual[0] = actual[0].min(x);
                actual[1] = actual[1].min(y);
                actual[2] = actual[2].max(x + 1.0);
                actual[3] = actual[3].max(y + 1.0);
                covered += 1;
            }
        }
        assert!(covered > 100);
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1.5,
                "pixel bound {actual} != projected {expected}"
            );
        }
        let x = (projected.iter().map(|p| p[0]).sum::<f32>() / 3.0) as usize;
        let y = (projected.iter().map(|p| p[1]).sum::<f32>() / 3.0) as usize;
        assert_eq!(pixels.as_chunks::<4>().0[y * 660 + x], [153, 51, 204, 255]);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn body_horizontal_depth_breathing_and_bounce_match_exact_gpu_contract() {
        let positions = [[-1.8, 0.25, 2.6], [1.7, 0.45, 2.4], [0.9, 2.35, 2.8]];
        let mut renderer = isolated_triangle_renderer(scene::GROUP_CAT, positions);
        let mut frame = frame();
        frame.rebuild = false;
        let baseline = renderer.render(&frame);
        assert_projected_triangle(&baseline, positions);
        for anim in [
            Anim {
                breath: 1.0,
                loaf: 1.0,
                ..Default::default()
            },
            Anim {
                breath: -1.0,
                ..Default::default()
            },
            Anim {
                depth: 0.8,
                ..Default::default()
            },
            Anim {
                bounce: 0.9,
                ..Default::default()
            },
            Anim {
                bounce: -0.6,
                depth: 1.12,
                widen: 1.08,
                squat: 0.83,
                fwd: 0.14,
                shear_x: -0.18,
                loaf: 1.0,
                breath: 0.6,
                ..Default::default()
            },
        ] {
            frame.anim = anim;
            let pixels = renderer.render(&frame);
            assert_ne!(pixels, baseline);
            let transformed = positions.map(|p| {
                [
                    p[0] * (anim.widen + 0.012 * (1.0 + anim.loaf) * anim.breath
                        - 0.03 * anim.bounce)
                        + anim.shear_x * p[1],
                    p[1] * anim.squat
                        * (1.0 - anim.fwd * anim.fwd * 0.35)
                        * (1.0 + 0.012 * anim.breath + 0.05 * anim.bounce),
                    p[2] * (anim.depth + 0.02 * anim.breath) + anim.fwd * p[1],
                ]
            });
            assert_projected_triangle(&pixels, transformed);
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn tail_gpu_rotation_uses_cat_origin_not_the_hip_or_body_transform() {
        let positions = [[0.3, 0.36, -0.67], [1.7, 0.7, -0.27], [1.2, 0.2, 0.5]];
        let mut renderer = isolated_triangle_renderer(scene::GROUP_TAIL, positions);
        let mut frame = frame();
        frame.rebuild = false;
        frame.anim = Anim {
            shear_x: -0.5,
            fwd: 0.3,
            squat: 0.5,
            widen: 1.5,
            depth: 0.6,
            breath: 1.0,
            bounce: 1.0,
            loaf: 1.0,
            ..Default::default()
        };
        for sway in [0.0, -0.4, 0.35] {
            frame.tail.sway = sway;
            let (s, c) = sway.sin_cos();
            let transformed = positions.map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]);
            assert_projected_triangle(&renderer.render(&frame), transformed);
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn sleep_z_only_floats_fades_and_clears_without_changing_hit_geometry() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        frame.chip_dpi = 2.0;
        let baseline = renderer.render(&frame);
        assert!(renderer.chip_draw.is_none());
        let regions = renderer.hit_regions().to_vec();
        let head = renderer.head_hit_test(frame.anim);
        let dynamic_vertices = renderer.face_vertex_buffer.clone().unwrap();
        let dynamic_indices = renderer.face_index_buffer.clone().unwrap();
        frame.rebuild = false;
        frame.sleep_z = Some(SleepZ { elapsed: 0.0 });
        let initial = renderer.render(&frame);
        assert_ne!(initial, baseline);
        let (resources, count) = renderer
            .chip_draw
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .cache_snapshot();
        assert_eq!(count, 9 * 6);
        let changed_transparent: Vec<_> = initial
            .as_chunks::<4>()
            .0
            .iter()
            .zip(baseline.as_chunks::<4>().0)
            .filter(|(with, before)| before[3] == 0 && with[3] > 0)
            .collect();
        assert!(changed_transparent.len() > 50);
        assert!(
            changed_transparent
                .iter()
                .all(|(p, _)| p[3] <= 142 && p[2] <= p[3])
        );
        assert!(!initial.as_chunks::<4>().0.contains(&[246, 253, 255, 255]));
        frame.sleep_z = Some(SleepZ { elapsed: 1.2 });
        let peak = renderer.render(&frame);
        assert_ne!(peak, initial);
        assert!(peak.as_chunks::<4>().0.contains(&[168, 230, 247, 255]));
        assert!(
            peak.as_chunks::<4>()
                .0
                .iter()
                .zip(baseline.as_chunks::<4>().0)
                .any(|(p, before)| before[3] == 0 && p[3] > 142)
        );
        frame.sleep_z = Some(SleepZ { elapsed: 1.8 });
        let later = renderer.render(&frame);
        assert_ne!(later, peak);
        assert_ne!(later, initial);
        assert_eq!(
            renderer
                .chip_draw
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .cache_snapshot()
                .0,
            resources
        );
        assert_eq!(
            renderer.face_vertex_buffer.as_ref().unwrap(),
            &dynamic_vertices
        );
        assert_eq!(
            renderer.face_index_buffer.as_ref().unwrap(),
            &dynamic_indices
        );
        let sleeping_head = renderer.head_hit_test(frame.anim);
        assert!(Arc::ptr_eq(&head.meshes[0], &sleeping_head.meshes[0]));
        assert!(Arc::ptr_eq(&head.meshes[1], &sleeping_head.meshes[1]));
        assert_eq!(head.bounds, sleeping_head.bounds);
        assert_eq!(renderer.hit_regions(), regions);
        frame.sleep_z = None;
        assert_eq!(renderer.render(&frame), baseline);
        assert_eq!(
            renderer
                .chip_draw
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .cache_snapshot(),
            (resources, 0)
        );
        frame.sleep_z = Some(SleepZ { elapsed: 0.0 });
        assert_eq!(renderer.render(&frame), initial);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn sleep_z_opacity_is_premultiplied_and_colored_capture_forces_full_opacity() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        frame.chip_dpi = 1.5;
        let baseline = renderer.render(&frame);
        frame.rebuild = false;
        frame.sleep_z = Some(SleepZ { elapsed: 1.2 });
        let full = renderer.render(&frame);
        renderer.set_opacity(0.25).unwrap();
        let faded = renderer.render(&frame);
        assert!(
            faded
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|c| *c <= p[3]))
        );
        let mut compared = 0;
        for ((full, faded), baseline) in full
            .as_chunks::<4>()
            .0
            .iter()
            .zip(faded.as_chunks::<4>().0)
            .zip(baseline.as_chunks::<4>().0)
        {
            if baseline[3] == 0 && full[3] > 0 {
                for (&a, &b) in full.iter().zip(faded) {
                    assert!(
                        (f32::from(a) * 0.25 - f32::from(b)).abs() <= 2.0,
                        "{full:?} -> {faded:?}"
                    );
                }
                compared += 1;
            }
        }
        assert!(compared > 50);
        renderer.set_opacity(0.0).unwrap();
        assert!(renderer.render(&frame).iter().all(|&v| v == 0));
        renderer.set_opacity(0.25).unwrap();
        for (color, corner) in [
            (0x00ff00, [0, 255, 0, 255]),
            (0x0000ff, [255, 0, 0, 255]),
            (0xff00ff, [255, 0, 255, 255]),
        ] {
            renderer.set_capture_background(Some(color));
            let capture = renderer.render(&frame);
            assert_eq!(&capture[..4], &corner);
            assert!(capture.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            renderer.set_opacity(0.9).unwrap();
            assert_eq!(renderer.render(&frame), capture);
            frame.sleep_z = None;
            let awake_capture = renderer.render(&frame);
            assert_ne!(capture, awake_capture);
            frame.sleep_z = Some(SleepZ { elapsed: 1.2 });
            renderer.set_opacity(0.25).unwrap();
        }
        renderer.set_capture_background(None);
        assert_eq!(renderer.render(&frame), faded);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn maximum_key_chips_and_sleep_glyphs_render_together() {
        let chips = vec![
            KeyChip {
                label: "Z",
                anchor: [0.0, 1.0],
                rise: 0.0,
                scale: 1.0,
                opacity: 1.0
            };
            crate::scene_render::MAX_KEY_CHIPS + 1
        ];
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        frame.chips = &chips;
        frame.sleep_z = Some(SleepZ { elapsed: 0.6 });
        let pixels = renderer.render(&frame);
        assert_eq!(pixels.len(), 396 * 288 * 4);
        assert_eq!(
            renderer
                .chip_draw
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .cache_snapshot()
                .1,
            (128 + 9) * 6
        );
        assert!(pixels.as_chunks::<4>().0.contains(&[246, 253, 255, 255]));
    }

    fn buffer_bytes(renderer: &SceneRenderer, buffer: &ID3D11Buffer) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::*;
        unsafe {
            let mut desc = D3D11_BUFFER_DESC::default();
            buffer.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            renderer
                .device
                .CreateBuffer(&desc, None, Some(&mut staging))
                .unwrap();
            let staging = staging.unwrap();
            renderer.context.CopyResource(&staging, buffer);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            renderer
                .context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .unwrap();
            let bytes =
                std::slice::from_raw_parts(mapped.pData.cast::<u8>(), desc.ByteWidth as usize)
                    .to_vec();
            renderer.context.Unmap(&staging, 0);
            bytes
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn tail_root_sway_changes_pixels_with_unchanged_dynamic_buffers_and_head_cache() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = frame();
        for down in [0.0, 1.0] {
            frame.tail.down = down;
            frame.tail.sway = 0.0;
            frame.rebuild = true;
            let baseline = renderer.render(&frame);
            let vertex_buffer = renderer.face_vertex_buffer.clone().unwrap();
            let index_buffer = renderer.face_index_buffer.clone().unwrap();
            let vertices = buffer_bytes(&renderer, &vertex_buffer);
            let indices = buffer_bytes(&renderer, &index_buffer);
            let head = renderer.head_hit_test(frame.anim);
            let tail = tail::build(frame.tail);
            assert!(tail.groups.iter().all(|&group| group == scene::GROUP_TAIL));
            frame.rebuild = false;
            for sway in [-0.4, 0.35] {
                frame.tail.sway = sway;
                assert_ne!(renderer.render(&frame), baseline);
                assert_eq!(
                    renderer.face_vertex_buffer.as_ref().unwrap(),
                    &vertex_buffer
                );
                assert_eq!(renderer.face_index_buffer.as_ref().unwrap(), &index_buffer);
                assert_eq!(buffer_bytes(&renderer, &vertex_buffer), vertices);
                assert_eq!(buffer_bytes(&renderer, &index_buffer), indices);
                let moved = tail::build(frame.tail);
                assert_eq!(tail.positions, moved.positions);
                assert_eq!(tail.indices, moved.indices);
                let moved_head = renderer.head_hit_test(frame.anim);
                assert!(Arc::ptr_eq(&head.meshes[1], &moved_head.meshes[1]));
                assert_eq!(head.bounds, moved_head.bounds);
            }
            frame.tail.sway = 0.0;
            assert_eq!(renderer.render(&frame), baseline);
        }
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn head_picking_matches_presented_geometry_and_reuses_uniform_only_meshes() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };
        renderer.render(&frame);
        let initial = renderer.head_hit_test(frame.anim);
        assert!(!initial.meshes[1].indices.is_empty());
        frame.anim.shear_x = -0.4;
        frame.anim.turn = -0.55;
        frame.anim.nod = -0.12;
        frame.anim.tilt = 0.14;
        frame.rebuild = false;
        let pixels = renderer.render(&frame);
        let moved = renderer.head_hit_test(frame.anim);
        assert!(Arc::ptr_eq(&initial.meshes[0], &moved.meshes[0]));
        assert!(Arc::ptr_eq(&initial.meshes[1], &moved.meshes[1]));
        assert_ne!(initial.bounds, moved.bounds);
        let mut hits = 0;
        for y in (0..288_usize).step_by(7) {
            for x in (0..396_usize).step_by(7) {
                if moved
                    .side_at(((x as f32 + 0.5) / 396.0, (y as f32 + 0.5) / 288.0))
                    .is_some()
                {
                    assert!(
                        pixels[(y * 396 + x) * 4 + 3] > 0,
                        "head hit transparent pixel at {x},{y}"
                    );
                    hits += 1;
                }
            }
        }
        assert!(hits > 40, "{hits}");
        frame.face.lid = 1.0;
        frame.ears.flick = 0.28;
        frame.rebuild = true;
        renderer.render(&frame);
        let shut = renderer.head_hit_test(frame.anim);
        assert!(Arc::ptr_eq(&moved.meshes[0], &shut.meshes[0]));
        assert!(!Arc::ptr_eq(&moved.meshes[1], &shut.meshes[1]));
        assert_ne!(moved.meshes[1].positions, shut.meshes[1].positions);
        renderer.reconfigure(650, 520).unwrap();
        frame.rebuild = false;
        renderer.render(&frame);
        let resized = renderer.head_hit_test(frame.anim);
        assert!(!Arc::ptr_eq(&shut.meshes[0], &resized.meshes[0]));
        assert!(!Arc::ptr_eq(&shut.meshes[1], &resized.meshes[1]));
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn capture_background_is_opaque_and_restores_desktop_opacity() {
        let mut renderer = SceneRenderer::new(198, 144).unwrap();
        let frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };
        renderer.set_opacity(0.1).unwrap();
        let desktop = renderer.render(&frame);
        assert_eq!(&desktop[..4], &[0; 4]);
        assert!(desktop.as_chunks::<4>().0.iter().all(|p| p[3] <= 26));
        for (color, corner) in [
            (0x00ff00, [0, 255, 0, 255]),
            (0x0000ff, [255, 0, 0, 255]),
            (0xff00ff, [255, 0, 255, 255]),
        ] {
            renderer.set_capture_background(Some(color));
            let capture = renderer.render(&frame);
            assert_eq!(&capture[..4], &corner);
            assert!(capture.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            assert!(capture.as_chunks::<4>().0.iter().any(|p| p != &corner));
            renderer.set_opacity(0.7).unwrap();
            assert_eq!(renderer.render(&frame), capture);
            renderer.set_opacity(0.1).unwrap();
        }
        renderer.set_capture_background(None);
        assert_eq!(renderer.render(&frame), desktop);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn key_chips_render_above_the_key_move_and_clear() {
        let (width, height) = (396, 288);
        let mut renderer = SceneRenderer::new(width, height).unwrap();
        let (x, z) = crate::key_index("KeyA")
            .and_then(crate::key_position)
            .unwrap();
        let chip = KeyChip {
            label: "A",
            anchor: [x as f32, z as f32],
            rise: 0.0,
            scale: 1.0,
            opacity: 1.0,
        };
        let mut frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };
        let baseline = renderer.render(&frame);
        frame.rebuild = false;
        let clip = scene::view_proj(width, height)
            * glam::Vec4::new(chip.anchor[0], 0.75, chip.anchor[1], 1.0);
        let x = ((clip.x / clip.w + 1.0) * 0.5 * width as f32) as usize;
        let y = ((1.0 - clip.y / clip.w) * 0.5 * height as f32) as usize;
        let pixel = |data: &[u8], x, y| data.as_chunks::<4>().0[y * width as usize + x];

        frame.chips = std::slice::from_ref(&chip);
        let with_chip = renderer.render(&frame);
        assert!(with_chip.as_chunks::<4>().0.contains(&[246, 253, 255, 255]));
        assert!(
            with_chip
                .as_chunks::<4>()
                .0
                .iter()
                .zip(baseline.as_chunks::<4>().0)
                .any(|(with, before)| with[3] > before[3])
        );
        assert_ne!(pixel(&with_chip, x + 9, y), pixel(&baseline, x + 9, y));
        let risen = KeyChip {
            rise: 20.0,
            opacity: 0.5,
            ..chip
        };
        frame.chips = std::slice::from_ref(&risen);
        let moved = renderer.render(&frame);
        assert_ne!(
            pixel(&moved, x + 9, y - 20),
            pixel(&baseline, x + 9, y - 20)
        );
        assert_eq!(pixel(&moved, x + 9, y + 4), pixel(&baseline, x + 9, y + 4));
        assert!(
            moved
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3].iter().all(|c| *c <= pixel[3]))
        );
        frame.chips = &[];
        assert_eq!(renderer.render(&frame), baseline);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn all_built_in_coats_render_when_switched_on_one_device() {
        let saved = crate::coat::active().id;
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };
        let mut prior = Vec::new();
        for coat in &crate::coat::COATS {
            assert!(crate::coat::set_active(coat.id));
            renderer.reconfigure(396, 288).unwrap();
            assert_eq!(renderer.coat_id, coat.id);
            frame.face.lid = 0.0;
            let open = renderer.render(&frame);
            assert_ne!(open, prior, "{}", coat.id);
            for color in [coat.fur, coat.ear, coat.tail, coat.eye] {
                let [r, g, b] = color.map(|v| (v * 255.0).round() as u8);
                assert!(
                    open.as_chunks::<4>().0.contains(&[b, g, r, 255]),
                    "{}: {color:?}",
                    coat.id
                );
            }
            frame.face.lid = 1.0;
            let shut = renderer.render(&frame);
            assert_ne!(open, shut, "{}", coat.id);
            prior = open;
        }
        assert!(crate::coat::set_active(saved));
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter"]
    fn custom_eyes_and_same_id_spot_edits_refresh_one_device() {
        use sevenpaws_config::cats::{CatSpot, CustomCat};
        let mut cat = CustomCat {
            fur: "#ddeeff".into(),
            pattern: "solid".into(),
            eye: "#00ff00".into(),
            eye2: "#0000ff".into(),
            ..Default::default()
        };
        cat.normalize();
        crate::coat::set_custom(&cat);
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };
        let before = renderer.render(&frame);
        for pixel in [[0, 255, 0, 255], [255, 0, 0, 255]] {
            assert!(before.as_chunks::<4>().0.contains(&pixel));
        }
        cat.spots.push(CatSpot {
            x: 0.25,
            y: 0.42,
            rx: 0.15,
            ry: 0.2,
            color: "#ff0000".into(),
            ..Default::default()
        });
        crate::coat::set_custom(&cat);
        renderer.reconfigure(396, 288).unwrap();
        let marked = renderer.render(&frame);
        assert_ne!(marked, before);
        assert!(marked.as_chunks::<4>().0.contains(&[0, 0, 255, 255]));
        cat.spots[0].color = "#ff00ff".into();
        crate::coat::set_custom(&cat);
        renderer.reconfigure(396, 288).unwrap();
        let edited = renderer.render(&frame);
        assert_ne!(edited, marked);
        assert!(edited.as_chunks::<4>().0.contains(&[255, 0, 255, 255]));
        cat.spots.clear();
        crate::coat::set_custom(&cat);
        renderer.reconfigure(396, 288).unwrap();
        assert_eq!(renderer.render(&frame), before);
        crate::coat::set_active("tuxedo");
        renderer.reconfigure(396, 288).unwrap();
        assert_ne!(renderer.render(&frame), before);
    }

    #[test]
    #[ignore = "requires a Windows hardware adapter with multisampling"]
    fn multisampling_preserves_transparent_coverage_across_resize() {
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        assert!(renderer.samples > 1);
        let frame = Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        };

        for (width, height) in [(396, 288), (198, 144), (66, 48), (592, 416)] {
            renderer.reconfigure(width, height).unwrap();
            renderer.set_opacity(1.0).unwrap();
            let opaque = renderer.render(&frame);
            assert_eq!(opaque.len(), (width * height * 4) as usize);
            assert_eq!(&opaque[..4], &[0; 4]);
            let opaque_pixels = opaque.as_chunks::<4>().0;
            assert!(opaque_pixels.iter().any(|p| p[3] == 255));
            assert!(opaque_pixels.iter().any(|p| (1..255).contains(&p[3])));

            renderer.set_opacity(0.4).unwrap();
            let translucent = renderer.render(&frame);
            assert_eq!(translucent.len(), opaque.len());
            for (full, faded) in opaque_pixels.iter().zip(translucent.as_chunks::<4>().0) {
                assert!(faded[..3].iter().all(|&channel| channel <= faded[3]));
                for (&a, &b) in full.iter().zip(faded) {
                    assert!((f32::from(a) * 0.4 - f32::from(b)).abs() <= 1.5);
                }
            }
        }
    }
}
