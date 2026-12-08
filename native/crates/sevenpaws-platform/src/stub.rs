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
    OpenSettings,
    CloseSettings,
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

pub fn show(_window: OverlayWindow) {}

pub fn hide(_window: OverlayWindow) {}

pub fn close(_window: OverlayWindow) {}

pub fn set_always_on_top(_window: OverlayWindow, _enabled: bool) {}

pub fn set_click_through_locked(_window: OverlayWindow, _locked: bool) {}

pub fn resize_overlay(_window: OverlayWindow, _width: u32, _height: u32) {}

pub fn close_after(_window: OverlayWindow, _seconds: u64) {}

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

pub fn tray_add(
    _window: OverlayWindow,
    _labels: TrayLabels,
    _visible: bool,
    _click_through: bool,
    _handler: Box<dyn Fn(TrayCommand) + Send + Sync>,
) {
}

pub fn tray_set_state(_visible: bool, _click_through: bool) {}

pub fn tray_remove(_window: OverlayWindow) {}

pub fn tray_set_labels(_window: OverlayWindow, _labels: TrayLabels) {}
