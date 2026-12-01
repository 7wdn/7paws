//! Non-Windows stub for the Phase 0 spike (macOS is deferred, ADR-N10).

#[derive(Clone, Copy, Debug)]
pub struct OverlayWindow {
    pub width: u32,
    pub height: u32,
}

pub fn create_overlay(_width: u32, _height: u32) -> Result<OverlayWindow, String> {
    Err("the Phase 0 spike is Windows-only (ADR-N10)".into())
}

pub fn close_after(_window: OverlayWindow, _seconds: u64) {}

pub fn run_message_loop() {}

pub struct LayeredCanvas;

impl LayeredCanvas {
    pub fn new(_width: u32, _height: u32) -> Result<Self, String> {
        Err("the Phase 0 spike is Windows-only (ADR-N10)".into())
    }

    pub fn present(&mut self, _window: OverlayWindow, _pixels: &[u8]) {}
}
