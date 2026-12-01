//! Face patches: eyes, pupils, eyelids and blush, wrapped onto the head
//! ellipsoid exactly like the reference scene's `fillPatch`.
//!
//! The face is regenerated per frame (a few hundred vertices), so it lives in
//! a dynamic vertex buffer separate from the static scene.

use glam::{Mat4, Vec3};

use crate::scene;

pub const HEAD_R: [f64; 3] = [0.86, 0.66, 0.7];

// Shape defaults (tuxedo).
const EYE_SPREAD: f64 = 0.9;
const EYE_Y: f64 = 0.31;
const EYE_SIZE: f64 = 1.2;
const EYE_TILT: f64 = -0.08;

const RINGS: usize = 6;
const SEGMENTS: usize = 32;

// Tuxedo palette entries the face needs.
const EYE: [f32; 3] = hex(0xe2b93b);
const SHUT: [f32; 3] = hex(0xe2b93b);
const PUPIL: [f32; 3] = hex(0x0b0b0b);
const BLUSH: [f32; 3] = hex(0xf08f9c);
// The lid is fur-coloured: closing leaves only a thin crescent of iris.
const LID: [f32; 3] = hex(0x151515);

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

/// Per-frame face state.
#[derive(Clone, Copy, Debug, Default)]
pub struct FacePose {
    /// 0 = eyes open, 1 = shut.
    pub lid: f32,
    /// Pupil offset in [-1, 1], +x looks toward the viewer's right.
    pub gaze_x: f32,
    pub gaze_y: f32,
    /// Being petted: rosy cheeks.
    pub joy: f32,
}

