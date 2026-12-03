//! Static scene for the Phase 0 spike: the 65% keyboard, the mouse, and the
//! cat's body, head, ears, hind feet, forelimbs and tail, all built
//! procedurally with the same dimensions as the reference scene. Eyes, muzzle,
//! whiskers and coat textures come in later phases.

use glam::{Mat4, Vec3};

use crate::geometry::{self, Mesh};
use crate::math::{self, spline_lookup, spline_table};

const KB_UNIT: f64 = 0.18;

const BODY_H: f64 = 2.5;
const NECK_W: f64 = 1.31;
const SHOULDER_W: f64 = 1.15;

// Shape defaults (tuxedo / SHAPE table).
const BODY_W: f64 = 0.86;
const BODY_H_SCALE: f64 = 0.98;
const HEAD_SIZE: f64 = 0.86;
const HEAD_W: f64 = 0.94;
const HEAD_H: f64 = 1.01;
const HEAD_R: [f64; 3] = [0.86, 0.66, 0.7];
const FOOT_SIZE: f64 = 0.89;

// --- palette (tuxedo: the default coat) ---
const BOARD: [f32; 3] = hex(0x22231f);

fn patch() -> [f32; 3] {
    crate::coat::active().paw
}
fn line() -> [f32; 3] {
    crate::coat::active().line
}

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Head,
    Body,
    Tail,
    Keyboard,
    Mouse,
}

/// Vertex groups the shader animates: static parts never move; the cat group
/// leans and breathes; the head group additionally turns and nods.
pub const GROUP_STATIC: u32 = 0;
pub const GROUP_CAT: u32 = 3;
pub const GROUP_HEAD: u32 = 4;

#[derive(Debug, Default)]
pub struct Scene {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub groups: Vec<u32>,
    pub indices: Vec<u32>,
    /// Indices for back-side shells, drawn with front faces culled.
    pub back_indices: Vec<u32>,
    /// World-space AABB per interactive part, in `Part` order.
    pub parts: Vec<(Part, [f32; 6])>,
    group: u32,
}

impl Scene {
    pub fn build() -> Self {
        let mut scene = Scene::default();
        with_part(&mut scene, Part::Body, build_body);
        with_part(&mut scene, Part::Head, build_head);
        with_part(&mut scene, Part::Keyboard, build_keyboard);
        scene.parts.push((Part::Tail, crate::tail::bounds()));
        scene.parts.push((Part::Mouse, crate::mouse::bounds()));
        scene.parts.sort_by_key(|(part, _)| *part);
        scene
    }

    /// Window-normalized hit rectangles `[x, y, w, h]`, projected from the
    /// part AABBs, in `Part` order (head first) with the same padding as the
    /// reference scene.
    pub fn hit_regions(&self, view_proj: Mat4) -> Vec<[f32; 4]> {
        const PAD: f32 = 0.012;
        self.parts
            .iter()
            .map(|(_, bounds)| {
                let [min_x, min_y, min_z, max_x, max_y, max_z] = *bounds;
                let (mut x0, mut y0, mut x1, mut y1) = (
                    f32::INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                );
                for x in [min_x, max_x] {
                    for y in [min_y, max_y] {
                        for z in [min_z, max_z] {
                            let p = view_proj * Vec3::new(x, y, z).extend(1.0);
                            let px = (p.x / p.w + 1.0) / 2.0;
                            let py = (1.0 - p.y / p.w) / 2.0;
                            x0 = x0.min(px);
                            x1 = x1.max(px);
                            y0 = y0.min(py);
                            y1 = y1.max(py);
                        }
                    }
                }
                let x0 = (x0 - PAD).clamp(0.0, 1.0);
                let y0 = (y0 - PAD).clamp(0.0, 1.0);
                let x1 = (x1 + PAD).clamp(0.0, 1.0);
                let y1 = (y1 + PAD).clamp(0.0, 1.0);
                [x0, y0, x1 - x0, y1 - y0]
            })
            .collect()
    }
}

