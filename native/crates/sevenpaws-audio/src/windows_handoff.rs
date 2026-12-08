use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_FAIL, WAIT_FAILED};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_NOPERSIST,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Error, Owned, PCWSTR, Result, w};

use super::windows_purr::{Com, Pcm, decode_mp3};

const MP3: &[u8] = include_bytes!("../../../../public/audio/cat-standoff.mp3");
// The recording is ~9.48s. Bound stalled system initialization as well as output.
const MAX_WORKER_TIME: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Backend {
    worker: Option<Worker>,
}

struct Worker {
    cancel: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    started: Instant,
    _thread: JoinHandle<()>,
}

struct Activity(Arc<AtomicBool>);

impl Drop for Activity {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Backend {
    pub(super) fn play(&mut self) {
        if self.is_active() {
            return;
        }
        self.worker = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let cancelled = Arc::clone(&cancel);
        let activity = Activity(Arc::clone(&active));
        let worker = thread::Builder::new()
            .name("7paws-handoff-audio".into())
            .spawn(move || {
                let _activity = activity;
                if let Err(err) = run(&cancelled) {
                    eprintln!("[7paws] handoff audio unavailable: {err}");
                }
            });
        if let Ok(thread) = worker {
            self.worker = Some(Worker {
                cancel,
                active,
                started: Instant::now(),
                _thread: thread,
            });
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| {
            if worker.started.elapsed() >= MAX_WORKER_TIME {
                worker.cancel.store(true, Ordering::Release);
                return false;
            }
            worker.active.load(Ordering::Acquire)
        })
    }

    pub(super) fn stop(&mut self) {
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::Release);
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let _com = Com::initialize()?;
    let pcm = decode_mp3(MP3, w!("cat-standoff.mp3"), false, || {
        !cancel.load(Ordering::Acquire)
    })?;
    if let Some(pcm) = pcm {
        play_once(&pcm, cancel)?;
    }
    Ok(())
}

#[derive(Default)]
struct Mixer {
    frame: usize,
}

impl Mixer {
    fn remaining(&self, pcm: &Pcm) -> usize {
        (pcm.samples.len() / usize::from(pcm.format.channels)).saturating_sub(self.frame)
    }

    fn fill(&mut self, pcm: &Pcm, output: &mut [i16]) {
        let channels = usize::from(pcm.format.channels);
        let total = pcm.samples.len() / channels;
        let fade_in = pcm.format.sample_rate as f32 * 0.025;
        let fade_out = pcm.format.sample_rate as f32 * 0.08;
        for frame in output.chunks_exact_mut(channels) {
            if self.frame == total {
                frame.fill(0);
                continue;
            }
            let gain = 0.65
                * (self.frame as f32 / fade_in).min(1.0)
                * ((total - 1 - self.frame) as f32 / fade_out).min(1.0);
            let start = self.frame * channels;
            for (sample, original) in frame.iter_mut().zip(&pcm.samples[start..start + channels]) {
                *sample = (f32::from(*original) * gain).round() as i16;
            }
            self.frame += 1;
        }
    }
}

struct StartedClient<'a>(&'a IAudioClient);

impl Drop for StartedClient<'_> {
    fn drop(&mut self) {
        // SAFETY: The client was started on this worker and remains live until after this guard.
        let _ = unsafe { self.0.Stop() };
    }
}

