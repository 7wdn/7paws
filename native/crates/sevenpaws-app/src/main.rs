//! 7paws native entry point (Phase 0 scaffold).

use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--mcp") {
        eprintln!("[7paws] --mcp is not implemented in the native scaffold yet (Phase 3)");
        std::process::exit(2);
    }

    #[cfg(windows)]
    {
        if args.iter().any(|arg| arg == "--preview") {
            run_spike(&args);
            return;
        }
        if let Some(path) = parse_value(&args, "--shot") {
            run_shot(path);
            return;
        }
    }

    #[cfg(not(windows))]
    let _ = &args;

    println!("[7paws] native scaffold: use `--preview` to run the Phase 0 spike (Windows only).");
}

#[cfg(windows)]
fn run_spike(args: &[String]) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    let seconds = parse_seconds(args).unwrap_or(10);
    let custom_settings = parse_value(args, "--settings").map(std::path::PathBuf::from);
    // A preview must never rewrite the installed app's settings, so it only
    // reads an explicitly chosen file (or the real one, read-only, when the
    // user asks for defaults).
    let settings_path = custom_settings
        .clone()
        .unwrap_or_else(sevenpaws_config::config_path);
    let read_settings = custom_settings.is_some() || args.iter().any(|arg| arg == "--use-settings");
    let mut settings = if read_settings {
        sevenpaws_config::load(&settings_path)
    } else {
        sevenpaws_config::AppSettings::default()
    };
    // Command-line overrides win over the file.
    if let Some(value) = parse_value(args, "--layout")
        && let Some(layout) = sevenpaws_render::layout::LayoutId::parse(&value)
    {
        settings.keyboard_layout = layout.id().to_string();
    }
    if let Some(coat) = parse_value(args, "--coat") {
        settings.coat = coat;
    }
    if let Some(scale) = parse_float("--scale") {
        settings.scale = scale;
    }
    settings.normalize();

    let layout =
        sevenpaws_render::layout::LayoutId::parse(&settings.keyboard_layout).unwrap_or_default();
    sevenpaws_render::layout::set_active(layout);
    if !sevenpaws_render::coat::set_active(&settings.coat) {
        eprintln!("[7paws] unknown coat {}, keeping tuxedo", settings.coat);
    }
    // Base window before scale: 65% = 660x480, 98-key = 650x520, 104 = 740x520.
    let (base_w, base_h) = match layout {
        sevenpaws_render::layout::LayoutId::K65 => (660.0, 480.0),
        sevenpaws_render::layout::LayoutId::K98 => (650.0, 520.0),
        sevenpaws_render::layout::LayoutId::K104 => (740.0, 520.0),
    };
    let (win_w, win_h) = (
        (base_w * settings.scale as f64) as u32,
        (base_h * settings.scale as f64) as u32,
    );
    let running = Arc::new(AtomicBool::new(true));
    let render_handle: Arc<Mutex<Option<std::thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let start_position = match (settings.x, settings.y) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };

    let privacy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        settings.privacy_mode || args.iter().any(|arg| arg == "--privacy"),
    ));
    let input_events = match sevenpaws_input::start(std::sync::Arc::clone(&privacy)) {
        Ok(receiver) => receiver,
        Err(err) => {
            eprintln!("[7paws] failed to start input hooks: {err}");
            std::process::exit(1);
        }
    };

    let settings = std::sync::Arc::new(Mutex::new(settings));
    let petting = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (event_sender, event_receiver) = std::sync::mpsc::channel();
    sevenpaws_platform::set_event_sink(event_sender);
    {
        let petting = std::sync::Arc::clone(&petting);
        std::thread::spawn(move || {
            use std::sync::atomic::Ordering;
            for event in event_receiver {
                if let sevenpaws_platform::OverlayEvent::Pet { pressed } = event {
                    petting.store(pressed, Ordering::Relaxed);
                }
                println!("[7paws] event: {event:?}");
            }
        });
    }

    {
        let render_running = Arc::clone(&running);
        let handle_slot = Arc::clone(&render_handle);
        let input_events = input_events;

        let window = match sevenpaws_platform::create_overlay(win_w, win_h, start_position) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("[7paws] failed to create overlay window: {err}");
                std::process::exit(1);
            }
        };
        println!(
            "[7paws] overlay created ({}x{}) on the win32 loop, auto-close in {seconds}s",
            window.width, window.height
        );
        log_rss("after overlay");

        if seconds > 0 {
            sevenpaws_platform::close_after(window, seconds);
        }
        if settings.lock().unwrap().always_on_top {
            sevenpaws_platform::start_topmost_guard(window);
        }

        // Tray: visible toggle, click-through toggle, settings, quit.
        {
            let tray_settings = Arc::clone(&settings);
            let tray_hwnd = window;
            let show_tray = settings.lock().unwrap().show_tray_icon;
            if show_tray {
                let labels = sevenpaws_platform::TrayLabels {
                    tip: "7paws".to_string(),
                    toggle_visible: toggle_visible_label(&tray_settings),
                    toggle_click_through: "锁定穿透".to_string(),
                    open_settings: "设置…".to_string(),
                    quit: "退出".to_string(),
                };
                let (visible, click_through) = {
                    let s = tray_settings.lock().unwrap();
                    (true, s.click_through_locked)
                };
                sevenpaws_platform::tray_add(
                    window,
                    labels,
                    visible,
                    click_through,
                    Box::new(move |command| match command {
                        sevenpaws_platform::TrayCommand::ToggleVisible => {
                            let visible = sevenpaws_platform::is_visible(tray_hwnd);
                            if visible {
                                sevenpaws_platform::hide(tray_hwnd);
                            } else {
                                sevenpaws_platform::show(tray_hwnd);
                            }
                            let now_visible = !visible;
                            sevenpaws_platform::tray_set_state(
                                now_visible,
                                tray_settings.lock().unwrap().click_through_locked,
                            );
                        }
                        sevenpaws_platform::TrayCommand::ToggleClickThrough => {
                            let locked = {
                                let mut s = tray_settings.lock().unwrap();
                                s.click_through_locked = !s.click_through_locked;
                                s.click_through_locked
                            };
                            let visible = sevenpaws_platform::is_visible(tray_hwnd);
                            sevenpaws_platform::tray_set_state(visible, locked);
                        }
                        sevenpaws_platform::TrayCommand::OpenSettings => {
                            println!("[7paws] settings window is Phase 3");
                        }
                        sevenpaws_platform::TrayCommand::Quit => {
                            sevenpaws_platform::close(tray_hwnd);
                        }
                    }),
                );
            }
        }

        if custom_settings.is_some() {
            start_position_watcher(window, settings_path.clone(), Arc::clone(&render_running));
        }

        let no_render = std::env::var_os("SEVENPAWS_NO_RENDER").is_some();
        let petting = std::sync::Arc::clone(&petting);
        let handle = std::thread::spawn(move || {
            if no_render {
                println!("[7paws] renderer disabled for baseline measurement");
                return;
            }
            render_loop(window, &render_running, input_events, petting, settings);
        });
        *handle_slot.lock().unwrap() = Some(handle);

        // The pet window owns the process's main loop; GPUI is reserved for
        // the settings window (a separate process in Phase 3).
        sevenpaws_platform::run_message_loop();
    }

    running.store(false, Ordering::Release);
    if let Some(handle) = render_handle.lock().unwrap().take()
        && handle.join().is_err()
    {
        eprintln!("[7paws] render thread panicked");
    }
    println!("[7paws] spike finished");
}