/// Builds one interactive part and records its world AABB.
fn with_part(scene: &mut Scene, part: Part, build: impl FnOnce(&mut Scene)) {
    let start = scene.positions.len();
    build(scene);
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for position in &scene.positions[start..] {
        for axis in 0..3 {
            min[axis] = min[axis].min(position[axis]);
            max[axis] = max[axis].max(position[axis]);
        }
    }
    scene
        .parts
        .push((part, [min[0], min[1], min[2], max[0], max[1], max[2]]));
}

fn push(scene: &mut Scene, mesh: &Mesh, transform: Mat4, color: [f32; 3]) {
    let base = scene.positions.len() as u32;
    let group = scene.group;
    for p in &mesh.positions {
        let v = transform.transform_point3(Vec3::from_array(*p));
        scene.positions.push(v.to_array());
        scene.colors.push(color);
        scene.groups.push(group);
    }
    for i in &mesh.indices {
        scene.indices.push(base + *i);
    }
}

/// Appends a back-side shell: only its far hemisphere is visible, so the
/// slightly larger rim reads as an outline around the shell in front of it.
fn push_back(scene: &mut Scene, mesh: &Mesh, transform: Mat4, color: [f32; 3]) {
    let base = scene.positions.len() as u32;
    let group = scene.group;
    for p in &mesh.positions {
        let v = transform.transform_point3(Vec3::from_array(*p));
        scene.positions.push(v.to_array());
        scene.colors.push(color);
        scene.groups.push(group);
    }
    for i in &mesh.indices {
        scene.back_indices.push(base + *i);
    }
}

fn build_keyboard(scene: &mut Scene) {
    scene.group = GROUP_STATIC;
    let layout = crate::layout::active();
    let (units, rows) = layout.size();
    let base_center_x = layout.base_center_x() * crate::layout::desk_direction();
    let base_z = layout.base_z();

    let base = geometry::rounded_slab(units * KB_UNIT + 0.2, rows * KB_UNIT + 0.2, 0.11, 0.1, 6);
    push(
        scene,
        &base,
        Mat4::from_translation(Vec3::new(base_center_x as f32, 0.0, base_z as f32)),
        BOARD,
    );
    // Keycaps animate per frame; see `keys::build`.
}

/// One keycap: its code, where it sits and the colour it returns to.
#[derive(Clone, Debug)]
pub struct KeyDef {
    pub code: &'static str,
    pub wx: f64,
    pub wz: f64,
    pub width: f64,
    /// Height in keyboard rows (1 = a normal key, 2 = Enter/num-pad +).
    pub span: f64,
    pub base: [f32; 3],
}

/// Keys of the active layout.
pub fn keys() -> &'static [KeyDef] {
    crate::layout::active().keys()
}

/// Number of keys in the 65% layout.
pub fn key_count() -> usize {
    keys().len()
}

/// World position of a key by index.
pub fn key_position(index: usize) -> Option<(f64, f64)> {
    let layout = crate::layout::active();
    layout
        .keys()
        .get(index)
        .map(|key| (layout.key_x(key.wx, crate::layout::left_mouse()), key.wz))
}

/// Index of a DOM key code in [`keys`], if the layout has it.
pub fn key_index(code: &str) -> Option<usize> {
    crate::layout::active().key_index(code)
}

