//! AppKit lives on the main thread; Metal presents directly to the overlay layer.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, class, define_class, msg_send, sel};
use objc2_foundation::{
    MainThreadMarker, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};

use super::head_pick::HeadHitTest;
use super::macos_geometry::DesktopCoordinates;
use super::macos_schedule::{Activity, OUTSIDE_CLICK_DELAY, Schedule, pointer_interval};
use sevenpaws_ui_protocol::{SETTINGS_SIZE, SettingsPlacement};

#[repr(C)]
struct ImageRef {
    _private: [u8; 0],
}

// CGImageRef is a Core Graphics pointer, not an Objective-C object argument.
unsafe impl objc2::RefEncode for ImageRef {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGImage", &[]));
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}
unsafe extern "C" {
    static mach_task_self_: libc::mach_port_t;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize)>,
    ) -> *mut c_void;
    fn CGDataProviderRelease(provider: *mut c_void);
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGImageCreate(
        width: usize,
        height: usize,
        component_bits: usize,
        pixel_bits: usize,
        row_bytes: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *mut c_void,
        decode: *const f64,
        interpolate: bool,
        intent: u32,
    ) -> *mut ImageRef;
    fn CGImageRelease(image: *mut ImageRef);
}

#[derive(Clone, Copy, Debug)]
pub struct OverlayWindow {
    pub width: u32,
    pub height: u32,
}

impl OverlayWindow {
    /// AppKit handles remain on the main thread; Metal uses a separate layer handle.
    pub fn hwnd_raw(&self) -> isize {
        0
    }
}

/// Retains the overlay's CAMetalLayer independently of its main-thread NSView.
pub struct MetalLayer {
    layer: Retained<AnyObject>,
}

// CAMetalLayer supports drawable access from the render thread. This handle
// never exposes the NSView, and view geometry is changed only on the main thread.
unsafe impl Send for MetalLayer {}
unsafe impl Sync for MetalLayer {}

impl MetalLayer {
    pub fn as_ptr(&self) -> *mut c_void {
        Retained::as_ptr(&self.layer).cast_mut().cast()
    }

    /// Bounds drawable acquisition when a hosted layer is hidden or occluded.
    /// Call after surface configuration, which disables this timeout in wgpu.
    pub fn enable_drawable_timeout(&self) {
        unsafe {
            let _: () = msg_send![&self.layer, setAllowsNextDrawableTimeout: true];
        }
    }
}

/// Acquires a render-thread handle while the overlay is on the AppKit main thread.
pub fn metal_layer(_window: OverlayWindow) -> Result<MetalLayer, String> {
    MainThreadMarker::new().ok_or("the Metal layer must be acquired on the AppKit main thread")?;
    DESKTOP.with(|state| {
        let state = state.borrow();
        let desktop = state.as_ref().ok_or("the pet window is closed")?;
        Ok(MetalLayer {
            layer: desktop.metal_layer.clone(),
        })
    })
}

/// Reclaims autoreleased Metal drawables after each render-thread frame.
pub fn with_metal_autorelease_pool<T>(work: impl FnOnce() -> T) -> T {
    autoreleasepool(|_| work())
}

#[derive(Clone, Copy, Debug)]
pub enum OverlayEvent {
    Pet { side: i8, at: Instant },
    DragEnd { x: i32, y: i32 },
    OpenSettings,
    CloseSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleVisible,
    ToggleClickThrough,
    OpenSettings,
    Quit,
}

#[derive(Clone)]
pub struct TrayLabels {
    pub tip: String,
    pub toggle_visible: String,
    pub toggle_click_through: String,
    pub open_settings: String,
    pub quit: String,
}

pub enum LoopTick {
    Message,
    Settings,
    Position,
    PanelRetry,
}

#[derive(Clone, Copy)]
struct Snapshot {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    visible: bool,
}

static SNAPSHOT: Mutex<Snapshot> = Mutex::new(Snapshot {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
    scale: 1.,
    visible: false,
});
static CLOSING: AtomicBool = AtomicBool::new(false);
static REGIONS: Mutex<Vec<[f32; 4]>> = Mutex::new(Vec::new());
static HEAD: Mutex<Option<HeadHitTest>> = Mutex::new(None);
static SINK: Mutex<Option<mpsc::Sender<OverlayEvent>>> = Mutex::new(None);

struct Card {
    window: Retained<AnyObject>,
    body: Retained<AnyObject>,
    label: Retained<AnyObject>,
    height: Cell<f64>,
    deadline: Option<Instant>,
    position: Cell<Option<(f64, f64)>>,
}

struct Tray {
    item: Retained<AnyObject>,
    menu: Retained<AnyObject>,
    _target: Retained<TrayTarget>,
    handler: Arc<dyn Fn(TrayCommand) + Send + Sync>,
}

#[derive(Clone, Copy)]
struct Gesture {
    cursor: (f64, f64),
    origin: (i32, i32),
    side: i8,
}

struct Desktop {
    window: Retained<AnyObject>,
    content_view: Retained<AnyObject>,
    metal_layer: Retained<AnyObject>,
    coordinates: DesktopCoordinates,
    always_on_top: bool,
    locked: bool,
    retry: bool,
    buttons: [bool; 3],
    ignores_mouse: bool,
    pointer_dirty: bool,
    cards_dirty: bool,
    gesture: Option<Gesture>,
    settings_pid: Option<u32>,
    outside_click: Option<Instant>,
    tray: Option<Tray>,
    reminder: Option<Card>,
    permission: Option<Card>,
}

