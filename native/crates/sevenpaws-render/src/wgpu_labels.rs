//! Premultiplied key chips and sleep text, drawn after the scene outline.

use crate::{
    key_chip_atlas::{Atlas, CHIP_HEIGHT, Glyph, INSET, SleepGlyph},
    scene_render::{Frame, MAX_KEY_CHIPS},
};
use bytemuck::{Pod, Zeroable};
use glam::Vec4;
use std::collections::BTreeMap;

const MAX_VERTICES: usize = (MAX_KEY_CHIPS + 9) * 6;
const QUAD: [[f32; 2]; 6] = [
    [-1.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
    [-1.0, -1.0],
    [1.0, 1.0],
    [-1.0, 1.0],
];
const SHADER: &str = include_str!("wgpu_labels.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    local: [f32; 2],
    width_alpha: [f32; 2],
    glyph_bounds: [f32; 4],
}

pub(crate) struct Labels {
    glyphs: BTreeMap<&'static str, Glyph>,
    sleep_z: SleepGlyph,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    vertices: Vec<Vertex>,
}

impl Labels {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self, String> {
        let atlas = Atlas::build()?;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keyboard-label-atlas"),
            size: wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keyboard-label-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keyboard-label-bindings"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keyboard-label-pipeline-layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keyboard-label-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x2,3=>Float32x2,4=>Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keyboard-label-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keyboard-label-vertices"),
            size: (MAX_VERTICES * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            glyphs: atlas.glyphs,
            sleep_z: atlas.sleep_z,
            pipeline,
            bindings,
            vertex_buffer,
            vertices: Vec::with_capacity(MAX_VERTICES),
        })
    }

    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        frame: &Frame<'_>,
        size: [u32; 2],
        opacity: f32,
    ) {
        build_vertices(
            &mut self.vertices,
            &self.glyphs,
            self.sleep_z,
            frame,
            size,
            opacity,
        );
        if self.vertices.is_empty() {
            return;
        }
        queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&self.vertices));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("keyboard-label-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..self.vertices.len() as u32, 0..1);
    }
}

fn build_vertices(
    vertices: &mut Vec<Vertex>,
    glyphs: &BTreeMap<&'static str, Glyph>,
    sleep_glyph: SleepGlyph,
    frame: &Frame<'_>,
    [width, height]: [u32; 2],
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
        for [dx, dy] in QUAD {
            let [lx, ly] = [dx * (half_w + 12.0), dy * (CHIP_HEIGHT / 2.0 + 12.0)];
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
