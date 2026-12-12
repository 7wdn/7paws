//! Keep independently animated parts separate from the frame's shader uniforms.

use crate::{DynamicMesh, scene::Scene, scene_render::Frame};

#[derive(Default)]
pub(crate) struct DynamicCache {
    parts: [DynamicMesh; 6],
    face: Option<[f32; 6]>,
    keys_down: Vec<bool>,
    keys_glow: Vec<f32>,
    limbs: Option<[f64; 11]>,
    tail: Option<[f32; 2]>,
    ears: Option<[f32; 2]>,
    mouse: Option<(f32, f32, bool, f32)>,
    scene: Scene,
    appearance: Option<(&'static str, u64, crate::layout::LayoutId, bool)>,
    pub head_changed: bool,
}

impl DynamicCache {
    pub fn update(&mut self, frame: &Frame<'_>) -> bool {
        let appearance = (
            crate::coat::active().id,
            crate::coat::revision(),
            crate::layout::active(),
            crate::layout::left_mouse(),
        );
        if self.appearance != Some(appearance) {
            self.face = None;
            self.limbs = None;
            self.tail = None;
            self.ears = None;
            self.mouse = None;
            self.appearance = Some(appearance);
        }
        let face = [
            frame.face.lid,
            frame.face.gaze_x,
            frame.face.gaze_y,
            frame.face.joy,
            frame.face.mouth,
            frame.face.tongue,
        ];
        let limbs = [
            frame.paws.left[0],
            frame.paws.left[1],
            frame.paws.left[2],
            frame.paws.right[0],
            frame.paws.right[1],
            frame.paws.right[2],
            frame.anim.shear_x as f64,
            frame.anim.fwd as f64,
            frame.anim.breath as f64,
            frame.anim.squat as f64,
            frame.anim.bounce as f64,
        ];
        let tail = [frame.tail.down, frame.tail.wag];
        let ears = [frame.ears.flick, frame.ears.relax];
        let mouse = (
            frame.mouse.wig_x,
            frame.mouse.wig_z,
            frame.mouse.pressed,
            frame.mouse.wheel,
        );
        let first = self.face.is_none();
        let face_changed = changed(self.face, face, [0.01; 6]);
        let ears_changed = changed(self.ears, ears, [0.001; 2]);
        let keys_changed =
            first || self.keys_down != frame.keys.down || self.keys_glow != frame.keys.glow;
        let limb_thresholds = [
            0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.001, 0.001, 0.002, 0.001, 0.001,
        ];
        let limbs_changed = self.limbs.is_none_or(|previous| {
            previous
                .iter()
                .zip(limbs)
                .zip(limb_thresholds)
                .any(|((&a, b), threshold)| (a - b).abs() > threshold)
        });
        let tail_changed = changed(self.tail, tail, [0.002; 2]);
        let mouse_changed = self.mouse.is_none_or(|previous| {
            (previous.0 - mouse.0).abs() > 0.001
                || (previous.1 - mouse.1).abs() > 0.001
                || previous.2 != mouse.2
                || (previous.3 - mouse.3).abs() > 0.002
        });
        self.head_changed = face_changed || ears_changed;
        if !(self.head_changed || keys_changed || limbs_changed || tail_changed || mouse_changed) {
            return false;
        }
        let topology = self.parts.each_ref().map(|part| {
            (
                part.positions.len(),
                part.indices.len(),
                part.back_indices.len(),
            )
        });
        if face_changed {
            self.parts[0] = crate::face::build(&frame.face, crate::face::head_matrix());
            self.face = Some(face);
        }
        if keys_changed {
            crate::keys::build_into(&mut self.parts[1], crate::scene::keys(), &frame.keys);
            self.keys_down.clear();
            self.keys_down.extend_from_slice(frame.keys.down);
            self.keys_glow.clear();
            self.keys_glow.extend_from_slice(frame.keys.glow);
        }
        if limbs_changed {
            crate::limbs::build_into(
                &mut self.parts[2],
                &frame.paws,
                frame.anim.shear_x,
                frame.anim.fwd,
                frame.anim.breath,
                frame.anim.squat,
                frame.anim.bounce,
            );
            self.limbs = Some(limbs);
        }
        if tail_changed {
            self.parts[3] = crate::tail::build(frame.tail);
            self.tail = Some(tail);
        }
        if ears_changed {
            self.parts[4] = crate::ears::build(frame.ears);
            self.ears = Some(ears);
        }
        if mouse_changed {
            self.parts[5] = crate::mouse::build(frame.mouse);
            self.mouse = Some(mouse);
        }
        let changed_parts = [
            face_changed,
            keys_changed,
            limbs_changed,
            tail_changed,
            ears_changed,
            mouse_changed,
        ];
        if !self.scene.positions.is_empty()
            && self.parts.iter().zip(topology).all(|(part, sizes)| {
                sizes
                    == (
                        part.positions.len(),
                        part.indices.len(),
                        part.back_indices.len(),
                    )
            })
        {
            let (mut vertex, mut front, mut back) = (0, 0, 0);
            for (part, changed) in self.parts.iter().zip(changed_parts) {
                let end = vertex + part.positions.len();
                if changed {
                    self.scene.positions[vertex..end].copy_from_slice(&part.positions);
                    self.scene.colors[vertex..end].copy_from_slice(&part.colors);
                    self.scene.groups[vertex..end].copy_from_slice(&part.groups);
                    for (dst, index) in self.scene.indices[front..front + part.indices.len()]
                        .iter_mut()
                        .zip(&part.indices)
                    {
                        *dst = vertex as u32 + *index;
                    }
                    for (dst, index) in self.scene.back_indices
                        [back..back + part.back_indices.len()]
                        .iter_mut()
                        .zip(&part.back_indices)
                    {
                        *dst = vertex as u32 + *index;
                    }
                }
                vertex = end;
                front += part.indices.len();
                back += part.back_indices.len();
            }
            return true;
        }
        self.scene.positions.clear();
        self.scene.colors.clear();
        self.scene.groups.clear();
        self.scene.indices.clear();
        self.scene.back_indices.clear();
        for part in &self.parts {
            let base = self.scene.positions.len() as u32;
            self.scene.positions.extend_from_slice(&part.positions);
            self.scene.colors.extend_from_slice(&part.colors);
            self.scene.groups.extend_from_slice(&part.groups);
            self.scene
                .indices
                .extend(part.indices.iter().map(|i| base + *i));
            self.scene
                .back_indices
                .extend(part.back_indices.iter().map(|i| base + *i));
        }
        self.scene
            .coat_uvs
            .resize(self.scene.positions.len(), crate::texture::UNTEXTURED);
        true
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    #[cfg(not(windows))]
    pub fn tail_bounds(&self) -> [f32; 6] {
        bounds(&self.parts[3].positions)
    }

    #[cfg(not(windows))]
    pub fn mouse_bounds(&self) -> [f32; 6] {
        bounds(&self.parts[5].positions)
    }
}

fn changed<const N: usize>(
    previous: Option<[f32; N]>,
    next: [f32; N],
    thresholds: [f32; N],
) -> bool {
    previous.is_none_or(|previous| {
        previous
            .iter()
            .zip(next)
            .zip(thresholds)
            .any(|((&a, b), threshold)| (a - b).abs() > threshold)
    })
}

#[cfg(not(windows))]
fn bounds(positions: &[[f32; 3]]) -> [f32; 6] {
    let mut result = [f32::INFINITY; 6];
    result[3..].fill(f32::NEG_INFINITY);
    for p in positions {
        for axis in 0..3 {
            result[axis] = result[axis].min(p[axis]);
            result[axis + 3] = result[axis + 3].max(p[axis]);
        }
    }
    result
}

/// Select a diagnostic sample count without changing the normal quality setting.
pub(crate) fn requested_samples() -> u32 {
    std::env::var("SEVENPAWS_MSAA")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|n| matches!(n, 1 | 2 | 4))
        .unwrap_or(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_render::*;

    fn frame() -> Frame<'static> {
        Frame {
            anim: Anim::default(),
            face: FacePose::default(),
            keys: KeyPose::default(),
            paws: PawPose::default(),
            tail: TailPose::default(),
            mouse: MousePose::default(),
            ears: EarPose::default(),
            chips: &[],
            chip_dpi: 1.0,
            sleep_z: None,
            rebuild: true,
        }
    }

