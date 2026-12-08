use sevenpaws_config::{
    AppSettings, CAPTURE_BACKGROUNDS, COAT_IDS, capture_background_color, ui_language,
};

#[derive(Clone, Copy)]
pub struct Lang(usize);

impl Lang {
    pub fn for_settings(s: &AppSettings) -> Self {
        Self(match ui_language(&s.language) {
            "zh-CN" => 1,
            "zh-TW" => 2,
            _ => 0,
        })
    }

    pub fn text(self, words: [&'static str; 3]) -> &'static str {
        words[self.0]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Coat,
    Language,
    Layout,
    Sleep,
    CaptureBackground,
    Pattern,
    McpClient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice<'a> {
    Coat(&'a str),
    Language(&'a str),
    Layout(&'a str),
    Sleep(u32),
    CaptureBackground(&'a str),
    Custom(usize),
    Pattern(&'a str),
    McpClient(usize),
}

impl Menu {
    pub const COUNT: usize = Self::McpClient as usize + 1;

    pub fn label(self, lang: Lang) -> &'static str {
        lang.text(match self {
            Self::Coat => ["Appearance", "外观", "外觀"],
            Self::Language => ["Language", "语言", "語言"],
            Self::Layout => ["Keyboard", "键盘", "鍵盤"],
            Self::Sleep => ["Sleep after", "多久睡着", "多久睡著"],
            Self::CaptureBackground => ["Key color", "抠像背景", "去背背景"],
            Self::Pattern => ["Pattern", "花纹", "花紋"],
            Self::McpClient => ["AI client", "AI 客户端", "AI 用戶端"],
        })
    }

    pub fn options(self) -> Vec<Choice<'static>> {
        match self {
            Self::Coat => COAT_IDS.into_iter().map(Choice::Coat).collect(),
            Self::Language => ["auto", "en", "zh-CN", "zh-TW"]
                .map(Choice::Language)
                .into(),
            Self::Layout => ["65", "98", "104"].map(Choice::Layout).into(),
            Self::Sleep => [1, 3, 5, 10, 30, 0].map(Choice::Sleep).into(),
            Self::CaptureBackground => CAPTURE_BACKGROUNDS
                .map(|(id, _)| Choice::CaptureBackground(id))
                .into(),
            Self::Pattern => sevenpaws_config::cats::PATTERNS
                .into_iter()
                .map(Choice::Pattern)
                .collect(),
            Self::McpClient => (0..crate::mcp_config::CLIENTS.len())
                .map(Choice::McpClient)
                .collect(),
        }
    }

    pub fn current(self, s: &AppSettings) -> Choice<'_> {
        match self {
            Self::Coat => Choice::Coat(&s.coat),
            Self::Language => Choice::Language(&s.language),
            Self::Layout => Choice::Layout(&s.keyboard_layout),
            Self::Sleep => Choice::Sleep(s.sleep_minutes),
            Self::CaptureBackground => Choice::CaptureBackground(&s.capture_background),
            Self::Pattern => Choice::Pattern("bicolor"),
            Self::McpClient => Choice::McpClient(0),
        }
    }
}

impl Choice<'_> {
    pub fn set(self, s: &mut AppSettings) {
        match self {
            Self::Coat(id) => s.coat = id.into(),
            Self::Language(id) => s.language = id.into(),
            Self::Layout(id) => s.keyboard_layout = id.into(),
            Self::Sleep(minutes) => s.sleep_minutes = minutes,
            Self::CaptureBackground(id) => s.capture_background = id.into(),
            Self::Custom(_) | Self::Pattern(_) | Self::McpClient(_) => unreachable!(),
        }
    }

    pub fn label(self, lang: Lang) -> String {
        match self {
            Self::Coat(id) => coat(id).map(|(names, _)| lang.text(names)).unwrap_or(id),
            Self::Language(id) => match id {
                "auto" => lang.text(["Follow system", "跟随系统", "跟隨系統"]),
                "en" => "English",
                "zh-CN" => "简体中文",
                "zh-TW" => "繁體中文",
                _ => id,
            },
            Self::Layout(id) => match id {
                "65" => lang.text(["65% compact", "65% 紧凑", "65% 緊湊"]),
                "98" => lang.text(["98-key compact", "98 键紧凑", "98 鍵緊湊"]),
                "104" => lang.text(["104-key full", "104 键全尺寸", "104 鍵全尺寸"]),
                _ => id,
            },
            Self::Custom(_) => lang.text(["Custom cat", "自定义猫", "自訂貓"]),
            Self::McpClient(index) => crate::mcp_config::CLIENTS[index].name,
            Self::Pattern(id) => match id {
                "solid" => lang.text(["Solid", "纯色", "純色"]),
                "bicolor" => lang.text(["Bicolor", "双色", "雙色"]),
                "tabby" => lang.text(["Tabby", "虎斑", "虎斑"]),
                _ => lang.text(["Calico", "三花", "三花"]),
            },
            Self::Sleep(0) => lang.text(["Never", "不睡", "不睡"]),
            Self::Sleep(n) => return format!("{n} {}", lang.text(["min", "分钟", "分鐘"])),
            Self::CaptureBackground(id) => match id {
                "blue" => lang.text(["Blue screen", "蓝幕", "藍幕"]),
                "magenta" => lang.text(["Magenta screen", "品红幕", "洋紅幕"]),
                _ => lang.text(["Green screen", "绿幕", "綠幕"]),
            },
        }
        .into()
    }

    pub fn swatch(self) -> Option<u32> {
        match self {
            Self::Coat(id) => coat(id).map(|(_, color)| color),
            Self::CaptureBackground(id) => Some(capture_background_color(id)),
            _ => None,
        }
    }
}

fn coat(id: &str) -> Option<([&'static str; 3], u32)> {
    Some(match id {
        "tuxedo" => (["Tuxedo", "奶牛猫", "乳牛貓"], 0x161616),
        "orange" => (["Orange tabby", "橘猫", "橘貓"], 0xe9973f),
        "tabby" => (["Tabby", "狸花猫", "狸花貓"], 0xa08a6c),
        "calico" => (["Calico", "三花猫", "三花貓"], 0xe7b384),
        "siamese" => (["Siamese", "暹罗猫", "暹羅貓"], 0xe2d6c0),
        "black" => (["Black", "黑猫", "黑貓"], 0x101010),
        "white" => (["White", "白猫", "白貓"], 0xf8f6ef),
        "blue" => (["Blue-gray", "蓝灰猫", "藍灰貓"], 0x8090a0),
        "gray-white" => (["Gray & white", "灰白猫", "灰白貓"], 0x77808b),
        "orange-white" => (["Orange & white", "橘白猫", "橘白貓"], 0xf1c38e),
        "tortie" => (["Tortoiseshell", "玳瑁猫", "玳瑁貓"], 0x514037),
        "cream" => (["Cream", "奶油猫", "奶油貓"], 0xf2dcb3),
        "silver" => (["Silver shaded", "银渐层", "銀漸層"], 0xd6dadd),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    OnTop,
    ClickThrough,
    Privacy,
    Idle,
    CatHandoff,
    Tray,
    LeftMouse,
    KeyLabels,
    WhiteOutline,
    StreamBackdrop,
    PurrPet,
    PurrSleep,
    ReminderVoice,
    ReminderBubble,
    Autostart,
    #[cfg(not(target_os = "macos"))]
    RunAsAdmin,
    Mcp,
}

impl Toggle {
    pub const GENERAL: [Self; 12] = [
        Self::LeftMouse,
        Self::OnTop,
        Self::ClickThrough,
        Self::Tray,
        Self::Autostart,
        Self::Privacy,
        Self::PurrPet,
        Self::PurrSleep,
        Self::Idle,
        Self::CatHandoff,
        Self::KeyLabels,
        Self::WhiteOutline,
    ];

    pub fn set(self, s: &mut AppSettings, value: bool) {
        match self {
            Self::OnTop => s.always_on_top = value,
            Self::ClickThrough => s.click_through_locked = value,
            Self::Privacy => s.privacy_mode = value,
            Self::Idle => s.idle_actions = value,
            Self::CatHandoff => s.cat_handoff_enabled = value,
            Self::Tray => s.show_tray_icon = value,
            Self::LeftMouse => s.left_mouse = value,
            Self::KeyLabels => s.show_key_labels = value,
            Self::WhiteOutline => s.white_outline = value,
            Self::StreamBackdrop => s.stream_green_screen = value,
            Self::PurrPet => s.purr_pet = value,
            Self::PurrSleep => s.purr_sleep = value,
            Self::ReminderVoice => s.reminder_enabled = value,
            Self::ReminderBubble => s.reminder_text_enabled = value,
            Self::Autostart => s.autostart = value,
            #[cfg(not(target_os = "macos"))]
            Self::RunAsAdmin => s.run_as_admin = value,
            Self::Mcp => s.mcp_enabled = value,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        lang.text(match self {
            Self::OnTop => ["Always on top", "始终置顶", "始終置頂"],
            #[cfg(target_os = "macos")]
            Self::ClickThrough => [
                "Lock mouse pass-through (Option unlocks)",
                "锁定鼠标穿透（Option 解锁）",
                "鎖定滑鼠穿透（Option 解鎖）",
            ],
            #[cfg(not(target_os = "macos"))]
            Self::ClickThrough => [
                "Lock mouse pass-through (Alt unlocks)",
                "锁定鼠标穿透（Alt 解锁）",
                "鎖定滑鼠穿透（Alt 解鎖）",
            ],
            Self::Privacy => ["Privacy mode", "隐私模式", "隱私模式"],
            Self::Idle => ["Idle actions", "闲置自由动作", "閒置自由動作"],
            Self::CatHandoff => ["Cat switch standoff", "切换小猫时对峙", "切換小貓時對峙"],
            #[cfg(target_os = "macos")]
            Self::Tray => ["Show menu bar icon", "显示菜单栏图标", "顯示選單列圖示"],
            #[cfg(not(target_os = "macos"))]
            Self::Tray => ["Show tray icon", "显示托盘图标", "顯示托盤圖示"],
            Self::LeftMouse => ["Mouse on left side", "鼠标在左手边", "滑鼠在左手邊"],
            Self::KeyLabels => ["Show key letters", "显示按键字母", "顯示按鍵字母"],
            Self::WhiteOutline => ["White outline", "白色描边", "白色描邊"],
            Self::StreamBackdrop => ["Green screen", "直播绿幕", "直播綠幕"],
            Self::PurrPet => ["Purr when petted", "按住呼噜声", "按住呼嚕聲"],
            Self::PurrSleep => ["Purr in sleep", "自动睡眠呼噜声", "自動睡眠呼嚕聲"],
            Self::ReminderVoice => ["Voice reminders", "开启语音提醒", "開啟語音提醒"],
            Self::ReminderBubble => ["Text bubble", "文字提醒", "文字提醒"],
            Self::Autostart => ["Start at login", "开机自启", "開機自啟"],
            #[cfg(not(target_os = "macos"))]
            Self::RunAsAdmin => [
                "Run as administrator by default",
                "默认以管理员身份运行",
                "預設以系統管理員身分執行",
            ],
            Self::Mcp => [
                "Allow AI access (MCP)",
                "允许 AI 接入（MCP）",
                "允許 AI 接入（MCP）",
            ],
        })
    }

    pub fn value(self, s: &AppSettings) -> bool {
        match self {
            Self::OnTop => s.always_on_top,
            Self::ClickThrough => s.click_through_locked,
            Self::Privacy => s.privacy_mode,
            Self::Idle => s.idle_actions,
            Self::CatHandoff => s.cat_handoff_enabled,
            Self::Tray => s.show_tray_icon,
            Self::LeftMouse => s.left_mouse,
            Self::KeyLabels => s.show_key_labels,
            Self::WhiteOutline => s.white_outline,
            Self::StreamBackdrop => s.stream_green_screen,
            Self::PurrPet => s.purr_pet,
            Self::PurrSleep => s.purr_sleep,
            Self::ReminderVoice => s.reminder_enabled,
            Self::ReminderBubble => s.reminder_text_enabled,
            Self::Autostart => s.autostart,
            #[cfg(not(target_os = "macos"))]
            Self::RunAsAdmin => s.run_as_admin,
            Self::Mcp => s.mcp_enabled,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Scale,
    Opacity,
}

impl Slider {
    pub fn range(self) -> (i32, i32) {
        match self {
            Self::Scale => (10, 150),
            Self::Opacity => (10, 100),
        }
    }

    pub fn percent(self, s: &AppSettings) -> i32 {
        let fraction = match self {
            Self::Scale => s.scale,
            Self::Opacity => s.opacity,
        };
        (fraction * 100.).round() as i32
    }

    pub fn at(self, fraction: f32) -> i32 {
        let (lo, hi) = self.range();
        lo + (fraction.clamp(0., 1.) * ((hi - lo) / 5) as f32).round() as i32 * 5
    }

    pub fn set(self, s: &mut AppSettings, percent: i32) {
        let (lo, hi) = self.range();
        let value = percent.clamp(lo, hi) as f32 / 100.;
        match self {
            Self::Scale => s.scale = value,
            Self::Opacity => s.opacity = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_outline_toggle_changes_only_its_setting() {
        let original = AppSettings {
            coat: "black".into(),
            opacity: 0.6,
            show_key_labels: false,
            ..Default::default()
        };
        let mut settings = original.clone();
        assert!(!Toggle::WhiteOutline.value(&settings));
        assert_eq!(
            Toggle::GENERAL
                .iter()
                .filter(|&&toggle| toggle == Toggle::WhiteOutline)
                .count(),
            1
        );
        for enabled in [true, false] {
            Toggle::WhiteOutline.set(&mut settings, enabled);
            assert_eq!(Toggle::WhiteOutline.value(&settings), enabled);
            assert_eq!(
                settings,
                AppSettings {
                    white_outline: enabled,
                    ..original.clone()
                }
            );
        }
    }

    #[test]
    fn white_outline_has_all_three_labels() {
        for (language, expected) in [
            ("en", "White outline"),
            ("zh-CN", "白色描边"),
            ("zh-TW", "白色描邊"),
        ] {
            let settings = AppSettings {
                language: language.into(),
                ..Default::default()
            };
            assert_eq!(
                Toggle::WhiteOutline.label(Lang::for_settings(&settings)),
                expected
            );
        }
    }
}
