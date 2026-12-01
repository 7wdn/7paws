//! 7paws native entry point (Phase 0 scaffold).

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
    let running = Arc::new(AtomicBool::new(true));
    let render_handle: Arc<Mutex<Option<std::thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));

    // Position persistence only touches an explicitly chosen file: a preview
    // must never rewrite the installed app's settings.
    let settings_path = parse_value(args, "--settings").map(std::path::PathBuf::from);
    let start_position = settings_path
        .as_deref()
        .and_then(sevenpaws_config::load_window_position)
        .map(|p| (p.x, p.y));

    let privacy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        args.iter().any(|arg| arg == "--privacy"),
    ));
    let input_events = match sevenpaws_input::start(std::sync::Arc::clone(&privacy)) {
        Ok(receiver) => receiver,
        Err(err) => {
            eprintln!("[7paws] failed to start input hooks: {err}");
            std::process::exit(1);
        }
    };

    let (event_sender, event_receiver) = std::sync::mpsc::channel();
    sevenpaws_platform::set_event_sink(event_sender);
    std::thread::spawn(move || {
        for event in event_receiver {
            println!("[7paws] event: {event:?}");
        }
    });

    {
        let render_running = Arc::clone(&running);
        let handle_slot = Arc::clone(&render_handle);
        let input_events = input_events;

        sevenpaws_ui::run(move |_cx| {
            let window = match sevenpaws_platform::create_overlay(396, 288, start_position) {
                Ok(window) => window,
                Err(err) => {
                    eprintln!("[7paws] failed to create overlay window: {err}");
                    std::process::exit(1);
                }
            };
            println!(
                "[7paws] overlay created ({}x{}) on the GPUI main thread, auto-close in {seconds}s",
                window.width, window.height
            );

            if seconds > 0 {
                sevenpaws_platform::close_after(window, seconds);
            }
            sevenpaws_platform::start_topmost_guard(window);

            if let Some(path) = settings_path.clone() {
                start_position_watcher(window, path, Arc::clone(&render_running));
            }

            let handle = std::thread::spawn(move || {
                render_loop(window, &render_running, input_events);
            });
            *handle_slot.lock().unwrap() = Some(handle);
        });
    }

    running.store(false, Ordering::Release);
    if let Some(handle) = render_handle.lock().unwrap().take()
        && handle.join().is_err()
    {
        eprintln!("[7paws] render thread panicked");
    }
    println!("[7paws] spike finished");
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
) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let mut renderer =
        match sevenpaws_render::scene_render::SceneRenderer::new(window.width, window.height) {
            Ok(renderer) => renderer,
            Err(err) => {
                eprintln!("[7paws] renderer init failed: {err}");
                return;
            }
        };
    let mut canvas = match sevenpaws_platform::LayeredCanvas::new(window.width, window.height) {
        Ok(canvas) => canvas,
        Err(err) => {
            eprintln!("[7paws] layered canvas init failed: {err}");
            return;
        }
    };
    sevenpaws_platform::set_hit_regions(renderer.hit_regions());
    println!(
        "[7paws] hit regions: {:?}",
        renderer
            .hit_regions()
            .iter()
            .map(|r| format!("[{:.3},{:.3},{:.3},{:.3}]", r[0], r[1], r[2], r[3]))
            .collect::<Vec<_>>()
    );

    let frame_budget = Duration::from_millis(16);
    let mut next_frame = Instant::now();
    let mut frames: u64 = 0;
    let mut anim = sevenpaws_render::scene_render::Anim::default();
    let mut pose = Pose::new(window);

    while running.load(Ordering::Acquire) {
        let frame_start = Instant::now();
        pose.advance(&input, &mut anim, frame_start);
        let pixels = renderer.render(anim);
        canvas.present(window, &pixels);
        frames += 1;
        if frames.is_multiple_of(60) {
            println!("[7paws] presented {frames} frames");
        }

        next_frame += frame_budget;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep(next_frame - now);
        } else {
            next_frame = now;
        }
    }
    println!("[7paws] render loop stopped after {frames} frames");
}

/// Turns input events into the shader's pose extras: each hand drives its paw,
/// privacy taps pulse it, and the cursor leans the body.
#[cfg(windows)]
struct Pose {
    window: sevenpaws_platform::OverlayWindow,
    held: std::collections::HashSet<&'static str>,
    pulse_left: f32,
    pulse_right: f32,
    lean_target: f32,
}

#[cfg(windows)]
impl Pose {
    fn new(window: sevenpaws_platform::OverlayWindow) -> Self {
        Self {
            window,
            held: std::collections::HashSet::new(),
            pulse_left: 0.0,
            pulse_right: 0.0,
            lean_target: 0.0,
        }
    }

    fn advance(
        &mut self,
        input: &std::sync::mpsc::Receiver<sevenpaws_input::InputEvent>,
        anim: &mut sevenpaws_render::scene_render::Anim,
        now: std::time::Instant,
    ) {
        let dt = 0.016f32;
        while let Ok(event) = input.try_recv() {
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
                    } else {
                        self.held.remove(&code);
                    }
                }
                sevenpaws_input::InputEvent::Tap { left } => {
                    println!("[7paws] privacy tap left={left}");
                    if left {
                        self.pulse_right = 0.12;
                    } else {
                        self.pulse_left = 0.12;
                    }
                }
                sevenpaws_input::InputEvent::MouseMoved { x, y } => {
                    if let Some((wx, wy)) = sevenpaws_platform::window_position(self.window) {
                        let nx = (x - wx) as f32 / self.window.width as f32;
                        let _ = y - wy;
                        self.lean_target = ((nx * 2.0) - 1.0).clamp(-1.0, 1.0) * 0.10;
                    }
                }
            }
        }

        let left_held = self
            .held
            .iter()
            .any(|code| !sevenpaws_input::keymap::is_left_hand(code));
        let right_held = self
            .held
            .iter()
            .any(|code| sevenpaws_input::keymap::is_left_hand(code));
        self.pulse_left = (self.pulse_left - dt).max(0.0);
        self.pulse_right = (self.pulse_right - dt).max(0.0);

        let target_left = if left_held || self.pulse_left > 0.0 {
            1.0
        } else {
            0.0
        };
        let target_right = if right_held || self.pulse_right > 0.0 {
            1.0
        } else {
            0.0
        };
        anim.paw_left += (target_left - anim.paw_left) * (dt / 0.075).min(1.0);
        anim.paw_right += (target_right - anim.paw_right) * (dt / 0.075).min(1.0);
        anim.lean += (self.lean_target - anim.lean) * (dt / 0.12).min(1.0);
        let _ = now;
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
    let (width, height) = parse_value(&std::env::args().skip(1).collect::<Vec<_>>(), "--size")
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
    let anim = sevenpaws_render::scene_render::Anim {
        paw_left: parse_float("--paw-left").unwrap_or(0.0),
        paw_right: parse_float("--paw-right").unwrap_or(0.0),
        lean: parse_float("--lean").unwrap_or(0.0),
    };
    let pixels = renderer.render(anim);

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
