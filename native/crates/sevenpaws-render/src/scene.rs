//! Static scene for the Phase 0 spike: the 65% keyboard, the mouse, and the
//! cat's body, head, ears, hind feet, forelimbs and tail, all built
//! procedurally with the same dimensions as the reference scene. Eyes, muzzle,
//! whiskers and coat textures come in later phases.

use glam::{Mat4, Vec3};

use crate::geometry::{self, Mesh};
use crate::math::{self, spline_lookup, spline_table};

const KB_UNIT: f64 = 0.18;
const KB_Z0: f64 = 0.92;
const DESK_DX: f64 = 0.2825;
const TOTAL_UNITS: f64 = 15.0;
const TOTAL_ROWS: f64 = 5.0;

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
const EAR_SIZE: f64 = 1.05;
const EAR_SPREAD: f64 = 0.95;
const EAR_T: f64 = 0.5;
const FOOT_SIZE: f64 = 0.89;
const LEG_R: f64 = 0.1552;
const TAIL_K: f64 = 0.73;

// --- palette (tuxedo: the default coat) ---
const FUR: [f32; 3] = hex(0x151515);
const PATCH: [f32; 3] = hex(0xf8f6ef);
const LINE: [f32; 3] = hex(0x8b8f86);
const KEY_PLAIN: [f32; 3] = hex(0xfbfbf3);
const KEY_MOD: [f32; 3] = hex(0xe3dfce);
const KEY_ACCENT: [f32; 3] = hex(0xf2b25c);
const BOARD: [f32; 3] = hex(0x22231f);
const INK: [f32; 3] = hex(0x1c1d1a);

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

/// Vertex groups the shader animates: static parts never move; each forelimb
/// lifts on its own; the cat group leans toward the cursor.
pub const GROUP_STATIC: u32 = 0;
pub const GROUP_LEFT: u32 = 1;
pub const GROUP_RIGHT: u32 = 2;
pub const GROUP_CAT: u32 = 3;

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
        with_part(&mut scene, Part::Body, |scene| {
            build_body(scene);
            build_forelimbs(scene);
        });
        with_part(&mut scene, Part::Head, build_head);
        with_part(&mut scene, Part::Tail, build_tail);
        with_part(&mut scene, Part::Keyboard, build_keyboard);
        with_part(&mut scene, Part::Mouse, build_mouse);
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
    let base_center_x = DESK_DX + (7.5 - TOTAL_UNITS / 2.0) * KB_UNIT;
    let base_z = KB_Z0 + TOTAL_ROWS / 2.0 * KB_UNIT;

    let base = geometry::rounded_slab(
        TOTAL_UNITS * KB_UNIT + 0.2,
        TOTAL_ROWS * KB_UNIT + 0.2,
        0.11,
        0.1,
        6,
    );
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
    pub base: [f32; 3],
}

/// The 65% layout in draw order; `keys::build` renders it from this table.
pub fn keys() -> &'static [KeyDef] {
    static KEYS: std::sync::OnceLock<Vec<KeyDef>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        let mut keys = Vec::with_capacity(60);
        for (row_index, row) in ROWS_65.iter().enumerate() {
            let mut u_start = 0.0;
            for (code, width) in *row {
                let wx = DESK_DX + (7.5 - (u_start + width / 2.0)) * KB_UNIT;
                let wz = KB_Z0 + (TOTAL_ROWS - (row_index as f64 + 0.5)) * KB_UNIT;
                keys.push(KeyDef {
                    code,
                    wx,
                    wz,
                    width: *width,
                    base: key_color(code, *width),
                });
                u_start += width;
            }
        }
        keys
    })
}

/// Number of keys in the 65% layout.
pub fn key_count() -> usize {
    keys().len()
}

/// Index of a DOM key code in [`keys`], if the layout has it.
pub fn key_index(code: &str) -> Option<usize> {
    keys().iter().position(|key| key.code == code)
}

