//! Non-Windows stub for the Phase 0 spike (macOS is deferred, ADR-N10).

use std::sync::mpsc;

#[derive(Clone, Copy, Debug)]
pub struct OverlayWindow {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum OverlayEvent {
    Pet { pressed: bool },
    DragEnd { x: i32, y: i32 },
}

pub fn create_overlay(
    _width: u32,
    _height: u32,
    _position: Option<(i32, i32)>,
) -> Result<OverlayWindow, String> {
    Err("the Phase 0 spike is Windows-only (ADR-N10)".into())
}

pub fn set_hit_regions(_regions: &[[f32; 4]]) {}

pub fn set_event_sink(_sender: mpsc::Sender<OverlayEvent>) {}

pub fn window_position(_window: OverlayWindow) -> Option<(i32, i32)> {
    None
}

pub fn is_visible(_window: OverlayWindow) -> bool {
    false
}

pub fn hide(_window: OverlayWindow) {}

pub fn start_topmost_guard(_window: OverlayWindow) {}

pub fn close_after(_window: OverlayWindow, _seconds: u64) {}

pub fn run_message_loop() {}

pub struct LayeredCanvas;

impl LayeredCanvas {
    pub fn new(_width: u32, _height: u32) -> Result<Self, String> {
        Err("the Phase 0 spike is Windows-only (ADR-N10)".into())
    }

    pub fn present(&mut self, _window: OverlayWindow, _pixels: &[u8]) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMetrics {
    pub working_set_bytes: u64,
    pub cpu_time_100ns: u64,
}

impl ProcessMetrics {
    pub fn sample() -> Self {
        Self::default()
    }
}
