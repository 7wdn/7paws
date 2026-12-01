//! Ears: lathed cones seated in the head, rebuilt per frame so they can flick
//! and relax the way the reference animates them.

use glam::{Mat4, Vec3};

use crate::DynamicMesh;
use crate::geometry;
use crate::math;
use crate::scene::{self, GROUP_HEAD};

const EAR_SIZE: f64 = 1.05;
const EAR_SPREAD: f64 = 0.95;
const EAR_T: f64 = 0.5;
const FUR: [f32; 3] = hex(0x151515);

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EarPose {
    /// Ear flick, radians; alternates sign per ear like the reference.
    pub flick: f32,
    /// Petted: both ears relax outward.
    pub relax: f32,
}

/// Builds both ears for the current pose, in world space at the resting head.
pub fn build(pose: EarPose) -> DynamicMesh {
    let points: Vec<(f64, f64)> = (0..29)
        .map(|i| {
            let y = i as f64 / 28.0 * 0.588;
            (ear_radius(y).max(0.0), y)
        })
        .collect();
    let ear = geometry::lathe(&points, 32);

    let head = scene::head_matrix(0.0, 0.0);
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
            * Mat4::from_scale(Vec3::new(
                EAR_SIZE as f32,
                EAR_SIZE as f32,
                (EAR_SIZE * EAR_T) as f32,
            ));
        mesh.push(&ear, ear_at, FUR, GROUP_HEAD);
    }
    mesh
}

/// Ear radius profile from the reference spline.
fn ear_radius(y: f64) -> f64 {
    const P: [(f64, f64); 6] = [
        (0.0, 0.3),
        (0.12, 0.285),
        (0.32, 0.22),
        (0.48, 0.13),
        (0.56, 0.062),
        (0.588, 0.0),
    ];
    if y <= P[0].0 {
        return P[0].1;
    }
    for pair in P.windows(2) {
        let (y0, r0) = pair[0];
        let (y1, r1) = pair[1];
        if y <= y1 {
            let t = (y - y0) / (y1 - y0);
            return r0 + (r1 - r0) * t;
        }
    }
    0.0
}

/// The reference smoothstep, kept for parity when tuning the profile.
#[allow(dead_code)]
fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let t = math::clamp((v - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
