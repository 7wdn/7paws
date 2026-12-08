//! Windows Raw Input with a cursor-position fallback for elevated foreground windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_PAUSE, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_SHIFT,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICE_FLAGS, RAWINPUTHEADER, RAWKEYBOARD, RAWMOUSE, RID_INPUT, RIDEV_INPUTSINK,
    RIDEV_REMOVE, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, HWND_MESSAGE, MSG, PostQuitMessage, RI_KEY_BREAK,
    RI_KEY_E0, RI_KEY_E1, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
    RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_UP, RI_MOUSE_WHEEL, RegisterClassW, SetWindowLongPtrW, UnregisterClassW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_INPUT, WM_NCCREATE, WM_NCDESTROY,
    WNDCLASSW,
};
use windows::core::{PCWSTR, w};

use crate::keymap;
use crate::{InputEvent, InputSample, MouseButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raw {
    Key {
        vk: u32,
        scan: u32,
        extended: bool,
        down: bool,
    },
    Mouse {
        x: i32,
        y: i32,
    },
    MouseButton(MouseButton, bool),
    MouseWheel(i16),
}

type RawBatch = [Option<Raw>; 8];
type Readiness = Result<usize, String>;

const INPUT_CLASS: PCWSTR = w!("SevenPawsInput");
static STARTED: OnceLock<()> = OnceLock::new();

pub fn start(privacy: Arc<AtomicBool>) -> Result<Receiver<InputSample>, String> {
    STARTED
        .set(())
        .map_err(|_| "input already started".to_string())?;
    let (raw_tx, raw_rx) = mpsc::sync_channel::<Raw>(1024);
    let (event_tx, event_rx) = mpsc::channel();
    let consumer = std::thread::Builder::new()
        .name("7paws-input-filter".into())
        .spawn(move || run_consumer(raw_rx, event_tx, privacy))
        .map_err(|error| format!("failed to start input consumer: {error}"))?;
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let input = match std::thread::Builder::new()
        .name("7paws-input".into())
        .spawn(move || run_input_loop(raw_tx, ready_tx))
    {
        Ok(thread) => thread,
        Err(error) => {
            let _ = consumer.join();
            return Err(format!("failed to start input thread: {error}"));
        }
    };
    let initialized = ready_rx
        .recv()
        .map_err(|_| "input thread exited before readiness".to_string())
        .and_then(|result| result);
    match initialized {
        Ok(_) => Ok(event_rx),
        Err(error) => {
            let _ = input.join();
            let _ = consumer.join();
            Err(error)
        }
    }
}

struct InputWindow {
    hwnd: HWND,
    instance: HINSTANCE,
    sender: Box<SyncSender<Raw>>,
    registration_attempted: bool,
}

impl InputWindow {
    fn create(sender: SyncSender<Raw>) -> Result<Self, String> {
        let instance = HINSTANCE(
            unsafe { GetModuleHandleW(None) }
                .map_err(|error| format!("GetModuleHandleW failed: {error}"))?
                .0,
        );
        let class = WNDCLASSW {
            lpfnWndProc: Some(input_proc),
            hInstance: instance,
            lpszClassName: INPUT_CLASS,
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(format!(
                "RegisterClassW failed: {}",
                windows::core::Error::from_thread()
            ));
        }
        let mut window = Self {
            hwnd: HWND::default(),
            instance,
            sender: Box::new(sender),
            registration_attempted: false,
        };
        // The boxed sender outlives every callback, including window destruction.
        let sender_ptr = (&*window.sender as *const SyncSender<Raw>).cast();
        window.hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                INPUT_CLASS,
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                Some(sender_ptr),
            )
        }
        .map_err(|error| format!("CreateWindowExW failed: {error}"))?;
        Ok(window)
    }

    fn register_devices(&mut self) -> Result<(), String> {
        self.registration_attempted = true;
        unsafe {
            RegisterRawInputDevices(
                &input_devices(RIDEV_INPUTSINK, self.hwnd),
                size_of::<RAWINPUTDEVICE>() as u32,
            )
        }
        .map_err(|error| format!("RegisterRawInputDevices failed: {error}"))
    }

    fn new(sender: SyncSender<Raw>) -> Result<Self, String> {
        let mut window = Self::create(sender)?;
        window.register_devices()?;
        Ok(window)
    }
}

impl Drop for InputWindow {
    fn drop(&mut self) {
        unsafe {
            if self.registration_attempted {
                let _ = RegisterRawInputDevices(
                    &input_devices(RIDEV_REMOVE, HWND::default()),
                    size_of::<RAWINPUTDEVICE>() as u32,
                );
            }
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            let _ = UnregisterClassW(INPUT_CLASS, Some(self.instance));
        }
    }
}

fn input_devices(flags: RAWINPUTDEVICE_FLAGS, target: HWND) -> [RAWINPUTDEVICE; 2] {
    [2, 6].map(|usage| RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: target,
    })
}

fn run_input_loop(sender: SyncSender<Raw>, ready: SyncSender<Readiness>) -> Result<(), String> {
    let window = match InputWindow::new(sender) {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    ready
        .send(Ok(window.hwnd.0 as usize))
        .map_err(|_| "input readiness receiver disconnected".to_string())?;
    let mut message = MSG::default();
    loop {
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            -1 => {
                return Err(format!(
                    "GetMessageW failed: {}",
                    windows::core::Error::from_thread()
                ));
            }
            0 => return Ok(()),
            _ => {
                unsafe { DispatchMessageW(&message) };
            }
        }
    }
}

unsafe extern "system" fn input_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCREATE => {
            // WM_NCCREATE supplies CREATESTRUCTW; its sender belongs to InputWindow.
            let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize) };
            return LRESULT(1);
        }
        WM_INPUT => {
            let samples = read_packet(lparam);
            let sender = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
            if sender != 0 {
                // Userdata is cleared before the owning boxed sender can be dropped.
                let sender = unsafe { &*(sender as *const SyncSender<Raw>) };
                for raw in samples.into_iter().flatten() {
                    if let Err(TrySendError::Disconnected(_)) = sender.try_send(raw) {
                        unsafe { PostQuitMessage(0) };
                        break;
                    }
                }
            }
        }
        WM_CLOSE => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        WM_NCDESTROY => {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        }
        _ => {}
    }
    // WM_INPUT must reach DefWindowProcW even when its packet is invalid.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn read_packet(lparam: LPARAM) -> RawBatch {
    let mut packet = RAWINPUT::default();
    let mut capacity = size_of::<RAWINPUT>() as u32;
    let copied = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some((&mut packet as *mut RAWINPUT).cast()),
            &mut capacity,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    decode_packet(&packet, copied, cursor_position)
}

