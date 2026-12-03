//! Native purr playback.

#![deny(unsafe_code)]

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_purr;

/// Lazy purr playback controller. Dropping it signals the worker without waiting.
#[derive(Default)]
pub struct Purr {
    #[cfg(windows)]
    backend: windows_purr::Backend,
}

impl Purr {
    /// Set the purr intensity in `0.0..=1.0`. Zero fades out and releases the stream.
    /// Does nothing on non-Windows platforms.
    pub fn set_intensity(&mut self, intensity: f32) {
        #[cfg(windows)]
        self.backend.set_intensity(if intensity.is_nan() {
            0.0
        } else {
            intensity.clamp(0.0, 1.0)
        });
        #[cfg(not(windows))]
        let _ = intensity;
    }
}