impl Desktop {
    fn activity(&self) -> Activity {
        let visible = SNAPSHOT.lock().unwrap().visible;
        Activity {
            pointer_dirty: self.pointer_dirty,
            cards_dirty: self.cards_dirty,
            cards: visible && (self.permission.is_some() || self.reminder.is_some()),
            topmost: visible && self.always_on_top,
            retry: self.retry,
            outside_click: self.outside_click,
            reminder: self.reminder.as_ref().and_then(|card| card.deadline),
        }
    }
}

thread_local! {
    static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    struct TrayTarget;

    unsafe impl NSObjectProtocol for TrayTarget {}

    impl TrayTarget {
        #[unsafe(method(togglePet:))]
        fn toggle_pet(&self, _sender: &AnyObject) {
            dispatch_tray(TrayCommand::ToggleVisible);
        }
        #[unsafe(method(toggleLock:))]
        fn toggle_lock(&self, _sender: &AnyObject) {
            dispatch_tray(TrayCommand::ToggleClickThrough);
        }
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: &AnyObject) {
            dispatch_tray(TrayCommand::OpenSettings);
        }
        #[unsafe(method(quitPet:))]
        fn quit_pet(&self, _sender: &AnyObject) {
            dispatch_tray(TrayCommand::Quit);
        }
    }
);

fn dispatch_tray(command: TrayCommand) {
    let handler = DESKTOP.with(|state| {
        state
            .borrow()
            .as_ref()?
            .tray
            .as_ref()
            .map(|t| Arc::clone(&t.handler))
    });
    if let Some(handler) = handler {
        handler(command);
    }
}

fn emit(event: OverlayEvent) {
    if let Some(sink) = SINK.lock().unwrap().as_ref() {
        let _ = sink.send(event);
    }
}

fn application() -> Retained<AnyObject> {
    assert!(
        MainThreadMarker::new().is_some(),
        "AppKit requires the main thread"
    );
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

pub fn configure_accessory_application() {
    let app = application();
    let _: bool = unsafe { msg_send![&app, setActivationPolicy: 1isize] };
}

pub fn initialize_desktop_scale() -> Result<(), String> {
    MainThreadMarker::new().ok_or("screen initialization requires the AppKit main thread")?;
    configure_accessory_application();
    let screen = primary_screen().ok_or("no macOS screen is available")?;
    let scale: f64 = unsafe { msg_send![&screen, backingScaleFactor] };
    SNAPSHOT.lock().unwrap().scale = scale.max(1.);
    Ok(())
}

pub fn desktop_scale() -> f32 {
    SNAPSHOT.lock().unwrap().scale as f32
}

fn primary_screen() -> Option<Retained<AnyObject>> {
    unsafe {
        let screens: Retained<AnyObject> = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![&screens, count];
        (count != 0).then(|| msg_send![&screens, objectAtIndex: 0usize])
    }
}

fn panel(rect: NSRect) -> Retained<AnyObject> {
    unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class!(NSPanel), alloc];
        let window: Retained<AnyObject> = msg_send![allocated,
            initWithContentRect: rect,
            styleMask: 128usize,
            backing: 2usize,
            defer: false];
        let _: () = msg_send![&window, setReleasedWhenClosed: false];
        let _: () = msg_send![&window, setOpaque: false];
        let clear: Retained<AnyObject> = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![&window, setBackgroundColor: &*clear];
        let _: () = msg_send![&window, setHasShadow: false];
        let _: () = msg_send![&window, setHidesOnDeactivate: false];
        let _: () = msg_send![&window, setBecomesKeyOnlyIfNeeded: true];
        let _: () = msg_send![&window, setCollectionBehavior: (1usize | (1 << 6) | (1 << 8))];
        let _: () = msg_send![&window, setLevel: 3isize];
        window
    }
}