fn key_color(code: &str, width: f64) -> [f32; 3] {
    if code == "Enter" || code == "Backquote" {
        KEY_ACCENT
    } else if (width > 1.0 && code != "Space")
        || code.starts_with("Alt")
        || code.starts_with("Meta")
        || code.starts_with("Control")
    {
        KEY_MOD
    } else {
        KEY_PLAIN
    }
}

fn build_mouse(scene: &mut Scene) {
    scene.group = GROUP_STATIC;
    let base_center_x = DESK_DX + (7.5 - TOTAL_UNITS / 2.0) * KB_UNIT;
    let mouse_x = base_center_x - TOTAL_UNITS / 2.0 * KB_UNIT - 0.445;
    let mouse_at = Mat4::from_translation(Vec3::new(mouse_x as f32, 0.0, 1.08));

    let ball = geometry::uv_sphere(24, 16);
    let body = mouse_at
        * Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0))
        * Mat4::from_scale(Vec3::new(0.21, 0.126, 0.36));
    push(scene, &ball, body, KEY_PLAIN);
    let rim = mouse_at
        * Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0))
        * Mat4::from_scale(Vec3::new(0.231, 0.141, 0.381));
    push_back(scene, &ball, rim, INK);

    let button = geometry::box_mesh(0.018, 0.02, 0.16);
    push(
        scene,
        &button,
        mouse_at * Mat4::from_translation(Vec3::new(0.0, 0.215, 0.24)),
        INK,
    );
    let wheel = geometry::box_mesh(0.04, 0.03, 0.09);
    push(
        scene,
        &wheel,
        mouse_at * Mat4::from_translation(Vec3::new(0.0, 0.222, 0.16)),
        KEY_ACCENT,
    );
}

fn build_body(scene: &mut Scene) {
    scene.group = GROUP_CAT;
    let cat = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08));

    // Body: one lofted surface, an ellipse per height, under the torso scale.
    let half_w = spline_table(HALF_W_POINTS, 120);
    let front_z = spline_table(FRONT_Z_POINTS, 120);
    let back_z = spline_table(BACK_Z_POINTS, 120);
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
    push(
        scene,
        &body,
        cat * Mat4::from_scale(Vec3::new(BODY_W as f32, BODY_H_SCALE as f32, 1.0)),
        FUR,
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
        push_back(scene, &ball, rim, LINE);
        let foot = foot_at * Mat4::from_scale(Vec3::new(0.2, 0.11, 0.31));
        push(scene, &ball, foot, PATCH);
    }
}

/// Head placement (cat offset, neck height and head scale). The face is
/// generated against the same matrix.
pub fn head_matrix() -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08))
        * Mat4::from_translation(Vec3::new(0.0, 2.3, 0.1))
        * Mat4::from_scale(Vec3::new(
            (HEAD_SIZE * HEAD_W) as f32,
            (HEAD_SIZE * HEAD_H) as f32,
            HEAD_SIZE as f32,
        ))
}

fn build_head(scene: &mut Scene) {
    scene.group = GROUP_CAT;
    let ball = geometry::uv_sphere(40, 28);

    // Head: the ellipsoid under the head scale (size x width/height).
    let head_at = head_matrix();
    push(
        scene,
        &ball,
        head_at
            * Mat4::from_scale(Vec3::new(
                HEAD_R[0] as f32,
                HEAD_R[1] as f32,
                HEAD_R[2] as f32,
            )),
        FUR,
    );

    // Ears: lathed cones seated inside the head, tilted outwards.
    let ear_spline = spline_table(EAR_POINTS, 120);
    let ear_points: Vec<(f64, f64)> = (0..29)
        .map(|i| {
            let y = i as f64 / 28.0 * 0.588;
            (spline_lookup(&ear_spline, y).max(0.0), y)
        })
        .collect();
    let ear = geometry::lathe(&ear_points, 32);
    for side in [-1.0f32, 1.0] {
        let ear_at = head_at
            * Mat4::from_translation(Vec3::new(side * (0.46 * EAR_SPREAD) as f32, 0.3, -0.04))
            * Mat4::from_rotation_z(-side * 0.24)
            * Mat4::from_scale(Vec3::new(
                EAR_SIZE as f32,
                EAR_SIZE as f32,
                (EAR_SIZE * EAR_T) as f32,
            ));
        push(scene, &ear, ear_at, FUR);
    }

    push_raw(scene, &crate::face::whiskers(head_at));
}

