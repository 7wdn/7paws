use std::sync::Arc;

#[derive(Debug)]
pub struct HeadGeometry {
    pub positions: Arc<[[f32; 3]]>,
    pub indices: Arc<[u32]>,
    // Minimum xyz followed by maximum xyz, using triangle vertices only.
    pub bounds: Option<[f32; 6]>,
}

impl HeadGeometry {
    pub fn new(positions: Vec<[f32; 3]>, indices: Vec<u32>) -> Self {
        let mut bounds: Option<[f32; 6]> = None;
        for &index in indices.as_chunks::<3>().0.iter().flatten() {
            let p = positions[index as usize];
            let b = bounds.get_or_insert([p[0], p[1], p[2], p[0], p[1], p[2]]);
            for axis in 0..3 {
                b[axis] = b[axis].min(p[axis]);
                b[axis + 3] = b[axis + 3].max(p[axis]);
            }
        }
        Self {
            positions: positions.into(),
            indices: indices.into(),
            bounds,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HeadHitTest {
    pub unproject: [[f32; 4]; 4],
    pub center_x: f32,
    pub bounds: [f32; 4],
    pub meshes: [Arc<HeadGeometry>; 2],
}

impl HeadHitTest {
    pub fn side_at(&self, point: (f32, f32)) -> Option<i8> {
        let (u, v) = point;
        let [x, y, width, height] = self.bounds;
        if !(u.is_finite()
            && v.is_finite()
            && u >= x
            && u <= x + width
            && v >= y
            && v <= y + height)
        {
            return None;
        }

        let ndc_x = 2.0 * f64::from(u) - 1.0;
        let ndc_y = 1.0 - 2.0 * f64::from(v);
        let near = unproject_point(&self.unproject, ndc_x, ndc_y, 0.0)?;
        let far = unproject_point(&self.unproject, ndc_x, ndc_y, 1.0)?;
        let direction = sub(far, near);

        for mesh in &self.meshes {
            if let Some(bounds) = mesh.bounds
                && !segment_hits_bounds(near, direction, bounds)
            {
                continue;
            }
            for triangle in mesh.indices.as_chunks::<3>().0 {
                if segment_hits_triangle(
                    near,
                    direction,
                    mesh.positions[triangle[0] as usize],
                    mesh.positions[triangle[1] as usize],
                    mesh.positions[triangle[2] as usize],
                ) {
                    return Some(if u > self.center_x { -1 } else { 1 });
                }
            }
        }
        None
    }
}

fn unproject_point(matrix: &[[f32; 4]; 4], x: f64, y: f64, z: f64) -> Option<[f64; 3]> {
    // The outer array contains columns, matching glam's matrix representation.
    let homogeneous: [f64; 4] = std::array::from_fn(|row| {
        f64::from(matrix[0][row]) * x
            + f64::from(matrix[1][row]) * y
            + f64::from(matrix[2][row]) * z
            + f64::from(matrix[3][row])
    });
    if homogeneous[3] == 0.0 || !homogeneous.iter().all(|value| value.is_finite()) {
        return None;
    }
    let point = [
        homogeneous[0] / homogeneous[3],
        homogeneous[1] / homogeneous[3],
        homogeneous[2] / homogeneous[3],
    ];
    point.iter().all(|value| value.is_finite()).then_some(point)
}

fn segment_hits_bounds(origin: [f64; 3], direction: [f64; 3], bounds: [f32; 6]) -> bool {
    let mut enter = 0.0_f64;
    let mut exit = 1.0_f64;
    for axis in 0..3 {
        let min = f64::from(bounds[axis]);
        let max = f64::from(bounds[axis + 3]);
        if direction[axis] == 0.0 {
            if !(min..=max).contains(&origin[axis]) {
                return false;
            }
        } else {
            let a = (min - origin[axis]) / direction[axis];
            let b = (max - origin[axis]) / direction[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return false;
            }
        }
    }
    true
}

fn segment_hits_triangle(
    origin: [f64; 3],
    direction: [f64; 3],
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
) -> bool {
    const EPSILON: f64 = 32.0 * f64::EPSILON;

    let a = a.map(f64::from);
    let edge1 = sub(b.map(f64::from), a);
    let edge2 = sub(c.map(f64::from), a);
    let p = cross(direction, edge2);
    let determinant = dot(edge1, p);
    let scale = (dot(edge1, edge1) * dot(edge2, edge2) * dot(direction, direction)).sqrt();
    // Relative tolerance avoids dropping small triangles; either winding is valid.
    if !determinant.is_finite() || determinant.abs() <= EPSILON * scale {
        return false;
    }

    let offset = sub(origin, a);
    let u = dot(offset, p) / determinant;
    if !(-EPSILON..=1.0 + EPSILON).contains(&u) {
        return false;
    }
    let q = cross(offset, edge1);
    let v = dot(direction, q) / determinant;
    if !v.is_finite() || v < -EPSILON || u + v > 1.0 + EPSILON {
        return false;
    }
    let t = dot(edge2, q) / determinant;
    // Do not extend the segment, including for near/far plane roundoff.
    (0.0..=1.0).contains(&t)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f32; 4]; 4] = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];

