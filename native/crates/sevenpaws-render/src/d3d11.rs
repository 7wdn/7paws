//! D3D11 backend: renders the scene offscreen and returns premultiplied BGRA
//! pixels for the layered presenter.
//!
//! Chosen for Windows because a D3D11 device costs roughly 30 MB of working set
//! against the D3D12 device's ~150 MB, and the whole scene is flat colours —
//! there is nothing wgpu's abstraction buys us here. The HLSL mirrors the WGSL
//! in `scene.wgsl`; keep the two in sync.

use bytemuck::{Pod, Zeroable};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext,
    ID3D11RenderTargetView, ID3D11Texture2D,
};

use super::Anim;
use crate::ears;
use crate::face;
use crate::keys;
use crate::limbs;
use crate::mouse;
use crate::readback;
use crate::scene::{self, Scene};
use crate::tail;

const SHADER: &str = r#"
cbuffer Uniforms : register(b0) {
    float4x4 view_proj;
    float4 body;   // x: sideways shear, y: forward shear, z: breath, w: squat
    float4 head;   // x: turn, y: nod, z: tilt, w: head drop
    float4 pivot;  // head rotation pivot (world), w: body widen
    float opacity;
};

struct VSIn {
    float3 position : POSITION;
    float3 color : COLOR;
    uint group : GROUP;
};

struct VSOut {
    float4 clip : SV_POSITION;
    float3 color : COLOR;
};

VSOut vs_main(VSIn input) {
    float3 p = input.position;
    // Body: shear about the desk line plus breathing.
    if (input.group == 3u) {
        p = float3(p.x * pivot.w + body.x * p.y,
                   p.y * body.w * (1.0 - body.y * body.y * 0.35) * (1.0 + 0.012 * body.z),
                   p.z * pivot.w + body.y * p.y);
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
    VSOut output;
    output.clip = mul(view_proj, float4(p, 1.0));
    output.color = input.color;
    return output;
}

float4 ps_main(VSOut input) : SV_TARGET {
    return float4(input.color * opacity, opacity);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    group: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    body: [f32; 4],
    head: [f32; 4],
    pivot: [f32; 4],
    opacity: f32,
    _padding: [f32; 3],
}

impl Uniforms {
    fn new(width: u32, height: u32, anim: Anim, opacity: f32) -> Self {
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
            opacity,
            _padding: [0.0; 3],
        }
    }
}

pub struct SceneRenderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    geometry: Geometry,
    uniform_buffer: windows::Win32::Graphics::Direct3D11::ID3D11Buffer,
    target: RenderTarget,
    depth_view: ID3D11DepthStencilView,
    input_layout: windows::Win32::Graphics::Direct3D11::ID3D11InputLayout,
    vertex_shader: windows::Win32::Graphics::Direct3D11::ID3D11VertexShader,
    pixel_shader: windows::Win32::Graphics::Direct3D11::ID3D11PixelShader,
    /// No culling for the double-sided body, front culling for outline shells.
    raster_any: windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState,
    raster_back: windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState,
    depth_state: windows::Win32::Graphics::Direct3D11::ID3D11DepthStencilState,
    opacity: f32,
    /// Face patches regenerate per frame, so they live in a dynamic buffer
    /// drawn with the same pipeline after the static scene.
    face_vertex_buffer: Option<windows::Win32::Graphics::Direct3D11::ID3D11Buffer>,
    face_index_buffer: Option<windows::Win32::Graphics::Direct3D11::ID3D11Buffer>,
    face_vertex_capacity: u32,
    face_index_capacity: u32,
    dyn_front_count: u32,
    dyn_back_count: u32,
    width: u32,
    height: u32,
}

enum RenderTarget {
    Window(SwapTarget),
    Offscreen(OffscreenTarget),
}

struct OffscreenTarget {
    color: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    staging: ID3D11Texture2D,
}

fn texture_desc(
    width: u32,
    height: u32,
) -> windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC {
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    }
}

