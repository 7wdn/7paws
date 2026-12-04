use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use windows::Win32::Foundation::{E_FAIL, WAIT_OBJECT_0};
use windows::Win32::Media::Speech::{
    ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPCAT_VOICES, SPF_ASYNC, SPF_IS_NOT_XML,
    SPF_PURGEBEFORESPEAK, SpObjectTokenCategory, SpVoice,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{Error, PCWSTR, Result, w};

struct Request {
    text: String,
    language: String,
}

#[derive(Default)]
pub struct Speech {
    sender: Option<Sender<Request>>,
}

impl Speech {
    pub fn say(&mut self, text: &str, language: &str) {
        if text.is_empty() {
            return;
        }
        if self.sender.is_none() {
            let (sender, receiver) = mpsc::channel();
            match std::thread::Builder::new()
                .name("7paws-reminder-voice".into())
                .spawn(move || run(receiver))
            {
                Ok(_) => self.sender = Some(sender),
                Err(err) => {
                    eprintln!("[7paws] could not start local voice: {err}");
                    return;
                }
            }
        }
        let request = Request {
            text: text.into(),
            language: language.into(),
        };
        if self.sender.as_ref().unwrap().send(request).is_err() {
            self.sender = None;
        }
    }
}

fn run(receiver: Receiver<Request>) {
    let mut voice: Option<Voice> = None;
    loop {
        let next = if voice.is_some() {
            receiver.recv_timeout(Duration::from_millis(250))
        } else {
            receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(request) => {
                if voice.is_none() {
                    match Voice::new() {
                        Ok(created) => voice = Some(created),
                        Err(err) => {
                            eprintln!("[7paws] local voice unavailable: {err}");
                            continue;
                        }
                    }
                }
                if let Err(err) = voice
                    .as_mut()
                    .unwrap()
                    .speak(&request.text, &request.language)
                {
                    eprintln!("[7paws] could not speak reminder locally: {err}");
                    voice = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if voice.as_ref().is_some_and(Voice::has_finished) {
                    voice = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

struct Com;

impl Com {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

struct Voice {
    sapi: ISpVoice,
    _com: Com,
}

impl Voice {
    fn new() -> Result<Self> {
        let com = Com::new()?;
        let sapi = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { sapi, _com: com })
    }

    fn has_finished(&self) -> bool {
        // A successful HRESULT from WaitUntilDone can still mean timed out.
        unsafe { WaitForSingleObject(self.sapi.SpeakCompleteEvent(), 0) == WAIT_OBJECT_0 }
    }

    fn speak(&mut self, text: &str, language: &str) -> Result<()> {
        let token = local_voice(language)?;
        unsafe {
            self.sapi.SetVoice(&token)?;
        }
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            self.sapi.Speak(
                PCWSTR(text.as_ptr()),
                (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32,
                None,
            )
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        unsafe {
            let _ = self.sapi.Speak(w!(""), SPF_PURGEBEFORESPEAK.0 as u32, None);
        }
    }
}

fn language_rank(language: &str, ids: &str) -> u8 {
    let target = match language {
        "zh-CN" => 0x804,
        "zh-TW" => 0x404,
        _ => 0x409,
    };
    ids.split(';')
        .filter_map(|id| u16::from_str_radix(id.trim(), 16).ok())
        .map(|id| {
            if id == target {
                0
            } else if id & 0x3ff == target & 0x3ff {
                1
            } else {
                2
            }
        })
        .min()
        .unwrap_or(2)
}

fn local_voice(language: &str) -> Result<ISpObjectToken> {
    unsafe {
        let category: ISpObjectTokenCategory =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)?;
        category.SetId(SPCAT_VOICES, false)?;
        let tokens = category.EnumTokens(PCWSTR::null(), PCWSTR::null())?;
        let mut count = 0;
        tokens.GetCount(&mut count)?;
        let mut best: Option<(u8, ISpObjectToken)> = None;
        for i in 0..count {
            let token = tokens.Item(i)?;
            let Ok(attributes) = token.OpenKey(w!("Attributes")) else {
                continue;
            };
            let Ok(vendor) = attributes.GetStringValue(w!("Vendor")) else {
                continue;
            };
            let microsoft = vendor
                .to_string()
                .is_ok_and(|value| value.eq_ignore_ascii_case("Microsoft"));
            CoTaskMemFree(Some(vendor.0.cast()));
            if !microsoft {
                continue;
            }
            let Ok(ids) = attributes.GetStringValue(w!("Language")) else {
                continue;
            };
            let rank = language_rank(language, &ids.to_string().unwrap_or_default());
            CoTaskMemFree(Some(ids.0.cast()));
            if best.as_ref().is_none_or(|(prior, _)| rank < *prior) {
                best = Some((rank, token));
            }
        }
        best.map(|(_, token)| token)
            .ok_or_else(|| Error::new(E_FAIL, "No installed offline Windows voice is available"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_voice_selection_prefers_exact_language_then_family() {
        assert_eq!(language_rank("zh-CN", "804"), 0);
        assert_eq!(language_rank("zh-TW", "804;404"), 0);
        assert_eq!(language_rank("zh-TW", "c04"), 1);
        assert_eq!(language_rank("en", "809"), 1);
        assert_eq!(language_rank("en", "804"), 2);
        assert_eq!(language_rank("en", "not-a-language"), 2);
    }

    #[test]
    #[ignore = "requires an installed Windows SAPI voice; writes audio to memory only"]
    fn installed_voice_generates_audio_without_speaker_output() {
        use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
        use windows::Win32::Media::Speech::{ISpStream, SpStream};
        use windows::Win32::System::Com::{STATFLAG_NONAME, STATSTG};
        use windows::Win32::UI::Shell::SHCreateMemStream;
        use windows::core::GUID;

        let mut voice = Voice::new().unwrap();
        unsafe {
            let memory = SHCreateMemStream(None).unwrap();
            let stream: ISpStream =
                CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER).unwrap();
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: 22050,
                nAvgBytesPerSec: 44100,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let wave_format = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
            stream
                .SetBaseStream(&memory, &wave_format, &format)
                .unwrap();
            voice.sapi.SetOutput(&stream, false).unwrap();
            voice.sapi.Pause().unwrap();
            voice.speak("Take a break. 该喝水了。", "zh-CN").unwrap();
            assert!(voice.sapi.WaitUntilDone(0).is_ok());
            assert!(
                !voice.has_finished(),
                "paused speech is pending, not completed"
            );
            voice.sapi.Resume().unwrap();
            assert_eq!(
                WaitForSingleObject(voice.sapi.SpeakCompleteEvent(), 10_000),
                WAIT_OBJECT_0
            );
            assert!(voice.has_finished());
            let mut stats = STATSTG::default();
            memory.Stat(&mut stats, STATFLAG_NONAME).unwrap();
            assert!(stats.cbSize > 4096, "no PCM audio was produced");
        }
    }
}
