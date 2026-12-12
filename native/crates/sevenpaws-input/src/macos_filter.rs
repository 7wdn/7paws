use std::time::{Duration, Instant};

use crate::{InputEvent, MouseButton, keymap, keymap_macos};

#[derive(Clone, Copy)]
pub(crate) enum Raw {
    Key { code: u16, down: bool },
    Mouse { x: i32, y: i32 },
    MotionReady,
    Button(MouseButton, bool),
    Wheel(i64),
}

pub(crate) struct Filter {
    pressed: [Option<Instant>; 128],
    emitted_keys: [bool; 128],
    buttons: [bool; 3],
    mouse_at: Option<Instant>,
    mouse_position: Option<(i32, i32)>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            pressed: [None; 128],
            emitted_keys: [false; 128],
            buttons: [false; 3],
            mouse_at: None,
            mouse_position: None,
        }
    }
}

impl Filter {
    pub(crate) fn apply(&mut self, raw: Raw, privacy: bool, now: Instant) -> Option<InputEvent> {
        match raw {
            Raw::Key { code, down } => {
                let slot = self.pressed.get_mut(usize::from(code))?;
                let name = keymap_macos::code_for(code);
                if name == "Unidentified" {
                    return None;
                }
                if down {
                    let repeat =
                        slot.is_some_and(|at| now.duration_since(at) < Duration::from_secs(2));
                    *slot = Some(now);
                    if repeat {
                        return None;
                    }
                    self.emitted_keys[usize::from(code)] = !privacy;
                    Some(if privacy {
                        InputEvent::Tap {
                            left: keymap::is_left_hand(name),
                        }
                    } else {
                        InputEvent::Key {
                            code: name,
                            down: true,
                        }
                    })
                } else {
                    *slot = None;
                    self.emitted_keys[usize::from(code)] = false;
                    (!privacy).then_some(InputEvent::Key {
                        code: name,
                        down: false,
                    })
                }
            }
            Raw::Mouse { x, y } => {
                if self.mouse_position == Some((x, y)) {
                    return None;
                }
                if self
                    .mouse_at
                    .is_some_and(|at| now.duration_since(at) < Duration::from_millis(33))
                {
                    return None;
                }
                self.mouse_at = Some(now);
                self.mouse_position = Some((x, y));
                Some(InputEvent::MouseMoved { x, y })
            }
            Raw::MotionReady => None,
            Raw::Button(button, down) => {
                self.buttons[button_index(button)] = down;
                Some(InputEvent::MouseButton { button, down })
            }
            Raw::Wheel(delta) => (delta != 0).then_some(InputEvent::MouseWheel {
                direction: delta.signum() as i8,
            }),
        }
    }

    pub(crate) fn release_all(&mut self, privacy: bool) -> Vec<InputEvent> {
        let mut events = Vec::new();
        for (code, emitted) in self.emitted_keys.iter_mut().enumerate() {
            if *emitted && !privacy {
                events.push(InputEvent::Key {
                    code: keymap_macos::code_for(code as u16),
                    down: false,
                });
            }
            *emitted = false;
        }
        self.pressed.fill(None);
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            if self.buttons[button_index(button)] {
                events.push(InputEvent::MouseButton {
                    button,
                    down: false,
                });
            }
        }
        self.buttons.fill(false);
        events
    }
}

fn button_index(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
    }
}

pub(crate) fn physical_cursor(x: f64, y: f64, scale: f64) -> Option<(i32, i32)> {
    (x.is_finite() && y.is_finite() && scale.is_finite() && scale > 0.)
        .then(|| ((x * scale).round() as i32, (y * scale).round() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_and_privacy_never_expose_key_codes() {
        let now = Instant::now();
        let mut f = Filter::default();
        let down = Raw::Key {
            code: 0,
            down: true,
        };
        assert_eq!(
            f.apply(down, true, now),
            Some(InputEvent::Tap { left: true })
        );
        assert!(
            f.apply(down, true, now + Duration::from_millis(500))
                .is_none()
        );
        assert!(
            f.apply(
                Raw::Key {
                    code: 0,
                    down: false
                },
                true,
                now + Duration::from_secs(1)
            )
            .is_none()
        );
        assert_eq!(
            f.apply(down, false, now + Duration::from_secs(1)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
        assert_eq!(
            f.apply(down, false, now + Duration::from_secs(4)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
    }

    #[test]
    fn retina_coordinates_are_scaled_once_and_motion_is_throttled() {
        let now = Instant::now();
        let mut f = Filter::default();
        assert_eq!(physical_cursor(-12.5, 20., 2.), Some((-25, 40)));
        assert_eq!(physical_cursor(f64::NAN, 20., 2.), None);
        assert_eq!(
            f.apply(Raw::Mouse { x: -25, y: 40 }, false, now),
            Some(InputEvent::MouseMoved { x: -25, y: 40 })
        );
        assert!(
            f.apply(
                Raw::Mouse { x: -24, y: 40 },
                false,
                now + Duration::from_millis(32)
            )
            .is_none()
        );
        assert_eq!(
            f.apply(
                Raw::Mouse { x: -24, y: 40 },
                false,
                now + Duration::from_millis(33)
            ),
            Some(InputEvent::MouseMoved { x: -24, y: 40 })
        );
        assert!(f.apply(Raw::Wheel(0), false, now).is_none());
        assert!(
            f.apply(
                Raw::Mouse { x: -24, y: 40 },
                false,
                now + Duration::from_secs(1)
            )
            .is_none()
        );
    }

    #[test]
    fn modifiers_keep_physical_sides_and_unknown_codes_are_ignored() {
        assert_eq!(keymap_macos::code_for(0x3a), "AltLeft");
        assert_eq!(keymap_macos::code_for(0x3d), "AltRight");
        assert_eq!(keymap_macos::code_for(0x7e), "ArrowUp");
        let mut f = Filter::default();
        let now = Instant::now();
        assert!(
            f.apply(
                Raw::Key {
                    code: 0xff,
                    down: true
                },
                false,
                now
            )
            .is_none()
        );
        assert_eq!(
            f.apply(Raw::Button(MouseButton::Left, true), false, now),
            Some(InputEvent::MouseButton {
                button: MouseButton::Left,
                down: true
            })
        );
    }

    #[test]
    fn overflow_releases_only_keys_and_buttons_emitted_by_this_filter() {
        let now = Instant::now();
        let mut f = Filter::default();
        f.apply(
            Raw::Key {
                code: 0,
                down: true,
            },
            false,
            now,
        );
        f.apply(
            Raw::Key {
                code: 1,
                down: true,
            },
            true,
            now,
        );
        f.apply(Raw::Button(MouseButton::Left, true), false, now);
        assert_eq!(
            f.release_all(false),
            vec![
                InputEvent::Key {
                    code: "KeyA",
                    down: false
                },
                InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: false
                },
            ]
        );
        assert!(f.release_all(false).is_empty());
        assert_eq!(
            f.apply(
                Raw::Key {
                    code: 0,
                    down: true
                },
                false,
                now
            ),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
    }

    #[test]
    fn overflow_after_privacy_toggle_never_exposes_a_key_code() {
        let now = Instant::now();
        let mut f = Filter::default();
        f.apply(
            Raw::Key {
                code: 0,
                down: true,
            },
            false,
            now,
        );
        assert!(f.release_all(true).is_empty());
        assert_eq!(
            f.apply(
                Raw::Key {
                    code: 0,
                    down: true
                },
                true,
                now
            ),
            Some(InputEvent::Tap { left: true })
        );
        assert!(f.release_all(false).is_empty());
    }
}
