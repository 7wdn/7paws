//! Two poses of the existing cat mesh; the keyboard and mouse remain shared.

use crate::{
    DynamicMesh,
    coat::Coat,
    ears, face, geometry, math,
    scene::{self, Part, Scene},
    scene_render::HandoffPose,
    texture::{CoatTexture, UNTEXTURED},
};
use glam::{Mat4, Vec3};

pub(crate) const NEW_BODY: u32 = 6;
pub(crate) const NEW_HEAD: u32 = 7;
pub(crate) const OLD_BODY: u32 = 8;
pub(crate) const OLD_HEAD: u32 = 9;
const BODY_VERTICES: usize = (scene::BODY_SLICES + 1) * (scene::BODY_STACKS + 1);

pub(crate) struct Snapshot {
    pub coat: Coat,
    pub maps: CoatTexture,
    scene: Scene,
}

impl Snapshot {
    pub fn capture() -> Self {
        let coat = crate::coat::active();
        Self {
            coat,
            maps: CoatTexture::new(&coat),
            scene: Scene::build(&coat),
        }
    }
}

pub(crate) fn desk() -> Scene {
    let mut scene = Scene::build(&crate::coat::active());
    let groups = &scene.groups;
    scene.indices = scene
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| {
            tri.iter()
                .all(|&i| groups[i as usize] == scene::GROUP_STATIC)
        })
        .flatten()
        .copied()
        .collect();
    scene.back_indices = scene
        .back_indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| {
            tri.iter()
                .all(|&i| groups[i as usize] == scene::GROUP_STATIC)
        })
        .flatten()
        .copied()
        .collect();
    scene
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn smooth(a: f64, b: f64, t: f64) -> f64 {
    math::smooth(a, b, t)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Actor {
    pub amount: f64,
    pub timid: f64,
    pub seconds: f64,
    pub walk: f64,
    pub facing: f64,
    pub root: Mat4,
    pub visible: bool,
}

pub(crate) fn actors(pose: HandoffPose) -> [Actor; 2] {
    let s = pose.seconds as f64;
    let enter = smooth(0.0, 0.95, s);
    let arrive = smooth(0.18, 1.05, s);
    let square = smooth(0.0, 0.45, s);
    let retreat = smooth(2.55, 3.75, s);
    let settle = smooth(3.65, 4.4, s);
    let timid = smooth(2.3, 2.65, s);
    let argue = smooth(0.85, 1.1, s) * (1.0 - smooth(2.2, 2.4, s));
    let challenge =
        |start: f64| (((s - start) / 0.34).clamp(0.0, 1.0) * std::f64::consts::PI).sin();
    let lunge = (challenge(1.1) + challenge(1.75)) * 0.1;
    let root = |x: f64, y: f64, yaw: f64, scale: f64| {
        Mat4::from_translation(Vec3::new(x as f32, y as f32, 0.0))
            * Mat4::from_rotation_y(yaw as f32)
            * Mat4::from_scale(Vec3::splat(scale as f32))
    };
    [
        Actor {
            amount: square,
            timid,
            seconds: pose.elapsed as f64,
            walk: if s > 0.45 && s < 0.95 {
                0.6 * (1.0 - smooth(0.8, 0.95, s))
            } else if retreat > 0.0 && retreat < 1.0 {
                0.8
            } else {
                0.0
            },
            facing: 1.0,
            root: root(
                mix(0.0, -1.6, enter) - retreat * 3.6 + lunge * 0.55 * argue,
                (s * 22.0).sin() * 0.012 * timid,
                mix(0.0, 1.48, square) + timid * 0.04,
                mix(1.0, 0.8, enter),
            ),
            visible: retreat < 0.99,
        },
        Actor {
            amount: 1.0 - settle,
            timid: 0.0,
            seconds: pose.elapsed as f64 + 0.3,
            walk: if s < 1.05 {
                0.8 * (1.0 - smooth(0.85, 1.05, s))
            } else if settle > 0.0 && settle < 1.0 {
                0.45
            } else {
                0.0
            },
            facing: -1.0,
            root: root(
                mix(6.0, 1.6, arrive) * (1.0 - settle) - lunge * argue,
                0.0,
                -1.48 * (1.0 - settle),
                mix(0.8, 1.0, settle),
            ),
            visible: true,
        },
    ]
}

fn head_transform(actor: Actor) -> Mat4 {
    let threat = actor.amount * (1.0 - actor.timid);
    let roll = -actor.facing * (0.35 * threat + 0.1 * actor.timid * actor.amount)
        + (actor.seconds * 26.0).sin() * 0.008 * threat;
    let yaw = -actor.facing * actor.amount * 0.88 + (actor.seconds * 11.0).sin() * 0.025 * threat;
    let pitch = 0.03 * actor.amount + actor.timid * 0.13;
    let head = scene::head_matrix(0.0, 0.0);
    actor.root
        * Mat4::from_translation(Vec3::new(
            ((actor.seconds * 48.0).sin() * 0.012 * actor.timid) as f32,
            mix(2.3, 1.5 - actor.timid * 0.22, actor.amount) as f32,
            mix(0.18, 1.23 - actor.timid * 0.08, actor.amount) as f32,
        ))
        * Mat4::from_rotation_x(pitch as f32)
        * Mat4::from_rotation_y(yaw as f32)
        * Mat4::from_rotation_z(roll as f32)
        * Mat4::from_translation(-Vec3::from_array(scene::HEAD_PIVOT))
        * head
}

fn arch_point(index: usize, rest: [f32; 3], actor: Actor) -> [f32; 3] {
    let t = (index % (scene::BODY_STACKS + 1)) as f64 / scene::BODY_STACKS as f64;
    let angle = (index / (scene::BODY_STACKS + 1)) as f64 / scene::BODY_SLICES as f64
        * std::f64::consts::TAU;
    let end = ((0.16 - t) / 0.16).max((t - 0.84) / 0.16).max(0.0);
    let cap = (1.0 - end * end).max(0.0).sqrt();
    let bow = (std::f64::consts::PI * t).sin();
    let x = angle.cos() * 0.65 * cap;
    let y = 1.0 + 0.9 * bow - angle.sin() * (0.68 + 0.14 * bow) * cap;
    let cower_y = 0.92 + 0.22 * bow - angle.sin() * 0.55 * cap;
    let target = [
        mix(x, x * 0.96, actor.timid) * 0.86,
        mix(y, cower_y, actor.timid) * 0.98,
        mix(-1.3, 1.0, t) + 0.08,
    ];
    std::array::from_fn(|axis| mix(rest[axis] as f64, target[axis], actor.amount) as f32)
}

pub(crate) fn build(old: &Snapshot, new: &Snapshot, pose: HandoffPose) -> Scene {
    let mut output = Scene::default();
    let [old_pose, new_pose] = actors(pose);
    if old_pose.visible {
        append_actor(&mut output, old, old_pose, true);
    }
    append_actor(&mut output, new, new_pose, false);
    // First five regions keep their normal meanings. The outgoing actor adds one.
    let new_head = bounds(&output, |g| g == NEW_HEAD);
    let new_body = bounds(&output, |g| g == NEW_BODY);
    output.parts = vec![
        (Part::Head, new_head),
        (Part::Body, new_body),
        (Part::Tail, new_body),
    ];
    output.parts.extend(
        new.scene
            .parts
            .iter()
            .filter(|(part, _)| matches!(part, Part::Keyboard | Part::Mouse))
            .copied(),
    );
    if old_pose.visible {
        output.parts.push((
            Part::Body,
            bounds(&output, |g| g == OLD_HEAD || g == OLD_BODY),
        ));
    }
    output
}

fn bounds(scene: &Scene, include: impl Fn(u32) -> bool) -> [f32; 6] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for (p, _) in scene
        .positions
        .iter()
        .zip(&scene.groups)
        .filter(|(_, g)| include(**g))
    {
        for axis in 0..3 {
            bounds[axis] = bounds[axis].min(p[axis]);
            bounds[axis + 3] = bounds[axis + 3].max(p[axis]);
        }
    }
    bounds
}

