//! Metal presents directly to the overlay layer. Offscreen BGRA readback is
//! reserved for screenshots and rendering probes.

use bytemuck::{Pod, Zeroable};
use sevenpaws_platform::head_pick::{HeadGeometry, HeadHitTest};
use std::sync::Arc;

use super::Anim;
use crate::readback;
use crate::scene::{self, Scene};
use crate::texture::CoatTexture;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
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
    coat_id: &'static str,
    coat_revision: u64,
    handoff_old: Option<crate::handoff::Snapshot>,
    handoff_new: Option<crate::handoff::Snapshot>,
    handoff_desk: Option<Scene>,
    handoff_pose: Option<super::HandoffPose>,
    dynamic: Option<GpuMesh>,
    dynamic_cache: crate::dynamic_cache::DynamicCache,
    static_head: Arc<HeadGeometry>,
    dynamic_head: Arc<HeadGeometry>,
    tail_bounds: [f32; 6],
    mouse_bounds: [f32; 6],
    composite: Option<crate::wgpu_composite::Composite>,
    #[cfg(target_os = "macos")]
    labels: Option<Result<crate::wgpu_labels::Labels, String>>,
    opacity: f32,
    white_outline: bool,
    backdrop: Option<[f32; 3]>,
    offscreen: Option<Offscreen>,
    #[cfg(target_os = "macos")]
    surface: Option<MetalSurface>,
    depth_view: wgpu::TextureView,
    multisampled: Option<wgpu::TextureView>,
    samples: u32,
    hit_regions: Vec<[f32; 4]>,
    width: u32,
    height: u32,
}

struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_row_bytes: u32,
}

#[cfg(target_os = "macos")]
struct MetalSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    instance: wgpu::Instance,
    // Drop the surface before releasing its native layer.
    layer: sevenpaws_platform::MetalLayer,
}

#[cfg(target_os = "macos")]
impl MetalSurface {
    fn configure(&self, device: &wgpu::Device) {
        self.surface.configure(device, &self.config);
        // wgpu disables this on configure. Bound nextDrawable while the window
        // is hidden/occluded so the render worker can still stop on shutdown.
        self.layer.enable_drawable_timeout();
    }
}

