use gpui_kit::{Rgba, WindowAppearance, assets::IconName, rgb, rgba};

use crate::controls::Lang;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Self::System => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::System => IconName::Monitor,
            Self::Light => IconName::Sun,
            Self::Dark => IconName::Moon,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        lang.text(match self {
            Self::System => ["Theme: Follow system", "主题：跟随系统", "主題：跟隨系統"],
            Self::Light => ["Theme: Light", "主题：浅色", "主題：淺色"],
            Self::Dark => ["Theme: Dark", "主题：深色", "主題：深色"],
        })
    }

    pub fn hint(self, lang: Lang) -> &'static str {
        lang.text(match self.next() {
            Self::System => [
                "Click to follow system",
                "点击切换为跟随系统",
                "點擊切換為跟隨系統",
            ],
            Self::Light => [
                "Click to use light theme",
                "点击切换为浅色",
                "點擊切換為淺色",
            ],
            Self::Dark => [
                "Click to use dark theme",
                "点击切换为深色",
                "點擊切換為深色",
            ],
        })
    }
}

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
    pub fn for_setting(mode: &str, system: WindowAppearance) -> Self {
        Self::for_window(match ThemeMode::parse(mode) {
            ThemeMode::System => system,
            ThemeMode::Light => WindowAppearance::Light,
            ThemeMode::Dark => WindowAppearance::Dark,
        })
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_cycle_has_three_states_and_returns_to_system() {
        let mode = ThemeMode::parse("auto");
        assert_eq!(mode.next().setting(), "light");
        assert_eq!(mode.next().next().setting(), "dark");
        assert_eq!(mode.next().next().next(), mode);
        assert_eq!(ThemeMode::parse("invalid"), ThemeMode::System);
    }

    #[test]
    fn explicit_modes_override_appearance_and_auto_follows_it() {
        let light = Theme::for_window(WindowAppearance::Light);
        let dark = Theme::for_window(WindowAppearance::Dark);
        for appearance in [
            WindowAppearance::Light,
            WindowAppearance::Dark,
            WindowAppearance::VibrantDark,
        ] {
            assert_eq!(Theme::for_setting("light", appearance).paper, light.paper);
            assert_eq!(Theme::for_setting("dark", appearance).paper, dark.paper);
        }
        assert_eq!(
            Theme::for_setting("auto", WindowAppearance::Light).paper,
            light.paper
        );
        assert_eq!(
            Theme::for_setting("auto", WindowAppearance::Dark).paper,
            dark.paper
        );
    }
}
