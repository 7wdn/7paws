//! 7paws native entry point (Phase 0 scaffold).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod key_chips;
#[cfg(windows)]
mod mouse_motion;
#[cfg(any(windows, test))]
mod petting;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--mcp") {
        let path = parse_value(&args, "--settings")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(sevenpaws_config::config_path);
        if path == sevenpaws_config::config_path()
            && let Err(err) = sevenpaws_config::migrate_legacy_settings(&path)
        {
            eprintln!("[7paws] cannot migrate settings: {err}");
        }
        if let Err(err) = sevenpaws_integrations::mcp::run_stdio(&path) {
            eprintln!("[7paws] MCP I/O failed: {err}");
            std::process::exit(1);
        }
        return;
    }

    #[cfg(windows)]
    {
        if let Some(path) = parse_value(&args, "--shot") {
            run_shot(path);
            return;
        }
        if let Some(pid) = parse_value(&args, "--wait-pid") {
            let result = pid
                .parse::<u32>()
                .map_err(|e| e.to_string())
                .and_then(sevenpaws_platform::startup::wait_for_parent);
            if let Err(err) = result {
                eprintln!("[7paws] cannot finish restart: {err}");
                std::process::exit(1);
            }
        }
        if let Err(err) = settings::run(&args) {
            eprintln!("[7paws] {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    let _ = &args;

    #[cfg(not(windows))]
    println!("[7paws] the native pet currently runs on Windows only.");
}

#[cfg(windows)]
fn render_loop(
    mut window: sevenpaws_platform::OverlayWindow,
    running: &std::sync::atomic::AtomicBool,
    input: std::sync::mpsc::Receiver<sevenpaws_input::InputSample>,
    petting: std::sync::Arc<std::sync::Mutex<petting::Petting>>,
    scene: settings::SceneSettings,
    changes: std::sync::mpsc::Receiver<settings::SceneSettings>,
) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let mut settings = scene.settings;
    let mut custom = scene.cat;
    select_scene(&settings, custom.as_ref());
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

    let mut frames: u64 = 0;
    let mut anim = sevenpaws_render::scene_render::Anim::default();
    let mut pose = Pose::new(petting);
    pose.set_sleep_minutes(settings.sleep_minutes);
    pose.set_idle_actions(settings.idle_actions);
    pose.privacy = settings.privacy_mode;
    pose.chips
        .enable(settings.show_key_labels && !settings.privacy_mode);
    renderer.set_capture_background(capture_color(&settings));
    if let Err(err) = renderer.set_opacity(settings.opacity) {
        eprintln!("[7paws] cannot set initial opacity: {err}");
    }
    let mut stats = FrameStats::new();
    let mut last_presented: Option<(
        sevenpaws_render::scene_render::Anim,
        sevenpaws_render::scene_render::FacePose,
        sevenpaws_render::scene_render::PawPose,
        f32,
    )> = None;
    let mut last_mouse_drawn: Option<sevenpaws_render::mouse::MousePose> = None;
    let mut last_ears_drawn: Option<sevenpaws_render::ears::EarPose> = None;
    let simulate = std::env::var_os("SEVENPAWS_TYPING_SIM").is_some();
    if simulate {
        pose.set_simulating(true);
    }
    let mut sim_tick: u64 = 0;
    let mut purr = sevenpaws_audio::Purr::default();
    let mut next_purr = Instant::now();

    while running.load(Ordering::Acquire) {
        if let Some(scene) = changes.try_iter().last() {
            let next = scene.settings;
            let cat_changed = settings.coat != next.coat || custom != scene.cat;
            custom = scene.cat;
            let layout_changed = settings.keyboard_layout != next.keyboard_layout;
            let desk_changed = layout_changed || settings.left_mouse != next.left_mouse;
            let (w, h) = settings::dimensions(&next);
            if desk_changed || cat_changed || (window.width, window.height) != (w, h) {
                select_scene(&next, custom.as_ref());
                if let Err(err) = renderer.reconfigure(w, h) {
                    eprintln!("[7paws] scene reconfiguration failed: {err}");
                    sevenpaws_platform::close(window);
                    return;
                }
                (window.width, window.height) = (w, h);
                sevenpaws_platform::set_hit_regions(renderer.hit_regions());
                last_mouse_drawn = None;
                last_ears_drawn = None;
                last_presented = None;
            }
            if settings.opacity != next.opacity {
                if let Err(err) = renderer.set_opacity(next.opacity) {
                    eprintln!("[7paws] cannot update opacity: {err}");
                }
                last_presented = None;
            }
            if capture_color(&settings) != capture_color(&next) {
                renderer.set_capture_background(capture_color(&next));
                last_presented = None;
            }
            if layout_changed {
                pose.mouse.reset_layout();
            }
            if desk_changed || settings.privacy_mode != next.privacy_mode {
                pose.reset_keys();
                pose.privacy = next.privacy_mode;
                last_presented = None;
            }
            pose.chips
                .enable(next.show_key_labels && !next.privacy_mode);
            if settings.sleep_minutes != next.sleep_minutes {
                pose.set_sleep_minutes(next.sleep_minutes);
            }
            pose.set_idle_actions(next.idle_actions);
            settings = next;
        }
        let frame_start = Instant::now();
        if simulate {
            // ~6 keys/s alternating hands: the reference's steady typing load.
            sim_tick += 1;
            if sim_tick.is_multiple_of(6) {
                pose.simulate_key((sim_tick / 6).is_multiple_of(2), true, frame_start);
            } else if sim_tick % 6 == 3 {
                pose.simulate_key((sim_tick / 6).is_multiple_of(2), false, frame_start);
            }
        }
        let got_input = pose.advance(window, &input, &mut anim, frame_start);
        if frame_start >= next_purr {
            let intensity = purr_intensity(&settings, pose.happy(frame_start), pose.is_asleep());
            purr.set_intensity(
                if intensity > 0.0 && sevenpaws_platform::is_visible(window) {
                    intensity
                } else {
                    0.0
                },
            );
            next_purr = frame_start + Duration::from_millis(180);
        }
        let face = pose.face(frame_start);
        let paws = pose.paws();
        let ears = pose.ears();
        let mouse = pose.mouse.pose(frame_start, pose.asleep);
        let busy = pose.busy(frame_start);
        let chips_changed = pose.chips.update(frame_start);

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
        let paws_changed = last_presented.is_none_or(|(prev, _, prev_paws, _)| {
            paw_moved(prev_paws.left, paws.left)
                || paw_moved(prev_paws.right, paws.right)
                || (prev.shear_x - anim.shear_x).abs() > 0.001
                || (prev.fwd - anim.fwd).abs() > 0.001
                || (prev.squat - anim.squat).abs() > 0.001
        });
        let tail_changed = last_presented
            .is_none_or(|(_, _, _, prev_tail)| (prev_tail - pose.tail_down).abs() > 0.004);
        let ears_changed = last_ears_drawn.is_none_or(|prev| {
            (prev.flick - ears.flick).abs() > 0.001 || (prev.relax - ears.relax).abs() > 0.001
        });
        let mouse_moved = last_mouse_drawn.is_none_or(|prev| {
            (prev.wig_x - mouse.wig_x).abs() > 0.001
                || (prev.wig_z - mouse.wig_z).abs() > 0.001
                || prev.pressed != mouse.pressed
                || (prev.wheel - mouse.wheel).abs() > 0.002
        });
        let meshes_moved = got_input
            || pose.keys_animating()
            || uniforms_moved
            || paws_changed
            || tail_changed
            || ears_changed
            || mouse_moved
            || chips_changed;
        if meshes_moved {
            let rebuild = face_changed
                || paws_changed
                || tail_changed
                || ears_changed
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
                mouse,
                ears,
                chips: &pose.chips.frame,
                chip_dpi: if pose.chips.frame.is_empty() {
                    1.0
                } else {
                    sevenpaws_platform::window_scale(window)
                },
                rebuild,
            };
            let _ = renderer.render(&frame);
            sevenpaws_platform::set_head_hit_test(renderer.head_hit_test(anim));
            last_presented = Some((anim, face, paws, pose.tail_down));
            last_mouse_drawn = Some(mouse);
            if rebuild {
                last_ears_drawn = Some(ears);
            }
            frames += 1;
            if frames == 1 {
                log_rss("after first frame");
            }
            stats.record(frame_start.elapsed(), busy);
        }

        // Busy frames run at 60 fps; a resting cat idles at ~18 fps and a
        // sleeping one at ~12 fps, as the reference schedules them.
        let budget = if busy {
            Duration::from_millis(16)
        } else if pose.is_asleep() {
            Duration::from_millis(85)
        } else {
            Duration::from_millis(55)
        };
        let wait = budget.saturating_sub(frame_start.elapsed());
        if !wait.is_zero() {
            if busy {
                std::thread::sleep(wait);
            } else {
                // Idle: block until an event arrives or the slow tick elapses,
                // instead of spinning on the clock.
                pose.wait_event(&input, wait);
            }
        }
        stats.maybe_report();
    }
    stats.finish();
    println!("[7paws] render loop stopped after {frames} frames");
}

