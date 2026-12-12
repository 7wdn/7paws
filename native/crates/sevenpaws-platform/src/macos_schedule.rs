use std::time::{Duration, Instant};

const SETTINGS_INTERVAL: Duration = Duration::from_millis(400);
const POSITION_INTERVAL: Duration = Duration::from_millis(700);
const RETRY_INTERVAL: Duration = Duration::from_millis(20);
const TOPMOST_INTERVAL: Duration = Duration::from_millis(150);
const CARD_INTERVAL: Duration = Duration::from_millis(250);
pub(crate) const OUTSIDE_CLICK_DELAY: Duration = Duration::from_millis(160);

pub(crate) fn pointer_interval(visible: bool, near: bool, gesture: bool) -> Duration {
    Duration::from_millis(if !visible {
        120
    } else if near || gesture {
        25
    } else {
        50
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Activity {
    pub pointer_dirty: bool,
    pub cards_dirty: bool,
    pub cards: bool,
    pub topmost: bool,
    pub retry: bool,
    pub outside_click: Option<Instant>,
    pub reminder: Option<Instant>,
}

pub(crate) struct Due {
    pub pointer: bool,
    pub cards: bool,
    pub topmost: bool,
    pub settings: bool,
    pub position: bool,
    pub retry: bool,
}

pub(crate) struct Schedule {
    pointer: Instant,
    cards: Instant,
    topmost: Instant,
    settings: Instant,
    position: Instant,
    retry: Instant,
}

impl Schedule {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            pointer: now,
            cards: now,
            topmost: now + TOPMOST_INTERVAL,
            settings: now + SETTINGS_INTERVAL,
            position: now + POSITION_INTERVAL,
            retry: now,
        }
    }

    pub(crate) fn wait(&self, now: Instant, activity: Activity) -> Duration {
        let mut next = self.pointer.min(self.settings).min(self.position);
        if activity.pointer_dirty || (activity.cards && activity.cards_dirty) {
            return Duration::ZERO;
        }
        if activity.cards {
            next = next.min(self.cards);
        }
        if activity.topmost {
            next = next.min(self.topmost);
        }
        if activity.retry {
            next = next.min(self.retry);
        }
        if let Some(at) = activity.outside_click {
            next = next.min(at + OUTSIDE_CLICK_DELAY);
        }
        if let Some(at) = activity.reminder {
            next = next.min(at);
        }
        next.saturating_duration_since(now)
    }

    pub(crate) fn take_due(&mut self, now: Instant, activity: Activity) -> Due {
        let due = Due {
            pointer: activity.pointer_dirty || now >= self.pointer,
            cards: activity.cards && (activity.cards_dirty || now >= self.cards),
            topmost: activity.topmost && now >= self.topmost,
            settings: now >= self.settings,
            position: now >= self.position,
            retry: activity.retry && now >= self.retry,
        };
        if due.cards {
            self.cards = now + CARD_INTERVAL;
        }
        if due.topmost {
            self.topmost = now + TOPMOST_INTERVAL;
        }
        if due.settings {
            self.settings = now + SETTINGS_INTERVAL;
        }
        if due.position {
            self.position = now + POSITION_INTERVAL;
        }
        if due.retry {
            self.retry = now + RETRY_INTERVAL;
        }
        due
    }

    pub(crate) fn pointer_after(&mut self, now: Instant, interval: Duration) {
        self.pointer = now + interval;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_polling_preserves_earlier_outside_click_and_reminder_deadlines() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        schedule.pointer_after(now, pointer_interval(false, false, false));
        let activity = Activity {
            outside_click: Some(now - Duration::from_millis(150)),
            reminder: Some(now + Duration::from_millis(8)),
            ..Activity::default()
        };
        assert_eq!(schedule.wait(now, activity), Duration::from_millis(8));
        assert_eq!(
            schedule.wait(
                now,
                Activity {
                    reminder: None,
                    ..activity
                }
            ),
            Duration::from_millis(10)
        );
    }

    #[test]
    fn disabled_work_does_not_spin_and_retry_resumes_without_catching_up() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        let later = now + Duration::from_secs(2);
        schedule.pointer_after(later, pointer_interval(false, false, false));
        let due = schedule.take_due(later, Activity::default());
        assert!(due.settings && due.position);
        assert!(!due.pointer);
        assert!(!due.retry && !due.cards && !due.topmost);
        assert_eq!(
            schedule.wait(later, Activity::default()),
            Duration::from_millis(120)
        );
        let retry = Activity {
            retry: true,
            ..Activity::default()
        };
        assert_eq!(schedule.wait(later, retry), Duration::ZERO);
        assert!(schedule.take_due(later, retry).retry);
        assert_eq!(schedule.wait(later, retry), RETRY_INTERVAL);
    }

    #[test]
    fn frequent_events_do_not_reschedule_periodic_work() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        let activity = Activity {
            topmost: true,
            cards: true,
            ..Activity::default()
        };
        schedule.take_due(now, activity);
        for millis in 1..400 {
            let at = now + Duration::from_millis(millis);
            let due = schedule.take_due(at, activity);
            assert!(!due.settings);
            assert_eq!(due.topmost, millis == 150 || millis == 300);
        }
        assert!(
            schedule
                .take_due(now + SETTINGS_INTERVAL, activity)
                .settings
        );
    }
}