pub fn create_overlay(
    width: u32,
    height: u32,
    position: Option<(i32, i32)>,
) -> Result<OverlayWindow, String> {
    if width == 0 || height == 0 {
        return Err("the pet window cannot be empty".into());
    }
    MainThreadMarker::new().ok_or("the pet must start on the AppKit main thread")?;
    configure_accessory_application();
    let screen = primary_screen().ok_or("no macOS screen is available")?;
    let frame: NSRect = unsafe { msg_send![&screen, frame] };
    let scale: f64 = unsafe { msg_send![&screen, backingScaleFactor] };
    let coordinates = DesktopCoordinates {
        scale: scale.max(1.),
        top: frame.origin.y + frame.size.height,
    };
    let (x, y) = position.unwrap_or_else(|| default_position(&screen, coordinates, width, height));
    let (cx, cy) = coordinates.cocoa_origin(x, y, height);
    let size = NSSize::new(f64::from(width) / scale, f64::from(height) / scale);
    let window = panel(NSRect::new(NSPoint::new(cx, cy), size));
    let content_view: Retained<AnyObject> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class!(NSView), alloc];
        msg_send![allocated, initWithFrame: NSRect::new(NSPoint::new(0., 0.), size)]
    };
    let metal_layer: Retained<AnyObject> = unsafe { msg_send![class!(CAMetalLayer), new] };
    unsafe {
        let _: () = msg_send![&metal_layer, setOpaque: false];
        let _: () = msg_send![&metal_layer, setPresentsWithTransaction: false];
        let _: () = msg_send![&metal_layer, setContentsScale: scale];
        let _: () = msg_send![&metal_layer, setFrame: NSRect::new(NSPoint::new(0., 0.), size)];
        let _: () =
            msg_send![&metal_layer, setDrawableSize: NSSize::new(width as f64, height as f64)];
        let _: () = msg_send![&content_view, setLayer: &*metal_layer];
        let _: () = msg_send![&content_view, setWantsLayer: true];
        let _: () = msg_send![&window, setTitle: &*NSString::from_str("7paws")];
        let _: () = msg_send![&window, setContentView: &*content_view];
        let _: () = msg_send![&window, setIgnoresMouseEvents: true];
        let _: () = msg_send![&window, orderFrontRegardless];
    }
    *SNAPSHOT.lock().unwrap() = Snapshot {
        x,
        y,
        width,
        height,
        scale,
        visible: true,
    };
    CLOSING.store(false, Ordering::Release);
    DESKTOP.with(|state| {
        *state.borrow_mut() = Some(Desktop {
            window,
            content_view,
            metal_layer,
            coordinates,
            always_on_top: true,
            locked: false,
            retry: false,
            buttons: [false; 3],
            ignores_mouse: true,
            pointer_dirty: true,
            cards_dirty: true,
            gesture: None,
            settings_pid: None,
            outside_click: None,
            tray: None,
            reminder: None,
            permission: None,
        });
    });
    let _: () = unsafe { msg_send![&application(), finishLaunching] };
    Ok(OverlayWindow { width, height })
}

fn default_position(
    screen: &AnyObject,
    coordinates: DesktopCoordinates,
    width: u32,
    height: u32,
) -> (i32, i32) {
    let work: NSRect = unsafe { msg_send![screen, visibleFrame] };
    let (left, top) = coordinates.origin(work.origin.x, work.origin.y, work.size.height);
    let right = left + (work.size.width * coordinates.scale) as i32;
    let bottom = top + (work.size.height * coordinates.scale) as i32;
    (
        (right - width as i32 - (28. * coordinates.scale) as i32).max(left),
        (bottom - height as i32 - (64. * coordinates.scale) as i32).max(top),
    )
}

pub fn window_position(_window: OverlayWindow) -> Option<(i32, i32)> {
    let s = *SNAPSHOT.lock().unwrap();
    (!CLOSING.load(Ordering::Acquire)).then_some((s.x, s.y))
}

pub fn window_scale(_window: OverlayWindow) -> f32 {
    SNAPSHOT.lock().unwrap().scale as f32
}

pub fn is_visible(_window: OverlayWindow) -> bool {
    SNAPSHOT.lock().unwrap().visible && !CLOSING.load(Ordering::Acquire)
}

pub fn set_hit_regions(regions: &[[f32; 4]]) {
    *REGIONS.lock().unwrap() = regions.to_vec();
}

pub fn set_head_hit_test(head: HeadHitTest) {
    *HEAD.lock().unwrap() = Some(head);
}

pub fn set_event_sink(sender: mpsc::Sender<OverlayEvent>) {
    *SINK.lock().unwrap() = Some(sender);
}

pub fn show(_window: OverlayWindow) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            unsafe {
                let _: () = msg_send![&state.window, orderFrontRegardless];
            }
            SNAPSHOT.lock().unwrap().visible = true;
            state.pointer_dirty = true;
            state.cards_dirty = true;
        }
    });
}

pub fn hide(_window: OverlayWindow) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            unsafe {
                let _: () = msg_send![&state.window, orderOut: None::<&AnyObject>];
            }
            if let Some(card) = &state.permission {
                unsafe {
                    let _: () = msg_send![&card.window, orderOut: None::<&AnyObject>];
                }
            }
            state.gesture = None;
            SNAPSHOT.lock().unwrap().visible = false;
            state.pointer_dirty = true;
        }
    });
    emit(OverlayEvent::Pet {
        side: 0,
        at: Instant::now(),
    });
}

pub fn set_always_on_top(_window: OverlayWindow, enabled: bool) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.always_on_top = enabled;
            unsafe {
                let _: () =
                    msg_send![&state.window, setLevel: if enabled { 3isize } else { 0isize }];
            }
        }
    });
}

pub fn set_click_through_locked(_window: OverlayWindow, locked: bool) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.locked = locked;
            state.pointer_dirty = true;
        }
    });
}

fn move_window(state: &mut Desktop, x: i32, y: i32) -> bool {
    let mut s = SNAPSHOT.lock().unwrap();
    if (s.x, s.y) == (x, y) {
        return false;
    }
    let (cx, cy) = state.coordinates.cocoa_origin(x, y, s.height);
    unsafe {
        let _: () = msg_send![&state.window, setFrameOrigin: NSPoint::new(cx, cy)];
    }
    s.x = x;
    s.y = y;
    state.pointer_dirty = true;
    state.cards_dirty = true;
    true
}

pub fn reset_overlay_position(_window: OverlayWindow) -> Result<(i32, i32), String> {
    DESKTOP.with(|desktop| {
        let mut desktop = desktop.borrow_mut();
        let state = desktop.as_mut().ok_or("the pet window is closed")?;
        let screen = primary_screen().ok_or("no macOS screen is available")?;
        let s = *SNAPSHOT.lock().unwrap();
        let (x, y) = default_position(&screen, state.coordinates, s.width, s.height);
        move_window(state, x, y);
        Ok((x, y))
    })
}

