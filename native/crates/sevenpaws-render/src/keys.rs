//! Keycap feedback: caps drop when held and flash toward the coat's iris
//! colour, exactly like the reference's key animation.

use glam::{Mat4, Vec3};
use std::sync::OnceLock;

use crate::DynamicMesh;
use crate::geometry;
use crate::scene;
use crate::scene::KeyDef;

/// Press depth and glow decay from the reference scene.
const PRESS_DEPTH: f64 = 0.045;
const GLOW_DECAY: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct KeyPose<'a> {
    pub down: &'a [bool],
    pub glow: &'a [f32],
}

impl KeyPose<'_> {
    pub fn decay(&self, glow: &mut [f32], down: &[bool], dt: f32) {
        for (i, value) in glow.iter_mut().enumerate() {
            if !down.get(i).copied().unwrap_or(false) && *value > 0.0 {
                *value = (*value - dt * GLOW_DECAY).max(0.0);
            }
        }
    }
}

/// Builds every keycap for the current key state.
pub fn build(keys: &[KeyDef], pose: &KeyPose) -> DynamicMesh {
    let mut mesh = DynamicMesh::default();
    build_into(&mut mesh, keys, pose);
    mesh
}

pub(crate) fn build_into(mesh: &mut DynamicMesh, keys: &[KeyDef], pose: &KeyPose) {
    mesh.clear();
    let layout = crate::layout::active();
    let left_mouse = crate::layout::left_mouse();
    let hit_color = crate::coat::active().eye;
    for (index, key) in keys.iter().enumerate() {
        let down = pose.down.get(index).copied().unwrap_or(false);
        let glow = pose.glow.get(index).copied().unwrap_or(0.0);
        let uncached;
        let cap = if let Some(cap) = keycap(key.width) {
            cap
        } else {
            uncached = make_keycap(key.width);
            &uncached
        };
        let y = 0.145 - if down { PRESS_DEPTH } else { 0.0 };
        let x = layout.key_x(key.wx, left_mouse);
        let transform = Mat4::from_translation(Vec3::new(x as f32, y as f32, key.wz as f32));
        let color = lerp(key.base, hit_color, glow);
        mesh.push(cap, transform, color, scene::GROUP_STATIC);
    }
}

fn make_keycap(width: f64) -> geometry::Mesh {
    let mut cap = geometry::rounded_slab(width * 0.18 - 0.03, 1.0 * 0.18 - 0.03, 0.035, 0.09, 6);
    for position in &mut cap.positions {
        position[1] -= 0.045;
    }
    cap
}

fn keycap(width: f64) -> Option<&'static geometry::Mesh> {
    static CAPS: OnceLock<Vec<(f64, geometry::Mesh)>> = OnceLock::new();
    let caps = CAPS.get_or_init(|| {
        let mut widths: Vec<f64> = Vec::new();
        for layout in [
            crate::layout::LayoutId::K65,
            crate::layout::LayoutId::K98,
            crate::layout::LayoutId::K104,
        ] {
            for key in layout.keys() {
                if !widths.contains(&key.width) {
                    widths.push(key.width);
                }
            }
        }
        widths
            .into_iter()
            .map(|width| (width, make_keycap(width)))
            .collect()
    });
    caps.iter().find(|(w, _)| *w == width).map(|(_, cap)| cap)
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_produces_a_cap() {
        let keys = scene::keys();
        assert_eq!(keys.len(), 60);
        let down = vec![false; keys.len()];
        let glow = vec![0.0; keys.len()];
        let mesh = build(
            keys,
            &KeyPose {
                down: &down,
                glow: &glow,
            },
        );
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(!mesh.positions.is_empty());
    }

    #[test]
    fn held_key_sits_lower() {
        let keys = scene::keys();
        let mut down = vec![false; keys.len()];
        let glow = vec![0.0; keys.len()];
        let rest = build(
            keys,
            &KeyPose {
                down: &down,
                glow: &glow,
            },
        );
        down[0] = true;
        let pressed = build(
            keys,
            &KeyPose {
                down: &down,
                glow: &glow,
            },
        );
        let per_key = rest.positions.len() / keys.len();
        let rest_max = rest.positions[..per_key]
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        let pressed_max = pressed.positions[..per_key]
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        assert!(
            (rest_max - pressed_max - PRESS_DEPTH as f32).abs() < 1e-4,
            "press should lower the cap by {PRESS_DEPTH}, got {}",
            rest_max - pressed_max
        );
    }

    #[test]
    fn glow_decays_only_when_released() {
        let mut glow = [1.0f32, 1.0];
        let down = [true, false];
        KeyPose::default().decay(&mut glow, &down, 0.1);
        assert_eq!(glow[0], 1.0, "held keys keep glowing");
        assert!((glow[1] - 0.5).abs() < 1e-5, "released keys fade");
    }
}
