use crate::config::{save_settings, ui_language, AppSettings};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager};

struct TrayLabels {
    show_pet: &'static str,
    lock_through: &'static str,
    settings: &'static str,
    quit: &'static str,
}

fn tray_labels(language: &str) -> TrayLabels {
    match language {
        "zh-CN" => TrayLabels {
            show_pet: "显示小猫",
            lock_through: "锁定鼠标穿透（Alt 解锁）",
            settings: "设置…",
            quit: "退出",
        },
        "zh-TW" => TrayLabels {
            show_pet: "顯示小貓",
            lock_through: "鎖定滑鼠穿透（Alt 解鎖）",
            settings: "設定…",
            quit: "結束",
        },
        _ => TrayLabels {
            show_pet: "Show pet",
            lock_through: "Lock mouse pass-through (Alt unlocks)",
            settings: "Settings…",
            quit: "Quit",
        },
    }
}

fn toggle_window(app: &AppHandle) -> bool {
    let visible = !crate::main_window_is_visible(app);
    crate::set_main_window_visible(app, visible);
    if !visible {
        if let Some(settings) = app.get_webview_window("settings") {
            let _ = settings.hide();
        }
    }
    visible
}

pub fn setup_tray(app: &AppHandle, settings: Arc<Mutex<AppSettings>>) -> tauri::Result<()> {
    let initial_visible = crate::main_window_is_visible(app);
    let (initial_locked, initial_show_tray, initial_language) = settings
        .lock()
        .map(|s| (s.click_through_locked, s.show_tray_icon, ui_language(&s)))
        .unwrap_or((false, true, crate::config::system_ui_language()));
    let labels = tray_labels(initial_language);
    let show_pet = CheckMenuItem::with_id(
        app,
        "toggle_show",
        labels.show_pet,
        true,
        initial_visible,
        None::<&str>,
    )?;
    let lock_through = CheckMenuItem::with_id(
        app,
        "toggle_lock_through",
        labels.lock_through,
        true,
        initial_locked,
        None::<&str>,
    )?;
    let open_menu = MenuItem::with_id(app, "open_menu", labels.settings, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[&show_pet, &lock_through, &open_menu, &sep, &quit],
    )?;
    let icon = Image::from_bytes(include_bytes!("../icons/tray-icon.png"))?;

    let sync_app = app.clone();
    let sync_lock = lock_through.clone();
    let sync_show = show_pet.clone();
    let sync_open = open_menu.clone();
    let sync_quit = quit.clone();
    app.listen("cat-settings", move |event| {
        if let Ok(s) = serde_json::from_str::<AppSettings>(event.payload()) {
            let _ = sync_lock.set_checked(s.click_through_locked);
            if let Some(tray) = sync_app.tray_by_id("cat-tray") {
                let _ = tray.set_visible(s.show_tray_icon);
            }
            let labels = tray_labels(ui_language(&s));
            let _ = sync_show.set_text(labels.show_pet);
            let _ = sync_lock.set_text(labels.lock_through);
            let _ = sync_open.set_text(labels.settings);
            let _ = sync_quit.set_text(labels.quit);
        }
    });

    let tray_settings = settings.clone();
    let event_lock = lock_through.clone();
    let icon_show = show_pet.clone();
    let event_show = show_pet.clone();
    let tray = TrayIconBuilder::with_id("cat-tray")
        .icon(icon)
        .tooltip("7paws")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let visible = toggle_window(tray.app_handle());
                let _ = icon_show.set_checked(visible);
            }
        })
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "toggle_show" => {
                let visible = toggle_window(app);
                let _ = event_show.set_checked(visible);
            }
            "toggle_lock_through" => {
                let mut s = tray_settings.lock().unwrap();
                s.click_through_locked = !s.click_through_locked;
                let locked = s.click_through_locked;
                save_settings(&s);
                let out = s.clone();
                drop(s);
                let _ = event_lock.set_checked(locked);
                let _ = app.emit("cat-settings", out);
            }
            "open_menu" => crate::show_settings_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    if !initial_show_tray {
        let _ = tray.set_visible(false);
    }

    Ok(())
}