pub fn resize_overlay(_window: OverlayWindow, width: u32, height: u32) {
    DESKTOP.with(|desktop| {
        if let Some(state) = desktop.borrow_mut().as_mut() {
            let s = *SNAPSHOT.lock().unwrap();
            let x = s.x + (s.width as i32 - width as i32) / 2;
            let y = s.y + s.height as i32 - height as i32;
            let (cx, cy) = state.coordinates.cocoa_origin(x, y, height);
            let size = NSSize::new(width as f64 / s.scale, height as f64 / s.scale);
            unsafe {
                let _: () = msg_send![&state.window, setFrame: NSRect::new(NSPoint::new(cx, cy), size), display: true];
                let _: () = msg_send![&state.content_view, setFrameSize: size];
                let _: () = msg_send![&state.metal_layer, setFrame: NSRect::new(NSPoint::new(0., 0.), size)];
            }
            *SNAPSHOT.lock().unwrap() = Snapshot { x, y, width, height, ..s };
            state.pointer_dirty = true;
            state.cards_dirty = true;
        }
    });
}

pub fn close(_window: OverlayWindow) {
    CLOSING.store(true, Ordering::Release);
}

pub fn close_after(window: OverlayWindow, seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        close(window);
    });
}

pub fn wake_desktop(_window: OverlayWindow) {
    // Worker messages are checked at the next adaptive pointer deadline.
}

pub fn set_panel_retry(_window: OverlayWindow, enabled: bool) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.retry = enabled;
        }
    });
}

pub fn register_settings_process(pid: u32) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.settings_pid = Some(pid);
        }
    });
}

pub fn configure_settings_popup(_pid: u32) -> bool {
    configure_accessory_application();
    true
}

fn running_application(pid: u32) -> Option<Retained<AnyObject>> {
    let pid = i32::try_from(pid).ok()?;
    unsafe { msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid] }
}

pub fn focus_settings_window(pid: u32) -> bool {
    register_settings_process(pid);
    running_application(pid)
        .is_some_and(|app| unsafe { msg_send![&app, activateWithOptions: 2usize] })
}

pub fn close_settings_window(pid: u32) -> bool {
    let Some(app) = running_application(pid) else {
        return true;
    };
    let result = unsafe { msg_send![&app, terminate] };
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.settings_pid = None;
            state.outside_click = None;
        }
    });
    result
}

pub fn settings_placement(_window: OverlayWindow) -> Option<SettingsPlacement> {
    DESKTOP.with(|state| {
        let state = state.borrow();
        let state = state.as_ref()?;
        let screen: Retained<AnyObject> = unsafe { msg_send![&state.window, screen] };
        let work: NSRect = unsafe { msg_send![&screen, visibleFrame] };
        let s = *SNAPSHOT.lock().unwrap();
        let regions = REGIONS.lock().unwrap();
        let (mut min_x, mut max_x, mut max_y) = (1f32, 0f32, 0f32);
        for [x, y, w, h] in regions.iter().copied() {
            min_x = min_x.min(x);
            max_x = max_x.max(x + w);
            max_y = max_y.max(y + h);
        }
        if regions.is_empty() {
            (min_x, max_x, max_y) = (0., 1., 1.);
        }
        let left = (s.x as f64 + min_x as f64 * s.width as f64) / s.scale;
        let right = (s.x as f64 + max_x as f64 * s.width as f64) / s.scale;
        let top = state.coordinates.top - work.origin.y - work.size.height;
        let cat_bottom = (s.y as f64 + max_y as f64 * s.height as f64) / s.scale;
        let panel_width = SETTINGS_SIZE.0 as f64;
        let panel_height = SETTINGS_SIZE.1 as f64;
        let x = if right + 10. + panel_width <= work.origin.x + work.size.width {
            right + 10.
        } else {
            left - 10. - panel_width
        };
        let x = x.clamp(
            work.origin.x,
            (work.origin.x + work.size.width - panel_width).max(work.origin.x),
        );
        let y = (cat_bottom - panel_height)
            .clamp(top, (top + work.size.height - panel_height).max(top));
        Some(SettingsPlacement {
            display: display_id(&screen),
            x: x as f32,
            y: y as f32,
        })
    })
}

fn display_id(screen: &AnyObject) -> u64 {
    unsafe {
        let description: Retained<AnyObject> = msg_send![screen, deviceDescription];
        let value: Option<Retained<AnyObject>> =
            msg_send![&description, objectForKey: &*NSString::from_str("NSScreenNumber")];
        value.map_or(0, |value| msg_send![&value, unsignedLongLongValue])
    }
}