    fn empty_mesh() -> Arc<HeadGeometry> {
        Arc::new(HeadGeometry::new(Vec::new(), Vec::new()))
    }

    fn triangles_at(depths: &[f32]) -> Arc<HeadGeometry> {
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for &z in depths {
            let base = positions.len() as u32;
            positions.extend([[-1.0, -1.0, z], [1.0, -1.0, z], [0.0, 1.0, z]]);
            indices.extend([base, base + 1, base + 2]);
        }
        Arc::new(HeadGeometry::new(positions, indices))
    }

    fn hit_test(mesh: Arc<HeadGeometry>) -> HeadHitTest {
        HeadHitTest {
            unproject: IDENTITY,
            center_x: 0.5,
            bounds: [0.0, 0.0, 1.0, 1.0],
            meshes: [mesh, empty_mesh()],
        }
    }

    #[test]
    fn bounds_use_only_referenced_triangle_vertices() {
        let geometry = HeadGeometry::new(
            vec![
                [-100.0, -100.0, -100.0],
                [-1.0, -2.0, 0.25],
                [2.0, -2.0, 0.75],
                [0.0, 3.0, 0.5],
                [100.0, 100.0, 100.0],
            ],
            vec![1, 2, 3],
        );
        assert_eq!(geometry.bounds, Some([-1.0, -2.0, 0.25, 2.0, 3.0, 0.75]));
        assert_eq!(geometry.positions.len(), 5);
        assert_eq!(&*geometry.indices, &[1, 2, 3]);
    }

    #[test]
    fn silhouette_has_no_rectangle_fallback() {
        let test = hit_test(triangles_at(&[0.5]));
        assert_eq!(test.side_at((0.5, 0.5)), Some(1));
        assert_eq!(test.side_at((0.1, 0.1)), None);
        assert_eq!(test.side_at((0.9, 0.1)), None);
        assert_eq!(test.side_at((0.5, 0.0)), Some(1));
    }

    #[test]
    fn side_is_screen_relative_with_center_on_positive_side() {
        let mut test = hit_test(triangles_at(&[0.5]));
        assert_eq!(test.side_at((0.25, 0.75)), Some(1));
        assert_eq!(test.side_at((0.75, 0.75)), Some(-1));
        assert_eq!(test.side_at((0.5, 0.75)), Some(1));
        test.center_x = 0.4;
        assert_eq!(test.side_at((0.5, 0.75)), Some(-1));
    }

    #[test]
    fn screen_bounds_are_inclusive_and_reject_actual_geometry_hits_outside() {
        let mut test = hit_test(triangles_at(&[0.5]));
        test.bounds = [0.25, 0.5, 0.5, 0.25];
        for point in [(0.25, 0.5), (0.75, 0.5), (0.25, 0.75), (0.75, 0.75)] {
            assert!(test.side_at(point).is_some());
        }
        for point in [(0.125, 0.75), (0.875, 0.75), (0.5, 0.375), (0.5, 0.875)] {
            assert_eq!(test.side_at(point), None);
        }
    }

