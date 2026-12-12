//! Platform window and OS integration for the pet overlay.
//!
//! Win32 and AppKit overlays with shared interaction contracts.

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
#[cfg(any(windows, target_os = "macos"))]
mod tray_icon;
#[cfg(windows)]
pub use event_loop::{LoopTick, run_desktop_loop, set_panel_retry};
#[cfg(windows)]
pub use reminder_bubble::{close_reminder_bubble, show_reminder_bubble};
#[cfg(windows)]
mod windows_impl;
#[cfg(windows)]
pub use windows_impl::*;

#[cfg(target_os = "macos")]
mod macos_impl;
#[cfg(target_os = "macos")]
pub use macos_impl::*;
#[cfg(target_os = "macos")]
#[path = "macos_startup.rs"]
pub mod startup;

#[cfg(any(target_os = "macos", test))]
mod macos_geometry;
#[cfg(any(target_os = "macos", test))]
mod macos_schedule;

#[cfg(not(any(windows, target_os = "macos")))]
mod stub;
#[cfg(not(any(windows, target_os = "macos")))]
pub use stub::*;