pub fn tray_add(
    window: OverlayWindow,
    labels: TrayLabels,
    visible: bool,
    locked: bool,
    handler: Box<dyn Fn(TrayCommand) + Send + Sync>,
) {
    tray_remove(window);
    let target: Retained<TrayTarget> =
        unsafe { msg_send![TrayTarget::alloc(MainThreadMarker::new().unwrap()), init] };
    unsafe {
        let status_bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
        let item: Retained<AnyObject> = msg_send![&status_bar, statusItemWithLength: -1.0f64];
        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&menu, setAutoenablesItems: false];
        let selectors = [
            sel!(togglePet:),
            sel!(toggleLock:),
            sel!(openSettings:),
            sel!(quitPet:),
        ];
        for (label, selector) in [
            &labels.toggle_visible,
            &labels.toggle_click_through,
            &labels.open_settings,
            &labels.quit,
        ]
        .into_iter()
        .zip(selectors)
        {
            let allocated: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
            let entry: Retained<AnyObject> = msg_send![allocated,
                initWithTitle: &*NSString::from_str(label),
                action: selector,
                keyEquivalent: &*NSString::from_str("")];
            let _: () = msg_send![&entry, setTarget: &*target];
            let _: () = msg_send![&entry, setEnabled: true];
            let _: () = msg_send![&menu, addItem: &*entry];
        }
        let _: () = msg_send![&item, setMenu: &*menu];
        let button: Retained<AnyObject> = msg_send![&item, button];
        let _: () = msg_send![&button, setToolTip: &*NSString::from_str(&labels.tip)];
        if let Some(image) = image(
            super::tray_icon::TRAY_ICON_BGRA.to_vec(),
            32,
            32,
            NSSize::new(18., 18.),
        ) {
            let _: () = msg_send![&image, setTemplate: false];
            let _: () = msg_send![&button, setImage: &*image];
        } else {
            let _: () = msg_send![&button, setTitle: &*NSString::from_str("7paws")];
        }
        DESKTOP.with(|state| {
            if let Some(state) = state.borrow_mut().as_mut() {
                state.tray = Some(Tray {
                    item,
                    menu,
                    _target: target,
                    handler: handler.into(),
                });
            }
        });
    }
    tray_set_state(visible, locked);
}

pub fn tray_set_state(visible: bool, locked: bool) {
    DESKTOP.with(|state| {
        if let Some(tray) = state.borrow().as_ref().and_then(|s| s.tray.as_ref()) {
            unsafe {
                for (index, checked) in [visible, locked].into_iter().enumerate() {
                    let item: Retained<AnyObject> =
                        msg_send![&tray.menu, itemAtIndex: index as isize];
                    let _: () = msg_send![&item, setState: if checked { 1isize } else { 0isize }];
                }
            }
        }
    });
}

pub fn tray_set_labels(_window: OverlayWindow, labels: TrayLabels) {
    DESKTOP.with(|state| {
        if let Some(tray) = state.borrow().as_ref().and_then(|s| s.tray.as_ref()) {
            unsafe {
                for (index, label) in [
                    labels.toggle_visible,
                    labels.toggle_click_through,
                    labels.open_settings,
                    labels.quit,
                ]
                .iter()
                .enumerate()
                {
                    let item: Retained<AnyObject> =
                        msg_send![&tray.menu, itemAtIndex: index as isize];
                    let _: () = msg_send![&item, setTitle: &*NSString::from_str(label)];
                }
            }
        }
    });
}

pub fn tray_remove(_window: OverlayWindow) {
    DESKTOP.with(|state| {
        if let Some(tray) = state.borrow_mut().as_mut().and_then(|s| s.tray.take()) {
            unsafe {
                let status_bar: Retained<AnyObject> =
                    msg_send![class!(NSStatusBar), systemStatusBar];
                let _: () = msg_send![&status_bar, removeStatusItem: &*tray.item];
            }
        }
    });
}

unsafe extern "C" fn release_pixels(info: *mut c_void, _data: *const c_void, _length: usize) {
    unsafe {
        drop(Box::from_raw(info.cast::<Vec<u8>>()));
    }
}

fn image(pixels: Vec<u8>, width: u32, height: u32, size: NSSize) -> Option<Retained<AnyObject>> {
    unsafe {
        let buffer = Box::new(pixels);
        let bytes = buffer.as_ptr();
        let length = buffer.len();
        let info = Box::into_raw(buffer);
        let provider =
            CGDataProviderCreateWithData(info.cast(), bytes.cast(), length, Some(release_pixels));
        if provider.is_null() {
            drop(Box::from_raw(info));
            return None;
        }
        let space = CGColorSpaceCreateDeviceRGB();
        let cgimage = CGImageCreate(
            width as usize,
            height as usize,
            8,
            32,
            width as usize * 4,
            space,
            0x2002,
            provider,
            std::ptr::null(),
            false,
            0,
        );
        CGColorSpaceRelease(space);
        CGDataProviderRelease(provider);
        if cgimage.is_null() {
            return None;
        }
        let allocated: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Option<Retained<AnyObject>> =
            msg_send![allocated, initWithCGImage: cgimage, size: size];
        CGImageRelease(cgimage);
        image
    }
}

