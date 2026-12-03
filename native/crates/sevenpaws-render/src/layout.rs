//! Keyboard layouts: 65%, 98-key and 104-key, as pure data.
//!
//! Every key is placed in keyboard units; the same table drives the rendered
//! caps, the hit regions and the paw targets.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::scene::KeyDef;

pub const KB_UNIT: f64 = 0.18;
pub const KB_Z0: f64 = 0.92;
pub const DESK_DX: f64 = 0.2825;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutId {
    #[default]
    K65,
    K98,
    K104,
}

impl LayoutId {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "65" => Some(Self::K65),
            "98" => Some(Self::K98),
            "104" => Some(Self::K104),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::K65 => "65",
            Self::K98 => "98",
            Self::K104 => "104",
        }
    }

    /// (units across, rows tall) of the keyboard island.
    pub fn size(self) -> (f64, f64) {
        match self {
            Self::K65 => (15.0, 5.0),
            Self::K98 => (19.6, 6.25),
            Self::K104 => (22.7, 6.25),
        }
    }

    pub fn keys(self) -> &'static [KeyDef] {
        match self {
            Self::K65 => KEYS_65.get_or_init(|| {
                let mut specs = Vec::new();
                for (row, keys) in ROWS_65.iter().enumerate() {
                    let mut u = 0.0;
                    for (code, width) in *keys {
                        specs.push(RowSpec::plain(code, u, row as f64, *width));
                        u += width;
                    }
                }
                place(&specs, self)
            }),
            Self::K98 => KEYS_98.get_or_init(|| place(KEYS_98_SPEC, self)),
            Self::K104 => KEYS_104.get_or_init(|| place(KEYS_104_SPEC, self)),
        }
    }

    pub fn key_index(self, code: &str) -> Option<usize> {
        self.keys().iter().position(|key| key.code == code)
    }

    pub fn base_center_x(self) -> f64 {
        DESK_DX + (7.5 - self.size().0 / 2.0) * KB_UNIT
    }

    pub fn key_x(self, x: f64, left_mouse: bool) -> f64 {
        if left_mouse {
            x - 2.0 * self.base_center_x()
        } else {
            x
        }
    }

    pub fn base_z(self) -> f64 {
        KB_Z0 + self.size().1 / 2.0 * KB_UNIT
    }

    /// World position of the mouse, left of the keyboard island.
    pub fn mouse_x(self) -> f64 {
        self.base_center_x() - self.size().0 / 2.0 * KB_UNIT - 0.445
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Accent {
    Plain,
    Mod,
    Hot,
}

struct RowSpec {
    code: &'static str,
    u_start: f64,
    row_y: f64,
    u_width: f64,
    row_span: f64,
    accent: Option<Accent>,
}

impl RowSpec {
    const fn plain(code: &'static str, x: f64, y: f64, w: f64) -> Self {
        Self {
            code,
            u_start: x,
            row_y: y,
            u_width: w,
            row_span: 1.0,
            accent: None,
        }
    }

    const fn acc(code: &'static str, x: f64, y: f64, w: f64, accent: Accent) -> Self {
        Self {
            code,
            u_start: x,
            row_y: y,
            u_width: w,
            row_span: 1.0,
            accent: Some(accent),
        }
    }

    const fn span(code: &'static str, x: f64, y: f64, w: f64, span: f64) -> Self {
        Self {
            code,
            u_start: x,
            row_y: y,
            u_width: w,
            row_span: span,
            accent: None,
        }
    }

    const fn acc_span(
        code: &'static str,
        x: f64,
        y: f64,
        w: f64,
        accent: Accent,
        span: f64,
    ) -> Self {
        Self {
            code,
            u_start: x,
            row_y: y,
            u_width: w,
            row_span: span,
            accent: Some(accent),
        }
    }
}

fn place(specs: &[RowSpec], layout: LayoutId) -> Vec<KeyDef> {
    let (_, total_rows) = layout.size();
    specs
        .iter()
        .map(|spec| KeyDef {
            code: spec.code,
            label: key_label(layout, spec.code),
            wx: DESK_DX + (7.5 - (spec.u_start + spec.u_width / 2.0)) * KB_UNIT,
            wz: KB_Z0 + (total_rows - (spec.row_y + spec.row_span / 2.0)) * KB_UNIT,
            width: spec.u_width,
            span: spec.row_span,
            base: key_colour(spec.code, spec.u_width, spec.accent),
        })
        .collect()
}

fn key_label(layout: LayoutId, code: &'static str) -> &'static str {
    let compact = layout == LayoutId::K65;
    match code {
        "Escape" => "Esc",
        "Backquote" => "`",
        "Minus" | "NumpadSubtract" => "-",
        "Equal" => "=",
        "Backspace" => "⌫",
        "Tab" => "⇥",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "CapsLock" => "⇪",
        "Semicolon" => ";",
        "Quote" => "'",
        "Enter" => "⏎",
        "ShiftLeft" | "ShiftRight" => "⇧",
        "Comma" => ",",
        "Period" | "NumpadDecimal" => ".",
        "Slash" | "NumpadDivide" => "/",
        "ControlLeft" | "ControlRight" => {
            if compact {
                "⌃"
            } else {
                "Ctrl"
            }
        }
        "MetaLeft" | "MetaRight" => {
            if compact {
                "⌘"
            } else {
                "Win"
            }
        }
        "AltLeft" | "AltRight" => {
            if compact {
                "⌥"
            } else {
                "Alt"
            }
        }
        "Space" => {
            if compact {
                "space"
            } else {
                "␣"
            }
        }
        "PrintScreen" => "Prt",
        "ScrollLock" => "Scr",
        "Pause" => "Pau",
        "Insert" => "Ins",
        "Delete" => "Del",
        "Home" => "Hm",
        "PageUp" => {
            if layout == LayoutId::K98 {
                "PgUp"
            } else {
                "PU"
            }
        }
        "PageDown" => {
            if layout == LayoutId::K98 {
                "PgDn"
            } else {
                "PD"
            }
        }
        "ContextMenu" => "▤",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "NumLock" => "Num",
        "NumpadMultiply" => "*",
        "NumpadAdd" => "+",
        "NumpadEnter" => "↵",
        _ => code
            .strip_prefix("Key")
            .or_else(|| code.strip_prefix("Digit"))
            .or_else(|| code.strip_prefix("Numpad"))
            .unwrap_or(code),
    }
}

fn key_colour(code: &str, width: f64, accent: Option<Accent>) -> [f32; 3] {
    const PLAIN: [f32; 3] = [0.984, 0.984, 0.953];
    const MOD: [f32; 3] = [0.890, 0.874, 0.808];
    const HOT: [f32; 3] = [0.949, 0.698, 0.361];
    match accent {
        Some(Accent::Plain) => PLAIN,
        Some(Accent::Mod) => MOD,
        Some(Accent::Hot) => HOT,
        None => {
            if code == "Enter" || code == "Backquote" {
                HOT
            } else if (width > 1.0 && code != "Space")
                || code.starts_with("Alt")
                || code.starts_with("Meta")
                || code.starts_with("Control")
            {
                MOD
            } else {
                PLAIN
            }
        }
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);
static LEFT_MOUSE: AtomicBool = AtomicBool::new(false);

pub fn set_left_mouse(left_mouse: bool) {
    LEFT_MOUSE.store(left_mouse, Ordering::Relaxed);
}

pub fn left_mouse() -> bool {
    LEFT_MOUSE.load(Ordering::Relaxed)
}

pub fn desk_direction() -> f64 {
    if left_mouse() { -1.0 } else { 1.0 }
}

/// Selects the layout the scene renders. Rebuilding the scene afterwards is
/// the caller's job.
pub fn set_active(layout: LayoutId) {
    let value = match layout {
        LayoutId::K65 => 0,
        LayoutId::K98 => 1,
        LayoutId::K104 => 2,
    };
    ACTIVE.store(value, Ordering::Relaxed);
}

pub fn active() -> LayoutId {
    match ACTIVE.load(Ordering::Relaxed) {
        1 => LayoutId::K98,
        2 => LayoutId::K104,
        _ => LayoutId::K65,
    }
}

static KEYS_65: OnceLock<Vec<KeyDef>> = OnceLock::new();
static KEYS_98: OnceLock<Vec<KeyDef>> = OnceLock::new();
static KEYS_104: OnceLock<Vec<KeyDef>> = OnceLock::new();

const ROWS_65: [&[(&str, f64)]; 5] = [
    &[
        ("Backquote", 1.0),
        ("Digit1", 1.0),
        ("Digit2", 1.0),
        ("Digit3", 1.0),
        ("Digit4", 1.0),
        ("Digit5", 1.0),
        ("Digit6", 1.0),
        ("Digit7", 1.0),
        ("Digit8", 1.0),
        ("Digit9", 1.0),
        ("Digit0", 1.0),
        ("Minus", 1.0),
        ("Equal", 1.0),
        ("Backspace", 2.0),
    ],
    &[
        ("Tab", 1.5),
        ("KeyQ", 1.0),
        ("KeyW", 1.0),
        ("KeyE", 1.0),
        ("KeyR", 1.0),
        ("KeyT", 1.0),
        ("KeyY", 1.0),
        ("KeyU", 1.0),
        ("KeyI", 1.0),
        ("KeyO", 1.0),
        ("KeyP", 1.0),
        ("BracketLeft", 1.0),
        ("BracketRight", 1.0),
        ("Backslash", 1.5),
    ],
    &[
        ("CapsLock", 1.75),
        ("KeyA", 1.0),
        ("KeyS", 1.0),
        ("KeyD", 1.0),
        ("KeyF", 1.0),
        ("KeyG", 1.0),
        ("KeyH", 1.0),
        ("KeyJ", 1.0),
        ("KeyK", 1.0),
        ("KeyL", 1.0),
        ("Semicolon", 1.0),
        ("Quote", 1.0),
        ("Enter", 2.25),
    ],
    &[
        ("ShiftLeft", 2.25),
        ("KeyZ", 1.0),
        ("KeyX", 1.0),
        ("KeyC", 1.0),
        ("KeyV", 1.0),
        ("KeyB", 1.0),
        ("KeyN", 1.0),
        ("KeyM", 1.0),
        ("Comma", 1.0),
        ("Period", 1.0),
        ("Slash", 1.0),
        ("ShiftRight", 2.75),
    ],
    &[
        ("ControlLeft", 1.25),
        ("AltLeft", 1.25),
        ("MetaLeft", 1.25),
        ("Space", 7.5),
        ("MetaRight", 1.25),
        ("AltRight", 1.25),
        ("ControlRight", 1.25),
    ],
];

// ---- 104-key ----

const NAV_X: f64 = 15.35;
const NUM_X: f64 = 18.7;

const KEYS_104_SPEC: &[RowSpec] = &[
    RowSpec::acc("Escape", 0.0, 0.0, 1.0, Accent::Hot),
    RowSpec::plain("F1", 2.0, 0.0, 1.0),
    RowSpec::plain("F2", 3.0, 0.0, 1.0),
    RowSpec::plain("F3", 4.0, 0.0, 1.0),
    RowSpec::plain("F4", 5.0, 0.0, 1.0),
    RowSpec::plain("F5", 6.5, 0.0, 1.0),
    RowSpec::plain("F6", 7.5, 0.0, 1.0),
    RowSpec::plain("F7", 8.5, 0.0, 1.0),
    RowSpec::plain("F8", 9.5, 0.0, 1.0),
    RowSpec::plain("F9", 11.0, 0.0, 1.0),
    RowSpec::plain("F10", 12.0, 0.0, 1.0),
    RowSpec::plain("F11", 13.0, 0.0, 1.0),
    RowSpec::plain("F12", 14.0, 0.0, 1.0),
    RowSpec::acc("PrintScreen", NAV_X, 0.0, 1.0, Accent::Mod),
    RowSpec::acc("ScrollLock", NAV_X + 1.0, 0.0, 1.0, Accent::Mod),
    RowSpec::acc("Pause", NAV_X + 2.0, 0.0, 1.0, Accent::Mod),
    RowSpec::acc("Backquote", 0.0, 1.25, 1.0, Accent::Plain),
    RowSpec::plain("Digit1", 1.0, 1.25, 1.0),
    RowSpec::plain("Digit2", 2.0, 1.25, 1.0),
    RowSpec::plain("Digit3", 3.0, 1.25, 1.0),
    RowSpec::plain("Digit4", 4.0, 1.25, 1.0),
    RowSpec::plain("Digit5", 5.0, 1.25, 1.0),
    RowSpec::plain("Digit6", 6.0, 1.25, 1.0),
    RowSpec::plain("Digit7", 7.0, 1.25, 1.0),
    RowSpec::plain("Digit8", 8.0, 1.25, 1.0),
    RowSpec::plain("Digit9", 9.0, 1.25, 1.0),
    RowSpec::plain("Digit0", 10.0, 1.25, 1.0),
    RowSpec::plain("Minus", 11.0, 1.25, 1.0),
    RowSpec::plain("Equal", 12.0, 1.25, 1.0),
    RowSpec::plain("Backspace", 13.0, 1.25, 2.0),
    RowSpec::acc("Insert", NAV_X, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("Home", NAV_X + 1.0, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("PageUp", NAV_X + 2.0, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("NumLock", NUM_X, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("NumpadDivide", NUM_X + 1.0, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("NumpadMultiply", NUM_X + 2.0, 1.25, 1.0, Accent::Mod),
    RowSpec::acc("NumpadSubtract", NUM_X + 3.0, 1.25, 1.0, Accent::Mod),
    RowSpec::plain("Tab", 0.0, 2.25, 1.5),
    RowSpec::plain("KeyQ", 1.5, 2.25, 1.0),
    RowSpec::plain("KeyW", 2.5, 2.25, 1.0),
    RowSpec::plain("KeyE", 3.5, 2.25, 1.0),
    RowSpec::plain("KeyR", 4.5, 2.25, 1.0),
    RowSpec::plain("KeyT", 5.5, 2.25, 1.0),
    RowSpec::plain("KeyY", 6.5, 2.25, 1.0),
    RowSpec::plain("KeyU", 7.5, 2.25, 1.0),
    RowSpec::plain("KeyI", 8.5, 2.25, 1.0),
    RowSpec::plain("KeyO", 9.5, 2.25, 1.0),
    RowSpec::plain("KeyP", 10.5, 2.25, 1.0),
    RowSpec::plain("BracketLeft", 11.5, 2.25, 1.0),
    RowSpec::plain("BracketRight", 12.5, 2.25, 1.0),
    RowSpec::plain("Backslash", 13.5, 2.25, 1.5),
    RowSpec::acc("Delete", NAV_X, 2.25, 1.0, Accent::Mod),
    RowSpec::acc("End", NAV_X + 1.0, 2.25, 1.0, Accent::Mod),
    RowSpec::acc("PageDown", NAV_X + 2.0, 2.25, 1.0, Accent::Mod),
    RowSpec::plain("Numpad7", NUM_X, 2.25, 1.0),
    RowSpec::plain("Numpad8", NUM_X + 1.0, 2.25, 1.0),
    RowSpec::plain("Numpad9", NUM_X + 2.0, 2.25, 1.0),
    RowSpec::acc_span("NumpadAdd", NUM_X + 3.0, 2.25, 1.0, Accent::Mod, 2.0),
    RowSpec::plain("CapsLock", 0.0, 3.25, 1.75),
    RowSpec::plain("KeyA", 1.75, 3.25, 1.0),
    RowSpec::plain("KeyS", 2.75, 3.25, 1.0),
    RowSpec::plain("KeyD", 3.75, 3.25, 1.0),
    RowSpec::plain("KeyF", 4.75, 3.25, 1.0),
    RowSpec::plain("KeyG", 5.75, 3.25, 1.0),
    RowSpec::plain("KeyH", 6.75, 3.25, 1.0),
    RowSpec::plain("KeyJ", 7.75, 3.25, 1.0),
    RowSpec::plain("KeyK", 8.75, 3.25, 1.0),
    RowSpec::plain("KeyL", 9.75, 3.25, 1.0),
    RowSpec::plain("Semicolon", 10.75, 3.25, 1.0),
    RowSpec::plain("Quote", 11.75, 3.25, 1.0),
    RowSpec::acc("Enter", 12.75, 3.25, 2.25, Accent::Hot),
    RowSpec::plain("Numpad4", NUM_X, 3.25, 1.0),
    RowSpec::plain("Numpad5", NUM_X + 1.0, 3.25, 1.0),
    RowSpec::plain("Numpad6", NUM_X + 2.0, 3.25, 1.0),
    RowSpec::plain("ShiftLeft", 0.0, 4.25, 2.25),
    RowSpec::plain("KeyZ", 2.25, 4.25, 1.0),
    RowSpec::plain("KeyX", 3.25, 4.25, 1.0),
    RowSpec::plain("KeyC", 4.25, 4.25, 1.0),
    RowSpec::plain("KeyV", 5.25, 4.25, 1.0),
    RowSpec::plain("KeyB", 6.25, 4.25, 1.0),
    RowSpec::plain("KeyN", 7.25, 4.25, 1.0),
    RowSpec::plain("KeyM", 8.25, 4.25, 1.0),
    RowSpec::plain("Comma", 9.25, 4.25, 1.0),
    RowSpec::plain("Period", 10.25, 4.25, 1.0),
    RowSpec::plain("Slash", 11.25, 4.25, 1.0),
    RowSpec::plain("ShiftRight", 12.25, 4.25, 2.75),
    RowSpec::acc("ArrowUp", NAV_X + 1.0, 4.25, 1.0, Accent::Mod),
    RowSpec::plain("Numpad1", NUM_X, 4.25, 1.0),
    RowSpec::plain("Numpad2", NUM_X + 1.0, 4.25, 1.0),
    RowSpec::plain("Numpad3", NUM_X + 2.0, 4.25, 1.0),
    RowSpec::acc_span("NumpadEnter", NUM_X + 3.0, 4.25, 1.0, Accent::Hot, 2.0),
    RowSpec::plain("ControlLeft", 0.0, 5.25, 1.25),
    RowSpec::plain("MetaLeft", 1.25, 5.25, 1.25),
    RowSpec::plain("AltLeft", 2.5, 5.25, 1.25),
    RowSpec::acc("Space", 3.75, 5.25, 6.25, Accent::Plain),
    RowSpec::plain("AltRight", 10.0, 5.25, 1.25),
    RowSpec::plain("MetaRight", 11.25, 5.25, 1.25),
    RowSpec::plain("ContextMenu", 12.5, 5.25, 1.25),
    RowSpec::plain("ControlRight", 13.75, 5.25, 1.25),
    RowSpec::acc("ArrowLeft", NAV_X, 5.25, 1.0, Accent::Mod),
    RowSpec::acc("ArrowDown", NAV_X + 1.0, 5.25, 1.0, Accent::Mod),
    RowSpec::acc("ArrowRight", NAV_X + 2.0, 5.25, 1.0, Accent::Mod),
    RowSpec::plain("Numpad0", NUM_X, 5.25, 2.0),
    RowSpec::plain("NumpadDecimal", NUM_X + 2.0, 5.25, 1.0),
];

// ---- 98-key ----

const KEYS_98_SPEC: &[RowSpec] = &[
    RowSpec::acc("Escape", 0.0, 0.0, 1.0, Accent::Hot),
    RowSpec::plain("F1", 1.0, 0.0, 1.0),
    RowSpec::plain("F2", 2.0, 0.0, 1.0),
    RowSpec::plain("F3", 3.0, 0.0, 1.0),
    RowSpec::plain("F4", 4.0, 0.0, 1.0),
    RowSpec::plain("F5", 5.0, 0.0, 1.0),
    RowSpec::plain("F6", 6.0, 0.0, 1.0),
    RowSpec::plain("F7", 7.0, 0.0, 1.0),
    RowSpec::plain("F8", 8.0, 0.0, 1.0),
    RowSpec::plain("F9", 9.0, 0.0, 1.0),
    RowSpec::plain("F10", 10.0, 0.0, 1.0),
    RowSpec::plain("F11", 11.0, 0.0, 1.0),
    RowSpec::plain("F12", 12.0, 0.0, 1.0),
    RowSpec::acc("Backquote", 0.0, 1.25, 1.0, Accent::Plain),
    RowSpec::plain("Digit1", 1.0, 1.25, 1.0),
    RowSpec::plain("Digit2", 2.0, 1.25, 1.0),
    RowSpec::plain("Digit3", 3.0, 1.25, 1.0),
    RowSpec::plain("Digit4", 4.0, 1.25, 1.0),
    RowSpec::plain("Digit5", 5.0, 1.25, 1.0),
    RowSpec::plain("Digit6", 6.0, 1.25, 1.0),
    RowSpec::plain("Digit7", 7.0, 1.25, 1.0),
    RowSpec::plain("Digit8", 8.0, 1.25, 1.0),
    RowSpec::plain("Digit9", 9.0, 1.25, 1.0),
    RowSpec::plain("Digit0", 10.0, 1.25, 1.0),
    RowSpec::plain("Minus", 11.0, 1.25, 1.0),
    RowSpec::plain("Equal", 12.0, 1.25, 1.0),
    RowSpec::plain("Backspace", 13.0, 1.25, 2.0),
    RowSpec::plain("Tab", 0.0, 2.25, 1.5),
    RowSpec::plain("KeyQ", 1.5, 2.25, 1.0),
    RowSpec::plain("KeyW", 2.5, 2.25, 1.0),
    RowSpec::plain("KeyE", 3.5, 2.25, 1.0),
    RowSpec::plain("KeyR", 4.5, 2.25, 1.0),
    RowSpec::plain("KeyT", 5.5, 2.25, 1.0),
    RowSpec::plain("KeyY", 6.5, 2.25, 1.0),
    RowSpec::plain("KeyU", 7.5, 2.25, 1.0),
    RowSpec::plain("KeyI", 8.5, 2.25, 1.0),
    RowSpec::plain("KeyO", 9.5, 2.25, 1.0),
    RowSpec::plain("KeyP", 10.5, 2.25, 1.0),
    RowSpec::plain("BracketLeft", 11.5, 2.25, 1.0),
    RowSpec::plain("BracketRight", 12.5, 2.25, 1.0),
    RowSpec::plain("Backslash", 13.5, 2.25, 1.5),
    RowSpec::plain("CapsLock", 0.0, 3.25, 1.75),
    RowSpec::plain("KeyA", 1.75, 3.25, 1.0),
    RowSpec::plain("KeyS", 2.75, 3.25, 1.0),
    RowSpec::plain("KeyD", 3.75, 3.25, 1.0),
    RowSpec::plain("KeyF", 4.75, 3.25, 1.0),
    RowSpec::plain("KeyG", 5.75, 3.25, 1.0),
    RowSpec::plain("KeyH", 6.75, 3.25, 1.0),
    RowSpec::plain("KeyJ", 7.75, 3.25, 1.0),
    RowSpec::plain("KeyK", 8.75, 3.25, 1.0),
    RowSpec::plain("KeyL", 9.75, 3.25, 1.0),
    RowSpec::plain("Semicolon", 10.75, 3.25, 1.0),
    RowSpec::plain("Quote", 11.75, 3.25, 1.0),
    RowSpec::acc("Enter", 12.75, 3.25, 2.25, Accent::Hot),
    RowSpec::plain("ShiftLeft", 0.0, 4.25, 2.25),
    RowSpec::plain("KeyZ", 2.25, 4.25, 1.0),
    RowSpec::plain("KeyX", 3.25, 4.25, 1.0),
    RowSpec::plain("KeyC", 4.25, 4.25, 1.0),
    RowSpec::plain("KeyV", 5.25, 4.25, 1.0),
    RowSpec::plain("KeyB", 6.25, 4.25, 1.0),
    RowSpec::plain("KeyN", 7.25, 4.25, 1.0),
    RowSpec::plain("KeyM", 8.25, 4.25, 1.0),
    RowSpec::plain("Comma", 9.25, 4.25, 1.0),
    RowSpec::plain("Period", 10.25, 4.25, 1.0),
    RowSpec::plain("Slash", 11.25, 4.25, 1.0),
    RowSpec::plain("ShiftRight", 12.25, 4.25, 1.75),
    RowSpec::plain("ControlLeft", 0.0, 5.25, 1.25),
    RowSpec::plain("MetaLeft", 1.25, 5.25, 1.25),
    RowSpec::plain("AltLeft", 2.5, 5.25, 1.25),
    RowSpec::plain("Space", 3.75, 5.25, 6.0),
    RowSpec::plain("AltRight", 9.75, 5.25, 1.25),
    RowSpec::plain("Fn", 11.0, 5.25, 1.25),
    RowSpec::plain("ControlRight", 12.25, 5.25, 0.6),
    RowSpec::span("ArrowUp", 14.1, 4.37, 0.85, 0.9),
    RowSpec::span("ArrowLeft", 13.2, 5.42, 0.85, 0.8),
    RowSpec::span("ArrowDown", 14.1, 5.42, 0.85, 0.8),
    RowSpec::span("ArrowRight", 15.0, 5.42, 0.9, 0.8),
    RowSpec::span("Delete", 15.6, 0.0, 1.0, 0.9),
    RowSpec::span("Insert", 16.6, 0.0, 1.0, 0.9),
    RowSpec::span("PageUp", 17.6, 0.0, 1.0, 0.9),
    RowSpec::span("PageDown", 18.6, 0.0, 1.0, 0.9),
    RowSpec::plain("NumLock", 15.6, 1.25, 1.0),
    RowSpec::plain("NumpadDivide", 16.6, 1.25, 1.0),
    RowSpec::plain("NumpadMultiply", 17.6, 1.25, 1.0),
    RowSpec::plain("NumpadSubtract", 18.6, 1.25, 1.0),
    RowSpec::plain("Numpad7", 15.6, 2.25, 1.0),
    RowSpec::plain("Numpad8", 16.6, 2.25, 1.0),
    RowSpec::plain("Numpad9", 17.6, 2.25, 1.0),
    RowSpec::acc_span("NumpadAdd", 18.6, 2.25, 1.0, Accent::Mod, 2.0),
    RowSpec::plain("Numpad4", 15.6, 3.25, 1.0),
    RowSpec::plain("Numpad5", 16.6, 3.25, 1.0),
    RowSpec::plain("Numpad6", 17.6, 3.25, 1.0),
    RowSpec::plain("Numpad1", 15.6, 4.25, 1.0),
    RowSpec::plain("Numpad2", 16.6, 4.25, 1.0),
    RowSpec::plain("Numpad3", 17.6, 4.25, 1.0),
    RowSpec::acc_span("NumpadEnter", 18.6, 4.25, 1.0, Accent::Hot, 2.0),
    RowSpec::plain("Numpad0", 16.6, 5.25, 1.0),
    RowSpec::plain("NumpadDecimal", 17.6, 5.25, 1.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_labels_follow_the_layout() {
        fn label(layout: LayoutId, code: &str) -> &'static str {
            layout.keys()[layout.key_index(code).unwrap()].label
        }
        for layout in [LayoutId::K65, LayoutId::K98, LayoutId::K104] {
            assert_eq!(label(layout, "KeyA"), "A");
            assert_eq!(label(layout, "Digit8"), "8");
            assert_eq!(label(layout, "Backslash"), "\\");
            assert_eq!(label(layout, "Backspace"), "⌫");
            assert!(
                layout
                    .keys()
                    .iter()
                    .all(|key| !key.label.is_empty() && key.label.chars().count() <= 5)
            );
        }
        assert_eq!(label(LayoutId::K65, "Space"), "space");
        assert_eq!(label(LayoutId::K65, "ControlLeft"), "⌃");
        assert_eq!(label(LayoutId::K98, "Space"), "␣");
        assert_eq!(label(LayoutId::K98, "PageUp"), "PgUp");
        assert_eq!(label(LayoutId::K104, "PageUp"), "PU");
        assert_eq!(label(LayoutId::K104, "NumpadEnter"), "↵");
    }

    #[test]
    fn left_mouse_moves_the_keyboard_without_mirroring_keys() {
        for layout in [LayoutId::K65, LayoutId::K98, LayoutId::K104] {
            assert_eq!(
                layout.key_x(layout.base_center_x(), true),
                -layout.base_center_x()
            );
            for pair in layout.keys().windows(2) {
                let [a, b] = [pair[0].wx, pair[1].wx];
                assert!((layout.key_x(a, true) - layout.key_x(b, true) - (a - b)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn each_layout_has_the_expected_key_count() {
        assert_eq!(LayoutId::K65.keys().len(), 60);
        assert_eq!(LayoutId::K98.keys().len(), 98, "98-key board");
        assert_eq!(LayoutId::K104.keys().len(), 104);
    }

    #[test]
    fn key_codes_are_unique_per_layout() {
        for layout in [LayoutId::K65, LayoutId::K98, LayoutId::K104] {
            let mut codes: Vec<&str> = layout.keys().iter().map(|k| k.code).collect();
            let total = codes.len();
            codes.sort_unstable();
            codes.dedup();
            assert_eq!(codes.len(), total, "duplicate key in {}", layout.id());
        }
    }

    #[test]
    fn layouts_get_wider_with_more_keys() {
        assert!(LayoutId::K65.size().0 < LayoutId::K98.size().0);
        assert!(LayoutId::K98.size().0 < LayoutId::K104.size().0);
    }

    #[test]
    fn every_space_key_exists() {
        for layout in [LayoutId::K65, LayoutId::K98, LayoutId::K104] {
            assert!(layout.key_index("Space").is_some());
            assert!(layout.key_index("Enter").is_some());
        }
    }
}
