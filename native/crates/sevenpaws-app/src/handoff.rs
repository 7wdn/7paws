use std::time::{Duration, Instant};

const SOUND_AT: Duration = Duration::from_millis(1050);
const HOLD_AT: Duration = Duration::from_millis(2200);
const END_AT: f32 = 4.4;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Progress {
    pub seconds: f32,
    pub elapsed: f32,
}

impl Progress {
    pub fn finished(self) -> bool {
        self.seconds >= END_AT
    }
}

#[derive(Debug)]
struct Timeline {
    started: Instant,
    sound_started: bool,
    sound_done: bool,
    held: Duration,
}

pub(crate) enum Request<T> {
    Update(T),
    Begin(T),
    Queued,
}

/// A single live transition and the latest requested replacement.
pub(crate) struct Handoff<T> {
    timeline: Option<Timeline>,
    pending: Option<T>,
}

impl<T> Default for Handoff<T> {
    fn default() -> Self {
        Self {
            timeline: None,
            pending: None,
        }
    }
}

impl<T> Handoff<T> {
    pub fn request(
        &mut self,
        enabled: bool,
        displayed_id: &str,
        requested_id: &str,
        target: T,
    ) -> Request<T> {
        if !enabled {
            let _ = self.finish();
            Request::Update(target)
        } else if displayed_id == requested_id {
            self.pending = None;
            Request::Update(target)
        } else if self.active() {
            self.pending = Some(target);
            Request::Queued
        } else {
            Request::Begin(target)
        }
    }

    pub fn begin(&mut self, now: Instant) {
        self.timeline = Some(Timeline {
            started: now,
            sound_started: false,
            sound_done: false,
            held: Duration::ZERO,
        });
    }

    pub fn active(&self) -> bool {
        self.timeline.is_some()
    }

    pub fn sound_due(&mut self, now: Instant) -> bool {
        let Some(timeline) = &mut self.timeline else {
            return false;
        };
        if !timeline.sound_started && now.saturating_duration_since(timeline.started) >= SOUND_AT {
            timeline.sound_started = true;
            true
        } else {
            false
        }
    }

    pub fn progress(&mut self, now: Instant, audio_active: bool) -> Option<Progress> {
        let timeline = self.timeline.as_mut()?;
        let elapsed = now.saturating_duration_since(timeline.started);
        if timeline.sound_started && !timeline.sound_done && !audio_active {
            timeline.held = elapsed.saturating_sub(HOLD_AT);
            timeline.sound_done = true;
        }
        let held = if timeline.sound_started && !timeline.sound_done {
            elapsed.saturating_sub(HOLD_AT)
        } else {
            timeline.held
        };
        Some(Progress {
            seconds: elapsed.saturating_sub(held).as_secs_f32(),
            elapsed: elapsed.as_secs_f32(),
        })
    }