fn card(text: &str) -> Card {
    let window = panel(NSRect::new(NSPoint::new(0., 0.), NSSize::new(248., 240.)));
    unsafe {
        let background: Retained<AnyObject> = msg_send![class!(NSColor), colorWithCalibratedRed: 0.12f64, green: 0.13f64, blue: 0.16f64, alpha: 0.96f64];
        let _: () = msg_send![&window, setHasShadow: true];
        let allocated: Allocated<AnyObject> = msg_send![class!(NSBox), alloc];
        let body: Retained<AnyObject> = msg_send![allocated, initWithFrame: NSRect::new(NSPoint::new(0., 0.), NSSize::new(248., 240.))];
        let _: () = msg_send![&body, setBoxType: 4usize];
        let _: () = msg_send![&body, setTitlePosition: 0usize];
        let _: () = msg_send![&body, setBorderType: 0usize];
        let _: () = msg_send![&body, setCornerRadius: 10.0f64];
        let _: () = msg_send![&body, setFillColor: &*background];
        let _: () = msg_send![&body, setContentViewMargins: NSSize::new(0., 0.)];
        let label: Retained<AnyObject> =
            msg_send![class!(NSTextField), wrappingLabelWithString: &*NSString::from_str(text)];
        let white: Retained<AnyObject> = msg_send![class!(NSColor), whiteColor];
        let font: Retained<AnyObject> = msg_send![class!(NSFont), systemFontOfSize: 12.0f64];
        let _: () = msg_send![&label, setTextColor: &*white];
        let _: () = msg_send![&label, setFont: &*font];
        let _: () = msg_send![&label, setPreferredMaxLayoutWidth: 224.0f64];
        let view: Retained<AnyObject> = msg_send![&window, contentView];
        let _: () = msg_send![&view, addSubview: &*body];
        let content: Retained<AnyObject> = msg_send![&body, contentView];
        let _: () = msg_send![&content, addSubview: &*label];
        let card = Card {
            window,
            body,
            label,
            height: Cell::new(240.),
            deadline: None,
            position: Cell::new(None),
        };
        layout_card(&card);
        card
    }
}

fn layout_card(card: &Card) {
    unsafe {
        let fit: NSSize = msg_send![&card.label, fittingSize];
        let height = (fit.height + 24.).clamp(48., 240.);
        card.height.set(height);
        let _: () = msg_send![&card.body, setFrame: NSRect::new(NSPoint::new(0., 240. - height), NSSize::new(248., height))];
        let _: () = msg_send![&card.label, setFrame: NSRect::new(NSPoint::new(12., 12.), NSSize::new(224., height - 24.))];
    }
}

fn position_card(state: &Desktop, card: &Card) -> bool {
    let pet: NSRect = unsafe { msg_send![&state.window, frame] };
    let screen: Option<Retained<AnyObject>> = unsafe { msg_send![&state.window, screen] };
    let Some(screen) = screen else {
        return false;
    };
    let work: NSRect = unsafe { msg_send![&screen, visibleFrame] };
    let height = card.height.get();
    let reminder_below = card.deadline.is_some() && state.permission.is_some();
    let y = if !reminder_below
        && pet.origin.y + pet.size.height + height + 8. <= work.origin.y + work.size.height
    {
        pet.origin.y + pet.size.height + 8.
    } else {
        (pet.origin.y - height - 8.).max(work.origin.y)
    };
    let x = (pet.origin.x + (pet.size.width - 248.) / 2.).clamp(
        work.origin.x,
        (work.origin.x + work.size.width - 248.).max(work.origin.x),
    );
    let position = (x, y + height - 240.);
    let moved = card.position.get() != Some(position);
    unsafe {
        if moved {
            let _: () =
                msg_send![&card.window, setFrameOrigin: NSPoint::new(position.0, position.1)];
            card.position.set(Some(position));
        }
        let shown: bool = msg_send![&card.window, isVisible];
        if !shown {
            let _: () = msg_send![&card.window, orderFrontRegardless];
        }
        moved || !shown
    }
}

pub fn show_reminder_bubble(window: OverlayWindow, text: &str) -> Result<(), String> {
    if !is_visible(window) {
        return Ok(());
    }
    close_reminder_bubble();
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            let mut bubble = card(text);
            bubble.deadline = Some(Instant::now() + Duration::from_secs(10));
            unsafe {
                let _: () = msg_send![&bubble.window, setIgnoresMouseEvents: true];
            }
            position_card(state, &bubble);
            state.reminder = Some(bubble);
            state.cards_dirty = true;
        }
    });
    Ok(())
}

pub fn close_reminder_bubble() {
    DESKTOP.with(|state| {
        if let Some(card) = state.borrow_mut().as_mut().and_then(|s| s.reminder.take()) {
            unsafe {
                let _: () = msg_send![&card.window, close];
            }
        }
    });
}

pub fn set_input_permission_hint(_window: OverlayWindow, text: Option<&str>) {
    DESKTOP.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            if let Some(text) = text {
                let hint = state.permission.get_or_insert_with(|| card(text));
                unsafe {
                    let _: () = msg_send![&hint.label, setStringValue: &*NSString::from_str(text)];
                }
                layout_card(hint);
                state.cards_dirty = true;
            } else if let Some(hint) = state.permission.take() {
                unsafe {
                    let _: () = msg_send![&hint.window, close];
                }
                state.cards_dirty = true;
            }
        }
    });
}

fn pointer_target(u: f32, v: f32) -> Option<i8> {
    if let Some(head) = HEAD.lock().unwrap().as_ref()
        && let Some(side) = head.side_at((u, v))
    {
        return Some(side);
    }
    REGIONS
        .lock()
        .unwrap()
        .iter()
        .skip(1)
        .any(|[x, y, w, h]| u >= *x && v >= *y && u <= x + w && v <= y + h)
        .then_some(0)
}

