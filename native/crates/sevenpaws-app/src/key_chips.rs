use sevenpaws_render::scene_render::{KeyChip, MAX_KEY_CHIPS};
use std::time::{Duration, Instant};

pub(super) const HOLD_LIMIT: Duration = Duration::from_millis(1400);
const ANIMATION: Duration = Duration::from_millis(780);
const QUICK_TAP: Duration = Duration::from_millis(160);
const FADE: Duration = Duration::from_millis(240);

struct Chip {
    index: usize,
    born: Instant,
    release: Option<Instant>,
}

#[derive(Default)]
pub(super) struct KeyChips {
    enabled: bool,
    active: Vec<Chip>,
    pub frame: Vec<KeyChip>,
}

impl KeyChips {
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.active.clear();
    }

    pub fn land(&mut self, index: usize, held: bool, now: Instant) {
        if self.enabled {
            if self.active.len() == MAX_KEY_CHIPS {
                self.active.remove(0);
            }
            self.active.push(Chip {
                index,
                born: now,
                release: (!held).then_some(now + QUICK_TAP),
            });
        }
    }

    pub fn release(&mut self, index: usize, now: Instant) {
        if let Some(chip) = self
            .active
            .iter_mut()
            .rev()
            .find(|c| c.index == index && c.release.is_none())
        {
            chip.release = Some(now);
        }
    }

    pub fn update(&mut self, now: Instant) -> bool {
        let was_visible = !self.frame.is_empty();
        self.frame.clear();
        let keys = sevenpaws_render::layout::active().keys();
        self.active.retain(|c| {
            let Some((rise, scale, opacity)) = animation(
                now.duration_since(c.born),
                c.release.map(|at| now.saturating_duration_since(at)),
            ) else {
                return false;
            };
            let Some((x, z)) = sevenpaws_render::key_position(c.index) else {
                return false;
            };
            self.frame.push(KeyChip {
                label: keys[c.index].label,
                anchor: [x as f32, z as f32],
                rise,
                scale,
                opacity,
            });
            true
        });
        was_visible || !self.frame.is_empty()
    }
}

pub(super) fn animation(age: Duration, released: Option<Duration>) -> Option<(f32, f32, f32)> {
    if age >= ANIMATION || released.is_some_and(|time| time >= FADE) {
        return None;
    }
    let phase = age.as_secs_f32() / ANIMATION.as_secs_f32();
    let fade = released.map_or(0.0, |time| time.as_secs_f32() / FADE.as_secs_f32());
    let (rise, scale, opacity) = if phase < 0.18 {
        let pop = ease_out(phase / 0.18);
        (0.0, 0.85 + 0.15 * pop, pop)
    } else {
        let up = ease_out((phase - 0.18) / 0.82);
        (21.6 * up, 1.0 - 0.02 * up, 1.0 - up)
    };
    Some((rise + 8.0 * fade, scale, opacity.min(1.0 - fade)))
}

fn ease_out(x: f32) -> f32 {
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if t * t * (3.0 * 0.58 * (1.0 - t) + t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_tap_waits_before_fading_and_expires() {
        let now = Instant::now();
        let mut chips = KeyChips::default();
        chips.enable(true);
        chips.land(0, false, now);
        assert_eq!(chips.active[0].release, Some(now + QUICK_TAP));
        chips.update(now + Duration::from_millis(180));
        assert!(chips.frame[0].opacity > 0.8);
        chips.update(now + Duration::from_millis(350));
        assert!(chips.frame[0].rise > 8.0 && chips.frame[0].opacity < 0.25);
        assert!(chips.update(now + QUICK_TAP + FADE));
        assert!(chips.frame.is_empty());
        assert!(!chips.update(now + QUICK_TAP + FADE));
    }

    #[test]
    fn disabling_clears_existing_chips_and_repaints_once() {
        let now = Instant::now();
        let mut chips = KeyChips::default();
        chips.enable(true);
        chips.land(0, true, now);
        assert!(chips.update(now));
        chips.enable(false);
        chips.land(0, true, now);
        assert!(chips.update(now));
        assert!(chips.frame.is_empty());
        assert!(!chips.update(now));
    }
}
