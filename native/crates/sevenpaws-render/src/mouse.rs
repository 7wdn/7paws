//! The mouse under the cat's paw: it nudges with the cursor, and the body
//! flashes when its button is pressed.

use glam::{Mat4, Vec3};
use std::sync::OnceLock;

use crate::DynamicMesh;
use crate::geometry;
use crate::scene::GROUP_STATIC;

pub const BASE_Z: f64 = 1.08;

pub fn base_x() -> f64 {
    crate::layout::active().mouse_x() * crate::layout::desk_direction()
}

const KEY_PLAIN: [f32; 3] = hex(0xfbfbf3);
const INK: [f32; 3] = hex(0x1c1d1a);
const ACCENT: [f32; 3] = hex(0xf2b25c);

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

/// Where the mouse sits right now (world space, desk height).
#[derive(Clone, Copy, Debug, Default)]
pub struct MousePose {
    pub wig_x: f32,
    pub wig_z: f32,
    pub pressed: bool,
    pub wheel: f32,
}

impl MousePose {
    pub fn position(&self) -> [f64; 3] {
        let x = if crate::layout::left_mouse() {
            self.wig_x.max(-0.05)
        } else {
            self.wig_x.min(0.05)
        };
        [base_x() + x as f64, 0.0, BASE_Z + self.wig_z as f64]
    }

    pub fn paw_target(&self) -> [f64; 3] {
        let [x, _, z] = self.position();
        [x, if self.pressed { 0.25 } else { 0.3 }, z + 0.02]
    }
}

/// World-space AABB including the nudge range, for the hit region.
pub fn bounds() -> [f32; 6] {
    let x = base_x();
    [
        (x - if crate::layout::left_mouse() {
            0.29
        } else {
            0.40
        }) as f32,
        -0.07,
        (BASE_Z - 0.54) as f32,
        (x + if crate::layout::left_mouse() {
            0.40
        } else {
            0.29
        }) as f32,
        0.3,
        (BASE_Z + 0.54) as f32,
    ]
}

/// Builds the mouse at its current nudge offset.
pub fn build(pose: MousePose) -> DynamicMesh {
    let [x, _, z] = pose.position();
    let at = Mat4::from_translation(Vec3::new(x as f32, 0.0, z as f32))
        * Mat4::from_rotation_x(-pose.wheel * 0.07);
    let hit = Vec3::from_array(crate::coat::active().eye);
    let roll = pose.wheel.abs();
    let mut mesh = DynamicMesh::default();

    static BALL: OnceLock<geometry::Mesh> = OnceLock::new();
    let ball = BALL.get_or_init(|| geometry::uv_sphere(24, 16));
    mesh.push(
        ball,
        at * Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0))
            * Mat4::from_scale(Vec3::new(0.21, 0.126, 0.36)),
        if pose.pressed {
            hit.to_array()
        } else {
            KEY_PLAIN
        },
        GROUP_STATIC,
    );
    mesh.push_back(
        ball,
        at * Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0))
            * Mat4::from_scale(Vec3::new(0.231, 0.141, 0.381)),
        INK,
        GROUP_STATIC,
    );
    mesh.push(
        &geometry::box_mesh(0.018, 0.02, 0.16),
        at * Mat4::from_translation(Vec3::new(0.0, 0.215, 0.24)),
        Vec3::from_array(INK).lerp(hit, roll).to_array(),
        GROUP_STATIC,
    );
    mesh.push(
        &geometry::box_mesh(0.04, 0.03, 0.09),
        at * Mat4::from_translation(Vec3::new(
            0.0,
            0.222 - 0.006 * roll,
            0.16 + 0.022 * pose.wheel,
        )),
        ACCENT,
        GROUP_STATIC,
    );
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nudge_moves_the_body() {
        let rest = build(MousePose::default());
        let nudged = build(MousePose {
            wig_x: 0.05,
            wig_z: 0.1,
            ..Default::default()
        });
        assert_eq!(rest.positions.len(), nudged.positions.len());
        let shift = nudged.positions[0][0] - rest.positions[0][0];
        assert!((shift - 0.05).abs() < 1e-4, "x shift {shift}");
    }

    #[test]
    fn pressed_paw_and_scroll_have_distinct_poses() {
        let rest = MousePose::default();
        let pressed = MousePose {
            pressed: true,
            ..rest
        };
        let rolling = MousePose {
            wheel: -1.0,
            ..rest
        };
        assert!((rest.paw_target()[1] - pressed.paw_target()[1] - 0.05).abs() < 1e-7);
        assert_ne!(build(rest).colors, build(pressed).colors);
        assert_ne!(build(rest).positions, build(rolling).positions);
        assert_eq!(rest.position(), rolling.position());
    }
}