fn update_pointer(state: &mut Desktop) -> (Duration, bool) {
    let cursor: NSPoint = unsafe { msg_send![class!(NSEvent), mouseLocation] };
    let (cx, cy) = state.coordinates.point(cursor.x, cursor.y);
    let s = *SNAPSHOT.lock().unwrap();
    let u = ((cx - s.x as f64) / s.width as f64) as f32;
    let v = ((cy - s.y as f64) / s.height as f64) as f32;
    let unlocked = !state.locked || {
        let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
        flags & (1 << 19) != 0
    };
    let target = (s.visible && unlocked)
        .then(|| pointer_target(u, v))
        .flatten();
    let mut changed = false;
    let buttons: [bool; 3] =
        std::array::from_fn(|index| unsafe { CGEventSourceButtonState(0, index as u32) });
    for (index, pressed) in buttons.into_iter().enumerate() {
        if pressed != state.buttons[index] {
            button(state, index, pressed, (cx, cy), target);
            changed = true;
        }
    }
    if let Some(gesture) = state.gesture
        && gesture.side == 0
        && state.buttons[0]
    {
        changed |= move_window(
            state,
            gesture.origin.0 + (cx - gesture.cursor.0).round() as i32,
            gesture.origin.1 + (cy - gesture.cursor.1).round() as i32,
        );
    }
    let ignores = !(state.gesture.is_some() || target.is_some());
    if state.ignores_mouse != ignores {
        unsafe {
            let _: () = msg_send![&state.window, setIgnoresMouseEvents: ignores];
        }
        state.ignores_mouse = ignores;
        changed = true;
    }
    state.pointer_dirty = false;
    let near = (-0.15..=1.15).contains(&u) && (-0.15..=1.15).contains(&v);
    (
        pointer_interval(s.visible, near, state.gesture.is_some()),
        changed,
    )
}

fn close_settings_after_outside_click(state: &mut Desktop, now: Instant) {
    if let Some(at) = state.outside_click
        && now.duration_since(at) >= OUTSIDE_CLICK_DELAY
    {
        state.outside_click = None;
        if state.settings_pid.is_some_and(|pid| {
            running_application(pid).is_none_or(|app| unsafe { !msg_send![&app, isActive] })
        }) {
            emit(OverlayEvent::CloseSettings);
        }
    }
}

fn button(
    state: &mut Desktop,
    index: usize,
    pressed: bool,
    cursor: (f64, f64),
    target: Option<i8>,
) {
    state.buttons[index] = pressed;
    if pressed {
        if target.is_some() {
            emit(OverlayEvent::CloseSettings);
        } else if state.settings_pid.is_some() {
            state.outside_click = Some(Instant::now());
        }
    }
    if index == 0 {
        if pressed {
            if let Some(side) = target {
                let s = *SNAPSHOT.lock().unwrap();
                state.gesture = Some(Gesture {
                    cursor,
                    origin: (s.x, s.y),
                    side,
                });
                if side != 0 {
                    emit(OverlayEvent::Pet {
                        side,
                        at: Instant::now(),
                    });
                }
            }
        } else if let Some(gesture) = state.gesture.take() {
            if gesture.side == 0 {
                let s = *SNAPSHOT.lock().unwrap();
                emit(OverlayEvent::DragEnd { x: s.x, y: s.y });
            } else {
                emit(OverlayEvent::Pet {
                    side: 0,
                    at: Instant::now(),
                });
            }
        }
    } else if index == 1 && !pressed && target.is_some() {
        emit(OverlayEvent::OpenSettings);
    }
}

fn handle_event(state: &mut Desktop, event: &AnyObject) {
    unsafe {
        let kind: usize = msg_send![event, type];
        let window: Option<Retained<AnyObject>> = msg_send![event, window];
        let Some(window) = window else {
            return;
        };
        if state
            .permission
            .as_ref()
            .is_some_and(|hint| std::ptr::eq(&*hint.window, &*window))
            && kind == 1
        {
            emit(OverlayEvent::OpenSettings);
            return;
        }
        if !std::ptr::eq(&*window, &*state.window) {
            return;
        }
        if let Some((index, pressed)) = match kind {
            1 => Some((0, true)),
            2 => Some((0, false)),
            3 => Some((1, true)),
            4 => Some((1, false)),
            _ => None,
        } {
            if state.buttons[index] == pressed {
                return;
            }
            let position: NSPoint = msg_send![event, locationInWindow];
            let s = *SNAPSHOT.lock().unwrap();
            let cursor = (
                s.x as f64 + position.x * s.scale,
                s.y as f64 + s.height as f64 - position.y * s.scale,
            );
            let flags: usize = msg_send![event, modifierFlags];
            let unlocked = !state.locked || flags & (1 << 19) != 0;
            let target = pointer_target(
                (position.x * s.scale / s.width as f64) as f32,
                (1. - position.y * s.scale / s.height as f64) as f32,
            )
            .filter(|_| unlocked);
            button(state, index, pressed, cursor, target);
            state.pointer_dirty = true;
        }
    }
}

