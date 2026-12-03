//! Global keyboard and mouse hooks for the native pet.
//!
//! Phase 0 spike: WH_KEYBOARD_LL / WH_MOUSE_LL on Windows. The callback only
//! enqueues; repeat detection, privacy taps and mouse throttling run on a
//! consumer thread. Raw key codes never leave the process.

pub mod keymap;

#[cfg(windows)]
mod windows_impl;
#[cfg(windows)]
pub use windows_impl::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug)]
pub struct InputSample {
    pub event: InputEvent,
    pub at: std::time::Instant,
}

/// Events the pet reacts to. `code` is a DOM `KeyboardEvent.code`; in privacy
/// mode the direction comes from [`Tap`] instead and no key code is exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Key {
        code: &'static str,
        down: bool,
    },
    /// A privacy-mode tap: which hand typed, nothing more.
    Tap {
        left: bool,
    },
    /// Cursor position in screen pixels (throttled).
    MouseMoved {
        x: i32,
        y: i32,
    },
    MouseButton {
        button: MouseButton,
        down: bool,
    },
    MouseWheel {
        direction: i8,
    },
}
