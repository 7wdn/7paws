//! Launch contract between the pet and the settings helper.

#![forbid(unsafe_code)]

pub const SETTINGS_SIZE: (u32, u32) = (244, 516);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    ResetPosition,
    Quit,
}

impl SettingsAction {
    pub fn line(self) -> &'static str {
        match self {
            Self::ResetPosition => "7paws:reset-position",
            Self::Quit => "7paws:quit",
        }
    }

    pub fn parse(line: &str) -> Option<Self> {
        [Self::ResetPosition, Self::Quit]
            .into_iter()
            .find(|action| action.line() == line)
    }
}

pub struct SettingsPlacement {
    pub display: u64,
    pub x: f32,
    pub y: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_actions_are_accepted() {
        for action in [SettingsAction::ResetPosition, SettingsAction::Quit] {
            assert_eq!(SettingsAction::parse(action.line()), Some(action));
        }
        for text in [
            "quit",
            "7paws:quit anything",
            "7paws:reset-position\n7paws:quit",
            "",
        ] {
            assert_eq!(SettingsAction::parse(text), None);
        }
    }
}
