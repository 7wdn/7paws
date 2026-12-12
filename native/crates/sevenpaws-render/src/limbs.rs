//! Forelimbs and paws, rebuilt every frame from the current paw positions so a
//! paw can reach the key it just pressed.
//!
//! Ports the reference's `drawLimb`: a tapered tube from the shoulder to the
//! paw with an outline shell, a fur ball closing the shoulder, and the white
//! paw inside a dark rim.

use glam::{Mat4, Vec3};
use std::sync::OnceLock;

use crate::DynamicMesh;
use crate::geometry;
use crate::math;
use crate::scene::GROUP_STATIC;

const BODY_H_SCALE: f64 = 0.98;
const FOOT: f64 = 0.89;
const LEG_R: f64 = 0.1552;
const KEY_TOP: f64 = 0.2;

const SHOULDER_Y: f64 = 1.5 * BODY_H_SCALE;
const SHOULDER_X: f64 = 0.25;
const SHOULDER_Z: f64 = 0.19;

const REST: [[f64; 3]; 2] = [[-0.23, 0.11, 0.76], [0.23, 0.11, 0.76]];
pub const REST_LEFT: [f64; 3] = REST[0];
pub const REST_RIGHT: [f64; 3] = REST[1];
pub const STRIKE_Y: f64 = KEY_TOP + 0.09;

/// Where each paw currently sits (world space, paw centre).
#[derive(Clone, Copy, Debug)]
pub struct PawPose {
    pub left: [f64; 3],
    pub right: [f64; 3],
}

impl Default for PawPose {
    fn default() -> Self {
        Self {
            left: REST_LEFT,
            right: REST_RIGHT,
        }
    }
}

/// Builds both limbs for the current paw positions. The shoulders ride the
/// body's shear, so a leaning torso keeps its arms attached.
pub fn build(
    pose: &PawPose,
    shear_x: f32,
    fwd: f32,
    breath: f32,
    squat: f32,
    bounce: f32,
) -> DynamicMesh {
    let mut mesh = DynamicMesh::default();
    build_into(&mut mesh, pose, shear_x, fwd, breath, squat, bounce);
    mesh
}

pub(crate) fn build_into(
    mesh: &mut DynamicMesh,
    pose: &PawPose,
    shear_x: f32,
    fwd: f32,
    breath: f32,
    squat: f32,
    bounce: f32,
) {
    mesh.clear();
    static BALL: OnceLock<geometry::Mesh> = OnceLock::new();
    let ball = BALL.get_or_init(|| geometry::uv_sphere(40, 28));
    for (side, paw) in [(-1.0f64, pose.left), (1.0, pose.right)] {
        let shoulder = shoulder_of(
            side,
            shear_x as f64,
            fwd as f64,
            breath as f64,
            squat as f64,
            bounce as f64,
        );
        draw_limb(mesh, ball, side, shoulder, paw);
    }
}

/// Shoulder after the body shear (the reference's `shoulderW`).
pub fn shoulder_of(side: f64, sx: f64, fwd: f64, breath: f64, squat: f64, bounce: f64) -> [f64; 3] {
    let (x, y, z) = (side * SHOULDER_X, SHOULDER_Y, SHOULDER_Z);
    [
        x + sx * y,
        y * squat * (1.0 - fwd * fwd * 0.35) + breath * 0.02 + 0.06 * bounce,
        z + fwd * y,
    ]
}

