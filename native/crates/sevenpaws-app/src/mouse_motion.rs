use sevenpaws_input::MouseButton;
use sevenpaws_render::{layout::LayoutId, mouse::MousePose};
use std::time::{Duration, Instant};

pub(super) struct MouseMotion {
    smooth: (f32, f32),
    previous: Option<((f32, f32), Instant)>,
    pointer: Option<(f32, f32)>,
    active: Option<Instant>,
    buttons: u8,
    pressed_at: Option<Instant>,
    wheel: Option<(Instant, f32)>,
    wig_x: f32,
    wig_z: f32,
}

impl Default for MouseMotion {
    fn default() -> Self {
        Self {
            smooth: (0.5, 0.5),
            previous: None,
            pointer: None,
            active: None,
            buttons: 0,
            pressed_at: None,
            wheel: None,
            wig_x: 0.0,
            wig_z: 0.0,
        }
    }
}

impl MouseMotion {
    pub fn moved(
        &mut self,
        point: (f32, f32),
        logical_size: (f32, f32),
        layout: LayoutId,
        at: Instant,
    ) {
        let dt = self.previous.map_or(0.016, |(_, previous)| {
            at.duration_since(previous).as_secs_f32().min(0.1)
        });
        let k = 1.0 - (-dt * 14.0).exp();
        self.smooth.0 += (point.0 - self.smooth.0) * k;
        self.smooth.1 += (point.1 - self.smooth.1) * k;
        let center = if layout == LayoutId::K104 { 0.49 } else { 0.47 };
        self.pointer = Some((
            ((self.smooth.0 - center) * 1.1).tanh(),
            ((self.smooth.1 - 0.33) * 1.1).tanh(),
        ));

        if let Some((previous, _)) = self.previous {
            let dx = ((point.0 - previous.0) * logical_size.0 * 0.004).clamp(-0.16, 0.16);
            let dy = ((point.1 - previous.1) * logical_size.1 * 0.004).clamp(-0.12, 0.12);
            self.wig_x = (self.wig_x + dx).clamp(-0.16, 0.16);
            self.wig_z = (self.wig_z - dy).clamp(-0.12, 0.12);
        }
        self.previous = Some((point, at));
        self.active = Some(at);
    }

    pub fn button(&mut self, button: MouseButton, down: bool, at: Instant) -> bool {
        let mask = match button {
            MouseButton::Left => 1,
            MouseButton::Right => 2,
            MouseButton::Middle => 4,
        };
        let before = self.buttons;
        if down {
            self.buttons |= mask;
        } else {
            self.buttons &= !mask;
        }
        if before != self.buttons {
            self.pressed_at = (self.buttons != 0).then_some(at);
        }
        let active = down || before != self.buttons;
        if active {
            self.active = Some(at);
        }
        active
    }

    pub fn scroll(&mut self, direction: i8, at: Instant, elapsed: Duration) {
        self.active = Some(at);
        self.wheel = Some((at, f32::from(direction)));
        let phase = (elapsed.as_micros() % 997) as f32 / 996.0;
        self.wig_x = (self.wig_x + (phase * 2.0 - 1.0) * 0.02).clamp(-0.16, 0.16);
    }

    pub fn reset_layout(&mut self) {
        self.active = None;
        self.wig_x = 0.0;
        self.wig_z = 0.0;
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    pub fn reaching(&self, now: Instant) -> bool {
        self.recent(now, 1600)
    }

    pub fn following(&self, now: Instant, last_key: Instant) -> bool {
        self.recent(now, 2200) && self.active.is_some_and(|at| at > last_key)
    }

    pub fn busy(&self, now: Instant) -> bool {
        self.recent(now, 2400)
    }

    fn recent(&self, now: Instant, ms: u64) -> bool {
        self.active
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(ms))
    }

    pub fn decay(&mut self, dt: f32) {
        let decay = (-dt * 5.0).exp();
        self.wig_x *= decay;
        self.wig_z *= decay;
    }

    pub fn pose(&self, now: Instant, asleep: bool) -> MousePose {
        let wheel = self.wheel.map_or(0.0, |(at, direction)| {
            let phase = now.duration_since(at).as_secs_f32() / 0.26;
            if phase < 1.0 {
                direction * (phase * std::f32::consts::PI).sin()
            } else {
                0.0
            }
        });
        let pressed = !asleep
            && self.reaching(now)
            && self
                .pressed_at
                .is_some_and(|at| now.duration_since(at) <= Duration::from_millis(1400));
        MousePose {
            wig_x: self.wig_x,
            wig_z: self.wig_z,
            pressed,
            wheel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_trace_matches_original_smoothing_and_keeps_raw_nudges() {
        let mut m = MouseMotion::default();
        let start = Instant::now();
        for (ms, point, expected) in [
            (0, (0.14, 0.69), (-0.04643778, 0.22502524)),
            (33, (0.23, 0.62), (-0.12627435, 0.25641018)),
            (200, (1.68, -0.7), (0.7493511, -0.65780395)),
        ] {
            m.moved(
                point,
                (396.0, 288.0),
                LayoutId::K65,
                start + Duration::from_millis(ms),
            );
            let (x, y) = m.pointer().unwrap();
            assert!((x - expected.0).abs() < 1e-6 && (y - expected.1).abs() < 1e-6);
        }
        assert_eq!((m.wig_x, m.wig_z), (0.16, 0.12));
        m.decay(0.05);
        assert!((m.wig_x - 0.12460812).abs() < 1e-6);
    }

    #[test]
    fn overlapping_clicks_release_and_scroll_returns_to_rest() {
        let mut m = MouseMotion::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert!(!m.button(MouseButton::Left, false, t));
        m.button(MouseButton::Left, true, t);
        m.button(MouseButton::Right, true, at(130));
        m.button(MouseButton::Left, false, at(230));
        assert!(m.pose(at(400), false).pressed);
        assert!(!m.pose(at(1631), false).pressed);
        m.button(MouseButton::Right, false, at(1700));
        assert!(!m.pose(at(1700), false).pressed);
        m.scroll(-1, at(1800), Duration::from_millis(1800));
        assert!((m.pose(at(1930), false).wheel + 1.0).abs() < 1e-6);
        assert_eq!(m.pose(at(2060), false).wheel, 0.0);
        assert!(m.reaching(at(3399)) && !m.reaching(at(3400)));
        assert!(m.following(at(3999), t) && !m.following(at(4000), t));
        assert!(!m.following(at(2000), at(1990)));
    }
}