fn append_actor(output: &mut Scene, cat: &Snapshot, actor: Actor, old: bool) {
    let head_group = if old { OLD_HEAD } else { NEW_HEAD };
    let body_group = if old { OLD_BODY } else { NEW_BODY };
    let head = head_transform(actor);
    let head_world = head * scene::head_matrix(0.0, 0.0).inverse();
    let mut remap = vec![u32::MAX; cat.scene.positions.len()];
    for (i, p) in cat.scene.positions.iter().enumerate() {
        let is_head = cat.scene.groups[i] == scene::GROUP_HEAD;
        if i >= BODY_VERTICES && !is_head {
            continue;
        }
        remap[i] = output.positions.len() as u32;
        let local = if i < BODY_VERTICES {
            arch_point(i, *p, actor)
        } else {
            *p
        };
        let transform = if is_head { head_world } else { actor.root };
        output.positions.push(
            transform
                .transform_point3(Vec3::from_array(local))
                .to_array(),
        );
        output.colors.push(cat.scene.colors[i]);
        output.coat_uvs.push(cat.scene.coat_uvs[i]);
        output
            .groups
            .push(if is_head { head_group } else { body_group });
    }
    let retain = |i: &u32| {
        (*i as usize) < BODY_VERTICES || cat.scene.groups[*i as usize] == scene::GROUP_HEAD
    };
    output.indices.extend(
        cat.scene
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| tri.iter().all(retain))
            .flatten()
            .map(|i| remap[*i as usize]),
    );
    output.back_indices.extend(
        cat.scene
            .back_indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| tri.iter().all(retain))
            .flatten()
            .map(|i| remap[*i as usize]),
    );
    let threat = actor.amount * (1.0 - actor.timid);
    let face = face::handoff_face(
        &cat.coat,
        head,
        threat,
        actor.timid,
        actor.facing,
        actor.seconds,
    );
    append_dynamic(output, &face, Mat4::IDENTITY, head_group);
    let ear = ears::build_for_coat(
        ears::EarPose {
            flick: 0.0,
            relax: (threat * 0.25 + actor.timid * 0.58) as f32,
        },
        &cat.coat,
        head,
        (-threat * 0.18 - actor.timid * 0.5) as f32,
    );
    append_dynamic(output, &ear, Mat4::IDENTITY, head_group);
    let mut limbs = DynamicMesh::default();
    for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
        let step = (actor.seconds * 19.0 + if i == 0 { 0.0 } else { std::f64::consts::PI }).sin();
        let lift = step.max(0.0) * actor.walk * 0.055;
        let near = side == -actor.facing;
        let offset = if near { 0.055 } else { -0.055 };
        let paw = [
            side * mix(0.23, 0.3 - actor.timid * 0.04, actor.amount),
            0.11 + lift,
            mix(0.76, 0.98 + offset, actor.amount) + step * actor.walk * 0.045,
        ];
        let shoulder = [
            side * 0.28,
            mix(1.5 * 0.98, 0.96 - actor.timid * 0.15, actor.amount),
            mix(0.19, 0.78 + offset, actor.amount),
        ];
        leg(&mut limbs, &cat.coat, shoulder, paw, actor.amount, true);
        let paw = [
            side * mix(0.6, 0.4, actor.amount) * 0.86,
            0.1 + lift,
            mix(0.25, -1.12, actor.amount) + step * actor.walk * 0.045,
        ];
        let hip = [
            side * 0.36 * 0.86,
            mix(0.35, 0.96 - actor.timid * 0.15, actor.amount),
            mix(0.1, -1.0, actor.amount),
        ];
        leg(
            &mut limbs,
            &cat.coat,
            hip,
            paw,
            actor.amount,
            actor.amount > 0.01,
        );
    }
    append_dynamic(output, &limbs, actor.root, body_group);
    let tail = tail(&cat.coat, actor);
    append_dynamic(output, &tail, actor.root, body_group);
}