pub fn run_desktop_loop(
    _window: OverlayWindow,
    mut step: impl FnMut(LoopTick),
) -> Result<(), String> {
    MainThreadMarker::new().ok_or("the AppKit event loop requires the main thread")?;
    let app = application();
    let mode = NSString::from_str("kCFRunLoopDefaultMode");
    let mut schedule = Schedule::new(Instant::now());
    while !CLOSING.load(Ordering::Acquire) {
        let due = autoreleasepool(|_| {
            let activity = DESKTOP.with(|desktop| {
                desktop
                    .borrow()
                    .as_ref()
                    .map(Desktop::activity)
                    .unwrap_or_default()
            });
            let wait = schedule.wait(Instant::now(), activity).as_secs_f64();
            let date: Retained<AnyObject> =
                unsafe { msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: wait] };
            let event: Option<Retained<AnyObject>> = unsafe {
                msg_send![&app,
                nextEventMatchingMask: usize::MAX, untilDate: &*date,
                inMode: &*mode, dequeue: true]
            };
            let mut windows_changed = event.is_some();
            if let Some(event) = event {
                DESKTOP.with(|desktop| {
                    if let Some(state) = desktop.borrow_mut().as_mut() {
                        handle_event(state, &event);
                    }
                });
                unsafe {
                    let _: () = msg_send![&app, sendEvent: &*event];
                }
            }
            let now = Instant::now();
            let activity = DESKTOP.with(|desktop| {
                desktop
                    .borrow()
                    .as_ref()
                    .map(Desktop::activity)
                    .unwrap_or_default()
            });
            let due = schedule.take_due(now, activity);
            DESKTOP.with(|desktop| {
                if let Some(state) = desktop.borrow_mut().as_mut() {
                    if due.pointer {
                        let (interval, changed) = update_pointer(state);
                        schedule.pointer_after(now, interval);
                        windows_changed |= changed;
                    }
                    close_settings_after_outside_click(state, now);
                    if activity.cards && (due.cards || state.cards_dirty) {
                        windows_changed |= state.cards_dirty;
                        if let Some(hint) = &state.permission {
                            windows_changed |= position_card(state, hint);
                        }
                        if let Some(reminder) = &state.reminder {
                            windows_changed |= position_card(state, reminder);
                        }
                        state.cards_dirty = false;
                    }
                    if due.topmost {
                        unsafe {
                            let minimized: bool = msg_send![&state.window, isMiniaturized];
                            if minimized {
                                let _: () =
                                    msg_send![&state.window, deminiaturize: None::<&AnyObject>];
                                windows_changed = true;
                            }
                            let level: isize = msg_send![&state.window, level];
                            if level != 3 {
                                let _: () = msg_send![&state.window, setLevel: 3isize];
                                windows_changed = true;
                            }
                        }
                    }
                    if state
                        .reminder
                        .as_ref()
                        .is_some_and(|r| r.deadline.is_some_and(|at| now >= at))
                        && let Some(card) = state.reminder.take()
                    {
                        unsafe {
                            let _: () = msg_send![&card.window, close];
                        }
                        windows_changed = true;
                    }
                }
            });
            if windows_changed {
                unsafe {
                    let _: () = msg_send![&app, updateWindows];
                }
            }
            due
        });
        step(LoopTick::Message);
        if due.settings {
            step(LoopTick::Settings);
        }
        if due.position {
            step(LoopTick::Position);
        }
        if due.retry {
            step(LoopTick::PanelRetry);
        }
    }
    Ok(())
}

/// Releases AppKit objects after the render worker has dropped its Metal surface.
pub fn finish_desktop() {
    assert!(MainThreadMarker::new().is_some());
    DESKTOP.with(|desktop| {
        if let Some(mut state) = desktop.borrow_mut().take() {
            unsafe {
                if let Some(tray) = state.tray.take() {
                    let bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
                    let _: () = msg_send![&bar, removeStatusItem: &*tray.item];
                }
                if let Some(card) = state.reminder.take() {
                    let _: () = msg_send![&card.window, close];
                }
                if let Some(card) = state.permission.take() {
                    let _: () = msg_send![&card.window, close];
                }
                let _: () = msg_send![&state.window, close];
            }
        }
    });
}

pub fn show_alert(title: &str, detail: &str) {
    if MainThreadMarker::new().is_none() {
        eprintln!("[7paws] {detail}");
        return;
    }
    unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&alert, setMessageText: &*NSString::from_str(title)];
        let _: () = msg_send![&alert, setInformativeText: &*NSString::from_str(detail)];
        let _: isize = msg_send![&alert, runModal];
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMetrics {
    pub working_set_bytes: u64,
    pub physical_footprint_bytes: Option<u64>,
    pub cpu_time_100ns: u64,
}

impl ProcessMetrics {
    pub fn sample() -> Self {
        unsafe {
            let mut usage: libc::rusage = std::mem::zeroed();
            if libc::getrusage(libc::RUSAGE_SELF, &mut usage) != 0 {
                return Self::default();
            }
            let mut info: libc::mach_task_basic_info = std::mem::zeroed();
            let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
            let resident = if libc::task_info(
                mach_task_self_,
                libc::MACH_TASK_BASIC_INFO,
                std::ptr::from_mut(&mut info).cast(),
                &mut count,
            ) == 0
            {
                info.resident_size
            } else {
                0
            };
            let mut footprint: libc::rusage_info_v2 = std::mem::zeroed();
            let physical_footprint_bytes = (libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V2,
                std::ptr::from_mut(&mut footprint).cast(),
            ) == 0)
                .then_some(footprint.ri_phys_footprint);
            let micros = |t: libc::timeval| t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64;
            Self {
                working_set_bytes: resident,
                physical_footprint_bytes,
                cpu_time_100ns: (micros(usage.ru_utime) + micros(usage.ru_stime)) * 10,
            }
        }
    }
}
