use sevenpaws_config::{
    self as config, AppSettings, WindowPosition,
    cats::{self, CustomCat},
};
use sevenpaws_platform::{self as platform, OverlayEvent, OverlayWindow, TrayCommand, TrayLabels};
use sevenpaws_ui_protocol::{SettingsAction, StartupPolicy};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::SystemTime;

#[derive(Clone)]
pub(super) struct SceneSettings {
    pub settings: AppSettings,
    pub cat: Option<CustomCat>,
}

#[derive(Default)]
struct CatsFile {
    stamp: Option<(SystemTime, u64)>,
}

impl CatsFile {
    fn changed(&mut self, path: &Path) -> Option<Vec<CustomCat>> {
        let stamp = match cats::path(path).metadata() {
            Ok(meta) => Some((meta.modified().ok()?, meta.len())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        if self.stamp == stamp {
            return None;
        }
        let next = cats::load(path).ok()?;
        self.stamp = stamp;
        Some(next)
    }
}

fn startup_policy(args: &[String]) -> StartupPolicy {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--preview" | "--settings" | "--seconds"))
    {
        StartupPolicy::Isolated
    } else if platform::startup::is_elevated() {
        StartupPolicy::Elevated
    } else {
        StartupPolicy::Standard
    }
}

struct SettingsFile {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    _temporary: Option<tempfile::TempDir>,
}

impl SettingsFile {
    fn open(args: &[String], installed: &Path) -> io::Result<(Self, AppSettings)> {
        let custom = super::parse_value(args, "--settings");
        let preview = args.iter().any(|a| a == "--preview");
        let temporary = (preview && custom.is_none())
            .then(tempfile::tempdir)
            .transpose()?;
        let path = match (&temporary, custom) {
            (Some(dir), _) => dir.path().join("settings.json"),
            (None, Some(path)) => std::path::absolute(path)?,
            (None, None) => installed.to_owned(),
        };
        let layout = super::parse_value(args, "--layout")
            .and_then(|s| sevenpaws_render::layout::LayoutId::parse(&s));
        let coat = super::parse_value(args, "--coat");
        let scale = super::parse_value(args, "--scale").and_then(|s| s.parse().ok());
        let privacy = args.iter().any(|a| a == "--privacy");
        let overrides = layout.is_some() || coat.is_some() || scale.is_some() || privacy;
        let apply = |s: &mut AppSettings| {
            if let Some(v) = layout {
                s.keyboard_layout = v.id().into();
            }
            if let Some(v) = coat {
                s.coat = v;
            }
            if let Some(v) = scale {
                s.scale = v;
            }
            if privacy {
                s.privacy_mode = true;
            }
        };
        let settings = if temporary.is_some() {
            let mut s = if args.iter().any(|a| a == "--use-settings") {
                config::load(installed)
            } else {
                AppSettings::default()
            };
            apply(&mut s);
            s.normalize();
            config::save(&path, &s)?;
            if args.iter().any(|arg| arg == "--use-settings") {
                let custom_cats = cats::load(installed)?;
                cats::save(&path, &custom_cats)?;
            }
            s
        } else {
            match config::try_load(&path) {
                Ok(s) if !overrides => s,
                Ok(_) => config::update(&path, apply)?,
                Err(err) if err.kind() == io::ErrorKind::NotFound => config::update(&path, apply)?,
                Err(err) => {
                    eprintln!("[7paws] cannot read settings; keeping the original file: {err}");
                    let mut s = AppSettings::default();
                    apply(&mut s);
                    s.normalize();
                    s
                }
            }
        };
        Ok((
            Self {
                path,
                stamp: None,
                _temporary: temporary,
            },
            settings,
        ))
    }

    fn changed(&mut self) -> Option<AppSettings> {
        let meta = self.path.metadata().ok()?;
        let stamp = (meta.modified().ok()?, meta.len());
        if self.stamp == Some(stamp) {
            return None;
        }
        let settings = config::try_load(&self.path).ok()?;
        self.stamp = Some(stamp);
        Some(settings)
    }
}

pub(super) fn dimensions(s: &AppSettings) -> (u32, u32) {
    let (w, h) = match s.keyboard_layout.as_str() {
        "98" => (650., 520.),
        "104" => (740., 520.),
        _ => (660., 480.),
    };
    #[cfg(target_os = "macos")]
    let pixel_scale = platform::desktop_scale();
    #[cfg(not(target_os = "macos"))]
    let pixel_scale = 1.0;
    (
        (w * s.scale * pixel_scale).round() as u32,
        (h * s.scale * pixel_scale).round() as u32,
    )
}

fn labels(setting: &str) -> TrayLabels {
    let (visible, locked, settings, quit) = match config::ui_language(setting) {
        "zh-CN" => ("显示小猫", "锁定鼠标穿透（Alt 解锁）", "设置…", "退出"),
        "zh-TW" => ("顯示小貓", "鎖定滑鼠穿透（Alt 解鎖）", "設定…", "結束"),
        _ => (
            "Show pet",
            "Lock mouse pass-through (Alt unlocks)",
            "Settings…",
            "Quit",
        ),
    };
    TrayLabels {
        tip: "7paws".into(),
        toggle_visible: visible.into(),
        toggle_click_through: if cfg!(target_os = "macos") {
            locked.replace("Alt", "Option")
        } else {
            locked.into()
        },
        open_settings: settings.into(),
        quit: quit.into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelRetry {
    Open,
    Close,
}

struct SettingsWindow {
    child: Option<Child>,
    retry: Option<PanelRetry>,
    actions: mpsc::Sender<SettingsAction>,
    startup_policy: StartupPolicy,
}

impl SettingsWindow {
    fn open(&mut self, pet: OverlayWindow, path: &Path) -> io::Result<()> {
        self.reap()?;
        if let Some(child) = &self.child {
            self.set_retry(
                pet,
                (!platform::focus_settings_window(child.id())).then_some(PanelRetry::Open),
            );
            Ok(())
        } else {
            self.set_retry(pet, None);
            self.start(pet, path)
        }
    }

    fn start(&mut self, pet: OverlayWindow, path: &Path) -> io::Result<()> {
        let helper = settings_helper(&std::env::current_exe()?);
        let mut cmd = Command::new(&helper);
        cmd.arg("--settings")
            .arg(path)
            .arg("--action-pipe")
            .arg("--startup-policy")
            .arg(self.startup_policy.flag())
            .stdout(Stdio::piped());
        if let Some(p) = platform::settings_placement(pet) {
            cmd.arg("--placement")
                .args([p.display.to_string(), p.x.to_string(), p.y.to_string()]);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", helper.display())))?;
        #[cfg(target_os = "macos")]
        platform::register_settings_process(child.id());
        let pipe = child.stdout.take().unwrap();
        self.child = Some(child);
        let actions = self.actions.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(pipe.take(128)).read_line(&mut line).is_ok()
                && let Some(action) = SettingsAction::parse(line.trim_end_matches(['\r', '\n']))
                && actions.send(action).is_ok()
            {
                platform::wake_desktop(pet);
            }
        });
        Ok(())
    }

    fn reap(&mut self) -> io::Result<()> {
        if let Some(child) = &mut self.child
            && child.try_wait()?.is_some()
        {
            self.child = None;
        }
        Ok(())
    }

    fn close(&mut self, pet: OverlayWindow) -> io::Result<()> {
        self.reap()?;
        let retry = self
            .child
            .as_ref()
            .filter(|child| !platform::close_settings_window(child.id()))
            .map(|_| PanelRetry::Close);
        self.set_retry(pet, retry);
        Ok(())
    }

    fn set_retry(&mut self, pet: OverlayWindow, retry: Option<PanelRetry>) {
        if self.retry.is_some() != retry.is_some() {
            platform::set_panel_retry(pet, retry.is_some());
        }
        self.retry = retry;
    }

    fn retry(&mut self, pet: OverlayWindow, path: &Path) -> io::Result<()> {
        match self.retry {
            Some(PanelRetry::Open) => self.open(pet, path)?,
            Some(PanelRetry::Close) => self.close(pet)?,
            None => {}
        }
        Ok(())
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Desktop {
    window: OverlayWindow,
    file: SettingsFile,
    current: AppSettings,
    panel: SettingsWindow,
    privacy: Arc<AtomicBool>,
    render: mpsc::Sender<SceneSettings>,
    cats: Vec<CustomCat>,
    cat_file: CatsFile,
    launch_args: Vec<String>,
    restarting: bool,
    restarted: mpsc::Sender<Result<bool, String>>,
    commands: mpsc::Sender<TrayCommand>,
    position: Option<(i32, i32)>,
    reminder: sevenpaws_reminder::Scheduler,
    speech: sevenpaws_reminder::Speech,
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    platform::initialize_desktop_scale()?;
    let policy = startup_policy(args);
    let _guard = if policy != StartupPolicy::Isolated {
        let Some(guard) = platform::startup::acquire_instance()? else {
            return Ok(());
        };
        config::migrate_legacy_settings(&config::config_path()).map_err(|e| e.to_string())?;
        Some(guard)
    } else {
        None
    };
    let (file, mut settings) =
        SettingsFile::open(args, &config::config_path()).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if policy == StartupPolicy::Standard && settings.run_as_admin {
        match platform::startup::request_admin(args) {
            Ok(true) => return Ok(()),
            Ok(false) => platform::startup::show_admin_restart_feedback(
                config::ui_language(&settings.language),
                None,
            ),
            Err(err) => {
                eprintln!("[7paws] could not restart as administrator: {err}");
                platform::startup::show_admin_restart_feedback(
                    config::ui_language(&settings.language),
                    Some(&err),
                );
            }
        }
    }
    if policy != StartupPolicy::Isolated && settings.autostart {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if let Err(err) = platform::startup::set_autostart(true, &exe) {
            eprintln!("[7paws] cannot register autostart: {err}");
        }
    }
    let custom_cats = cats::load(&file.path).unwrap_or_else(|err| {
        eprintln!("[7paws] cannot read custom cats: {err}");
        Vec::new()
    });
    cats::resolve(&mut settings, &custom_cats);
    let scene = SceneSettings {
        cat: custom_cats
            .iter()
            .find(|cat| cat.id == settings.coat)
            .cloned(),
        settings: settings.clone(),
    };
    let (w, h) = dimensions(&settings);
    let window = platform::create_overlay(w, h, settings.x.zip(settings.y))?;
    #[cfg(target_os = "macos")]
    {
        sevenpaws_input::set_cursor_scale(f64::from(platform::window_scale(window)));
        if policy != StartupPolicy::Isolated {
            sevenpaws_input::request_permissions();
        }
    }
    let privacy = Arc::new(AtomicBool::new(settings.privacy_mode));
    let input = sevenpaws_input::start(Arc::clone(&privacy))?;
    let running = Arc::new(AtomicBool::new(true));
    let petting = Arc::new(Mutex::new(super::petting::Petting::default()));
    let (tx, events) = mpsc::channel();
    platform::set_event_sink(tx);
    let (commands, tray) = mpsc::channel();
    let (panel_actions, panel_requests) = mpsc::channel();
    let (render, changes) = mpsc::channel();
    let (restarted, restart_results) = mpsc::channel();
    let mut desktop = Desktop {
        window,
        file,
        current: settings.clone(),
        position: settings.x.zip(settings.y),
        panel: SettingsWindow {
            child: None,
            retry: None,
            actions: panel_actions,
            startup_policy: policy,
        },
        privacy,
        commands,
        render,
        cats: custom_cats,
        cat_file: CatsFile::default(),
        launch_args: args.to_vec(),
        restarting: false,
        restarted,
        reminder: sevenpaws_reminder::Scheduler::default(),
        speech: sevenpaws_reminder::Speech::default(),
    };
    desktop.configure_reminder();
    #[cfg(target_os = "macos")]
    desktop.sync_input_permissions();
    platform::set_click_through_locked(window, settings.click_through_locked);
    platform::set_always_on_top(window, settings.always_on_top);
    if settings.show_tray_icon {
        desktop.add_tray();
    }
    let seconds = super::parse_seconds(args).unwrap_or(if args.iter().any(|s| s == "--preview") {
        10
    } else {
        0
    });
    if seconds > 0 {
        platform::close_after(window, seconds);
    }
    println!("[7paws] overlay created ({w}x{h})");
    super::log_rss("after overlay");
    let live = Arc::clone(&running);
    let touching = Arc::clone(&petting);
    #[cfg(target_os = "macos")]
    let layer = platform::metal_layer(window)?;
    let renderer = std::thread::spawn(move || {
        if std::env::var_os("SEVENPAWS_NO_RENDER").is_none() {
            super::render_loop(
                window,
                #[cfg(target_os = "macos")]
                layer,
                &live,
                input,
                touching,
                scene,
                changes,
            );
        }
    });
    let result = platform::run_desktop_loop(window, |tick| {
        for event in events.try_iter() {
            match event {
                OverlayEvent::Pet { side, at } => petting.lock().unwrap().event(side, at),
                OverlayEvent::DragEnd { .. } => desktop.save_position(),
                OverlayEvent::OpenSettings => desktop.command(TrayCommand::OpenSettings),
                OverlayEvent::CloseSettings => {
                    if let Err(err) = desktop.panel.close(window) {
                        eprintln!("[7paws] cannot close settings: {err}");
                    }
                }
            }
        }
        for cmd in tray.try_iter() {
            desktop.command(cmd);
        }
        for action in panel_requests.try_iter() {
            desktop.panel_action(action);
        }
        for result in restart_results.try_iter() {
            desktop.restarting = false;
            match result {
                Ok(true) => platform::close(window),
                Ok(false) => platform::startup::show_admin_restart_feedback(
                    config::ui_language(&desktop.current.language),
                    None,
                ),
                Err(err) => platform::startup::show_admin_restart_feedback(
                    config::ui_language(&desktop.current.language),
                    Some(&err),
                ),
            }
        }
        match tick {
            platform::LoopTick::Settings => {
                #[cfg(target_os = "macos")]
                desktop.sync_input_permissions();
                desktop.reload_cats();
                if let Some(s) = desktop.file.changed() {
                    desktop.adopt(s);
                }
                if let Err(err) = desktop.panel.reap() {
                    eprintln!("[7paws] cannot check settings process: {err}");
                }
                if let Some(text) = desktop.reminder.poll(std::time::Instant::now()) {
                    if desktop.current.reminder_text_enabled
                        && let Err(err) = platform::show_reminder_bubble(window, text)
                    {
                        eprintln!("[7paws] could not show reminder: {err}");
                    }
                    desktop
                        .speech
                        .say(text, config::ui_language(&desktop.current.language));
                }
            }
            platform::LoopTick::PanelRetry => {
                if let Err(err) = desktop.panel.retry(window, &desktop.file.path) {
                    desktop.panel.set_retry(window, None);
                    eprintln!("[7paws] cannot retry settings window action: {err}");
                }
            }
            platform::LoopTick::Position => desktop.save_position(),
            platform::LoopTick::Message => {}
        }
    });
    running.store(false, Ordering::Release);
    platform::close_reminder_bubble();
    let joined = renderer.join();
    #[cfg(target_os = "macos")]
    platform::finish_desktop();
    joined.map_err(|_| "render thread panicked".to_string())?;
    drop(desktop.panel);
    println!("[7paws] pet closed");
    result
}

fn settings_helper(executable: &Path) -> PathBuf {
    executable.with_file_name(if cfg!(windows) {
        "7paws-settings.exe"
    } else {
        "7paws-settings"
    })
}

impl Desktop {
    #[cfg(target_os = "macos")]
    fn sync_input_permissions(&self) {
        sevenpaws_input::set_cursor_scale(f64::from(platform::window_scale(self.window)));
        let status = sevenpaws_input::permission_status();
        let hint = if status.accessibility && status.input_monitoring && status.tap_active {
            None
        } else {
            Some(match config::ui_language(&self.current.language) {
                "zh-CN" => "请在设置中启用辅助功能与输入监控，让小猫响应键鼠。",
                "zh-TW" => "請在設定中啟用輔助使用與輸入監控，讓小貓回應鍵鼠。",
                _ => {
                    "Enable Accessibility and Input Monitoring in settings for keyboard and mouse reactions."
                }
            })
        };
        platform::set_input_permission_hint(self.window, hint);
    }

    fn scene(&self) -> SceneSettings {
        SceneSettings {
            settings: self.current.clone(),
            cat: self
                .cats
                .iter()
                .find(|cat| cat.id == self.current.coat)
                .cloned(),
        }
    }

    fn reload_cats(&mut self) {
        if let Some(cats) = self.cat_file.changed(&self.file.path)
            && cats != self.cats
        {
            self.cats = cats;
            let next = config::try_load(&self.file.path).unwrap_or_else(|_| self.current.clone());
            self.adopt(next);
            let _ = self.render.send(self.scene());
        }
    }

    fn add_tray(&self) {
        let commands = self.commands.clone();
        platform::tray_add(
            self.window,
            labels(&self.current.language),
            platform::is_visible(self.window),
            self.current.click_through_locked,
            Box::new(move |cmd| {
                let _ = commands.send(cmd);
            }),
        );
    }

    fn adopt(&mut self, mut next: AppSettings) {
        // External writers may supply coordinates, but a running pet owns its position.
        (next.x, next.y) = (self.current.x, self.current.y);
        cats::resolve(&mut next, &self.cats);
        if next.autostart != self.current.autostart
            && self.panel.startup_policy != StartupPolicy::Isolated
        {
            let result = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| platform::startup::set_autostart(next.autostart, &exe));
            if let Err(err) = result {
                next.autostart = self.current.autostart;
                let _ = config::update(&self.file.path, |s| s.autostart = next.autostart);
                platform::startup::show_error(config::ui_language(&next.language), &err);
            }
        }
        if self.current == next {
            return;
        }
        let old = std::mem::replace(&mut self.current, next);
        let s = &self.current;
        if s.always_on_top != old.always_on_top {
            platform::set_always_on_top(self.window, s.always_on_top);
        }
        if s.click_through_locked != old.click_through_locked {
            platform::set_click_through_locked(self.window, s.click_through_locked);
        }
        self.privacy.store(s.privacy_mode, Ordering::Release);
        if dimensions(s) != dimensions(&old) {
            let (w, h) = dimensions(s);
            platform::resize_overlay(self.window, w, h);
        }
        if s.show_tray_icon != old.show_tray_icon {
            if s.show_tray_icon {
                self.add_tray();
            } else {
                if !platform::is_visible(self.window) {
                    platform::show(self.window);
                }
                platform::tray_remove(self.window);
            }
        } else if s.show_tray_icon && s.language != old.language {
            platform::tray_set_labels(self.window, labels(&s.language));
        }
        platform::tray_set_state(platform::is_visible(self.window), s.click_through_locked);
        let _ = self.render.send(self.scene());
        self.configure_reminder();
    }

    fn command(&mut self, cmd: TrayCommand) {
        match cmd {
            TrayCommand::OpenSettings => {
                if let Err(e) = self.panel.open(self.window, &self.file.path) {
                    eprintln!("[7paws] cannot open settings: {e}");
                }
            }
            TrayCommand::Quit => platform::close(self.window),
            TrayCommand::ToggleVisible => {
                let visible = platform::is_visible(self.window);
                if visible {
                    platform::close_reminder_bubble();
                    platform::hide(self.window);
                } else {
                    platform::show(self.window);
                }
                platform::tray_set_state(!visible, self.current.click_through_locked);
            }
            TrayCommand::ToggleClickThrough => match config::update(&self.file.path, |s| {
                s.click_through_locked = !s.click_through_locked
            }) {
                Ok(s) => self.adopt(s),
                Err(e) => eprintln!("[7paws] cannot save click-through setting: {e}"),
            },
        }
    }

    fn save_position(&mut self) {
        if !platform::is_visible(self.window) {
            return;
        }
        if let Some(position) = platform::window_position(self.window)
            && self.position != Some(position)
        {
            let _ = self.persist_position(position);
        }
    }

    fn persist_position(&mut self, (x, y): (i32, i32)) -> io::Result<()> {
        config::save_window_position(&self.file.path, WindowPosition { x, y })?;
        self.position = Some((x, y));
        (self.current.x, self.current.y) = (Some(x), Some(y));
        Ok(())
    }

    fn configure_reminder(&mut self) {
        let s = &self.current;
        self.reminder.configure(
            s.reminder_enabled,
            &s.reminder_text,
            s.reminder_interval_minutes,
            std::time::Instant::now(),
        );
        if !s.reminder_enabled || !s.reminder_text_enabled {
            platform::close_reminder_bubble();
        }
    }

    fn panel_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::ResetPosition => {
                let result = platform::reset_overlay_position(self.window).and_then(|position| {
                    self.persist_position(position)
                        .map_err(|err| err.to_string())
                });
                if let Err(err) = result {
                    eprintln!("[7paws] cannot reset position: {err}");
                }
            }
            SettingsAction::Quit => self.command(TrayCommand::Quit),
            SettingsAction::InputPermissions => {
                #[cfg(target_os = "macos")]
                {
                    sevenpaws_input::request_permissions();
                    if let Err(err) = sevenpaws_input::open_permission_settings() {
                        eprintln!("[7paws] cannot open permission settings: {err}");
                    }
                    self.sync_input_permissions();
                }
            }
            #[cfg(windows)]
            SettingsAction::CreateDesktopShortcut => {
                match platform::startup::create_desktop_shortcut() {
                    Ok(()) => platform::startup::show_info(
                        match config::ui_language(&self.current.language) {
                            "zh-CN" => "桌面快捷方式已创建。",
                            "zh-TW" => "桌面捷徑已建立。",
                            _ => "Desktop shortcut created.",
                        },
                    ),
                    Err(err) => platform::startup::show_shortcut_error(
                        config::ui_language(&self.current.language),
                        &err,
                    ),
                }
            }
            SettingsAction::RestartAsAdmin => {
                if self.panel.startup_policy != StartupPolicy::Standard || self.restarting {
                    return;
                }
                self.save_position();
                self.restarting = true;
                let args = self.launch_args.clone();
                let tx = self.restarted.clone();
                let window = self.window;
                std::thread::spawn(move || {
                    let _ = tx.send(platform::startup::request_admin(&args));
                    platform::wake_desktop(window);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_and_explicit_paths_never_apply_startup_preferences() {
        for args in [
            vec!["--preview"],
            vec!["--settings", "test.json"],
            vec!["--seconds", "2"],
        ] {
            let args = args.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert_eq!(startup_policy(&args), StartupPolicy::Isolated);
        }
    }

    #[test]
    fn cat_watcher_keeps_partial_files_and_accepts_same_id_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut cat = CustomCat::default();
        cat.normalize();
        cats::save(&path, &[cat.clone()]).unwrap();
        let mut watcher = CatsFile::default();
        assert_eq!(watcher.changed(&path).unwrap()[0], cat);
        assert!(watcher.changed(&path).is_none());
        std::fs::write(cats::path(&path), "{").unwrap();
        assert!(watcher.changed(&path).is_none());
        cat.eye2 = "#abcdef".into();
        cats::save(&path, &[cat.clone()]).unwrap();
        assert_eq!(watcher.changed(&path).unwrap()[0], cat);
        assert!(watcher.changed(&path).is_none());
    }

    #[test]
    fn read_only_preview_never_writes_the_installed_settings() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("settings.json");
        config::update(&installed, |s| s.coat = "calico".into()).unwrap();
        let original = std::fs::read(&installed).unwrap();
        let (mut file, s) =
            SettingsFile::open(&["--preview".into(), "--use-settings".into()], &installed).unwrap();
        assert_ne!(file.path, installed);
        assert_eq!(s.coat, "calico");
        config::update(&file.path, |s| s.opacity = 0.4).unwrap();
        assert_eq!(file.changed().unwrap().opacity, 0.4);
        assert!(file.changed().is_none());
        let preview = file.path.clone();
        drop(file);
        assert!(!preview.exists());
        assert_eq!(std::fs::read(&installed).unwrap(), original);
    }

    #[test]
    fn watcher_skips_a_partial_file_then_accepts_the_repair() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("my settings.json");
        let (mut file, _) = SettingsFile::open(
            &[
                "--preview".into(),
                "--settings".into(),
                path.to_str().unwrap().into(),
            ],
            &dir.path().join("installed.json"),
        )
        .unwrap();
        assert!(file.changed().is_some());
        std::fs::write(&path, "{").unwrap();
        assert!(file.changed().is_none());
        std::fs::write(&path, r#"{"scale":0.8,"keyboardLayout":"104"}"#).unwrap();
        let next = file.changed().unwrap();
        assert_eq!(dimensions(&next), (592, 416));
        assert!(file.changed().is_none());
    }

    #[test]
    fn tray_language_tracks_the_selection() {
        assert_eq!(labels("en").open_settings, "Settings…");
        assert_eq!(labels("zh-TW").open_settings, "設定…");
        assert_eq!(labels("zh-CN").open_settings, "设置…");
    }
}
