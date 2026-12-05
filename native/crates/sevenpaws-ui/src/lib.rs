//! GPUI application loop for the standalone settings binary.

#![forbid(unsafe_code)]

pub use gpui_kit;

gpui_kit::assets::icon_assets!(
    SettingsIcons,
    [X, ChevronDown, Plus, Github, RefreshCw, Monitor, Sun, Moon]
);

/// Starts the GPUI application loop on the calling (main) thread.
///
/// `on_ready` runs once the application is fully launched. Create native
/// windows and spawn worker threads from there; the loop returns when the
/// application quits (a `WM_QUIT` posted to the main thread also ends it).
pub fn run<F>(on_ready: F)
where
    F: FnOnce(&mut gpui_kit::App) + 'static,
{
    gpui_kit::application()
        .with_assets(SettingsIcons)
        .run(move |cx| {
            gpui_kit::init(cx);
            on_ready(cx);
        });
}