    fn assert_matches_build(cache: &DynamicCache, frame: &Frame<'_>) {
        let mut expected = crate::face::build(&frame.face, crate::face::head_matrix());
        expected.extend(&crate::keys::build(crate::scene::keys(), &frame.keys));
        expected.extend(&crate::limbs::build(
            &frame.paws,
            frame.anim.shear_x,
            frame.anim.fwd,
            frame.anim.breath,
            frame.anim.squat,
            frame.anim.bounce,
        ));
        expected.extend(&crate::tail::build(frame.tail));
        expected.extend(&crate::ears::build(frame.ears));
        expected.extend(&crate::mouse::build(frame.mouse));
        assert_eq!(cache.scene.positions, expected.positions);
        assert_eq!(cache.scene.colors, expected.colors);
        assert_eq!(cache.scene.groups, expected.groups);
        assert_eq!(cache.scene.indices, expected.indices);
        assert_eq!(cache.scene.back_indices, expected.back_indices);
    }

    #[test]
    fn breathing_preserves_other_parts_and_cached_head_geometry() {
        let mut cache = DynamicCache::default();
        let mut frame = frame();
        assert!(cache.update(&frame));
        assert_matches_build(&cache, &frame);
        let allocations = cache.parts.each_ref().map(|part| part.positions.as_ptr());
        frame.anim.breath = 0.5;
        assert!(cache.update(&frame));
        assert!(!cache.head_changed);
        for index in [0, 1, 3, 4, 5] {
            assert_eq!(allocations[index], cache.parts[index].positions.as_ptr());
        }
        assert_matches_build(&cache, &frame);
        assert!(!cache.update(&frame));
        frame.face.gaze_x = 0.004;
        frame.mouse.wig_x = 0.0005;
        assert!(!cache.update(&frame));
        frame.face.gaze_x = 0.02;
        frame.mouse.wig_x = 0.02;
        frame.ears.flick = 0.2;
        frame.tail.down = 0.8;
        assert!(cache.update(&frame));
        assert!(cache.head_changed);
        assert_matches_build(&cache, &frame);
        frame.face.lid = 1.0;
        assert!(cache.update(&frame));
        assert_matches_build(&cache, &frame);
    }