impl SceneRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        Self::new_inner(
            width,
            height,
            #[cfg(target_os = "macos")]
            None,
        )
    }

    #[cfg(target_os = "macos")]
    pub fn new_for_metal_layer(
        layer: sevenpaws_platform::MetalLayer,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        sevenpaws_platform::with_metal_autorelease_pool(|| {
            Self::new_inner(width, height, Some(layer))
        })
    }

    fn new_inner(
        width: u32,
        height: u32,
        #[cfg(target_os = "macos")] layer: Option<sevenpaws_platform::MetalLayer>,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: if cfg!(target_os = "macos") {
                wgpu::Backends::METAL
            } else {
                wgpu::Backends::DX12
            },
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let force_warp = std::env::var_os("SEVENPAWS_WARP").is_some();
        #[cfg(target_os = "macos")]
        let surface = layer
            .as_ref()
            .map(|layer| {
                // The owned layer outlives this surface, including during shutdown.
                unsafe {
                    instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                        layer.as_ptr(),
                    ))
                }
                .map_err(|err| format!("cannot create Metal surface: {err}"))
            })
            .transpose()?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: force_warp,
            compatible_surface: {
                #[cfg(target_os = "macos")]
                {
                    surface.as_ref()
                }
                #[cfg(not(target_os = "macos"))]
                {
                    None
                }
            },
            apply_limit_buckets: false,
        }))
        .map_err(|err| format!("no wgpu adapter: {err}"))?;
        let info = adapter.get_info();
        println!("[7paws] wgpu adapter: {} ({:?})", info.name, info.backend);
        let requested_samples = crate::dynamic_cache::requested_samples();
        let samples = [4, 2, 1]
            .into_iter()
            .find(|&count| {
                count <= requested_samples
                    && (count == 1
                        || [
                            wgpu::TextureFormat::Bgra8Unorm,
                            wgpu::TextureFormat::Depth32Float,
                        ]
                        .into_iter()
                        .all(|format| {
                            adapter.get_texture_format_features(format).flags.contains(
                                if count == 4 {
                                    wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                                } else {
                                    wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X2
                                },
                            )
                        }))
            })
            .unwrap_or(1);
        println!("[7paws] MSAA samples: {samples}");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|err| format!("no wgpu device: {err}"))?;
        #[cfg(target_os = "macos")]
        let surface = match (surface, layer) {
            (Some(surface), Some(layer)) => {
                let caps = surface.get_capabilities(&adapter);
                if !caps.formats.contains(&wgpu::TextureFormat::Bgra8Unorm)
                    || !caps
                        .alpha_modes
                        .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
                {
                    return Err(
                        "the Metal surface does not support transparent BGRA presentation".into(),
                    );
                }
                // Metal exposes transparency as PostMultiplied (opaque=false).
                // Core Animation consumes the shader's premultiplied pixels.
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    color_space: wgpu::SurfaceColorSpace::Srgb,
                    width,
                    height,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 1,
                    alpha_mode: wgpu::CompositeAlphaMode::PostMultiplied,
                    view_formats: vec![],
                };
                let output = MetalSurface {
                    surface,
                    config,
                    instance,
                    layer,
                };
                output.configure(&device);
                println!(
                    "[7paws] Metal direct presentation ({width}x{height}, two drawables, no CPU readback)"
                );
                Some(output)
            }
            _ => None,
        };
        let coat = crate::coat::active();
        let scene = Scene::build(&coat);
        let static_head = crate::head_pick::geometry(
            &scene.positions,
            &scene.groups,
            &scene.indices,
            &scene.back_indices,
        );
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
                        blend: None,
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
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline("scene-pipeline", None);
        let back_pipeline = make_pipeline("scene-back-pipeline", Some(wgpu::Face::Front));

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: depth_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let needs_readback = {
            #[cfg(target_os = "macos")]
            {
                surface.is_none()
            }
            #[cfg(not(target_os = "macos"))]
            {
                true
            }
        };
        let offscreen = needs_readback.then(|| Offscreen::new(&device, width, height));

        let composite = None;
        let multisampled = multisampled_view(&device, width, height, samples);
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
            coat_id: coat.id,
            coat_revision: crate::coat::revision(),
            handoff_old: None,
            handoff_new: None,
            handoff_desk: None,
            handoff_pose: None,
            dynamic: None,
            dynamic_cache: crate::dynamic_cache::DynamicCache::default(),
            static_head,
            dynamic_head: Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
            tail_bounds: crate::tail::bounds(),
            mouse_bounds: crate::mouse::bounds(),
            composite,
            #[cfg(target_os = "macos")]
            labels: None,
            opacity: 1.0,
            white_outline: false,
            backdrop: None,
            offscreen,
            #[cfg(target_os = "macos")]
            surface,
            depth_view,
            multisampled,
            samples,
            hit_regions,
            width,
            height,
        })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn new_for_window(_window: isize, width: u32, height: u32) -> Result<Self, String> {
        Self::new(width, height)
    }

    pub fn set_opacity(&mut self, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("opacity must be finite".into());
        }
        self.opacity = value.clamp(0.0, 1.0);
        Ok(())
    }

    pub fn set_white_outline(&mut self, enabled: bool) -> Result<(), String> {
        self.white_outline = enabled;
        Ok(())
    }

    pub fn set_capture_background(&mut self, color: Option<u32>) {
        self.backdrop = color.map(crate::coat::rgb);
    }

    pub fn head_hit_test(&self, anim: Anim) -> HeadHitTest {
        let (anim, static_head) = if self.handoff_pose.is_some() {
            (
                Anim::default(),
                Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
            )
        } else {
            (anim, Arc::clone(&self.static_head))
        };
        crate::head_pick::hit_test(
            self.width,
            self.height,
            anim,
            [static_head, Arc::clone(&self.dynamic_head)],
        )
    }

    /// Window-normalized hit rectangles, head first.
    pub fn hit_regions(&self) -> &[[f32; 4]] {
        &self.hit_regions
    }

    pub fn prepare_handoff(&mut self) {
        self.handoff_old = Some(crate::handoff::Snapshot::capture());
    }

    pub fn set_handoff(&mut self, pose: Option<super::HandoffPose>) {
        let restore = (self.handoff_pose.is_some() || self.handoff_old.is_some()) && pose.is_none();
        self.handoff_pose = pose;
        if restore {
            self.handoff_old = None;
            self.handoff_new = None;
            self.handoff_desk = None;
            self.dynamic = None;
            self.dynamic_cache = crate::dynamic_cache::DynamicCache::default();
            self.upload_scene(&self.normal_scene.clone());
            let maps = CoatTexture::new(&crate::coat::active());
            self.bind_maps(maps.size, &maps.layers);
            self.coat_id = crate::coat::active().id;
            self.coat_revision = crate::coat::revision();
        }
    }

    pub fn reconfigure(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("render dimensions must be nonzero".into());
        }
        if (width, height) != (self.width, self.height) {
            if self.offscreen.is_some() {
                self.offscreen = Some(Offscreen::new(&self.device, width, height));
            }
            self.depth_view = depth_view(&self.device, width, height, self.samples);
            self.multisampled = multisampled_view(&self.device, width, height, self.samples);
            if let Some(composite) = &mut self.composite {
                composite.resize(&self.device, width, height);
            }
            self.width = width;
            self.height = height;
            #[cfg(target_os = "macos")]
            if let Some(output) = &mut self.surface {
                output.config.width = width;
                output.config.height = height;
                output.configure(&self.device);
                println!("[7paws] Metal surface resized ({width}x{height})");
            }
        }
        self.normal_scene = Scene::build(&crate::coat::active());
        self.static_head = crate::head_pick::geometry(
            &self.normal_scene.positions,
            &self.normal_scene.groups,
            &self.normal_scene.indices,
            &self.normal_scene.back_indices,
        );
        self.dynamic = None;
        self.dynamic_cache = crate::dynamic_cache::DynamicCache::default();
        self.upload_scene(&self.normal_scene.clone());
        if let Some(old) = &self.handoff_old {
            let new = crate::handoff::Snapshot::capture();
            let (size, layers) = crate::texture::handoff_layers(&new.maps, &old.maps);
            self.handoff_new = Some(new);
            self.handoff_desk = Some(crate::handoff::desk());
            self.bind_maps(size, &layers);
        } else if self.coat_id != crate::coat::active().id
            || self.coat_revision != crate::coat::revision()
        {
            let maps = CoatTexture::new(&crate::coat::active());
            self.bind_maps(maps.size, &maps.layers);
        }
        self.coat_id = crate::coat::active().id;
        self.coat_revision = crate::coat::revision();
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

    fn update_dynamic(&mut self, scene: &Scene, handoff: bool, head_changed: bool) {
        if head_changed {
            let head_groups;
            let groups = if handoff {
                head_groups = scene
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
                &head_groups
            } else {
                &scene.groups
            };
            self.dynamic_head = crate::head_pick::geometry(
                &scene.positions,
                groups,
                &scene.indices,
                &scene.back_indices,
            );
        }
        if handoff {
            self.hit_regions = scene.hit_regions(scene::view_proj(self.width, self.height));
        }
        match &mut self.dynamic {
            Some(mesh) => mesh.update(&self.device, &self.queue, scene),
            None => self.dynamic = Some(GpuMesh::new(&self.device, scene)),
        }
    }

    fn update_hit_regions(&mut self, frame: &crate::scene_render::Frame) {
        use scene::Part;
        let projection = scene::view_proj(self.width, self.height);
        self.hit_regions = self
            .normal_scene
            .parts
            .iter()
            .map(|(part, rest)| match part {
                Part::Head => self.head_hit_test(frame.anim).bounds,
                Part::Body => project_bounds(*rest, projection, |p| body_point(p, frame.anim)),
                Part::Tail => project_bounds(self.tail_bounds, projection, |p| {
                    let pivot = glam::Vec3::new(0.0, 0.0, 0.08);
                    glam::Mat4::from_rotation_z(frame.tail.sway).transform_point3(p - pivot) + pivot
                }),
                Part::Mouse => project_bounds(self.mouse_bounds, projection, |p| p),
                Part::Keyboard => project_bounds(*rest, projection, |p| p),
            })
            .collect();
    }

    /// Renders an offscreen screenshot with tightly packed premultiplied BGRA pixels.
    pub fn render(&mut self, frame: &crate::scene_render::Frame) -> Vec<u8> {
        let output = self
            .offscreen
            .as_ref()
            .expect("readback requires an offscreen renderer")
            .view
            .clone();
        let mut encoder = self.draw(frame, &output);
        let target = self.offscreen.as_ref().unwrap();
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_row_bytes),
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
        let slice = target.readback.slice(..);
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
        let pixels = readback::tight_rows(&data, self.width, self.height, target.padded_row_bytes);
        drop(data);
        target.readback.unmap();
        pixels
    }

    /// Draws straight into the layer's drawable, without mapping pixels to the CPU.
    #[cfg(target_os = "macos")]
    pub fn present(&mut self, frame: &crate::scene_render::Frame) -> Result<bool, String> {
        sevenpaws_platform::with_metal_autorelease_pool(|| self.present_inner(frame))
    }

    #[cfg(target_os = "macos")]
    fn present_inner(&mut self, frame: &crate::scene_render::Frame) -> Result<bool, String> {
        let output = self
            .surface
            .as_mut()
            .ok_or("presentation requires a Metal layer")?;
        let drawable = match output.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                // Release the acquired drawable before reconfiguring the surface.
                drop(texture);
                output.configure(&self.device);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                output.configure(&self.device);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                // Keep the retained native layer alive through surface replacement.
                output.surface = unsafe {
                    output.instance.create_surface_unsafe(
                        wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(output.layer.as_ptr()),
                    )
                }
                .map_err(|err| format!("cannot restore Metal surface: {err}"))?;
                output.configure(&self.device);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("Metal drawable validation failed".into());
            }
        };
        let view = drawable
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = self.draw(frame, &view);
        self.queue.submit([encoder.finish()]);
        self.queue.present(drawable);
        Ok(true)
    }

    fn draw(
        &mut self,
        frame: &crate::scene_render::Frame,
        output: &wgpu::TextureView,
    ) -> wgpu::CommandEncoder {
        if let (Some(pose), Some(old), Some(new)) =
            (self.handoff_pose, &self.handoff_old, &self.handoff_new)
        {
            let mut posed = crate::handoff::build(old, new, pose);
            let desk = self.handoff_desk.get_or_insert_with(crate::handoff::desk);
            let base = posed.positions.len() as u32;
            posed.positions.extend_from_slice(&desk.positions);
            posed.colors.extend_from_slice(&desk.colors);
            posed.groups.extend_from_slice(&desk.groups);
            posed.coat_uvs.extend_from_slice(&desk.coat_uvs);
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
            self.update_dynamic(&posed, true, true);
        } else if self.dynamic.is_none() || frame.rebuild {
            let mut cache = std::mem::take(&mut self.dynamic_cache);
            if cache.update(frame) || self.dynamic.is_none() {
                self.tail_bounds = cache.tail_bounds();
                self.mouse_bounds = cache.mouse_bounds();
                self.update_dynamic(cache.scene(), false, cache.head_changed);
            }
            self.dynamic_cache = cache;
        }
        if self.handoff_pose.is_none() {
            self.update_hit_regions(frame);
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

        let needs_composite = self.white_outline || self.opacity != 1.0 || self.backdrop.is_some();
        if needs_composite && self.composite.is_none() {
            self.composite = Some(crate::wgpu_composite::Composite::new(
                &self.device,
                self.width,
                self.height,
            ));
        } else if !needs_composite {
            self.composite = None;
        }
        let scene_output = self.composite.as_ref().map_or(output, |c| &c.source_view);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scene-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.multisampled.as_ref().unwrap_or(scene_output),
                    depth_slice: None,
                    resolve_target: self.multisampled.as_ref().map(|_| scene_output),
                    ops: wgpu::Operations {
                        // Transparent background: the desktop shows through.
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: if self.multisampled.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if self.handoff_pose.is_none() {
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
            if let Some(dynamic) = &self.dynamic {
                pass.set_vertex_buffer(0, dynamic.vertices.slice(..));
                pass.set_index_buffer(dynamic.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_pipeline(&self.pipeline);
                pass.draw_indexed(0..dynamic.front, 0, 0..1);
                if dynamic.back > 0 {
                    pass.set_pipeline(&self.back_pipeline);
                    pass.draw_indexed(dynamic.front..dynamic.front + dynamic.back, 0, 0..1);
                }
            }
        }

        let opacity = if self.backdrop.is_some() {
            1.0
        } else {
            self.opacity
        };
        if let Some(composite) = &self.composite {
            composite.draw(
                &self.queue,
                &mut encoder,
                output,
                if self.white_outline {
                    frame.chip_dpi
                } else {
                    0.0
                },
                opacity,
                self.backdrop,
            );
        }
        #[cfg(target_os = "macos")]
        if !frame.chips.is_empty() || frame.sleep_z.is_some() {
            let labels = self.labels.get_or_insert_with(|| {
                crate::wgpu_labels::Labels::new(&self.device, &self.queue)
                    .inspect_err(|e| eprintln!("[7paws] {e}"))
            });
            if let Ok(labels) = labels {
                labels.draw(
                    &self.queue,
                    &mut encoder,
                    output,
                    frame,
                    [self.width, self.height],
                    opacity,
                );
            }
        }

        encoder
    }
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    front: u32,
    back: u32,
    uploaded_vertices: Vec<Vertex>,
    uploaded_indices: Vec<u32>,
    vertices_scratch: Vec<Vertex>,
    indices_scratch: Vec<u32>,
}

fn mesh_data(scene: &Scene) -> (Vec<Vertex>, Vec<u32>) {
    let vertices = scene
        .positions
        .iter()
        .zip(&scene.colors)
        .zip(&scene.groups)
        .zip(&scene.coat_uvs)
        .map(|(((p, c), g), uv)| Vertex {
            position: *p,
            color: *c,
            group: *g,
            coat_uv: *uv,
        })
        .collect();
    let mut indices = scene.indices.clone();
    indices.extend_from_slice(&scene.back_indices);
    (vertices, indices)
}

impl GpuMesh {
    fn new(device: &wgpu::Device, scene: &Scene) -> Self {
        let (vertices, indices) = mesh_data(scene);
        use wgpu::util::DeviceExt;
        Self {
            vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dynamic-scene-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dynamic-scene-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            }),
            front: scene.indices.len() as u32,
            back: scene.back_indices.len() as u32,
            uploaded_vertices: vertices,
            uploaded_indices: indices,
            vertices_scratch: Vec::new(),
            indices_scratch: Vec::new(),
        }
    }

    fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        let vertices = &mut self.vertices_scratch;
        vertices.clear();
        vertices.extend(
            scene
                .positions
                .iter()
                .zip(&scene.colors)
                .zip(&scene.groups)
                .zip(&scene.coat_uvs)
                .map(|(((p, c), g), uv)| Vertex {
                    position: *p,
                    color: *c,
                    group: *g,
                    coat_uv: *uv,
                }),
        );
        let indices = &mut self.indices_scratch;
        indices.clear();
        indices.extend_from_slice(&scene.indices);
        indices.extend_from_slice(&scene.back_indices);
        let vertex_bytes = bytemuck::cast_slice::<_, u8>(vertices);
        let index_bytes = bytemuck::cast_slice::<_, u8>(indices);
        if vertex_bytes.len() as u64 > self.vertices.size()
            || index_bytes.len() as u64 > self.indices.size()
        {
            *self = Self::new(device, scene);
            return;
        }
        let changed = |i: usize| self.uploaded_vertices.get(i) != vertices.get(i);
        if let Some(first) = (0..vertices.len()).find(|&i| changed(i)) {
            let last = (first..vertices.len()).rfind(|&i| changed(i)).unwrap() + 1;
            let stride = std::mem::size_of::<Vertex>();
            queue.write_buffer(
                &self.vertices,
                (first * stride) as u64,
                &vertex_bytes[first * stride..last * stride],
            );
        }
        if *indices != self.uploaded_indices {
            queue.write_buffer(&self.indices, 0, index_bytes);
        }
        std::mem::swap(&mut self.uploaded_vertices, &mut self.vertices_scratch);
        std::mem::swap(&mut self.uploaded_indices, &mut self.indices_scratch);
        self.front = scene.indices.len() as u32;
        self.back = scene.back_indices.len() as u32;
    }
}

