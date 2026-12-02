//! Platform window and OS integration for the pet overlay.
//!
//! Phase 0 spike: Win32 layered overlay window plus an `UpdateLayeredWindow`
//! presenter. macOS is deferred (ADR-N10) and keeps a compiling stub.

#[cfg(windows)]
mod tray_icon;
#[cfg(windows)]
mod windows_impl;
#[cfg(windows)]
pub use windows_impl::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;
