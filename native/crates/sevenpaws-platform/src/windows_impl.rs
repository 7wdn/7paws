//! Win32 overlay window, layered presenter, hit-testing and drag (Phase 0).

use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyMenu, ICONINFO, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    WM_APP, WM_CONTEXTMENU, WM_NULL, WM_RBUTTONUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, HWND_TOPMOST, IDC_ARROW, IsWindow,
    IsWindowVisible, LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    ShowWindow, TranslateMessage, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

const HTCLIENT: isize = 1;
const HTTRANSPARENT: isize = -1;

/// Pointer events the overlay reports to the app.
#[derive(Clone, Copy, Debug)]
pub enum OverlayEvent {
    /// The head was pressed (start) or released (end): petting.
    Pet { pressed: bool },
    /// A drag finished at this window position (physical pixels).
    DragEnd { x: i32, y: i32 },
}

/// What the tray menu asked for. The app decides what each means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleVisible,
    ToggleClickThrough,
    OpenSettings,
    Quit,
}

/// Menu text; the caller supplies it in the UI language.
pub struct TrayLabels {
    pub tip: String,
    pub toggle_visible: String,
    pub toggle_click_through: String,
    pub open_settings: String,
    pub quit: String,
}

const TRAY_MSG: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const CMD_VISIBLE: usize = 1;
const CMD_CLICK_THROUGH: usize = 2;
const CMD_SETTINGS: usize = 3;
const CMD_QUIT: usize = 4;

struct TrayState {
    labels: TrayLabels,
    visible: bool,
    click_through: bool,
    handler: Box<dyn Fn(TrayCommand) + Send + Sync>,
}

static TRAY: Mutex<Option<TrayState>> = Mutex::new(None);

struct Drag {
    cursor: (i32, i32),
    origin: (i32, i32),
    petting: bool,
}

#[derive(Default)]
struct HitState {
    /// Window-normalized hit rectangles `[x, y, w, h]`, head first.
    regions: Vec<[f32; 4]>,
    drag: Option<Drag>,
}

static HIT: Mutex<HitState> = Mutex::new(HitState {
    regions: Vec::new(),
    drag: None,
});
static SINK: Mutex<Option<mpsc::Sender<OverlayEvent>>> = Mutex::new(None);

/// Replaces the hit rectangles; an empty set makes the whole window
/// click-through.
pub fn set_hit_regions(regions: &[[f32; 4]]) {
    HIT.lock().unwrap().regions = regions.to_vec();
}

pub fn set_event_sink(sender: mpsc::Sender<OverlayEvent>) {
    *SINK.lock().unwrap() = Some(sender);
}

fn emit(event: OverlayEvent) {
    if let Some(sink) = SINK.lock().unwrap().as_ref() {
        let _ = sink.send(event);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OverlayWindow {
    /// HWND stored as a plain integer so the struct stays thread-transferable;
    /// HWND is an opaque handle, not a reference.
    hwnd_raw: isize,
    pub width: u32,
    pub height: u32,
}

impl OverlayWindow {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_raw as *mut std::ffi::c_void)
    }

    /// The raw HWND for the renderer's DirectComposition swap chain.
    pub fn hwnd_raw(&self) -> isize {
        self.hwnd_raw
    }
}

pub fn create_overlay(
    width: u32,
    height: u32,
    position: Option<(i32, i32)>,
) -> Result<OverlayWindow, String> {
    // Safety: standard Win32 window setup on the caller (main) thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module =
            GetModuleHandleW(None).map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let instance = HINSTANCE(module.0);
        ensure_window_class(instance)?;

        let (x, y) = position.unwrap_or((120, 120));
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("SevenPawsOverlay"),
            w!("7paws"),
            WS_POPUP,
            x,
            y,
            width as i32,
            height as i32,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|err| format!("CreateWindowExW failed: {err}"))?;

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );

        Ok(OverlayWindow {
            hwnd_raw: hwnd.0 as isize,
            width,
            height,
        })
    }
}

/// Window top-left in physical pixels; `None` when the window is gone.
pub fn window_position(window: OverlayWindow) -> Option<(i32, i32)> {
    position_of(window.hwnd())
}