/// Tray menu text. The UI language follows the setting once i18n lands.
fn toggle_visible_label(
    _settings: &std::sync::Arc<std::sync::Mutex<sevenpaws_config::AppSettings>>,
) -> String {
    "显示小猫".to_string()
}

/// Writes the window position back every 700 ms while visible, mirroring the
/// Tauri line's observer semantics.
#[cfg(windows)]
fn start_position_watcher(
    window: sevenpaws_platform::OverlayWindow,
    path: std::path::PathBuf,
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    std::thread::spawn(move || {
        let mut last: Option<(i32, i32)> = None;
        while running.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(700));
            if !sevenpaws_platform::is_visible(window) {
                continue;
            }
            let Some((x, y)) = sevenpaws_platform::window_position(window) else {
                continue;
            };
            if last == Some((x, y)) {
                continue;
            }
            last = Some((x, y));
            if let Err(err) = sevenpaws_config::save_window_position(
                &path,
                sevenpaws_config::WindowPosition { x, y },
            ) {
                eprintln!("[7paws] failed to save window position: {err}");
            }
        }
    });
}

#[cfg(windows)]
fn render_loop(
    window: sevenpaws_platform::OverlayWindow,
    running: &std::sync::atomic::AtomicBool,
    input: std::sync::mpsc::Receiver<sevenpaws_input::InputEvent>,
    petting: std::sync::Arc<std::sync::atomic::AtomicBool>,
    settings: std::sync::Arc<std::sync::Mutex<sevenpaws_config::AppSettings>>,
) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let mut renderer = match sevenpaws_render::scene_render::SceneRenderer::new_for_window(
        window.hwnd_raw(),
        window.width,
        window.height,
    ) {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("[7paws] renderer init failed: {err}");
            return;
        }
    };
    log_rss("after renderer init");
    sevenpaws_platform::set_hit_regions(renderer.hit_regions());
    println!(
        "[7paws] hit regions: {:?}",
        renderer
            .hit_regions()
            .iter()
            .map(|r| format!("[{:.3},{:.3},{:.3},{:.3}]", r[0], r[1], r[2], r[3]))
            .collect::<Vec<_>>()
    );

    let mut next_frame = Instant::now();
    let mut frames: u64 = 0;
    let mut anim = sevenpaws_render::scene_render::Anim::default();
    let mut pose = Pose::new(window, petting);
    {
        let s = settings.lock().unwrap();
        pose.set_sleep_minutes(s.sleep_minutes);
        pose.set_idle_actions(s.idle_actions);
    }
    let mut stats = FrameStats::new();
    let mut last_presented: Option<(
        sevenpaws_render::scene_render::Anim,
        sevenpaws_render::scene_render::FacePose,
        sevenpaws_render::scene_render::PawPose,
        f32,
    )> = None;
    let mut last_mouse_drawn: Option<(f32, f32)> = None;
    let simulate = std::env::var_os("SEVENPAWS_TYPING_SIM").is_some();
    if simulate {
        pose.set_simulating(true);
    }
    let mut sim_tick: u64 = 0;

    while running.load(Ordering::Acquire) {
        let frame_start = Instant::now();
        if simulate {
            // ~6 keys/s alternating hands: the reference's steady typing load.
            sim_tick += 1;
            if sim_tick.is_multiple_of(6) {
                pose.simulate_key((sim_tick / 6).is_multiple_of(2), true);
            } else if sim_tick % 6 == 3 {
                pose.simulate_key((sim_tick / 6).is_multiple_of(2), false);
            }
        }
        let got_input = pose.advance(&input, &mut anim, frame_start);
        let face = pose.face(frame_start);
        let paws = pose.paws();

        // Uniform-only frames (breathing, head turn) reuse the dynamic mesh;
        // face/keys/paws changes rebuild it. Nothing at all is drawn when the
        // pose is completely still.
        let uniforms_moved = last_presented.is_none_or(|(prev, prev_face, prev_paws, _)| {
            (prev.shear_x - anim.shear_x).abs() > 0.001
                || (prev.fwd - anim.fwd).abs() > 0.001
                || (prev.turn - anim.turn).abs() > 0.001
                || (prev.tilt - anim.tilt).abs() > 0.001
                || (prev.nod - anim.nod).abs() > 0.001
                || (prev.breath - anim.breath).abs() > 0.002
                || (prev_face.lid - face.lid).abs() > 0.01
                || (prev_face.gaze_x - face.gaze_x).abs() > 0.01
                || (prev_face.gaze_y - face.gaze_y).abs() > 0.01
                || (prev_face.joy - face.joy).abs() > 0.01
                || paw_moved(prev_paws.left, paws.left)
                || paw_moved(prev_paws.right, paws.right)
        });
        let face_changed = last_presented.is_none_or(|(_, prev_face, _, _)| {
            (prev_face.lid - face.lid).abs() > 0.01
                || (prev_face.gaze_x - face.gaze_x).abs() > 0.01
                || (prev_face.gaze_y - face.gaze_y).abs() > 0.01
                || (prev_face.joy - face.joy).abs() > 0.01
        });
        let paws_changed = last_presented.is_none_or(|(_, _, prev_paws, _)| {
            paw_moved(prev_paws.left, paws.left) || paw_moved(prev_paws.right, paws.right)
        });
        let tail_changed = last_presented
            .is_none_or(|(_, _, _, prev_tail)| (prev_tail - pose.tail_down).abs() > 0.004);
        let mouse_moved = last_mouse_drawn
            .is_none_or(|(x, z)| (x - pose.wig_x).abs() > 0.001 || (z - pose.wig_z).abs() > 0.001);
        let meshes_moved =
            got_input || pose.keys_animating() || uniforms_moved || tail_changed || mouse_moved;
        if meshes_moved {
            let rebuild = face_changed
                || paws_changed
                || tail_changed
                || mouse_moved
                || got_input
                || pose.keys_animating()
                || last_presented.is_none();
            let frame = sevenpaws_render::scene_render::Frame {
                anim,
                face,
                keys: pose.key_pose(),
                paws,
                tail: pose.tail(),
                mouse: pose.mouse_pose(),
                ears: pose.ears(),
                rebuild,
            };
            let _ = renderer.render(&frame);
            last_presented = Some((anim, face, paws, pose.tail_down));
            last_mouse_drawn = Some((pose.wig_x, pose.wig_z));
            frames += 1;
            if frames == 1 {
                log_rss("after first frame");
            }
            stats.record(frame_start.elapsed(), pose.busy());
        }

        // Busy frames run at 60 fps; a resting cat idles at ~18 fps and a
        // sleeping one at ~12 fps, as the reference schedules them.
        let budget = if pose.busy() {
            Duration::from_millis(16)
        } else if pose.is_asleep() {
            Duration::from_millis(85)
        } else {
            Duration::from_millis(55)
        };
        next_frame += budget;
        let now = Instant::now();
        if next_frame > now {
            if pose.busy() {
                std::thread::sleep(next_frame - now);
            } else {
                // Idle: block until an event arrives or the slow tick elapses,
                // instead of spinning on the clock.
                pose.wait_event(&input, next_frame - now);
            }
        } else {
            next_frame = now;
        }
        stats.maybe_report();
    }
    stats.finish();
    println!("[7paws] render loop stopped after {frames} frames");
}