fn cursor_position() -> Option<POINT> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.ok().map(|()| point)
}

fn decode_packet(
    packet: &RAWINPUT,
    copied: u32,
    cursor: impl FnMut() -> Option<POINT>,
) -> RawBatch {
    let mut samples = [None; 8];
    let payload = std::mem::offset_of!(RAWINPUT, data) as u32;
    if copied < size_of::<RAWINPUTHEADER>() as u32
        || copied > size_of::<RAWINPUT>() as u32
        || packet.header.dwSize != copied
    {
        return samples;
    }
    match packet.header.dwType {
        kind if kind == RIM_TYPEKEYBOARD.0
            && copied >= payload + size_of::<RAWKEYBOARD>() as u32 =>
        {
            // The packet type and byte count validate this union member.
            let keyboard = unsafe { packet.data.keyboard };
            samples[0] = raw_keyboard(&keyboard);
            if keyboard.Flags & RI_KEY_E1 as u16 != 0
                && let Some(Raw::Key {
                    vk,
                    scan,
                    extended,
                    down: true,
                }) = samples[0]
            {
                // E1 Pause has no physical break; release its repeat slot after the make.
                samples[1] = Some(Raw::Key {
                    vk,
                    scan,
                    extended,
                    down: false,
                });
            }
        }
        kind if kind == RIM_TYPEMOUSE.0 && copied >= payload + size_of::<RAWMOUSE>() as u32 => {
            // The packet type and byte count validate this union member.
            samples = raw_mouse(unsafe { &packet.data.mouse }, cursor);
        }
        _ => {}
    }
    samples
}

fn raw_keyboard(keyboard: &RAWKEYBOARD) -> Option<Raw> {
    let extended = keyboard.Flags & RI_KEY_E0 as u16 != 0;
    let e1 = keyboard.Flags & RI_KEY_E1 as u16 != 0;
    if keyboard.VKey == 0
        || keyboard.VKey >= 255
        || keyboard.MakeCode == 0xFF
        || (extended && matches!(keyboard.MakeCode, 0x2A | 0x36))
        || (e1 && (extended || keyboard.VKey != VK_PAUSE.0))
    {
        return None;
    }
    let scan = if e1 {
        0x45
    } else {
        u32::from(keyboard.MakeCode)
    };
    let vk = match keyboard.VKey {
        vk if vk == VK_SHIFT.0 => {
            if scan == 0x36 {
                VK_RSHIFT.0
            } else {
                VK_LSHIFT.0
            }
        }
        vk if vk == VK_CONTROL.0 => {
            if extended {
                VK_RCONTROL.0
            } else {
                VK_LCONTROL.0
            }
        }
        vk if vk == VK_MENU.0 => {
            if extended {
                VK_RMENU.0
            } else {
                VK_LMENU.0
            }
        }
        vk => vk,
    };
    Some(Raw::Key {
        vk: u32::from(vk),
        scan,
        extended,
        down: keyboard.Flags & RI_KEY_BREAK as u16 == 0,
    })
}

fn raw_mouse(mouse: &RAWMOUSE, mut cursor: impl FnMut() -> Option<POINT>) -> RawBatch {
    let mut samples = [None; 8];
    if (mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 || mouse.lLastX != 0 || mouse.lLastY != 0)
        && let Some(point) = cursor()
    {
        samples[0] = Some(Raw::Mouse {
            x: point.x,
            y: point.y,
        });
    }
    // RAWMOUSE's button flags and data share the documented anonymous union.
    let buttons = unsafe { mouse.Anonymous.Anonymous };
    for (slot, (flag, button, down)) in samples[1..7].iter_mut().zip([
        (RI_MOUSE_LEFT_BUTTON_DOWN, MouseButton::Left, true),
        (RI_MOUSE_LEFT_BUTTON_UP, MouseButton::Left, false),
        (RI_MOUSE_RIGHT_BUTTON_DOWN, MouseButton::Right, true),
        (RI_MOUSE_RIGHT_BUTTON_UP, MouseButton::Right, false),
        (RI_MOUSE_MIDDLE_BUTTON_DOWN, MouseButton::Middle, true),
        (RI_MOUSE_MIDDLE_BUTTON_UP, MouseButton::Middle, false),
    ]) {
        if u32::from(buttons.usButtonFlags) & flag != 0 {
            *slot = Some(Raw::MouseButton(button, down));
        }
    }
    if u32::from(buttons.usButtonFlags) & RI_MOUSE_WHEEL != 0 {
        samples[7] = Some(Raw::MouseWheel(buttons.usButtonData as i16));
    }
    samples
}

struct Filter {
    pressed_at: [Option<Instant>; 1024],
    last_mouse_emit: Option<Instant>,
    last_mouse_xy: Option<(i32, i32)>,
    last_wheel_emit: Option<Instant>,
}

const REPEAT_WINDOW: Duration = Duration::from_secs(2);
const MOUSE_INTERVAL: Duration = Duration::from_millis(33);
const CURSOR_IDLE_INTERVAL: Duration = Duration::from_millis(120);
const CURSOR_ACTIVE_WINDOW: Duration = Duration::from_millis(250);
const WHEEL_INTERVAL: Duration = Duration::from_millis(24);

impl Filter {
    fn new() -> Self {
        Self {
            pressed_at: [None; 1024],
            last_mouse_emit: None,
            last_mouse_xy: None,
            last_wheel_emit: None,
        }
    }

    fn apply(&mut self, raw: Raw, privacy: bool, now: Instant) -> Option<InputEvent> {
        match raw {
            Raw::Key { .. } => self.key(raw, privacy, now),
            Raw::Mouse { x, y } => self.mouse(x, y, now),
            Raw::MouseButton(button, down) => Some(InputEvent::MouseButton { button, down }),
            Raw::MouseWheel(delta) => self.wheel(delta, now),
        }
    }

    fn key(&mut self, raw: Raw, privacy: bool, now: Instant) -> Option<InputEvent> {
        let Raw::Key {
            vk,
            scan,
            extended,
            down,
        } = raw
        else {
            return None;
        };
        let code = keymap::code_for(vk, scan, extended);
        let slot = (vk as usize) % self.pressed_at.len();
        if down {
            let repeat =
                self.pressed_at[slot].is_some_and(|at| now.duration_since(at) < REPEAT_WINDOW);
            self.pressed_at[slot] = Some(now);
            if repeat || code == "Unidentified" {
                return None;
            }
            if privacy {
                Some(InputEvent::Tap {
                    left: keymap::is_left_hand(code),
                })
            } else {
                Some(InputEvent::Key { code, down: true })
            }
        } else {
            self.pressed_at[slot] = None;
            if privacy {
                None
            } else {
                Some(InputEvent::Key { code, down: false })
            }
        }
    }

