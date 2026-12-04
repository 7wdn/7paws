use std::cell::Cell;
use std::ptr;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, w};

use super::{OverlayWindow, is_visible, window_scale};

const WIDTH: f32 = 248.0;
const HEIGHT: f32 = 240.0;
const TIMEOUT_ID: usize = 1;

thread_local! {
    static CURRENT: Cell<HWND> = Cell::new(HWND::default());
}

pub fn close_reminder_bubble() {
    let hwnd = CURRENT.replace(HWND::default());
    if !hwnd.is_invalid() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn show_reminder_bubble(pet: OverlayWindow, text: &str) -> Result<(), String> {
    let text: String = text.trim().chars().take(120).collect();
    if text.is_empty() || !is_visible(pet) {
        return Ok(());
    }
    let surface = Surface::new(&text, window_scale(pet))?;
    let owner = HWND(pet.hwnd_raw() as *mut _);
    let position = bubble_position(owner, &surface)?;
    let instance = HINSTANCE(
        unsafe { GetModuleHandleW(None) }
            .map_err(|err| err.to_string())?
            .0,
    );
    ensure_class(instance)?;
    close_reminder_bubble();
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("SevenPawsReminder"),
            w!("7paws Reminder"),
            WS_POPUP,
            position.x,
            position.y,
            surface.width,
            surface.height,
            Some(owner),
            None,
            Some(instance),
            None,
        )
        .map_err(|err| format!("could not create reminder window: {err}"))?;
        CURRENT.set(hwnd);
        let size = SIZE {
            cx: surface.width,
            cy: surface.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            hwnd,
            None,
            Some(&position),
            Some(&size),
            Some(surface.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_err()
        {
            close_reminder_bubble();
            return Err(format!(
                "could not draw reminder window: {}",
                Error::from_thread()
            ));
        }
        if SetTimer(Some(hwnd), TIMEOUT_ID, 10_000, None) == 0 {
            close_reminder_bubble();
            return Err(format!(
                "could not start reminder timeout: {}",
                Error::from_thread()
            ));
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

fn bubble_position(pet: HWND, surface: &Surface) -> Result<POINT, String> {
    let mut rect = RECT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetWindowRect(pet, &mut rect).map_err(|err| err.to_string())?;
        if !GetMonitorInfoW(
            MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .as_bool()
        {
            return Err("could not get the reminder monitor work area".into());
        }
    }
    Ok(position_for(
        rect,
        monitor.rcWork,
        surface.width,
        surface.card_height,
        surface.scale,
    ))
}

fn position_for(pet: RECT, work: RECT, width: i32, card_height: i32, scale: f32) -> POINT {
    let gap = (8.0 * scale).round() as i32;
    let x = pet.left + (pet.right - pet.left - width) / 2;
    let above = pet.top - gap - card_height;
    let top = if above < work.top {
        pet.bottom + gap
    } else {
        above
    };
    POINT {
        x: x.clamp(work.left, (work.right - width).max(work.left)),
        y: top.clamp(work.top, (work.bottom - card_height).max(work.top))
            - (12.0 * scale).round() as i32,
    }
}

fn ensure_class(instance: HINSTANCE) -> Result<(), String> {
    static CLASS: OnceLock<Result<(), String>> = OnceLock::new();
    CLASS
        .get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("SevenPawsReminder"),
                ..Default::default()
            };
            if unsafe { RegisterClassW(&class) } == 0 {
                Err(format!(
                    "could not register reminder window: {}",
                    Error::from_thread()
                ))
            } else {
                Ok(())
            }
        })
        .clone()
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wparam.0 == TIMEOUT_ID => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if CURRENT.get() == hwnd {
                CURRENT.set(HWND::default());
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    font: HFONT,
    bits: *mut u8,
    width: i32,
    height: i32,
    card_height: i32,
    scale: f32,
}

impl Surface {
    fn new(text: &str, scale: f32) -> Result<Self, String> {
        let width = (WIDTH * scale).round() as i32;
        let height = (HEIGHT * scale).round() as i32;
        let mut surface = Self {
            dc: unsafe { CreateCompatibleDC(None) },
            bitmap: HBITMAP::default(),
            font: HFONT::default(),
            bits: ptr::null_mut(),
            width,
            height,
            card_height: 0,
            scale,
        };
        if surface.dc.is_invalid() {
            return Err("could not create reminder text surface".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        unsafe {
            surface.bitmap =
                CreateDIBSection(Some(surface.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                    .map_err(|err| format!("could not create reminder bitmap: {err}"))?;
            surface.bits = bits.cast();
            surface.font = CreateFontW(
                -(12.0 * scale).round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            if surface.font.is_invalid() {
                return Err("could not load reminder font".into());
            }
            SelectObject(surface.dc, surface.bitmap.into());
            SelectObject(surface.dc, surface.font.into());
            SetBkMode(surface.dc, TRANSPARENT);
            SetTextColor(surface.dc, COLORREF(0x00ff_ffff));
        }
        surface.paint(text)?;
        Ok(surface)
    }

    fn paint(&mut self, text: &str) -> Result<(), String> {
        let measure = |text: &str| {
            let mut size = SIZE::default();
            let text: Vec<_> = text.encode_utf16().collect();
            unsafe {
                let _ = GetTextExtentPoint32W(self.dc, &text, &mut size);
            }
            size.cx
        };
        let lines = wrap(text, (198.0 * self.scale).round() as i32, measure);
        let card_height = (22.0 + lines.len() as f32 * 18.6).clamp(40.0, 208.0);
        self.card_height = (card_height * self.scale).round() as i32;
        let len = (self.width * self.height * 4) as usize;
        unsafe {
            ptr::write_bytes(self.bits, 0, len);
        }
        let max_lines = ((card_height - 22.0) / 18.6).round() as usize;
        for (i, line) in lines.iter().take(max_lines).enumerate() {
            let y = ((23.0 + i as f32 * 18.6) * self.scale).round() as i32;
            let text: Vec<_> = line.encode_utf16().collect();
            unsafe {
                if !TextOutW(self.dc, (25.0 * self.scale).round() as i32, y, &text).as_bool() {
                    return Err("could not draw reminder text".into());
                }
            }
        }
        unsafe {
            let _ = GdiFlush();
        }
        let mut pixels = unsafe { std::slice::from_raw_parts(self.bits, len) }.to_vec();
        let paper = [238.0_f32, 248.0, 252.0];
        let ink = [23.0_f32, 25.0, 25.0];
        for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i % self.width as usize) as f32 / self.scale;
            let y = (i / self.width as usize) as f32 / self.scale;
            let d = card_distance(x, y, card_height);
            let cover = (0.5 - d * self.scale).clamp(0.0, 1.0);
            let inside = (0.5 - (d + 1.0) * self.scale).clamp(0.0, 1.0);
            let sd = card_distance(x, y - 8.0, card_height).max(0.0);
            let shadow = 0.18 * (-(sd * sd) / 162.0).exp();
            let text = f32::from(pixel[1]) / 255.0;
            for c in 0..3 {
                let line = paper[c] * 0.9 + ink[c] * 0.1;
                let background = paper[c] * inside + line * (cover - inside);
                pixel[c] = (background * (1.0 - text) + ink[c] * text).round() as u8;
            }
            pixel[3] = ((cover + shadow * (1.0 - cover)) * (1.0 - text) * 255.0 + text * 255.0)
                .round() as u8;
        }
        unsafe {
            ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, len);
        }
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteObject(self.font.into());
        }
    }
}

fn card_distance(x: f32, y: f32, height: f32) -> f32 {
    let qx = (x - 124.0).abs() - 100.0;
    let qy = (y - 12.0 - height * 0.5).abs() - (height * 0.5 - 12.0);
    let body = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 12.0;
    let pointer =
        ((x - 124.0).abs() + (y - 12.0 - height).abs() - 8.485) * std::f32::consts::FRAC_1_SQRT_2;
    body.min(pointer)
}

fn wrap(text: &str, width: i32, measure: impl Fn(&str) -> i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for c in text.chars() {
        if c == '\n' {
            lines.push(std::mem::take(&mut line));
        } else {
            let mut next = line.clone();
            next.push(c);
            if !line.is_empty() && measure(&next) > width {
                if let Some((at, whitespace)) =
                    line.char_indices().rev().find(|(_, c)| c.is_whitespace())
                {
                    let rest = line[at + whitespace.len_utf8()..].to_owned();
                    line.truncate(at);
                    lines.push(std::mem::replace(&mut line, rest));
                } else {
                    lines.push(std::mem::take(&mut line));
                }
            }
            line.push(c);
        }
    }
    lines.push(line);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Windows; uses its own hidden test desktop"]
    fn reminder_is_click_through_and_destroys_its_window_after_ten_seconds() {
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop, SetThreadDesktop,
        };
        use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
        use windows::core::PCWSTR;

        unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId()).unwrap();
            let name: Vec<u16> = format!("SevenPawsReminderTest-{}", GetCurrentProcessId())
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
            let pet = crate::create_overlay(396, 288, Some((340, 390))).unwrap();
            let prior_focus = GetForegroundWindow();
            show_reminder_bubble(pet, "该喝水了。稍作休息，伸展一下。").unwrap();
            let bubble = CURRENT.get();
            assert!(!bubble.is_invalid() && IsWindowVisible(bubble).as_bool());
            let ex = GetWindowLongW(bubble, GWL_EXSTYLE) as u32;
            assert_eq!(ex & WS_EX_TRANSPARENT.0, WS_EX_TRANSPARENT.0);
            assert_eq!(ex & WS_EX_NOACTIVATE.0, WS_EX_NOACTIVATE.0);
            assert_eq!(GetForegroundWindow(), prior_focus);
            let mut rect = RECT::default();
            GetWindowRect(bubble, &mut rect).unwrap();
            let scale = window_scale(pet);
            assert_eq!(rect.right - rect.left, (WIDTH * scale).round() as i32);
            assert_eq!(rect.bottom - rect.top, (HEIGHT * scale).round() as i32);

            if let Some(path) = std::env::var_os("SEVENPAWS_REMINDER_FRAME") {
                let surface = Surface::new("该喝水了。稍作休息，伸展一下。", 1.25).unwrap();
                let pixels = std::slice::from_raw_parts(
                    surface.bits,
                    (surface.width * surface.height * 4) as usize,
                );
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|pixel| pixel[..3].iter().all(|&c| c <= pixel[3]))
                );
                std::fs::write(path, pixels).unwrap();
            }

            let start = std::time::Instant::now();
            let mut expired = false;
            crate::close_after(pet, 12);
            crate::run_desktop_loop(pet, |_| {
                if start.elapsed().as_secs_f32() >= 10.8 {
                    expired = CURRENT.get().is_invalid();
                }
            })
            .unwrap();
            assert!(expired);
            assert!(!IsWindow(Some(bubble)).as_bool());
            SetThreadDesktop(original).unwrap();
            CloseDesktop(desktop).unwrap();
        }
    }

    #[test]
    fn text_wraps_chinese_long_words_and_explicit_newlines() {
        let measure = |s: &str| s.chars().count() as i32;
        assert_eq!(
            wrap("该喝水了请休息\nhello", 4, measure),
            ["该喝水了", "请休息", "hell", "o"]
        );
        assert_eq!(wrap("Take a break", 8, measure), ["Take a", "break"]);
        assert_eq!(wrap("ab\u{3000}def", 4, measure), ["ab", "def"]);
    }

    #[test]
    fn bubble_chooses_above_or_below_and_clamps_to_the_work_area() {
        let pet = RECT {
            left: 100,
            top: 150,
            right: 496,
            bottom: 438,
        };
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let at = position_for(pet, work, 248, 60, 1.0);
        assert_eq!((at.x, at.y), (174, 70));
        let top = RECT {
            top: 0,
            bottom: 288,
            ..pet
        };
        let at = position_for(top, work, 248, 60, 1.0);
        assert_eq!((at.x, at.y), (174, 284));
    }
}