#[cfg(windows)]
fn log_rss(stage: &str) {
    let metrics = sevenpaws_platform::ProcessMetrics::sample();
    println!(
        "[7paws] rss {stage}: {:.1} MB",
        metrics.working_set_bytes as f64 / (1024.0 * 1024.0)
    );
}

/// Frame-time percentiles plus idle RSS/CPU sampling for the metric run.
#[cfg(windows)]
struct FrameStats {
    frame_times: Vec<Duration>,
    last_metrics_at: std::time::Instant,
    last_cpu_100ns: u64,
    last_wall: std::time::Instant,
    busy_frames: u64,
    idle_frames: u64,
    last_report: std::time::Instant,
    total_frames: u64,
}

#[cfg(windows)]
impl FrameStats {
    fn new() -> Self {
        let metrics = sevenpaws_platform::ProcessMetrics::sample();
        Self {
            frame_times: Vec::with_capacity(4096),
            last_metrics_at: std::time::Instant::now(),
            last_cpu_100ns: metrics.cpu_time_100ns,
            last_wall: std::time::Instant::now(),
            busy_frames: 0,
            idle_frames: 0,
            last_report: std::time::Instant::now(),
            total_frames: 0,
        }
    }

    fn record(&mut self, elapsed: Duration, busy: bool) {
        self.total_frames += 1;
        if self.frame_times.len() >= 4096 {
            self.frame_times.drain(..2048);
        }
        self.frame_times.push(elapsed);
        if busy {
            self.busy_frames += 1;
        } else {
            self.idle_frames += 1;
        }
    }

    fn maybe_report(&mut self) {
        if self.last_report.elapsed() < std::time::Duration::from_secs(10) {
            return;
        }
        let total = self.total_frames;
        self.report(total);
        self.last_report = std::time::Instant::now();
    }

    fn report(&mut self, frames: u64) {
        let mut sorted = self.frame_times.clone();
        sorted.sort_unstable();
        let percentile = |p: f64| {
            if sorted.is_empty() {
                return 0.0;
            }
            let index = ((sorted.len() - 1) as f64 * p).round() as usize;
            sorted[index].as_secs_f64() * 1000.0
        };

        let now = std::time::Instant::now();
        let metrics = sevenpaws_platform::ProcessMetrics::sample();
        let wall = now.duration_since(self.last_wall).as_secs_f64();
        let cpu_seconds = (metrics.cpu_time_100ns - self.last_cpu_100ns) as f64 / 1e7;
        let cpu_percent = if wall > 0.0 {
            cpu_seconds / wall * 100.0
        } else {
            0.0
        };
        let rss_mb = metrics.working_set_bytes as f64 / (1024.0 * 1024.0);
        let busy_share = if self.busy_frames + self.idle_frames > 0 {
            self.busy_frames as f64 / (self.busy_frames + self.idle_frames) as f64 * 100.0
        } else {
            0.0
        };

        println!(
            "[7paws] metrics frames={frames} rss={rss_mb:.1}MB cpu={cpu_percent:.2}%              frame p50={:.1}ms p95={:.1}ms max={:.1}ms busy={busy_share:.0}%",
            percentile(0.50),
            percentile(0.95),
            percentile(1.0),
        );

        self.last_cpu_100ns = metrics.cpu_time_100ns;
        self.last_wall = now;
        self.last_metrics_at = now;
        self.busy_frames = 0;
        self.idle_frames = 0;
        self.frame_times.clear();
    }

    fn finish(&mut self) {
        let total = self.total_frames;
        self.report(total);
    }
}

/// One forepaw: strikes toward a key, holds while a key of that hand is down,
/// then eases back to rest (RISE 30 ms / FALL 46 ms, as the reference).
#[cfg(windows)]
struct Paw {
    side_left: bool,
    pos: [f64; 3],
    from: [f64; 3],
    to: [f64; 3],
    rest: [f64; 3],
    tap_at: Option<std::time::Instant>,
    held: bool,
    held_at: Option<std::time::Instant>,
    landed: bool,
}

#[cfg(windows)]
impl Paw {
    fn new(rest: [f64; 3]) -> Self {
        Self {
            side_left: rest[0] < 0.0,
            pos: rest,
            from: rest,
            to: rest,
            rest,
            tap_at: None,
            held: false,
            held_at: None,
            landed: true,
        }
    }

    fn strike(&mut self, to: [f64; 3], now: std::time::Instant) {
        self.from = self.pos;
        self.to = to;
        self.tap_at = Some(now);
        self.landed = false;
    }