    #[test]
    #[ignore = "mutates shared appearance state; run serially"]
    fn appearance_and_layout_invalidate_unchanged_pose() {
        let original_coat = crate::coat::active().id;
        let original_layout = crate::layout::active();
        let original_left = crate::layout::left_mouse();
        let mut cache = DynamicCache::default();
        let frame = frame();
        cache.update(&frame);
        let next_coat = if original_coat == "cream" {
            "tuxedo"
        } else {
            "cream"
        };
        assert!(crate::coat::set_active(next_coat));
        assert!(cache.update(&frame));
        assert_matches_build(&cache, &frame);
        crate::layout::set_active(crate::layout::LayoutId::K104);
        crate::layout::set_left_mouse(!original_left);
        assert!(cache.update(&frame));
        assert_matches_build(&cache, &frame);
        let mut custom = sevenpaws_config::cats::CustomCat::default();
        custom.normalize();
        crate::coat::set_custom(&custom);
        assert!(cache.update(&frame));
        custom.eye2 = "#abcdef".into();
        crate::coat::set_custom(&custom);
        assert!(cache.update(&frame));
        assert_matches_build(&cache, &frame);
        crate::coat::set_active(original_coat);
        crate::layout::set_active(original_layout);
        crate::layout::set_left_mouse(original_left);
    }
}