fn draw_limb(
    mesh: &mut DynamicMesh,
    ball: &geometry::Mesh,
    side: f64,
    shoulder: [f64; 3],
    paw: [f64; 3],
) {
    let coat = crate::coat::active();
    // The paw hangs a touch under the strike point; the leg aims there.
    let tip = [paw[0], paw[1] + 0.05 * FOOT, paw[2] - 0.1 * FOOT];

    let dx = tip[0] - shoulder[0];
    let dz = tip[2] - shoulder[2];
    let drop = shoulder[1] - tip[1];
    let slack = math::clamp(1.0 - drop / 1.25, 0.0, 1.0);
    let far = dx.hypot(dz);
    let mut v1 = [
        shoulder[0] + dx * 0.5 + side * (0.1 * slack + 0.04 * far),
        tip[1] + drop * (0.5 - 0.35 * slack) + 0.16 * far,
        shoulder[2] + dz * 0.5 + 0.08 + 0.45 * slack + 0.1 * far,
    ];

    // Standing on the desk the leg bows forward so its outline shows; reaching
    // out, the outline thins and a lifted paw keeps a full one.
    let out = math::smooth(0.6, 1.0, far);
    let lifted = math::smooth(0.25, 0.7, paw[1]);
    let keep = out.max(lifted);
    v1[2] = mix(v1[2].max(tip[2] + 0.32), v1[2], keep);
    let rim_w = mix(0.03, 0.013, keep);

    let leg_radius = |t: f64| LEG_R * mix(1.6, 0.8, math::smooth(0.0, 0.8, t));
    let rim_radius = |t: f64| leg_radius(t) + rim_w * math::smooth(0.3, 0.6, t);
    let path = |t: f64| geometry::quadratic_bezier_point(shoulder, v1, tip, t);

    const SEGMENTS: usize = 48;
    const SIDES: usize = 14;
    let core = geometry::tube(
        &geometry::sample_curve(path, leg_radius, SEGMENTS),
        [1.0, 0.0, 0.0],
        SIDES,
        5,
    );
    let start = mesh.colors.len();
    mesh.push(&core, Mat4::IDENTITY, coat.fur, GROUP_STATIC);
    if coat.leg_tip != coat.fur {
        for (ring, colors) in mesh.colors[start..].chunks_mut(SIDES).enumerate() {
            let t = ring.min(SEGMENTS) as f64 / SEGMENTS as f64;
            let f = math::smooth(0.38, 0.62, t) as f32;
            colors.fill(
                Vec3::from_array(coat.fur)
                    .lerp(Vec3::from_array(coat.leg_tip), f)
                    .to_array(),
            );
        }
    }
    let rim = geometry::tube(
        &geometry::sample_curve(path, rim_radius, SEGMENTS),
        [1.0, 0.0, 0.0],
        SIDES,
        5,
    );
    mesh.push_back(&rim, Mat4::IDENTITY, coat.line, GROUP_STATIC);

    let root = Mat4::from_translation(Vec3::new(
        shoulder[0] as f32,
        shoulder[1] as f32,
        shoulder[2] as f32,
    )) * Mat4::from_scale(Vec3::splat((leg_radius(0.0) * 1.02) as f32));
    mesh.push(ball, root, coat.fur, GROUP_STATIC);

    let paw_at = Mat4::from_translation(Vec3::new(paw[0] as f32, paw[1] as f32, paw[2] as f32))
        * Mat4::from_scale(Vec3::splat(FOOT as f32));
    let rim_offset = Mat4::from_translation(Vec3::new(
        0.0,
        (-0.012 - 0.024 * lifted) as f32,
        (0.022 * (1.0 - lifted)) as f32,
    )) * Mat4::from_scale(Vec3::new(
        (0.216 - 0.01 * lifted) as f32,
        0.118,
        (0.325 - 0.01 * lifted) as f32,
    ));
    mesh.push_back(ball, paw_at * rim_offset, coat.line, GROUP_STATIC);
    mesh.push(
        ball,
        paw_at * Mat4::from_scale(Vec3::new(0.2, 0.11, 0.31)),
        coat.paw,
        GROUP_STATIC,
    );
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_pose_builds_two_limbs() {
        let mesh = build(&PawPose::default(), 0.0, 0.0, 0.0, 1.0, 0.0);
        assert!(!mesh.indices.is_empty());
        assert!(!mesh.back_indices.is_empty(), "outline shells exist");
        // Both paws are above the desk.
        assert!(mesh.positions.iter().any(|p| p[0] < 0.0));
        assert!(mesh.positions.iter().any(|p| p[0] > 0.0));
    }

    #[test]
    fn shoulder_rides_the_shear() {
        let at_rest = shoulder_of(-1.0, 0.0, 0.0, 0.0, 1.0, 0.0);
        let sheared = shoulder_of(-1.0, 0.1, 0.2, 0.0, 1.0, 0.0);
        assert!(
            (sheared[0] - at_rest[0]).abs() > 0.01,
            "sideways shear moves x"
        );
        assert!(sheared[2] > at_rest[2], "forward shear moves z");
        assert!(sheared[1] < at_rest[1], "forward shear squats the shoulder");
    }

    #[test]
    fn bounce_lifts_shoulders_without_moving_paw_targets() {
        for side in [-1.0, 1.0] {
            let rest = shoulder_of(side, -0.2, 0.18, 0.4, 0.7, 0.0);
            for bounce in [-1.0, 0.5, 1.0] {
                let moved = shoulder_of(side, -0.2, 0.18, 0.4, 0.7, bounce);
                assert_eq!(rest[0], moved[0]);
                assert_eq!(rest[2], moved[2]);
                assert!((moved[1] - rest[1] - 0.06 * bounce).abs() < 0.000001);
            }
        }
        let pose = PawPose::default();
        let rest = build(&pose, 0.0, 0.0, 0.0, 1.0, 0.0);
        let bounce = build(&pose, 0.0, 0.0, 0.0, 1.0, 1.0);
        assert_eq!(rest.indices, bounce.indices);
        assert_eq!(rest.back_indices, bounce.back_indices);
        assert_ne!(rest.positions, bounce.positions);
        let rest_top = rest.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let bounce_top = bounce
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        assert!(bounce_top > rest_top + 0.05);
    }

    #[test]
    fn raised_paw_reaches_the_strike_height() {
        let pose = PawPose {
            left: [-0.5, STRIKE_Y, 1.2],
            right: REST_RIGHT,
        };
        let mesh = build(&pose, 0.0, 0.0, 0.0, 1.0, 0.0);
        let top = mesh.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(
            top > (STRIKE_Y + FOOT * 0.11) as f32,
            "lifted paw should sit near the key top, got {top}"
        );
    }
}