fn position_of(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    // Safety: reads the rectangle of a live window handle.
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some((rect.left, rect.top))
}

pub fn is_visible(window: OverlayWindow) -> bool {
    // Safety: queries a handle this module owns.
    unsafe { IsWindowVisible(window.hwnd()).as_bool() }
}

pub fn show(window: OverlayWindow) {
    // Safety: shows a handle this module owns.
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_SHOWNOACTIVATE);
    }
}

pub fn hide(window: OverlayWindow) {
    // Safety: hides a handle this module owns.
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_HIDE);
    }
}

/// Adds the tray icon to the notification area. `handler` runs on the
/// UI thread whenever the user picks a menu item.
pub fn tray_add(
    window: OverlayWindow,
    labels: TrayLabels,
    visible: bool,
    click_through: bool,
    handler: Box<dyn Fn(TrayCommand) + Send + Sync>,
) {
    if let Some(old) = TRAY.lock().unwrap().take() {
        drop(old);
        tray_remove(window);
    }
    let tip = labels.tip.clone();
    *TRAY.lock().unwrap() = Some(TrayState {
        labels,
        visible,
        click_through,
        handler,
    });
    // Safety: the icon is built from the embedded pixels and owned by the
    // tray until `tray_remove`.
    unsafe {
        let icon = tray_icon();
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window.hwnd(),
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_MSG,
            hIcon: icon,
            ..Default::default()
        };
        fill_tip(&mut data, &tip);
        if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            println!("[7paws] tray icon added");
        } else {
            eprintln!("[7paws] Shell_NotifyIconW(NIM_ADD) failed");
        }
    }
}

/// Updates the menu's checkbox states without rebuilding the icon.
pub fn tray_set_state(visible: bool, click_through: bool) {
    if let Some(state) = TRAY.lock().unwrap().as_mut() {
        state.visible = visible;
        state.click_through = click_through;
    }
}

/// Removes the icon; safe to call when none was added.
pub fn tray_remove(window: OverlayWindow) {
    unsafe { tray_remove_hwnd(window.hwnd()) };
}

unsafe fn tray_remove_hwnd(hwnd: HWND) {
    let had = TRAY.lock().unwrap().take().is_some();
    if had {
        // Safety: matches the NIM_ADD in `tray_add`.
        unsafe {
            let data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: TRAY_ID,
                ..Default::default()
            };
            if Shell_NotifyIconW(NIM_DELETE, &data).as_bool() {
                println!("[7paws] tray icon removed");
            }
        }
    }
}

/// Builds the notification icon from the embedded 32x32 BGRA table.
unsafe fn tray_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    const SIZE: i32 = 32;
    // Safety: the pixel table is a fixed 32x32 premultiplied BGRA buffer.
    unsafe {
        let bytes = crate::tray_icon::TRAY_ICON_BGRA;
        let mask = vec![0u8; (SIZE * SIZE / 8) as usize];
        let color = CreateBitmap(SIZE, SIZE, 1, 32, Some(bytes.as_ptr().cast()));
        let mask_bmp = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask.as_ptr().cast()));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask_bmp.into());
        icon
    }
}

