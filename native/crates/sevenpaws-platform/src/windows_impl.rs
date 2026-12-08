//! Win32 overlay, pointer routing, tray and settings window placement.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateBitmap, DeleteObject, GetMonitorInfoW, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromRect, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_MENU,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    HICON, HWND_NOTOPMOST, HWND_TOPMOST, ICONINFO, IDC_ARROW, IsIconic, IsWindowVisible, KillTimer,
    LWA_ALPHA, LoadCursorW, MF_CHECKED, MF_SEPARATOR, MF_STRING, PostMessageW, PostQuitMessage,
    RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetLayeredWindowAttributes,
    SetTimer, SetWindowLongW, SetWindowPos, ShowWindow, ShowWindowAsync, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CAPTURECHANGED, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_NULL, WM_RBUTTONUP, WM_TIMER, WM_XBUTTONDOWN, WNDCLASSW, WS_CAPTION,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};
use windows::core::{BOOL, w};

use sevenpaws_ui_protocol::{SETTINGS_SIZE, SettingsPlacement};

const HTCLIENT: isize = 1;
const HTTRANSPARENT: isize = -1;

/// Pointer events the overlay reports to the app.
#[derive(Clone, Copy, Debug)]
pub enum OverlayEvent {
    /// The head was pressed (start) or released (end): petting.
    Pet {
        side: i8,
        at: Instant,
    },
    /// A drag finished at this window position (physical pixels).
    DragEnd {
        x: i32,
        y: i32,
    },
    /// A right click on the pet, even if the notification icon is hidden.
    OpenSettings,
    CloseSettings,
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
#[derive(Clone)]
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
    hwnd: HWND,
    icon: HICON,
    labels: TrayLabels,
    visible: bool,
    click_through: bool,
    handler: Rc<dyn Fn(TrayCommand) + Send + Sync>,
}

#[derive(Clone, Copy)]
struct Drag {
    cursor: (i32, i32),
    origin: (i32, i32),
    pet_side: i8,
}

const POINTER_TIMER: usize = 1;
const TOPMOST_TIMER: usize = 2;

// There is one pet on the Win32 UI thread. Only regions and the event sink
// are shared with workers. Never borrow UI state across a Win32 call.
thread_local! {
    static TRAY: RefCell<Option<TrayState>> = const { RefCell::new(None) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static CLICK_LOCKED: Cell<bool> = const { Cell::new(false) };
    static POINTER_INTERVAL: Cell<u32> = const { Cell::new(0) };
    static ALWAYS_ON_TOP: Cell<bool> = const { Cell::new(true) };
    static LAST_TOPMOST: Cell<Option<(HWND, Instant)>> = const { Cell::new(None) };
}
struct HitRegions {
    rects: Vec<[f32; 4]>,
    head: Option<crate::head_pick::HeadHitTest>,
}

static HIT_REGIONS: Mutex<HitRegions> = Mutex::new(HitRegions {
    rects: Vec::new(),
    head: None,
});
static SINK: Mutex<Option<mpsc::Sender<OverlayEvent>>> = Mutex::new(None);

/// Replaces the hit rectangles; an empty set makes the whole window
/// click-through.
pub fn set_hit_regions(regions: &[[f32; 4]]) {
    let mut state = HIT_REGIONS.lock().unwrap();
    regions.clone_into(&mut state.rects);
    state.head = None;
}

pub fn set_head_hit_test(head: crate::head_pick::HeadHitTest) {
    let mut state = HIT_REGIONS.lock().unwrap();
    if let Some(rect) = state.rects.first_mut() {
        *rect = head.bounds;
    }
    state.head = Some(head);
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
        sync_pointer_routing(hwnd);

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

pub fn window_scale(window: OverlayWindow) -> f32 {
    let dpi = unsafe { GetDpiForWindow(window.hwnd()) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn position_of(hwnd: HWND) -> Option<(i32, i32)> {
    let rect = rect_of(hwnd)?;
    Some((rect.left, rect.top))
}

fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some(rect)
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    monitor_info(monitor).map(|info| info.rcWork)
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    ok.as_bool().then_some(info)
}

fn clamp_origin(value: i32, by: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, (max - by).max(min))
}

fn bottom_right_origin(screen: RECT, work: RECT, size: (i32, i32), dpi: (u32, u32)) -> (i32, i32) {
    let pad_x = ((28.0 * dpi.0 as f64) / 96.0).round() as i32;
    let pad_y = ((64.0 * dpi.1 as f64) / 96.0).round() as i32;
    let (w, h) = size;
    (
        clamp_origin(screen.right - w - pad_x, w, work.left, work.right),
        clamp_origin(screen.bottom - h - pad_y, h, work.top, work.bottom),
    )
}

pub fn reset_overlay_position(window: OverlayWindow) -> Result<(i32, i32), String> {
    let hwnd = window.hwnd();
    let current = rect_of(hwnd).ok_or("could not read the pet window bounds")?;
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let monitor_info = monitor_info(monitor).ok_or("could not read the primary monitor bounds")?;
    let (mut dpi_x, mut dpi_y) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    let (x, y) = bottom_right_origin(
        monitor_info.rcMonitor,
        monitor_info.rcWork,
        (current.right - current.left, current.bottom - current.top),
        (dpi_x, dpi_y),
    );
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
        )
        .map_err(|err| format!("could not move the pet window: {err}"))?;
    }
    sync_pointer_routing(hwnd);
    Ok((x, y))
}

