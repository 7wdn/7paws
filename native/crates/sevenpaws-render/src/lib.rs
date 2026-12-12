//! wgpu rendering pipeline.
//!
//! Phase 0: static-scene probe (65% keyboard + cat geometry), presented by the
//! platform layer.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod coat;
mod dynamic_cache;
pub mod ears;
pub mod face;
mod geometry;
mod handoff;
mod head_pick;
#[cfg(windows)]
mod key_chip_atlas;
#[cfg(target_os = "macos")]
#[path = "key_chip_atlas_macos.rs"]
mod key_chip_atlas;
#[cfg(windows)]
mod key_chip_draw;
pub mod keys;
pub mod layout;
pub mod limbs;
mod math;
pub mod mouse;
mod readback;
mod scene;
pub mod scene_render;
mod sleep_z;
pub mod tail;
pub mod texture;
#[cfg(not(windows))]
mod wgpu_composite;
#[cfg(target_os = "macos")]
mod wgpu_labels;
#[cfg(any(windows, test))]
mod white_outline;

pub use scene::{key_count, key_index, key_position};

#[cfg(test)]
mod shader_tests {
    #[test]
    fn metal_shaders_parse_and_validate_without_a_gpu() {
        for (name, source) in [
            ("scene", include_str!("scene.wgsl")),
            ("composite", include_str!("wgpu_composite.wgsl")),
            ("labels", include_str!("wgpu_labels.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        }
    }
}

/// Where the head sits on screen, in the same normalized, down-positive
/// coordinates the cursor is reported in. Used for "watch the cursor".
pub fn head_screen(width: u32, height: u32, anim: scene_render::Anim) -> (f32, f32) {
    let view_proj = scene::view_proj(width, height);
    let [x, y, z] = scene::HEAD_PIVOT;
    let center = glam::Vec3::new(
        x + anim.shear_x * y,
        y * (1.0 - anim.fwd * anim.fwd * 0.35) * anim.squat + anim.head_drop,
        z + anim.fwd * y,
    );
    let p = view_proj * center.extend(1.0);
    let n = p.truncate() / p.w;
    (n.x, -n.y)
}

use glam::Mat4;

/// Mesh assembled every frame (face, keycaps, limbs) and uploaded into one
/// dynamic buffer. `indices` are double-sided; `back_indices` are outline
/// shells drawn with front faces culled.
#[derive(Debug, Default)]
pub struct DynamicMesh {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub groups: Vec<u32>,
    pub indices: Vec<u32>,
    pub back_indices: Vec<u32>,
}

impl DynamicMesh {
    pub(crate) fn clear(&mut self) {
        self.positions.clear();
        self.colors.clear();
        self.groups.clear();
        self.indices.clear();
        self.back_indices.clear();
    }

    pub fn push(&mut self, mesh: &geometry::Mesh, transform: Mat4, color: [f32; 3], group: u32) {
        let base = self.positions.len() as u32;
        for p in &mesh.positions {
            let v = transform.transform_point3(glam::Vec3::from_array(*p));
            self.positions.push(v.to_array());
            self.colors.push(color);
            self.groups.push(group);
        }
        for i in &mesh.indices {
            self.indices.push(base + *i);
        }
    }

    pub fn push_back(
        &mut self,
        mesh: &geometry::Mesh,
        transform: Mat4,
        color: [f32; 3],
        group: u32,
    ) {
        let base = self.positions.len() as u32;
        for p in &mesh.positions {
            let v = transform.transform_point3(glam::Vec3::from_array(*p));
            self.positions.push(v.to_array());
            self.colors.push(color);
            self.groups.push(group);
        }
        for i in &mesh.indices {
            self.back_indices.push(base + *i);
        }
    }

    /// Appends another dynamic mesh, rebasing its indices.
    pub fn extend(&mut self, other: &DynamicMesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.colors.extend_from_slice(&other.colors);
        self.groups.extend_from_slice(&other.groups);
        self.indices.extend(other.indices.iter().map(|i| base + *i));
        self.back_indices
            .extend(other.back_indices.iter().map(|i| base + *i));
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() && self.back_indices.is_empty()
    }
}

/// Prints process RSS during startup probing (Phase 0 metric attribution).
#[cfg(windows)]
pub fn rss_probe(stage: &str) {
    if std::env::var_os("SEVENPAWS_RSS_PROBE").is_none() {
        return;
    }
    let metrics = sevenpaws_platform::ProcessMetrics::sample();
    println!(
        "[7paws] rss {stage}: {:.1} MB",
        metrics.working_set_bytes as f64 / (1024.0 * 1024.0)
    );
}