impl OffscreenTarget {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, String> {
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        let desc = D3D11_TEXTURE2D_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..texture_desc(width, height)
        };
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        };
        unsafe {
            let mut color = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut color))
                .map_err(|err| format!("render target failed: {err}"))?;
            let color = color.ok_or("render target missing")?;
            let mut view = None;
            device
                .CreateRenderTargetView(&color, None, Some(&mut view))
                .map_err(|err| format!("target view failed: {err}"))?;
            let mut staging = None;
            device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                .map_err(|err| format!("staging texture failed: {err}"))?;
            Ok(Self {
                color,
                view: view.ok_or("target view missing")?,
                staging: staging.ok_or("staging texture missing")?,
            })
        }
    }
}

fn create_depth_view(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<ID3D11DepthStencilView, String> {
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_D32_FLOAT;
    let desc = D3D11_TEXTURE2D_DESC {
        Format: DXGI_FORMAT_D32_FLOAT,
        BindFlags: D3D11_BIND_DEPTH_STENCIL.0 as u32,
        ..texture_desc(width, height)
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
        let vertices: Vec<Vertex> = scene
            .positions
            .into_iter()
            .zip(scene.colors)
            .zip(scene.groups)
            .map(|((position, color), group)| Vertex {
                position,
                color,
                group,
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
            })
        }
    }
}

struct SwapTarget {
    swapchain: windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    view: Option<ID3D11RenderTargetView>,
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
            // Release both the bound and the cached back-buffer view before resizing.
            context.OMSetRenderTargets(None, None);
            self.view = None;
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

    fn view(&mut self, device: &ID3D11Device) -> Result<&ID3D11RenderTargetView, String> {
        if self.view.is_none() {
            unsafe {
                let back: ID3D11Texture2D = self
                    .swapchain
                    .GetBuffer(0)
                    .map_err(|err| format!("swap chain buffer failed: {err}"))?;
                device
                    .CreateRenderTargetView(&back, None, Some(&mut self.view))
                    .map_err(|err| format!("swap chain view failed: {err}"))?;
            }
        }
        self.view
            .as_ref()
            .ok_or_else(|| "swap chain view missing".into())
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
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32B32_FLOAT,
        };
        use windows::core::{Interface, s};

        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        let scene = Scene::build();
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
            let initial_uniforms = Uniforms::new(width, height, Anim::default(), 1.0);
            let uniform_bytes = bytemuck::bytes_of(&initial_uniforms);
            context.UpdateSubresource(
                &uniform_buffer,
                0,
                None,
                uniform_bytes.as_ptr() as *const _,
                0,
                0,
            );