pub fn wake_desktop(window: OverlayWindow) {
    unsafe {
        let _ = PostMessageW(Some(window.hwnd()), WM_NULL, WPARAM(0), LPARAM(0));
    }
}

pub fn resize_overlay(window: OverlayWindow, width: u32, height: u32) {
    let hwnd = window.hwnd();
    let Some(rect) = rect_of(hwnd) else {
        return;
    };
    let (w, h) = (width as i32, height as i32);
    let at = |area: RECT| {
        let x = rect.left + (rect.right - rect.left - w) / 2;
        let y = rect.bottom - h;
        (
            clamp_origin(x, w, area.left, area.right),
            clamp_origin(y, h, area.top, area.bottom),
        )
    };
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let Some((x, y)) = work_area(monitor).map(at) else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    }
    sync_pointer_routing(hwnd);
}

fn settings_origin(pet: RECT, area: RECT, width: i32, height: i32, gap: i32) -> (i32, i32) {
    let left = pet.left - gap - width;
    let right = pet.right + gap;
    let x = if right + width <= area.right
        || (left < area.left && area.right - pet.right >= pet.left - area.left)
    {
        right
    } else {
        left
    };
    (
        clamp_origin(x, width, area.left, area.right),
        clamp_origin(pet.bottom - height, height, area.top, area.bottom),
    )
}

fn settings_hwnd(child_pid: u32, visible_only: bool) -> Option<HWND> {
    struct Find {
        pid: u32,
        hwnd: HWND,
        visible_only: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        let query = unsafe { &mut *(data.0 as *mut Find) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != query.pid || (query.visible_only && !unsafe { IsWindowVisible(hwnd).as_bool() }) {
            return true.into();
        }
        let mut text = [0u16; 80];
        let count = unsafe { GetWindowTextW(hwnd, &mut text) } as usize;
        if count == 0
            || !text[..count]
                .iter()
                .copied()
                .eq(super::SETTINGS_WINDOW_TITLE.encode_utf16())
        {
            return true.into();
        }
        query.hwnd = hwnd;
        false.into()
    }
    let mut query = Find {
        pid: child_pid,
        hwnd: HWND::default(),
        visible_only,
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&mut query as *mut Find) as isize));
    }
    (!query.hwnd.is_invalid()).then_some(query.hwnd)
}

pub fn configure_settings_popup(child_pid: u32) -> bool {
    let Some(hwnd) = settings_hwnd(child_pid, false) else {
        return false;
    };
    let mut client = RECT::default();
    unsafe {
        if GetClientRect(hwnd, &mut client).is_err() {
            return false;
        }
        // Win32 adds a caption frame to an overlapped window even without a titlebar.
        let style = (GetWindowLongW(hwnd, GWL_STYLE) as u32 | WS_POPUP.0)
            & !(WS_CAPTION.0 | WS_THICKFRAME.0);
        SetWindowLongW(hwnd, GWL_STYLE, style as i32);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            client.right - client.left,
            client.bottom - client.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .is_ok()
    }
}

