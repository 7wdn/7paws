//! Interval scheduling and offline voice reminders.

#![deny(unsafe_code)]

use std::time::{Duration, Instant};

#[cfg(windows)]
#[allow(unsafe_code)]
mod speech;
#[cfg(windows)]
pub use speech::Speech;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_speech;
#[cfg(target_os = "macos")]
pub use macos_speech::Speech;
#[cfg(any(target_os = "macos", test))]
mod voice_language;

#[derive(Default)]
pub struct Scheduler {
    enabled: bool,
    text: String,
    minutes: u32,
    next: Option<Instant>,
}

impl Scheduler {
    pub fn configure(&mut self, enabled: bool, text: &str, minutes: u32, now: Instant) {
        if self.enabled == enabled && self.text == text && self.minutes == minutes {
            return;
        }
        self.enabled = enabled;
        self.text = text.into();
        self.minutes = minutes.clamp(1, 1440);
        self.next = enabled.then(|| now + self.interval());
    }

    pub fn poll(&mut self, now: Instant) -> Option<&str> {
        if !self.next.is_some_and(|next| now >= next) {
            return None;
        }
        self.next = Some(now + self.interval());
        let text = self.text.trim();
        (!text.is_empty()).then_some(text)
    }

    fn interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.minutes) * 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduling_starts_with_a_full_interval_and_repeats() {
        let now = Instant::now();
        let mut scheduler = Scheduler::default();
        scheduler.configure(true, " 该喝水了 ", 1, now);
        assert_eq!(scheduler.poll(now + Duration::from_secs(59)), None);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(60)),
            Some("该喝水了")
        );
        assert_eq!(scheduler.poll(now + Duration::from_secs(119)), None);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(120)),
            Some("该喝水了")
        );
    }

    #[test]
    fn unchanged_settings_do_not_reset_the_timer_and_disabling_cancels_it() {
        let now = Instant::now();
        let mut scheduler = Scheduler::default();
        scheduler.configure(true, "Take a break", 30, now);
        scheduler.configure(true, "Take a break", 30, now + Duration::from_secs(1));
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(1800)),
            Some("Take a break")
        );
        scheduler.configure(false, "Take a break", 30, now + Duration::from_secs(1801));
        assert_eq!(scheduler.poll(now + Duration::from_secs(3600)), None);
    }

    #[test]
    fn editing_text_or_interval_restarts_the_countdown() {
        let now = Instant::now();
        let mut scheduler = Scheduler::default();
        scheduler.configure(true, "Drink water", 1, now);
        scheduler.configure(true, "Stretch", 1, now + Duration::from_secs(50));
        assert_eq!(scheduler.poll(now + Duration::from_secs(60)), None);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(110)),
            Some("Stretch")
        );
        scheduler.configure(true, "Stretch", 2, now + Duration::from_secs(111));
        assert_eq!(scheduler.poll(now + Duration::from_secs(230)), None);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(231)),
            Some("Stretch")
        );
    }

    #[test]
    fn empty_text_is_silent_and_clock_gaps_do_not_replay_missed_intervals() {
        let now = Instant::now();
        let mut scheduler = Scheduler::default();
        scheduler.configure(true, "\n ", 1, now);
        assert_eq!(scheduler.poll(now + Duration::from_secs(60)), None);
        scheduler.configure(true, "休息一下", 1, now);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(3600)),
            Some("休息一下")
        );
        assert_eq!(scheduler.poll(now + Duration::from_secs(3601)), None);
        assert_eq!(
            scheduler.poll(now + Duration::from_secs(3660)),
            Some("休息一下")
        );
    }
}
