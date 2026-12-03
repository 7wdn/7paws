//! Windows global hooks: WH_KEYBOARD_LL and WH_MOUSE_LL.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SetWindowsHookExW,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::keymap;
use crate::{InputEvent, InputSample, MouseButton};

#[derive(Clone, Copy, Debug)]
enum Raw {
    Key {
        vk: u32,
        scan: u32,
        extended: bool,
        down: bool,
    },
    Mouse {
        x: i32,
        y: i32,
    },
    MouseButton(MouseButton, bool),
    MouseWheel(i16),
}

static RAW_TX: OnceLock<SyncSender<Raw>> = OnceLock::new();

/// Starts both hooks and returns the consumer side. Repeat detection matches
/// the Tauri line: a key seen down twice inside 2 s is a repeat, not a press.
pub fn start(privacy: Arc<AtomicBool>) -> Result<Receiver<InputSample>, String> {
    let (raw_tx, raw_rx) = mpsc::sync_channel::<Raw>(1024);
    RAW_TX
        .set(raw_tx)
        .map_err(|_| "input hooks already started".to_string())?;

    let (event_tx, event_rx) = mpsc::channel();
    std::thread::spawn(move || run_consumer(raw_rx, event_tx, privacy));
    std::thread::spawn(run_hook_loop);
    Ok(event_rx)
}

