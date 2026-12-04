use gpui_kit::{Rgba, WindowAppearance, rgb, rgba};

#[derive(Clone, Copy)]
pub struct Theme {
    pub paper: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub control: Rgba,
    pub hover: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub off: Rgba,
    pub danger: Rgba,
}

impl Theme {
    pub fn for_window(appearance: WindowAppearance) -> Self {
        if matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ) {
            Self {
                paper: rgb(0x24231f),
                ink: rgb(0xf7f3ea),
                muted: rgb(0xc3baab),
                line: rgb(0x46423b),
                control: rgb(0x32312c),
                hover: rgb(0x403d36),
                accent: rgb(0xf2b25c),
                accent_soft: rgb(0x685237),
                off: rgb(0x625e55),
                danger: rgb(0xffa896),
            }
        } else {
            Self {
                paper: rgb(0xfcf8ee),
                ink: rgb(0x191917),
                muted: rgb(0x7c766a),
                line: rgba(0x1919171a),
                control: rgb(0xffffff),
                hover: rgba(0x1919170c),
                accent: rgb(0xf2b25c),
                accent_soft: rgb(0xf8d9a8),
                off: rgba(0x19191729),
                danger: rgb(0xc4553f),
            }
        }
    }
}
