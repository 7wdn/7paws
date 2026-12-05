use std::sync::Arc;

use glam::{Mat4, Vec3};
use sevenpaws_platform::head_pick::{HeadGeometry, HeadHitTest};

use crate::scene::{self, GROUP_HEAD, HEAD_PIVOT};
use crate::scene_render::Anim;

pub(crate) fn geometry(
    positions: &[[f32; 3]],
    groups: &[u32],
    front: &[u32],
    back: &[u32],
) -> Arc<HeadGeometry> {
    let mut remap = vec![u32::MAX; positions.len()];
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for triangle in front
        .as_chunks::<3>()
        .0
        .iter()
        .chain(back.as_chunks::<3>().0.iter())
    {
        if triangle
            .iter()
            .all(|&index| groups[index as usize] == GROUP_HEAD)
        {
            for &index in triangle {
                let mapped = &mut remap[index as usize];
                if *mapped == u32::MAX {
                    *mapped = vertices.len() as u32;
                    vertices.push(positions[index as usize]);
                }
                indices.push(*mapped);
            }
        }
    }
    Arc::new(HeadGeometry::new(vertices, indices))
}

fn head_transform(anim: Anim) -> Mat4 {
    let pivot = Vec3::from_array(HEAD_PIVOT);
    let squash = 1.0 - anim.fwd * anim.fwd * 0.35;
    let center = Vec3::new(
        pivot.x + anim.shear_x * pivot.y,
        pivot.y * squash * anim.squat + anim.head_drop,
        pivot.z + anim.fwd * pivot.y,
    );
    // The shader rotates Z, Y, X before squashing around the resting pivot.
    Mat4::from_translation(center)
        * Mat4::from_scale(Vec3::new(1.0, squash, 1.0))
        * Mat4::from_rotation_x(anim.nod)
        * Mat4::from_rotation_y(anim.turn)
        * Mat4::from_rotation_z(anim.tilt)
        * Mat4::from_translation(-pivot)
}