/// Appends a pre-built mesh whose vertices are already in world space.
fn push_raw(scene: &mut Scene, mesh: &crate::face::FaceMesh) {
    let base = scene.positions.len() as u32;
    let group = scene.group;
    for (position, color) in mesh.positions.iter().zip(&mesh.colors) {
        scene.positions.push(*position);
        scene.colors.push(*color);
        scene.groups.push(group);
    }
    for index in &mesh.indices {
        scene.indices.push(base + *index);
    }
}

/// Forelimbs at the rest pose: a tapered tube from the shoulder to the paw,
/// a fur ball closing the shoulder, and the white paw in a dark rim. These are
/// scene-level (not under the cat matrix), as in the reference.
fn build_forelimbs(scene: &mut Scene) {
    let segments = 48;
    let sides = 14;
    let cap = 5;
    let ref_axis = [1.0, 0.0, 0.0];
    let ball = geometry::uv_sphere(40, 28);

    for side in [-1.0f32, 1.0] {
        scene.group = if side < 0.0 { GROUP_LEFT } else { GROUP_RIGHT };
        let s = side as f64;
        let shoulder = [s * 0.25, 1.5 * BODY_H_SCALE, 0.19];
        let rest = [s * 0.23, 0.11, 0.76];
        let tip = [
            rest[0],
            rest[1] + 0.05 * FOOT_SIZE,
            rest[2] - 0.1 * FOOT_SIZE,
        ];

        let dx = tip[0] - shoulder[0];
        let dz = tip[2] - shoulder[2];
        let drop = shoulder[1] - tip[1];
        let slack = math::clamp(1.0 - drop / 1.25, 0.0, 1.0);
        let far = dx.hypot(dz);
        let mut v1 = [
            shoulder[0] + dx * 0.5 + s * (0.1 * slack + 0.04 * far),
            tip[1] + drop * (0.5 - 0.35 * slack) + 0.16 * far,
            shoulder[2] + dz * 0.5 + 0.08 + 0.45 * slack + 0.1 * far,
        ];
        v1[2] = v1[2].max(tip[2] + 0.32);

        let leg_radius = |t: f64| LEG_R * mix(1.6, 0.8, math::smooth(0.0, 0.8, t));
        let rim_radius = |t: f64| leg_radius(t) + 0.03 * math::smooth(0.3, 0.6, t);
        let path = |t: f64| geometry::quadratic_bezier_point(shoulder, v1, tip, t);

        let core = geometry::tube(
            &geometry::sample_curve(path, leg_radius, segments),
            ref_axis,
            sides,
            cap,
        );
        push(scene, &core, Mat4::IDENTITY, FUR);
        let rim = geometry::tube(
            &geometry::sample_curve(path, rim_radius, segments),
            ref_axis,
            sides,
            cap,
        );
        push_back(scene, &rim, Mat4::IDENTITY, LINE);

        let root = Mat4::from_translation(Vec3::new(
            shoulder[0] as f32,
            shoulder[1] as f32,
            shoulder[2] as f32,
        )) * Mat4::from_scale(Vec3::splat((leg_radius(0.0) * 1.02) as f32));
        push(scene, &ball, root, FUR);

        let paw = Mat4::from_translation(Vec3::new(rest[0] as f32, rest[1] as f32, rest[2] as f32))
            * Mat4::from_scale(Vec3::splat(FOOT_SIZE as f32));
        let paw_rim = paw
            * Mat4::from_translation(Vec3::new(0.0, -0.012, 0.022))
            * Mat4::from_scale(Vec3::new(0.216, 0.118, 0.325));
        push_back(scene, &ball, paw_rim, LINE);
        push(
            scene,
            &ball,
            paw * Mat4::from_scale(Vec3::new(0.2, 0.11, 0.31)),
            PATCH,
        );
    }
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Tail: a Catmull-Rom sausage that starts inside the hip and tapers to a
/// rounded tip, under the cat matrix.
fn build_tail(scene: &mut Scene) {
    scene.group = GROUP_CAT;
    const TAIL_POINTS: &[[f64; 3]] = &[
        [0.3, 0.36, -0.75],
        [0.82, 0.2, -0.64],
        [1.16, 0.3, -0.5],
        [1.3, 0.58, -0.42],
        [1.46, 0.8, -0.37],
        [1.66, 0.87, -0.35],
    ];
    let path = |t: f64| geometry::catmull_rom_point(TAIL_POINTS, t, 0.5);
    let radius = |t: f64| 0.16 * TAIL_K * (1.0 + 0.7 * (1.0 - math::smooth(0.0, 0.16, t)).powi(2));
    let samples = geometry::sample_curve(path, radius, 48);
    let mesh = geometry::tube(&samples, [0.0, 0.0, 1.0], 14, 5);
    push(
        scene,
        &mesh,
        Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08)),
        FUR,
    );
}