    #[test]
    fn both_windings_and_both_mesh_slots_are_tested() {
        for indices in [vec![0, 1, 2], vec![2, 1, 0]] {
            let mesh = Arc::new(HeadGeometry::new(
                vec![[-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [0.0, 1.0, 0.5]],
                indices,
            ));
            let mut test = hit_test(mesh);
            assert_eq!(test.side_at((0.5, 0.5)), Some(1));
            test.meshes.swap(0, 1);
            assert_eq!(test.side_at((0.5, 0.5)), Some(1));
        }
    }

    #[test]
    fn empty_triangles_have_no_bounds_or_hit() {
        let mesh = Arc::new(HeadGeometry::new(vec![[0.0, 0.0, 0.5]], Vec::new()));
        assert_eq!(mesh.bounds, None);
        assert_eq!(empty_mesh().bounds, None);
        assert_eq!(hit_test(mesh).side_at((0.5, 0.5)), None);
    }

    #[test]
    fn column_major_translation_scale_and_homogeneous_division() {
        let mesh = Arc::new(HeadGeometry::new(
            vec![[2.0, -5.0, 1.0], [6.0, -5.0, 1.0], [4.0, 1.0, 1.0]],
            vec![0, 1, 2],
        ));
        let mut test = hit_test(mesh);
        test.unproject = [
            [4.0, 0.0, 0.0, 0.0],
            [0.0, 6.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
            [8.0, -4.0, 1.0, 2.0],
        ];
        assert_eq!(test.side_at((0.5, 0.5)), Some(1));
        assert_eq!(test.side_at((0.25, 0.75)), Some(1));
        assert_eq!(test.side_at((0.75, 0.75)), Some(-1));
        assert_eq!(test.side_at((0.25, 0.125)), None);
    }

    #[test]
    fn degenerate_triangles_are_ignored() {
        for positions in [
            vec![[-0.5, 0.0, 0.5], [0.0, 0.0, 0.5], [0.5, 0.0, 0.5]],
            vec![[0.0, 0.0, 0.5]; 3],
        ] {
            let mesh = Arc::new(HeadGeometry::new(positions, vec![0, 1, 2]));
            assert_eq!(hit_test(mesh).side_at((0.5, 0.5)), None);
        }
        let mesh = Arc::new(HeadGeometry::new(
            vec![
                [0.0, 0.0, 0.5],
                [-1.0, -1.0, 0.5],
                [1.0, -1.0, 0.5],
                [0.0, 1.0, 0.5],
            ],
            vec![0, 0, 0, 1, 2, 3],
        ));
        assert_eq!(hit_test(mesh).side_at((0.5, 0.5)), Some(1));
    }

    #[test]
    fn triangles_outside_near_far_segment_miss_even_when_bounds_overlap() {
        // Each mesh's bounds span the segment, so triangle t must reject both planes.
        for depths in [[-0.25, 1.25], [-f32::EPSILON, 1.0 + f32::EPSILON]] {
            let test = hit_test(triangles_at(&depths));
            assert_eq!(test.side_at((0.5, 0.5)), None);
        }
        for depth in [0.0, 0.5, 1.0] {
            let mut test = hit_test(triangles_at(&[depth]));
            assert_eq!(test.side_at((0.5, 0.5)), Some(1));
            test.unproject[2][2] = -1.0;
            test.unproject[3][2] = 1.0;
            assert_eq!(test.side_at((0.5, 0.5)), Some(1));
        }
    }

    #[test]
    fn small_triangles_are_not_rejected_by_an_absolute_determinant_epsilon() {
        let mesh = Arc::new(HeadGeometry::new(
            vec![
                [-1.0e-8, -1.0e-8, 0.5],
                [1.0e-8, -1.0e-8, 0.5],
                [0.0, 1.0e-8, 0.5],
            ],
            vec![0, 1, 2],
        ));
        assert_eq!(hit_test(mesh).side_at((0.5, 0.5)), Some(1));
    }

    #[test]
    fn invalid_unprojection_and_zero_length_segment_miss() {
        for w in [0.0, f32::NAN, f32::INFINITY] {
            let mut test = hit_test(triangles_at(&[0.5]));
            test.unproject[3][3] = w;
            assert_eq!(test.side_at((0.5, 0.5)), None);
        }
        let mut test = hit_test(triangles_at(&[0.5]));
        assert_eq!(test.side_at((f32::NAN, 0.5)), None);
        assert_eq!(test.side_at((0.5, f32::INFINITY)), None);
        test.unproject[2][2] = 0.0;
        test.unproject[3][2] = 0.5;
        assert_eq!(test.side_at((0.5, 0.5)), None);
    }
}
