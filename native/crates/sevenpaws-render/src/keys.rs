//! Keycap feedback: caps drop when held and flash toward the coat's iris
//! colour, exactly like the reference's key animation.

use glam::{Mat4, Vec3};

use crate::geometry::{self, Mesh};
use crate::scene::KeyDef;

/// Keycap vertices with per-vertex colour.
#[derive(Debug, Default)]
pub struct KeysMesh {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// Press depth and glow decay from the reference scene.
const PRESS_DEPTH: f64 = 0.045;
const GLOW_DECAY: f32 = 5.0;
pub const HIT_COLOR: [f32; 3] = [0.886, 0.725, 0.231]; // #e2b93b, tuxedo iris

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
pub fn build(keys: &[KeyDef], pose: &KeyPose) -> KeysMesh {
    let mut mesh = KeysMesh::default();
    for (index, key) in keys.iter().enumerate() {
        let down = pose.down.get(index).copied().unwrap_or(false);
        let glow = pose.glow.get(index).copied().unwrap_or(0.0) as f64;
        let mut cap =
            geometry::rounded_slab(key.width * 0.18 - 0.03, 1.0 * 0.18 - 0.03, 0.035, 0.09, 6);
        for position in &mut cap.positions {
            position[1] -= 0.045;
        }
        let y = 0.145 - if down { PRESS_DEPTH } else { 0.0 };
        let transform = Mat4::from_translation(Vec3::new(key.wx as f32, y as f32, key.wz as f32));
        let color = lerp(key.base, HIT_COLOR, glow as f32);
        push(&mut mesh, &cap, transform, color);
    }
    mesh
}

fn push(mesh: &mut KeysMesh, source: &Mesh, transform: Mat4, color: [f32; 3]) {
    let base = mesh.positions.len() as u32;
    for p in &source.positions {
        let v = transform.transform_point3(Vec3::from_array(*p));
        mesh.positions.push(v.to_array());
        mesh.colors.push(color);
    }
    for i in &source.indices {
        mesh.indices.push(base + *i);
    }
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
    use crate::scene;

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
        let rest_max = rest.positions[..rest.positions.len() / keys.len()]
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        let pressed_max = pressed.positions[..pressed.positions.len() / keys.len()]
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