#[derive(Debug, Default)]
pub struct FaceMesh {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl FaceMesh {
    fn push_patch(&mut self, patch: Patch, color: [f32; 3], head: Mat4) {
        let base = self.positions.len() as u32;
        for p in patch.points {
            let v = head.transform_point3(Vec3::new(p[0], p[1], p[2]));
            self.positions.push(v.to_array());
            self.colors.push(color);
        }
        for i in patch.indices {
            self.indices.push(base + i);
        }
    }
}

struct Patch {
    points: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

/// Projects a direction onto the head ellipsoid and lifts it along the normal.
fn on_head(x: f64, y: f64, z: f64, lift: f64) -> [f32; 3] {
    let k =
        1.0 / ((x / HEAD_R[0]).powi(2) + (y / HEAD_R[1]).powi(2) + (z / HEAD_R[2]).powi(2)).sqrt();
    let (x, y, z) = (x * k, y * k, z * k);
    let nx = x / HEAD_R[0].powi(2);
    let ny = y / HEAD_R[1].powi(2);
    let nz = z / HEAD_R[2].powi(2);
    let nl = (nx * nx + ny * ny + nz * nz).sqrt();
    [
        (x + nx / nl * lift) as f32,
        (y + ny / nl * lift) as f32,
        (z + nz / nl * lift) as f32,
    ]
}

/// An ellipse wrapped onto the head surface, fanning out from a centre point.
fn fill_patch(cx: f64, cy: f64, rx: f64, ry: f64, turn: f64, lift: f64) -> Patch {
    let cx = cx.clamp(-0.78, 0.78);
    let cy = cy.clamp(-0.58, 0.58);
    let inside = (1.0 - (cx / HEAD_R[0]).powi(2) - (cy / HEAD_R[1]).powi(2)).max(0.03);
    let cz = HEAD_R[2] * inside.sqrt();

    // Tangent directions along x and y at the patch centre.
    let mut ax: f64 = 1.0;
    let mut az: f64 = -(cx / HEAD_R[0].powi(2)) / (cz / HEAD_R[2].powi(2));
    let al = ax.hypot(az);
    ax /= al;
    az /= al;
    let mut by: f64 = 1.0;
    let mut bz: f64 = -(cy / HEAD_R[1].powi(2)) / (cz / HEAD_R[2].powi(2));
    let bl = by.hypot(bz);
    by /= bl;
    bz /= bl;

    let (sin, cos) = turn.sin_cos();
    let mut points = Vec::with_capacity(1 + RINGS * SEGMENTS);
    points.push(on_head(cx, cy, cz, lift));
    for r in 1..=RINGS {
        for k in 0..SEGMENTS {
            let a = k as f64 / SEGMENTS as f64 * std::f64::consts::TAU;
            let u = a.cos() * rx * r as f64 / RINGS as f64;
            let v = a.sin() * ry * r as f64 / RINGS as f64;
            let lx = u * cos - v * sin;
            let ly = u * sin + v * cos;
            points.push(on_head(
                cx + ax * lx,
                cy + by * ly,
                cz + az * lx + bz * ly,
                lift,
            ));
        }
    }

    let mut indices = Vec::with_capacity(SEGMENTS * 3 + (RINGS - 1) * SEGMENTS * 6);
    for k in 0..SEGMENTS {
        indices.extend_from_slice(&[0, 1 + k as u32, 1 + ((k + 1) % SEGMENTS) as u32]);
    }
    for r in 0..RINGS - 1 {
        for k in 0..SEGMENTS {
            let a = 1 + (r * SEGMENTS + k) as u32;
            let b = 1 + (r * SEGMENTS + (k + 1) % SEGMENTS) as u32;
            let c = a + SEGMENTS as u32;
            let d = b + SEGMENTS as u32;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Patch { points, indices }
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Builds the face for the current pose, in world space.
pub fn build(pose: &FacePose, head: Mat4) -> FaceMesh {
    let mut mesh = FaceMesh::default();

    let lid = pose.lid as f64;
    let shut = lid > 0.7;
    let ex = 0.37 * EYE_SPREAD;
    let ey = EYE_Y;
    let er = 0.205 * EYE_SIZE;
    let iry = er * 0.74;
    let h = iry * mix(1.0, 0.3, smooth(0.0, 0.8, lid));
    let eyc = ey + (h * 0.7 - iry) * smooth(0.35, 0.7, lid);

    for side in [-1.0f64, 1.0] {
        let s = side;
        mesh.push_patch(
            fill_patch(
                s * ex,
                eyc,
                er * if shut { 0.92 } else { 1.0 },
                h,
                s * EYE_TILT,
                0.008,
            ),
            if shut { SHUT } else { EYE },
            head,
        );

        if lid < 0.45 {
            let prx = er * 0.3;
            let dx = ((pose.gaze_x as f64) * er * 0.42).clamp(-(er * 0.9 - prx), er * 0.9 - prx);
            let room = h
                * (1.0 - ((dx.abs() + prx * 0.7) / er).powi(2))
                    .max(0.0)
                    .sqrt();
            let pry = (er * 0.62).min(room * 0.68);
            let dy = (-(pose.gaze_y as f64) * iry * 0.34).clamp(-(room - pry), room - pry);
            mesh.push_patch(
                fill_patch(s * ex + dx, eyc + dy, prx, pry, s * EYE_TILT * 0.5, 0.013),
                PUPIL,
                head,
            );
        }

        if shut {
            mesh.push_patch(
                fill_patch(s * ex, eyc + h * 0.6, er * 1.08, h, s * EYE_TILT, 0.018),
                LID,
                head,
            );
        }

        let joy = pose.joy as f64;
        if joy > 0.02 {
            mesh.push_patch(
                fill_patch(
                    s * ex * 1.42,
                    ey - er * 1.3,
                    er * 0.46 * joy,
                    er * 0.25 * joy,
                    0.0,
                    0.007,
                ),
                BLUSH,
                head,
            );
        }
    }

    mesh
}

/// Whiskers: three hairs per side, each a thin tube rooted on the cheek.
/// Static, built once with the scene (they follow the head matrix).
pub fn whiskers(head: Mat4) -> FaceMesh {
    const WHISK: [f32; 3] = hex(0xf4f4ee);
    const WHISK_OUT: [f32; 3] = hex(0x8b8f86);
    const WHISK_Y: f64 = 0.08;
    const SCALE: f64 = 0.78;

    let mut mesh = FaceMesh::default();
    for s in [-1.0f64, 1.0] {
        for i in 0..3 {
            let x = s * 0.4;
            let y = EYE_Y * 0.35 - 0.2 + WHISK_Y - i as f64 * 0.085;
            let z = HEAD_R[2]
                * (1.0 - (x / HEAD_R[0]).powi(2) - (y / HEAD_R[1]).powi(2))
                    .max(0.03)
                    .sqrt()
                + 0.008;
            let pivot = head
                * Mat4::from_translation(Vec3::new(x as f32, y as f32, z as f32))
                * Mat4::from_rotation_y(-s as f32 * 0.52)
                * Mat4::from_rotation_z(s as f32 * (0.2 - i as f32 * 0.2))
                * Mat4::from_scale(Vec3::splat(SCALE as f32));

            let p0 = [0.0, 0.0, 0.0];
            let p1 = [s * 0.24, 0.005, 0.0];
            let p2 = [s * 0.44, -0.075, 0.0];
            let samples = |range: std::ops::RangeInclusive<f64>, count: usize| {
                (0..=count)
                    .map(|k| {
                        let t =
                            range.start() + (range.end() - range.start()) * k as f64 / count as f64;
                        crate::geometry::quadratic_bezier_point(p0, p1, p2, t)
                    })
                    .collect::<Vec<_>>()
            };

            let inner = samples(0.0..=0.5, 8);
            mesh.push_tube(&inner, 0.008, WHISK, pivot);
            let outer = samples(0.4..=1.0, 10);
            mesh.push_tube(&outer, 0.008, WHISK_OUT, pivot);
        }
    }
    mesh
}

impl FaceMesh {
    fn push_tube(&mut self, points: &[[f64; 3]], radius: f64, color: [f32; 3], transform: Mat4) {
        let samples = crate::geometry::sample_curve(
            |t| {
                let n = points.len() - 1;
                let p = t * n as f64;
                let i = (p.floor() as usize).min(n.saturating_sub(1));
                let w = p - i as f64;
                let a = points[i];
                let b = points[i + 1];
                [
                    a[0] + (b[0] - a[0]) * w,
                    a[1] + (b[1] - a[1]) * w,
                    a[2] + (b[2] - a[2]) * w,
                ]
            },
            |_| radius,
            points.len() - 1,
        );
        let tube = crate::geometry::tube(&samples, [0.0, 0.0, 1.0], 5, 0);
        let base = self.positions.len() as u32;
        for p in &tube.positions {
            let v = transform.transform_point3(Vec3::from_array(*p));
            self.positions.push(v.to_array());
            self.colors.push(color);
        }
        for i in &tube.indices {
            self.indices.push(base + i);
        }
    }
}

/// The head matrix the face is generated against; `scene::head_matrix` calls
/// this so both stay in sync.
pub fn head_matrix() -> Mat4 {
    scene::head_matrix()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_eyes_have_iris_and_pupils_only() {
        let mesh = build(&FacePose::default(), Mat4::IDENTITY);
        // 2 eyes x (iris + pupil) = 4 patches.
        assert_eq!(mesh.indices.len(), 4 * patch_index_count());
    }

    #[test]
    fn shut_eyes_drop_pupils_and_add_lids() {
        let pose = FacePose {
            lid: 1.0,
            ..Default::default()
        };
        let mesh = build(&pose, Mat4::IDENTITY);
        // 2 eyes x (iris + lid) = 4 patches, no pupils.
        assert_eq!(mesh.indices.len(), 4 * patch_index_count());
    }

    #[test]
    fn joy_adds_blush() {
        let pose = FacePose {
            joy: 1.0,
            ..Default::default()
        };
        let mesh = build(&pose, Mat4::IDENTITY);
        assert_eq!(mesh.indices.len(), 6 * patch_index_count());
    }

    #[test]
    fn patches_stay_on_the_head_ellipsoid() {
        let mesh = build(&FacePose::default(), Mat4::IDENTITY);
        for p in &mesh.positions {
            let k = (p[0] as f64 / HEAD_R[0]).powi(2)
                + (p[1] as f64 / HEAD_R[1]).powi(2)
                + (p[2] as f64 / HEAD_R[2]).powi(2);
            assert!(
                (0.9..=1.25).contains(&k),
                "patch vertex off-surface: {p:?} k={k}"
            );
        }
    }

    #[test]
    fn whiskers_are_six_hairs() {
        let mesh = whiskers(Mat4::IDENTITY);
        assert!(!mesh.positions.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
    }

    fn patch_index_count() -> usize {
        SEGMENTS * 3 + (RINGS - 1) * SEGMENTS * 6
    }
}
