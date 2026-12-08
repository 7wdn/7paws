use crate::scene;
use crate::scene_render::{Anim, SleepZ};

const SCALES: [f32; 3] = [1.0, 0.8, 0.65];
const DELAYS: [f32; 3] = [0.0, 0.45, 0.9];

#[derive(Clone, Copy, Debug)]
pub(super) struct FontMetrics {
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
    pub ink: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub origin: [f32; 2],
    pub font_size: f32,
    pub opacity: f32,
}

impl Span {
    pub fn bounds(self, metrics: FontMetrics) -> [f32; 4] {
        let [x, y, width, height] = metrics.ink;
        [
            self.origin[0] + x * self.font_size,
            self.origin[1] + y * self.font_size,
            width * self.font_size,
            height * self.font_size,
        ]
    }
}

pub(super) fn anchor([width, height]: [u32; 2], anim: Anim) -> [f32; 2] {
    let [x, y, z] = scene::HEAD_PIVOT;
    let center = glam::Vec3::new(
        x + anim.shear_x * y,
        y * (1.0 - anim.fwd * anim.fwd * 0.35) * anim.squat + anim.head_drop,
        z + anim.fwd * y,
    );
    let clip =
        scene::view_proj(width, height) * (center + glam::Vec3::new(0.5, 0.5, 0.0)).extend(1.0);
    [
        (clip.x / clip.w + 1.0) * 0.5 * width as f32,
        (1.0 - clip.y / clip.w) * 0.5 * height as f32,
    ]
}

pub(super) fn spans(
    viewport: [u32; 2],
    anim: Anim,
    sleep: SleepZ,
    dpi: f32,
    metrics: FontMetrics,
) -> [Span; 3] {
    let center = anchor(viewport, anim);
    let font_size = viewport[0] as f32 * 0.063;
    let width = metrics.advance * font_size * SCALES.iter().sum::<f32>() + 3.0 * dpi;
    let mut x = center[0] - width * 0.5;
    let baseline = center[1] + (metrics.ascent - metrics.descent) * font_size * 0.5;
    std::array::from_fn(|i| {
        let (offset, opacity) = animation(sleep.elapsed, DELAYS[i]);
        let span = Span {
            origin: [x + offset[0] * dpi, baseline + offset[1] * dpi],
            font_size: font_size * SCALES[i],
            opacity,
        };
        x += metrics.advance * span.font_size + dpi;
        span
    })
}

fn animation(elapsed: f32, delay: f32) -> ([f32; 2], f32) {
    let phase = (elapsed - delay).max(0.0).rem_euclid(2.4);
    let progress = if phase <= 1.2 {
        ease_in_out(phase / 1.2)
    } else {
        1.0 - ease_in_out((phase - 1.2) / 1.2)
    };
    ([2.0 * progress, -8.0 * progress], 0.55 + 0.45 * progress)
}