    fn mouse(&mut self, x: i32, y: i32, now: Instant) -> Option<InputEvent> {
        if let Some((lx, ly)) = self.last_mouse_xy
            && x.abs_diff(lx) <= 1
            && y.abs_diff(ly) <= 1
        {
            return None;
        }
        if let Some(last) = self.last_mouse_emit
            && now.duration_since(last) < MOUSE_INTERVAL
        {
            return None;
        }
        self.last_mouse_emit = Some(now);
        self.last_mouse_xy = Some((x, y));
        Some(InputEvent::MouseMoved { x, y })
    }

    fn poll_cursor(&mut self, point: Option<POINT>, now: Instant) -> Option<InputEvent> {
        let point = point?;
        if self.last_mouse_xy.is_none() {
            // Establish a baseline without treating startup as mouse activity.
            self.last_mouse_xy = Some((point.x, point.y));
            return None;
        }
        // Share the Raw Input filter so the two sources cannot duplicate motion.
        self.mouse(point.x, point.y, now)
    }

    fn cursor_interval(&self, now: Instant) -> Duration {
        if self
            .last_mouse_emit
            .is_some_and(|last| now.duration_since(last) < CURSOR_ACTIVE_WINDOW)
        {
            MOUSE_INTERVAL
        } else {
            CURSOR_IDLE_INTERVAL
        }
    }

    fn wheel(&mut self, delta: i16, now: Instant) -> Option<InputEvent> {
        if delta == 0
            || self
                .last_wheel_emit
                .is_some_and(|at| now.duration_since(at) < WHEEL_INTERVAL)
        {
            return None;
        }
        self.last_wheel_emit = Some(now);
        Some(InputEvent::MouseWheel {
            direction: delta.signum() as i8,
        })
    }
}

fn run_consumer(
    raw_rx: Receiver<Raw>,
    event_tx: mpsc::Sender<InputSample>,
    privacy: Arc<AtomicBool>,
) {
    run_consumer_with_cursor(raw_rx, event_tx, privacy, cursor_position);
}

