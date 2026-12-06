//! Native keyboard and mouse input with Windows Raw Input, cursor fallback, and filtering.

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
