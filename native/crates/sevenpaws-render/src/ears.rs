//! Ears: lathed cones seated in the head, rebuilt per frame so they can flick
//! and relax the way the reference animates them.

use std::sync::OnceLock;

use glam::{Mat4, Vec3};

use crate::DynamicMesh;
use crate::geometry;
use crate::math;
use crate::scene::{self, GROUP_HEAD};

const EAR_SIZE: f64 = 1.05;
const EAR_SPREAD: f64 = 0.95;
const EAR_T: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default)]
pub struct EarPose {
    /// Ear flick, radians; alternates sign per ear like the reference.
    pub flick: f32,
    /// Petted: both ears relax outward.
    pub relax: f32,
}

/// Builds both ears for the current pose, in world space at the resting head.
pub fn build(pose: EarPose) -> DynamicMesh {
    build_for_coat(
        pose,
        &crate::coat::active(),
        scene::head_matrix(0.0, 0.0),
        0.0,
    )
}

pub(crate) fn build_for_coat(
    pose: EarPose,
    coat: &crate::coat::Coat,
    head: Mat4,
    pitch: f32,
) -> DynamicMesh {
    static SURFACES: OnceLock<(geometry::Mesh, geometry::Mesh)> = OnceLock::new();
    let (ear, inner) = SURFACES.get_or_init(surfaces);
    let mut mesh = DynamicMesh::default();
    for (index, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let s = side as f64;
        // Outer ear leans out by 0.24 rad; petting relaxes it further out and a
        // flick rocks the pair, the second ear at half the amplitude.
        let rotation = if index == 0 {
            0.24 + pose.relax as f64 + pose.flick as f64
        } else {
            -0.24 - pose.relax as f64 - pose.flick as f64 * 0.5
        };
        let ear_at = head
            * Mat4::from_translation(Vec3::new((s * 0.46 * EAR_SPREAD) as f32, 0.3, -0.04))
            * Mat4::from_rotation_z(rotation as f32)
            * Mat4::from_rotation_x(pitch)
            * Mat4::from_scale(Vec3::splat(EAR_SIZE as f32));
        let flatten = Mat4::from_scale(Vec3::new(1.0, 1.0, EAR_T as f32));
        mesh.push(ear, ear_at * flatten, coat.ear, GROUP_HEAD);
        if coat.inner != coat.ear {
            mesh.push(inner, ear_at, coat.inner, GROUP_HEAD);
        }
    }
    mesh
}

fn surfaces() -> (geometry::Mesh, geometry::Mesh) {
    const P: [(f64, f64); 6] = [
        (0.0, 0.3),
        (0.12, 0.285),
        (0.32, 0.22),
        (0.48, 0.13),
        (0.56, 0.062),
        (0.588, 0.0),
    ];
    let profile = math::spline_table(&P, 120);
    let radius = |y| math::spline_lookup(&profile, y).max(0.0);
    let points: Vec<_> = (0..=28)
        .map(|i| {
            let y = i as f64 / 28.0 * 0.588;
            (radius(y), y)
        })
        .collect();
    let inner = geometry::parametric(20, 28, |u, v| {
        let y = 0.1 + 0.37 * v;
        let r = radius(y);
        let a = (u - 0.5) * 1.44 * (1.0 - v.powi(5)).sqrt() * (0.72 + 0.28 * (v * 6.0).min(1.0));
        [r * a.sin(), y, r * a.cos() * EAR_T + 0.007]
    });
    (geometry::lathe(&points, 32), inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ears_are_built() {
        let mesh = build(EarPose::default());
        assert!(mesh.groups.iter().all(|g| *g == GROUP_HEAD));
        assert!(mesh.positions.iter().any(|p| p[0] < 0.0));
        assert!(mesh.positions.iter().any(|p| p[0] > 0.0));
    }

    #[test]
    fn flick_moves_the_ears() {
        let still = build(EarPose::default());
        let flick = build(EarPose {
            flick: 0.28,
            relax: 0.0,
        });
        let drift = still
            .positions
            .iter()
            .zip(&flick.positions)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            drift > 0.02,
            "flick should move the ear tips, drift={drift}"
        );
    }
}