fn run_consumer_with_cursor(
    raw_rx: Receiver<Raw>,
    event_tx: mpsc::Sender<InputSample>,
    privacy: Arc<AtomicBool>,
    mut cursor: impl FnMut() -> Option<POINT>,
) {
    let mut filter = Filter::new();
    let _ = filter.poll_cursor(cursor(), Instant::now());
    let mut next_cursor_poll = Instant::now() + CURSOR_IDLE_INTERVAL;
    loop {
        let timeout = next_cursor_poll.saturating_duration_since(Instant::now());
        match raw_rx.recv_timeout(timeout) {
            Ok(raw) => {
                let now = Instant::now();
                if let Some(event) = filter.apply(raw, privacy.load(Ordering::Relaxed), now)
                    && event_tx.send(InputSample { event, at: now }).is_err()
                {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        if now >= next_cursor_poll {
            // UIPI can suppress WM_INPUT; cursor position remains independently readable.
            // This recovers motion only, never protected keys, buttons, or wheel input.
            if let Some(event) = filter.poll_cursor(cursor(), now)
                && event_tx.send(InputSample { event, at: now }).is_err()
            {
                return;
            }
            next_cursor_poll = now + filter.cursor_interval(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::{
        MOUSE_MOVE_RELATIVE, MOUSE_VIRTUAL_DESKTOP, RAWINPUT_0, RAWMOUSE_0, RAWMOUSE_0_0,
        RIM_TYPEHID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_BUTTON_5_UP,
        RI_MOUSE_HWHEEL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    fn keyboard(vk: u16, scan: u16, flags: u32, message: u32) -> RAWKEYBOARD {
        RAWKEYBOARD {
            MakeCode: scan,
            Flags: flags as u16,
            VKey: vk,
            Message: message,
            ..Default::default()
        }
    }

    fn keyboard_packet(keyboard: RAWKEYBOARD) -> RAWINPUT {
        RAWINPUT {
            header: RAWINPUTHEADER {
                dwType: RIM_TYPEKEYBOARD.0,
                dwSize: (std::mem::offset_of!(RAWINPUT, data) + size_of::<RAWKEYBOARD>()) as u32,
                ..Default::default()
            },
            data: RAWINPUT_0 { keyboard },
        }
    }

    fn mouse(flags: u32, wheel: i16, x: i32, y: i32, absolute: bool) -> RAWMOUSE {
        RAWMOUSE {
            usFlags: if absolute {
                MOUSE_MOVE_ABSOLUTE
            } else {
                MOUSE_MOVE_RELATIVE
            },
            Anonymous: RAWMOUSE_0 {
                Anonymous: RAWMOUSE_0_0 {
                    usButtonFlags: flags as u16,
                    usButtonData: wheel as u16,
                },
            },
            lLastX: x,
            lLastY: y,
            ..Default::default()
        }
    }

    fn mouse_packet(mouse: RAWMOUSE) -> RAWINPUT {
        RAWINPUT {
            header: RAWINPUTHEADER {
                dwType: RIM_TYPEMOUSE.0,
                dwSize: (std::mem::offset_of!(RAWINPUT, data) + size_of::<RAWMOUSE>()) as u32,
                ..Default::default()
            },
            data: RAWINPUT_0 { mouse },
        }
    }

    fn decoded(packet: &RAWINPUT) -> Vec<Raw> {
        decode_packet(packet, packet.header.dwSize, || None)
            .into_iter()
            .flatten()
            .collect()
    }

    fn filtered(
        filter: &mut Filter,
        packet: &RAWINPUT,
        privacy: bool,
        now: Instant,
    ) -> Vec<InputEvent> {
        decoded(packet)
            .into_iter()
            .filter_map(|raw| filter.apply(raw, privacy, now))
            .collect()
    }

    #[test]
    fn keyboard_make_break_and_syskeys_use_raw_flags() {
        for (flags, message, down) in [
            (0, WM_KEYDOWN, true),
            (RI_KEY_BREAK, WM_KEYUP, false),
            (0, WM_SYSKEYDOWN, true),
            (RI_KEY_BREAK, WM_SYSKEYUP, false),
            (0, WM_KEYUP, true),
            (RI_KEY_BREAK, WM_KEYDOWN, false),
        ] {
            assert_eq!(
                decoded(&keyboard_packet(keyboard(0x41, 0x1E, flags, message))),
                [Raw::Key {
                    vk: 0x41,
                    scan: 0x1E,
                    extended: false,
                    down
                }]
            );
        }
        assert_eq!(
            decoded(&keyboard_packet(keyboard(
                VK_MENU.0,
                0x38,
                0,
                WM_SYSKEYDOWN
            ))),
            [Raw::Key {
                vk: u32::from(VK_LMENU.0),
                scan: 0x38,
                extended: false,
                down: true
            }]
        );
        assert_eq!(
            decoded(&keyboard_packet(keyboard(
                VK_MENU.0,
                0x38,
                RI_KEY_E0 | RI_KEY_BREAK,
                WM_SYSKEYUP,
            ))),
            [Raw::Key {
                vk: u32::from(VK_RMENU.0),
                scan: 0x38,
                extended: true,
                down: false
            }]
        );
    }

    #[test]
    fn left_and_right_modifiers_keep_independent_repeat_slots() {
        let now = Instant::now();
        for (vk, scan_left, scan_right, flags_right, vk_left, vk_right, left, right) in [
            (
                VK_SHIFT.0,
                0x2A,
                0x36,
                0,
                VK_LSHIFT.0,
                VK_RSHIFT.0,
                "ShiftLeft",
                "ShiftRight",
            ),
            (
                VK_CONTROL.0,
                0x1D,
                0x1D,
                RI_KEY_E0,
                VK_LCONTROL.0,
                VK_RCONTROL.0,
                "ControlLeft",
                "ControlRight",
            ),
            (
                VK_MENU.0, 0x38, 0x38, RI_KEY_E0, VK_LMENU.0, VK_RMENU.0, "AltLeft", "AltRight",
            ),
        ] {
            let mut filter = Filter::new();
            let left_down = keyboard_packet(keyboard(vk, scan_left, 0, WM_KEYDOWN));
            let right_down = keyboard_packet(keyboard(vk, scan_right, flags_right, WM_KEYDOWN));
            assert!(
                matches!(decoded(&left_down)[0], Raw::Key { vk, .. } if vk == u32::from(vk_left))
            );
            assert!(
                matches!(decoded(&right_down)[0], Raw::Key { vk, .. } if vk == u32::from(vk_right))
            );
            assert_eq!(
                filtered(&mut filter, &left_down, false, now),
                [InputEvent::Key {
                    code: left,
                    down: true
                }]
            );
            assert_eq!(
                filtered(&mut filter, &right_down, false, now),
                [InputEvent::Key {
                    code: right,
                    down: true
                }]
            );
            let later = now + Duration::from_millis(80);
            assert!(filtered(&mut filter, &left_down, false, later).is_empty());
            assert!(filtered(&mut filter, &right_down, false, later).is_empty());
            let left_up = keyboard_packet(keyboard(vk, scan_left, RI_KEY_BREAK, WM_KEYUP));
            assert_eq!(
                filtered(&mut filter, &left_up, false, later),
                [InputEvent::Key {
                    code: left,
                    down: false
                }]
            );
            assert!(filtered(&mut filter, &right_down, false, later).is_empty());
            assert_eq!(
                filtered(&mut filter, &left_down, false, later),
                [InputEvent::Key {
                    code: left,
                    down: true
                }]
            );
        }
    }

    #[test]
    fn e1_pause_is_a_momentary_key_without_a_phantom_control() {
        let now = Instant::now();
        for scan in [0x1D, 0x45] {
            let packet = keyboard_packet(keyboard(VK_PAUSE.0, scan, RI_KEY_E1, WM_KEYDOWN));
            assert_eq!(
                decoded(&packet),
                [
                    Raw::Key {
                        vk: u32::from(VK_PAUSE.0),
                        scan: 0x45,
                        extended: false,
                        down: true
                    },
                    Raw::Key {
                        vk: u32::from(VK_PAUSE.0),
                        scan: 0x45,
                        extended: false,
                        down: false
                    },
                ]
            );
            let mut filter = Filter::new();
            let expected = [
                InputEvent::Key {
                    code: "Pause",
                    down: true,
                },
                InputEvent::Key {
                    code: "Pause",
                    down: false,
                },
            ];
            assert_eq!(filtered(&mut filter, &packet, false, now), expected);
            assert_eq!(
                filtered(&mut filter, &packet, false, now + Duration::from_millis(80)),
                expected
            );
            assert_eq!(
                filtered(&mut filter, &packet, true, now),
                [InputEvent::Tap { left: false }]
            );
        }
        assert_eq!(
            decoded(&keyboard_packet(keyboard(
                VK_PAUSE.0,
                0x45,
                RI_KEY_E1 | RI_KEY_BREAK,
                WM_KEYUP
            ))),
            [Raw::Key {
                vk: u32::from(VK_PAUSE.0),
                scan: 0x45,
                extended: false,
                down: false
            }]
        );
        assert!(
            decoded(&keyboard_packet(keyboard(
                VK_CONTROL.0,
                0x1D,
                RI_KEY_E1,
                WM_KEYDOWN
            )))
            .is_empty()
        );
        assert_eq!(
            filtered(
                &mut Filter::new(),
                &keyboard_packet(keyboard(0x90, 0x45, 0, WM_KEYDOWN)),
                false,
                now
            ),
            [InputEvent::Key {
                code: "NumLock",
                down: true
            }]
        );
    }

    #[test]
    fn fake_shift_overrun_and_invalid_keys_are_suppressed() {
        for (vk, scan, flags) in [
            (255, 0x1E, 0),
            (256, 0x1E, 0),
            (0, 0x1E, 0),
            (0x41, 0xFF, 0),
            (VK_SHIFT.0, 0x2A, RI_KEY_E0),
            (VK_SHIFT.0, 0x36, RI_KEY_E0 | RI_KEY_BREAK),
            (VK_LSHIFT.0, 0x2A, RI_KEY_E0 | RI_KEY_BREAK),
            (VK_CONTROL.0, 0x1D, RI_KEY_E1 | RI_KEY_BREAK),
            (VK_PAUSE.0, 0x45, RI_KEY_E0 | RI_KEY_E1),
            (0x41, 0x1E, RI_KEY_E1),
        ] {
            assert!(decoded(&keyboard_packet(keyboard(vk, scan, flags, WM_KEYDOWN))).is_empty());
        }
        assert_eq!(
            filtered(
                &mut Filter::new(),
                &keyboard_packet(keyboard(0x2C, 0x37, RI_KEY_E0, WM_KEYDOWN)),
                false,
                Instant::now()
            ),
            [InputEvent::Key {
                code: "PrintScreen",
                down: true
            }]
        );
    }

    #[test]
    fn extended_scancodes_preserve_existing_physical_mapping() {
        for (vk, scan, plain, extended) in [
            (0x0D, 0x1C, "Enter", "NumpadEnter"),
            (0x2E, 0x53, "NumpadDecimal", "Delete"),
            (0x24, 0x47, "Numpad7", "Home"),
            (0x26, 0x48, "Numpad8", "ArrowUp"),
            (0x21, 0x49, "Numpad9", "PageUp"),
            (0x25, 0x4B, "Numpad4", "ArrowLeft"),
            (0x27, 0x4D, "Numpad6", "ArrowRight"),
            (0x23, 0x4F, "Numpad1", "End"),
            (0x28, 0x50, "Numpad2", "ArrowDown"),
            (0x22, 0x51, "Numpad3", "PageDown"),
            (0x2D, 0x52, "Numpad0", "Insert"),
            (0x6F, 0x35, "Slash", "NumpadDivide"),
            (0x2C, 0x37, "NumpadMultiply", "PrintScreen"),
        ] {
            for (flags, code) in [(0, plain), (RI_KEY_E0, extended)] {
                assert_eq!(
                    filtered(
                        &mut Filter::new(),
                        &keyboard_packet(keyboard(vk, scan, flags, WM_KEYDOWN)),
                        false,
                        Instant::now()
                    ),
                    [InputEvent::Key { code, down: true }]
                );
            }
        }
        assert_eq!(
            filtered(
                &mut Filter::new(),
                &keyboard_packet(keyboard(0x50, 0x10, 0, WM_KEYDOWN)),
                false,
                Instant::now()
            ),
            [InputEvent::Key {
                code: "KeyQ",
                down: true
            }]
        );
    }

    #[test]
    fn truncated_mismatched_oversized_and_hid_packets_expose_nothing() {
        let packet = keyboard_packet(keyboard(0x41, 0x1E, 0, WM_KEYDOWN));
        for copied in [
            0,
            size_of::<RAWINPUTHEADER>() as u32 - 1,
            packet.header.dwSize - 1,
            size_of::<RAWINPUT>() as u32 + 1,
            u32::MAX,
        ] {
            assert_eq!(
                decode_packet(&packet, copied, || panic!("unexpected cursor query")),
                [None; 8]
            );
        }
        let mut truncated = packet;
        truncated.header.dwSize -= 1;
        assert!(decoded(&truncated).is_empty());
        let mut mouse = mouse_packet(mouse(RI_MOUSE_LEFT_BUTTON_DOWN, 0, 1, 1, false));
        mouse.header.dwSize -= 1;
        assert_eq!(
            decode_packet(&mouse, mouse.header.dwSize, || panic!(
                "unexpected cursor query"
            )),
            [None; 8]
        );
        for kind in [RIM_TYPEHID.0, 99] {
            let mut unsupported = packet;
            unsupported.header.dwType = kind;
            assert_eq!(
                decode_packet(&unsupported, unsupported.header.dwSize, || panic!(
                    "unexpected cursor query"
                )),
                [None; 8]
            );
        }
    }

    #[test]
    fn combined_mouse_packet_keeps_every_transition_and_signed_wheel() {
        let flags = RI_MOUSE_LEFT_BUTTON_DOWN
            | RI_MOUSE_LEFT_BUTTON_UP
            | RI_MOUSE_RIGHT_BUTTON_DOWN
            | RI_MOUSE_RIGHT_BUTTON_UP
            | RI_MOUSE_MIDDLE_BUTTON_DOWN
            | RI_MOUSE_MIDDLE_BUTTON_UP
            | RI_MOUSE_WHEEL;
        let packet = mouse_packet(mouse(flags, -120, 4, -7, false));
        let mut queries = 0;
        let samples = decode_packet(&packet, packet.header.dwSize, || {
            queries += 1;
            Some(POINT { x: -1920, y: -240 })
        });
        assert_eq!(queries, 1);
        assert_eq!(
            samples,
            [
                Some(Raw::Mouse { x: -1920, y: -240 }),
                Some(Raw::MouseButton(MouseButton::Left, true)),
                Some(Raw::MouseButton(MouseButton::Left, false)),
                Some(Raw::MouseButton(MouseButton::Right, true)),
                Some(Raw::MouseButton(MouseButton::Right, false)),
                Some(Raw::MouseButton(MouseButton::Middle, true)),
                Some(Raw::MouseButton(MouseButton::Middle, false)),
                Some(Raw::MouseWheel(-120)),
            ]
        );
        let mut filter = Filter::new();
        let events: Vec<_> = samples
            .into_iter()
            .flatten()
            .filter_map(|raw| filter.apply(raw, true, Instant::now()))
            .collect();
        assert_eq!(
            events,
            [
                InputEvent::MouseMoved { x: -1920, y: -240 },
                InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: true
                },
                InputEvent::MouseButton {
                    button: MouseButton::Left,
                    down: false
                },
                InputEvent::MouseButton {
                    button: MouseButton::Right,
                    down: true
                },
                InputEvent::MouseButton {
                    button: MouseButton::Right,
                    down: false
                },
                InputEvent::MouseButton {
                    button: MouseButton::Middle,
                    down: true
                },
                InputEvent::MouseButton {
                    button: MouseButton::Middle,
                    down: false
                },
                InputEvent::MouseWheel { direction: -1 },
            ]
        );
    }

    #[test]
    fn cursor_is_queried_only_for_relative_or_absolute_movement() {
        for (x, y, absolute, moves) in [
            (0, 0, false, false),
            (1, 0, false, true),
            (0, -1, false, true),
            (0, 0, true, true),
            (65535, 65535, true, true),
        ] {
            let mut mouse = mouse(RI_MOUSE_RIGHT_BUTTON_UP, 0, x, y, absolute);
            if absolute {
                mouse.usFlags.0 |= MOUSE_VIRTUAL_DESKTOP.0;
            }
            let packet = mouse_packet(mouse);
            let mut queries = 0;
            let samples = decode_packet(&packet, packet.header.dwSize, || {
                queries += 1;
                Some(POINT { x: -3000, y: 600 })
            });
            assert_eq!(queries, usize::from(moves));
            assert_eq!(samples[0], moves.then_some(Raw::Mouse { x: -3000, y: 600 }));
            assert_eq!(
                samples[4],
                Some(Raw::MouseButton(MouseButton::Right, false))
            );
        }
    }

    #[test]
    fn cursor_failure_does_not_lose_buttons_or_wheel() {
        let packet = mouse_packet(mouse(
            RI_MOUSE_LEFT_BUTTON_UP | RI_MOUSE_WHEEL,
            120,
            1,
            0,
            false,
        ));
        assert_eq!(
            decoded(&packet),
            [
                Raw::MouseButton(MouseButton::Left, false),
                Raw::MouseWheel(120),
            ]
        );
    }

    #[test]
    fn x_buttons_and_horizontal_wheel_remain_unsupported() {
        let flags = RI_MOUSE_BUTTON_4_DOWN
            | RI_MOUSE_BUTTON_4_UP
            | RI_MOUSE_BUTTON_5_DOWN
            | RI_MOUSE_BUTTON_5_UP
            | RI_MOUSE_HWHEEL;
        let packet = mouse_packet(mouse(flags, -120, 0, 0, false));
        assert_eq!(
            decode_packet(&packet, packet.header.dwSize, || panic!(
                "button-only packet queried cursor"
            )),
            [None; 8]
        );
    }

    #[test]
    fn wheel_keeps_its_sign_and_throttles_independently_of_motion() {
        let now = Instant::now();
        let mut filter = Filter::new();
        assert_eq!(
            decoded(&mouse_packet(mouse(RI_MOUSE_WHEEL, -120, 0, 0, false))),
            [Raw::MouseWheel(-120)]
        );
        assert_eq!(
            decoded(&mouse_packet(mouse(
                RI_MOUSE_RIGHT_BUTTON_UP,
                0,
                0,
                0,
                false
            ))),
            [Raw::MouseButton(MouseButton::Right, false)]
        );
        assert!(filter.mouse(0, 0, now).is_some());
        assert_eq!(filter.wheel(0, now), None);
        assert_eq!(
            filter.wheel(-120, now),
            Some(InputEvent::MouseWheel { direction: -1 })
        );
        assert_eq!(filter.wheel(120, now + Duration::from_millis(23)), None);
        assert_eq!(
            filter.wheel(120, now + Duration::from_millis(24)),
            Some(InputEvent::MouseWheel { direction: 1 })
        );
        for (delta, direction) in [(i16::MIN, -1), (i16::MAX, 1)] {
            assert_eq!(
                filtered(
                    &mut Filter::new(),
                    &mouse_packet(mouse(RI_MOUSE_WHEEL, delta, 0, 0, false)),
                    false,
                    now
                ),
                [InputEvent::MouseWheel { direction }]
            );
        }
    }

    #[test]
    fn repeat_within_two_seconds_is_ignored() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        let key_down = |down| Raw::Key {
            vk: 0x41,
            scan: 0x1E,
            extended: false,
            down,
        };
        assert_eq!(
            filter.key(key_down(true), false, t0),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
        assert_eq!(
            filter.key(key_down(true), false, t0 + Duration::from_millis(80)),
            None
        );
        assert_eq!(
            filter.key(key_down(false), false, t0 + Duration::from_millis(160)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: false
            })
        );
        assert_eq!(
            filter.key(key_down(true), false, t0 + Duration::from_millis(240)),
            Some(InputEvent::Key {
                code: "KeyA",
                down: true
            })
        );
    }

    #[test]
    fn decoded_repeat_window_tracks_the_latest_down_and_expires_at_two_seconds() {
        let mut filter = Filter::new();
        let now = Instant::now();
        let packet = keyboard_packet(keyboard(0x41, 0x1E, 0, WM_KEYDOWN));
        assert_eq!(
            filtered(&mut filter, &packet, false, now),
            [InputEvent::Key {
                code: "KeyA",
                down: true
            }]
        );
        assert!(filtered(&mut filter, &packet, false, now + Duration::from_millis(80)).is_empty());
        assert!(
            filtered(
                &mut filter,
                &packet,
                false,
                now + Duration::from_millis(2079)
            )
            .is_empty()
        );
        assert_eq!(
            filtered(
                &mut filter,
                &packet,
                false,
                now + Duration::from_millis(4079)
            ),
            [InputEvent::Key {
                code: "KeyA",
                down: true
            }]
        );
    }

    #[test]
    fn privacy_mode_reports_only_the_hand() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        let q = Raw::Key {
            vk: 0x51,
            scan: 0x10,
            extended: false,
            down: true,
        };
        let p = Raw::Key {
            vk: 0x50,
            scan: 0x19,
            extended: false,
            down: true,
        };
        assert_eq!(
            filter.key(q, true, t0),
            Some(InputEvent::Tap { left: true })
        );
        assert_eq!(
            filter.key(p, true, t0),
            Some(InputEvent::Tap { left: false })
        );
        assert_eq!(
            filter.key(
                Raw::Key {
                    vk: 0x51,
                    scan: 0x10,
                    extended: false,
                    down: false
                },
                true,
                t0
            ),
            None
        );
    }

    #[test]
    fn decoded_privacy_repeats_and_mode_changes_keep_the_existing_contract() {
        let now = Instant::now();
        let mut filter = Filter::new();
        let q_down = keyboard_packet(keyboard(0x51, 0x10, 0, WM_KEYDOWN));
        let q_up = keyboard_packet(keyboard(0x51, 0x10, RI_KEY_BREAK, WM_KEYUP));
        let p_down = keyboard_packet(keyboard(0x50, 0x19, 0, WM_KEYDOWN));
        assert_eq!(
            filtered(&mut filter, &q_down, true, now),
            [InputEvent::Tap { left: true }]
        );
        assert!(filtered(&mut filter, &q_down, false, now).is_empty());
        assert_eq!(
            filtered(&mut filter, &p_down, true, now),
            [InputEvent::Tap { left: false }]
        );
        assert!(filtered(&mut filter, &q_up, true, now).is_empty());
        assert_eq!(
            filtered(&mut filter, &q_down, false, now),
            [InputEvent::Key {
                code: "KeyQ",
                down: true
            }]
        );
        assert_eq!(
            filtered(&mut filter, &q_up, false, now),
            [InputEvent::Key {
                code: "KeyQ",
                down: false
            }]
        );
    }

    #[test]
    fn consumer_preserves_privacy_and_repeat_filtering_end_to_end() {
        let (raw_tx, raw_rx) = mpsc::sync_channel(16);
        let (event_tx, event_rx) = mpsc::channel();
        let privacy = Arc::new(AtomicBool::new(true));
        let consumer = std::thread::spawn(move || {
            run_consumer_with_cursor(raw_rx, event_tx, privacy, || None)
        });
        for packet in [
            keyboard_packet(keyboard(0x51, 0x10, 0, WM_KEYDOWN)),
            keyboard_packet(keyboard(0x51, 0x10, 0, WM_KEYDOWN)),
            keyboard_packet(keyboard(0x51, 0x10, RI_KEY_BREAK, WM_KEYUP)),
            keyboard_packet(keyboard(0x51, 0x10, 0, WM_KEYDOWN)),
            keyboard_packet(keyboard(0x50, 0x19, 0, WM_KEYDOWN)),
            mouse_packet(mouse(
                RI_MOUSE_MIDDLE_BUTTON_DOWN | RI_MOUSE_WHEEL,
                -120,
                0,
                0,
                false,
            )),
        ] {
            for raw in decoded(&packet) {
                raw_tx.try_send(raw).unwrap();
            }
        }
        drop(raw_tx);
        let events: Vec<_> = event_rx.into_iter().map(|sample| sample.event).collect();
        consumer.join().unwrap();
        assert_eq!(
            events,
            [
                InputEvent::Tap { left: true },
                InputEvent::Tap { left: true },
                InputEvent::Tap { left: false },
                InputEvent::MouseButton {
                    button: MouseButton::Middle,
                    down: true
                },
                InputEvent::MouseWheel { direction: -1 },
            ]
        );
    }

    #[test]
    fn cursor_fallback_shares_throttling_without_duplicate_or_phantom_motion() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        let point = |x, y| Some(POINT { x, y });
        assert!(filter.poll_cursor(point(100, 100), t0).is_none());
        assert_eq!(filter.cursor_interval(t0), CURSOR_IDLE_INTERVAL);
        assert!(filter.poll_cursor(None, t0 + MOUSE_INTERVAL).is_none());
        assert!(
            filter
                .poll_cursor(point(101, 101), t0 + MOUSE_INTERVAL)
                .is_none()
        );
        let first_move = t0 + MOUSE_INTERVAL;
        assert_eq!(
            filter.apply(Raw::Mouse { x: 140, y: 160 }, false, first_move),
            Some(InputEvent::MouseMoved { x: 140, y: 160 })
        );
        assert_eq!(filter.cursor_interval(first_move), MOUSE_INTERVAL);
        assert!(
            filter
                .poll_cursor(point(140, 160), first_move + MOUSE_INTERVAL)
                .is_none()
        );
        assert!(
            filter
                .poll_cursor(point(150, 170), first_move + Duration::from_millis(10))
                .is_none()
        );
        assert_eq!(
            filter.poll_cursor(point(150, 170), first_move + MOUSE_INTERVAL),
            Some(InputEvent::MouseMoved { x: 150, y: 170 })
        );
        assert!(
            filter
                .apply(
                    Raw::Mouse { x: 150, y: 170 },
                    false,
                    first_move + MOUSE_INTERVAL
                )
                .is_none()
        );
        assert_eq!(
            filter.cursor_interval(first_move + MOUSE_INTERVAL + CURSOR_ACTIVE_WINDOW),
            CURSOR_IDLE_INTERVAL
        );
    }

    #[test]
    fn cursor_fallback_moves_even_when_the_raw_input_queue_is_silent() {
        let (raw_tx, raw_rx) = mpsc::sync_channel(16);
        let (event_tx, event_rx) = mpsc::channel();
        let privacy = Arc::new(AtomicBool::new(true));
        let consumer = std::thread::spawn(move || {
            let mut polls = 0;
            run_consumer_with_cursor(raw_rx, event_tx, privacy, || {
                polls += 1;
                Some(if polls == 1 {
                    POINT { x: 100, y: 100 }
                } else {
                    POINT { x: 240, y: 320 }
                })
            });
        });
        assert_eq!(
            event_rx.recv_timeout(Duration::from_secs(2)).unwrap().event,
            InputEvent::MouseMoved { x: 240, y: 320 }
        );
        assert!(matches!(
            event_rx.recv_timeout(Duration::from_millis(80)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(raw_tx);
        consumer.join().unwrap();
        assert!(matches!(
            event_rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn mouse_is_throttled_and_jitter_filtered() {
        let mut filter = Filter::new();
        let t0 = Instant::now();
        assert!(filter.mouse(100, 100, t0).is_some());
        assert!(
            filter
                .mouse(101, 100, t0 + Duration::from_millis(100))
                .is_none()
        );
        assert!(
            filter
                .mouse(140, 100, t0 + Duration::from_millis(10))
                .is_none()
        );
        assert!(
            filter
                .mouse(140, 100, t0 + Duration::from_millis(33))
                .is_some()
        );
    }

    #[test]
    fn negative_and_extreme_screen_coordinates_do_not_overflow_the_jitter_filter() {
        let mut filter = Filter::new();
        let now = Instant::now();
        assert_eq!(
            filter.mouse(-1920, -240, now),
            Some(InputEvent::MouseMoved { x: -1920, y: -240 })
        );
        assert!(filter.mouse(-1921, -239, now + MOUSE_INTERVAL).is_none());
        assert!(
            filter
                .mouse(i32::MIN, i32::MAX, now + MOUSE_INTERVAL)
                .is_some()
        );
        assert!(
            filter
                .mouse(i32::MAX, i32::MIN, now + MOUSE_INTERVAL * 2)
                .is_some()
        );
    }

    mod isolated_desktop {
        use super::*;
        use std::ffi::c_void;
        use std::thread::JoinHandle;
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Input::{GetRegisteredRawInputDevices, RIDEV_NOLEGACY};
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetClassNameW, IsWindow, IsWindowVisible, PM_REMOVE, PeekMessageW,
            PostMessageW, RIM_INPUTSINK, WM_QUIT,
        };

        // These test-only desktop APIs avoid adding workspace features or permissions.
        #[link(name = "user32")]
        unsafe extern "system" {
            #[link_name = "CreateDesktopW"]
            fn create_desktop_w(
                name: *const u16,
                device: *const u16,
                mode: *const c_void,
                flags: u32,
                access: u32,
                attributes: *const c_void,
            ) -> *mut c_void;
            #[link_name = "GetThreadDesktop"]
            fn get_thread_desktop(thread: u32) -> *mut c_void;
            #[link_name = "SetThreadDesktop"]
            fn set_thread_desktop(desktop: *mut c_void) -> i32;
            #[link_name = "CloseDesktop"]
            fn close_desktop(desktop: *mut c_void) -> i32;
        }

        struct DesktopAttachment(*mut c_void);

        impl DesktopAttachment {
            fn attach(desktop: *mut c_void) -> Result<Self, String> {
                let previous = unsafe { get_thread_desktop(GetCurrentThreadId()) };
                if previous.is_null() || unsafe { set_thread_desktop(desktop) } == 0 {
                    return Err(windows::core::Error::from_thread().to_string());
                }
                Ok(Self(previous))
            }
        }

        impl Drop for DesktopAttachment {
            fn drop(&mut self) {
                let _ = unsafe { set_thread_desktop(self.0) };
            }
        }

        struct TestDesktop {
            handle: *mut c_void,
            attachment: Option<DesktopAttachment>,
        }

        impl TestDesktop {
            fn new() -> Self {
                let name: Vec<_> = format!("SevenPawsInputTest{}_{}", std::process::id(), unsafe {
                    GetCurrentThreadId()
                })
                .encode_utf16()
                .chain(Some(0))
                .collect();
                // Request only read/write objects and window creation, never desktop switching.
                let handle = unsafe {
                    create_desktop_w(
                        name.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        0,
                        0x0001 | 0x0002 | 0x0080,
                        std::ptr::null(),
                    )
                };
                assert!(
                    !handle.is_null(),
                    "CreateDesktopW failed: {}",
                    windows::core::Error::from_thread()
                );
                let mut desktop = Self {
                    handle,
                    attachment: None,
                };
                desktop.attachment = Some(DesktopAttachment::attach(handle).unwrap());
                desktop
            }
        }

        impl Drop for TestDesktop {
            fn drop(&mut self) {
                drop(self.attachment.take());
                let _ = unsafe { close_desktop(self.handle) };
            }
        }

        struct TestLoop {
            hwnd: HWND,
            thread: Option<JoinHandle<Result<(), String>>>,
        }

        impl TestLoop {
            fn join(mut self) -> Result<(), String> {
                self.thread.take().unwrap().join().unwrap()
            }
        }

        impl Drop for TestLoop {
            fn drop(&mut self) {
                if let Some(thread) = self.thread.take() {
                    let _ =
                        unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                    let _ = thread.join();
                }
            }
        }

        fn spawn_loop(
            desktop: &TestDesktop,
        ) -> (
            Receiver<Readiness>,
            Receiver<Raw>,
            JoinHandle<Result<(), String>>,
        ) {
            let handle = desktop.handle as usize;
            let (raw_tx, raw_rx) = mpsc::sync_channel(16);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let thread = std::thread::spawn(move || {
                let _attachment = DesktopAttachment::attach(handle as *mut c_void)?;
                run_input_loop(raw_tx, ready_tx)
            });
            (ready_rx, raw_rx, thread)
        }

        fn registrations() -> Vec<RAWINPUTDEVICE> {
            let mut count = 0;
            assert_eq!(
                unsafe {
                    GetRegisteredRawInputDevices(
                        None,
                        &mut count,
                        size_of::<RAWINPUTDEVICE>() as u32,
                    )
                },
                0
            );
            let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
            if count != 0 {
                let copied = unsafe {
                    GetRegisteredRawInputDevices(
                        Some(devices.as_mut_ptr()),
                        &mut count,
                        size_of::<RAWINPUTDEVICE>() as u32,
                    )
                };
                assert_ne!(copied, u32::MAX);
                assert_eq!(copied, devices.len() as u32);
            }
            devices
        }

        #[test]
        #[ignore = "Uses its own hidden desktop; never switches desktops or injects input."]
        fn message_only_registration_readiness_failure_and_cleanup() {
            std::thread::spawn(|| {
                let desktop = TestDesktop::new();
                assert!(registrations().is_empty());
                let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }.unwrap().0);
                let blocker = WNDCLASSW {
                    lpfnWndProc: Some(input_proc),
                    hInstance: instance,
                    lpszClassName: INPUT_CLASS,
                    ..Default::default()
                };
                assert_ne!(unsafe { RegisterClassW(&blocker) }, 0);
                let (ready_rx, raw_rx, thread) = spawn_loop(&desktop);
                let readiness = ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(readiness.is_err());
                assert!(thread.join().unwrap().is_err());
                assert!(matches!(
                    raw_rx.try_recv(),
                    Err(mpsc::TryRecvError::Disconnected)
                ));
                assert!(registrations().is_empty());
                unsafe { UnregisterClassW(INPUT_CLASS, Some(instance)) }.unwrap();

                let (sender, raw_rx) = mpsc::sync_channel(1);
                let mut partial = InputWindow::create(sender).unwrap();
                unsafe { DestroyWindow(partial.hwnd) }.unwrap();
                assert!(partial.register_devices().is_err());
                drop(partial);
                assert!(registrations().is_empty());
                assert!(matches!(
                    raw_rx.try_recv(),
                    Err(mpsc::TryRecvError::Disconnected)
                ));
                let mut quit = MSG::default();
                assert!(
                    unsafe { PeekMessageW(&mut quit, None, WM_QUIT, WM_QUIT, PM_REMOVE) }.as_bool()
                );

                let (ready_rx, raw_rx, thread) = spawn_loop(&desktop);
                let address = ready_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                let input = TestLoop {
                    hwnd: HWND(address as *mut c_void),
                    thread: Some(thread),
                };
                let devices = registrations();
                assert_eq!(devices.len(), 2);
                for usage in [2, 6] {
                    let device = devices
                        .iter()
                        .find(|device| device.usUsagePage == 1 && device.usUsage == usage)
                        .unwrap();
                    assert_eq!(device.hwndTarget, input.hwnd);
                    assert_eq!(device.dwFlags, RIDEV_INPUTSINK);
                    assert_eq!(device.dwFlags.0 & RIDEV_NOLEGACY.0, 0);
                }
                assert_eq!(
                    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, INPUT_CLASS, None) }.unwrap(),
                    input.hwnd
                );
                assert!(!unsafe { IsWindowVisible(input.hwnd) }.as_bool());
                let mut name = [0; 32];
                let count = unsafe { GetClassNameW(input.hwnd, &mut name) };
                assert_eq!(
                    String::from_utf16(&name[..count as usize]).unwrap(),
                    "SevenPawsInput"
                );
                unsafe {
                    PostMessageW(Some(input.hwnd), WM_INPUT, WPARAM(0), LPARAM(0)).unwrap();
                    PostMessageW(
                        Some(input.hwnd),
                        WM_INPUT,
                        WPARAM(RIM_INPUTSINK as usize),
                        LPARAM(-1),
                    )
                    .unwrap();
                    PostMessageW(Some(input.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
                }
                let hwnd = input.hwnd;
                input.join().unwrap();
                assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
                assert!(registrations().is_empty());
                assert!(matches!(
                    raw_rx.try_recv(),
                    Err(mpsc::TryRecvError::Disconnected)
                ));
            })
            .join()
            .unwrap();
        }
    }
}