fn fill_tip(data: &mut NOTIFYICONDATAW, tip: &str) {
    let utf16: Vec<u16> = tip.encode_utf16().take(127).collect();
    data.szTip[..utf16.len()].copy_from_slice(&utf16);
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Shows the tray menu and dispatches the chosen command.
unsafe fn on_tray_message(hwnd: HWND, lparam: LPARAM) {
    let event = (lparam.0 & 0xffff) as u32;
    if event != WM_RBUTTONUP && event != WM_CONTEXTMENU && event != WM_LBUTTONUP {
        return;
    }
    // Safety: builds and destroys a menu around the blocking track call.
    unsafe {
        let (labels, visible, click_through) = {
            let guard = TRAY.lock().unwrap();
            let Some(state) = guard.as_ref() else {
                return;
            };
            (
                TrayLabels {
                    tip: state.labels.tip.clone(),
                    toggle_visible: state.labels.toggle_visible.clone(),
                    toggle_click_through: state.labels.toggle_click_through.clone(),
                    open_settings: state.labels.open_settings.clone(),
                    quit: state.labels.quit.clone(),
                },
                state.visible,
                state.click_through,
            )
        };

        let menu = match CreatePopupMenu() {
            Ok(menu) => menu,
            Err(_) => return,
        };
        let visible_flags = if visible {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let click_flags = if click_through {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let visible_text = wide(&labels.toggle_visible);
        let click_text = wide(&labels.toggle_click_through);
        let settings_text = wide(&labels.open_settings);
        let quit_text = wide(&labels.quit);
        let _ = AppendMenuW(
            menu,
            visible_flags,
            CMD_VISIBLE,
            windows::core::PCWSTR(visible_text.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            click_flags,
            CMD_CLICK_THROUGH,
            windows::core::PCWSTR(click_text.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_SETTINGS,
            windows::core::PCWSTR(settings_text.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_QUIT,
            windows::core::PCWSTR(quit_text.as_ptr()),
        );

        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));

        let chosen = match command.0 as usize {
            CMD_VISIBLE => Some(TrayCommand::ToggleVisible),
            CMD_CLICK_THROUGH => Some(TrayCommand::ToggleClickThrough),
            CMD_SETTINGS => Some(TrayCommand::OpenSettings),
            CMD_QUIT => Some(TrayCommand::Quit),
            _ => None,
        };
        if let Some(command) = chosen {
            let guard = TRAY.lock().unwrap();
            if let Some(state) = guard.as_ref() {
                (state.handler)(command);
            }
        }
    }
}

/// Restores topmost after focus changes: a foreground switch re-asserts at
/// once, and a 900 ms fallback covers anything else. The reference line does
/// the same and it keeps an idle pet at a few wakeups per second instead of
/// seven Z-order pokes per second.
pub fn start_topmost_guard(window: OverlayWindow) {
    std::thread::spawn(move || {
        let mut last_foreground: isize = 0;
        let mut last_assert = std::time::Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(150));
            // Safety: handle validity is checked first.
            unsafe {
                if !IsWindow(Some(window.hwnd())).as_bool() {
                    return;
                }
                if !IsWindowVisible(window.hwnd()).as_bool() {
                    continue;
                }
                let foreground = GetForegroundWindow().0 as isize;
                let switched = foreground != last_foreground;
                last_foreground = foreground;
                if !switched && last_assert.elapsed() < Duration::from_millis(900) {
                    continue;
                }
                let _ = SetWindowPos(
                    window.hwnd(),
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                last_assert = std::time::Instant::now();
            }
        }
    });
}

fn ensure_window_class(instance: HINSTANCE) -> Result<(), String> {
    static CLASS: OnceLock<Result<(), String>> = OnceLock::new();

    CLASS
        .get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("SevenPawsOverlay"),
                hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
                ..Default::default()
            };
            // Safety: registers the process-wide window class exactly once.
            let atom = unsafe { RegisterClassW(&class) };
            if atom == 0 {
                let error = unsafe { windows::Win32::Foundation::GetLastError() };
                Err(format!("RegisterClassW failed: {error:?}"))
            } else {
                Ok(())
            }
        })
        .clone()
}

/// Cursor position normalized to the client area, `None` when outside it or
/// when the window has no client area.
fn normalized_cursor(hwnd: HWND) -> Option<(f32, f32)> {
    // Safety: reads the cursor and the client rect of a live window.
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).ok()?;
        if !ScreenToClient(hwnd, &mut cursor).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect).ok()?;
        let width = (rect.right - rect.left) as f32;
        let height = (rect.bottom - rect.top) as f32;
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        Some((cursor.x as f32 / width, cursor.y as f32 / height))
    }
}

fn region_contains(rect: [f32; 4], x: f32, y: f32) -> bool {
    x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3]
}

fn hit(cursor: Option<(f32, f32)>) -> bool {
    let Some((x, y)) = cursor else {
        return false;
    };
    let state = HIT.lock().unwrap();
    state
        .regions
        .iter()
        .any(|rect| region_contains(*rect, x, y))
}

