use std::time::{Duration, Instant};

use crate::{InputEvent, MouseButton, keymap, keymap_macos};

#[derive(Clone, Copy)]
pub(crate) enum Raw {
    Key { code: u16, down: bool },
    Mouse { x: f64, y: f64 },
    Button(MouseButton, bool),
    Wheel(i64),
}

pub(crate) struct Filter {
    pressed: [Option<Instant>; 128],
    mouse_at: Option<Instant>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            pressed: [None; 128],
            mouse_at: None,
        }
    }
}

impl Filter {
    pub(crate) fn apply(
        &mut self,
        raw: Raw,
        privacy: bool,
        scale: f64,
        now: Instant,
    ) -> Option<InputEvent> {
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
                    (!privacy).then_some(InputEvent::Key {
                        code: name,
                        down: false,
                    })
                }
            }
            Raw::Mouse { x, y } => {
                if self
                    .mouse_at
                    .is_some_and(|at| now.duration_since(at) < Duration::from_millis(33))
                {
                    return None;
                }
                self.mouse_at = Some(now);
                Some(InputEvent::MouseMoved {
                    x: (x * scale).round() as i32,
                    y: (y * scale).round() as i32,
                })
            }
            Raw::Button(button, down) => Some(InputEvent::MouseButton { button, down }),
            Raw::Wheel(delta) => (delta != 0).then_some(InputEvent::MouseWheel {
                direction: delta.signum() as i8,
            }),
        }
    }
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
            f.apply(down, true, 2., now),
            Some(InputEvent::Tap { left: true })
        );
        assert!(
            f.apply(down, true, 2., now + Duration::from_millis(500))
                .is_none()
        );
        assert!(
            f.apply(
                Raw::Key {
                    code: 0,
                    down: false
                },
                true,
                2.,
                now + Duration::from_secs(1)
            )
            .is_none()
        );
        assert_eq!(
            f.apply(down, false, 2., now + Duration::from_secs(1)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
        assert_eq!(
            f.apply(down, false, 2., now + Duration::from_secs(4)),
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
        assert_eq!(
            f.apply(Raw::Mouse { x: -12.5, y: 20. }, false, 2., now),
            Some(InputEvent::MouseMoved { x: -25, y: 40 })
        );
        assert!(
            f.apply(
                Raw::Mouse { x: -12., y: 20. },
                false,
                2.,
                now + Duration::from_millis(32)
            )
            .is_none()
        );
        assert_eq!(
            f.apply(
                Raw::Mouse { x: -12., y: 20. },
                false,
                2.,
                now + Duration::from_millis(33)
            ),
            Some(InputEvent::MouseMoved { x: -24, y: 40 })
        );
        assert!(f.apply(Raw::Wheel(0), false, 2., now).is_none());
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
                1.,
                now
            )
            .is_none()
        );
        assert_eq!(
            f.apply(Raw::Button(MouseButton::Left, true), false, 1., now),
            Some(InputEvent::MouseButton {
                button: MouseButton::Left,
                down: true
            })
        );
    }
}
