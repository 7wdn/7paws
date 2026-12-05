//! Platform window and OS integration for the pet overlay.
//!
//! Phase 0 spike: Win32 layered overlay window plus an `UpdateLayeredWindow`
//! presenter. macOS is deferred (ADR-N10) and keeps a compiling stub.

pub mod head_pick;

/// Native caption identifying the settings helper's top-level window.
/// The localized settings captions are also recognized on Windows.
pub const SETTINGS_WINDOW_TITLE: &str = "7paws Settings";

#[cfg(windows)]
mod event_loop;
#[cfg(windows)]
mod reminder_bubble;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
mod tray_icon;
#[cfg(windows)]
pub use event_loop::{LoopTick, run_desktop_loop, set_panel_retry};
#[cfg(windows)]
pub use reminder_bubble::{close_reminder_bubble, show_reminder_bubble};
#[cfg(windows)]
mod windows_impl;
#[cfg(windows)]
pub use windows_impl::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;