fn body_point(p: glam::Vec3, a: Anim) -> glam::Vec3 {
    glam::Vec3::new(
        p.x * (a.widen + 0.012 * (1.0 + a.loaf) * a.breath - 0.03 * a.bounce) + a.shear_x * p.y,
        p.y * a.squat * (1.0 - a.fwd * a.fwd * 0.35) * (1.0 + 0.012 * a.breath + 0.05 * a.bounce),
        p.z * (a.depth + 0.02 * a.breath) + a.fwd * p.y,
    )
}

fn project_bounds(
    bounds: [f32; 6],
    projection: glam::Mat4,
    pose: impl Fn(glam::Vec3) -> glam::Vec3,
) -> [f32; 4] {
    let mut rect = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for x in [bounds[0], bounds[3]] {
        for y in [bounds[1], bounds[4]] {
            for z in [bounds[2], bounds[5]] {
                let clip = projection * pose(glam::Vec3::new(x, y, z)).extend(1.0);
                let p = [(clip.x / clip.w + 1.0) * 0.5, (1.0 - clip.y / clip.w) * 0.5];
                for i in 0..2 {
                    rect[i] = rect[i].min(p[i]);
                    rect[i + 2] = rect[i + 2].max(p[i]);
                }
            }
        }
    }
    let x = (rect[0] - 0.012).clamp(0.0, 1.0);
    let y = (rect[1] - 0.012).clamp(0.0, 1.0);
    [
        x,
        y,
        (rect[2] + 0.012).clamp(0.0, 1.0) - x,
        (rect[3] + 0.012).clamp(0.0, 1.0) - y,
    ]
}