pub(crate) fn append_dynamic(scene: &mut Scene, mesh: &DynamicMesh, transform: Mat4, group: u32) {
    let base = scene.positions.len() as u32;
    scene.positions.extend(
        mesh.positions
            .iter()
            .map(|p| transform.transform_point3(Vec3::from_array(*p)).to_array()),
    );
    scene.colors.extend_from_slice(&mesh.colors);
    scene.groups.resize(scene.positions.len(), group);
    scene.coat_uvs.resize(scene.positions.len(), UNTEXTURED);
    scene.indices.extend(mesh.indices.iter().map(|i| base + *i));
    scene
        .back_indices
        .extend(mesh.back_indices.iter().map(|i| base + *i));
}

fn leg(
    mesh: &mut DynamicMesh,
    coat: &Coat,
    shoulder: [f64; 3],
    paw: [f64; 3],
    amount: f64,
    draw_leg: bool,
) {
    static BALL: std::sync::OnceLock<geometry::Mesh> = std::sync::OnceLock::new();
    let ball = BALL.get_or_init(|| geometry::uv_sphere(24, 16));
    if draw_leg {
        let tip = [paw[0], paw[1] + 0.05 * 0.89, paw[2] - 0.1 * 0.89];
        let path = |t| std::array::from_fn(|axis| mix(shoulder[axis], tip[axis], t));
        let radius = |t| 0.108 * mix(1.6, 0.8, smooth(0.0, 0.8, t)) * mix(1.0, 0.9, amount);
        let core = geometry::tube(
            &geometry::sample_curve(path, radius, 24),
            [1.0, 0.0, 0.0],
            14,
            5,
        );
        let start = mesh.colors.len();
        mesh.push(&core, Mat4::IDENTITY, coat.fur, scene::GROUP_STATIC);
        for (ring, colors) in mesh.colors[start..].chunks_mut(14).enumerate() {
            let f = smooth(0.38, 0.62, ring.min(24) as f64 / 24.0) as f32;
            colors.fill(
                Vec3::from_array(coat.fur)
                    .lerp(Vec3::from_array(coat.leg_tip), f)
                    .to_array(),
            );
        }
        let rim = geometry::tube(
            &geometry::sample_curve(path, |t| radius(t) + 0.03 * smooth(0.3, 0.6, t), 24),
            [1.0, 0.0, 0.0],
            14,
            5,
        );
        mesh.push_back(&rim, Mat4::IDENTITY, coat.line, scene::GROUP_STATIC);
        mesh.push(
            ball,
            Mat4::from_translation(Vec3::from_array(shoulder.map(|x| x as f32)))
                * Mat4::from_scale(Vec3::splat((radius(0.0) * 1.02) as f32)),
            coat.fur,
            scene::GROUP_STATIC,
        );
    }
    let at = Mat4::from_translation(Vec3::from_array(paw.map(|x| x as f32)))
        * Mat4::from_scale(Vec3::splat(0.89));
    mesh.push_back(
        ball,
        at * Mat4::from_translation(Vec3::new(0.0, -0.012, 0.022))
            * Mat4::from_scale(Vec3::new(0.216, 0.118, 0.325)),
        coat.line,
        scene::GROUP_STATIC,
    );
    mesh.push(
        ball,
        at * Mat4::from_scale(Vec3::new(0.2, 0.11, 0.31)),
        coat.paw,
        scene::GROUP_STATIC,
    );
}