    /// Also used when hiding: drop the wait and apply the latest requested cat.
    pub fn finish(&mut self) -> Option<T> {
        self.timeline = None;
        self.pending.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_sound_holds_the_fierce_pose_before_the_exit() {
        let now = Instant::now();
        let mut handoff = Handoff::<()>::default();
        handoff.begin(now);
        assert!(!handoff.sound_due(now + Duration::from_millis(1049)));
        assert!(handoff.sound_due(now + SOUND_AT));
        assert!(!handoff.sound_due(now + SOUND_AT));
        for ms in [2200, 4400, 8000, 10520] {
            let progress = handoff
                .progress(now + Duration::from_millis(ms), true)
                .unwrap();
            assert!((progress.seconds - 2.2).abs() < 0.001);
            assert!(!progress.finished());
        }
        let ended = now + Duration::from_millis(10530);
        assert!((handoff.progress(ended, false).unwrap().seconds - 2.2).abs() < 0.001);
        assert!(
            handoff
                .progress(ended + Duration::from_millis(350), false)
                .unwrap()
                .seconds
                >= 2.55
        );
        assert!(
            handoff
                .progress(ended + Duration::from_millis(2201), false)
                .unwrap()
                .finished()
        );
    }

    #[test]
    fn failed_or_short_audio_does_not_add_a_hold_or_retry() {
        let now = Instant::now();
        let mut handoff = Handoff::<()>::default();
        handoff.begin(now);
        assert!(handoff.sound_due(now + SOUND_AT));
        assert!((handoff.progress(now + SOUND_AT, false).unwrap().seconds - 1.05).abs() < 0.001);
        assert!(!handoff.sound_due(now + Duration::from_secs(4)));
        assert!(
            handoff
                .progress(now + Duration::from_millis(4400), false)
                .unwrap()
                .finished()
        );
    }

    #[test]
    fn only_latest_cat_is_queued_and_current_id_edits_cancel_the_queue() {
        let now = Instant::now();
        let mut handoff = Handoff::default();
        assert!(matches!(
            handoff.request(true, "orange", "black", 1),
            Request::Begin(1)
        ));
        handoff.begin(now);
        assert!(matches!(
            handoff.request(true, "black", "white", 2),
            Request::Queued
        ));
        assert!(matches!(
            handoff.request(true, "black", "tuxedo", 3),
            Request::Queued
        ));
        assert_eq!(handoff.finish(), Some(3));
        handoff.begin(now);
        assert!(matches!(
            handoff.request(true, "tuxedo", "orange", 4),
            Request::Queued
        ));
        assert!(matches!(
            handoff.request(true, "tuxedo", "tuxedo", 5),
            Request::Update(5)
        ));
        assert_eq!(handoff.finish(), None);
    }

    #[test]
    fn cancellation_drops_the_old_clock_and_queued_cat_starts_its_own_sound() {
        let now = Instant::now();
        let mut handoff = Handoff::default();
        handoff.begin(now);
        handoff.sound_due(now + SOUND_AT);
        handoff.request(true, "black", "white", 1);
        assert_eq!(handoff.finish(), Some(1));
        assert!(!handoff.active());
        assert!(
            handoff
                .progress(now + Duration::from_secs(100), false)
                .is_none()
        );
        handoff.begin(now + Duration::from_secs(100));
        assert!(!handoff.sound_due(now + Duration::from_secs(100)));
        assert!(handoff.sound_due(now + Duration::from_secs(100) + SOUND_AT));
    }

    #[test]
    fn disabled_switches_apply_immediately_and_reenabling_waits_for_a_new_cat() {
        let now = Instant::now();
        let mut handoff = Handoff::default();
        for (old, new, target) in [("black", "white", 1), ("white", "orange", 2)] {
            assert!(matches!(
                handoff.request(false, old, new, target),
                Request::Update(value) if value == target
            ));
            assert!(!handoff.active());
            assert!(!handoff.sound_due(now + SOUND_AT));
        }
        assert!(matches!(
            handoff.request(true, "orange", "orange", 3),
            Request::Update(3)
        ));
        assert!(matches!(
            handoff.request(true, "orange", "tuxedo", 4),
            Request::Begin(4)
        ));
    }

    #[test]
    fn disabling_during_entry_sound_or_exit_clears_the_queue_and_clock() {
        let now = Instant::now();
        for (elapsed, audio_active) in [(500, false), (5000, true), (4000, false)] {
            let mut handoff = Handoff::default();
            handoff.begin(now);
            let at = now + Duration::from_millis(elapsed);
            if at >= now + SOUND_AT {
                assert!(handoff.sound_due(now + SOUND_AT));
                handoff.progress(now + SOUND_AT, audio_active);
            }
            handoff.progress(at, audio_active);
            assert!(matches!(
                handoff.request(true, "black", "white", 1),
                Request::Queued
            ));
            assert!(matches!(
                handoff.request(false, "black", "orange", 2),
                Request::Update(2)
            ));
            assert!(!handoff.active());
            assert!(!handoff.sound_due(at + SOUND_AT));
            assert!(handoff.progress(at, true).is_none());
            assert_eq!(handoff.finish(), None);
        }
    }
}