#[cfg(windows)]
fn purr_intensity(settings: &sevenpaws_config::AppSettings, happy: bool, sleeping: bool) -> f32 {
    if sleeping {
        if settings.purr_sleep { 0.4 } else { 0.0 }
    } else if happy && settings.purr_pet {
        0.85
    } else {
        0.0
    }
}

#[cfg(windows)]
fn capture_color(settings: &sevenpaws_config::AppSettings) -> Option<u32> {
    settings
        .stream_green_screen
        .then(|| sevenpaws_config::capture_background_color(&settings.capture_background))
}

#[cfg(windows)]
fn select_scene(
    settings: &sevenpaws_config::AppSettings,
    cat: Option<&sevenpaws_config::cats::CustomCat>,
) {
    use sevenpaws_render::{coat, layout};
    layout::set_active(layout::LayoutId::parse(&settings.keyboard_layout).unwrap_or_default());
    layout::set_left_mouse(settings.left_mouse);
    if let Some(cat) = cat {
        coat::set_custom(cat);
    } else if !coat::set_active(&settings.coat) {
        coat::set_active("tuxedo");
    }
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
    pending_key: Option<usize>,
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
            pending_key: None,
        }
    }

    fn strike(
        &mut self,
        to: [f64; 3],
        now: std::time::Instant,
        key: Option<usize>,
    ) -> Option<usize> {
        self.from = self.pos;
        self.to = to;
        self.tap_at = Some(now);
        std::mem::replace(&mut self.pending_key, key)
    }

    fn update(
        &mut self,
        now: std::time::Instant,
        dt: f32,
        goal: Option<([f64; 3], f64)>,
    ) -> Option<usize> {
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
            let ease = |speed: f64| 1.0 - (-(dt as f64) * speed).exp();
            if self.held {
                let target = [self.to[0], self.to[1] - 0.04, self.to[2]];
                for (position, goal) in self.pos.iter_mut().zip(target) {
                    *position += (goal - *position) * ease(30.0);
                }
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
        if since >= STRIKE {
            self.pending_key.take()
        } else {
            None
        }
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
    privacy: bool,
    held: std::collections::HashMap<&'static str, (bool, std::time::Instant)>,
    chips: key_chips::KeyChips,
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
    last_frame: std::time::Instant,
    last_face: std::time::Instant,
    last_input: std::time::Instant,
    asleep: bool,
    tail_down: f32,
    sleep_after: f32,
    pending: Vec<sevenpaws_input::InputSample>,
    simulating: bool,
    petting: std::sync::Arc<std::sync::Mutex<petting::Petting>>,
    pet: petting::Petting,
    key_down: Vec<bool>,
    key_glow: Vec<f32>,
    mouse: mouse_motion::MouseMotion,
    last_key: std::time::Instant,
    lid: f32,
    blink_until: std::time::Instant,
    blink_at: std::time::Instant,
    act: Option<&'static str>,
    act_until: std::time::Instant,
    next_act: std::time::Instant,
    nod_max: f32,
    tail_sway: f32,
    ear_flick: f32,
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
    fn new(petting: std::sync::Arc<std::sync::Mutex<petting::Petting>>) -> Self {
        let now = std::time::Instant::now();
        Self {
            privacy: false,
            petting,
            pet: petting::Petting::default(),
            held: std::collections::HashMap::new(),
            chips: key_chips::KeyChips::default(),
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
            started: now,
            last_frame: now - Duration::from_millis(16),
            last_face: now,
            last_input: now,
            asleep: false,
            tail_down: 0.0,
            pending: Vec::new(),
            sleep_after: 300.0,
            simulating: false,
            key_down: vec![false; sevenpaws_render::key_count()],
            key_glow: vec![0.0; sevenpaws_render::key_count()],
            mouse: mouse_motion::MouseMotion::default(),
            last_key: now - Duration::from_secs(10),
            lid: 0.0,
            blink_until: now,
            blink_at: now + Duration::from_millis(2500),
            act: None,
            act_until: now,
            next_act: now + Duration::from_millis(7000),
            nod_max: 0.5,
            tail_sway: 0.0,
            ear_flick: 0.0,
            loaf: 0.0,
            curl: 0.0,
            low: 0.0,
            yawn: 0.0,
            tongue: 0.0,
            lid_act: false,
            idle_enabled: true,
        }
    }

    fn face(&mut self, now: std::time::Instant) -> sevenpaws_render::scene_render::FacePose {
        use std::time::Duration;
        if now > self.blink_at {
            self.blink_until = now + Duration::from_millis(130);
            // 2.6-5.6 s, deterministic enough without pulling in a RNG.
            let jitter = (now.elapsed().as_millis() % 3000) as f32 / 1000.0;
            self.blink_at = now + Duration::from_millis(2600 + (jitter * 1000.0) as u64);
        }
        let target = if self.asleep || self.lid_act || self.happy(now) || now < self.blink_until {
            1.0
        } else {
            0.0
        };
        let real_dt = now
            .duration_since(std::mem::replace(&mut self.last_face, now))
            .as_secs_f32()
            .min(1.0);
        let speed = if target > self.lid { 34.0 } else { 16.0 };
        self.lid += (target - self.lid) * (1.0 - (-real_dt * speed).exp());
        sevenpaws_render::scene_render::FacePose {
            lid: self.lid,
            gaze_x: self.gaze_x,
            gaze_y: self.gaze_y,
            joy: 0.0,
            mouth: self.yawn,
            tongue: self.tongue,
        }
    }

    /// Blocks for at most `max` waiting for the next input event. The event is
    /// parked in `pending` so the next `advance` still sees it.
    fn wait_event(
        &mut self,
        input: &std::sync::mpsc::Receiver<sevenpaws_input::InputSample>,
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
            f32::INFINITY
        } else {
            std::env::var("SEVENPAWS_SLEEP_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(minutes as f32 * 60.0)
        };
        if self.last_input.elapsed().as_secs_f32() < self.sleep_after {
            self.asleep = false;
        }
    }

    fn reset_keys(&mut self) {
        self.held.clear();
        self.chips.clear();
        self.key_down = vec![false; sevenpaws_render::key_count()];
        self.key_glow = vec![0.0; self.key_down.len()];
        for paw in [&mut self.left, &mut self.right] {
            paw.held = false;
            paw.pending_key = None;
        }
    }

    fn land_key(&mut self, index: usize, now: std::time::Instant) {
        let code = sevenpaws_render::layout::active().keys()[index].code;
        let held = self.held.contains_key(code);
        self.key_down[index] = held;
        self.key_glow[index] = 1.0;
        self.chips.land(index, held, now);
    }

    fn release_key(&mut self, code: &str, now: std::time::Instant) -> bool {
        let Some((screen_left, _)) = self.held.remove(code) else {
            return false;
        };
        if let Some(index) = sevenpaws_render::key_index(code) {
            self.key_down[index] = false;
            self.chips.release(index, now);
        }
        if !self.held.values().any(|&(left, _)| left == screen_left) {
            let paw = if screen_left {
                &mut self.left
            } else {
                &mut self.right
            };
            paw.held = false;
        }
        true
    }

    fn key_input(&mut self, code: &'static str, down: bool, at: std::time::Instant) -> bool {
        use sevenpaws_render::layout;
        if self.privacy {
            return false;
        }
        if !down {
            return self.release_key(code, at);
        }
        if self.held.contains_key(code) {
            return false;
        }

        let active_layout = layout::active();
        let index = active_layout.key_index(code);
        let screen_left = if code == "Space" && self.mouse.reaching(at) {
            layout::left_mouse()
        } else {
            !sevenpaws_input::keymap::is_left_hand(code)
        };
        let sign = if screen_left { -1.0 } else { 1.0 };
        let (x, z) = index
            .and_then(sevenpaws_render::key_position)
            .unwrap_or((sign * 0.8, 1.47));
        let center = active_layout.base_center_x() * layout::desk_direction();
        let half_width = active_layout.size().0 * layout::KB_UNIT / 2.0;
        self.look_offset = ((x - center) / half_width).clamp(-1.0, 1.0);
        let strike_x = if code == "Space" { x + sign * 0.3 } else { x };
        let paw = if screen_left {
            &mut self.left
        } else {
            &mut self.right
        };
        let previous = paw.strike([strike_x, 0.29, z], at, index);
        paw.held = true;
        if let Some(index) = previous {
            self.land_key(index, at);
        }
        self.held.insert(code, (screen_left, at));
        self.last_key = at;
        true
    }

    fn set_idle_actions(&mut self, enabled: bool) {
        self.idle_enabled = enabled;
    }

    fn set_simulating(&mut self, simulating: bool) {
        self.simulating = simulating;
    }

    /// Synthetic key state for the metric run; never used in production paths.
    fn simulate_key(&mut self, left_hand: bool, down: bool, now: std::time::Instant) {
        let code = if left_hand { "KeyQ" } else { "KeyP" };
        self.key_input(code, down, now);
    }

    fn busy(&self, now: std::time::Instant) -> bool {
        if self.asleep {
            return now.duration_since(self.last_input).as_secs_f32() < self.sleep_after + 0.9;
        }
        self.simulating
            || self.mouse.busy(now)
            || now.duration_since(self.last_key) < Duration::from_secs(3)
            || self.happy(now)
    }

    fn happy(&self, now: std::time::Instant) -> bool {
        self.pet.happy(now)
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
            relax: 0.0,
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
        window: sevenpaws_platform::OverlayWindow,
        input: &std::sync::mpsc::Receiver<sevenpaws_input::InputSample>,
        anim: &mut sevenpaws_render::scene_render::Anim,
        now: std::time::Instant,
    ) -> bool {
        use sevenpaws_input::{InputEvent, InputSample};
        use sevenpaws_render::layout;
        let active_layout = layout::active();
        let mut got_input = !self.pending.is_empty();
        let parked = std::mem::take(&mut self.pending);
        let events = parked.into_iter().chain(input.try_iter());
        for InputSample { event, at } in events {
            got_input = true;
            let wake = match event {
                InputEvent::Key { code, down } => self.key_input(code, down, at) && down,
                InputEvent::Tap { left } => {
                    // Left-hand tap works the screen-right paw, as in the
                    // reference's plainTap.
                    let paw = if left {
                        &mut self.right
                    } else {
                        &mut self.left
                    };
                    let x = if paw.side_left { -0.7 } else { 0.7 };
                    paw.strike([x, 0.29, 1.35], at, None);
                    self.last_key = at;
                    self.look_offset = 0.0;
                    true
                }
                InputEvent::MouseMoved { x, y } => {
                    if let Some((wx, wy)) = sevenpaws_platform::window_position(window) {
                        let (w, h) = (window.width as f32, window.height as f32);
                        let scale = sevenpaws_platform::window_scale(window);
                        self.mouse.moved(
                            ((x - wx) as f32 / w, (y - wy) as f32 / h),
                            (w / scale, h / scale),
                            active_layout,
                            at,
                        );
                    }
                    true
                }
                InputEvent::MouseButton { button, down } => self.mouse.button(button, down, at),
                InputEvent::MouseWheel { direction } => {
                    self.mouse
                        .scroll(direction, at, at.duration_since(self.started));
                    true
                }
            };
            if wake {
                self.last_input = at;
                if self.asleep {
                    self.asleep = false;
                    self.blink_until = at + Duration::from_millis(320);
                    self.blink_at = at + Duration::from_millis(620);
                }
            }
        }
        let pet_generation = self.pet.generation;
        self.step(anim, (window.width, window.height), now);
        got_input || self.pet.generation != pet_generation
    }

    fn step(
        &mut self,
        anim: &mut sevenpaws_render::scene_render::Anim,
        view: (u32, u32),
        now: std::time::Instant,
    ) {
        // One snapshot also preserves presses released between render frames.
        let pet = *self.petting.lock().unwrap();
        if pet.generation != self.pet.generation
            && let Some(at) = pet.pressed_at
        {
            // Keyboard/mouse events may already have a newer timestamp.
            self.last_input = self.last_input.max(at);
            if self.asleep {
                self.asleep = false;
                self.blink_until = at + Duration::from_millis(320);
                self.blink_at = at + Duration::from_millis(620);
            }
            self.act = None;
            let gap = 6000 + (at.duration_since(self.started).as_millis() % 5000) as u64;
            self.next_act = at + Duration::from_millis(gap);
        }
        self.pet = pet;
        let happy = self.happy(now);

        while let Some(code) = self.held.iter().find_map(|(&code, &(_, at))| {
            (now.duration_since(at) >= key_chips::HOLD_LIMIT).then_some(code)
        }) {
            self.release_key(code, now);
        }
        let dt = now
            .duration_since(std::mem::replace(&mut self.last_frame, now))
            .as_secs_f32()
            .min(0.05);
        self.mouse.decay(dt);
        let ease = |speed: f64| 1.0 - (-(dt as f64) * speed).exp();

        let since = |at: std::time::Instant| now.duration_since(at);
        let typing = since(self.last_key) < std::time::Duration::from_millis(3000);
        let hover = since(self.last_key) < std::time::Duration::from_millis(900);
        self.asleep = since(self.last_input).as_secs_f32() > self.sleep_after;
        let asleep = self.asleep;
        // Paw on the mouse / whole attention on the mouse.
        let mouse_on = !asleep && self.mouse.reaching(now);
        let mousing = !asleep && self.mouse.following(now, self.last_key);
        self.mouse_lean += ((mousing as u8 as f32) - self.mouse_lean) * ease(6.0) as f32;

        // Idle actions: once the cat has been calm for 3.5 s it picks an idle
        // action every 7-15 s — the reference's pool and durations.
        let calm = self.idle_enabled
            && !typing
            && !asleep
            && !happy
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
        let excited = typing || mousing || self.pet.held;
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
        let mouse_goal = self.mouse.pose(now, asleep).paw_target();
        let mouse_paw_left = !sevenpaws_render::layout::left_mouse();
        let t_secs = since(self.started).as_secs_f64();
        let t_ms = t_secs * 1000.0;
        let hover_goal = |paw: &Paw, phase: f64| {
            if hover {
                let bob = (t_ms / 240.0 + phase).sin() * 0.004;
                Some((
                    [
                        paw.rest[0] * 2.0,
                        1.1 * 0.98 + bob,
                        0.9 + self.fwd as f64 * 0.6,
                    ],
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
        let landed = [
            self.left.update(now, dt, left_goal),
            self.right.update(now, dt, right_goal),
        ];
        for index in landed.into_iter().flatten() {
            self.land_key(index, now);
        }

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
        let desk_direction = sevenpaws_render::layout::desk_direction() as f32;
        let target_shear =
            (reach * 0.13).clamp(-0.2, 0.2) as f32 - desk_direction * self.mouse_lean * 0.24;
        self.shear += (target_shear - self.shear) * ease(9.0) as f32;

        let mut far_z: f64 = 0.0;
        for paw in [&self.left, &self.right] {
            if paw.held
                || paw
                    .tap_at
                    .is_some_and(|at| since(at) < Duration::from_millis(260))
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

        self.phase += dt * if asleep { 0.9 } else { 1.7 };
        anim.breath = self.phase.sin();
        anim.shear_x = self.shear;
        anim.fwd = self.fwd;
        anim.head_drop = 0.018 * anim.breath - if asleep { 0.14 } else { 0.0 };

        // Head: watch the cursor relative to where the head sits on screen.
        let looking = typing && since(self.last_key) < std::time::Duration::from_millis(1000);
        let look = if looking {
            self.look_offset.clamp(-1.0, 1.0) as f32
        } else {
            0.0
        };
        let pointer = self.mouse.pointer();
        let follow = pointer.filter(|_| mousing).map(|(x, y)| {
            let (hx, hy) = sevenpaws_render::head_screen(view.0, view.1, *anim);
            (x - hx, y - hy)
        });
        let (px, py) = pointer.unwrap_or_default();
        let turn_target = if asleep {
            0.0
        } else if let Some((pdx, _)) = follow {
            (pdx * 0.5).clamp(-0.4, 0.4)
        } else if mousing {
            -0.36 * desk_direction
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
        } else if !typing {
            px.clamp(-1.0, 1.0) * 0.22
        } else {
            0.0
        };
        let nod_target = if asleep {
            // The reference caps pitch at 0.5 rad (the dozing head); anything
            // steeper folds the muzzle into the skull.
            self.nod_max
        } else if yawning {
            -0.3 * yawn
        } else if happy {
            -0.12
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
        } else if let Some((_, pdy)) = follow {
            (pdy * 0.5).clamp(-0.28, 0.4)
        } else if mousing {
            0.22
        } else if !typing {
            (py * 0.2).clamp(-0.16, 0.2)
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
        } else if happy {
            self.pet.side as f32 * 0.1 + (t_ms / 330.0).sin() as f32 * 0.06
        } else {
            0.0
        };
        self.turn += (turn_target - self.turn) * ease(7.0) as f32;
        self.nod += (nod_target - self.nod) * ease(6.0) as f32;
        self.tilt += (tilt_target - self.tilt) * ease(5.0) as f32;

        // Eyes: at the cursor (relative), at the pressed key, or at the mouse.
        let (gx, gy) = if let Some((pdx, pdy)) = follow {
            ((pdx * 2.2).clamp(-1.0, 1.0), (pdy * 2.2).clamp(-1.0, 1.0))
        } else if mousing {
            (-0.8 * desk_direction, 1.0)
        } else if looking {
            (look * 0.5, 1.0)
        } else {
            ((px * 1.2).clamp(-1.0, 1.0), (py * 1.3).clamp(-1.0, 1.0))
        };
        self.gaze_x += (gx - self.gaze_x) * ease(9.0) as f32;
        self.gaze_y += (gy - self.gaze_y) * ease(9.0) as f32;

        anim.turn = self.turn;
        anim.nod = self.nod;
        anim.tilt = self.tilt;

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

        self.ear_flick = if act == Some("ear") {
            ((act_left / 0.42 * std::f64::consts::TAU).sin() * 0.28) as f32
        } else {
            0.0
        };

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

#[cfg(all(test, windows))]
mod motion_tests {
    use super::*;

    #[test]
    fn purr_switches_control_only_their_matching_activity() {
        let mut settings = sevenpaws_config::AppSettings::default();
        assert_eq!(purr_intensity(&settings, false, false), 0.0);
        assert_eq!(purr_intensity(&settings, true, false), 0.85);
        assert_eq!(purr_intensity(&settings, true, true), 0.0);
        settings.purr_pet = false;
        settings.purr_sleep = true;
        assert_eq!(purr_intensity(&settings, true, false), 0.0);
        assert_eq!(purr_intensity(&settings, false, true), 0.4);
        settings.purr_sleep = false;
        assert_eq!(purr_intensity(&settings, false, true), 0.0);
    }
    use sevenpaws_input::MouseButton;
    use sevenpaws_render::{layout, scene_render::Anim};

    const VIEW: (u32, u32) = (396, 288);

    fn petting_pose() -> Pose {
        let mut pose = Pose::new(Default::default());
        pose.last_frame = pose.started;
        pose.blink_at = pose.started + Duration::from_secs(3600);
        pose
    }

    fn pet_event(pose: &Pose, side: i8, at: std::time::Instant) {
        pose.petting.lock().unwrap().event(side, at);
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
    }

    #[test]
    fn happy_tilt_uses_the_initial_side_and_elapsed_phase_with_happy_nod() {
        for side in [1, -1] {
            let mut pose = petting_pose();
            let mut anim = Anim::default();
            let start = pose.started;
            let at = |ms| start + Duration::from_millis(ms);
            pet_event(&pose, side, start);
            pose.step(&mut anim, VIEW, at(50));
            let tilt_target = side as f32 * 0.1 + (50.0_f64 / 330.0).sin() as f32 * 0.06;
            let tilt_ease = 1.0 - (-0.05_f32 * 5.0).exp();
            assert_close(anim.tilt, tilt_target * tilt_ease);
            assert_close(anim.nod, -0.12 * (1.0 - (-0.05_f32 * 6.0).exp()));
            assert!(anim.tilt * side as f32 > 0.0);

            let previous = anim.tilt;
            pet_event(&pose, -side, at(60));
            pose.step(&mut anim, VIEW, at(100));
            let tilt_target = side as f32 * 0.1 + (100.0_f64 / 330.0).sin() as f32 * 0.06;
            assert_close(anim.tilt, previous + (tilt_target - previous) * tilt_ease);
            assert_eq!(pose.pet.side, side);
            assert_eq!(pose.last_input, start);
        }
    }

    #[test]
    fn happy_closes_current_lids_without_blush_or_outward_ear_relaxation() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let now = start + Duration::from_millis(100);
        pet_event(&pose, 1, start);
        pose.step(&mut anim, VIEW, now);
        let face = pose.face(now);
        assert_close(face.lid, 1.0 - (-0.1_f32 * 34.0).exp());
        assert_eq!(face.joy, 0.0);
        assert_eq!(pose.ears().relax, 0.0);
        assert_eq!(pose.ears().flick, 0.0);
        assert!(pose.happy(now) && pose.busy(now));
    }

    #[test]
    fn fast_taps_wake_and_cancel_idle_actions_once_per_press_generation() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pose.last_input = start - Duration::from_secs(600);
        pose.asleep = true;
        pose.act = Some("groom");
        pose.act_until = at(5000);
        pet_event(&pose, -1, at(40));
        pet_event(&pose, 0, at(41));
        pose.step(&mut anim, VIEW, at(64));
        assert!(!pose.is_asleep() && pose.happy(at(64)));
        assert!(!pose.pet.held);
        assert_eq!(pose.last_input, at(40));
        assert_eq!(pose.blink_until, at(360));
        assert_eq!(pose.blink_at, at(660));
        assert_eq!(pose.act, None);
        assert_eq!(pose.pet.generation, 1);
        assert_eq!(pose.next_act, at(6080));
        pose.step(&mut anim, VIEW, at(80));
        assert_eq!(pose.last_input, at(40));
        assert_eq!(pose.blink_until, at(360));
        assert_eq!(pose.next_act, at(6080));

        pose.asleep = true;
        pose.act = Some("ear");
        pet_event(&pose, 1, at(100));
        pet_event(&pose, 0, at(101));
        pose.step(&mut anim, VIEW, at(112));
        assert!(!pose.is_asleep());
        assert_eq!(pose.last_input, at(100));
        assert_eq!(pose.blink_until, at(420));
        assert_eq!(pose.blink_at, at(720));
        assert_eq!(pose.act, None);
        assert_eq!(pose.pet.generation, 2);
        pet_event(&pose, 0, at(600));
        pose.step(&mut anim, VIEW, at(700));
        assert_eq!(pose.last_input, at(100));
        assert!(pose.happy(at(1000)));
        assert!(!pose.happy(at(1001)));
    }

    #[test]
    fn release_happiness_and_busy_end_at_900ms_and_lids_reopen() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pet_event(&pose, 1, start);
        pose.step(&mut anim, VIEW, start);
        pose.face(start);
        pose.step(&mut anim, VIEW, at(100));
        pose.face(at(100));
        pet_event(&pose, 0, at(100));
        pose.step(&mut anim, VIEW, at(999));
        assert!(pose.happy(at(999)) && pose.busy(at(999)));
        assert!(!pose.pet.held);
        let closed = pose.face(at(999)).lid;
        assert!(closed > 0.999);
        pose.step(&mut anim, VIEW, at(1000));
        assert!(!pose.happy(at(1000)) && !pose.busy(at(1000)));
        assert_close(pose.face(at(1000)).lid, closed * (-0.001_f32 * 16.0).exp());
        assert_eq!(pose.last_input, start);
        assert_eq!(pose.ears().relax, 0.0);
    }

    #[test]
    fn holding_does_not_refresh_idle_time_and_sleep_has_pose_priority() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pose.sleep_after = 0.1;
        pet_event(&pose, 1, start);
        pose.step(&mut anim, VIEW, start);
        pose.step(&mut anim, VIEW, at(50));
        let (nod, tilt) = (anim.nod, anim.tilt);
        pose.step(&mut anim, VIEW, at(101));
        assert!(pose.is_asleep() && pose.happy(at(101)));
        assert_close(
            anim.nod,
            nod + (0.5 - nod) * (1.0 - (-0.05_f32 * 6.0).exp()),
        );
        assert_close(
            anim.tilt,
            tilt + (0.16 - tilt) * (1.0 - (-0.05_f32 * 5.0).exp()),
        );
        assert!(pose.face(at(101)).lid > 0.96);
        pose.step(&mut anim, VIEW, at(2000));
        assert!(pose.is_asleep() && pose.pet.held && pose.happy(at(2000)));
        assert!(
            !pose.busy(at(2000)),
            "deep sleep keeps its existing frame priority"
        );
        assert_eq!(pose.last_input, start);
    }

    #[test]
    fn held_not_release_happiness_accelerates_loaf_and_curl_recovery() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pose.loaf = 1.0;
        pose.curl = 1.0;
        pose.act = Some("loaf");
        pet_event(&pose, -1, start);
        pose.step(&mut anim, VIEW, at(50));
        let held_recovery = (-0.05_f32 * 8.0).exp();
        assert_close(pose.loaf, held_recovery);
        assert_close(pose.curl, held_recovery);
        pet_event(&pose, 0, at(50));
        pose.step(&mut anim, VIEW, at(100));
        assert!(pose.happy(at(100)) && !pose.pet.held);
        assert_close(pose.loaf, held_recovery * (-0.05_f32 * 4.0).exp());
        assert_close(pose.curl, held_recovery * (-0.05_f32 * 3.5).exp());
    }

    #[test]
    fn happy_excludes_calm_until_the_release_deadline() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pose.sleep_after = f32::INFINITY;
        pose.next_act = start;
        pet_event(&pose, 1, start);
        pose.step(&mut anim, VIEW, at(8000));
        assert_eq!(pose.act, None);
        assert!(pose.busy(at(8000)));
        pet_event(&pose, 0, at(8000));
        pose.step(&mut anim, VIEW, at(8899));
        assert_eq!(pose.act, None);
        pose.step(&mut anim, VIEW, at(8900));
        assert!(!pose.happy(at(8900)));
        assert!(pose.act.is_some());
        assert_eq!(pose.last_input, start);
    }

    #[test]
    fn happy_keeps_mouse_typing_turn_gaze_and_paws_active() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pet_event(&pose, 1, start);
        pose.mouse
            .moved((1.2, 0.85), (396.0, 288.0), layout::LayoutId::K65, at(16));
        pose.step(&mut anim, VIEW, at(32));
        assert!(pose.face(at(32)).gaze_x.abs() > 0.001);
        assert!(
            paw_moved(pose.left.pos, pose.left.rest) || paw_moved(pose.right.pos, pose.right.rest)
        );
        pose.mouse.button(MouseButton::Left, true, at(40));
        assert!(pose.key_input("KeyA", true, at(48)));
        pose.step(&mut anim, VIEW, at(128));
        assert!(pose.key_down[layout::active().key_index("KeyA").unwrap()]);
        assert!(pose.right.held);
        assert!(pose.mouse.pose(at(128), false).pressed);
        assert!(anim.turn.abs() > 0.001 && anim.nod < 0.0);
        assert!(pose.face(at(128)).gaze_y > 0.0);
        assert!(pose.happy(at(128)));
        assert_eq!(pose.pet.side, 1);
    }

    #[test]
    fn eyelid_closing_and_reopening_rates_match_at_30_60_and_120hz() {
        for hz in [30, 60, 120] {
            let mut pose = petting_pose();
            let start = pose.started;
            pose.lid_act = true;
            for frame in 1..=hz / 10 {
                pose.face(start + Duration::from_secs_f64(f64::from(frame) / f64::from(hz)));
            }
            let closed = pose.lid;
            assert_close(closed, 1.0 - (-0.1_f32 * 34.0).exp());
            pose.lid_act = false;
            for frame in 1..=hz / 10 {
                pose.face(
                    start
                        + Duration::from_millis(100)
                        + Duration::from_secs_f64(f64::from(frame) / f64::from(hz)),
                );
            }
            assert_close(pose.lid, closed * (-0.1_f32 * 16.0).exp());
        }
    }

    #[test]
    fn eyelids_use_real_elapsed_time_capped_at_one_second() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        pose.lid = 1.0;
        pose.step(&mut anim, VIEW, at(500));
        assert_close(pose.face(at(500)).lid, (-0.5_f32 * 16.0).exp());
        pose.lid = 1.0;
        let capped = pose.face(at(2500)).lid;
        assert!(capped > 5e-8 && capped < 2e-7);
        assert_eq!(
            pose.face(at(2500)).lid,
            capped,
            "zero elapsed time does not advance lids"
        );
    }

    #[test]
    fn happy_purr_includes_release_tail_respects_switches_and_prioritizes_sleep() {
        let mut pose = petting_pose();
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        let check = |pose: &Pose, now, sleeping| {
            for purr_pet in [false, true] {
                for purr_sleep in [false, true] {
                    let settings = sevenpaws_config::AppSettings {
                        purr_pet,
                        purr_sleep,
                        ..Default::default()
                    };
                    let expected = if sleeping {
                        if purr_sleep { 0.4 } else { 0.0 }
                    } else if pose.happy(now) && purr_pet {
                        0.85
                    } else {
                        0.0
                    };
                    assert_eq!(
                        purr_intensity(&settings, pose.happy(now), pose.is_asleep()),
                        expected
                    );
                }
            }
        };
        pet_event(&pose, -1, start);
        pose.step(&mut anim, VIEW, start);
        check(&pose, start, false);
        pet_event(&pose, 0, at(20));
        pose.step(&mut anim, VIEW, at(919));
        assert!(pose.happy(at(919)) && !pose.pet.held);
        check(&pose, at(919), false);
        pose.sleep_after = 0.1;
        pose.step(&mut anim, VIEW, at(919));
        assert!(pose.is_asleep() && pose.happy(at(919)));
        check(&pose, at(919), true);
        pose.sleep_after = f32::INFINITY;
        pose.step(&mut anim, VIEW, at(920));
        assert!(!pose.happy(at(920)));
        check(&pose, at(920), false);
    }

    #[test]
    fn key_chips_follow_contacts_releases_and_privacy() {
        let mut pose = Pose::new(Default::default());
        let mut anim = Anim::default();
        let start = pose.started;
        let at = |ms| start + Duration::from_millis(ms);
        let view = (396, 288);
        let a = layout::active().key_index("KeyA").unwrap();
        let s = layout::active().key_index("KeyS").unwrap();
        pose.chips.enable(true);

        assert!(pose.key_input("KeyA", true, at(0)));
        assert!(!pose.key_input("KeyA", true, at(10)));
        assert!(!pose.chips.update(at(10)));
        assert!(!pose.key_down[a]);
        assert!(pose.key_input("KeyA", false, at(20)));
        pose.step(&mut anim, view, at(75));
        assert!(!pose.chips.update(at(75)));
        pose.step(&mut anim, view, at(76));
        assert!(pose.chips.update(at(156)));
        assert_eq!(pose.chips.frame.len(), 1);
        assert_eq!(pose.chips.frame[0].label, "A");
        assert!(!pose.key_down[a]);

        pose.key_input("KeyS", true, at(200));
        pose.key_input("KeyA", true, at(225));
        assert!(
            pose.key_down[s],
            "the next strike lands the same paw's pending key"
        );
        pose.step(&mut anim, view, at(310));
        assert!(pose.key_down[a]);
        pose.key_input("KeyA", false, at(315));
        assert!(
            pose.right.held,
            "another key from that paw is still pressed"
        );
        pose.step(&mut anim, view, at(1600));
        assert!(!pose.key_down[s]);
        assert!(!pose.right.held);
        assert!(pose.chips.update(at(1600)));
        assert!(pose.chips.frame.is_empty());

        pose.key_input("Escape", true, at(1650));
        pose.step(&mut anim, view, at(1730));
        assert!(
            !pose.chips.update(at(1730)),
            "the 65% board has no Escape key"
        );
        pose.key_input("KeyA", true, at(1800));
        pose.reset_keys();
        pose.privacy = true;
        pose.chips.enable(false);
        assert!(!pose.key_input("KeyS", true, at(1830)));
        pose.step(&mut anim, view, at(1930));
        assert!(!pose.chips.update(at(1930)));
        assert!(pose.key_down.iter().all(|&pressed| !pressed));
    }

    #[test]
    fn mouse_reach_gaze_and_typing_can_overlap_on_either_side() {
        for left_mouse in [false, true] {
            layout::set_left_mouse(left_mouse);
            let screen_sign = if left_mouse { 1.0 } else { -1.0 };
            let mut pose = Pose::new(Default::default());
            let mut anim = Anim::default();
            let start = pose.started;
            let at = |ms| start + Duration::from_millis(ms);
            let viewport = (396, 288);
            let mouse_x = if left_mouse { 1.8 } else { -0.8 };
            for ms in (0..=416).step_by(16) {
                if ms % 32 == 0 {
                    pose.mouse.moved(
                        (mouse_x, 0.85),
                        (396.0, 288.0),
                        layout::LayoutId::K65,
                        at(ms),
                    );
                }
                pose.step(&mut anim, viewport, at(ms));
            }
            assert!(anim.shear_x * screen_sign > 0.22);
            assert!(anim.turn * screen_sign > 0.1);
            let mouse_paw = |p: &Pose| if left_mouse { p.right.pos } else { p.left.pos };
            let other_paw = |p: &Pose| if left_mouse { p.left.pos } else { p.right.pos };
            let unpressed = pose.mouse.pose(at(416), false).paw_target();
            assert!((mouse_paw(&pose)[0] - unpressed[0]).abs() < 0.01);
            assert_eq!(other_paw(&pose)[2], 0.76);

            pose.mouse.button(MouseButton::Left, true, at(432));
            for ms in (432..=656).step_by(16) {
                pose.step(&mut anim, viewport, at(ms));
            }
            assert!((mouse_paw(&pose)[1] - 0.25).abs() < 0.002);
            pose.mouse.button(MouseButton::Left, false, at(672));
            pose.last_key = at(688);
            pose.look_offset = -0.8 * f64::from(screen_sign);
            for ms in (688..=1152).step_by(16) {
                pose.step(&mut anim, viewport, at(ms));
            }
            assert!(anim.turn * screen_sign < -0.1);
            assert!((mouse_paw(&pose)[1] - 0.3).abs() < 0.002);
            assert!(other_paw(&pose)[1] > 1.0);
            for ms in (1168..=2704).step_by(16) {
                pose.step(&mut anim, viewport, at(ms));
            }
            assert!((mouse_paw(&pose)[1] - 0.11).abs() < 0.006);
            assert!(anim.shear_x.abs() < 0.02);
        }
        layout::set_left_mouse(false);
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
    let settings_path = parse_value(&shot_args, "--settings")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(sevenpaws_config::config_path);
    let custom_cats = sevenpaws_config::cats::load(&settings_path).unwrap_or_default();
    let mut settings = sevenpaws_config::load(&settings_path);
    settings.keyboard_layout = layout.id().into();
    if let Some(id) = parse_value(&shot_args, "--coat") {
        settings.coat = id;
    }
    let custom = custom_cats.iter().find(|cat| cat.id == settings.coat);
    select_scene(&settings, custom);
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
    let key = parse_value(&shot_args, "--key").and_then(|code| layout.key_index(&code));
    if let Some(index) = key {
        key_down[index] = true;
        key_glow[index] = 1.0;
    }
    let chip = key
        .filter(|_| shot_args.iter().any(|arg| arg == "--key-label"))
        .map(|i| {
            let (x, z) = sevenpaws_render::key_position(i).unwrap();
            sevenpaws_render::scene_render::KeyChip {
                label: layout.keys()[i].label,
                anchor: [x as f32, z as f32],
                rise: 0.0,
                scale: 1.0,
                opacity: 1.0,
            }
        });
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
        chips: chip.as_slice(),
        chip_dpi: 1.0,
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