            let depth_view = create_depth_view(&device, width, height)?;
            let target = match window {
                Some(hwnd_raw) => RenderTarget::Window(create_swap_target(
                    &device,
                    hwnd_raw,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                )?),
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
            let mut input_layout = None;
            device
                .CreateInputLayout(
                    &[layout_desc, color_desc, group_desc],
                    vs_bytes,
                    Some(&mut input_layout),
                )
                .map_err(|err| format!("CreateInputLayout failed: {err}"))?;
            let input_layout = input_layout.ok_or("input layout missing")?;

            let raster_any = create_rasterizer(&device, D3D11_CULL_NONE)?;
            let raster_back = create_rasterizer(&device, D3D11_CULL_FRONT)?;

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
                uniform_buffer,
                target,
                depth_view,
                input_layout,
                vertex_shader,
                pixel_shader,
                raster_any,
                raster_back,
                depth_state,
                opacity: 1.0,
                face_vertex_buffer: None,
                face_index_buffer: None,
                face_vertex_capacity: 0,
                face_index_capacity: 0,
                dyn_front_count: 0,
                dyn_back_count: 0,
                width,
                height,
            })
        }
    }

    /// Window-normalized hit rectangles, head first.
    pub fn hit_regions(&self) -> &[[f32; 4]] {
        &self.geometry.hit_regions
    }

    /// Rebuilds the selected scene even if only the layout or coat changed.
    pub fn reconfigure(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        let geometry = Geometry::upload(&self.device, Scene::build(), width, height)?;
        if (width, height) != (self.width, self.height) {
            let depth_view = create_depth_view(&self.device, width, height)?;
            match &mut self.target {
                RenderTarget::Window(swap) => swap.resize(&self.context, width, height)?,
                RenderTarget::Offscreen(target) => {
                    *target = OffscreenTarget::new(&self.device, width, height)?
                }
            }
            self.depth_view = depth_view;
            self.width = width;
            self.height = height;
        }
        self.geometry = geometry;
        // Reuse dynamic buffer capacity, but force an upload on the next frame.
        self.dyn_front_count = 0;
        self.dyn_back_count = 0;
        if let RenderTarget::Window(swap) = &mut self.target {
            swap.view(&self.device)?;
        }
        Ok(())
    }

    /// Sets the opacity of the whole scene for the next frame.
    pub fn set_opacity(&mut self, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("opacity must be finite".into());
        }
        self.opacity = value.clamp(0.0, 1.0);
        Ok(())
    }

    /// Renders one frame and returns tightly packed premultiplied BGRA pixels.
    /// Draws one frame. `rebuild_meshes` is false while only the uniforms move
    /// (breathing, head turn): the previous dynamic vertices are reused, which
    /// is what keeps an idle cat at a few tenths of a percent CPU.
    pub fn render(&mut self, frame: &crate::scene_render::Frame) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::*;

        let pixels_len = (self.width * self.height * 4) as usize;
        // Safety: every handle was created by this renderer on the same device.
        unsafe {
            let uniforms = Uniforms::new(self.width, self.height, frame.anim, self.opacity);
            let uniform = bytemuck::bytes_of(&uniforms);
            self.context.UpdateSubresource(
                &self.uniform_buffer,
                0,
                None,
                uniform.as_ptr() as *const _,
                0,
                0,
            );

            let draw_view = match &mut self.target {
                RenderTarget::Window(swap) => match swap.view(&self.device) {
                    Ok(view) => view,
                    Err(_) => return Vec::new(),
                },
                RenderTarget::Offscreen(target) => &target.view,
            };
            self.context
                .ClearRenderTargetView(draw_view, &[0.0, 0.0, 0.0, 0.0]);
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
            let vertex_buffers = [Some(self.geometry.vertices.clone())];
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
                &self.geometry.indices,
                windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
                0,
            );

            self.context.RSSetState(&self.raster_any);
            self.context.DrawIndexed(self.geometry.front_count, 0, 0);
            if self.geometry.back_count > 0 {
                self.context.RSSetState(&self.raster_back);
                self.context
                    .DrawIndexed(self.geometry.back_count, self.geometry.front_count, 0);
            }

            let has_dynamic = self.dyn_front_count > 0 || self.dyn_back_count > 0;
            let uploaded = (!has_dynamic || frame.rebuild) && self.upload_dynamic(frame);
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

            // Restore the static buffers for the next frame's first draw.
            let buffers = [Some(self.geometry.vertices.clone())];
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
                &self.geometry.indices,
                windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
                0,
            );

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

            self.context.CopyResource(&target.staging, &target.color);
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
        use windows::Win32::Graphics::Direct3D11::*;
        let mut dynamic = face::build(&frame.face, face::head_matrix());
        dynamic.extend(&keys::build(scene::keys(), &frame.keys));
        dynamic.extend(&limbs::build(
            &frame.paws,
            frame.anim.shear_x,
            frame.anim.fwd,
            frame.anim.breath,
            frame.anim.squat,
        ));
        dynamic.extend(&tail::build(frame.tail));
        dynamic.extend(&mouse::build(frame.mouse));
        dynamic.extend(&ears::build(frame.ears));
        if dynamic.is_empty() {
            return false;
        }
        let vertices: Vec<Vertex> = dynamic
            .positions
            .iter()
            .zip(&dynamic.colors)
            .zip(&dynamic.groups)
            .map(|((position, color), group)| Vertex {
                position: *position,
                color: *color,
                group: *group,
            })
            .collect();
        let mut indices = dynamic.indices.clone();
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
            self.dyn_front_count = front_count;
            self.dyn_back_count = indices.len() as u32 - front_count;
        }
        true
    }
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
) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11RasterizerState, String> {
    use windows::Win32::Graphics::Direct3D11::*;
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: cull,
        FrontCounterClockwise: true.into(),
        DepthClipEnable: true.into(),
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
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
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
            Format: format,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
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
            view: None,
            _composition: composition,
            _visual: visual,
            _target: target,
        };
        swap.view(device)?;
        Ok(swap)
    }
}