// --- 65% layout rows: (code, width in units) ---
const ROWS_65: &[&[(&str, f64)]] = &[
    &[
        ("Backquote", 1.0),
        ("Digit1", 1.0),
        ("Digit2", 1.0),
        ("Digit3", 1.0),
        ("Digit4", 1.0),
        ("Digit5", 1.0),
        ("Digit6", 1.0),
        ("Digit7", 1.0),
        ("Digit8", 1.0),
        ("Digit9", 1.0),
        ("Digit0", 1.0),
        ("Minus", 1.0),
        ("Equal", 1.0),
        ("Backspace", 2.0),
    ],
    &[
        ("Tab", 1.5),
        ("KeyQ", 1.0),
        ("KeyW", 1.0),
        ("KeyE", 1.0),
        ("KeyR", 1.0),
        ("KeyT", 1.0),
        ("KeyY", 1.0),
        ("KeyU", 1.0),
        ("KeyI", 1.0),
        ("KeyO", 1.0),
        ("KeyP", 1.0),
        ("BracketLeft", 1.0),
        ("BracketRight", 1.0),
        ("Backslash", 1.5),
    ],
    &[
        ("CapsLock", 1.75),
        ("KeyA", 1.0),
        ("KeyS", 1.0),
        ("KeyD", 1.0),
        ("KeyF", 1.0),
        ("KeyG", 1.0),
        ("KeyH", 1.0),
        ("KeyJ", 1.0),
        ("KeyK", 1.0),
        ("KeyL", 1.0),
        ("Semicolon", 1.0),
        ("Quote", 1.0),
        ("Enter", 2.25),
    ],
    &[
        ("ShiftLeft", 2.25),
        ("KeyZ", 1.0),
        ("KeyX", 1.0),
        ("KeyC", 1.0),
        ("KeyV", 1.0),
        ("KeyB", 1.0),
        ("KeyN", 1.0),
        ("KeyM", 1.0),
        ("Comma", 1.0),
        ("Period", 1.0),
        ("Slash", 1.0),
        ("ShiftRight", 2.75),
    ],
    &[
        ("ControlLeft", 1.25),
        ("AltLeft", 1.25),
        ("MetaLeft", 1.25),
        ("Space", 7.5),
        ("MetaRight", 1.25),
        ("AltRight", 1.25),
        ("ControlRight", 1.25),
    ],
];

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

const EAR_POINTS: &[(f64, f64)] = &[
    (0.0, 0.3),
    (0.12, 0.285),
    (0.32, 0.22),
    (0.48, 0.13),
    (0.56, 0.062),
    (0.588, 0.0),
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