pub fn close_settings_window(child_pid: u32) -> bool {
    let Some(hwnd) = settings_hwnd(child_pid, true) else {
        return false;
    };
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

pub fn focus_settings_window(child_pid: u32) -> bool {
    let Some(hwnd) = settings_hwnd(child_pid, true) else {
        return false;
    };
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

pub fn settings_placement(window: OverlayWindow) -> Option<SettingsPlacement> {
    let pet = rect_of(window.hwnd())?;
    let monitor = unsafe { MonitorFromRect(&pet, MONITOR_DEFAULTTONEAREST) };
    let area = work_area(monitor)?;
    let regions = HIT_REGIONS.lock().unwrap();
    let visible = if regions.rects.is_empty() {
        pet
    } else {
        let w = (pet.right - pet.left) as f32;
        let h = (pet.bottom - pet.top) as f32;
        let edges =
            regions
                .rects
                .iter()
                .fold([1.0_f32, 1.0, 0.0, 0.0], |edges, &[x, y, rw, rh]| {
                    [
                        edges[0].min(x),
                        edges[1].min(y),
                        edges[2].max(x + rw),
                        edges[3].max(y + rh),
                    ]
                });
        RECT {
            left: pet.left + (edges[0] * w) as i32,
            top: pet.top + (edges[1] * h) as i32,
            right: pet.left + (edges[2] * w) as i32,
            bottom: pet.top + (edges[3] * h) as i32,
        }
    };
    drop(regions);
    let scale = window_scale(window);
    let device = |logical: u32| (logical as f32 * scale).round() as i32;
    let (x, y) = settings_origin(
        visible,
        area,
        device(SETTINGS_SIZE.0),
        device(SETTINGS_SIZE.1),
        device(8),
    );
    Some(SettingsPlacement {
        display: monitor.0 as u64,
        x: x as f32 / scale,
        y: y as f32 / scale,
    })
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
    if let Some(old) = TRAY.with(|tray| tray.borrow_mut().take()) {
        remove_icon(old);
    }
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
        fill_tip(&mut data, &labels.tip);
        if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            TRAY.with(|tray| {
                tray.replace(Some(TrayState {
                    hwnd: window.hwnd(),
                    icon,
                    labels,
                    visible,
                    click_through,
                    handler: handler.into(),
                }))
            });
            println!("[7paws] tray icon added");
        } else {
            let _ = DestroyIcon(icon);
            eprintln!("[7paws] Shell_NotifyIconW(NIM_ADD) failed");
        }
    }
}

/// Updates the menu's checkbox states without rebuilding the icon.
pub fn tray_set_state(visible: bool, click_through: bool) {
    TRAY.with(|tray| {
        if let Some(state) = tray.borrow_mut().as_mut() {
            state.visible = visible;
            state.click_through = click_through;
        }
    });
}

pub fn tray_set_labels(window: OverlayWindow, labels: TrayLabels) {
    let tip = TRAY.with(|tray| {
        let mut tray = tray.borrow_mut();
        let state = tray.as_mut().filter(|s| s.hwnd == window.hwnd())?;
        let tip = (state.labels.tip != labels.tip).then(|| labels.tip.clone());
        state.labels = labels;
        tip
    });
    if let Some(tip) = tip {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window.hwnd(),
            uID: TRAY_ID,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        fill_tip(&mut data, &tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}

pub fn tray_remove(window: OverlayWindow) {
    tray_remove_hwnd(window.hwnd());
}

fn tray_remove_hwnd(hwnd: HWND) {
    let old = TRAY.with(|tray| {
        let mut tray = tray.borrow_mut();
        if tray.as_ref().is_some_and(|state| state.hwnd == hwnd) {
            tray.take()
        } else {
            None
        }
    });
    if let Some(old) = old {
        remove_icon(old);
    }
}

fn remove_icon(old: TrayState) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: old.hwnd,
        uID: TRAY_ID,
        ..Default::default()
    };
    unsafe {
        if Shell_NotifyIconW(NIM_DELETE, &data).as_bool() {
            println!("[7paws] tray icon removed");
        }
        let _ = DestroyIcon(old.icon);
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
        let Some((labels, visible, click_through, handler)) = TRAY.with(|tray| {
            let tray = tray.borrow();
            let s = tray.as_ref().filter(|s| s.hwnd == hwnd)?;
            Some((
                s.labels.clone(),
                s.visible,
                s.click_through,
                Rc::clone(&s.handler),
            ))
        }) else {
            return;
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
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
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
            handler(command);
        }
    }
}