    fn update(&mut self, now: std::time::Instant, dt: f32, goal: Option<([f64; 3], f64)>) {
        // The system can miss a key-up (another window grabbing focus, a
        // virtual keyboard): never hold a paw down for more than 1.4 s.
        if let Some(at) = self.held_at
            && now.duration_since(at).as_millis() > 1400
        {
            self.held = false;
            self.held_at = None;
        }
        const RISE: f64 = 30.0;
        const FALL: f64 = 46.0;
        const STRIKE: f64 = RISE + FALL;
        let since = self
            .tap_at
            .map(|at| now.duration_since(at).as_secs_f64() * 1000.0)
            .unwrap_or(1e9);

        if since < STRIKE {
            let k = 1.0 - (1.0 - (since / 60.0).min(1.0)).powi(3);
            for axis in 0..3 {
                self.pos[axis] = self.from[axis] + (self.to[axis] - self.from[axis]) * k;
            }
            self.pos[1] = if since < RISE {
                mix(
                    self.from[1],
                    self.from[1].max(self.to[1] + 0.7),
                    since / RISE,
                )
            } else {
                let u = (since - RISE) / FALL;
                mix(self.from[1].max(self.to[1] + 0.7), self.to[1] - 0.03, u * u)
            };
        } else {
            self.landed = true;
            let ease = |speed: f64| 1.0 - (-(dt as f64) * speed).exp();
            if self.held {
                for axis in 0..3 {
                    self.pos[axis] += (self.to[axis] - self.pos[axis]) * ease(30.0);
                }
                self.pos[1] += (self.to[1] - 0.04 - self.pos[1]) * ease(30.0);
            } else if let Some((goal, speed)) = goal.filter(|_| since > STRIKE + 110.0) {
                for axis in 0..3 {
                    self.pos[axis] += (goal[axis] - self.pos[axis]) * ease(speed);
                }
            } else if since > STRIKE + 110.0 {
                for axis in 0..3 {
                    self.pos[axis] += (self.rest[axis] - self.pos[axis]) * ease(9.0);
                }
            }
        }
    }

    fn busy(&self) -> bool {
        self.held || paw_moved(self.pos, self.rest)
    }
}

#[cfg(windows)]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(windows)]
fn paw_moved(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).any(|axis| (a[axis] - b[axis]).abs() > 0.002)
}

/// Turns input events into the pose extras: each hand works its paw, privacy
/// taps strike without a key, and the cursor leans the body.
#[cfg(windows)]
struct Pose {
    window: sevenpaws_platform::OverlayWindow,
    held: std::collections::HashSet<&'static str>,
    left: Paw,
    right: Paw,
    /// Body shear: sideways (arms reaching) and forward (typing).
    shear: f32,
    fwd: f32,
    fwd_goal: f32,
    /// Eased "pay attention to the mouse" weight.
    mouse_lean: f32,
    turn: f32,
    nod: f32,
    tilt: f32,
    gaze_x: f32,
    gaze_y: f32,
    look_offset: f64,
    phase: f32,
    started: std::time::Instant,
    last_input: std::time::Instant,
    asleep: bool,
    tail_down: f32,
    sleep_after: f32,
    pending: Vec<sevenpaws_input::InputEvent>,
    simulating: bool,
    petting: std::sync::Arc<std::sync::atomic::AtomicBool>,
    key_down: Vec<bool>,
    key_glow: Vec<f32>,
    pointer: (f32, f32),
    pointer_valid: bool,
    last_mouse: std::time::Instant,
    last_key: std::time::Instant,
    wig_x: f32,
    wig_z: f32,
    last_pointer: Option<(i32, i32)>,
    joy: f32,
    joy_target: f32,
    lid: f32,
    blink_until: std::time::Instant,
    blink_at: std::time::Instant,
    act: Option<&'static str>,
    act_until: std::time::Instant,
    next_act: std::time::Instant,
    nod_max: f32,
    tail_sway: f32,
    ear_flick: f32,
    ear_relax: f32,
    loaf: f32,
    curl: f32,
    low: f32,
    yawn: f32,
    tongue: f32,
    lid_act: bool,
    idle_enabled: bool,
}

