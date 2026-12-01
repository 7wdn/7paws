//! GPUI shell: owns the process main event loop (ADR-N6).
//!
//! The settings window itself is Phase 3; the Phase 0 spike only needs the
//! application loop so native windows and worker threads can be created on the
//! same main thread that pumps Win32 / AppKit events.

#![forbid(unsafe_code)]

pub use gpui_kit;

/// Starts the GPUI application loop on the calling (main) thread.
///
/// `on_ready` runs once the application is fully launched. Create native
/// windows and spawn worker threads from there; the loop returns when the
/// application quits (a `WM_QUIT` posted to the main thread also ends it).
pub fn run<F>(on_ready: F)
where
    F: FnOnce(&mut gpui_kit::App) + 'static,
{
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        on_ready(cx);
    });
}
