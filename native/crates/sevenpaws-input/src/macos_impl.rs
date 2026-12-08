//! Listen-only event tap; callbacks never wait, log or retain event contents.

use std::cell::Cell;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use core_foundation::{
    base::TCFType, boolean::CFBoolean, dictionary::CFDictionary, string::CFString,
};

use crate::macos_filter::{Filter, Raw};
use crate::{InputSample, MouseButton};

static STARTED: OnceLock<()> = OnceLock::new();
static TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static CURSOR_SCALE: AtomicU64 = AtomicU64::new(1_f64.to_bits());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionStatus {
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub tap_active: bool,
}

impl PermissionStatus {
    pub fn trusted(self) -> bool {
        self.accessibility && self.input_monitoring
    }
}

/// Must match the overlay's screen-coordinate scale, rather than an event's display scale.
pub fn set_cursor_scale(scale: f64) {
    if scale.is_finite() && scale > 0. {
        CURSOR_SCALE.store(scale.to_bits(), Ordering::Relaxed);
    }
}

pub fn permission_status() -> PermissionStatus {
    PermissionStatus {
        accessibility: unsafe { AXIsProcessTrusted() != 0 || CGPreflightPostEventAccess() != 0 },
        input_monitoring: unsafe {
            // Prefer IOHID on modern macOS, where the CG preflight can stay false.
            optional_check(c"IOHIDCheckAccess").map_or_else(
                || CGPreflightListenEventAccess() != 0,
                |check| check(1) == 0,
            )
        },
        tap_active: TAP_ACTIVE.load(Ordering::Acquire),
    }
}

/// Requests run on the AppKit main thread, never from the tap worker.
pub fn request_permissions() -> PermissionStatus {
    if unsafe { pthread_main_np() } == 0 {
        return permission_status();
    }
    let options = CFDictionary::from_CFType_pairs(&[(
        CFString::new("AXTrustedCheckOptionPrompt"),
        CFBoolean::true_value(),
    )]);
    unsafe {
        AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef().cast());
        if let Some(request) = optional_request(c"IOHIDRequestAccess") {
            request(1);
        } else {
            CGRequestListenEventAccess();
        }
    }
    permission_status()
}