#[cfg(windows)]
impl Pose {
    fn new(
        window: sevenpaws_platform::OverlayWindow,
        petting: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            window,
            petting,
            held: std::collections::HashSet::new(),
            left: Paw::new(sevenpaws_render::scene_render::PawPose::default().left),
            right: Paw::new(sevenpaws_render::scene_render::PawPose::default().right),
            shear: 0.0,
            fwd: 0.0,
            fwd_goal: 0.0,
            mouse_lean: 0.0,
            turn: 0.0,
            nod: 0.0,
            tilt: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            look_offset: 0.0,
            phase: 0.0,
            started: std::time::Instant::now(),
            last_input: std::time::Instant::now(),
            asleep: false,
            tail_down: 0.0,
            pending: Vec::new(),
            sleep_after: std::env::var("SEVENPAWS_SLEEP_SECS")
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
                .unwrap_or(300.0),
            simulating: false,
            key_down: vec![false; sevenpaws_render::key_count()],
            key_glow: vec![0.0; sevenpaws_render::key_count()],
            pointer: (0.0, 0.0),
            pointer_valid: false,
            last_mouse: std::time::Instant::now() - std::time::Duration::from_secs(10),
            last_key: std::time::Instant::now() - std::time::Duration::from_secs(10),
            wig_x: 0.0,
            wig_z: 0.0,
            last_pointer: None,
            joy: 0.0,
            joy_target: 0.0,
            lid: 0.0,
            blink_until: std::time::Instant::now(),
            blink_at: std::time::Instant::now() + std::time::Duration::from_millis(2500),
            act: None,
            act_until: std::time::Instant::now(),
            next_act: std::time::Instant::now() + std::time::Duration::from_millis(7000),
            nod_max: 0.5,
            tail_sway: 0.0,
            ear_flick: 0.0,
            ear_relax: 0.0,
            loaf: 0.0,
            curl: 0.0,
            low: 0.0,
            yawn: 0.0,
            tongue: 0.0,
            lid_act: false,
            idle_enabled: true,
        }
    }

    /// Blocks for at most `max` waiting for the next input event, which the
    /// following `advance` call will consume.
    /// Eyelids, gaze and cheeks for the current moment.
    fn face(&mut self, now: std::time::Instant) -> sevenpaws_render::scene_render::FacePose {
        use std::time::Duration;
        if now > self.blink_at {
            self.blink_until = now + Duration::from_millis(130);
            // 2.6-5.6 s, deterministic enough without pulling in a RNG.
            let jitter = (now.elapsed().as_millis() % 3000) as f32 / 1000.0;
            self.blink_at = now + Duration::from_millis(2600 + (jitter * 1000.0) as u64);
        }
        let target = if self.asleep || self.lid_act || now < self.blink_until {
            1.0
        } else {
            0.0
        };
        self.lid += (target - self.lid) * if target > self.lid { 0.55 } else { 0.30 };

        self.joy_target = if self.petting.load(std::sync::atomic::Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        self.joy += (self.joy_target - self.joy) * 0.12;
        sevenpaws_render::scene_render::FacePose {
            lid: self.lid,
            gaze_x: self.gaze_x,
            gaze_y: self.gaze_y,
            joy: self.joy,
            mouth: self.yawn,
            tongue: self.tongue,
        }
    }

    /// Blocks for at most `max` waiting for the next input event. The event is
    /// parked in `pending` so the next `advance` still sees it.
    fn wait_event(
        &mut self,
        input: &std::sync::mpsc::Receiver<sevenpaws_input::InputEvent>,
        max: std::time::Duration,
    ) -> bool {
        match input.recv_timeout(max) {
            Ok(event) => {
                self.pending.push(event);
                true
            }
            Err(_) => false,
        }
    }

    fn set_sleep_minutes(&mut self, minutes: u32) {
        self.sleep_after = if minutes == 0 {
            1e12
        } else {
            (minutes as f32 * 60.0).min(3600.0)
        };
    }

    fn set_idle_actions(&mut self, enabled: bool) {
        self.idle_enabled = enabled;
    }

    fn set_simulating(&mut self, simulating: bool) {
        self.simulating = simulating;
    }

    /// Synthetic key state for the metric run; never used in production paths.
    fn simulate_key(&mut self, left_hand: bool, down: bool) {
        let code = if left_hand { "KeyQ" } else { "KeyP" };
        if down {
            self.held.insert(code);
        } else {
            self.held.remove(&code);
        }
    }

    fn busy(&self) -> bool {
        self.simulating || self.left.busy() || self.right.busy() || self.keys_animating()
    }

    fn mouse_pose(&self) -> sevenpaws_render::mouse::MousePose {
        sevenpaws_render::mouse::MousePose {
            wig_x: self.wig_x,
            wig_z: self.wig_z,
        }
    }

    fn tail(&self) -> sevenpaws_render::tail::TailPose {
        sevenpaws_render::tail::TailPose {
            down: self.tail_down,
            wag: if self.act == Some("tail") { 0.9 } else { 0.0 },
            sway: self.tail_sway,
        }
    }

    fn ears(&self) -> sevenpaws_render::ears::EarPose {
        sevenpaws_render::ears::EarPose {
            flick: self.ear_flick,
            relax: self.ear_relax,
        }
    }

    fn paws(&self) -> sevenpaws_render::scene_render::PawPose {
        sevenpaws_render::scene_render::PawPose {
            left: self.left.pos,
            right: self.right.pos,
        }
    }

    fn advance(
        &mut self,
        input: &std::sync::mpsc::Receiver<sevenpaws_input::InputEvent>,
        anim: &mut sevenpaws_render::scene_render::Anim,
        now: std::time::Instant,
    ) -> bool {
        let dt = 0.016f32;
        let mut got_input = !self.pending.is_empty();
        let parked = std::mem::take(&mut self.pending);
        let events = parked.into_iter().chain(input.try_iter());
        for event in events {
            got_input = true;
            self.last_input = now;
            if self.asleep {
                self.asleep = false;
                self.blink_until = now + std::time::Duration::from_millis(320);
                self.blink_at = now + std::time::Duration::from_millis(620);
            }
            match event {
                sevenpaws_input::InputEvent::Key { code, down } => {
                    // Screen-right paw is the owner's left hand: the keyboard
                    // faces the cat.
                    let paw = if sevenpaws_input::keymap::is_left_hand(code) {
                        "right"
                    } else {
                        "left"
                    };
                    // Never log the key itself: only the hand it implies.
                    println!("[7paws] key paw={paw} down={down}");
                    if down {
                        self.held.insert(code);
                        self.last_key = now;
                    } else {
                        self.held.remove(&code);
                    }
                    let paw = if sevenpaws_input::keymap::is_left_hand(code) {
                        &mut self.right
                    } else {
                        &mut self.left
                    };
                    if down {
                        let (mut x, z) = sevenpaws_render::key_index(code)
                            .and_then(sevenpaws_render::key_position)
                            .unwrap_or((if paw.side_left { -0.8 } else { 0.8 }, 1.47));
                        if code == "Space" {
                            x += if paw.side_left { -0.3 } else { 0.3 };
                        }
                        // Eyes follow the key: remember its offset from the
                        // keyboard centre (0 = middle of the board).
                        self.look_offset = ((x - 0.2825) / 1.35).clamp(-1.0, 1.0);
                        paw.strike([x, 0.29, z], now);
                        paw.held = true;
                        paw.held_at = Some(now);
                    }
                    let side_left = paw.side_left;
                    if !down
                        && !self
                            .held
                            .iter()
                            .any(|held| sevenpaws_input::keymap::is_left_hand(held) != side_left)
                    {
                        paw.held = false;
                        paw.held_at = None;
                    }
                    if let Some(index) = sevenpaws_render::key_index(code) {
                        self.key_down[index] = down;
                        if down {
                            self.key_glow[index] = 1.0;
                        }
                    }
                }
                sevenpaws_input::InputEvent::Tap { left } => {
                    println!("[7paws] privacy tap left={left}");
                    // Left-hand tap works the screen-right paw, as in the
                    // reference's plainTap.
                    let paw = if left {
                        &mut self.right
                    } else {
                        &mut self.left
                    };
                    let x = if paw.side_left { -0.7 } else { 0.7 };
                    paw.strike([x, 0.29, 1.35], now);
                }
                sevenpaws_input::InputEvent::MouseMoved { x, y } => {
                    let (dx, dy) = match self.last_pointer {
                        Some((px, py)) => ((x - px) as f32, (y - py) as f32),
                        None => (0.0, 0.0),
                    };
                    self.last_pointer = Some((x, y));
                    self.last_mouse = now;
                    // The mouse nudges under the paw as the cursor moves.
                    self.wig_x = (self.wig_x + dx * 0.004).clamp(-0.16, 0.16);
                    self.wig_z = (self.wig_z - dy * 0.004).clamp(-0.12, 0.12);
                    if let Some((wx, wy)) = sevenpaws_platform::window_position(self.window) {
                        let nx = (x - wx) as f32 / self.window.width as f32;
                        let ny = (y - wy) as f32 / self.window.height as f32;
                        self.pointer = (nx * 2.0 - 1.0, ny * 2.0 - 1.0);
                        self.pointer_valid = true;
                    }
                }
            }
        }

        let decay = (-(dt as f64) * 5.0).exp();
        self.wig_x = (self.wig_x as f64 * decay) as f32;
        self.wig_z = (self.wig_z as f64 * decay) as f32;
        let ease = |speed: f64| 1.0 - (-(dt as f64) * speed).exp();

        let since = |at: std::time::Instant| now.duration_since(at);
        let typing = since(self.last_key) < std::time::Duration::from_millis(3000);
        let hover = since(self.last_key) < std::time::Duration::from_millis(900);
        let asleep = self.asleep;
        // Paw on the mouse / whole attention on the mouse.
        let mouse_on = !asleep
            && since(self.last_mouse) < std::time::Duration::from_millis(1600)
            && self.last_mouse > self.last_key;
        let mousing = !asleep
            && since(self.last_mouse) < std::time::Duration::from_millis(2200)
            && self.last_mouse > self.last_key;
        self.mouse_lean += ((mousing as u8 as f32) - self.mouse_lean) * ease(6.0) as f32;

        if !self.asleep && since(self.last_input).as_secs_f32() > self.sleep_after {
            self.asleep = true;
        }

        // Idle actions: once the cat has been calm for 3.5 s it picks an idle
        // action every 7-15 s — the reference's pool and durations.
        let calm = self.idle_enabled
            && !typing
            && !asleep
            && self.joy < 0.05
            && !mousing
            && since(self.last_input) > std::time::Duration::from_millis(3500);
        if calm && now > self.next_act {
            const POOL: [&str; 14] = [
                "lookL", "lookR", "tilt", "ear", "ear", "lick", "lick", "groom", "groom", "loaf",
                "curl", "stretch", "yawn", "tail",
            ];
            let seed = now.duration_since(self.started).as_millis() as usize;
            let pick = ((seed / 7) ^ (seed / 13)) % POOL.len();
            let act = POOL[pick];
            let ms = match act {
                "ear" => 420,
                "lick" => 3200,
                "groom" => 4600,
                "loaf" => 5200,
                "curl" => 5600,
                _ => 1700,
            };
            self.act = Some(act);
            self.act_until = now + std::time::Duration::from_millis(ms);
            // Next action 7-15 s after this one starts.
            let gap = 7000 + (seed % 8000) as u64;
            self.next_act = now + std::time::Duration::from_millis(gap);
        }
        if self.act.is_some() && (!calm || now > self.act_until) {
            self.act = None;
        }
        let act = self.act;
        let act_left = self.act_until.saturating_duration_since(now).as_secs_f64();
        let loafing = act == Some("loaf");
        let curling = act == Some("curl");
        let licking = act == Some("lick");
        let grooming = act == Some("groom");
        let stretching = act == Some("stretch");
        let yawning = act == Some("yawn");
        let flicking = act == Some("tail");
        // The yawn rises and falls over 1.9 s.
        let yawn = if yawning {
            ((1.0 - act_left / 1.9).clamp(0.0, 1.0) * std::f64::consts::PI)
                .sin()
                .powf(0.7) as f32
        } else {
            0.0
        };
        let excited = typing || mousing || self.joy > 0.5;
        let loaf_ease = ease(if excited { 8.0 } else { 4.0 }) as f32;
        let curl_ease = ease(if excited { 8.0 } else { 3.5 }) as f32;
        self.loaf += ((loafing as u8 as f32) - self.loaf) * loaf_ease;
        self.curl += ((curling as u8 as f32) - self.curl) * curl_ease;
        self.low += ((stretching as u8 as f32) - self.low) * ease(5.0) as f32;
        let squat = 1.0 - 0.3 * self.loaf - 0.2 * self.curl - 0.16 * self.low;
        anim.squat = squat;
        anim.widen = 1.0 + 0.1 * self.loaf + 0.18 * self.curl;

        // Paws: the mouse paw rests on the mouse; while typing both hover over
        // the keys; idle actions steer them to the face, chest or front desk.
        let mouse_goal = {
            let [x, _, z] = self.mouse_pose().position();
            [x, 0.3, z + 0.02]
        };
        let mouse_paw_left = true;
        let t_secs = self.started.elapsed().as_secs_f64();
        let t_ms = t_secs * 1000.0;
        let hover_goal = |paw: &Paw, phase: f64| {
            if hover {
                let bob = (t_ms / 240.0 + phase).sin() * 0.004;
                Some((
                    [paw.rest[0] * 2.0, 1.1 + bob, 0.9 + self.fwd as f64 * 0.6],
                    20.0,
                ))
            } else {
                None
            }
        };
        // Acting paw goals, in the reference's priority order: licking and
        // grooming use the viewer-right paw, tucking and stretching both.
        enum ActGoal {
            None,
            Right([f64; 3], f64),
            Both([f64; 3], f64),
        }
        let act_goal = if licking && act_left < 3.1 {
            ActGoal::Right([0.06, 1.9, 0.78], 12.0)
        } else if grooming && act_left < 4.5 {
            ActGoal::Right([0.41, 1.37 + (t_ms / 170.0).sin() * 0.035, 0.68], 10.0)
        } else if (self.loaf > 0.03 || self.curl > 0.03) && act_left < 5.5 {
            ActGoal::Both([0.1, 0.18, 0.48 + 0.08 * self.curl as f64], 8.0)
        } else if stretching && act_left < 1.6 {
            ActGoal::Both([0.23, 0.11, 1.61], 8.0)
        } else {
            ActGoal::None
        };
        let left_goal = if mouse_on && mouse_paw_left {
            Some((mouse_goal, 16.0))
        } else {
            match act_goal {
                ActGoal::Both(goal, speed) => Some(([-goal[0], goal[1], goal[2]], speed)),
                _ => hover_goal(&self.left, 0.0),
            }
        };
        let right_goal = if mouse_on && !mouse_paw_left {
            Some((mouse_goal, 16.0))
        } else {
            match act_goal {
                ActGoal::Right(goal, speed) => Some((goal, speed)),
                ActGoal::Both(goal, speed) => Some((goal, speed)),
                ActGoal::None => hover_goal(&self.right, 1.8),
            }
        };
        self.left.update(now, dt, left_goal);
        self.right.update(now, dt, right_goal);

        // Body: shear toward a far-reaching paw and toward the mouse, lean
        // forward over the keys while typing. Never from plain cursor motion.
        let reach = (if self.left.pos[2] > 0.86 {
            self.left.pos[0] - self.left.rest[0]
        } else {
            0.0
        }) + (if self.right.pos[2] > 0.86 {
            self.right.pos[0] - self.right.rest[0]
        } else {
            0.0
        });
        let target_shear = (reach * 0.13).clamp(-0.2, 0.2) as f32 - self.mouse_lean * 0.24;
        self.shear += (target_shear - self.shear) * ease(9.0) as f32;

        let mut far_z: f64 = 0.0;
        for paw in [&self.left, &self.right] {
            if paw.held
                || since(paw.tap_at.unwrap_or(self.started)) < std::time::Duration::from_millis(260)
            {
                far_z = far_z.max(paw.to[2]);
            }
        }
        if far_z > 0.0 {
            self.fwd_goal = (0.14 + (far_z - 0.92) * 0.32).clamp(0.14, 0.42) as f32;
        }
        let fwd_target = if asleep {
            0.0
        } else if mousing {
            0.2
        } else if hover {
            self.fwd_goal
        } else {
            0.0
        };
        self.fwd += (fwd_target - self.fwd) * ease(7.0) as f32;

        // Head: watch the cursor relative to where the head sits on screen.
        let looking = typing && since(self.last_key) < std::time::Duration::from_millis(1000);
        let look = if looking {
            self.look_offset.clamp(-1.0, 1.0) as f32
        } else {
            0.0
        };
        let follow = mousing && self.pointer_valid;
        let (pdx, pdy) = if follow {
            let (hx, hy) = sevenpaws_render::head_screen(self.window.width, self.window.height);
            (self.pointer.0 - hx, self.pointer.1 - hy)
        } else {
            (0.0, 0.0)
        };
        let turn_target = if asleep {
            0.0
        } else if follow {
            (pdx * 0.5).clamp(-0.4, 0.4)
        } else if mousing {
            -0.36
        } else if looking {
            look * 0.3
        } else if grooming {
            (0.48 + (t_ms / 180.0).sin() * 0.05) as f32
        } else if curling {
            -0.14
        } else if loafing {
            0.1
        } else if act == Some("lookL") {
            -0.45
        } else if act == Some("lookR") {
            0.45
        } else if self.pointer_valid && !typing {
            self.pointer.0.clamp(-1.0, 1.0) * 0.22
        } else {
            0.0
        };
        let nod_target = if asleep {
            // The reference caps pitch at 0.5 rad (the dozing head); anything
            // steeper folds the muzzle into the skull.
            self.nod_max
        } else if yawning {
            -0.3 * yawn
        } else if grooming {
            (0.3 + (t_ms / 150.0).sin() * 0.08) as f32
        } else if curling {
            0.2
        } else if loafing {
            0.1
        } else if licking {
            (0.34 + (t_ms / 140.0).sin() * 0.09) as f32
        } else if stretching {
            -0.18
        } else if looking {
            0.3
        } else if follow {
            (pdy * 0.5).clamp(-0.28, 0.4)
        } else if mousing {
            0.22
        } else if self.pointer_valid && !typing {
            (self.pointer.1 * 0.2).clamp(-0.16, 0.2)
        } else {
            0.0
        };
        let tilt_target = if asleep {
            0.16
        } else if grooming {
            -0.28
        } else if curling {
            0.1
        } else if licking {
            -0.12
        } else if act == Some("tilt") {
            0.2
        } else if self.joy > 0.05 {
            (self.joy * 0.1).clamp(-0.2, 0.2)
        } else {
            0.0
        };
        self.turn += (turn_target - self.turn) * ease(7.0) as f32;
        self.nod += (nod_target - self.nod) * ease(6.0) as f32;
        self.tilt += (tilt_target - self.tilt) * ease(5.0) as f32;

        // Eyes: at the cursor (relative), at the pressed key, or at the mouse.
        let (gx, gy) = if follow {
            ((pdx * 2.2).clamp(-1.0, 1.0), (pdy * 2.2).clamp(-1.0, 1.0))
        } else if mousing {
            (-0.8, 1.0)
        } else if looking {
            (look * 0.5, 1.0)
        } else if self.pointer_valid && !typing {
            (
                (self.pointer.0 * 1.2).clamp(-1.0, 1.0),
                (self.pointer.1 * 1.3).clamp(-1.0, 1.0),
            )
        } else {
            (0.0, 0.0)
        };
        self.gaze_x += (gx - self.gaze_x) * ease(9.0) as f32;
        self.gaze_y += (gy - self.gaze_y) * ease(9.0) as f32;

        anim.shear_x = self.shear;
        anim.fwd = self.fwd;
        anim.turn = self.turn;
        anim.nod = self.nod;
        anim.tilt = self.tilt;
        // Head height: a small breath bob, and the head sinks while dozing or
        // with the body.
        anim.head_drop = 0.018 * anim.breath.sin() - if self.asleep { 0.14 } else { 0.0 };

        // Breathing: faster while typing.
        let rate = if self.asleep { 0.9 } else { 1.7 };
        self.phase += dt * rate;
        anim.breath = self.phase.sin();
        // The head drop uses this frame's breath.
        anim.head_drop = 0.018 * anim.breath.sin() - if self.asleep { 0.14 } else { 0.0 };

        // Tail: curls when asleep, loafing or curling; sways slowly; wags
        // faster while typing or flicking.
        let tail_target = if asleep || loafing || curling {
            1.0
        } else {
            0.0
        };
        self.tail_down += (tail_target - self.tail_down) * ease(2.6) as f32;
        let sway_idle = (t_ms / 900.0).sin() * 0.05 * (1.0 - self.tail_down as f64);
        let sway_typing = if typing {
            (t_ms / 160.0).sin() * 0.03
        } else {
            0.0
        };
        let sway_flick = if flicking {
            (t_ms / 85.0).sin()
                * ((1.0 - act_left / 1.4).clamp(0.0, 1.0) * std::f64::consts::PI).sin()
                * 0.4
        } else {
            0.0
        };
        self.tail_sway = (sway_idle + sway_typing + sway_flick) as f32;

        // Ears: flick during the idle ear action, relax outward when petted.
        self.ear_flick = if act == Some("ear") {
            ((act_left / 0.42 * std::f64::consts::TAU).sin() * 0.28) as f32
        } else {
            0.0
        };
        self.ear_relax = if self.joy > 0.5 { 0.2 } else { 0.0 };

        // Face extras: the yawn opens the mouth, the tongue shows while
        // licking and grooming.
        self.yawn = yawn;
        self.tongue = if licking {
            0.9
        } else if grooming {
            ((t_ms / 170.0).sin() as f32).abs()
        } else {
            0.0
        };
        self.lid_act = grooming || licking || stretching || yawn > 0.25;

        sevenpaws_render::scene_render::KeyPose::default().decay(
            &mut self.key_glow,
            &self.key_down,
            dt,
        );
        got_input
    }

    fn key_pose(&self) -> sevenpaws_render::scene_render::KeyPose<'_> {
        sevenpaws_render::scene_render::KeyPose {
            down: &self.key_down,
            glow: &self.key_glow,
        }
    }

    fn is_asleep(&self) -> bool {
        self.asleep
    }

    fn keys_animating(&self) -> bool {
        self.key_glow.iter().any(|glow| *glow > 0.0)
    }
}

