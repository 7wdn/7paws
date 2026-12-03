#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod controls;
mod panel;
mod theme;

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use gpui_kit::{
    AppContext, Bounds, DisplayId, WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use panel::SettingsPanel;
use sevenpaws_ui_protocol::{SETTINGS_SIZE, SettingsPlacement};

fn launch_args(
    mut args: impl Iterator<Item = OsString>,
) -> Option<(PathBuf, Option<SettingsPlacement>)> {
    if args.next()?.as_os_str() != "--settings" {
        return None;
    }
    let path = args.next()?;
    if path.is_empty() {
        return None;
    }
    let placement = match args.next() {
        None => None,
        Some(flag) if flag == "--placement" => {
            let display = args.next()?.to_str()?.parse().ok()?;
            let x: f32 = args.next()?.to_str()?.parse().ok()?;
            let y: f32 = args.next()?.to_str()?.parse().ok()?;
            if !x.is_finite() || !y.is_finite() || args.next().is_some() {
                return None;
            }
            Some(SettingsPlacement { display, x, y })
        }
        Some(_) => return None,
    };
    Some((path.into(), placement))
}

fn main() -> ExitCode {
    let Some((path, placement)) = launch_args(std::env::args_os().skip(1)) else {
        eprintln!("Usage: 7paws-settings --settings <path> [--placement <display> <x> <y>]");
        return ExitCode::from(2);
    };
    sevenpaws_ui::run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let panel_size = size(px(SETTINGS_SIZE.0 as f32), px(SETTINGS_SIZE.1 as f32));
        let (display_id, bounds) = match placement {
            Some(p) => (
                Some(DisplayId::new(p.display)),
                Bounds::new(point(px(p.x), px(p.y)), panel_size),
            ),
            None => (None, Bounds::centered(None, panel_size, cx)),
        };
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            display_id,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        if let Err(err) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| SettingsPanel::new(path, window, cx))
        }) {
            eprintln!("Could not open settings: {err}");
            cx.quit();
        }
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_keep_the_path_and_signed_monitor_coordinates() {
        let (path, placement) = launch_args(
            [
                "--settings",
                "test config.json",
                "--placement",
                "65543",
                "-936.8",
                "12",
            ]
            .into_iter()
            .map(OsString::from),
        )
        .unwrap();
        assert_eq!(path, PathBuf::from("test config.json"));
        let placement = placement.unwrap();
        assert_eq!(
            (placement.display, placement.x, placement.y),
            (65543, -936.8, 12.0)
        );
        assert!(
            launch_args(
                ["--settings", "settings.json"]
                    .into_iter()
                    .map(OsString::from)
            )
            .unwrap()
            .1
            .is_none()
        );
        assert!(
            launch_args(
                [
                    "--settings",
                    "settings.json",
                    "--placement",
                    "1",
                    "NaN",
                    "0"
                ]
                .into_iter()
                .map(OsString::from)
            )
            .is_none()
        );
    }
}
