//! Built-in coat maps, rasterized at coat selection time.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

use crate::coat::{Coat, Pattern};

const SIZE: u32 = 256;
pub(crate) const UNTEXTURED: [f32; 2] = [0.0, -1.0];

#[derive(Clone)]
pub(crate) struct CoatTexture {
    pub size: u32,
    pub layers: [Vec<Vec<u8>>; 2],
}

impl CoatTexture {
    pub fn new(coat: &Coat) -> Self {
        if coat.pattern == Pattern::Solid && !coat.textured {
            return Self {
                size: 1,
                layers: [vec![vec![255; 4]], vec![vec![255; 4]]],
            };
        }
        let [r, g, b] = bytes(coat.fur);
        let base = || {
            let mut map = Pixmap::new(SIZE, SIZE).unwrap();
            map.fill(Color::from_rgba8(r, g, b, 255));
            map
        };
        let mut body = base();
        let mut head = base();
        match coat.pattern {
            Pattern::Tabby => tabby(&mut body, &mut head, coat.stripe),
            Pattern::Patches { a, b } => {
                for (map, patches) in [(&mut body, BODY_PATCHES), (&mut head, HEAD_PATCHES)] {
                    for patch in patches {
                        patch.draw(map, if patch.second { b } else { a });
                    }
                }
            }
            Pattern::Point { mask } => face_mask(&mut head, coat.fur, mask),
            Pattern::Solid => {}
        }
        if coat.custom {
            crate::coat::with_spots(|spots| {
                for spot in spots {
                    let map = if spot.part == "head" {
                        &mut head
                    } else {
                        &mut body
                    };
                    draw_spot(map, spot);
                }
            });
        }
        Self {
            size: SIZE,
            layers: [mips(body.take()), mips(head.take())],
        }
    }
}

/// Two actors keep independent maps, including custom spots captured before a coat change.
pub(crate) fn handoff_layers(new: &CoatTexture, old: &CoatTexture) -> (u32, Vec<Vec<Vec<u8>>>) {
    let size = new.size.max(old.size);
    let expand = |maps: &CoatTexture| {
        if maps.size == size {
            return maps.layers.to_vec();
        }
        maps.layers
            .iter()
            .map(|layer| {
                let mut mips = Vec::new();
                let mut dim = size;
                loop {
                    mips.push(layer[0][..4].repeat((dim * dim) as usize));
                    if dim == 1 {
                        break;
                    }
                    dim /= 2;
                }
                mips
            })
            .collect::<Vec<_>>()
    };
    let mut layers = expand(new);
    layers.extend(expand(old));
    (size, layers)
}

fn draw_spot(map: &mut Pixmap, spot: &sevenpaws_config::cats::CatSpot) {
    let mut builder = PathBuilder::new();
    builder.push_oval(tiny_skia::Rect::from_xywh(-1.0, -1.0, 2.0, 2.0).unwrap());
    let path = builder.finish().unwrap();
    let color = crate::coat::rgb(u32::from_str_radix(&spot.color[1..], 16).unwrap());
    let mut paint = paint(color);
    let [r, g, b] = bytes(color);
    paint.set_color_rgba8(r, g, b, (spot.opacity * 255.0).round() as u8);
    paint.anti_alias = true;
    let (sin, cos) = (spot.rotation as f32).to_radians().sin_cos();
    let s = SIZE as f32;
    let rx = spot.rx as f32 * s;
    let ry = spot.ry as f32 * s;
    for offset in [-1.0, 0.0, 1.0] {
        let transform = Transform::from_row(
            cos * rx,
            sin * rx,
            -sin * ry,
            cos * ry,
            (spot.x as f32 + offset) * s,
            (1.0 - spot.y as f32) * s,
        );
        map.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }
}

fn bytes(color: [f32; 3]) -> [u8; 3] {
    color.map(|c| (c * 255.0).round() as u8)
}

fn paint(color: [f32; 3]) -> Paint<'static> {
    let [r, g, b] = bytes(color);
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

fn tabby(body: &mut Pixmap, head: &mut Pixmap, stripe: [f32; 3]) {
    let paint = paint(stripe);
    let marks = [
        (0.2, 0.17, 0.05),
        (0.285, 0.1, 0.03),
        (0.37, 0.19, 0.06),
        (0.455, 0.12, 0.035),
        (0.54, 0.16, 0.05),
        (0.62, 0.09, 0.03),
    ];
    for (v, len, droop) in marks {
        leaf(
            body,
            &paint,
            [0.86, v + 0.02],
            [0.86 + len + 0.12, v - droop],
            0.02,
        );
        leaf(
            body,
            &paint,
            [0.64, v + 0.02],
            [0.64 - len - 0.12, v - droop],
            0.02,
        );
    }
    leaf(body, &paint, [0.75, 0.12], [0.75, 0.7], 0.02);
    for (a, b, width) in [
        ([0.75, 0.35], [0.75, 0.85], 0.022),
        ([0.68, 0.45], [0.62, 0.72], 0.016),
        ([0.82, 0.45], [0.88, 0.72], 0.016),
    ] {
        leaf(head, &paint, a, b, width);
    }
}

