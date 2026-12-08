#![forbid(unsafe_code)]
#![recursion_limit = "512"]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod controls;
mod mcp_config;
mod panel;
mod photo;
mod theme;
mod updates;

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use gpui_kit::{
    AppContext, Bounds, DisplayId, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, px, size,
};
use panel::SettingsPanel;
use sevenpaws_ui_protocol::{SETTINGS_SIZE, SettingsPlacement, StartupPolicy};

struct Launch {
    path: PathBuf,
    action_pipe: bool,
    startup_policy: StartupPolicy,
    placement: Option<SettingsPlacement>,
}

fn launch_args(args: impl Iterator<Item = OsString>) -> Option<Launch> {
    let mut args = args.peekable();
    if args.next()?.as_os_str() != "--settings" {
        return None;
    }
    let path = args.next()?;
    if path.is_empty() {
        return None;
    }
    let action_pipe = args.next_if(|flag| flag == "--action-pipe").is_some();
    let startup_policy = if args.next_if(|flag| flag == "--startup-policy").is_some() {
        StartupPolicy::parse(args.next()?.to_str()?)?
    } else {
        StartupPolicy::Isolated
    };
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
    Some(Launch {
        path: path.into(),
        action_pipe,
        startup_policy,
        placement,
    })
}

fn main() -> ExitCode {
    let Some(Launch {
        path,
        action_pipe,
        startup_policy,
        placement,
    }) = launch_args(std::env::args_os().skip(1))
    else {
        eprintln!(
            "Usage: 7paws-settings --settings <path> [--action-pipe] [--startup-policy isolated|standard|elevated] [--placement <display> <x> <y>]"
        );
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
            window_background: WindowBackgroundAppearance::Transparent,
            display_id,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        if let Err(err) = gpui_kit::open_window(options, cx, |window, cx| {
            #[cfg(windows)]
            window.on_next_frame(|_, _| {
                sevenpaws_platform::configure_settings_popup(std::process::id());
            });
            cx.new(|cx| SettingsPanel::new(path, action_pipe, startup_policy, window, cx))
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
    fn startup_policy_is_explicit_and_defaults_to_isolated() {
        let launch =
            launch_args(["--settings", "test.json"].into_iter().map(OsString::from)).unwrap();
        assert_eq!(launch.startup_policy, StartupPolicy::Isolated);
        for (value, policy) in [
            ("isolated", StartupPolicy::Isolated),
            ("standard", StartupPolicy::Standard),
            ("elevated", StartupPolicy::Elevated),
        ] {
            let launch = launch_args(
                [
                    "--settings",
                    "test.json",
                    "--action-pipe",
                    "--startup-policy",
                    value,
                ]
                .into_iter()
                .map(OsString::from),
            )
            .unwrap();
            assert_eq!(launch.startup_policy, policy);
        }
        assert!(
            launch_args(
                ["--settings", "test.json", "--startup-policy", "invalid"]
                    .into_iter()
                    .map(OsString::from)
            )
            .is_none()
        );
    }

    #[test]
    fn launch_args_keep_the_path_and_signed_monitor_coordinates() {
        let launch = launch_args(
            [
                "--settings",
                "test config.json",
                "--action-pipe",
                "--placement",
                "65543",
                "-936.8",
                "12",
            ]
            .into_iter()
            .map(OsString::from),
        )
        .unwrap();
        assert_eq!(launch.path, PathBuf::from("test config.json"));
        assert!(launch.action_pipe);
        let placement = launch.placement.unwrap();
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
            .placement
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