pub(crate) fn hit_test(
    width: u32,
    height: u32,
    anim: Anim,
    meshes: [Arc<HeadGeometry>; 2],
) -> HeadHitTest {
    let project = scene::view_proj(width, height) * head_transform(anim);
    let (mut x0, mut y0, mut x1, mut y1) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for bounds in meshes.iter().filter_map(|mesh| mesh.bounds) {
        for x in [bounds[0], bounds[3]] {
            for y in [bounds[1], bounds[4]] {
                for z in [bounds[2], bounds[5]] {
                    let point = project * Vec3::new(x, y, z).extend(1.0);
                    let px = (point.x / point.w + 1.0) * 0.5;
                    let py = (1.0 - point.y / point.w) * 0.5;
                    x0 = x0.min(px);
                    y0 = y0.min(py);
                    x1 = x1.max(px);
                    y1 = y1.max(py);
                }
            }
        }
    }
    let x0 = (x0 - 0.012).clamp(0.0, 1.0);
    let y0 = (y0 - 0.012).clamp(0.0, 1.0);
    let x1 = (x1 + 0.012).clamp(0.0, 1.0);
    let y1 = (y1 + 0.012).clamp(0.0, 1.0);
    HeadHitTest {
        unproject: project.inverse().to_cols_array_2d(),
        center_x: (crate::head_screen(width, height, anim).0 + 1.0) * 0.5,
        bounds: [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)],
        meshes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meshes() -> [Arc<HeadGeometry>; 2] {
        let scene = scene::Scene::build(&crate::coat::active());
        let mut dynamic = crate::face::build(
            &crate::face::FacePose::default(),
            crate::face::head_matrix(),
        );
        dynamic.extend(&crate::ears::build(crate::ears::EarPose::default()));
        [
            geometry(
                &scene.positions,
                &scene.groups,
                &scene.indices,
                &scene.back_indices,
            ),
            geometry(
                &dynamic.positions,
                &dynamic.groups,
                &dynamic.indices,
                &dynamic.back_indices,
            ),
        ]
    }

    fn screen(width: u32, height: u32, anim: Anim, point: [f32; 3]) -> (f32, f32) {
        let p = scene::view_proj(width, height)
            * head_transform(anim)
            * Vec3::from_array(point).extend(1.0);
        ((p.x / p.w + 1.0) * 0.5, (1.0 - p.y / p.w) * 0.5)
    }

    #[test]
    fn geometry_keeps_only_referenced_head_triangles() {
        let positions = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [99.0; 3],
            [3.0; 3],
        ];
        let head = geometry(
            &positions,
            &[GROUP_HEAD, GROUP_HEAD, GROUP_HEAD, 3, GROUP_HEAD],
            &[0, 1, 2, 3, 3, 3],
            &[2, 1, 0],
        );
        assert_eq!(head.positions.len(), 3);
        assert_eq!(&*head.indices, &[0, 1, 2, 2, 1, 0]);
        assert_eq!(head.bounds, Some([0.0, 0.0, 0.0, 1.0, 1.0, 0.0]));
    }

    #[test]
    fn transform_matches_the_head_vertex_shader() {
        let anim = Anim {
            shear_x: -0.43,
            fwd: 0.29,
            turn: 0.57,
            nod: -0.18,
            tilt: 0.21,
            head_drop: -0.17,
            squat: 0.73,
            widen: 1.14,
            ..Anim::default()
        };
        for point in [[0.2, 2.7, 0.5], [-0.8, 3.1, -0.2], HEAD_PIVOT] {
            let mut q = Vec3::from_array(point) - Vec3::from_array(HEAD_PIVOT);
            let (sz, cz) = anim.tilt.sin_cos();
            q = Vec3::new(q.x * cz - q.y * sz, q.x * sz + q.y * cz, q.z);
            let (sy, cy) = anim.turn.sin_cos();
            q = Vec3::new(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy);
            let (sx, cx) = anim.nod.sin_cos();
            q = Vec3::new(q.x, q.y * cx - q.z * sx, q.y * sx + q.z * cx);
            let squash = 1.0 - anim.fwd * anim.fwd * 0.35;
            q.y *= squash;
            let expected = q + Vec3::new(
                HEAD_PIVOT[0] + anim.shear_x * HEAD_PIVOT[1],
                HEAD_PIVOT[1] * squash * anim.squat + anim.head_drop,
                HEAD_PIVOT[2] + anim.fwd * HEAD_PIVOT[1],
            );
            let actual = head_transform(anim).transform_point3(Vec3::from_array(point));
            assert!(
                actual.distance(expected) < 0.00001,
                "{actual:?} != {expected:?}"
            );
        }
    }

    #[test]
    fn picking_follows_live_pose_and_retains_screen_relative_sides() {
        let meshes = meshes();
        for (width, height) in [(660, 480), (650, 520), (740, 520), (132, 96)] {
            for anim in [
                Anim::default(),
                Anim {
                    shear_x: -0.45,
                    turn: -0.6,
                    nod: 0.4,
                    tilt: 0.17,
                    ..Anim::default()
                },
                Anim {
                    shear_x: 0.4,
                    fwd: 0.2,
                    squat: 0.85,
                    head_drop: -0.1,
                    ..Anim::default()
                },
            ] {
                let pick = hit_test(width, height, anim, meshes.clone());
                let (_, center_y) = screen(width, height, anim, HEAD_PIVOT);
                assert_eq!(pick.side_at((pick.center_x - 0.025, center_y)), Some(1));
                assert_eq!(pick.side_at((pick.center_x + 0.025, center_y)), Some(-1));
                assert_eq!(pick.side_at((0.0, 0.0)), None);
            }
        }
    }

    #[test]
    fn broad_bounds_include_the_drawn_head_and_ears_in_each_pose() {
        let meshes = meshes();
        for anim in [
            Anim::default(),
            Anim {
                shear_x: -0.48,
                turn: 0.6,
                nod: 0.45,
                tilt: -0.19,
                ..Anim::default()
            },
        ] {
            let pick = hit_test(660, 480, anim, meshes.clone());
            let [x, y, w, h] = pick.bounds;
            for point in meshes.iter().flat_map(|mesh| mesh.positions.iter()) {
                let (u, v) = screen(660, 480, anim, *point);
                if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                    assert!(u >= x && u <= x + w && v >= y && v <= y + h);
                }
            }
        }
    }

    #[test]
    fn visibly_leaned_head_can_be_pressed_outside_the_old_static_head_box() {
        let meshes = meshes();
        let anim = Anim {
            shear_x: -0.65,
            turn: -0.5,
            ..Anim::default()
        };
        let pick = hit_test(660, 480, anim, meshes);
        let point = screen(660, 480, anim, HEAD_PIVOT);
        let old =
            scene::Scene::build(&crate::coat::active()).hit_regions(scene::view_proj(660, 480))[0];
        assert!(point.0 < old[0]);
        assert_eq!(pick.side_at(point), Some(1));
    }
}
