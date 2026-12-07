//! wgpu backend (non-Windows for now): draws the scene offscreen and returns
//! premultiplied BGRA pixels. Windows uses the D3D11 backend, whose fixed cost
//! is about a sixth of wgpu's DX12 device.

use bytemuck::{Pod, Zeroable};

use super::Anim;
use crate::readback;
use crate::scene::{self, Scene};
use crate::texture::CoatTexture;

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
}

impl Uniforms {
    fn new(width: u32, height: u32, anim: Anim, sway: f32) -> Self {
        let [x, y, z] = scene::HEAD_PIVOT;
        Self {
            view_proj: scene::view_proj(width, height).to_cols_array_2d(),
            body: [anim.shear_x, anim.fwd, anim.breath, anim.squat],
            head: [anim.turn, anim.nod, anim.tilt, anim.head_drop],
            pivot: [x, y, z, anim.widen],
            motion: [anim.bounce, anim.depth, anim.loaf, sway],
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
    bind_group_layout: wgpu::BindGroupLayout,
    coat_sampler: wgpu::Sampler,
    normal_scene: Scene,
    handoff_old: Option<crate::handoff::Snapshot>,
    handoff_new: Option<crate::handoff::Snapshot>,
    handoff_pose: Option<super::HandoffPose>,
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
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|err| format!("no wgpu device: {err}"))?;
        let coat = crate::coat::active();
        let scene = Scene::build(&coat);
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
            .zip(&scene.coat_uvs)
            .map(|(((position, color), group), coat_uv)| Vertex {
                position: *position,
                color: *color,
                group: *group,
                coat_uv: *coat_uv,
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
            bytemuck::bytes_of(&Uniforms::new(width, height, Anim::default(), 0.0)),
        );

        let coat_view = upload_coat(&device, &queue, &CoatTexture::new(&coat));
        let coat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene-bind-group-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bind-group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&coat_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&coat_sampler),
                },
            ],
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
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 28,
                                shader_location: 3,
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
            bind_group_layout,
            coat_sampler,
            normal_scene: scene,
            handoff_old: None,
            handoff_new: None,
            handoff_pose: None,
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

    pub fn prepare_handoff(&mut self) {
        self.handoff_old = Some(crate::handoff::Snapshot::capture());
    }

    pub fn set_handoff(&mut self, pose: Option<super::HandoffPose>) {
        let restore = self.handoff_pose.is_some() && pose.is_none();
        self.handoff_pose = pose;
        if restore {
            self.handoff_old = None;
            self.handoff_new = None;
            self.upload_scene(&self.normal_scene.clone());
            let maps = CoatTexture::new(&crate::coat::active());
            self.bind_maps(maps.size, &maps.layers);
        }
    }

    pub fn reconfigure(&mut self, width: u32, height: u32) -> Result<(), String> {
        if (width, height) != (self.width, self.height) {
            let old = self.handoff_old.take();
            let pose = self.handoff_pose;
            *self = Self::new(width, height)?;
            self.handoff_old = old;
            self.handoff_pose = pose;
        }
        self.normal_scene = Scene::build(&crate::coat::active());
        self.upload_scene(&self.normal_scene.clone());
        if let Some(old) = &self.handoff_old {
            let new = crate::handoff::Snapshot::capture();
            let (size, layers) = crate::texture::handoff_layers(&new.maps, &old.maps);
            self.handoff_new = Some(new);
            self.bind_maps(size, &layers);
        } else {
            let maps = CoatTexture::new(&crate::coat::active());
            self.bind_maps(maps.size, &maps.layers);
        }
        Ok(())
    }

    fn bind_maps(&mut self, size: u32, layers: &[Vec<Vec<u8>>]) {
        let view = upload_coat_layers(&self.device, &self.queue, size, layers);
        self.bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene-bind-group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.coat_sampler),
                },
            ],
        });
    }

    fn upload_scene(&mut self, scene: &Scene) {
        let vertices: Vec<Vertex> = scene
            .positions
            .iter()
            .zip(&scene.colors)
            .zip(&scene.groups)
            .zip(&scene.coat_uvs)
            .map(|(((position, color), group), uv)| Vertex {
                position: *position,
                color: *color,
                group: *group,
                coat_uv: *uv,
            })
            .collect();
        self.vertex_buffer = wgpu::util::DeviceExt::create_buffer_init(
            &self.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("scene-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            },
        );
        let mut indices = scene.indices.clone();
        self.index_count = indices.len() as u32;
        self.back_index_offset = self.index_count;
        self.back_index_count = scene.back_indices.len() as u32;
        indices.extend_from_slice(&scene.back_indices);
        self.index_buffer = wgpu::util::DeviceExt::create_buffer_init(
            &self.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("scene-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            },
        );
        self.hit_regions = scene.hit_regions(scene::view_proj(self.width, self.height));
    }

    /// Renders one frame and returns tightly packed premultiplied BGRA pixels.
    ///
    /// The dynamic parts are Windows-only; the wgpu path draws the static
    /// scene until the macOS pass lands.
    pub fn render(&mut self, frame: &crate::scene_render::Frame) -> Vec<u8> {
        if let (Some(pose), Some(old), Some(new)) =
            (self.handoff_pose, &self.handoff_old, &self.handoff_new)
        {
            let mut posed = crate::handoff::build(old, new, pose);
            let desk = crate::handoff::desk();
            let base = posed.positions.len() as u32;
            posed.positions.extend(desk.positions);
            posed.colors.extend(desk.colors);
            posed.groups.extend(desk.groups);
            posed.coat_uvs.extend(desk.coat_uvs);
            posed.indices.extend(desk.indices.iter().map(|i| base + *i));
            posed
                .back_indices
                .extend(desk.back_indices.iter().map(|i| base + *i));
            let mut dynamic = crate::keys::build(scene::keys(), &frame.keys);
            dynamic.extend(&crate::mouse::build(frame.mouse));
            crate::handoff::append_dynamic(
                &mut posed,
                &dynamic,
                glam::Mat4::IDENTITY,
                scene::GROUP_STATIC,
            );
            self.upload_scene(&posed);
        }
        // Recompute the projection in case the window size changed.
        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms::new(
                self.width,
                self.height,
                frame.anim,
                frame.tail.sway,
            )),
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

fn upload_coat(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    maps: &CoatTexture,
) -> wgpu::TextureView {
    upload_coat_layers(device, queue, maps.size, &maps.layers)
}

fn upload_coat_layers(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: u32,
    layers: &[Vec<Vec<u8>>],
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("coat-maps"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers.len() as u32,
        },
        mip_level_count: layers[0].len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (z, layer) in layers.iter().enumerate() {
        for (level, bytes) in layer.iter().enumerate() {
            let size = size >> level;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: z as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_uniform_follows_pivot_and_leaves_head_drop_unchanged() {
        let anim = Anim {
            bounce: 0.7,
            depth: 0.8,
            loaf: 0.4,
            head_drop: 0.09 * 0.7,
            ..Default::default()
        };
        let uniforms = Uniforms::new(660, 480, anim, -0.3);
        assert_eq!(uniforms.motion, [0.7, 0.8, 0.4, -0.3]);
        assert_eq!(
            uniforms.head,
            [anim.turn, anim.nod, anim.tilt, anim.head_drop]
        );
        assert_eq!(std::mem::offset_of!(Uniforms, pivot), 96);
        assert_eq!(std::mem::offset_of!(Uniforms, motion), 112);
        assert_eq!(std::mem::size_of::<Uniforms>(), 128);
    }
}
