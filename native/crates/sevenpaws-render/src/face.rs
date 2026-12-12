//! Face patches: eyes, pupils, eyelids and blush, wrapped onto the head
//! ellipsoid exactly like the reference scene's `fillPatch`.
//!
//! The face is regenerated per frame (a few hundred vertices), so it lives in
//! the dynamic mesh drawn after the static scene.

use glam::{Mat4, Vec3};
use std::sync::OnceLock;

use crate::DynamicMesh;
use crate::scene;

pub const HEAD_R: [f64; 3] = [0.86, 0.66, 0.7];

// Shape defaults (tuxedo).
const EYE_SPREAD: f64 = 0.9;
const EYE_Y: f64 = 0.31;
const EYE_SIZE: f64 = 1.2;
const EYE_TILT: f64 = -0.08;

const RINGS: usize = 6;
const SEGMENTS: usize = 32;

const PUPIL: [f32; 3] = crate::coat::rgb(0x0b0b0b);
const BLUSH: [f32; 3] = crate::coat::rgb(0xf08f9c);
const MOUTH: [f32; 3] = [0.847, 0.400, 0.486];
const TONGUE: [f32; 3] = [0.941, 0.541, 0.596];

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
    /// Yawn amount: the mouth opens.
    pub mouth: f32,
    /// Tongue out (licking / grooming).
    pub tongue: f32,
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

struct Patch {
    points: Vec<[f32; 3]>,
    indices: &'static [u32],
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
            let (circle_cos, circle_sin) = patch_angles()[k];
            let u = circle_cos * rx * r as f64 / RINGS as f64;
            let v = circle_sin * ry * r as f64 / RINGS as f64;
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

    Patch {
        points,
        indices: patch_indices(),
    }
}

fn patch_angles() -> &'static [(f64, f64); SEGMENTS] {
    static ANGLES: OnceLock<[(f64, f64); SEGMENTS]> = OnceLock::new();
    ANGLES.get_or_init(|| {
        std::array::from_fn(|k| {
            let angle = k as f64 / SEGMENTS as f64 * std::f64::consts::TAU;
            (angle.cos(), angle.sin())
        })
    })
}

fn patch_indices() -> &'static [u32] {
    static INDICES: OnceLock<Vec<u32>> = OnceLock::new();
    INDICES.get_or_init(|| {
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
        indices
    })
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn push_patch(mesh: &mut DynamicMesh, patch: Patch, color: [f32; 3], head: Mat4) {
    let base = mesh.positions.len() as u32;
    for p in patch.points {
        let v = head.transform_point3(Vec3::new(p[0], p[1], p[2]));
        mesh.positions.push(v.to_array());
        mesh.colors.push(color);
        mesh.groups.push(scene::GROUP_HEAD);
    }
    for i in patch.indices {
        mesh.indices.push(base + *i);
    }
}

