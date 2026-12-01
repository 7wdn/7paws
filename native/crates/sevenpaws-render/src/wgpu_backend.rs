//! wgpu backend (non-Windows for now): draws the scene offscreen and returns
//! premultiplied BGRA pixels. Windows uses the D3D11 backend, whose fixed cost
//! is about a sixth of wgpu's DX12 device.

use bytemuck::{Pod, Zeroable};

use super::Anim;
use crate::readback;
use crate::scene::{self, Scene};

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
    paw_l: [f32; 4],
    paw_r: [f32; 4],
    lean: [f32; 4],
}

impl Uniforms {
    fn new(width: u32, height: u32, anim: Anim) -> Self {
        // Shoulders in world space; the shader rotates limbs around them.
        const SHOULDER_Y: f32 = 1.47;
        const SHOULDER_X: f32 = 0.25;
        Self {
            view_proj: scene::view_proj(width, height).to_cols_array_2d(),
            paw_l: [anim.paw_left, -SHOULDER_X, SHOULDER_Y, 0.0],
            paw_r: [anim.paw_right, SHOULDER_X, SHOULDER_Y, 0.0],
            lean: [anim.lean, 0.0, 0.0, 0.0],
        }
    }
}

pub struct SceneRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    back_pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    back_index_offset: u32,
    back_index_count: u32,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    color_texture: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    hit_regions: Vec<[f32; 4]>,
    width: u32,
    height: u32,
    padded_row_bytes: u32,
}

impl SceneRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let force_warp = std::env::var_os("SEVENPAWS_WARP").is_some();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            force_fallback_adapter: force_warp,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .map_err(|err| format!("no wgpu adapter: {err}"))?;
        let info = adapter.get_info();
        println!("[7paws] wgpu adapter: {} ({:?})", info.name, info.backend);
        if std::env::var_os("SEVENPAWS_RSS_PROBE").is_some() {
            crate::rss_probe("after adapter");
        }

        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|err| format!("no wgpu device: {err}"))?;
        if std::env::var_os("SEVENPAWS_RSS_PROBE").is_some() {
            crate::rss_probe("after device");
        }

        let scene = Scene::build();
        let hit_regions = scene.hit_regions(scene::view_proj(width, height));
        println!(
            "[7paws] scene: {} vertices, {} + {} triangles",
            scene.positions.len(),
            scene.indices.len() / 3,
            scene.back_indices.len() / 3
        );

        let vertices: Vec<Vertex> = scene
            .positions
            .iter()
            .zip(&scene.colors)
            .zip(&scene.groups)
            .map(|((position, color), group)| Vertex {
                position: *position,
                color: *color,
                group: *group,
            })
            .collect();

        let vertex_buffer = wgpu::util::DeviceExt::create_buffer_init(
            &device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("scene-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            },
        );
        let mut all_indices = scene.indices.clone();
        let back_index_offset = all_indices.len() as u32;
        all_indices.extend_from_slice(&scene.back_indices);
        let index_buffer = wgpu::util::DeviceExt::create_buffer_init(
            &device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("scene-indices"),
                contents: bytemuck::cast_slice(&all_indices),
                usage: wgpu::BufferUsages::INDEX,
            },
        );

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms::new(width, height, Anim::default())),
        );

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene-bind-group-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bind-group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });

        let color_format = wgpu::TextureFormat::Bgra8Unorm;
        let depth_format = wgpu::TextureFormat::Depth32Float;

        let make_pipeline = |label: &str, cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 12,
                                shader_location: 1,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Uint32,
                                offset: 24,
                                shader_location: 2,
                            },
                        ],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline("scene-pipeline", None);
        let back_pipeline = make_pipeline("scene-back-pipeline", Some(wgpu::Face::Front));
        if std::env::var_os("SEVENPAWS_RSS_PROBE").is_some() {
            crate::rss_probe("after pipelines");
        }

        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: depth_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let padded_row_bytes = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-readback"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Ok(Self {
            device,
            queue,
            pipeline,
            back_pipeline,
            vertex_buffer,
            index_buffer,
            index_count: back_index_offset,
            back_index_offset,
            back_index_count: scene.back_indices.len() as u32,
            uniform_buffer,
            bind_group,
            color_texture,
            color_view,
            depth_view,
            readback,
            hit_regions,
            width,
            height,
            padded_row_bytes,
        })
    }

    /// Window-normalized hit rectangles, head first.
    pub fn hit_regions(&self) -> &[[f32; 4]] {
        &self.hit_regions
    }

    /// Renders one frame and returns tightly packed premultiplied BGRA pixels.
    ///
    /// The face patches are still Windows-only; the wgpu path draws the static
    /// scene until the macOS pass lands.
    pub fn render(
        &mut self,
        anim: Anim,
        _face: &crate::face::FacePose,
        _keys: crate::keys::KeyPose,
        _paws: &crate::limbs::PawPose,
        _tail: crate::tail::TailPose,
        _rebuild_meshes: bool,
    ) -> Vec<u8> {
        // Recompute the projection in case the window size changed.
        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms::new(self.width, self.height, anim)),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scene-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Transparent background: the desktop shows through.
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);

            if self.back_index_count > 0 {
                pass.set_pipeline(&self.back_pipeline);
                pass.draw_indexed(
                    self.back_index_offset..self.back_index_offset + self.back_index_count,
                    0,
                    0..1,
                );
            }
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.color_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row_bytes),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let slice = self.readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        if !matches!(receiver.recv(), Ok(Ok(()))) {
            eprintln!("[7paws] readback map failed");
            return vec![0; (self.width * self.height * 4) as usize];
        }

        let data = match slice.get_mapped_range() {
            Ok(data) => data,
            Err(err) => {
                eprintln!("[7paws] readback range unavailable: {err}");
                return vec![0; (self.width * self.height * 4) as usize];
            }
        };
        let pixels = readback::tight_rows(&data, self.width, self.height, self.padded_row_bytes);
        drop(data);
        self.readback.unmap();
        pixels
    }
}
