//! Launch contract between the pet and the settings helper.

#![forbid(unsafe_code)]

pub const SETTINGS_SIZE: (u32, u32) = (244, 516);

pub struct SettingsPlacement {
    pub display: u64,
    pub x: f32,
    pub y: f32,
}