fn play_once(pcm: &Pcm, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let channels = pcm.format.channels;
    let align = channels * size_of::<i16>() as u16;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels,
        nSamplesPerSec: pcm.format.sample_rate,
        nAvgBytesPerSec: pcm.format.sample_rate * u32::from(align),
        nBlockAlign: align,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut mixer = Mixer::default();
    // SAFETY: COM and every WASAPI object are used only on this initialized worker.
    // Buffers are bounded by GetBufferSize and released before the next client call.
    unsafe {
        let event = Owned::new(CreateEventW(None, false, false, PCWSTR::null())?);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                | AUDCLNT_STREAMFLAGS_NOPERSIST,
            0,
            0,
            &format,
            None,
        )?;
        client.SetEventHandle(*event)?;
        let render: IAudioRenderClient = client.GetService()?;
        let capacity = client.GetBufferSize()?;
        let mut fill = |available: u32| -> Result<bool> {
            let frames = mixer.remaining(pcm).min(available as usize) as u32;
            if frames > 0 {
                let data = render.GetBuffer(frames)?;
                mixer.fill(
                    pcm,
                    slice::from_raw_parts_mut(
                        data.cast::<i16>(),
                        frames as usize * usize::from(channels),
                    ),
                );
                render.ReleaseBuffer(frames, 0)?;
            }
            Ok(mixer.remaining(pcm) == 0)
        };
        let mut submitted_all = fill(capacity)?;
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        client.Start()?;
        let _started = StartedClient(&client);
        let total_frames = pcm.samples.len() / usize::from(channels);
        let duration =
            Duration::from_secs_f64(total_frames as f64 / f64::from(pcm.format.sample_rate));
        let deadline = Instant::now() + duration + Duration::from_secs(3);
        loop {
            if cancel.load(Ordering::Acquire) {
                return Ok(());
            }
            let padding = client.GetCurrentPadding()?;
            if submitted_all && padding == 0 {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(E_FAIL.into());
            }
            submitted_all = fill(capacity.saturating_sub(padding))?;
            // Poll cancellation even when a paused/unplugged endpoint stops signaling.
            if WaitForSingleObject(*event, 25) == WAIT_FAILED {
                return Err(Error::from_thread());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::windows_purr::Format;
    use super::*;

    #[test]
    fn inactive_controller_does_not_create_a_worker() {
        let mut backend = Backend::default();
        assert!(!backend.is_active());
        backend.stop();
        assert!(backend.worker.is_none());
    }

    #[test]
    fn stalled_worker_releases_the_animation_wait_and_is_cancelled() {
        let cancel = Arc::new(AtomicBool::new(false));
        let backend = Backend {
            worker: Some(Worker {
                cancel: Arc::clone(&cancel),
                active: Arc::new(AtomicBool::new(true)),
                started: Instant::now() - MAX_WORKER_TIME,
                _thread: thread::spawn(|| {}),
            }),
        };
        assert!(!backend.is_active());
        assert!(cancel.load(Ordering::Acquire));
    }

    #[test]
    fn cancelled_decode_does_not_initialize_a_codec() {
        assert!(
            decode_mp3(MP3, w!("cat-standoff.mp3"), false, || false)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn one_shot_keeps_stereo_alignment_and_does_not_wrap() {
        let pcm = Pcm {
            format: Format {
                sample_rate: 8000,
                channels: 2,
            },
            samples: (0..8000).flat_map(|_| [16000, -16000]).collect(),
        };
        let mut mixer = Mixer::default();
        let mut output = vec![0; pcm.samples.len()];
        mixer.fill(&pcm, &mut output);
        assert_eq!(mixer.remaining(&pcm), 0);
        assert_eq!(mixer.frame, 8000);
        assert_eq!(output[8000], 10400);
        assert_eq!(*output.last().unwrap(), 0);
        assert!(
            output
                .as_chunks::<2>()
                .0
                .iter()
                .all(|frame| frame[0] == -frame[1])
        );
        let mut tail = [100_i16; 20];
        mixer.fill(&pcm, &mut tail);
        assert_eq!(tail, [0; 20]);
        assert_eq!(mixer.frame, 8000);
    }

    #[test]
    #[ignore = "requires the Windows Media Foundation MP3 codec; does not open an output device"]
    fn bundled_handoff_decodes_to_the_complete_recording() {
        let _com = Com::initialize().unwrap();
        let pcm = decode_mp3(MP3, w!("cat-standoff.mp3"), false, || true)
            .unwrap()
            .unwrap();
        let duration = pcm.samples.len() as f64
            / f64::from(pcm.format.channels)
            / f64::from(pcm.format.sample_rate);
        assert!(
            (9.4..9.7).contains(&duration),
            "recording duration: {duration}"
        );
        assert!(pcm.samples.iter().any(|sample| sample.unsigned_abs() > 100));
    }

    #[test]
    #[ignore = "requires a Windows audio output device; sends only silent samples"]
    fn one_shot_drains_the_last_output_frames_before_returning() {
        let _com = Com::initialize().unwrap();
        let pcm = Pcm {
            format: Format {
                sample_rate: 44100,
                channels: 2,
            },
            samples: vec![0; 44100 * 2],
        };
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        play_once(&pcm, &cancel).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(950));
        assert!(started.elapsed() < Duration::from_secs(4));
    }
}
