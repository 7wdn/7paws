//! Native purr and handoff sound playback.

#![deny(unsafe_code)]

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_purr;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_handoff;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_audio;

/// Lazy purr playback controller. Dropping it signals the worker without waiting.
#[derive(Default)]
pub struct Purr {
    #[cfg(windows)]
    backend: windows_purr::Backend,
    #[cfg(target_os = "macos")]
    backend: macos_audio::PurrBackend,
}

impl Purr {
    /// Set the purr intensity in `0.0..=1.0`. Zero fades out and releases the stream.
    /// Unsupported platforms keep the controller silent.
    pub fn set_intensity(&mut self, intensity: f32) {
        #[cfg(any(windows, target_os = "macos"))]
        self.backend.set_intensity(if intensity.is_nan() {
            0.0
        } else {
            intensity.clamp(0.0, 1.0)
        });
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = intensity;
    }
}

/// One complete handoff recording. Playback and decoding stay off the render thread.
#[derive(Default)]
pub struct HandoffSound {
    #[cfg(windows)]
    backend: windows_handoff::Backend,
    #[cfg(target_os = "macos")]
    backend: macos_audio::HandoffBackend,
}

impl HandoffSound {
    /// Start once; an already playing recording is allowed to finish uninterrupted.
    pub fn play(&mut self) {
        #[cfg(any(windows, target_os = "macos"))]
        self.backend.play();
    }

    /// Includes initialization, decoding, and the final queued output frames.
    pub fn is_active(&self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        return self.backend.is_active();
        #[cfg(not(any(windows, target_os = "macos")))]
        false
    }

    /// Cancel without waiting for the worker or blocking a render/UI thread.
    pub fn stop(&mut self) {
        #[cfg(any(windows, target_os = "macos"))]
        self.backend.stop();
    }
}
