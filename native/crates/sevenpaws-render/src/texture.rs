//! Coat patterns baked into vertex colours.
//!
//! The reference paints a 256×256 canvas and maps it with the body's `uv`.
//! Computing the pattern per vertex from the same `(u, v)` coordinates gives
//! the same look without a texture upload or a sampler — the body is dense
//! enough (56×44) for stripes and patches to read cleanly.

use crate::coat::{Coat, Pattern};

/// `u` around the body: 0.25 faces the viewer, 0.75 is the back.
pub fn body_uv(x: f64, y: f64, z: f64, mid_z: f64, height: f64) -> (f64, f64) {
    let u = 0.25 + (x.atan2(z - mid_z)) / std::f64::consts::TAU;
    (u.rem_euclid(1.0), (y / height).clamp(0.0, 1.0))
}

/// `u` around the head (same convention), `v` from chin to crown.
pub fn head_uv(x: f64, y: f64, z: f64, radius_y: f64, radius_z: f64) -> (f64, f64) {
    let u = 0.25 + (x.atan2(z)) / std::f64::consts::TAU;
    let v = ((y / radius_y) * 0.5 + 0.5).clamp(0.0, 1.0);
    let _ = radius_z;
    (u.rem_euclid(1.0), v)
}

/// Colour of the body at `(u, v)`.
pub fn body_colour(coat: &Coat, u: f64, v: f64) -> [f32; 3] {
    match coat.pattern {
        Pattern::Tabby => {
            if tabby_stripe(u, v) {
                coat.stripe
            } else {
                coat.fur
            }
        }
        Pattern::Calico => {
            for (pu, pv, ru, rv, colour) in CALICO_BODY {
                if ellipse(u, v, pu, pv, ru, rv) {
                    return match colour {
                        0 => coat.patch_a,
                        _ => coat.patch_b,
                    };
                }
            }
            coat.fur
        }
        Pattern::Solid | Pattern::Point => coat.fur,
    }
}

/// Colour of the head at `(u, v)`; the point coat darkens the muzzle.
pub fn head_colour(coat: &Coat, u: f64, v: f64) -> [f32; 3] {
    match coat.pattern {
        Pattern::Tabby => {
            if tabby_head_stripe(u, v) {
                coat.stripe
            } else {
                coat.fur
            }
        }
        Pattern::Calico => {
            for (pu, pv, ru, rv, colour) in CALICO_HEAD {
                if ellipse(u, v, pu, pv, ru, rv) {
                    return if colour == 0 {
                        coat.patch_a
                    } else {
                        coat.patch_b
                    };
                }
            }
            coat.fur
        }
        Pattern::Point => {
            // A soft mask over the muzzle, centred where the face sits.
            let du = wrap_delta(u, 0.25) / 0.18;
            let dv = (v - 0.533) / 0.238;
            let d = (du * du + dv * dv).sqrt();
            if d < 0.65 {
                coat.patch_a
            } else if d < 1.0 {
                mix(coat.patch_a, coat.fur, ((d - 0.65) / 0.35) as f32)
            } else {
                coat.fur
            }
        }
        Pattern::Solid => coat.fur,
    }
}

/// Body stripes: two flank columns of leaf-shaped marks plus a spine line,
/// ported from the reference's tabby marks.
fn tabby_stripe(u: f64, v: f64) -> bool {
    // Six marks per flank, longer near the shoulders and tapering down.
    const MARKS: [(f64, f64, f64); 6] = [
        (0.2, 0.17, 0.05),
        (0.285, 0.10, 0.03),
        (0.37, 0.19, 0.06),
        (0.455, 0.12, 0.035),
        (0.54, 0.16, 0.05),
        (0.62, 0.09, 0.03),
    ];
    for &(height, len, droop) in &MARKS {
        // A leaf from the spine outward on each flank.
        if leaf(
            u,
            v,
            0.86,
            height + 0.02,
            0.86 + len + 0.12,
            height - droop,
            0.022,
        ) {
            return true;
        }
        if leaf(
            u,
            v,
            0.64,
            height + 0.02,
            0.64 - len - 0.12,
            height - droop,
            0.022,
        ) {
            return true;
        }
    }
    // Spine.
    leaf(u, v, 0.75, 0.12, 0.75, 0.7, 0.025)
}

