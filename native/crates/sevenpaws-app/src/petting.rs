use std::time::{Duration, Instant};

const RELEASE_HAPPY: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Petting {
    pub held: bool,
    pub side: i8,
    pub pressed_at: Option<Instant>,
    pub generation: u64,
    happy_until: Option<Instant>,
}

impl Petting {
    pub fn event(&mut self, side: i8, at: Instant) {
        match side {
            0 if self.held => {
                self.held = false;
                self.happy_until = Some(at + RELEASE_HAPPY);
            }
            -1 | 1 if !self.held => {
                self.held = true;
                self.side = side;
                self.pressed_at = Some(at);
                self.generation = self.generation.wrapping_add(1);
                self.happy_until = None;
            }
            _ => {}
        }
    }

    pub fn happy(&self, now: Instant) -> bool {
        self.held || self.happy_until.is_some_and(|until| now < until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stray_releases_do_not_create_a_gesture() {
        let start = Instant::now();
        let mut pet = Petting::default();
        pet.event(0, start);
        pet.event(0, start + Duration::from_millis(100));
        assert!(!pet.held);
        assert!(!pet.happy(start));
        assert_eq!(pet.side, 0);
        assert_eq!(pet.pressed_at, None);
        assert_eq!(pet.generation, 0);
        assert_eq!(pet.happy_until, None);
    }

    #[test]
    fn held_gestures_keep_the_initial_side_and_timestamp_indefinitely() {
        for side in [1, -1] {
            let start = Instant::now();
            let mut pet = Petting::default();
            pet.event(side, start);
            let later = start + Duration::from_secs(86_400);
            pet.event(-side, later);
            pet.event(side, later);
            assert!(pet.held && pet.happy(later));
            assert_eq!(pet.side, side);
            assert_eq!(pet.pressed_at, Some(start));
            assert_eq!(pet.generation, 1);
            assert_eq!(pet.happy_until, None);
            pet.event(0, later);
            assert_eq!(pet.side, side, "the happy tail keeps the gesture's side");
        }
    }

    #[test]
    fn fast_taps_preserve_the_press_and_exact_release_deadline() {
        let start = Instant::now();
        let release = start + Duration::from_millis(1);
        let mut pet = Petting::default();
        pet.event(1, start);
        pet.event(0, release);
        assert!(!pet.held);
        assert_eq!(pet.pressed_at, Some(start));
        assert_eq!(pet.generation, 1);
        let deadline = release + Duration::from_millis(900);
        assert!(pet.happy(release));
        assert!(pet.happy(deadline - Duration::from_nanos(1)));
        assert!(!pet.happy(deadline));
        assert!(!pet.happy(deadline + Duration::from_nanos(1)));
    }

    #[test]
    fn cancel_and_repeated_releases_do_not_extend_happiness() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pet = Petting::default();
        pet.event(-1, start);
        pet.event(0, at(10));
        pet.event(0, at(100));
        pet.event(0, at(1000));
        assert_eq!(pet.happy_until, Some(at(910)));
        assert!(!pet.happy(at(910)));
        assert_eq!(pet.generation, 1);
        pet.event(1, at(1100));
        assert!(pet.held && pet.happy(at(3000)));
        assert_eq!(pet.side, 1);
        assert_eq!(pet.pressed_at, Some(at(1100)));
        assert_eq!(pet.generation, 2);
        assert_eq!(pet.happy_until, None);
        pet.event(0, at(3000));
        assert!(pet.happy(at(3899)));
        assert!(!pet.happy(at(3900)));
    }
}