pub fn set_always_on_top(window: OverlayWindow, enabled: bool) {
    ALWAYS_ON_TOP.set(enabled);
    let hwnd = window.hwnd();
    unsafe {
        let band = if enabled {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            Some(band),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        if enabled {
            SetTimer(Some(hwnd), TOPMOST_TIMER, 150, None);
        } else {
            let _ = KillTimer(Some(hwnd), TOPMOST_TIMER);
        }
    }
}

fn guard_topmost(hwnd: HWND) {
    if !ALWAYS_ON_TOP.get() || !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return;
    }
    if unsafe { IsIconic(hwnd).as_bool() } {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        LAST_TOPMOST.set(None);
    }
    let foreground = unsafe { GetForegroundWindow() };
    if LAST_TOPMOST.get().is_some_and(|(previous, at)| {
        previous == foreground && at.elapsed() < Duration::from_millis(900)
    }) {
        return;
    }
    LAST_TOPMOST.set(Some((foreground, Instant::now())));
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn set_click_through_locked(window: OverlayWindow, locked: bool) {
    CLICK_LOCKED.set(locked);
    sync_pointer_routing(window.hwnd());
}

fn pointer_unlocked() -> bool {
    !CLICK_LOCKED.get() || unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 }
}

fn sync_pointer_routing(hwnd: HWND) {
    let point = normalized_cursor(hwnd);
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let accepts_mouse = DRAG.get().is_some() || (visible && pointer_unlocked() && hit(point));
    let interval = if !visible {
        120
    } else if point.is_some_and(|(x, y)| (-0.15..=1.15).contains(&x) && (-0.15..=1.15).contains(&y))
    {
        25
    } else {
        50
    };
    if POINTER_INTERVAL.replace(interval) != interval {
        unsafe {
            SetTimer(Some(hwnd), POINTER_TIMER, interval, None);
        }
    }
    unsafe {
        let previous = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let pass = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as i32;
        let next = if accepts_mouse {
            previous & !pass
        } else {
            previous | pass
        };
        if next != previous {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next);
            if !accepts_mouse {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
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
        normalized_client(hwnd, cursor)
    }
}

fn normalized_client(hwnd: HWND, point: POINT) -> Option<(f32, f32)> {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect).ok()?;
    }
    let w = (rect.right - rect.left) as f32;
    let h = (rect.bottom - rect.top) as f32;
    (w > 0.0 && h > 0.0).then_some((point.x as f32 / w, point.y as f32 / h))
}