fn tabby_head_stripe(u: f64, v: f64) -> bool {
    leaf(u, v, 0.75, 0.35, 0.75, 0.85, 0.03)
        || leaf(u, v, 0.68, 0.45, 0.62, 0.72, 0.022)
        || leaf(u, v, 0.82, 0.45, 0.88, 0.72, 0.022)
}

const CALICO_BODY: [(f64, f64, f64, f64, u8); 4] = [
    (0.04, 0.42, 0.15, 0.2, 0),
    (0.56, 0.22, 0.13, 0.13, 1),
    (0.78, 0.5, 0.16, 0.22, 1),
    (0.5, 0.56, 0.1, 0.12, 0),
];

const CALICO_HEAD: [(f64, f64, f64, f64, u8); 6] = [
    (0.10, 0.70, 0.14, 0.28, 0),
    (0.41, 0.73, 0.12, 0.26, 1),
    (0.75, 0.55, 0.24, 0.36, 1),
    (0.5, 0.97, 0.62, 0.22, 1),
    (0.06, 0.93, 0.3, 0.26, 0),
    (0.97, 0.48, 0.11, 0.2, 0),
];

fn ellipse(u: f64, v: f64, pu: f64, pv: f64, ru: f64, rv: f64) -> bool {
    let du = wrap_delta(u, pu) / ru;
    let dv = (v - pv) / rv;
    du * du + dv * dv <= 1.0
}

/// Distance between two `u` coordinates on the wrapped circle.
fn wrap_delta(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(1.0);
    if d > 0.5 { d - 1.0 } else { d }
}

/// A leaf-shaped mark from `(u0, v0)` to `(u1, v1)` with half-width `th` at
/// its centre, pointed at both ends.
fn leaf(u: f64, v: f64, u0: f64, v0: f64, u1: f64, v1: f64, th: f64) -> bool {
    let du = wrap_delta(u1, u0);
    let dv = v1 - v0;
    let len2 = du * du + dv * dv;
    if len2 < 1e-9 {
        return false;
    }
    let pu = wrap_delta(u, u0);
    let pv = v - v0;
    let t = (pu * du + pv * dv) / len2;
    if !(0.0..=1.0).contains(&t) {
        return false;
    }
    // Perpendicular distance, with the width tapering to zero at both ends.
    let proj_u = du * t;
    let proj_v = dv * t;
    let dist = ((pu - proj_u).powi(2) + (pv - proj_v).powi(2)).sqrt();
    let taper = (std::f64::consts::PI * t).sin();
    dist <= th * taper
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coat::COATS;

    fn coat(id: &str) -> &'static Coat {
        COATS.iter().find(|c| c.id == id).expect("coat")
    }

    #[test]
    fn solid_coats_have_one_body_colour() {
        let tuxedo = coat("tuxedo");
        let c = body_colour(tuxedo, 0.3, 0.5);
        assert_eq!(c, tuxedo.fur);
    }

    #[test]
    fn tabby_stripes_differ_from_the_fur() {
        let orange = coat("orange");
        // Sweep the whole surface, like the vertex bake does.
        let mut stripes = 0;
        for i in 0..2000 {
            let u = (i % 50) as f64 / 50.0;
            let v = (i / 50) as f64 / 39.0;
            if body_colour(orange, u, v) == orange.stripe {
                stripes += 1;
            }
        }
        assert!(stripes > 5, "expected stripes on the flank, got {stripes}");
    }

    #[test]
    fn calico_patches_cover_both_colours() {
        let calico = coat("calico");
        let mut a = 0;
        let mut b = 0;
        for i in 0..400 {
            let u = (i % 20) as f64 / 20.0;
            let v = (i / 20) as f64 / 20.0;
            let c = body_colour(calico, u, v);
            if c == calico.patch_a {
                a += 1;
            } else if c == calico.patch_b {
                b += 1;
            }
        }
        assert!(a > 0 && b > 0, "both patch colours should show");
    }

    #[test]
    fn point_coat_masks_the_muzzle() {
        let siamese = coat("siamese");
        let muzzle = head_colour(siamese, 0.25, 0.533);
        let crown = head_colour(siamese, 0.75, 0.9);
        assert_eq!(muzzle, siamese.patch_a, "muzzle is dark");
        assert_eq!(crown, siamese.fur, "crown keeps the light fur");
    }

    #[test]
    fn body_uv_wraps_at_the_back() {
        let (u, _) = body_uv(0.0, 1.0, -2.0, 0.0, 2.5);
        assert!((u - 0.75).abs() < 1e-9);
    }
}
