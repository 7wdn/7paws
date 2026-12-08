use super::OverlayWindow;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, SetTimer, TranslateMessage, WM_TIMER,
};

const PANEL_RETRY: usize = 0x703;

pub enum LoopTick {
    Message,
    Settings,
    Position,
    PanelRetry,
}

pub fn set_panel_retry(window: OverlayWindow, enabled: bool) {
    let hwnd = HWND(window.hwnd_raw() as *mut _);
    unsafe {
        if enabled {
            SetTimer(Some(hwnd), PANEL_RETRY, 20, None);
        } else {
            let _ = KillTimer(Some(hwnd), PANEL_RETRY);
        }
    }
}

pub fn run_desktop_loop(
    window: OverlayWindow,
    mut step: impl FnMut(LoopTick),
) -> Result<(), String> {
    const SETTINGS: usize = 0x701;
    const POSITION: usize = 0x702;
    let hwnd = HWND(window.hwnd_raw() as *mut _);
    // Window-owned timers disappear when the overlay is destroyed.
    unsafe {
        if SetTimer(Some(hwnd), SETTINGS, 400, None) == 0
            || SetTimer(Some(hwnd), POSITION, 700, None) == 0
        {
            return Err(format!(
                "cannot start settings timers: {}",
                windows::core::Error::from_thread()
            ));
        }
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => {
                    return Err(format!(
                        "GetMessageW failed: {}",
                        windows::core::Error::from_thread()
                    ));
                }
                0 => return Ok(()),
                _ => {}
            }
            let tick = if msg.hwnd == hwnd && msg.message == WM_TIMER {
                match msg.wParam.0 {
                    SETTINGS => LoopTick::Settings,
                    POSITION => LoopTick::Position,
                    PANEL_RETRY => LoopTick::PanelRetry,
                    _ => LoopTick::Message,
                }
            } else {
                LoopTick::Message
            };
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            step(tick);
        }
    }
}
