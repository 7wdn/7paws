//! Native purr and handoff sound playback.

#![deny(unsafe_code)]

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_purr;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_handoff;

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

/// One complete handoff recording. Playback and decoding stay off the render thread.
#[derive(Default)]
pub struct HandoffSound {
    #[cfg(windows)]
    backend: windows_handoff::Backend,
}

impl HandoffSound {
    /// Start once; an already playing recording is allowed to finish uninterrupted.
    pub fn play(&mut self) {
        #[cfg(windows)]
        self.backend.play();
    }

    /// Includes initialization, decoding, and the final queued output frames.
    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        return self.backend.is_active();
        #[cfg(not(windows))]
        false
    }

    /// Cancel without waiting for the worker or blocking a render/UI thread.
    pub fn stop(&mut self) {
        #[cfg(windows)]
        self.backend.stop();
    }
}
