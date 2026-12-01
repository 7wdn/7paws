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

    {
        let render_running = Arc::clone(&running);
        let handle_slot = Arc::clone(&render_handle);

        sevenpaws_ui::run(move |_cx| {
            let window = match sevenpaws_platform::create_overlay(396, 288) {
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

            let handle = std::thread::spawn(move || {
                render_loop(window, &render_running);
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

#[cfg(windows)]
fn render_loop(window: sevenpaws_platform::OverlayWindow, running: &std::sync::atomic::AtomicBool) {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let mut renderer = match sevenpaws_render::spike::Offscreen::new(window.width, window.height) {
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

    let frame_budget = Duration::from_millis(16);
    let mut next_frame = Instant::now();
    let mut frames: u64 = 0;

    while running.load(Ordering::Acquire) {
        // Premultiplied amber at ~55% alpha: visibly translucent over the desktop.
        let pixels = renderer.clear_with([0.45, 0.16, 0.05, 0.55]);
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

#[cfg(windows)]
fn parse_seconds(args: &[String]) -> Option<u64> {
    args.iter()
        .position(|arg| arg == "--seconds")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse().ok())
}