fn leaf(map: &mut Pixmap, paint: &Paint, from: [f32; 2], to: [f32; 2], width: f32) {
    let s = SIZE as f32;
    let [x0, y0] = [from[0] * s, (1.0 - from[1]) * s];
    let [x1, y1] = [to[0] * s, (1.0 - to[1]) * s];
    let [dx, dy] = [x1 - x0, y1 - y0];
    let w = width * s / dx.hypot(dy);
    let [nx, ny] = [-dy * w, dx * w];
    for offset in [-s, 0.0, s] {
        let [mx, my] = [(x0 + x1) * 0.5 + offset, (y0 + y1) * 0.5];
        let mut path = PathBuilder::new();
        path.move_to(x0 + offset, y0);
        path.quad_to(mx + nx, my + ny, x1 + offset, y1);
        path.quad_to(mx - nx * 0.9, my - ny * 0.9, x0 + offset, y0);
        path.close();
        map.fill_path(
            &path.finish().unwrap(),
            paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

struct Patch {
    center: [f32; 2],
    radius: [f32; 2],
    rotation: f32,
    wobble: f32,
    phase: f32,
    second: bool,
}

impl Patch {
    const fn new(
        center: [f32; 2],
        radius: [f32; 2],
        rotation: f32,
        wobble: f32,
        phase: f32,
        second: bool,
    ) -> Self {
        Self {
            center,
            radius,
            rotation,
            wobble,
            phase,
            second,
        }
    }

    fn draw(&self, map: &mut Pixmap, color: [f32; 3]) {
        let paint = paint(color);
        let (sin, cos) = self.rotation.sin_cos();
        let s = SIZE as f32;
        for offset in [-1.0, 0.0, 1.0] {
            let mut path = PathBuilder::new();
            for i in 0..48 {
                let theta = i as f32 / 48.0 * std::f32::consts::TAU;
                let wobble = 1.0
                    + self.wobble
                        * (0.7 * (3.0 * theta + self.phase).sin()
                            + 0.3 * (5.0 * theta + 1.7 * self.phase).sin());
                let x = theta.cos() * self.radius[0] * wobble;
                let y = theta.sin() * self.radius[1] * wobble;
                let px = (self.center[0] + offset + x * cos - y * sin) * s;
                let py = (1.0 - self.center[1] + x * sin + y * cos) * s;
                if i == 0 {
                    path.move_to(px, py);
                } else {
                    path.line_to(px, py);
                }
            }
            path.close();
            map.fill_path(
                &path.finish().unwrap(),
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

const BODY_PATCHES: &[Patch] = &[
    Patch::new([0.04, 0.42], [0.15, 0.2], 0.2, 0.12, 0.6, false),
    Patch::new([0.56, 0.22], [0.13, 0.13], 0.0, 0.14, 2.1, true),
    Patch::new([0.78, 0.5], [0.16, 0.22], 0.0, 0.12, 4.2, true),
    Patch::new([0.5, 0.56], [0.1, 0.12], 0.0, 0.14, 1.3, false),
];

const HEAD_PATCHES: &[Patch] = &[
    Patch::new([0.10, 0.70], [0.14, 0.28], 0.3, 0.12, 0.7, false),
    Patch::new([0.41, 0.73], [0.12, 0.26], -0.3, 0.12, 3.4, true),
    Patch::new([0.75, 0.55], [0.24, 0.36], 0.0, 0.1, 5.1, true),
    Patch::new([0.5, 0.97], [0.62, 0.22], 0.0, 0.05, 4.4, true),
    Patch::new([0.06, 0.93], [0.3, 0.26], 0.0, 0.12, 0.3, false),
    Patch::new([0.97, 0.48], [0.11, 0.2], 0.0, 0.12, 2.6, false),
];

fn face_mask(map: &mut Pixmap, fur: [f32; 3], mask: [f32; 3]) {
    let s = SIZE as f32;
    for (i, pixel) in map.pixels_mut().iter_mut().enumerate() {
        let x = ((i % SIZE as usize) as f32 + 0.5) / s;
        let y = ((i / SIZE as usize) as f32 + 0.5) / s;
        let r = ((x - 0.25) / 0.18).hypot((y - 0.533) / 0.238);
        if r < 1.0 {
            let a = ((1.0 - r) / 0.35).min(1.0);
            let [r, g, b] = bytes(std::array::from_fn(|j| fur[j] + (mask[j] - fur[j]) * a));
            *pixel = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
        }
    }
}

fn mips(base: Vec<u8>) -> Vec<Vec<u8>> {
    let mut levels = vec![base];
    let mut size = SIZE as usize;
    while size > 1 {
        let source = levels.last().unwrap();
        let half = size / 2;
        let mut next = vec![0; half * half * 4];
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let i = (y * 2 * size + x * 2) * 4 + c;
                    let b = i + size * 4;
                    next[(y * half + x) * 4 + c] = ((u16::from(source[i])
                        + u16::from(source[i + 4])
                        + u16::from(source[b])
                        + u16::from(source[b + 4])
                        + 2)
                        / 4) as u8;
                }
            }
        }
        levels.push(next);
        size = half;
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coat::COATS;

    fn texel(map: &CoatTexture, part: usize, x: f32, y: f32) -> [u8; 3] {
        let s = map.size as usize;
        let i = ((y * s as f32) as usize * s + (x * s as f32) as usize) * 4;
        map.layers[part][0][i..i + 3].try_into().unwrap()
    }

    #[test]
    fn custom_spots_wrap_rotate_and_blend_in_order() {
        use sevenpaws_config::cats::{CatSpot, CustomCat};
        let mut cat = CustomCat {
            fur: "#000000".into(),
            pattern: "solid".into(),
            spots: vec![CatSpot {
                x: 0.0,
                y: 0.5,
                rx: 0.06,
                ry: 0.2,
                color: "#00ff00".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        cat.normalize();
        crate::coat::set_custom(&cat);
        let map = CoatTexture::new(&crate::coat::active());
        assert_eq!(texel(&map, 0, 0.01, 0.5), [0, 255, 0]);
        assert_eq!(texel(&map, 0, 0.99, 0.5), [0, 255, 0]);
        assert_eq!(texel(&map, 1, 0.01, 0.5), [0, 0, 0]);
        assert_eq!(texel(&map, 0, 0.12, 0.5), [0, 0, 0]);
        cat.spots[0].rotation = 90.0;
        crate::coat::set_custom(&cat);
        let rotated = CoatTexture::new(&crate::coat::active());
        assert_eq!(texel(&rotated, 0, 0.12, 0.5), [0, 255, 0]);
        cat.spots.push(CatSpot {
            color: "#ff0000".into(),
            opacity: 0.5,
            ..cat.spots[0].clone()
        });
        crate::coat::set_custom(&cat);
        let blended = CoatTexture::new(&crate::coat::active());
        let pixel = texel(&blended, 0, 0.01, 0.5);
        assert!(pixel[0].abs_diff(128) <= 1 && pixel[1].abs_diff(127) <= 1 && pixel[2] == 0);
        assert!(
            blended.layers.iter().all(|layer| layer[0]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] == 255))
        );
        crate::coat::set_active("tuxedo");
    }

    #[test]
    fn all_coats_have_complete_and_opaque_maps() {
        for coat in &COATS {
            let map = CoatTexture::new(coat);
            for layer in map.layers {
                assert_eq!(layer.len(), map.size.ilog2() as usize + 1, "{}", coat.id);
                for (level, mip) in layer.iter().enumerate() {
                    assert_eq!(mip.len(), ((map.size >> level).pow(2) * 4) as usize);
                    assert!(mip.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
                }
            }
        }
    }

    #[test]
    fn tabby_stripes_stay_on_the_flanks_and_back() {
        for i in [1, 2, 11] {
            let coat = &COATS[i];
            let maps = CoatTexture::new(coat);
            assert_eq!(texel(&maps, 0, 0.25, 0.52), bytes(coat.fur));
            assert_eq!(texel(&maps, 0, 0.75, 0.52), bytes(coat.stripe));
            assert_eq!(texel(&maps, 1, 0.25, 0.45), bytes(coat.fur));
            assert_eq!(texel(&maps, 1, 0.75, 0.45), bytes(coat.stripe));
        }
    }

    #[test]
    fn patches_keep_their_side_wrap_and_overlap_order() {
        for i in [3, 10] {
            let coat = &COATS[i];
            let maps = CoatTexture::new(coat);
            let Pattern::Patches { a, b } = coat.pattern else {
                unreachable!()
            };
            assert_eq!(texel(&maps, 1, 0.10, 0.30), bytes(a));
            assert_eq!(texel(&maps, 1, 0.41, 0.27), bytes(b));
            assert_eq!(texel(&maps, 1, 0.20, 0.03), bytes(a));
            assert_eq!(texel(&maps, 0, 0.99, 0.58), bytes(a));
            assert_eq!(texel(&maps, 0, 0.01, 0.58), bytes(a));
        }
    }

    #[test]
    fn point_mask_centers_on_the_muzzle_and_fades_to_the_fur() {
        let coat = &COATS[4];
        let maps = CoatTexture::new(coat);
        assert_eq!(texel(&maps, 1, 0.25, 0.533), bytes(coat.paw));
        let fade = texel(&maps, 1, 0.25, 0.73)[0];
        assert!(fade > bytes(coat.paw)[0] && fade < bytes(coat.fur)[0]);
        assert_eq!(texel(&maps, 1, 0.25, 0.20), bytes(coat.fur));
        assert_eq!(texel(&maps, 1, 0.75, 0.533), bytes(coat.fur));
    }
}
