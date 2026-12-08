//! Offline system speech; each worker owns its synthesizer and run loop.

use std::ffi::c_void;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Sender},
};
use std::time::{Duration, Instant};

use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool},
};
use objc2_foundation::NSString;

struct Request {
    text: String,
    language: String,
}

#[derive(Default)]
pub struct Speech {
    sender: Option<Sender<Request>>,
    cancelled: Arc<AtomicBool>,
}

impl Speech {
    pub fn say(&mut self, text: &str, language: &str) {
        if text.trim().is_empty() {
            return;
        }
        if self.sender.is_none() {
            let (sender, receiver) = mpsc::channel::<Request>();
            let cancelled = Arc::clone(&self.cancelled);
            if std::thread::Builder::new()
                .name("7paws-reminder-voice".into())
                .spawn(move || {
                    while let Ok(request) = receiver.recv() {
                        if cancelled.load(Ordering::Acquire) {
                            break;
                        }
                        autoreleasepool(|_| speak(request, &cancelled));
                    }
                })
                .is_ok()
            {
                self.sender = Some(sender);
            }
        }
        if let Some(sender) = &self.sender
            && sender
                .send(Request {
                    text: text.into(),
                    language: language.into(),
                })
                .is_err()
        {
            self.sender = None;
        }
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn speak(request: Request, cancelled: &AtomicBool) {
    let text = NSString::from_str(&request.text);
    let synth: Retained<AnyObject> = unsafe { msg_send![class!(AVSpeechSynthesizer), new] };
    let utterance: Retained<AnyObject> =
        unsafe { msg_send![class!(AVSpeechUtterance), speechUtteranceWithString: &*text] };
    let voices: Retained<AnyObject> =
        unsafe { msg_send![class!(AVSpeechSynthesisVoice), speechVoices] };
    let count: usize = unsafe { msg_send![&*voices, count] };
    let mut best: Option<(u8, *mut AnyObject)> = None;
    for index in 0..count {
        let voice: *mut AnyObject = unsafe { msg_send![&*voices, objectAtIndex: index] };
        let language: Retained<NSString> = unsafe { msg_send![voice, language] };
        let rank = crate::voice_language::rank(&language.to_string(), &request.language);
        if rank > 0 && best.is_none_or(|(previous, _)| rank > previous) {
            best = Some((rank, voice));
        }
    }
    // An absent offline voice stays silent rather than selecting an unrelated language.
    let Some((_, voice)) = best else {
        eprintln!(
            "[7paws] no installed offline voice matches {}",
            request.language
        );
        return;
    };
    unsafe {
        let _: () = msg_send![&*utterance, setVoice: voice];
        let _: () = msg_send![&*synth, speakUtterance: &*utterance];
    }
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        // AVSpeech callbacks run on this thread's live CFRunLoop.
        unsafe {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);
        }
        // A run loop with no sources returns immediately; never spin while speaking.
        std::thread::sleep(Duration::from_millis(20));
        let speaking: Bool = unsafe { msg_send![&*synth, isSpeaking] };
        if cancelled.load(Ordering::Acquire) || Instant::now() >= deadline {
            unsafe {
                let _: Bool = msg_send![&*synth, stopSpeakingAtBoundary: 0_isize];
            }
            break;
        }
        if !speaking.as_bool() {
            break;
        }
    }
}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source: bool) -> i32;
}
