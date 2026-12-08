//! Small numeric helpers mirroring the reference scene's spline sampling.

pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

pub fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let t = clamp((v - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Samples a 2D Catmull-Rom spline (uniform, tension 0.5) at `divisions + 1`
/// evenly spaced parameters, matching `THREE.SplineCurve#getPoints`.
pub fn spline_table(points: &[(f64, f64)], divisions: usize) -> Vec<(f64, f64)> {
    (0..=divisions)
        .map(|i| spline_point(points, i as f64 / divisions as f64))
        .collect()
}

fn spline_point(points: &[(f64, f64)], t: f64) -> (f64, f64) {
    let n = points.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    if n == 1 {
        return points[0];
    }
    let p = (n - 1) as f64 * t;
    let index = (p.floor() as usize).min(n - 2);
    let weight = p - index as f64;
    let i0 = index.saturating_sub(1);
    let i1 = index;
    let i2 = (index + 1).min(n - 1);
    let i3 = (index + 2).min(n - 1);
    (
        catmull(
            points[i0].0,
            points[i1].0,
            points[i2].0,
            points[i3].0,
            weight,
        ),
        catmull(
            points[i0].1,
            points[i1].1,
            points[i2].1,
            points[i3].1,
            weight,
        ),
    )
}

fn catmull(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

/// Piecewise-linear lookup by the spline's x coordinate, as the scene's
/// `spline()` helper does.
pub fn spline_lookup(table: &[(f64, f64)], x: f64) -> f64 {
    let mut k = 0;
    while k + 2 < table.len() && table[k + 1].0 < x {
        k += 1;
    }
    let a = table[k];
    let b = table[k + 1];
    let f = clamp((x - a.0) / (b.0 - a.0).max(1e-6), 0.0, 1.0);
    a.1 + (b.1 - a.1) * f
}