fn build_body(scene: &mut Scene) {
    scene.group = GROUP_CAT;
    let cat = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08));

    // Body: one lofted surface, an ellipse per height, under the torso scale.
    let half_w = spline_table(HALF_W_POINTS, 120);
    let front_z = spline_table(FRONT_Z_POINTS, 120);
    let back_z = spline_table(BACK_Z_POINTS, 120);
    let coat = crate::coat::active();
    let body = geometry::parametric(56, 44, |u, v| {
        let y = v * BODY_H;
        let a = u * std::f64::consts::TAU;
        let close = (1.0 - (1.0 - (y / 0.12).min(1.0)).powi(2)).max(0.0).sqrt();
        let shoulder_band = math::smooth(0.55, 1.4, y) * (1.0 - math::smooth(1.6, 2.25, y));
        let neck_band = math::smooth(1.15, 1.95, y);
        let hump = 1.0 + 0.34 * math::smooth(1.72, 2.2, y);
        let f =
            (1.0 + (NECK_W - 1.0) * neck_band) * (1.0 + (SHOULDER_W - 1.0) * shoulder_band) * hump;
        let g = 1.0 + (f / hump - 1.0) * 0.3;
        let top = 1.0 - 0.8 * math::smooth(2.17, 2.46, y);
        let w = spline_lookup(&half_w, y);
        let depth = (spline_lookup(&front_z, y) - spline_lookup(&back_z, y)) / 2.0;
        let mid = (spline_lookup(&front_z, y) + spline_lookup(&back_z, y)) / 2.0;
        [
            a.cos() * w * f * close * top,
            y,
            mid + 0.1 * (1.0 - top) + a.sin() * depth * g * close * top,
        ]
    });
    push_body(
        scene,
        &body,
        cat * Mat4::from_scale(Vec3::new(BODY_W as f32, BODY_H_SCALE as f32, 1.0)),
        coat,
    );

    let ball = geometry::uv_sphere(40, 28);

    // Hind feet: a white oval inside a dark back-side rim.
    for side in [-1.0f32, 1.0] {
        let foot_at = cat
            * Mat4::from_translation(Vec3::new(side * (0.6 * BODY_W) as f32, 0.1, 0.25))
            * Mat4::from_scale(Vec3::splat(FOOT_SIZE as f32));
        let rim = foot_at
            * Mat4::from_translation(Vec3::new(0.0, -0.012, 0.022))
            * Mat4::from_scale(Vec3::new(0.216, 0.118, 0.325));
        push_back(scene, &ball, rim, line());
        let foot = foot_at * Mat4::from_scale(Vec3::new(0.2, 0.11, 0.31));
        push(scene, &ball, foot, patch());
    }
}

/// Head placement (cat offset, neck height, head scale) including the current
/// turn and nod. The face is generated against the same matrix.
pub fn head_matrix(turn: f32, nod: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08))
        * Mat4::from_translation(Vec3::new(0.0, 2.3, 0.1))
        * Mat4::from_rotation_x(nod)
        * Mat4::from_rotation_y(turn)
        * Mat4::from_scale(Vec3::new(
            (HEAD_SIZE * HEAD_W) as f32,
            (HEAD_SIZE * HEAD_H) as f32,
            HEAD_SIZE as f32,
        ))
}

/// World-space pivot the head rotates around (the neck top).
pub const HEAD_PIVOT: [f32; 3] = [0.0, 2.3, 0.18];

fn build_head(scene: &mut Scene) {
    scene.group = GROUP_HEAD;
    let ball = geometry::uv_sphere(40, 28);

    // Head: the ellipsoid under the head scale (size x width/height),
    // coloured from the coat pattern.
    let head_at = head_matrix(0.0, 0.0);
    let coat = crate::coat::active();
    let base = scene.positions.len() as u32;
    let group = scene.group;
    let verts = head_at
        * Mat4::from_scale(Vec3::new(
            HEAD_R[0] as f32,
            HEAD_R[1] as f32,
            HEAD_R[2] as f32,
        ));
    // UV sphere layout: 41 columns per row, 29 rows.
    let per_row = 41usize;
    for (index, p) in ball.positions.iter().enumerate() {
        let v = verts.transform_point3(Vec3::from_array(*p));
        let col = (index % per_row) as f64 / (per_row - 1) as f64;
        let row = (index / per_row) as f64 / 28.0;
        // At the poles the sphere's v collapses; face the pattern forward.
        let u = (0.25 + col).rem_euclid(1.0);
        let vv = 1.0 - row;
        scene.positions.push(v.to_array());
        scene.colors.push(crate::texture::head_colour(coat, u, vv));
        scene.groups.push(group);
    }
    for i in &ball.indices {
        scene.indices.push(base + *i);
    }

    push_raw(scene, &crate::face::whiskers(head_matrix(0.0, 0.0)));
}