fn unpack_point(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from(lparam.0 as i16),
        y: i32::from((lparam.0 >> 16) as i16),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_preserves_window_size_and_obeys_monitor_work_area() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let work = RECT {
            bottom: 1040,
            ..screen
        };
        assert_eq!(
            bottom_right_origin(screen, work, (396, 288), (96, 96)),
            (1496, 728)
        );
        assert_eq!(
            bottom_right_origin(screen, work, (592, 416), (144, 144)),
            (1286, 568)
        );
        let small = RECT {
            left: -640,
            top: 0,
            right: 0,
            bottom: 480,
        };
        assert_eq!(
            bottom_right_origin(small, small, (800, 600), (96, 96)),
            (-640, 0)
        );
    }

    #[test]
    fn settings_stay_beside_the_pet_inside_a_negative_origin_monitor() {
        let area = RECT {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 800,
        };
        let pet = RECT {
            left: -290,
            top: 500,
            right: -40,
            bottom: 730,
        };
        assert_eq!(settings_origin(pet, area, 244, 516, 8), (-542, 214));
        let near_left = RECT {
            left: -980,
            right: -730,
            ..pet
        };
        assert_eq!(settings_origin(near_left, area, 244, 516, 8), (-722, 214));
        let top = RECT {
            top: 60,
            bottom: 300,
            ..pet
        };
        assert_eq!(settings_origin(top, area, 244, 516, 8), (-542, 0));
    }

    #[test]
    #[ignore = "requires Windows; uses its own hidden test desktop"]
    fn head_press_keeps_its_side_until_release_or_capture_loss() {
        use crate::head_pick::{HeadGeometry, HeadHitTest};
        use std::sync::Arc;
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop, SetThreadDesktop,
        };
        use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
        use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        use windows::core::PCWSTR;

        unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId()).unwrap();
            let name: Vec<u16> = format!("SevenPawsHeadTest-{}", GetCurrentProcessId())
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let desktop = CreateDesktopW(
                PCWSTR(name.as_ptr()),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x1c3,
                None,
            )
            .unwrap();
            SetThreadDesktop(desktop).unwrap();
            let window = create_overlay(396, 288, Some((340, 390))).unwrap();
            let hwnd = window.hwnd();
            let origin = window_position(window).unwrap();
            let (sink, events) = mpsc::channel();
            let send =
                |message, wparam, lparam| SendMessageW(hwnd, message, Some(wparam), Some(lparam));
            set_event_sink(sink);
            set_hit_regions(&[[0.25, 0.25, 0.5, 0.5], [0.0, 0.8, 1.0, 0.2]]);
            set_head_hit_test(HeadHitTest {
                unproject: [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ],
                center_x: 0.5,
                bounds: [0.25, 0.25, 0.5, 0.5],
                meshes: [
                    Arc::new(HeadGeometry::new(
                        vec![[-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.0, 0.5, 0.5]],
                        vec![0, 1, 2],
                    )),
                    Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
                ],
            });
            let point = |x: i32, y: i32| LPARAM((x as u16 as isize) | ((y as u16 as isize) << 16));
            send(WM_LBUTTONDOWN, WPARAM(1), point(158, 173));
            assert!(matches!(events.try_recv(), Ok(OverlayEvent::CloseSettings)));
            assert!(matches!(
                events.try_recv(),
                Ok(OverlayEvent::Pet { side: 1, .. })
            ));
            assert_eq!(GetCapture(), hwnd);
            send(WM_MOUSEMOVE, WPARAM(1), point(380, 270));
            assert_eq!(DRAG.get().unwrap().pet_side, 1);
            assert_eq!(window_position(window), Some(origin));
            assert!(events.try_recv().is_err());
            send(WM_LBUTTONUP, WPARAM(0), point(-20, 40));
            assert!(matches!(
                events.try_recv(),
                Ok(OverlayEvent::Pet { side: 0, .. })
            ));
            assert!(DRAG.get().is_none());
            assert!(GetCapture().is_invalid());
            assert!(events.try_recv().is_err());

            send(WM_LBUTTONDOWN, WPARAM(1), point(238, 173));
            assert!(matches!(events.try_recv(), Ok(OverlayEvent::CloseSettings)));
            assert!(matches!(
                events.try_recv(),
                Ok(OverlayEvent::Pet { side: -1, .. })
            ));
            ReleaseCapture().unwrap();
            assert!(matches!(
                events.try_recv(),
                Ok(OverlayEvent::Pet { side: 0, .. })
            ));
            send(WM_LBUTTONUP, WPARAM(0), point(238, 173));
            assert!(events.try_recv().is_err());

            for (x, y) in [(119, 86), (40, 260)] {
                send(WM_LBUTTONDOWN, WPARAM(1), point(x, y));
                assert!(matches!(events.try_recv(), Ok(OverlayEvent::CloseSettings)));
                assert_eq!(DRAG.get().unwrap().pet_side, 0);
                assert!(events.try_recv().is_err());
                send(WM_LBUTTONUP, WPARAM(0), point(x, y));
                assert!(matches!(
                    events.try_recv(),
                    Ok(OverlayEvent::DragEnd { .. })
                ));
            }
            send(WM_LBUTTONDOWN, WPARAM(1), point(3, 3));
            assert!(DRAG.get().is_none());
            assert!(events.try_recv().is_err());
            *SINK.lock().unwrap() = None;
            set_hit_regions(&[]);
            send(WM_CLOSE, WPARAM(0), LPARAM(0));
            SetThreadDesktop(original).unwrap();
            CloseDesktop(desktop).unwrap();
        }
    }

    #[test]
    fn pointer_target_uses_head_triangles_and_replaces_stale_bounds() {
        use crate::head_pick::{HeadGeometry, HeadHitTest};
        use std::sync::Arc;

        set_hit_regions(&[[0.1, 0.1, 0.1, 0.1], [0.0, 0.8, 1.0, 0.2]]);
        set_head_hit_test(HeadHitTest {
            unproject: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            center_x: 0.5,
            bounds: [0.25, 0.25, 0.5, 0.5],
            meshes: [
                Arc::new(HeadGeometry::new(
                    vec![[-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.0, 0.5, 0.5]],
                    vec![0, 1, 2],
                )),
                Arc::new(HeadGeometry::new(Vec::new(), Vec::new())),
            ],
        });
        assert_eq!(pointer_target(Some((0.4, 0.6))), Some(1));
        assert_eq!(pointer_target(Some((0.6, 0.6))), Some(-1));
        assert_eq!(pointer_target(Some((0.3, 0.3))), Some(0));
        assert_eq!(pointer_target(Some((0.5, 0.9))), Some(0));
        assert_eq!(pointer_target(Some((0.15, 0.15))), None);
        assert!(hit(Some((0.3, 0.3))));
        set_hit_regions(&[[0.25, 0.25, 0.5, 0.5]]);
        assert_eq!(pointer_target(Some((0.4, 0.6))), Some(0));
        set_hit_regions(&[]);
        assert_eq!(pointer_target(Some((0.4, 0.6))), None);
    }

    #[test]
    fn hit_testing_keeps_the_sign_of_monitor_coordinates() {
        let point = unpack_point(LPARAM(
            ((-35_i32 as u16 as isize) << 16) | (-820_i32 as u16 as isize),
        ));
        assert_eq!((point.x, point.y), (-820, -35));
    }
}