#[cfg(windows)]
fn parse_seconds(args: &[String]) -> Option<u64> {
    args.iter()
        .position(|arg| arg == "--seconds")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse().ok())
}

#[cfg(windows)]
fn parse_float(name: &str) -> Option<f32> {
    parse_value(&std::env::args().skip(1).collect::<Vec<_>>(), name)
        .and_then(|value| value.parse().ok())
}

#[cfg(windows)]
fn parse_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

/// Renders one frame offscreen and writes a 24-bit BMP composited over white,
/// so the layout can be compared against captures without a desktop.
#[cfg(windows)]
fn run_shot(path: String) {
    let shot_args: Vec<String> = std::env::args().skip(1).collect();
    let layout = parse_value(&shot_args, "--layout")
        .and_then(|value| sevenpaws_render::layout::LayoutId::parse(&value))
        .unwrap_or_default();
    sevenpaws_render::layout::set_active(layout);
    if let Some(coat) = parse_value(&shot_args, "--coat")
        && !sevenpaws_render::coat::set_active(&coat)
    {
        eprintln!("[7paws] unknown coat {coat}, keeping tuxedo");
    }
    let (width, height) = parse_value(&shot_args, "--size")
        .and_then(|value| {
            let (w, h) = value.split_once('x')?;
            Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
        })
        .unwrap_or((660, 480));

    let mut renderer = match sevenpaws_render::scene_render::SceneRenderer::new(width, height) {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("[7paws] renderer init failed: {err}");
            std::process::exit(1);
        }
    };
    log_rss("after renderer init (shot)");
    let anim = sevenpaws_render::scene_render::Anim {
        shear_x: parse_float("--shear").unwrap_or(0.0),
        fwd: parse_float("--fwd").unwrap_or(0.0),
        turn: parse_float("--turn").unwrap_or(0.0),
        nod: parse_float("--nod").unwrap_or(0.0),
        tilt: parse_float("--tilt").unwrap_or(0.0),
        breath: parse_float("--breath").unwrap_or(0.0),
        head_drop: parse_float("--head-drop").unwrap_or(0.0),
        squat: parse_float("--squat").unwrap_or(1.0),
        widen: parse_float("--widen").unwrap_or(1.0),
    };
    let mut face = sevenpaws_render::scene_render::FacePose {
        lid: parse_float("--lid").unwrap_or(0.0),
        gaze_x: parse_float("--gaze-x").unwrap_or(0.0),
        gaze_y: parse_float("--gaze-y").unwrap_or(0.0),
        joy: parse_float("--joy").unwrap_or(0.0),
        mouth: parse_float("--mouth").unwrap_or(0.0),
        tongue: parse_float("--tongue").unwrap_or(0.0),
    };
    let mut anim = anim;
    if let Some(act) = parse_value(&shot_args, "--act") {
        match act.as_str() {
            "loaf" => {
                anim.squat = 0.7;
                anim.widen = 1.1;
                anim.turn = 0.1;
                anim.nod = 0.1;
            }
            "curl" => {
                anim.squat = 0.8;
                anim.widen = 1.18;
                anim.turn = -0.14;
                anim.nod = 0.2;
                anim.tilt = 0.1;
            }
            "stretch" => {
                anim.squat = 0.84;
                anim.nod = -0.18;
            }
            "yawn" => {
                face.mouth = 1.0;
                anim.nod = -0.3;
                face.lid = 1.0;
            }
            "lick" => {
                face.tongue = 0.9;
                anim.nod = 0.34;
                anim.tilt = -0.12;
                face.lid = 1.0;
            }
            "groom" => {
                anim.turn = 0.48;
                anim.nod = 0.3;
                anim.tilt = -0.28;
                face.tongue = 0.6;
                face.lid = 1.0;
            }
            _ => {}
        }
    }
    let mut key_down = vec![false; sevenpaws_render::key_count()];
    let mut key_glow = vec![0.0f32; sevenpaws_render::key_count()];
    if let Some(code) = parse_value(&std::env::args().skip(1).collect::<Vec<_>>(), "--key")
        && let Some(index) = sevenpaws_render::key_index(&code)
    {
        key_down[index] = true;
        key_glow[index] = 1.0;
    }
    let key_pose = sevenpaws_render::scene_render::KeyPose {
        down: &key_down,
        glow: &key_glow,
    };
    let mut paws = sevenpaws_render::scene_render::PawPose::default();
    let lift_left = parse_float("--paw-left").unwrap_or(0.0);
    if lift_left > 0.0 {
        paws.left = [
            -0.5 * lift_left as f64 - 0.23 * (1.0 - lift_left as f64),
            0.11 + 0.18 * lift_left as f64,
            0.76 + 0.44 * lift_left as f64,
        ];
    }
    let lift_right = parse_float("--paw-right").unwrap_or(0.0);
    if lift_right > 0.0 {
        paws.right = [
            0.5 * lift_right as f64 + 0.23 * (1.0 - lift_right as f64),
            0.11 + 0.18 * lift_right as f64,
            0.76 + 0.44 * lift_right as f64,
        ];
    }
    let tail_pose = sevenpaws_render::tail::TailPose {
        down: parse_float("--tail-down").unwrap_or(0.0),
        wag: parse_float("--tail-wag").unwrap_or(0.0),
        sway: 0.0,
    };
    let pixels = renderer.render(&sevenpaws_render::scene_render::Frame {
        anim,
        face,
        keys: key_pose,
        paws,
        tail: tail_pose,
        mouse: sevenpaws_render::mouse::MousePose::default(),
        ears: sevenpaws_render::ears::EarPose::default(),
        rebuild: true,
    });

    let mut bmp = Vec::with_capacity(54 + (width * height * 3) as usize);
    let row_bytes = width * 3;
    let padding = (4 - row_bytes % 4) % 4;
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(54 + (row_bytes + padding) * height).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(width as i32).to_le_bytes());
    bmp.extend_from_slice(&(height as i32).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 24]);
    for row in (0..height).rev() {
        for col in 0..width {
            let i = ((row * width + col) * 4) as usize;
            let a = pixels[i + 3] as f32 / 255.0;
            for channel in 0..3 {
                let premultiplied = pixels[i + channel] as f32;
                let composited = premultiplied + (1.0 - a) * 255.0;
                bmp.push(composited.round().clamp(0.0, 255.0) as u8);
            }
        }
        bmp.extend(std::iter::repeat_n(0u8, padding as usize));
    }

    match std::fs::write(&path, &bmp) {
        Ok(()) => println!("[7paws] wrote {path} ({width}x{height})"),
        Err(err) => eprintln!("[7paws] failed to write {path}: {err}"),
    }
}
