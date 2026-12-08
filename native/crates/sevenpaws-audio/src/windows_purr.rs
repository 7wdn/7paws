use std::slice;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_NOPERSIST,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eMultimedia, eRender,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, MF_BYTESTREAM_CONTENT_TYPE, MF_BYTESTREAM_ORIGIN_NAME,
    MF_E_INVALIDMEDIATYPE, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION, MFAudioFormat_PCM,
    MFCreateMFByteStreamOnStream, MFCreateMediaType, MFCreateSourceReaderFromByteStream,
    MFMediaType_Audio, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, Interface, Owned, PCWSTR, Result, w};

const MP3: &[u8] = include_bytes!("../../../../public/audio/purring-cat.mp3");
const RETRY_DELAY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Backend {
    worker: Option<Worker>,
    retry_after: Option<Instant>,
}

struct Worker {
    commands: Sender<f32>,
    thread: JoinHandle<()>,
    intensity: f32,
}

impl Backend {
    pub(super) fn set_intensity(&mut self, intensity: f32) {
        if let Some(worker) = &mut self.worker {
            if !worker.thread.is_finished()
                && (worker.intensity == intensity || worker.commands.send(intensity).is_ok())
            {
                worker.intensity = intensity;
                return;
            }
            self.worker = None;
            self.retry_after = Some(Instant::now() + RETRY_DELAY);
        }
        if intensity == 0.0 || self.retry_after.is_some_and(|until| Instant::now() < until) {
            return;
        }

        let (commands, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("7paws-purr".into())
            .spawn(move || {
                if let Err(err) = run(rx, intensity) {
                    eprintln!("[7paws] purr initialization failed: {err}");
                }
            }) {
            Ok(thread) => {
                self.worker = Some(Worker {
                    commands,
                    thread,
                    intensity,
                })
            }
            Err(_) => self.retry_after = Some(Instant::now() + RETRY_DELAY),
        }
    }
}

fn poll_intensity(rx: &Receiver<f32>, intensity: &mut f32) -> bool {
    loop {
        match rx.try_recv() {
            Ok(value) => *intensity = value,
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn run(rx: Receiver<f32>, mut intensity: f32) -> Result<()> {
    let _com = Com::initialize()?;
    let mut pcm = None;
    let mut last_error = None;
    while poll_intensity(&rx, &mut intensity) {
        if intensity == 0.0 {
            if pcm.is_some() {
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(value) => intensity = value,
                    Err(RecvTimeoutError::Timeout) => pcm = None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                let Ok(value) = rx.recv() else { break };
                intensity = value;
            }
        } else if let Some(pcm) = &pcm {
            if let Err(err) = play(pcm, &rx, &mut intensity) {
                if last_error.replace(err.code()) != Some(err.code()) {
                    eprintln!("[7paws] purr output unavailable: {err}");
                }
                match rx.recv_timeout(RETRY_DELAY) {
                    Ok(value) => intensity = value,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                last_error = None;
            }
        } else {
            pcm = decode_purr(|| poll_intensity(&rx, &mut intensity) && intensity > 0.0)?;
        }
    }
    Ok(())
}

pub(super) struct Com;

impl Com {
    pub(super) fn initialize() -> Result<Self> {
        // SAFETY: This thread owns the COM apartment and pairs each success with uninitialize.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: All COM interfaces have been dropped on this thread.
        unsafe { CoUninitialize() };
    }
}

struct MediaFoundation;

impl MediaFoundation {
    fn startup() -> Result<Self> {
        // SAFETY: Run on our COM-initialized thread, not a media work queue callback.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)? };
        Ok(Self)
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: Balanced with startup, after releasing the reader and byte stream.
        let _ = unsafe { MFShutdown() };
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Format {
    pub(super) sample_rate: u32,
    pub(super) channels: u16,
}

impl Format {
    fn from_media_type(media_type: &IMFMediaType) -> Result<Self> {
        // SAFETY: The reader supplied a live media type on this thread.
        unsafe {
            let sample_rate = media_type.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            let channels = media_type.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?;
            if media_type.GetGUID(&MF_MT_SUBTYPE)? != MFAudioFormat_PCM
                || media_type.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)? != 16
                || !(1..=2).contains(&channels)
                || !(8_000..=192_000).contains(&sample_rate)
            {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            Ok(Self {
                sample_rate,
                channels: channels as u16,
            })
        }
    }
}

pub(super) struct Pcm {
    pub(super) format: Format,
    pub(super) samples: Vec<i16>,
}

fn decode_purr(active: impl FnMut() -> bool) -> Result<Option<Pcm>> {
    decode_mp3(MP3, w!("purring-cat.mp3"), true, active)
}

pub(super) fn decode_mp3(
    mp3: &[u8],
    name: PCWSTR,
    looping: bool,
    mut active: impl FnMut() -> bool,
) -> Result<Option<Pcm>> {
    if !active() {
        return Ok(None);
    }
    let _mf = MediaFoundation::startup()?;
    let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    // The embedded buffer and reader live until all returned samples have been copied.
    unsafe {
        let stream = SHCreateMemStream(Some(mp3)).ok_or(E_OUTOFMEMORY)?;
        let bytes = MFCreateMFByteStreamOnStream(&stream)?;
        let attributes = bytes.cast::<IMFAttributes>()?;
        attributes.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("audio/mpeg"))?;
        attributes.SetString(&MF_BYTESTREAM_ORIGIN_NAME, name)?;
        let reader = MFCreateSourceReaderFromByteStream(&bytes, None)?;
        let requested = MFCreateMediaType()?;
        requested.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        requested.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        requested.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        reader.SetCurrentMediaType(audio, None, &requested)?;
        let format = Format::from_media_type(&reader.GetCurrentMediaType(audio)?)?;
        let mut samples = Vec::new();
        while active() {
            let mut flags = 0;
            let mut sample = None;
            reader.ReadSample(audio, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0
                && Format::from_media_type(&reader.GetCurrentMediaType(audio)?)? != format
            {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut len = 0;
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let len = len as usize;
                let valid = len == 0
                    || (!data.is_null()
                        && len <= isize::MAX as usize
                        && len.is_multiple_of(usize::from(format.channels) * size_of::<i16>()));
                if valid && len > 0 {
                    samples.extend(
                        slice::from_raw_parts(data, len)
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(i16::from_le_bytes),
                    );
                }
                buffer.Unlock()?;
                if !valid {
                    return Err(MF_E_INVALIDMEDIATYPE.into());
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if samples.is_empty() {
                    return Err(E_FAIL.into());
                }
                if looping {
                    smooth_loop(
                        &mut samples,
                        usize::from(format.channels),
                        (format.sample_rate / 20) as usize,
                    );
                }
                return Ok(Some(Pcm { format, samples }));
            }
        }
        Ok(None)
    }
}

fn smooth_loop(samples: &mut Vec<i16>, channels: usize, max_overlap: usize) {
    let frames = max_overlap.min(samples.len() / channels / 3);
    if frames < 2 {
        return;
    }
    // Overlap the tail with the head to avoid a click or MP3 padding gap on wrap.
    let end = samples.len() - frames * channels;
    let (head, tail) = samples.split_at_mut(end);
    for i in 0..tail.len() {
        let blend = (i / channels) as f32 / (frames - 1) as f32;
        head[i] = (f32::from(tail[i]) * (1.0 - blend) + f32::from(head[i]) * blend) as i16;
    }
    samples.truncate(end);
}

#[derive(Default)]
struct Mixer {
    cursor: usize,
    gain: f32,
}

impl Mixer {
    fn fill(&mut self, pcm: &Pcm, target: f32, output: &mut [i16]) {
        let target = target * 0.55;
        let seconds = if target > 0.0 { 0.14 } else { 0.22 };
        let step = -(-1.0 / (pcm.format.sample_rate as f32 * seconds)).exp_m1();
        for frame in output.chunks_exact_mut(usize::from(pcm.format.channels)) {
            self.gain += (target - self.gain) * step;
            for sample in frame {
                *sample = (f32::from(pcm.samples[self.cursor]) * self.gain).round() as i16;
                self.cursor += 1;
                if self.cursor == pcm.samples.len() {
                    self.cursor = 0;
                }
            }
        }
    }
}

fn play(pcm: &Pcm, rx: &Receiver<f32>, intensity: &mut f32) -> Result<()> {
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
        let mut fill = |frames: u32, target| -> Result<bool> {
            if frames != 0 {
                let data = render.GetBuffer(frames)?;
                let count = frames as usize * usize::from(channels);
                mixer.fill(
                    pcm,
                    target,
                    slice::from_raw_parts_mut(data.cast::<i16>(), count),
                );
                render.ReleaseBuffer(frames, 0)?;
            }
            Ok(target == 0.0 && mixer.gain < 0.0001)
        };
        if !poll_intensity(rx, intensity) || *intensity == 0.0 {
            return Ok(());
        }
        fill(capacity, *intensity)?;
        client.Start()?;
        loop {
            let wait = WaitForSingleObject(*event, 250);
            if !poll_intensity(rx, intensity) {
                break;
            }
            if wait == WAIT_FAILED {
                return Err(Error::from_thread());
            }
            if wait != WAIT_OBJECT_0 {
                return Err(E_FAIL.into());
            }
            let available = capacity.saturating_sub(client.GetCurrentPadding()?);
            if fill(available, *intensity)? {
                break;
            }
        }
        client.Stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_does_not_open_an_audio_device() {
        let mut backend = Backend::default();
        backend.set_intensity(0.0);
        assert!(backend.worker.is_none());
    }

    #[test]
    fn mixer_wraps_on_channel_boundaries_and_fades_smoothly() {
        let pcm = Pcm {
            format: Format {
                channels: 2,
                sample_rate: 8000,
            },
            samples: vec![16000, -16000, 16000, -16000],
        };
        let mut mixer = Mixer::default();
        let mut out = vec![0_i16; 16000];
        mixer.fill(&pcm, 0.85, &mut out);
        assert_eq!(mixer.cursor, 0);
        assert!(out[0] > 0 && out[0] < 20);
        assert!(out[15998] > 7400 && out[15998] <= 7480);
        assert!(
            out.as_chunks::<2>()
                .0
                .iter()
                .all(|&[left, right]| left == -right)
        );
        mixer.fill(&pcm, 0.0, &mut out);
        assert!(out[0] > 7400 && out[15998] < 100);
    }

    #[test]
    #[ignore = "requires a Windows audio output device; sends only silent samples"]
    fn output_stream_stops_after_a_silent_fade() {
        let _com = Com::initialize().unwrap();
        let pcm = Pcm {
            format: Format {
                sample_rate: 44100,
                channels: 1,
            },
            samples: vec![0; 4410],
        };
        let (tx, rx) = mpsc::channel();
        let stop = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            tx.send(0.0).unwrap();
            thread::sleep(Duration::from_secs(3));
        });
        let started = Instant::now();
        let mut intensity = 0.85;
        play(&pcm, &rx, &mut intensity).unwrap();
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(intensity, 0.0);
        stop.join().unwrap();
    }

    #[test]
    #[ignore = "requires the Windows Media Foundation MP3 codec"]
    fn bundled_recording_decodes_without_opening_an_output_device() {
        let _com = Com::initialize().unwrap();
        let pcm = decode_purr(|| true).unwrap().unwrap();
        assert!(
            pcm.samples.len() > pcm.format.sample_rate as usize * usize::from(pcm.format.channels)
        );
        assert!(pcm.samples.iter().any(|s| s.unsigned_abs() > 100));
        assert!(
            pcm.samples
                .len()
                .is_multiple_of(usize::from(pcm.format.channels))
        );
    }
}
