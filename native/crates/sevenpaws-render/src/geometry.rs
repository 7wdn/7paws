//! Procedural mesh builders ported from the reference scene.
//!
//! Everything is unlit flat colour; the shapes carry no normals or UVs yet.
//! Index winding follows the reference geometry so front/back culling agrees.

use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// UV sphere with radius 1. `width_segments` around, `height_segments` from
/// pole to pole, matching `THREE.SphereGeometry`.
pub fn uv_sphere(width_segments: usize, height_segments: usize) -> Mesh {
    let mut positions = Vec::with_capacity((width_segments + 1) * (height_segments + 1));
    for iy in 0..=height_segments {
        let v = iy as f64 / height_segments as f64;
        let theta = v * std::f64::consts::PI;
        for ix in 0..=width_segments {
            let u = ix as f64 / width_segments as f64;
            let phi = u * std::f64::consts::TAU;
            positions.push([
                (-phi.cos() * theta.sin()) as f32,
                theta.cos() as f32,
                (phi.sin() * theta.sin()) as f32,
            ]);
        }
    }

    let mut indices = Vec::with_capacity(width_segments * height_segments * 6);
    let stride = width_segments + 1;
    for iy in 0..height_segments {
        for ix in 0..width_segments {
            let a = (iy * stride + ix) as u32;
            let b = ((iy + 1) * stride + ix) as u32;
            let c = ((iy + 1) * stride + ix + 1) as u32;
            let d = (iy * stride + ix + 1) as u32;
            indices.extend_from_slice(&[a, b, d, b, c, d]);
        }
    }
    Mesh { positions, indices }
}

/// Lathe around the Y axis, matching `THREE.LatheGeometry`.
pub fn lathe(points: &[(f64, f64)], segments: usize) -> Mesh {
    let mut positions = Vec::with_capacity((segments + 1) * points.len());
    for i in 0..=segments {
        let phi = i as f64 / segments as f64 * std::f64::consts::TAU;
        for &(radius, y) in points {
            positions.push([
                (radius * phi.sin()) as f32,
                y as f32,
                (radius * phi.cos()) as f32,
            ]);
        }
    }

    let rows = points.len();
    let mut indices = Vec::with_capacity(segments * (rows - 1) * 6);
    for i in 0..segments {
        for j in 0..rows - 1 {
            let a = (i * rows + j) as u32;
            let b = (i * rows + j + 1) as u32;
            let c = ((i + 1) * rows + j + 1) as u32;
            let d = ((i + 1) * rows + j) as u32;
            indices.extend_from_slice(&[a, b, d, b, c, d]);
        }
    }
    Mesh { positions, indices }
}

/// Parametric surface with `slices + 1` x `stacks + 1` vertices, matching
/// `THREE.ParametricGeometry`'s grid layout.
pub fn parametric(slices: usize, stacks: usize, f: impl Fn(f64, f64) -> [f64; 3]) -> Mesh {
    let mut positions = Vec::with_capacity((slices + 1) * (stacks + 1));
    for i in 0..=slices {
        let u = i as f64 / slices as f64;
        for j in 0..=stacks {
            let v = j as f64 / stacks as f64;
            let p = f(u, v);
            positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
        }
    }

    let stride = stacks + 1;
    let mut indices = Vec::with_capacity(slices * stacks * 6);
    for i in 0..slices {
        for j in 0..stacks {
            let a = (i * stride + j) as u32;
            let b = ((i + 1) * stride + j) as u32;
            let c = ((i + 1) * stride + j + 1) as u32;
            let d = (i * stride + j + 1) as u32;
            indices.extend_from_slice(&[a, b, d, b, c, d]);
        }
    }
    Mesh { positions, indices }
}