pub fn open_permission_settings() -> Result<(), String> {
    let status = permission_status();
    let pane = if !status.accessibility {
        "Privacy_Accessibility"
    } else {
        "Privacy_ListenEvent"
    };
    std::process::Command::new("/usr/bin/open")
        .arg(format!(
            "x-apple.systempreferences:com.apple.preference.security?{pane}"
        ))
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn start(privacy: Arc<AtomicBool>) -> Result<Receiver<InputSample>, String> {
    STARTED
        .set(())
        .map_err(|_| "input already started".to_owned())?;
    let (raw_tx, raw_rx) = mpsc::sync_channel(1024);
    let (event_tx, event_rx) = mpsc::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let consumer_alive = Arc::clone(&alive);
    std::thread::Builder::new()
        .name("7paws-input-filter".into())
        .spawn(move || {
            let mut filter = Filter::default();
            while let Ok(raw) = raw_rx.recv() {
                let now = Instant::now();
                let scale = f64::from_bits(CURSOR_SCALE.load(Ordering::Relaxed));
                if let Some(event) = filter.apply(raw, privacy.load(Ordering::Relaxed), scale, now)
                    && event_tx.send(InputSample { event, at: now }).is_err()
                {
                    break;
                }
            }
            consumer_alive.store(false, Ordering::Release);
        })
        .map_err(|error| error.to_string())?;
    std::thread::Builder::new()
        .name("7paws-event-tap".into())
        .spawn(move || {
            run_tap(raw_tx, &alive);
        })
        .map_err(|error| error.to_string())?;
    // Missing permissions are a visible, recoverable state, not a startup failure.
    Ok(event_rx)
}

struct Context {
    sender: SyncSender<Raw>,
    disabled: Cell<bool>,
}

fn run_tap(sender: SyncSender<Raw>, alive: &AtomicBool) {
    let context = Context {
        sender,
        disabled: Cell::new(false),
    };
    while alive.load(Ordering::Acquire) {
        if !permission_status().trusted() {
            TAP_ACTIVE.store(false, Ordering::Release);
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        context.disabled.set(false);
        let port = unsafe {
            CGEventTapCreate(
                0,
                0,
                1,
                EVENT_MASK,
                callback,
                (&context as *const Context).cast_mut().cast(),
            )
        };
        if port.is_null() {
            TAP_ACTIVE.store(false, Ordering::Release);
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let source = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0) };
        if source.is_null() {
            unsafe {
                CFMachPortInvalidate(port);
                CFRelease(port);
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        unsafe {
            let runloop = CFRunLoopGetCurrent();
            CFRunLoopAddSource(runloop, source, kCFRunLoopCommonModes);
            CGEventTapEnable(port, true);
            TAP_ACTIVE.store(true, Ordering::Release);
            while alive.load(Ordering::Acquire)
                && permission_status().trusted()
                && !context.disabled.get()
            {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1., false);
            }
            TAP_ACTIVE.store(false, Ordering::Release);
            CGEventTapEnable(port, false);
            CFMachPortInvalidate(port);
            CFRunLoopRemoveSource(runloop, source, kCFRunLoopCommonModes);
            CFRelease(source);
            CFRelease(port);
        }
    }
}

const EVENT_MASK: u64 = (1 << 1)
    | (1 << 2)
    | (1 << 3)
    | (1 << 4)
    | (1 << 5)
    | (1 << 6)
    | (1 << 7)
    | (1 << 10)
    | (1 << 11)
    | (1 << 12)
    | (1 << 22)
    | (1 << 25)
    | (1 << 26)
    | (1 << 27);

unsafe extern "C" fn callback(
    _proxy: *mut c_void,
    kind: u32,
    event: *mut c_void,
    info: *mut c_void,
) -> *mut c_void {
    // Context lives until the port is invalidated and removed from this thread's run loop.
    let context = unsafe { &*info.cast::<Context>() };
    if kind >= u32::MAX - 1 {
        context.disabled.set(true);
        return event;
    }
    if event.is_null() {
        return event;
    }
    let raw = match kind {
        10..=12 => {
            let code = unsafe { CGEventGetIntegerValueField(event, 9) } as u16;
            let down = match kind {
                10 => true,
                11 => false,
                _ if code == 0x39 => unsafe { CGEventGetFlags(event) & (1 << 16) != 0 },
                _ => unsafe { CGEventSourceKeyState(0, code) },
            };
            Some(Raw::Key { code, down })
        }
        5 | 6 | 7 | 27 => {
            let point = unsafe { CGEventGetLocation(event) };
            Some(Raw::Mouse {
                x: point.x,
                y: point.y,
            })
        }
        1 | 2 => Some(Raw::Button(MouseButton::Left, kind == 1)),
        3 | 4 => Some(Raw::Button(MouseButton::Right, kind == 3)),
        25 | 26 if unsafe { CGEventGetIntegerValueField(event, 3) } == 2 => {
            Some(Raw::Button(MouseButton::Middle, kind == 25))
        }
        22 => Some(Raw::Wheel(unsafe {
            CGEventGetIntegerValueField(event, 11)
        })),
        _ => None,
    };
    if let Some(raw) = raw {
        let _ = context.sender.try_send(raw);
    }
    event
}

unsafe fn optional_check(name: &std::ffi::CStr) -> Option<unsafe extern "C" fn(u32) -> u32> {
    let ptr = unsafe { dlsym(iokit(), name.as_ptr()) };
    (!ptr.is_null()).then(|| unsafe {
        std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> u32>(ptr)
    })
}

unsafe fn optional_request(name: &std::ffi::CStr) -> Option<unsafe extern "C" fn(u32) -> bool> {
    let ptr = unsafe { dlsym(iokit(), name.as_ptr()) };
    (!ptr.is_null()).then(|| unsafe {
        std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> bool>(ptr)
    })
}

fn iokit() -> *mut c_void {
    static HANDLE: OnceLock<usize> = OnceLock::new();
    // Keep the framework loaded for the lifetime of the cached function pointers.
    let handle = *HANDLE.get_or_init(|| unsafe {
        dlopen(
            c"/System/Library/Frameworks/IOKit.framework/IOKit".as_ptr(),
            1,
        ) as usize
    });
    if handle == 0 {
        (-2_isize) as *mut c_void
    } else {
        handle as *mut c_void
    }
}

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
}
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightPostEventAccess() -> u8;
    fn CGPreflightListenEventAccess() -> u8;
    fn CGRequestListenEventAccess() -> u8;
    fn CGEventTapCreate(
        location: u32,
        placement: u32,
        options: u32,
        mask: u64,
        callback: unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void,
        info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enabled: bool);
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventGetFlags(event: *mut c_void) -> u64;
    fn CGEventGetLocation(event: *mut c_void) -> Point;
    fn CGEventSourceKeyState(state: u32, key: u16) -> bool;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFMachPortInvalidate(port: *mut c_void);
    fn CFRunLoopAddSource(runloop: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRemoveSource(runloop: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source: bool) -> i32;
    fn CFRelease(value: *const c_void);
}
unsafe extern "C" {
    fn pthread_main_np() -> i32;
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