impl Offscreen {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot-color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let padded_row_bytes = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot-readback"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            texture,
            view,
            readback,
            padded_row_bytes,
        }
    }
}

fn depth_view(device: &wgpu::Device, width: u32, height: u32, samples: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn multisampled_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    samples: u32,
) -> Option<wgpu::TextureView> {
    (samples > 1).then(|| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("scene-multisample"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    })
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

    #[test]
    fn projected_bounds_follow_body_motion_and_stay_inside_the_window() {
        let scene = Scene::build(&crate::coat::active());
        let bounds = scene
            .parts
            .iter()
            .find(|(part, _)| *part == scene::Part::Body)
            .unwrap()
            .1;
        let projection = scene::view_proj(660, 480);
        let rest = project_bounds(bounds, projection, |p| p);
        let anim = Anim {
            shear_x: -0.45,
            squat: 0.73,
            widen: 1.1,
            fwd: 0.2,
            ..Anim::default()
        };
        let moved = project_bounds(bounds, projection, |p| body_point(p, anim));
        assert_ne!(rest, moved);
        assert!(
            moved
                .iter()
                .all(|&value| value.is_finite() && (0.0..=1.0).contains(&value))
        );
        assert!(moved[0] + moved[2] <= 1.0 && moved[1] + moved[3] <= 1.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a macOS Metal adapter and the system Core Text fonts"]
    fn metal_offscreen_draws_motion_opacity_capture_and_overlays() {
        crate::coat::set_active("tuxedo");
        let mut renderer = SceneRenderer::new(396, 288).unwrap();
        let mut frame = crate::scene_render::Frame {
            anim: Anim::default(),
            face: Default::default(),
            keys: Default::default(),
            paws: Default::default(),
            tail: Default::default(),
            mouse: Default::default(),
            ears: Default::default(),
            chips: &[],
            chip_dpi: 2.0,
            sleep_z: None,
            rebuild: true,
        };
        let normal = renderer.render(&frame);
        assert!(renderer.composite.is_none());
        assert!(
            normal
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 255)
        );
        assert!(normal.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 0));
        let rest_regions = renderer.hit_regions().to_vec();
        frame.anim.shear_x = -0.35;
        frame.face.lid = 1.0;
        frame.tail.down = 1.0;
        let moved = renderer.render(&frame);
        assert_ne!(normal, moved);
        assert_ne!(rest_regions, renderer.hit_regions());
        assert!(
            renderer
                .head_hit_test(frame.anim)
                .meshes
                .iter()
                .all(|mesh| !mesh.indices.is_empty())
        );
        renderer.set_white_outline(true).unwrap();
        renderer.set_opacity(0.4).unwrap();
        let faded = renderer.render(&frame);
        assert!(renderer.composite.is_some());
        assert!(faded.as_chunks::<4>().0.iter().all(|pixel| pixel[3] <= 103));
        renderer.set_capture_background(Some(0x00ff00));
        let capture = renderer.render(&frame);
        assert!(
            capture
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        renderer.set_capture_background(None);
        let chips = [super::super::KeyChip {
            label: "A",
            anchor: [0.0, 1.0],
            rise: 0.0,
            scale: 1.0,
            opacity: 1.0,
        }];
        frame.chips = &chips;
        frame.sleep_z = Some(super::super::SleepZ { elapsed: 1.2 });
        let text = renderer.render(&frame);
        assert_ne!(text, faded);
        renderer.reconfigure(650, 520).unwrap();
        assert_eq!(renderer.render(&frame).len(), 650 * 520 * 4);
        renderer.set_white_outline(false).unwrap();
        renderer.set_opacity(1.0).unwrap();
        let _ = renderer.render(&frame);
        assert!(renderer.composite.is_none());
    }
}