/// Rounded rectangle extruded along +Y, matching the scene's `roundedSlab`
/// (`ExtrudeGeometry` then `rotateX(-PI/2)`).
pub fn rounded_slab(
    width: f64,
    depth: f64,
    radius: f64,
    height: f64,
    curve_segments: usize,
) -> Mesh {
    let hw = width / 2.0;
    let hd = depth / 2.0;
    let r = radius.max(0.0);

    let mut outline: Vec<(f64, f64)> = Vec::new();
    outline.push((-hw + r, -hd));
    outline.push((hw - r, -hd));
    quadratic_arc(
        &mut outline,
        (hw - r, -hd),
        (hw, -hd),
        (hw, -hd + r),
        curve_segments,
    );
    outline.push((hw, hd - r));
    quadratic_arc(
        &mut outline,
        (hw, hd - r),
        (hw, hd),
        (hw - r, hd),
        curve_segments,
    );
    outline.push((-hw + r, hd));
    quadratic_arc(
        &mut outline,
        (-hw + r, hd),
        (-hw, hd),
        (-hw, hd - r),
        curve_segments,
    );
    outline.push((-hw, -hd + r));
    quadratic_arc(
        &mut outline,
        (-hw, -hd + r),
        (-hw, -hd),
        (-hw + r, -hd),
        curve_segments,
    );
    outline.pop(); // the last arc ends on the first point

    let n = outline.len();
    let mut positions = Vec::with_capacity(2 * n + 2);
    for &(x, y) in &outline {
        positions.push([x as f32, 0.0, (-y) as f32]);
        positions.push([x as f32, height as f32, (-y) as f32]);
    }
    let center_bottom = (2 * n) as u32;
    let center_top = (2 * n + 1) as u32;
    positions.push([0.0, 0.0, 0.0]);
    positions.push([0.0, height as f32, 0.0]);

    let mut indices = Vec::with_capacity(n * 12 + n * 6);
    for i in 0..n {
        let j = (i + 1) % n;
        let b_i = (2 * i) as u32;
        let t_i = (2 * i + 1) as u32;
        let b_j = (2 * j) as u32;
        let t_j = (2 * j + 1) as u32;
        indices.extend_from_slice(&[b_i, b_j, t_j, b_i, t_j, t_i]);
        indices.extend_from_slice(&[center_bottom, b_j, b_i]);
        indices.extend_from_slice(&[center_top, t_i, t_j]);
    }

    Mesh { positions, indices }
}

fn quadratic_arc(
    out: &mut Vec<(f64, f64)>,
    p0: (f64, f64),
    c: (f64, f64),
    p1: (f64, f64),
    n: usize,
) {
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let mt = 1.0 - t;
        out.push((
            mt * mt * p0.0 + 2.0 * mt * t * c.0 + t * t * p1.0,
            mt * mt * p0.1 + 2.0 * mt * t * c.1 + t * t * p1.1,
        ));
    }
}

/// Point on a quadratic Bezier, as `THREE.QuadraticBezierCurve3`.
pub fn quadratic_bezier_point(v0: [f64; 3], v1: [f64; 3], v2: [f64; 3], t: f64) -> [f64; 3] {
    let mt = 1.0 - t;
    [
        mt * mt * v0[0] + 2.0 * mt * t * v1[0] + t * t * v2[0],
        mt * mt * v0[1] + 2.0 * mt * t * v1[1] + t * t * v2[1],
        mt * mt * v0[2] + 2.0 * mt * t * v1[2] + t * t * v2[2],
    ]
}

/// Point on a Catmull-Rom spline, as `THREE.CatmullRomCurve3` with the
/// `'catmullrom'` curve type (uniform, endpoint handles extrapolated).
pub fn catmull_rom_point(points: &[[f64; 3]], t: f64, tension: f64) -> [f64; 3] {
    let n = points.len();
    if n < 2 {
        return points.first().copied().unwrap_or([0.0; 3]);
    }
    let p = (n - 1) as f64 * t;
    let mut index = p.floor() as usize;
    let mut weight = p - index as f64;
    if weight == 0.0 && index >= n - 1 {
        index = n - 2;
        weight = 1.0;
    }
    let extrapolate =
        |a: [f64; 3], b: [f64; 3]| [2.0 * a[0] - b[0], 2.0 * a[1] - b[1], 2.0 * a[2] - b[2]];
    let p0 = if index > 0 {
        points[index - 1]
    } else {
        extrapolate(points[0], points[1])
    };
    let p1 = points[index];
    let p2 = points[index + 1];
    let p3 = if index + 2 < n {
        points[index + 2]
    } else {
        extrapolate(points[n - 1], points[n - 2])
    };
    let axis = |a: f64, b: f64, c: f64, d: f64| {
        let t0 = tension * (c - a);
        let t1 = tension * (d - b);
        let c0 = b;
        let c1 = t0;
        let c2 = -3.0 * b + 3.0 * c - 2.0 * t0 - t1;
        let c3 = 2.0 * b - 2.0 * c + t0 + t1;
        c0 + c1 * weight + c2 * weight * weight + c3 * weight * weight * weight
    };
    [
        axis(p0[0], p1[0], p2[0], p3[0]),
        axis(p0[1], p1[1], p2[1], p3[1]),
        axis(p0[2], p1[2], p2[2], p3[2]),
    ]
}

/// Sampled curve with numeric tangents, ready for [`tube`].
pub struct CurveSamples {
    pub points: Vec<[f64; 3]>,
    pub tangents: Vec<[f64; 3]>,
    pub radii: Vec<f64>,
}