fn tail(coat: &Coat, actor: Actor) -> DynamicMesh {
    const HIGH: [[f64; 3]; 6] = [
        [0.1, 1.3, -1.16],
        [0.12, 1.65, -1.48],
        [0.14, 2.12, -1.55],
        [0.18, 2.65, -1.57],
        [0.25, 3.04, -1.43],
        [0.28, 3.11, -1.22],
    ];
    const LOW: [[f64; 3]; 6] = [
        [0.1, 1.06, -1.16],
        [0.22, 0.8, -1.42],
        [0.28, 0.5, -1.55],
        [0.24, 0.23, -1.4],
        [0.16, 0.12, -1.15],
        [0.1, 0.12, -0.94],
    ];
    let mut points = crate::tail::UP;
    for (i, point) in points.iter_mut().enumerate() {
        for axis in 0..3 {
            point[axis] = mix(
                point[axis],
                mix(HIGH[i][axis], LOW[i][axis], actor.timid),
                actor.amount,
            );
        }
        point[0] += (actor.seconds * 17.0 + i as f64).sin()
            * i as f64
            * 0.012
            * actor.amount
            * (1.0 - actor.timid);
    }
    let path = |t| geometry::catmull_rom_point(&points, t, 0.5);
    let radius = |t| {
        0.16 * 0.73
            * mix(1.0, 0.82, actor.amount)
            * (1.0 + actor.amount * (1.0 - actor.timid) * 0.3)
            * (1.0 + 0.7 * (1.0 - smooth(0.0, 0.16, t)).powi(2))
    };
    let tail = geometry::tube(
        &geometry::sample_curve(path, radius, 48),
        [0.0, 0.0, 1.0],
        14,
        5,
    );
    let mut mesh = DynamicMesh::default();
    mesh.push(
        &tail,
        Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08)),
        coat.tail,
        scene::GROUP_STATIC,
    );
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stance_has_a_clear_back_arch_and_short_straight_legs() {
        let actor = actors(HandoffPose {
            seconds: 2.2,
            elapsed: 5.0,
        })[1];
        let mid = arch_point(scene::BODY_STACKS / 2, [0.0; 3], actor);
        let hip = arch_point(0, [0.0; 3], actor);
        assert!(mid[1] > hip[1] + 0.65);
        let mut mesh = DynamicMesh::default();
        let shoulder = [0.28, 0.96, 0.835];
        let paw = [0.3, 0.11, 1.035];
        leg(&mut mesh, &crate::coat::COATS[0], shoulder, paw, 1.0, true);
        let center = |ring: usize| {
            mesh.positions[ring * 14..(ring + 1) * 14]
                .iter()
                .map(|p| Vec3::from_array(*p))
                .sum::<Vec3>()
                / 14.0
        };
        let a = center(0);
        let b = center(24);
        assert!((b - a).length() < 0.85);
        for ring in 1..24 {
            assert!(center(ring).distance(a.lerp(b, ring as f32 / 24.0)) < 0.00001);
        }
    }
    #[test]
    fn spacing_exit_and_normal_scale_match_the_handoff() {
        let [old, new] = actors(HandoffPose {
            seconds: 2.2,
            elapsed: 8.0,
        });
        assert!((old.root.w_axis.x + 1.6).abs() < 0.001);
        assert!((new.root.w_axis.x - 1.6).abs() < 0.001);
        assert!(
            !actors(HandoffPose {
                seconds: 4.0,
                elapsed: 13.0
            })[0]
                .visible
        );
        let new = actors(HandoffPose {
            seconds: 4.4,
            elapsed: 14.0,
        })[1];
        assert_eq!(new.amount, 0.0);
        assert!(new.root.abs_diff_eq(Mat4::IDENTITY, 0.00001));
    }
    #[test]
    fn two_actors_keep_uvs_valid_indices_and_projected_regions() {
        let snapshot = |coat: Coat| Snapshot {
            scene: Scene::build(&coat),
            maps: CoatTexture::new(&coat),
            coat,
        };
        let old = snapshot(crate::coat::COATS[1]);
        let new = snapshot(crate::coat::COATS[5]);
        for (s, regions) in [(0.2, 6), (2.2, 6), (3.9, 5), (4.4, 5)] {
            let mesh = build(
                &old,
                &new,
                HandoffPose {
                    seconds: s,
                    elapsed: s + 5.0,
                },
            );
            assert_eq!(mesh.positions.len(), mesh.coat_uvs.len());
            assert_eq!(mesh.positions.len(), mesh.groups.len());
            assert!(
                mesh.indices
                    .iter()
                    .chain(&mesh.back_indices)
                    .all(|i| (*i as usize) < mesh.positions.len())
            );
            assert!(mesh.positions.iter().flatten().all(|v| v.is_finite()));
            let projected = mesh.hit_regions(scene::view_proj(660, 480));
            assert_eq!(projected.len(), regions);
            assert!(
                projected
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0)
            );
        }
        let a = build(
            &old,
            &new,
            HandoffPose {
                seconds: 2.2,
                elapsed: 3.0,
            },
        );
        let b = build(
            &old,
            &new,
            HandoffPose {
                seconds: 2.2,
                elapsed: 8.0,
            },
        );
        assert!(
            a.positions
                .iter()
                .zip(&b.positions)
                .zip(&a.groups)
                .any(|((a, b), g)| *g == NEW_HEAD
                    && Vec3::from_array(*a).distance(Vec3::from_array(*b)) > 0.001)
        );
        let (size, layers) = crate::texture::handoff_layers(&new.maps, &old.maps);
        assert_eq!(size, 256);
        assert_eq!(layers.len(), 4);
        for layer in &layers {
            assert_eq!(layer.len(), 9);
            for (level, mip) in layer.iter().enumerate() {
                assert_eq!(mip.len(), ((size >> level).pow(2) * 4) as usize);
            }
        }
        assert_eq!(layers[2], old.maps.layers[0]);
        assert_eq!(layers[3], old.maps.layers[1]);
    }
}