fn head_hit(cursor: Option<(f32, f32)>) -> bool {
    let Some((x, y)) = cursor else {
        return false;
    };
    let state = HIT.lock().unwrap();
    state
        .regions
        .first()
        .is_some_and(|rect| region_contains(*rect, x, y))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == TRAY_MSG {
        // Safety: the tray state owns its labels and handler.
        unsafe { on_tray_message(hwnd, lparam) };
        return LRESULT(0);
    }
    match msg {
        WM_NCHITTEST => {
            // Transparent pixels belong to the desktop; only the projected
            // part rectangles accept the mouse.
            if hit(normalized_cursor(hwnd)) {
                LRESULT(HTCLIENT)
            } else {
                LRESULT(HTTRANSPARENT)
            }
        }
        WM_LBUTTONDOWN => {
            let cursor = normalized_cursor(hwnd);
            let Some((_cx, _cy)) = cursor else {
                return LRESULT(0);
            };
            let mut origin = POINT::default();
            // Safety: standard capture and geometry queries for a live window.
            unsafe {
                let _ = GetCursorPos(&mut origin);
                let _ = SetCapture(hwnd);
            }
            let mut rect = RECT::default();
            // Safety: reads the window rectangle of a live handle.
            let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
            let petting = head_hit(cursor);
            HIT.lock().unwrap().drag = Some(Drag {
                cursor: (origin.x, origin.y),
                origin: (rect.left, rect.top),
                petting,
            });
            if petting {
                emit(OverlayEvent::Pet { pressed: true });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let drag = HIT
                .lock()
                .unwrap()
                .drag
                .as_ref()
                .map(|d| (d.cursor, d.origin, d.petting));
            if let Some(((start_x, start_y), (ox, oy), false)) = drag {
                let mut cursor = POINT::default();
                // Safety: reads the cursor of this thread's input queue.
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    // Safety: moves the window that owns this procedure.
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            ox + cursor.x - start_x,
                            oy + cursor.y - start_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let drag = HIT.lock().unwrap().drag.take();
            // Safety: releases the capture taken on press.
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(drag) = drag {
                if drag.petting {
                    emit(OverlayEvent::Pet { pressed: false });
                } else if let Some((x, y)) = position_of(hwnd) {
                    emit(OverlayEvent::DragEnd { x, y });
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let drag = HIT.lock().unwrap().drag.take();
            if let Some(drag) = drag
                && drag.petting
            {
                emit(OverlayEvent::Pet { pressed: false });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Safety: standard close path for the overlay window.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // Safety: removes the tray icon and ends the message loop.
            unsafe {
                tray_remove_hwnd(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn run_message_loop() {
    // Safety: the loop owns the thread's message queue for the lifetime of the spike.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Asks the window to close (DestroyWindow runs on its message loop).
pub fn close(window: OverlayWindow) {
    // Safety: posting a standard close message is safe from any thread.
    unsafe {
        let _ = PostMessageW(Some(window.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn close_after(window: OverlayWindow, seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        // Safety: posting a standard close message is safe from any thread.
        unsafe {
            let _ = PostMessageW(Some(window.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    });
}

/// Current process memory and CPU-time counters, for the Phase 0 metric run.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMetrics {
    pub working_set_bytes: u64,
    pub cpu_time_100ns: u64,
}

impl ProcessMetrics {
    pub fn sample() -> Self {
        use windows::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        unsafe {
            let mut counters = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                ..Default::default()
            };
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).as_bool() {
                let times = process_times().unwrap_or((0, 0));
                return Self {
                    working_set_bytes: counters.WorkingSetSize as u64,
                    cpu_time_100ns: times.0 + times.1,
                };
            }
        }
        Self::default()
    }
}

/// (kernel, user) CPU time of this process in 100 ns units.
fn process_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // Safety: opens and reads this process's own timing counters.
    unsafe {
        let process = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            GetCurrentProcessId(),
        )
        .ok()?;
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user);
        let _ = windows::Win32::Foundation::CloseHandle(process);
        ok.ok()?;
        let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
        Some((to_u64(kernel), to_u64(user)))
    }
}
