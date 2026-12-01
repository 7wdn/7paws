//! Win32 overlay window, layered presenter, hit-testing and drag (Phase 0).

use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HDC, HGDIOBJ,
    ScreenToClient, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, HWND_TOPMOST, IDC_ARROW, IsWindow,
    IsWindowVisible, LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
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

pub fn hide(window: OverlayWindow) {
    // Safety: hides a handle this module owns.
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_HIDE);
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
            // Safety: ends the message loop started by `run_message_loop`.
            unsafe { PostQuitMessage(0) };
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

pub fn close_after(window: OverlayWindow, seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        // Safety: posting a standard close message is safe from any thread.
        unsafe {
            let _ = PostMessageW(Some(window.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    });
}

pub struct LayeredCanvas {
    mem_dc: HDC,
    dib: windows::Win32::Graphics::Gdi::HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: usize,
    height: usize,
    row_bytes: usize,
}

// Safety: the canvas (and its GDI objects) is created on, and only used from,
// the single render thread that owns it.
unsafe impl Send for LayeredCanvas {}

impl LayeredCanvas {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        // Safety: standard GDI setup for an UpdateLayeredWindow surface.
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }

            let row_bytes = width as usize * 4;
            let header = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let info = BITMAPINFO {
                bmiHeader: header,
                ..Default::default()
            };

            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(mem_dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|err| format!("CreateDIBSection failed: {err}"))?;
            if bits.is_null() {
                return Err("CreateDIBSection returned no pixels".into());
            }
            let previous = SelectObject(mem_dc, HGDIOBJ(dib.0));

            Ok(Self {
                mem_dc,
                dib,
                previous,
                bits: bits.cast(),
                width: width as usize,
                height: height as usize,
                row_bytes,
            })
        }
    }

    pub fn present(&mut self, window: OverlayWindow, pixels: &[u8]) {
        debug_assert_eq!(pixels.len(), self.row_bytes * self.height);
        // Safety: the DIB pixels are owned by this canvas and overwritten wholesale
        // each frame; the blend mode matches the premultiplied BGRA source.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, pixels.len());

            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let source = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = UpdateLayeredWindow(
                window.hwnd(),
                Some(HDC(std::ptr::null_mut())),
                None,
                Some(&size),
                Some(self.mem_dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredCanvas {
    fn drop(&mut self) {
        // Safety: releases the GDI objects allocated in `new`.
        unsafe {
            let _ = SelectObject(self.mem_dc, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            let _ = DeleteDC(self.mem_dc);
        }
    }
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