/// Appends the body, colouring each vertex from the coat pattern.
fn push_body(scene: &mut Scene, mesh: &geometry::Mesh, transform: Mat4, coat: &crate::coat::Coat) {
    let base = scene.positions.len() as u32;
    let group = scene.group;
    // The loft's u is the angle: 0.25 faces the viewer, 0.75 is the back.
    let per_row = 45usize;
    for (index, p) in mesh.positions.iter().enumerate() {
        let v = transform.transform_point3(Vec3::from_array(*p));
        let angle = (index % per_row) as f64 / (per_row - 1) as f64;
        let vv = (index / per_row) as f64 / 44.0;
        let u = (0.25 + angle).rem_euclid(1.0);
        scene.positions.push(v.to_array());
        scene.colors.push(crate::texture::body_colour(coat, u, vv));
        scene.groups.push(group);
    }
    for i in &mesh.indices {
        scene.indices.push(base + *i);
    }
}

/// Appends a pre-built mesh whose vertices are already in world space.
fn push_raw(scene: &mut Scene, mesh: &crate::DynamicMesh) {
    let base = scene.positions.len() as u32;
    scene.positions.extend_from_slice(&mesh.positions);
    scene.colors.extend_from_slice(&mesh.colors);
    scene.groups.extend_from_slice(&mesh.groups);
    scene.indices.extend(mesh.indices.iter().map(|i| base + *i));
    scene
        .back_indices
        .extend(mesh.back_indices.iter().map(|i| base + *i));
}

/// Tail: a Catmull-Rom sausage that starts inside the hip and tapers to a
/// rounded tip, under the cat matrix.
const HALF_W_POINTS: &[(f64, f64)] = &[
    (0.0, 0.86),
    (0.07, 0.9),
    (0.3, 1.0),
    (0.62, 1.03),
    (0.95, 0.93),
    (1.3, 0.75),
    (1.6, 0.58),
    (1.85, 0.47),
    (2.02, 0.41),
    (2.5, 0.37),
];

const FRONT_Z_POINTS: &[(f64, f64)] = &[
    (0.0, 0.4),
    (0.07, 0.43),
    (0.3, 0.5),
    (0.6, 0.54),
    (0.95, 0.52),
    (1.3, 0.48),
    (1.6, 0.46),
    (1.9, 0.42),
    (2.02, 0.4),
    (2.5, 0.36),
];

const BACK_Z_POINTS: &[(f64, f64)] = &[
    (0.0, -1.14),
    (0.07, -1.19),
    (0.3, -1.32),
    (0.6, -1.38),
    (0.95, -1.24),
    (1.3, -1.0),
    (1.6, -0.76),
    (1.9, -0.56),
    (2.02, -0.5),
    (2.5, -0.44),
];

pub fn view_proj(width: u32, height: u32) -> Mat4 {
    let aspect = width as f32 / height as f32;
    let fov: f32 = if aspect < 1.0 { 38.0 } else { 31.0 };
    glam::camera::rh::proj::directx::perspective(fov.to_radians(), aspect, 0.1, 100.0)
        * glam::camera::rh::view::look_at_mat4(
            Vec3::new(0.0, 5.0, 10.2),
            Vec3::new(0.0, 1.35, 0.45),
            Vec3::Y,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_regions_cover_five_parts_in_order() {
        let scene = Scene::build();
        let regions = scene.hit_regions(view_proj(660, 480));
        assert_eq!(regions.len(), 5, "head, body, tail, keyboard, mouse");
        assert_eq!(
            scene
                .parts
                .iter()
                .map(|(part, _)| *part)
                .collect::<Vec<_>>(),
            vec![
                Part::Head,
                Part::Body,
                Part::Tail,
                Part::Keyboard,
                Part::Mouse
            ]
        );
        for rect in &regions {
            assert!(rect[2] > 0.0 && rect[3] > 0.0, "degenerate {rect:?}");
            assert!(rect[0] >= 0.0 && rect[1] >= 0.0, "negative origin {rect:?}");
            assert!(rect[0] + rect[2] <= 1.0 + 1e-5, "overflow x {rect:?}");
            assert!(rect[1] + rect[3] <= 1.0 + 1e-5, "overflow y {rect:?}");
        }
    }

    #[test]
    fn keyboard_sits_below_the_head() {
        let scene = Scene::build();
        let regions = scene.hit_regions(view_proj(660, 480));
        let head = regions[0];
        let keyboard = regions[3];
        assert!(
            keyboard[1] > head[1] + head[3] * 0.5,
            "keyboard {keyboard:?} should sit below the head {head:?}"
        );
    }
}