fn run_hook_loop() {
    // Safety: installs low-level hooks and pumps this thread's message queue;
    // the hooks stay for the process lifetime, so they are never unhooked.
    unsafe {
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
        if keyboard.is_err() || mouse.is_err() {
            eprintln!(
                "[7paws] failed to install input hooks: keyboard={:?} mouse={:?}",
                keyboard.err(),
                mouse.err()
            );
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // Safety: the OS passes a valid KBDLLHOOKSTRUCT while code >= 0.
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let message = wparam.0 as u32;
        let down = match message {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        if let Some(down) = down
            && let Some(tx) = RAW_TX.get()
        {
            let raw = Raw::Key {
                vk: kb.vkCode,
                scan: kb.scanCode,
                extended: (kb.flags.0 & 0x01) != 0,
                down,
            };
            // Never block the hook: a full queue drops the sample.
            let _ = tx.try_send(raw);
        }
    }
    // Safety: mandatory pass-through; the system must see every event.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && let Some(tx) = RAW_TX.get()
    {
        // Safety: the OS passes a valid MSLLHOOKSTRUCT while code >= 0.
        let ms = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if let Some(raw) = raw_mouse(wparam.0 as u32, ms) {
            let _ = tx.try_send(raw);
        }
    }
    // Safety: mandatory pass-through.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn raw_mouse(message: u32, ms: &MSLLHOOKSTRUCT) -> Option<Raw> {
    Some(match message {
        WM_MOUSEMOVE => Raw::Mouse {
            x: ms.pt.x,
            y: ms.pt.y,
        },
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            Raw::MouseButton(MouseButton::Left, message == WM_LBUTTONDOWN)
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            Raw::MouseButton(MouseButton::Right, message == WM_RBUTTONDOWN)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            Raw::MouseButton(MouseButton::Middle, message == WM_MBUTTONDOWN)
        }
        WM_MOUSEWHEEL => Raw::MouseWheel((ms.mouseData >> 16) as i16),
        _ => return None,
    })
}

/// Turns raw hook samples into pet events: dedupe, privacy taps and a 30 Hz
/// mouse stream with a 1 px jitter filter.
struct Filter {
    pressed_at: [Option<Instant>; 1024],
    last_mouse_emit: Option<Instant>,
    last_mouse_xy: Option<(i32, i32)>,
    last_wheel_emit: Option<Instant>,
}

const REPEAT_WINDOW: Duration = Duration::from_secs(2);
const MOUSE_INTERVAL: Duration = Duration::from_millis(33);
const WHEEL_INTERVAL: Duration = Duration::from_millis(24);

impl Filter {
    fn new() -> Self {
        Self {
            pressed_at: [None; 1024],
            last_mouse_emit: None,
            last_mouse_xy: None,
            last_wheel_emit: None,
        }
    }

    fn key(&mut self, raw: Raw, privacy: bool, now: Instant) -> Option<InputEvent> {
        let Raw::Key {
            vk,
            scan,
            extended,
            down,
        } = raw
        else {
            return None;
        };
        let code = keymap::code_for(vk, scan, extended);
        let slot = (vk as usize) % self.pressed_at.len();
        if down {
            let repeat =
                self.pressed_at[slot].is_some_and(|at| now.duration_since(at) < REPEAT_WINDOW);
            self.pressed_at[slot] = Some(now);
            if repeat || code == "Unidentified" {
                return None;
            }
            if privacy {
                Some(InputEvent::Tap {
                    left: keymap::is_left_hand(code),
                })
            } else {
                Some(InputEvent::Key { code, down: true })
            }
        } else {
            self.pressed_at[slot] = None;
            if privacy {
                None
            } else {
                Some(InputEvent::Key { code, down: false })
            }
        }
    }

    fn mouse(&mut self, x: i32, y: i32, now: Instant) -> Option<InputEvent> {
        if let Some((lx, ly)) = self.last_mouse_xy
            && (x - lx).abs() <= 1
            && (y - ly).abs() <= 1
        {
            return None;
        }
        if let Some(last) = self.last_mouse_emit
            && now.duration_since(last) < MOUSE_INTERVAL
        {
            return None;
        }
        self.last_mouse_emit = Some(now);
        self.last_mouse_xy = Some((x, y));
        Some(InputEvent::MouseMoved { x, y })
    }

    fn wheel(&mut self, delta: i16, now: Instant) -> Option<InputEvent> {
        if delta == 0
            || self
                .last_wheel_emit
                .is_some_and(|at| now.duration_since(at) < WHEEL_INTERVAL)
        {
            return None;
        }
        self.last_wheel_emit = Some(now);
        Some(InputEvent::MouseWheel {
            direction: delta.signum() as i8,
        })
    }
}

fn run_consumer(
    raw_rx: Receiver<Raw>,
    event_tx: mpsc::Sender<InputSample>,
    privacy: Arc<AtomicBool>,
) {
    let mut filter = Filter::new();
    while let Ok(raw) = raw_rx.recv() {
        let now = Instant::now();
        let event = match raw {
            Raw::Key { .. } => filter.key(raw, privacy.load(Ordering::Relaxed), now),
            Raw::Mouse { x, y } => filter.mouse(x, y, now),
            Raw::MouseButton(button, down) => Some(InputEvent::MouseButton { button, down }),
            Raw::MouseWheel(delta) => filter.wheel(delta, now),
        };
        if let Some(event) = event
            && event_tx.send(InputSample { event, at: now }).is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_keeps_its_sign_and_throttles_independently_of_motion() {
        let now = Instant::now();
        let mut filter = Filter::new();
        let mouse_data = MSLLHOOKSTRUCT {
            mouseData: u32::from(-120_i16 as u16) << 16,
            ..Default::default()
        };
        assert!(matches!(
            raw_mouse(WM_MOUSEWHEEL, &mouse_data),
            Some(Raw::MouseWheel(-120))
        ));
        assert!(matches!(
            raw_mouse(WM_RBUTTONUP, &mouse_data),
            Some(Raw::MouseButton(MouseButton::Right, false))
        ));
        assert!(filter.mouse(0, 0, now).is_some());
        assert_eq!(filter.wheel(0, now), None);
        assert_eq!(
            filter.wheel(-120, now),
            Some(InputEvent::MouseWheel { direction: -1 })
        );
        assert_eq!(filter.wheel(120, now + Duration::from_millis(23)), None);
        assert_eq!(
            filter.wheel(120, now + Duration::from_millis(24)),
            Some(InputEvent::MouseWheel { direction: 1 })
        );
    }

    #[test]
    fn repeat_within_two_seconds_is_ignored() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        let key_down = |down| Raw::Key {
            vk: 0x41,
            scan: 0x1E,
            extended: false,
            down,
        };
        assert_eq!(
            filter.key(key_down(true), false, t0),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
        assert_eq!(
            filter.key(key_down(true), false, t0 + Duration::from_millis(80)),
            None,
            "auto-repeat is swallowed"
        );
        assert_eq!(
            filter.key(key_down(false), false, t0 + Duration::from_millis(160)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: false
            })
        );
        assert_eq!(
            filter.key(key_down(true), false, t0 + Duration::from_millis(240)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            }),
            "a fresh press after key-up is delivered"
        );
    }

    #[test]
    fn privacy_mode_reports_only_the_hand() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        let q = Raw::Key {
            vk: 0x51,
            scan: 0x10,
            extended: false,
            down: true,
        };
        let p = Raw::Key {
            vk: 0x50,
            scan: 0x19,
            extended: false,
            down: true,
        };
        assert_eq!(
            filter.key(q, true, t0),
            Some(InputEvent::Tap { left: true })
        );
        assert_eq!(
            filter.key(p, true, t0),
            Some(InputEvent::Tap { left: false })
        );
        assert_eq!(
            filter.key(
                Raw::Key {
                    vk: 0x51,
                    scan: 0x10,
                    extended: false,
                    down: false
                },
                true,
                t0
            ),
            None,
            "key-up exposes nothing in privacy mode"
        );
    }

    #[test]
    fn mouse_is_throttled_and_jitter_filtered() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        assert!(filter.mouse(100, 100, t0).is_some());
        assert!(
            filter
                .mouse(101, 100, t0 + Duration::from_millis(100))
                .is_none(),
            "1 px jitter is dropped"
        );
        assert!(
            filter
                .mouse(140, 100, t0 + Duration::from_millis(10))
                .is_none(),
            "inside the 33 ms window"
        );
        assert!(
            filter
                .mouse(140, 100, t0 + Duration::from_millis(40))
                .is_some()
        );
    }
}