fn ease_in_out(x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let t = (low + high) * 0.5;
        let curve_x = t * (1.26 + t * (-0.78 + 0.52 * t));
        if curve_x < x {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> FontMetrics {
        FontMetrics {
            advance: 0.6,
            ascent: 1.0,
            descent: 0.25,
            ink: [0.01, -0.7, 0.57, 0.7],
        }
    }

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 0.0001, "{a} != {b}");
    }

    #[test]
    fn css_easing_and_cycle_match_keyframes() {
        close(ease_in_out(0.25), 0.12916);
        close(ease_in_out(0.75), 0.87084);
        for (time, offset, opacity) in [
            (0.0, [0.0, 0.0], 0.55),
            (0.6, [1.0, -4.0], 0.775),
            (1.2, [2.0, -8.0], 1.0),
            (1.8, [1.0, -4.0], 0.775),
            (2.4, [0.0, 0.0], 0.55),
            (3.6, [2.0, -8.0], 1.0),
        ] {
            let (actual, alpha) = animation(time, 0.0);
            close(actual[0], offset[0]);
            close(actual[1], offset[1]);
            close(alpha, opacity);
        }
    }

    #[test]
    fn positive_delays_hold_initial_pose_and_stagger_peaks() {
        for delay in DELAYS {
            for time in [-1.0, 0.0, delay * 0.5, delay] {
                assert_eq!(animation(time, delay), ([0.0, -0.0], 0.55));
            }
            let (offset, opacity) = animation(delay + 1.2, delay);
            close(offset[0], 2.0);
            close(offset[1], -8.0);
            close(opacity, 1.0);
        }
        let start = spans(
            [660, 480],
            Anim::default(),
            SleepZ { elapsed: 0.45 },
            1.0,
            metrics(),
        );
        assert!(start[0].opacity > start[1].opacity);
        assert_eq!(start[1].opacity, 0.55);
        assert_eq!(start[2].opacity, 0.55);
        let later = spans(
            [660, 480],
            Anim::default(),
            SleepZ { elapsed: 1.2 },
            1.0,
            metrics(),
        );
        assert!(later[0].opacity > later[1].opacity);
        assert!(later[1].opacity > later[2].opacity);
    }

    #[test]
    fn layout_centers_container_and_aligns_span_baselines() {
        let viewport = [660, 480];
        let metrics = metrics();
        let center = anchor(viewport, Anim::default());
        let spans = spans(
            viewport,
            Anim::default(),
            SleepZ { elapsed: 0.0 },
            1.0,
            metrics,
        );
        let font_size = 660.0 * 0.063;
        let width = metrics.advance * font_size * 2.45 + 3.0;
        close(spans[0].origin[0], center[0] - width * 0.5);
        close(
            spans[2].origin[0] + metrics.advance * spans[2].font_size + 1.0,
            center[0] + width * 0.5,
        );
        for (i, span) in spans.iter().enumerate() {
            close(span.font_size, font_size * SCALES[i]);
            close(span.origin[1], spans[0].origin[1]);
            let bounds = span.bounds(metrics);
            close(bounds[1] + 0.7 * span.font_size, span.origin[1]);
            close(bounds[2], 0.57 * span.font_size);
        }
        close(spans[0].origin[1], center[1] + font_size * 0.375);
    }

    #[test]
    fn css_offsets_and_letter_spacing_use_dpi_not_font_scale() {
        let viewport = [660, 480];
        let font = metrics();
        let layout = |dpi, elapsed| spans(viewport, Anim::default(), SleepZ { elapsed }, dpi, font);
        let one = layout(1.0, 0.0);
        let two = layout(2.0, 0.0);
        close(two[0].origin[0] - one[0].origin[0], -1.5);
        close(two[1].origin[0] - one[1].origin[0], -0.5);
        close(two[2].origin[0] - one[2].origin[0], 0.5);
        for (a, b) in one.iter().zip(two) {
            close(a.font_size, b.font_size);
            close(a.origin[1], b.origin[1]);
        }
        for (i, delay) in DELAYS.iter().enumerate() {
            let moved = layout(2.0, delay + 1.2)[i];
            close(moved.origin[0] - two[i].origin[0], 4.0);
            close(moved.origin[1] - two[i].origin[1], -16.0);
        }
        let smaller = spans(
            [330, 240],
            Anim::default(),
            SleepZ { elapsed: 0.0 },
            1.0,
            font,
        );
        close(smaller[0].font_size, one[0].font_size * 0.5);
    }

    #[test]
    fn anchor_projects_current_head_center_without_double_bounce() {
        let anim = Anim {
            shear_x: -0.35,
            fwd: 0.18,
            squat: 0.72,
            head_drop: -0.14 + 0.09 * 0.8,
            bounce: 0.8,
            depth: 0.7,
            loaf: 1.0,
            turn: 0.4,
            nod: 0.5,
            tilt: 0.16,
            ..Default::default()
        };
        let pivot = glam::Vec3::from_array(scene::HEAD_PIVOT);
        let squash = 1.0 - anim.fwd * anim.fwd * 0.35;
        let center = glam::Vec3::new(
            pivot.x + anim.shear_x * pivot.y,
            pivot.y * squash * anim.squat + anim.head_drop,
            pivot.z + anim.fwd * pivot.y,
        );
        let transform = glam::Mat4::from_translation(center)
            * glam::Mat4::from_scale(glam::Vec3::new(1.0, squash, 1.0))
            * glam::Mat4::from_rotation_x(anim.nod)
            * glam::Mat4::from_rotation_y(anim.turn)
            * glam::Mat4::from_rotation_z(anim.tilt)
            * glam::Mat4::from_translation(-pivot);
        for viewport in [[660, 480], [480, 660], [740, 520]] {
            let point = transform.transform_point3(pivot) + glam::Vec3::new(0.5, 0.5, 0.0);
            let clip = scene::view_proj(viewport[0], viewport[1]) * point.extend(1.0);
            let actual = anchor(viewport, anim);
            close(
                actual[0],
                (clip.x / clip.w + 1.0) * 0.5 * viewport[0] as f32,
            );
            close(
                actual[1],
                (1.0 - clip.y / clip.w) * 0.5 * viewport[1] as f32,
            );
            let extras = Anim {
                bounce: -0.9,
                depth: 1.4,
                loaf: 0.0,
                ..anim
            };
            assert_eq!(actual, anchor(viewport, extras));
            assert_ne!(actual, anchor(viewport, Anim::default()));
        }
    }
}
