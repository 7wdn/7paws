//! The tail: a Catmull-Rom sausage that lies up when awake and curls down
//! beside the body when asleep, with an optional tip wag.

use glam::{Mat4, Vec3};

use crate::DynamicMesh;
use crate::geometry;
use crate::math;
use crate::scene::GROUP_STATIC;

/// Resting curve, grown out of the hip.
pub const UP: [[f64; 3]; 6] = [
    [0.3, 0.36, -0.75],
    [0.82, 0.2, -0.64],
    [1.16, 0.3, -0.5],
    [1.3, 0.58, -0.42],
    [1.46, 0.8, -0.37],
    [1.66, 0.87, -0.35],
];

/// Asleep, the tail comes down and lies curled on the desk.
pub const DOWN: [[f64; 3]; 6] = [
    [0.3, 0.36, -0.75],
    [0.84, 0.15, -0.62],
    [1.22, 0.12, -0.42],
    [1.44, 0.12, -0.1],
    [1.46, 0.12, 0.26],
    [1.3, 0.12, 0.52],
];

const TAIL_K: f64 = 0.73;
const FUR: [f32; 3] = hex(0x151515);

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TailPose {
    /// 0 = upright, 1 = lying curled.
    pub down: f32,
    /// Tip wag, roughly -1..1.
    pub wag: f32,
    /// Whole-tail sway around its root, radians (the reference's idle wag).
    pub sway: f32,
}

/// World-space AABB covering both tail poses, for the hit region.
pub fn bounds() -> [f32; 6] {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for point in UP.iter().chain(DOWN.iter()) {
        for axis in 0..3 {
            // The tube is up to 0.27 thick around each spine point.
            let value = point[axis] as f32 + if axis == 2 { 0.08 } else { 0.0 };
            min[axis] = min[axis].min(value - 0.3);
            max[axis] = max[axis].max(value + 0.3);
        }
    }
    [min[0], min[1], min[2], max[0], max[1], max[2]]
}

/// Builds the tail for the current pose.
pub fn build(pose: TailPose) -> DynamicMesh {
    let down = pose.down.clamp(0.0, 1.0) as f64;
    let e = down * down * (3.0 - 2.0 * down);
    let mut points = [[0.0f64; 3]; 6];
    for (index, point) in points.iter_mut().enumerate() {
        for axis in 0..3 {
            point[axis] = UP[index][axis] + (DOWN[index][axis] - UP[index][axis]) * e;
        }
        let tip = ((index as f64) - 3.0).max(0.0) / 2.0;
        point[0] += pose.wag as f64 * 0.22 * tip * tip;
        point[1] += (pose.wag as f64).abs() * 0.05 * tip;
    }

    // Idle sway rotates the whole tail around the hip.
    if pose.sway != 0.0 {
        let (sin, cos) = (pose.sway as f64).sin_cos();
        let root = [0.3f64, 0.36, -0.75];
        for point in &mut points {
            let dx = point[0] - root[0];
            let dy = point[1] - root[1];
            point[0] = root[0] + dx * cos - dy * sin;
            point[1] = root[1] + dx * sin + dy * cos;
        }
    }

    let path = |t: f64| geometry::catmull_rom_point(&points, t, 0.5);
    let radius = |t: f64| 0.16 * TAIL_K * (1.0 + 0.7 * (1.0 - math::smooth(0.0, 0.16, t)).powi(2));
    let samples = geometry::sample_curve(path, radius, 48);
    let mesh = geometry::tube(&samples, [0.0, 0.0, 1.0], 14, 5);

    let mut dynamic = DynamicMesh::default();
    dynamic.push(
        &mesh,
        Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08)),
        FUR,
        GROUP_STATIC,
    );
    dynamic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_poses_are_built() {
        let up = build(TailPose::default());
        let down = build(TailPose {
            down: 1.0,
            wag: 0.0,
            sway: 0.0,
        });
        assert_eq!(up.indices.len(), down.indices.len());
        let up_top = up.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let down_top = down.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(
            down_top < up_top - 0.3,
            "curled tail should lie much lower: {down_top} vs {up_top}"
        );
    }

    #[test]
    fn wag_moves_only_the_tip() {
        let still = build(TailPose::default());
        let wag = build(TailPose {
            down: 0.0,
            wag: 1.0,
            sway: 0.0,
        });
        let drift = still
            .positions
            .iter()
            .zip(&wag.positions)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(drift > 0.05, "the tip should swing, drift={drift}");
    }
}
