//! Win32 overlay window, layered presenter and message pump (Phase 0 spike).

use std::sync::OnceLock;
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HDC, HGDIOBJ,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST,
    MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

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

pub fn create_overlay(width: u32, height: u32) -> Result<OverlayWindow, String> {
    // Safety: standard Win32 window setup on the caller (main) thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module =
            GetModuleHandleW(None).map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let instance = HINSTANCE(module.0);
        ensure_window_class(instance)?;

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("SevenPawsOverlay"),
            w!("7paws"),
            WS_POPUP,
            120,
            120,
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

fn ensure_window_class(instance: HINSTANCE) -> Result<(), String> {
    static CLASS: OnceLock<Result<(), String>> = OnceLock::new();

    CLASS
        .get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("SevenPawsOverlay"),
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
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