fn region_contains(rect: [f32; 4], x: f32, y: f32) -> bool {
    x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3]
}

fn hit(cursor: Option<(f32, f32)>) -> bool {
    let Some((x, y)) = cursor else {
        return false;
    };
    HIT_REGIONS
        .lock()
        .unwrap()
        .rects
        .iter()
        .any(|rect| region_contains(*rect, x, y))
}

fn pointer_target(cursor: Option<(f32, f32)>) -> Option<i8> {
    let (x, y) = cursor?;
    let state = HIT_REGIONS.lock().unwrap();
    if !state.rects.iter().any(|rect| region_contains(*rect, x, y)) {
        return None;
    }
    let head = state.head.clone();
    drop(state);
    Some(head.and_then(|head| head.side_at((x, y))).unwrap_or(0))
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
            let mut point = unpack_point(lparam);
            let local = unsafe { ScreenToClient(hwnd, &mut point).as_bool() };
            if DRAG.get().is_some()
                || (pointer_unlocked() && local && hit(normalized_client(hwnd, point)))
            {
                LRESULT(HTCLIENT)
            } else {
                LRESULT(HTTRANSPARENT)
            }
        }
        WM_TIMER if wparam.0 == POINTER_TIMER => {
            sync_pointer_routing(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TOPMOST_TIMER => {
            guard_topmost(hwnd);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if pointer_unlocked() && hit(normalized_client(hwnd, unpack_point(lparam))) {
                emit(OverlayEvent::OpenSettings);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            if pointer_unlocked() && hit(normalized_client(hwnd, unpack_point(lparam))) {
                emit(OverlayEvent::CloseSettings);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !pointer_unlocked() {
                return LRESULT(0);
            }
            let cursor = normalized_client(hwnd, unpack_point(lparam));
            let Some(pet_side) = pointer_target(cursor) else {
                return LRESULT(0);
            };
            emit(OverlayEvent::CloseSettings);
            let mut origin = unpack_point(lparam);
            // The press coordinates must not be replaced by a later cursor sample.
            unsafe {
                let _ = ClientToScreen(hwnd, &mut origin);
                let _ = SetCapture(hwnd);
            }
            let mut rect = RECT::default();
            // Safety: reads the window rectangle of a live handle.
            let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
            DRAG.set(Some(Drag {
                cursor: (origin.x, origin.y),
                origin: (rect.left, rect.top),
                pet_side,
            }));
            if pet_side != 0 {
                emit(OverlayEvent::Pet {
                    side: pet_side,
                    at: Instant::now(),
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(Drag {
                cursor: (start_x, start_y),
                origin: (ox, oy),
                pet_side: 0,
            }) = DRAG.get()
            {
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
            let drag = DRAG.take();
            // Safety: releases the capture taken on press.
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(drag) = drag {
                if drag.pet_side != 0 {
                    emit(OverlayEvent::Pet {
                        side: 0,
                        at: Instant::now(),
                    });
                } else if let Some((x, y)) = position_of(hwnd) {
                    emit(OverlayEvent::DragEnd { x, y });
                }
            }
            sync_pointer_routing(hwnd);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let drag = DRAG.take();
            if let Some(drag) = drag
                && drag.pet_side != 0
            {
                emit(OverlayEvent::Pet {
                    side: 0,
                    at: Instant::now(),
                });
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
