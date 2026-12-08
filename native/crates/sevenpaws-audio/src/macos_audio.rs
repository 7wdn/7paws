//! Offline AVAudioPlayer decoding and playback on dedicated workers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool},
};
use objc2_foundation::NSData;

const PURR: &[u8] = include_bytes!("../../../../public/audio/purring-cat.mp3");
const HANDOFF: &[u8] = include_bytes!("../../../../public/audio/cat-standoff.mp3");

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

struct Player {
    object: Retained<AnyObject>,
    _data: Retained<NSData>,
}

impl Player {
    fn new(bytes: &[u8], looping: bool) -> Result<Self, String> {
        let data = NSData::with_bytes(bytes);
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // initWithData consumes the +1 allocated reference, including when it fails.
        let allocated: *mut AnyObject = unsafe { msg_send![class!(AVAudioPlayer), alloc] };
        let object: *mut AnyObject =
            unsafe { msg_send![allocated, initWithData: &*data, error: &mut error] };
        let object = unsafe { Retained::from_raw(object) }
            .ok_or_else(|| "AVAudioPlayer could not decode the bundled recording".to_owned())?;
        unsafe {
            let _: () =
                msg_send![&*object, setNumberOfLoops: if looping { -1_isize } else { 0_isize }];
            let _: Bool = msg_send![&*object, prepareToPlay];
        }
        Ok(Self {
            object,
            _data: data,
        })
    }

    fn start(&self) -> bool {
        let ok: Bool = unsafe { msg_send![&*self.object, play] };
        ok.as_bool()
    }

    fn volume(&self, volume: f32, fade: bool) {
        unsafe {
            if fade {
                let _: () = msg_send![&*self.object, setVolume: volume, fadeDuration: 0.15_f64];
            } else {
                let _: () = msg_send![&*self.object, setVolume: volume];
            }
        }
    }

    fn playing(&self) -> bool {
        let active: Bool = unsafe { msg_send![&*self.object, isPlaying] };
        active.as_bool()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![&*self.object, stop];
        }
    }
}

#[derive(Default)]
pub(super) struct PurrBackend {
    sender: Option<Sender<f32>>,
}

impl PurrBackend {
    pub(super) fn set_intensity(&mut self, intensity: f32) {
        if self.sender.is_none() && intensity > 0. {
            let (sender, receiver) = mpsc::channel();
            if std::thread::Builder::new()
                .name("7paws-purr".into())
                .spawn(move || autoreleasepool(|_| purr_worker(receiver)))
                .is_ok()
            {
                self.sender = Some(sender);
            }
        }
        if let Some(sender) = &self.sender
            && sender.send(intensity).is_err()
        {
            self.sender = None;
        }
    }
}

fn purr_worker(receiver: Receiver<f32>) {
    let mut player: Option<Player> = None;
    let mut silent_since = None;
    loop {
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(intensity) => {
                if intensity > 0. {
                    silent_since = None;
                    if player.is_none() {
                        match Player::new(PURR, true) {
                            Ok(created) => {
                                created.volume(intensity, false);
                                if !created.start() {
                                    continue;
                                }
                                player = Some(created);
                            }
                            Err(error) => {
                                eprintln!("[7paws] purr output unavailable: {error}");
                                return;
                            }
                        }
                    } else if let Some(player) = &player {
                        player.volume(intensity, true);
                    }
                } else if let Some(player) = &player {
                    player.volume(0., true);
                    silent_since.get_or_insert_with(Instant::now);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if silent_since.is_some_and(|at| at.elapsed() >= Duration::from_millis(180)) {
            player = None;
            silent_since = None;
        }
    }
}

#[derive(Default)]
pub(super) struct HandoffBackend {
    active: Arc<AtomicBool>,
    cancel: Option<Arc<AtomicBool>>,
}

impl HandoffBackend {
    pub(super) fn play(&mut self) {
        if self.active.swap(true, Ordering::AcqRel) {
            return;
        }
        let active = Arc::clone(&self.active);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let result = std::thread::Builder::new()
            .name("7paws-handoff-audio".into())
            .spawn(move || {
                struct Active(Arc<AtomicBool>);
                impl Drop for Active {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _active = Active(active);
                autoreleasepool(|_| {
                    if worker_cancel.load(Ordering::Acquire) {
                        return;
                    }
                    match Player::new(HANDOFF, false) {
                        Ok(player) => {
                            if !worker_cancel.load(Ordering::Acquire) && player.start() {
                                while player.playing() && !worker_cancel.load(Ordering::Acquire) {
                                    std::thread::sleep(Duration::from_millis(20));
                                }
                            }
                        }
                        Err(error) => eprintln!("[7paws] handoff audio unavailable: {error}"),
                    }
                });
            });
        if result.is_ok() {
            self.cancel = Some(cancel);
        } else {
            self.active.store(false, Ordering::Release);
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub(super) fn stop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        // A cancelled worker must never clear a newer recording's active flag.
        let old_active = std::mem::take(&mut self.active);
        old_active.store(false, Ordering::Release);
    }
}

impl Drop for HandoffBackend {
    fn drop(&mut self) {
        self.stop();
    }
}