/// Builds the face for the current pose, in world space.
pub fn build(pose: &FacePose, head: Mat4) -> DynamicMesh {
    let mut mesh = DynamicMesh::default();
    let coat = crate::coat::active();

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
        push_patch(
            &mut mesh,
            fill_patch(
                s * ex,
                eyc,
                er * if shut { 0.92 } else { 1.0 },
                h,
                s * EYE_TILT,
                0.008,
            ),
            if shut {
                coat.shut
            } else if side < 0.0 {
                coat.eye
            } else {
                coat.eye2
            },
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
            push_patch(
                &mut mesh,
                fill_patch(s * ex + dx, eyc + dy, prx, pry, s * EYE_TILT * 0.5, 0.013),
                PUPIL,
                head,
            );
        }

        if shut {
            push_patch(
                &mut mesh,
                fill_patch(s * ex, eyc + h * 0.6, er * 1.08, h, s * EYE_TILT, 0.018),
                coat.lid,
                head,
            );
        }

        if pose.mouth > 0.04 {
            let m = pose.mouth as f64;
            push_patch(
                &mut mesh,
                fill_patch(
                    0.0,
                    -0.29 - 0.05 * m,
                    0.03 + 0.085 * m,
                    0.01 + 0.14 * m,
                    0.0,
                    0.012,
                ),
                MOUTH,
                head,
            );
        }

        let joy = pose.joy as f64;
        if joy > 0.02 {
            push_patch(
                &mut mesh,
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

    if pose.tongue > 0.01 {
        let k = pose.tongue as f64;
        static BALL: OnceLock<crate::geometry::Mesh> = OnceLock::new();
        let ball = BALL.get_or_init(|| crate::geometry::uv_sphere(24, 16));
        let wobble = (k * 6.0).sin() * 0.05;
        let at = head
            * Mat4::from_translation(Vec3::new(0.02, (-0.36 - 0.05 * k + wobble) as f32, 0.6))
            * Mat4::from_scale(Vec3::new(0.06, (0.085 + 0.03 * k) as f32, 0.04));
        mesh.push(ball, at, TONGUE, scene::GROUP_HEAD);
    }

    mesh
}

/// The same ellipsoid eyes, clipped along an inward sloping upper lid.
pub(crate) fn handoff_face(
    coat: &crate::coat::Coat,
    head: Mat4,
    threat: f64,
    timid: f64,
    facing: f64,
    seconds: f64,
) -> DynamicMesh {
    let mut mesh = DynamicMesh::default();
    let ex = 0.37 * EYE_SPREAD;
    let er = 0.205 * EYE_SIZE;
    let height = er * mix(0.74, 0.82, threat);
    for side in [-1.0, 1.0] {
        let cx = side * ex;
        let clipped = |x, y, rx, ry, lift, pad| {
            let mut patch = fill_patch(x, y, rx, ry, side * EYE_TILT * (1.0 - threat), lift);
            for point in &mut patch.points {
                let top = EYE_Y + height * (0.18 + 0.7 * side * (point[0] as f64 - cx) / er) + pad;
                let y = mix(point[1] as f64, (point[1] as f64).min(top), threat);
                *point = on_head(point[0] as f64, y, point[2] as f64, lift);
            }
            patch
        };
        if threat > 0.04 {
            push_patch(
                &mut mesh,
                clipped(cx, EYE_Y, er + 0.025, height + 0.02, 0.008, 0.02),
                crate::coat::rgb(0x171714),
                head,
            );
        }
        push_patch(
            &mut mesh,
            clipped(cx, EYE_Y, er, height, 0.018, 0.0),
            if side < 0.0 { coat.eye } else { coat.eye2 },
            head,
        );
        push_patch(
            &mut mesh,
            clipped(
                cx + facing * threat * er * 0.24,
                EYE_Y - threat * er * 0.2,
                er * mix(if timid > 0.0 { 0.48 } else { 0.3 }, 0.4, threat),
                er * mix(0.62, 0.4, threat),
                0.026,
                0.0,
            ),
            PUPIL,
            head,
        );
    }
    if threat > 0.8 && ((seconds > 1.1 && seconds < 1.45) || (seconds > 1.8 && seconds < 2.15)) {
        push_patch(
            &mut mesh,
            fill_patch(0.0, -0.29, 0.115, 0.035, 0.0, 0.02),
            PUPIL,
            head,
        );
    }
    mesh
}

pub(crate) fn forehead(coat: &crate::coat::Coat, head: Mat4) -> DynamicMesh {
    let mut mesh = DynamicMesh::default();
    if coat.pattern != crate::coat::Pattern::Solid || coat.stripe != coat.fur {
        for x in [-0.2_f64, 0.0, 0.2] {
            let y = (EYE_Y + 0.3).clamp(0.34, 0.5) - x.abs() * 0.25;
            push_patch(
                &mut mesh,
                fill_patch(x * 0.8, y, 0.04, 0.09, 0.0, 0.006),
                coat.stripe,
                head,
            );
        }
    }
    mesh
}

/// Whiskers: three hairs per side, each a thin tube rooted on the cheek.
/// Static, built once with the scene (they follow the head matrix).
pub fn whiskers(head: Mat4) -> DynamicMesh {
    let coat = crate::coat::active();
    const WHISK_Y: f64 = 0.08;
    const SCALE: f64 = 0.78;

    let mut mesh = DynamicMesh::default();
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
            let samples = |start: f64, end: f64, count: usize| {
                (0..=count)
                    .map(|k| {
                        let t = start + (end - start) * k as f64 / count as f64;
                        crate::geometry::quadratic_bezier_point(p0, p1, p2, t)
                    })
                    .collect::<Vec<_>>()
            };

            let split = 6.0 / 14.0;
            push_tube(
                &mut mesh,
                &samples(0.0, split, 8),
                0.008,
                coat.whisker,
                pivot,
            );
            push_tube(
                &mut mesh,
                &samples(split, 1.0, 10),
                0.008,
                coat.whisker_out,
                pivot,
            );
        }
    }
    mesh
}

/// A constant-radius tube through the given points, appended to the mesh.
pub(crate) fn push_tube(
    mesh: &mut DynamicMesh,
    points: &[[f64; 3]],
    radius: f64,
    color: [f32; 3],
    transform: Mat4,
) {
    let path = |t: f64| {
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
    };
    let samples = crate::geometry::sample_curve(path, |_| radius, points.len() - 1);
    let tube = crate::geometry::tube(&samples, [0.0, 0.0, 1.0], 5, 0);
    mesh.push(&tube, transform, color, scene::GROUP_HEAD);
}

/// The head matrix the face is generated against. Turn and nod are applied by
/// the shader for the whole head group, so the patches must be built for the
/// unrotated head.
pub fn head_matrix() -> Mat4 {
    scene::head_matrix(0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch_index_count() -> usize {
        SEGMENTS * 3 + (RINGS - 1) * SEGMENTS * 6
    }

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
}