pub fn sample_curve(
    path: impl Fn(f64) -> [f64; 3],
    radius: impl Fn(f64) -> f64,
    segments: usize,
) -> CurveSamples {
    const DELTA: f64 = 1e-4;
    let mut samples = CurveSamples {
        points: Vec::with_capacity(segments + 1),
        tangents: Vec::with_capacity(segments + 1),
        radii: Vec::with_capacity(segments + 1),
    };
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let point = path(t);
        let a = path((t - DELTA).max(0.0));
        let b = path((t + DELTA).min(1.0));
        let mut tangent = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2])
            .sqrt()
            .max(1e-12);
        tangent = [tangent[0] / len, tangent[1] / len, tangent[2] / len];
        samples.points.push(point);
        samples.tangents.push(tangent);
        samples.radii.push(radius(t));
    }
    samples
}

/// Tube along sampled points with a rounded end cap, matching the reference
/// scene's `shapeSausage` ring layout and winding.
pub fn tube(samples: &CurveSamples, ref_axis: [f64; 3], sides: usize, cap: usize) -> Mesh {
    let seg = samples.points.len() - 1;
    let rings = seg + 1 + cap;
    static ANGLES: OnceLock<[(f64, f64); 14]> = OnceLock::new();
    let common_angles = (sides == 14).then(|| {
        ANGLES.get_or_init(|| {
            std::array::from_fn(|k| (k as f64 / 14.0 * std::f64::consts::TAU).sin_cos())
        })
    });
    let mut positions = Vec::with_capacity(rings * sides);
    for r in 0..rings {
        let (point, tangent, radius) = if r <= seg {
            (samples.points[r], samples.tangents[r], samples.radii[r])
        } else {
            let a = (r - seg) as f64 / cap as f64 * std::f64::consts::FRAC_PI_2;
            let end_radius = samples.radii[seg];
            let tangent = samples.tangents[seg];
            let point = samples.points[seg];
            (
                [
                    point[0] + tangent[0] * end_radius * a.sin(),
                    point[1] + tangent[1] * end_radius * a.sin(),
                    point[2] + tangent[2] * end_radius * a.sin(),
                ],
                tangent,
                end_radius * a.cos(),
            )
        };
        let dot = ref_axis[0] * tangent[0] + ref_axis[1] * tangent[1] + ref_axis[2] * tangent[2];
        let mut normal = [
            ref_axis[0] - tangent[0] * dot,
            ref_axis[1] - tangent[1] * dot,
            ref_axis[2] - tangent[2] * dot,
        ];
        let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2])
            .sqrt()
            .max(1e-12);
        normal = [normal[0] / len, normal[1] / len, normal[2] / len];
        let binormal = [
            tangent[1] * normal[2] - tangent[2] * normal[1],
            tangent[2] * normal[0] - tangent[0] * normal[2],
            tangent[0] * normal[1] - tangent[1] * normal[0],
        ];
        for k in 0..sides {
            let (sin, cos) = common_angles.map_or_else(
                || (k as f64 / sides as f64 * std::f64::consts::TAU).sin_cos(),
                |angles| angles[k],
            );
            let c = cos * radius;
            let d = sin * radius;
            positions.push([
                (point[0] + normal[0] * c + binormal[0] * d) as f32,
                (point[1] + normal[1] * c + binormal[1] * d) as f32,
                (point[2] + normal[2] * c + binormal[2] * d) as f32,
            ]);
        }
    }

    static INDICES: OnceLock<Vec<u32>> = OnceLock::new();
    let indices = if rings == 54 && sides == 14 {
        INDICES.get_or_init(|| tube_indices(rings, sides)).clone()
    } else {
        tube_indices(rings, sides)
    };
    Mesh { positions, indices }
}

fn tube_indices(rings: usize, sides: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity((rings - 1) * sides * 6);
    for r in 0..rings - 1 {
        for k in 0..sides {
            let a = (r * sides + k) as u32;
            let b = (r * sides + (k + 1) % sides) as u32;
            let c = a + sides as u32;
            let d = b + sides as u32;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    indices
}

/// Axis-aligned box centred on the origin, as `THREE.BoxGeometry`.
pub fn box_mesh(width: f64, height: f64, depth: f64) -> Mesh {
    let (x, y, z) = (width / 2.0, height / 2.0, depth / 2.0);
    let mut positions = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    let faces: [[[f64; 3]; 4]; 6] = [
        [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]], // +z
        [[x, -y, -z], [-x, -y, -z], [-x, y, -z], [x, y, -z]], // -z
        [[x, -y, z], [x, -y, -z], [x, y, -z], [x, y, z]], // +x
        [[-x, -y, -z], [-x, -y, z], [-x, y, z], [-x, y, -z]], // -x
        [[-x, y, z], [x, y, z], [x, y, -z], [-x, y, -z]], // +y
        [[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], // -y
    ];
    for face in faces {
        let base = positions.len() as u32;
        for corner in face {
            positions.push([corner[0] as f32, corner[1] as f32, corner[2] as f32]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    Mesh { positions, indices }
}
