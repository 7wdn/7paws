//! Bounded edges and one cursor sample shared with the listen-only callback.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use crate::macos_filter::{Filter, Raw};
use crate::{InputEvent, InputSample};

pub(crate) const MOTION_INTERVAL: Duration = Duration::from_millis(33);
const QUEUE_CAPACITY: usize = 1024;

#[derive(Default)]
struct Motion {
    position: AtomicU64,
    pending: AtomicBool,
    notified: AtomicBool,
}

pub(crate) struct CaptureSender {
    sender: SyncSender<Raw>,
    motion: Arc<Motion>,
    recovering: Arc<AtomicBool>,
    last_mouse: Cell<Option<(i32, i32)>>,
    last_wheel: Cell<Option<(Instant, i8)>>,
}

pub(crate) struct CaptureReceiver {
    receiver: Receiver<Raw>,
    motion: Arc<Motion>,
    recovering: Arc<AtomicBool>,
}

pub(crate) fn channel() -> (CaptureSender, CaptureReceiver) {
    channel_with_capacity(QUEUE_CAPACITY)
}

pub(crate) fn filter_events(
    receiver: CaptureReceiver,
    sender: SyncSender<InputSample>,
    privacy: &AtomicBool,
) {
    let mut filter = Filter::default();
    let mut next_motion = Instant::now();
    loop {
        if receiver.recovery_needed() {
            for event in filter.release_all(privacy.load(Ordering::Relaxed)) {
                if matches!(event, InputEvent::Key { .. }) && privacy.load(Ordering::Relaxed) {
                    continue;
                }
                if sender
                    .send(InputSample {
                        event,
                        at: Instant::now(),
                    })
                    .is_err()
                {
                    return;
                }
            }
            receiver.finish_recovery();
        }
        let now = Instant::now();
        if now >= next_motion
            && let Some(raw) = receiver.take_motion()
        {
            if let Some(event) = filter.apply(raw, privacy.load(Ordering::Relaxed), now)
                && sender.send(InputSample { event, at: now }).is_err()
            {
                return;
            }
            next_motion = now + MOTION_INTERVAL;
        }
        let timeout = receiver
            .motion_pending()
            .then(|| next_motion.saturating_duration_since(Instant::now()));
        let raw = match receiver.receive(timeout) {
            Ok(raw) => raw,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let now = Instant::now();
        if let Some(event) = filter.apply(raw, privacy.load(Ordering::Relaxed), now)
            && sender.send(InputSample { event, at: now }).is_err()
        {
            return;
        }
    }
}

fn channel_with_capacity(capacity: usize) -> (CaptureSender, CaptureReceiver) {
    let (sender, receiver) = mpsc::sync_channel(capacity);
    let motion = Arc::new(Motion::default());
    let recovering = Arc::new(AtomicBool::new(false));
    (
        CaptureSender {
            sender,
            motion: Arc::clone(&motion),
            recovering: Arc::clone(&recovering),
            last_mouse: Cell::new(None),
            last_wheel: Cell::new(None),
        },
        CaptureReceiver {
            receiver,
            motion,
            recovering,
        },
    )
}

impl CaptureSender {
    /// Called by a single event-tap thread; it never waits for the consumer.
    pub(crate) fn push(&self, raw: Raw, now: Instant) {
        if !matches!(raw, Raw::Mouse { .. }) && self.recovering.load(Ordering::Acquire) {
            return;
        }
        match raw {
            Raw::Mouse { x, y } => {
                if self.last_mouse.get() == Some((x, y)) {
                    return;
                }
                self.last_mouse.set(Some((x, y)));
                let packed = (u64::from(x as u32) << 32) | u64::from(y as u32);
                self.motion.position.store(packed, Ordering::Release);
                self.motion.pending.store(true, Ordering::Release);
                if !self.motion.notified.swap(true, Ordering::AcqRel) {
                    self.enqueue(Raw::MotionReady);
                }
            }
            Raw::Wheel(delta) => {
                let direction = delta.signum() as i8;
                if direction == 0
                    || self.last_wheel.get().is_some_and(|(at, previous)| {
                        previous == direction && now.duration_since(at) < MOTION_INTERVAL
                    })
                {
                    return;
                }
                self.last_wheel.set(Some((now, direction)));
                self.enqueue(raw);
            }
            _ => self.enqueue(raw),
        }
    }

    fn enqueue(&self, raw: Raw) {
        if let Err(TrySendError::Full(_)) = self.sender.try_send(raw) {
            // Stop accepting edges until the consumer releases its known pressed state.
            self.recovering.store(true, Ordering::Release);
        }
    }
}

impl CaptureReceiver {
    pub(crate) fn recovery_needed(&self) -> bool {
        self.recovering.load(Ordering::Acquire)
    }

    pub(crate) fn finish_recovery(&self) {
        while self.receiver.try_recv().is_ok() {}
        self.motion.notified.store(false, Ordering::Release);
        self.recovering.store(false, Ordering::Release);
    }

    pub(crate) fn motion_pending(&self) -> bool {
        self.motion.pending.load(Ordering::Acquire)
    }

    pub(crate) fn take_motion(&self) -> Option<Raw> {
        // Rearm before taking: a callback racing this read can always notify again.
        self.motion.notified.store(false, Ordering::Release);
        self.motion.pending.swap(false, Ordering::AcqRel).then(|| {
            let packed = self.motion.position.load(Ordering::Acquire);
            Raw::Mouse {
                x: (packed >> 32) as u32 as i32,
                y: packed as u32 as i32,
            }
        })
    }

    pub(crate) fn receive(&self, timeout: Option<Duration>) -> Result<Raw, RecvTimeoutError> {
        timeout.map_or_else(
            || {
                self.receiver
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected)
            },
            |wait| self.receiver.recv_timeout(wait),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MouseButton;

    #[test]
    fn cursor_bursts_keep_one_notification_and_the_final_signed_position() {
        let (sender, receiver) = channel_with_capacity(4);
        let now = Instant::now();
        for x in 0..10_000 {
            sender.push(Raw::Mouse { x: -x, y: x }, now);
        }
        assert!(!receiver.recovery_needed());
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::MotionReady)
        ));
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Err(RecvTimeoutError::Timeout)
        ));
        assert!(matches!(
            receiver.take_motion(),
            Some(Raw::Mouse {
                x: -9_999,
                y: 9_999
            })
        ));
        sender.push(
            Raw::Mouse {
                x: -9_999,
                y: 9_999,
            },
            now,
        );
        assert!(!receiver.motion_pending());
        sender.push(
            Raw::Mouse {
                x: -10_000,
                y: 10_000,
            },
            now,
        );
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::MotionReady)
        ));
    }

    #[test]
    fn edges_keep_fifo_order_across_coalesced_motion() {
        let (sender, receiver) = channel_with_capacity(4);
        let now = Instant::now();
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        sender.push(Raw::Mouse { x: 1, y: 2 }, now);
        sender.push(
            Raw::Key {
                code: 0,
                down: false,
            },
            now,
        );
        sender.push(Raw::Button(MouseButton::Left, false), now);
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::Key { down: true, .. })
        ));
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::MotionReady)
        ));
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::Key { down: false, .. })
        ));
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::Button(MouseButton::Left, false))
        ));
    }

    #[test]
    fn overflow_requires_recovery_before_accepting_new_edges() {
        let (sender, receiver) = channel_with_capacity(1);
        let now = Instant::now();
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        sender.push(
            Raw::Key {
                code: 0,
                down: false,
            },
            now,
        );
        assert!(receiver.recovery_needed());
        sender.push(
            Raw::Key {
                code: 1,
                down: true,
            },
            now,
        );
        receiver.finish_recovery();
        assert!(!receiver.recovery_needed());
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Err(RecvTimeoutError::Timeout)
        ));
        sender.push(
            Raw::Key {
                code: 1,
                down: false,
            },
            now,
        );
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Ok(Raw::Key {
                code: 1,
                down: false
            })
        ));
    }

    #[test]
    fn recovery_keeps_the_last_cursor_even_without_a_later_callback() {
        let (sender, receiver) = channel_with_capacity(1);
        let now = Instant::now();
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        sender.push(Raw::Mouse { x: 1, y: 2 }, now);
        assert!(receiver.recovery_needed());
        sender.push(Raw::Mouse { x: 3, y: 4 }, now);
        receiver.finish_recovery();
        assert!(matches!(
            receiver.take_motion(),
            Some(Raw::Mouse { x: 3, y: 4 })
        ));
        sender.push(Raw::Mouse { x: 3, y: 4 }, now);
        assert!(!receiver.motion_pending());
    }

    #[test]
    fn worker_delivers_trailing_motion_and_all_keyboard_button_edges() {
        let (sender, receiver) = channel();
        let (events, output) = mpsc::sync_channel(16);
        let worker =
            std::thread::spawn(move || filter_events(receiver, events, &AtomicBool::new(false)));
        let now = Instant::now();
        sender.push(Raw::Mouse { x: 0, y: 0 }, now);
        assert_eq!(
            output.recv_timeout(Duration::from_secs(2)).unwrap().event,
            crate::InputEvent::MouseMoved { x: 0, y: 0 }
        );
        for x in 1..=10_000 {
            sender.push(Raw::Mouse { x, y: -x }, now);
        }
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        sender.push(Raw::Button(MouseButton::Left, true), now);
        sender.push(
            Raw::Key {
                code: 0,
                down: false,
            },
            now,
        );
        sender.push(Raw::Button(MouseButton::Left, false), now);
        let mut edges = Vec::new();
        let mut final_motion = false;
        while edges.len() < 4 || !final_motion {
            let sample = output.recv_timeout(Duration::from_secs(2)).unwrap();
            match sample.event {
                crate::InputEvent::MouseMoved { x, y } => {
                    final_motion |= x == 10_000 && y == -10_000
                }
                event => edges.push(event),
            }
        }
        assert_eq!(
            edges,
            vec![
                crate::InputEvent::Key {
                    code: "KeyA",
                    down: true
                },
                crate::InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: true
                },
                crate::InputEvent::Key {
                    code: "KeyA",
                    down: false
                },
                crate::InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: false
                },
            ]
        );
        drop(sender);
        worker.join().unwrap();
    }

    #[test]
    fn worker_recovers_after_output_backpressure_instead_of_losing_key_up() {
        let (sender, receiver) = channel_with_capacity(2);
        let (events, output) = mpsc::sync_channel(1);
        let worker =
            std::thread::spawn(move || filter_events(receiver, events, &AtomicBool::new(false)));
        let now = Instant::now();
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        assert_eq!(
            output.recv_timeout(Duration::from_secs(2)).unwrap().event,
            crate::InputEvent::Key {
                code: "KeyA",
                down: true
            }
        );
        for _ in 0..10_000 {
            sender.push(Raw::Button(MouseButton::Left, true), now);
        }
        assert!(sender.recovering.load(Ordering::Acquire));
        let mut released = false;
        while !released {
            released = output.recv_timeout(Duration::from_secs(2)).unwrap().event
                == crate::InputEvent::Key {
                    code: "KeyA",
                    down: false,
                };
        }
        drop(output);
        drop(sender);
        worker.join().unwrap();
    }

    #[test]
    fn worker_overflow_after_privacy_change_releases_buttons_without_key_codes() {
        let (sender, receiver) = channel_with_capacity(2);
        let (events, output) = mpsc::sync_channel(1);
        let privacy = Arc::new(AtomicBool::new(false));
        let worker_privacy = Arc::clone(&privacy);
        let worker = std::thread::spawn(move || filter_events(receiver, events, &worker_privacy));
        let now = Instant::now();
        sender.push(
            Raw::Key {
                code: 0,
                down: true,
            },
            now,
        );
        assert_eq!(
            output.recv_timeout(Duration::from_secs(2)).unwrap().event,
            InputEvent::Key {
                code: "KeyA",
                down: true
            }
        );
        sender.push(Raw::Button(MouseButton::Left, true), now);
        assert_eq!(
            output.recv_timeout(Duration::from_secs(2)).unwrap().event,
            InputEvent::MouseButton {
                button: MouseButton::Left,
                down: true
            }
        );
        privacy.store(true, Ordering::Relaxed);
        for _ in 0..10_000 {
            sender.push(Raw::Button(MouseButton::Left, true), now);
        }
        assert!(sender.recovering.load(Ordering::Acquire));
        loop {
            let event = output.recv_timeout(Duration::from_secs(2)).unwrap().event;
            assert!(!matches!(event, InputEvent::Key { .. }));
            if event
                == (InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: false,
                })
            {
                break;
            }
        }
        drop(sender);
        worker.join().unwrap();
    }

    #[test]
    fn wheel_bursts_are_limited_without_losing_direction_changes() {
        let (sender, receiver) = channel_with_capacity(8);
        let now = Instant::now();
        sender.push(Raw::Wheel(1), now);
        sender.push(Raw::Wheel(1), now + Duration::from_millis(1));
        sender.push(Raw::Wheel(-1), now + Duration::from_millis(2));
        sender.push(Raw::Wheel(1), now + Duration::from_millis(3));
        sender.push(
            Raw::Wheel(1),
            now + MOTION_INTERVAL + Duration::from_millis(3),
        );
        for direction in [1, -1, 1, 1] {
            assert!(
                matches!(receiver.receive(Some(Duration::ZERO)), Ok(Raw::Wheel(value)) if value == direction)
            );
        }
        assert!(matches!(
            receiver.receive(Some(Duration::ZERO)),
            Err(RecvTimeoutError::Timeout)
        ));
    }
}
