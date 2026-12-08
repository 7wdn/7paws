use std::{
    cell::Cell,
    io::{self, ErrorKind, Write},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use gpui_kit::assets::IconName;
#[cfg(not(target_os = "macos"))]
use gpui_kit::base::A11yDisabledExt;
use gpui_kit::base::input::{Input, InputAccessibility, InputEditorStyle, InputEvent, InputState};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::{prelude::*, *};
use sevenpaws_config::{
    AppSettings,
    cats::{self, CustomCat},
    try_load, update,
};
use sevenpaws_ui_protocol::{SettingsAction, StartupPolicy};

use crate::{
    controls::{Choice, Lang, Menu, Slider, Toggle},
    mcp_config, photo,
    theme::{Theme, ThemeMode},
    updates,
};

const COLOR_SWATCHES: [&str; 18] = [
    "#151515", "#2b2620", "#3f3324", "#4d3d2b", "#7a4312", "#8b8f86", "#a08a6c", "#b5b1a2",
    "#c26a1f", "#e9973f", "#e2b93b", "#c79a2e", "#8090a0", "#667686", "#5c8a3a", "#5aa9c9",
    "#fbe8c9", "#f8f6ef",
];

#[cfg(windows)]
fn desktop_shortcut_available() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(desktop_shortcut_available_in))
        .unwrap_or(false)
}

#[cfg(windows)]
fn desktop_shortcut_available_in(directory: &std::path::Path) -> bool {
    !directory.join("uninstall.exe").is_file()
}

struct OpenColor {
    field: CatField,
    anchor: Bounds<Pixels>,
}

struct OpenMenu {
    field: Menu,
    anchor: Bounds<Pixels>,
    options: Vec<Choice<'static>>,
    active: usize,
}

#[derive(Clone, Copy)]
struct Drag {
    field: Slider,
    rail: Bounds<Pixels>,
    percent: i32,
}

impl Drag {
    fn preview_at(&self, x: Pixels) -> i32 {
        self.field
            .at((x - self.rail.origin.x) / self.rail.size.width.max(px(1.)))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Problem {
    Read,
    Write,
    Disconnected,
    CatsRead,
    CatWrite,
    InvalidCode,
    Clipboard,
}

#[derive(Clone, Copy, PartialEq)]
enum CatField {
    Name,
    Fur,
    Patch,
    Accent,
    Eye,
    Eye2,
}

impl CatField {
    const ALL: [Self; 6] = [
        Self::Name,
        Self::Fur,
        Self::Patch,
        Self::Accent,
        Self::Eye,
        Self::Eye2,
    ];

    fn label(self, lang: Lang) -> &'static str {
        lang.text(match self {
            Self::Name => ["Name", "名称", "名稱"],
            Self::Fur => ["Base", "主色", "主色"],
            Self::Patch => ["Markings", "花色", "花色"],
            Self::Accent => ["Third", "第三色", "第三色"],
            Self::Eye => ["Eyes", "眼睛", "眼睛"],
            Self::Eye2 => ["Odd eye", "异瞳", "異瞳"],
        })
    }

    fn value(self, cat: &CustomCat) -> &str {
        match self {
            Self::Name => &cat.name,
            Self::Fur => &cat.fur,
            Self::Patch => &cat.patch,
            Self::Accent => &cat.accent,
            Self::Eye => &cat.eye,
            Self::Eye2 => &cat.eye2,
        }
    }

    fn set(self, cat: &mut CustomCat, value: String) {
        match self {
            Self::Name => cat.name = value,
            Self::Fur => cat.fur = value,
            Self::Patch => cat.patch = value,
            Self::Accent => cat.accent = value,
            Self::Eye => cat.eye = value,
            Self::Eye2 => cat.eye2 = value,
        }
    }
}

struct HeaderTooltip {
    label: &'static str,
    theme: Theme,
}

impl Render for HeaderTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("header-tooltip")
            .role(Role::Tooltip)
            .px(px(7.))
            .py(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(self.theme.line)
            .bg(self.theme.control)
            .text_color(self.theme.ink)
            .text_size(px(10.))
            .line_height(px(14.))
            .shadow_md()
            .child(self.label)
    }
}

struct ThemeTooltip {
    panel: WeakEntity<SettingsPanel>,
}

impl Render for ThemeTooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(panel) = self.panel.upgrade() else {
            return div().id("theme-tooltip");
        };
        let panel = panel.read(cx);
        let mode = ThemeMode::parse(&panel.settings.theme);
        let theme = Theme::for_setting(&panel.settings.theme, window.appearance());
        div()
            .id("theme-tooltip")
            .role(Role::Tooltip)
            .px(px(7.))
            .py(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.line)
            .bg(theme.control)
            .text_color(theme.ink)
            .text_size(px(10.))
            .line_height(px(14.))
            .shadow_md()
            .child(format!(
                "{}\n{}",
                mode.label(panel.lang),
                mode.hint(panel.lang)
            ))
    }
}

pub struct SettingsPanel {
    path: PathBuf,
    action_pipe: bool,
    startup_policy: StartupPolicy,
    settings: AppSettings,
    reminder_text: Entity<InputState>,
    reminder_interval: Entity<InputState>,
    cats: Vec<CustomCat>,
    cat_inputs: [Entity<InputState>; 6],
    coat_code: Entity<InputState>,
    color: Option<OpenColor>,
    cat_input_id: Option<String>,
    confirm_delete: Option<String>,
    mcp_client: usize,
    notice: Option<&'static str>,
    update_busy: bool,
    update_open: bool,
    update_result: Option<Result<updates::UpdateStatus, updates::CheckError>>,
    _update_task: Option<Task<()>>,
    _update_dismiss: Option<Task<()>>,
    _notice_timer: Option<Task<()>>,
    _delete_timer: Option<Task<()>>,
    photo_busy: bool,
    photo_error: Option<String>,
    _photo_task: Option<Task<()>>,
    lang: Lang,
    focus: FocusHandle,
    triggers: [FocusHandle; Menu::COUNT],
    popup_focus: FocusHandle,
    popup_scroll: ScrollHandle,
    body_scroll: ScrollHandle,
    menu: Option<OpenMenu>,
    drag: Option<Drag>,
    problem: Option<Problem>,
    _reload: Task<()>,
}

impl SettingsPanel {
    pub fn new(
        path: PathBuf,
        action_pipe: bool,
        startup_policy: StartupPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (mut settings, problem) = match try_load(&path) {
            Ok(s) => (s, None),
            Err(e) => (
                AppSettings::default(),
                (e.kind() != ErrorKind::NotFound).then_some(Problem::Read),
            ),
        };
        let (custom_cats, cat_problem) = match cats::load(&path) {
            Ok(cats) => (cats, None),
            Err(_) => (Vec::new(), Some(Problem::CatsRead)),
        };
        cats::resolve(&mut settings, &custom_cats);
        let cat_inputs = std::array::from_fn(|index| {
            cx.new(|cx| {
                let field = CatField::ALL[index];
                InputState::new(window, cx).validate(move |text, _| {
                    if field == CatField::Name {
                        text.chars().count() <= 16
                    } else {
                        text.len() <= 7
                    }
                })
            })
        });
        for (field, input) in CatField::ALL.into_iter().zip(&cat_inputs) {
            cx.subscribe_in(
                input,
                window,
                move |this, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change)
                        && input.read(cx).focus_handle(cx).is_focused(window)
                    {
                        let value = input.read(cx).value().to_string();
                        this.change_cat(field, value, cx);
                    } else if matches!(event, InputEvent::Blur) {
                        cx.notify();
                    }
                },
            )
            .detach();
        }
        let coat_code = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&coat_code, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) && this.problem == Some(Problem::InvalidCode) {
                this.problem = None;
                cx.notify();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        let reminder_text = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).validate(|text, _| text.chars().count() <= 120);
            state.set_value(settings.reminder_text.replace(['\r', '\n'], ""), window, cx);
            state
        });
        let reminder_interval = cx.new(|cx| {
            let mut state = InputState::new(window, cx).validate(|text, _| {
                text.is_empty()
                    || (text.chars().all(|c| c.is_ascii_digit())
                        && text.parse::<u32>().is_ok_and(|n| n <= 1440))
            });
            state.set_value(settings.reminder_interval_minutes.to_string(), window, cx);
            state
        });
        cx.subscribe_in(
            &reminder_text,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value().to_string();
                    this.write(|s| s.reminder_text = value, cx);
                } else if matches!(event, InputEvent::Blur) {
                    cx.notify();
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &reminder_interval,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Ok(value) = input.read(cx).value().parse::<u32>() {
                        this.write(|s| s.reminder_interval_minutes = value, cx);
                    }
                } else if matches!(event, InputEvent::Blur) {
                    cx.notify();
                }
            },
        )
        .detach();
        window.focus(&focus, cx);
        window.set_window_title("7paws Settings");
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let mut activated = window.is_window_active();
        cx.observe_window_activation(window, move |this, window, cx| {
            if window.is_window_active() {
                activated = true;
                return;
            }
            this.drag = None;
            if this.photo_busy {
                return;
            }
            if activated {
                window.defer(cx, |window, _| {
                    if !window.is_window_active() {
                        window.remove_window();
                    }
                });
            }
        })
        .detach();
        let timer = cx.background_executor().clone();
        let reload = cx.spawn(async move |panel, cx| {
            loop {
                timer.timer(Duration::from_millis(400)).await;
                if panel.update(cx, |this, cx| this.reload(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            path,
            action_pipe,
            startup_policy,
            lang: Lang::for_settings(&settings),
            settings,
            reminder_text,
            reminder_interval,
            cats: custom_cats,
            cat_inputs,
            coat_code,
            color: None,
            cat_input_id: None,
            confirm_delete: None,
            mcp_client: 0,
            notice: None,
            update_busy: false,
            update_open: false,
            update_result: None,
            _update_task: None,
            _update_dismiss: None,
            _notice_timer: None,
            _delete_timer: None,
            photo_busy: false,
            photo_error: None,
            _photo_task: None,
            focus,
            triggers: std::array::from_fn(|_| cx.focus_handle()),
            popup_focus: cx.focus_handle(),
            popup_scroll: ScrollHandle::default(),
            body_scroll: ScrollHandle::default(),
            menu: None,
            drag: None,
            problem: problem.or(cat_problem),
            _reload: reload,
        }
    }

    fn adopt(&mut self, mut next: AppSettings) {
        cats::resolve(&mut next, &self.cats);
        if self.settings.coat != next.coat {
            self.confirm_delete = None;
            self.color = None;
        }
        if self.settings.language != next.language {
            self.lang = Lang::for_settings(&next);
        }
        self.settings = next;
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if let Ok(cats) = cats::load(&self.path)
            && (cats != self.cats || self.problem == Some(Problem::CatsRead))
        {
            self.cats = cats;
            self.adopt(self.settings.clone());
            if self
                .menu
                .as_ref()
                .is_some_and(|menu| menu.field == Menu::Coat)
            {
                self.menu = None;
            }
            if self.problem == Some(Problem::CatsRead) {
                self.problem = None;
            }
            cx.notify();
        }
        // A transient read/parse failure must not replace the last good settings.
        if let Ok(next) = try_load(&self.path)
            && (next != self.settings || self.problem == Some(Problem::Read))
        {
            self.adopt(next);
            if self.problem == Some(Problem::Read) {
                self.problem = None;
            }
            cx.notify();
        }
    }

    fn write(&mut self, edit: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        match update(&self.path, edit) {
            Ok(next) => {
                self.adopt(next);
                self.problem = None;
            }
            Err(_) => self.problem = Some(Problem::Write),
        }
        cx.notify();
    }

    fn open_menu(
        &mut self,
        field: Menu,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color = None;
        let mut options = field.options();
        if field == Menu::Coat {
            options.extend((0..self.cats.len()).map(Choice::Custom));
        }
        let active = options
            .iter()
            .position(|o| *o == self.current_choice(field))
            .unwrap_or(0);
        self.popup_scroll
            .scroll_to_item(active / if field == Menu::Coat { 2 } else { 1 });
        self.menu = Some(OpenMenu {
            field,
            anchor,
            options,
            active,
        });
        window.focus(&self.popup_focus, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            window.focus(&self.triggers[menu.field as usize], cx);
            cx.notify();
        }
    }

    fn choose(&mut self, option: Choice<'static>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        match option {
            Choice::Custom(index) => {
                let Some(cat) = self.cats.get(index) else {
                    return;
                };
                let id = cat.id.clone();
                match cats::select(&self.path, &id) {
                    Ok(next) => {
                        self.adopt(next);
                        self.problem = None;
                    }
                    Err(_) => self.problem = Some(Problem::CatWrite),
                }
                cx.notify();
            }
            Choice::Pattern(pattern) => {
                if let Some(cat) = self.active_cat() {
                    let id = cat.id.clone();
                    match cats::edit(&self.path, &id, |cat| cat.pattern = pattern.into()) {
                        Ok(_) => {
                            self.problem = None;
                            self.reload(cx);
                        }
                        Err(_) => self.problem = Some(Problem::CatWrite),
                    }
                }
                cx.notify();
            }
            Choice::McpClient(index) => {
                self.mcp_client = index;
                cx.notify();
            }
            _ => self.write(|s| option.set(s), cx),
        }
    }

    fn send_action(&mut self, action: SettingsAction, window: &mut Window, cx: &mut Context<Self>) {
        let mut output = io::stdout().lock();
        if writeln!(output, "{}", action.line())
            .and_then(|_| output.flush())
            .is_ok()
        {
            window.remove_window();
        } else {
            self.problem = Some(Problem::Disconnected);
            cx.notify();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                if self.update_open {
                    self.update_open = false;
                    cx.notify();
                } else if self.color.take().is_some() {
                    window.focus(&self.focus, cx);
                    cx.notify();
                } else if self.menu.is_some() {
                    self.close_menu(window, cx);
                } else {
                    window.remove_window();
                }
            }
            "tab" => {
                self.close_menu(window, cx);
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            _ => {
                let Some(menu) = &mut self.menu else { return };
                let last = menu.options.len() - 1;
                let cols = if menu.field == Menu::Coat { 2 } else { 1 };
                match key {
                    "up" => menu.active = menu.active.saturating_sub(cols),
                    "down" => menu.active = (menu.active + cols).min(last),
                    "left" => menu.active = menu.active.saturating_sub(1),
                    "right" => menu.active = (menu.active + 1).min(last),
                    "home" => menu.active = 0,
                    "end" => menu.active = last,
                    "space" | "enter" => {
                        let option = menu.options[menu.active];
                        self.choose(option, window, cx);
                    }
                    _ => return,
                }
                if let Some(menu) = &self.menu {
                    self.popup_scroll.scroll_to_item(menu.active / cols);
                }
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    fn active_cat(&self) -> Option<&CustomCat> {
        self.cats.iter().find(|cat| cat.id == self.settings.coat)
    }

    fn current_choice(&self, field: Menu) -> Choice<'_> {
        match field {
            Menu::Coat => self
                .cats
                .iter()
                .position(|cat| cat.id == self.settings.coat)
                .map_or_else(|| field.current(&self.settings), Choice::Custom),
            Menu::Pattern => Choice::Pattern(
                self.active_cat()
                    .map_or("bicolor", |cat| cat.pattern.as_str()),
            ),
            Menu::McpClient => Choice::McpClient(self.mcp_client),
            _ => field.current(&self.settings),
        }
    }

    fn choice_label(&self, choice: Choice<'_>) -> String {
        match choice {
            Choice::Custom(index) => self.cats[index].name.clone(),
            Choice::McpClient(0) => format!(
                "Qoder ({})",
                self.lang.text(["Recommended", "推荐", "推薦"])
            ),
            _ => choice.label(self.lang),
        }
    }

    fn choice_swatch(&self, choice: Choice<'_>) -> Option<u32> {
        match choice {
            Choice::Custom(index) => u32::from_str_radix(&self.cats[index].fur[1..], 16).ok(),
            _ => choice.swatch(),
        }
    }

    fn change_cat(&mut self, field: CatField, value: String, cx: &mut Context<Self>) {
        if (field == CatField::Name && value.trim().is_empty())
            || (field != CatField::Name && !cats::is_hex_color(&value))
        {
            return;
        }
        let Some(cat) = self.active_cat() else {
            return;
        };
        if field.value(cat) == value {
            return;
        }
        let id = cat.id.clone();
        match cats::edit(&self.path, &id, |cat| field.set(cat, value)) {
            Ok(_) => {
                self.problem = None;
                self.reload(cx);
            }
            Err(_) => self.problem = Some(Problem::CatWrite),
        }
        cx.notify();
    }

    fn create_cat(&mut self, cx: &mut Context<Self>) {
        let cat = CustomCat {
            name: self.lang.text(["My cat", "我的猫", "我的貓"]).into(),
            fur: "#e9973f".into(),
            patch: "#fbe8c9".into(),
            accent: "#c26a1f".into(),
            eye: "#5c8a3a".into(),
            eye2: "#5c8a3a".into(),
            ..Default::default()
        };
        self.add_cat(cat, cx);
    }

    fn add_cat(&mut self, cat: CustomCat, cx: &mut Context<Self>) {
        match cats::upsert(&self.path, cat, true) {
            Ok(_) => {
                self.problem = None;
                self.reload(cx);
            }
            Err(_) => self.problem = Some(Problem::CatWrite),
        }
        cx.notify();
    }

    fn import_coat_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.coat_code.read(cx).value().to_string();
        match cats::from_code(
            &text,
            self.lang.text(["Imported cat", "导入的猫", "匯入的貓"]),
        ) {
            Ok(cat) => {
                self.add_cat(cat, cx);
                if self.problem.is_none() {
                    self.coat_code
                        .update(cx, |state, cx| state.set_value("", window, cx));
                }
            }
            Err(_) => {
                self.problem = Some(Problem::InvalidCode);
                cx.notify();
            }
        }
    }

    fn generate_coat_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cat) = self.active_cat() else {
            return;
        };
        let code = serde_json::to_string(cat).unwrap();
        self.coat_code.update(cx, |state, cx| {
            state.set_value(code, window, cx);
            window.focus(&state.focus_handle(cx), cx);
            state.select_all(window, cx);
        });
    }

    fn delete_cat(&mut self, cx: &mut Context<Self>) {
        let Some(cat) = self.active_cat() else {
            return;
        };
        let id = cat.id.clone();
        if self.confirm_delete.as_deref() != Some(&id) {
            self.confirm_delete = Some(id.clone());
            let timer = cx.background_executor().clone();
            self._delete_timer = Some(cx.spawn(async move |panel, cx| {
                timer.timer(Duration::from_secs(3)).await;
                let _ = panel.update(cx, |this, cx| {
                    if this.confirm_delete.as_deref() == Some(id.as_str()) {
                        this.confirm_delete = None;
                        cx.notify();
                    }
                });
            }));
        } else {
            match cats::delete(&self.path, &id) {
                Ok(next) => {
                    self.adopt(next);
                    self.problem = None;
                    self.reload(cx);
                }
                Err(_) => self.problem = Some(Problem::CatWrite),
            }
            self.confirm_delete = None;
        }
        cx.notify();
    }

    fn show_notice(&mut self, words: [&'static str; 3], cx: &mut Context<Self>) {
        self.notice = Some(self.lang.text(words));
        let timer = cx.background_executor().clone();
        self._notice_timer = Some(cx.spawn(async move |panel, cx| {
            timer.timer(Duration::from_millis(1600)).await;
            let _ = panel.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn pick_photo(&mut self, cx: &mut Context<Self>) {
        if self.photo_busy {
            return;
        }
        let target = self.active_cat().map(|cat| cat.id.clone());
        self.photo_busy = true;
        self.photo_error = None;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.lang
                    .text(["Choose a cat photo", "选择小猫照片", "選擇小貓照片"])
                    .into(),
            ),
        });
        let background = cx.background_executor().clone();
        self._photo_task = Some(cx.spawn(async move |panel, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => {
                        Some(background.spawn(async move { photo::extract(&path) }).await)
                    }
                    None => None,
                },
                Ok(Ok(None)) => None,
                Ok(Err(err)) => Some(Err(err.to_string())),
                Err(err) => Some(Err(err.to_string())),
            };
            let _ = panel.update(cx, |this, cx| {
                this.photo_busy = false;
                match result {
                    Some(Ok(palette)) => {
                        let result = if let Some(id) = target {
                            cats::edit(&this.path, &id, |cat| palette.apply(cat)).map(|_| ())
                        } else {
                            let mut cat = CustomCat {
                                name: this.lang.text(["My cat", "我的猫", "我的貓"]).into(),
                                ..Default::default()
                            };
                            palette.apply(&mut cat);
                            cats::upsert(&this.path, cat, true).map(|_| ())
                        };
                        match result {
                            Ok(()) => {
                                this.problem = None;
                                this.reload(cx);
                                this.show_notice(
                                    ["Photo colours applied", "照片颜色已应用", "照片顏色已套用"],
                                    cx,
                                );
                            }
                            Err(err) => this.photo_error = Some(err.to_string()),
                        }
                    }
                    Some(Err(err)) => this.photo_error = Some(err),
                    None => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn copy_mcp(&mut self, cx: &mut Context<Self>) {
        match std::env::current_exe() {
            Ok(exe) => {
                let command = exe.with_file_name(if cfg!(windows) { "7paws.exe" } else { "7paws" });
                let text = mcp_config::snippet(self.mcp_client, &command, &self.path);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_notice(["Configuration copied", "配置已复制", "設定已複製"], cx);
            }
            Err(_) => {
                self.problem = Some(Problem::Clipboard);
                cx.notify();
            }
        }
    }

    fn coat_grid(&self, t: Theme, cx: &Context<Self>) -> Div {
        let mut choices = Menu::Coat.options();
        choices.extend((0..self.cats.len()).map(Choice::Custom));
        let mut grid = div().flex().flex_col().gap(px(6.));
        for (row, options) in choices.chunks(2).enumerate() {
            let mut line = div().flex().gap(px(6.)).flex_shrink_0();
            for (col, &option) in options.iter().enumerate() {
                let label = self.choice_label(option);
                let selected = option == self.current_choice(Menu::Coat);
                line = line.child(
                    button(("coat", row * 2 + col), label.clone(), t)
                        .flex_1()
                        .min_w_0()
                        .h(px(29.))
                        .px(px(7.))
                        .gap(px(6.))
                        .rounded(px(9.))
                        .aria_toggled(selected.into())
                        .text_size(px(11.))
                        .bg(if selected { t.control } else { t.hover })
                        .border_color(if selected {
                            t.ink.into()
                        } else {
                            transparent_black()
                        })
                        .when_some(self.choice_swatch(option), |el, color| {
                            el.child(swatch(color, t))
                        })
                        .child(div().min_w_0().truncate().child(label))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.choose(option, window, cx)),
                        ),
                );
            }
            if options.len() == 1 {
                line = line.child(self.new_cat_button(t, cx));
            }
            grid = grid.child(line);
        }
        if choices.len().is_multiple_of(2) {
            grid = grid.child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(self.new_cat_button(t, cx))
                    .child(div().flex_1()),
            );
        }
        section(t)
            .child(caption(self.lang.text(["Appearance", "外观", "外觀"]), t))
            .child(div().pt(px(8.)).child(grid))
    }

    fn new_cat_button(&self, t: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let label = self.lang.text(["New", "新建", "新增"]);
        button("cat-create", label, t)
            .flex_1()
            .min_w_0()
            .h(px(29.))
            .rounded(px(9.))
            .bg(t.hover)
            .text_size(px(11.))
            .text_color(t.muted)
            .justify_center()
            .gap(px(4.))
            .child(
                svg()
                    .path(IconName::Plus.path())
                    .size(px(12.))
                    .text_color(t.muted),
            )
            .child(label)
            .on_click(cx.listener(|this, _, _, cx| this.create_cat(cx)))
    }

    fn custom_controls(&self, t: Theme, cx: &Context<Self>) -> Div {
        let Some(cat) = self.active_cat() else {
            return div();
        };
        let marks = if cat.spots.is_empty() {
            self.lang
                .text(["No marks", "暂无斑纹", "暫無斑紋"])
                .to_owned()
        } else {
            self.lang
                .text(["{count} marks", "斑纹 {count} 处", "斑紋 {count} 處"])
                .replace("{count}", &cat.spots.len().to_string())
        };
        let clear = self.lang.text(["Clear marks", "清除斑纹", "清除斑紋"]);
        let photo = self.lang.text(if self.photo_busy {
            ["Sampling…", "正在取色…", "正在取色…"]
        } else {
            ["Colors from photo", "从照片取色", "從照片取色"]
        });
        let generate = self
            .lang
            .text(["Generate code", "生成毛色码", "產生毛色碼"]);
        let import = self
            .lang
            .text(if self.problem == Some(Problem::InvalidCode) {
                ["Invalid format", "格式无效", "格式無效"]
            } else {
                ["Import code", "导入毛色码", "匯入毛色碼"]
            });
        let delete = self
            .lang
            .text(if self.confirm_delete.as_deref() == Some(cat.id.as_str()) {
                [
                    "Click again to delete",
                    "再次点击确认删除",
                    "再次點擊確認刪除",
                ]
            } else {
                ["Delete this cat", "删除这只猫", "刪除這隻貓"]
            });
        section(t)
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(self.lang.text(["My cats", "我的猫", "我的貓"]), t))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(t.muted)
                            .child(self.lang.text([
                                "Photos sampled locally",
                                "照片只在本机取色",
                                "照片只在本機取色",
                            ])),
                    ),
            )
            .child(input_box("cat-name", &self.cat_inputs[0], t, None))
            .child(self.color_slots(cat, t, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(Menu::Pattern.label(self.lang), t))
                    .child(self.dropdown(Menu::Pattern, 112., t, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(10.)).text_color(t.muted).child(marks))
                    .when(!cat.spots.is_empty(), |el| {
                        el.child(
                            button("cat-clear-spots", clear, t)
                                .h(px(22.))
                                .px(px(8.))
                                .rounded(px(7.))
                                .border_color(t.line)
                                .text_size(px(11.))
                                .text_color(t.muted)
                                .child(clear)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(cat) = this.active_cat() {
                                        let id = cat.id.clone();
                                        match cats::edit(&this.path, &id, |cat| cat.spots.clear()) {
                                            Ok(_) => {
                                                this.problem = None;
                                                this.reload(cx);
                                            }
                                            Err(_) => this.problem = Some(Problem::CatWrite),
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .child(
                action_button("cat-photo", photo, t)
                    .on_click(cx.listener(|this, _, _, cx| this.pick_photo(cx))),
            )
            .child(
                input_box("coat-code", &self.coat_code, t, None)
                    .when(self.problem == Some(Problem::InvalidCode), |el| {
                        el.border_color(t.danger)
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        action_button("cat-code-generate", generate, t)
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.generate_coat_code(window, cx)
                            })),
                    )
                    .child(
                        action_button("cat-code-import", import, t)
                            .flex_1()
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.import_coat_code(window, cx)
                                }),
                            ),
                    ),
            )
            .child(
                action_button("cat-delete", delete, t)
                    .text_color(t.danger)
                    .on_click(cx.listener(|this, _, _, cx| this.delete_cat(cx))),
            )
    }

    fn color_slots(&self, cat: &CustomCat, t: Theme, cx: &Context<Self>) -> Div {
        let mut colors = div().flex().flex_col().gap(px(6.));
        for fields in CatField::ALL[1..].chunks(2) {
            let mut row = div().flex().gap(px(6.));
            for &field in fields {
                let anchor = Rc::new(Cell::new(Bounds::default()));
                let measure = anchor.clone();
                let label = field.label(self.lang);
                let color = u32::from_str_radix(&field.value(cat)[1..], 16).unwrap();
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .on_children_prepainted(move |bounds, _, _| {
                            if let Some(bounds) = bounds.first() {
                                measure.set(*bounds);
                            }
                        })
                        .child(
                            button(("color-slot", field as usize), label, t)
                                .w_full()
                                .h(px(28.))
                                .gap(px(6.))
                                .px(px(7.))
                                .rounded(px(9.))
                                .border_color(t.line)
                                .bg(t.control)
                                .aria_expanded(
                                    self.color.as_ref().is_some_and(|open| open.field == field),
                                )
                                .text_size(px(11.))
                                .child(swatch(color, t))
                                .child(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.menu = None;
                                    if this.color.as_ref().is_some_and(|open| open.field == field) {
                                        this.color = None;
                                        window.focus(&this.focus, cx);
                                    } else {
                                        this.color = Some(OpenColor {
                                            field,
                                            anchor: anchor.get(),
                                        });
                                        window.focus(
                                            &this.cat_inputs[field as usize]
                                                .read(cx)
                                                .focus_handle(cx),
                                            cx,
                                        );
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
            if fields.len() == 1 {
                row = row.child(div().flex_1());
            }
            colors = colors.child(row);
        }
        colors
    }

    fn color_popup(&self, open: &OpenColor, t: Theme, cx: &Context<Self>) -> Div {
        let mut grid = div().flex().flex_col().gap(px(4.));
        for (row, colors) in COLOR_SWATCHES.chunks(6).enumerate() {
            grid = grid.child(
                div()
                    .flex()
                    .gap(px(4.))
                    .children(colors.iter().enumerate().map(|(col, &hex)| {
                        let color = u32::from_str_radix(&hex[1..], 16).unwrap();
                        let field = open.field;
                        base_button(("palette", row * 6 + col), hex, t)
                            .size(px(24.))
                            .rounded(px(5.))
                            .border_color(t.line)
                            .bg(rgb(color))
                            .hover(move |style| style.bg(rgb(color)).border_color(t.ink))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_cat(field, hex.into(), cx);
                                this.color = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }))
                    })),
            );
        }
        let input = &self.cat_inputs[open.field as usize];
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.color = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                    cx.stop_propagation();
                }),
            ))
            .child(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .attach(open.anchor, Anchor::BottomLeft)
                    .offset(point(px(0.), px(6.)))
                    .child(
                        div()
                            .w(px(182.))
                            .p(px(8.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(t.line)
                            .bg(t.control)
                            .shadow_md()
                            .occlude()
                            .child(grid)
                            .child(input_box("color-hex", input, t, None)),
                    ),
            )
    }

    fn sync_cat_inputs(&mut self, window: &mut Window, t: Theme, cx: &mut Context<Self>) {
        let Some(cat) = self.active_cat().cloned() else {
            self.cat_input_id = None;
            return;
        };
        let switched = self.cat_input_id.as_deref() != Some(cat.id.as_str());
        self.cat_input_id = Some(cat.id.clone());
        for (field, input) in CatField::ALL.into_iter().zip(&self.cat_inputs) {
            let label = field.label(self.lang);
            let value = field.value(&cat);
            let placeholder = self.lang.text(["Name", "名字", "名字"]);
            input.update(cx, |state, cx| {
                if field == CatField::Name
                    && state.presentation().placeholder().as_ref() != placeholder
                {
                    state.set_placeholder(placeholder, window, cx);
                }
                if (switched || !state.focus_handle(cx).is_focused(window))
                    && state.value().as_ref() != value
                {
                    state.set_value(value, window, cx);
                }
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
                );
                state.set_editor_style(InputEditorStyle {
                    foreground: t.ink.into(),
                    muted_foreground: t.muted.into(),
                    background: t.control.into(),
                    caret: t.ink.into(),
                    selection: t.accent_soft.into(),
                    ..Default::default()
                });
            });
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn input_permissions(&self, t: Theme, cx: &Context<Self>) -> Div {
        let restart = self.lang.text([
            "Restart as administrator",
            "以管理员身份重启",
            "以系統管理員身分重新啟動",
        ]);
        let enabled = self.startup_policy == StartupPolicy::Standard && self.action_pipe;
        let status = self.lang.text(match self.startup_policy {
            StartupPolicy::Standard => [
                "Currently running with standard permissions",
                "当前以普通权限运行",
                "目前以一般權限執行",
            ],
            StartupPolicy::Elevated => [
                "Currently running as administrator",
                "当前以管理员身份运行",
                "目前以系統管理員身分執行",
            ],
            StartupPolicy::Isolated => [
                "Standalone preview: pet permissions cannot be verified",
                "独立预览：无法确认小猫的运行权限",
                "獨立預覽：無法確認小貓的執行權限",
            ],
        });
        section(t)
            .border_b_0()
            .child(
                div().pb(px(8.)).child(caption(
                    self.lang
                        .text(["Input permissions", "输入权限", "輸入權限"]),
                    t,
                )),
            )
            .child(
                div()
                    .pb(px(8.))
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(t.muted)
                    .child(status),
            )
            .child(self.toggle(Toggle::RunAsAdmin, t, cx))
            .when(self.startup_policy != StartupPolicy::Elevated, |el| {
                el.child(
                    action_button("restart-admin", restart, t)
                        .mt(px(6.))
                        .when(!enabled, |el| el.opacity(0.5).cursor_default())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.startup_policy == StartupPolicy::Standard && this.action_pipe {
                                this.send_action(SettingsAction::RestartAsAdmin, window, cx);
                            }
                        }))
                        .a11y_disabled(!enabled),
                )
            })
            .child(
                div()
                    .pt(px(8.))
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(t.muted)
                    .child(self.lang.text([
                        "To sync keys, clicks, and scrolling in Task Manager or other administrator windows, the pet needs matching administrator permissions.",
                        "同步任务管理器等管理员窗口内的键盘、点击和滚轮动作，需要让小猫以同等的管理员权限运行。",
                        "同步工作管理員等系統管理員視窗內的鍵盤、點擊與滾輪動作，需要讓小貓以相同的系統管理員權限執行。",
                    ])),
            )
    }

    #[cfg(target_os = "macos")]
    fn input_permissions(&self, t: Theme, cx: &Context<Self>) -> Div {
        let status = if self.action_pipe && self.startup_policy != StartupPolicy::Isolated {
            self.lang.text([
                "Grant Accessibility and Input Monitoring to 7paws in System Settings. The pet resumes when both permissions are available.",
                "请在系统设置中为 7paws 开启辅助功能与输入监控，两项权限可用后小猫会恢复响应。",
                "請在系統設定中為 7paws 開啟輔助使用與輸入監控，兩項權限可用後小貓會恢復回應。",
            ])
        } else {
            self.lang.text([
                "Grant permissions to the 7paws pet app, then reopen its settings.",
                "请给 7paws 小猫应用授权，再从小猫打开设置。",
                "請為 7paws 小貓應用程式授權，再從小貓開啟設定。",
            ])
        };
        section(t)
            .border_b_0()
            .child(
                div().pb(px(8.)).child(caption(
                    self.lang
                        .text(["Input permissions", "输入权限", "輸入權限"]),
                    t,
                )),
            )
            .child(
                div()
                    .pb(px(8.))
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(t.muted)
                    .child(status),
            )
            .child(
                action_button(
                    "macos-permissions",
                    self.lang
                        .text(["Open System Settings", "打开系统设置", "開啟系統設定"]),
                    t,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.action_pipe {
                        this.send_action(SettingsAction::InputPermissions, window, cx);
                    } else {
                        if let Err(err) = sevenpaws_input::open_permission_settings() {
                            eprintln!("[7paws] cannot open permission settings: {err}");
                        }
                    }
                })),
            )
    }

    fn mcp_controls(&self, t: Theme, cx: &Context<Self>) -> Div {
        let copy = self.lang.text(["Copy", "复制", "複製"]);
        section(t)
            .child(
                div().pb(px(8.)).child(caption(
                    self.lang
                        .text(["AI access (MCP)", "AI 接入（MCP）", "AI 接入（MCP）"]),
                    t,
                )),
            )
            .child(self.toggle(Toggle::Mcp, t, cx))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .pt(px(6.))
                    .child(self.dropdown(Menu::McpClient, 152., t, cx))
                    .child(
                        action_button("mcp-copy", copy, t)
                            .w(px(44.))
                            .h(px(27.))
                            .text_color(t.muted)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_mcp(cx))),
                    ),
            )
            .child(
                div()
                    .pt(px(8.))
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(t.muted)
                    .child(mcp_config::CLIENTS[self.mcp_client].location),
            )
    }

    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.menu = None;
        self.color = None;
        self.update_busy = true;
        self.update_open = true;
        self.update_result = None;
        self._update_dismiss = None;
        let background = cx.background_executor().clone();
        self._update_task = Some(cx.spawn(async move |panel, cx| {
            let work = background.spawn(async { updates::check(env!("CARGO_PKG_VERSION")) });
            let timeout = async {
                background.timer(updates::TIMEOUT).await;
                Err(updates::CheckError::Timeout)
            };
            // DNS lookup may outlive the HTTP deadline, but must not hold the UI open.
            let result = futures_lite::future::race(work, timeout).await;
            let _ = panel.update(cx, |this, cx| {
                let has_update = result.as_ref().is_ok_and(|status| status.newer);
                this.update_busy = false;
                this.update_open = true;
                this.update_result = Some(result);
                if !has_update {
                    let timer = cx.background_executor().clone();
                    this._update_dismiss = Some(cx.spawn(async move |panel, cx| {
                        timer.timer(Duration::from_secs(4)).await;
                        let _ = panel.update(cx, |this, cx| {
                            this.update_open = false;
                            cx.notify();
                        });
                    }));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn update_popup(&self, t: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let current = concat!("v", env!("CARGO_PKG_VERSION"));
        let message = match &self.update_result {
            None => self
                .lang
                .text(["Checking for updates…", "正在检查更新…", "正在檢查更新…"])
                .to_owned(),
            Some(Ok(status)) if status.newer => self
                .lang
                .text([
                    "New version {latest} (current {current})",
                    "发现新版本 {latest}（当前 {current}）",
                    "發現新版本 {latest}（目前 {current}）",
                ])
                .replace("{latest}", &status.latest)
                .replace("{current}", current),
            Some(Ok(_)) => self
                .lang
                .text([
                    "Up to date ({current})",
                    "已是最新版本（{current}）",
                    "已是最新版本（{current}）",
                ])
                .replace("{current}", current),
            Some(Err(updates::CheckError::Timeout)) => self
                .lang
                .text([
                    "Timed out. Check your network and retry",
                    "检查超时，请检查网络后重试",
                    "檢查逾時，請檢查網路後重試",
                ])
                .to_owned(),
            Some(Err(updates::CheckError::Network)) => self
                .lang
                .text([
                    "Network failed. Check your connection or proxy",
                    "网络或代理连接失败，请检查后重试",
                    "網路或代理連線失敗，請檢查後重試",
                ])
                .to_owned(),
            Some(Err(updates::CheckError::Service)) => self
                .lang
                .text([
                    "Version service unavailable. Try again later",
                    "版本服务暂不可用，请稍后重试",
                    "版本服務暫時無法使用，請稍後重試",
                ])
                .to_owned(),
            Some(Err(updates::CheckError::NoNativeRelease)) => self
                .lang
                .text([
                    "No native release is available yet",
                    "目前还没有原生版 Release",
                    "目前還沒有原生版 Release",
                ])
                .to_owned(),
        };
        let has_update = self
            .update_result
            .as_ref()
            .is_some_and(|result| result.as_ref().is_ok_and(|status| status.newer));
        let release = self
            .lang
            .text(["Open releases", "前往发布页", "前往發佈頁"]);
        div()
            .id("update-popup")
            .absolute()
            .left(px(28.))
            .top(px(40.))
            .w(px(188.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.line)
            .bg(t.control)
            .shadow_md()
            .occlude()
            .role(Role::Status)
            .text_size(px(11.))
            .line_height(px(16.))
            .child(message)
            .when(has_update, |el| {
                el.child(
                    action_button("update-release", release, t)
                        .on_click(|_, _, cx| cx.open_url(updates::RELEASE_URL)),
                )
            })
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.update_open = false;
                cx.notify();
            }))
    }

    fn theme_button(&self, t: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let mode = ThemeMode::parse(&self.settings.theme);
        let panel = cx.entity().downgrade();
        base_button("theme", mode.label(self.lang), t)
            .size(px(22.))
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(Rgba { a: 0.08, ..t.ink }))
            .child(
                svg()
                    .path(mode.icon().path())
                    .size(px(14.))
                    .text_color(t.ink),
            )
            .tooltip(move |_, cx| {
                cx.new(|cx| {
                    if let Some(panel) = panel.upgrade() {
                        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
                    }
                    ThemeTooltip {
                        panel: panel.clone(),
                    }
                })
                .into()
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.write(
                    |settings| {
                        settings.theme = ThemeMode::parse(&settings.theme).next().setting().into();
                    },
                    cx,
                );
            }))
    }

    fn header(&self, t: Theme, cx: &Context<Self>) -> Div {
        let close = self.lang.text(["Close settings", "关闭设置", "關閉設定"]);
        let github = self
            .lang
            .text(["GitHub repository", "GitHub 仓库", "GitHub 倉庫"]);
        let check = self.lang.text(if self.update_busy {
            ["Checking for updates…", "正在检查更新…", "正在檢查更新…"]
        } else {
            ["Check for updates", "检查更新", "檢查更新"]
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(33.))
            .px(px(2.))
            .pb(px(10.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(t.line)
            .child(
                div()
                    .id("title-drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child("7paws"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        title_button(
                            "check-updates",
                            check,
                            IconName::RefreshCw,
                            false,
                            self.update_busy,
                            t,
                        )
                        .when(self.update_busy, |el| el.opacity(0.6).cursor_default())
                        .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(cx)))
                        .a11y_disabled(self.update_busy),
                    )
                    .child(self.theme_button(t, cx))
                    .child(
                        title_button("github", github, IconName::Github, false, false, t)
                            .on_click(|_, _, cx| cx.open_url(updates::REPOSITORY_URL)),
                    )
                    .child(
                        title_button("close", close, IconName::X, true, false, t)
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    fn menu_row(&self, field: Menu, t: Theme, cx: &Context<Self>) -> Div {
        section(t)
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .child(caption(field.label(self.lang), t))
            .child(self.dropdown(field, 112., t, cx))
    }

    fn dropdown(&self, field: Menu, width: f32, t: Theme, cx: &Context<Self>) -> Div {
        let option = self.current_choice(field);
        let label = field.label(self.lang);
        let name = if let Choice::McpClient(index) = option {
            mcp_config::CLIENTS[index].name.to_owned()
        } else {
            self.choice_label(option)
        };
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let measure = anchor.clone();
        div()
            .w(px(width))
            .flex_shrink_0()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.last() {
                    measure.set(*b);
                }
            })
            .child(
                button(("menu", field as usize), format!("{label}: {name}"), t)
                    .track_focus(&self.triggers[field as usize])
                    .role(Role::ComboBox)
                    .aria_expanded(self.menu.as_ref().is_some_and(|m| m.field == field))
                    .w_full()
                    .h(px(27.))
                    .text_size(px(11.))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(t.control)
                    .border_color(t.line)
                    .when_some(self.choice_swatch(option), |b, color| {
                        b.child(swatch(color, t))
                    })
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .child(
                        svg()
                            .path(IconName::ChevronDown.path())
                            .size(px(12.))
                            .text_color(t.muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_menu(field, anchor.get(), window, cx)
                    })),
            )
    }

    fn popup(&self, menu: &OpenMenu, t: Theme, cx: &Context<Self>) -> Div {
        let grid = menu.field == Menu::Coat;
        let mut list = div()
            .id("choices")
            .track_focus(&self.popup_focus)
            .track_scroll(&self.popup_scroll)
            .role(Role::ListBox)
            .aria_label(menu.field.label(self.lang))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .w(px(match menu.field {
                Menu::Coat | Menu::McpClient => 216.,
                Menu::CaptureBackground => 148.,
                _ => 133.,
            }))
            .max_h(px(260.))
            .overflow_y_scroll()
            .rounded(px(9.))
            .bg(t.paper)
            .border_1()
            .border_color(t.line)
            .shadow_md()
            .occlude();
        let option_button = |index: usize, option: Choice<'static>| {
            let text = self.choice_label(option);
            let selected = option == self.current_choice(menu.field);
            div()
                .id(("option", index))
                .role(Role::ListBoxOption)
                .aria_label(text.clone())
                .aria_selected(selected)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(27.))
                .flex_1()
                .min_w_0()
                .px(px(4.))
                .rounded(px(5.))
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .text_size(px(11.))
                .when(selected, |el| el.border_color(t.muted))
                .when(index == menu.active, |el| {
                    el.bg(t.hover).aria_active_descendant()
                })
                .hover(move |el| el.bg(t.accent_soft))
                .when_some(self.choice_swatch(option), |el, color| {
                    el.child(swatch(color, t))
                })
                .child(div().min_w_0().truncate().child(text))
                .on_click(cx.listener(move |this, _, window, cx| this.choose(option, window, cx)))
        };
        let columns = if grid { 2 } else { 1 };
        for (row, options) in menu.options.chunks(columns).enumerate() {
            list = list.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap(px(2.))
                    .children(
                        options
                            .iter()
                            .enumerate()
                            .map(|(col, option)| option_button(row * columns + col, *option)),
                    )
                    .when(options.len() < columns, |el| el.child(div().flex_1())),
            );
        }
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().inset_0().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_menu(window, cx);
                    cx.stop_propagation();
                }),
            ))
            .child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .attach(menu.anchor, Anchor::BottomRight)
                    .offset(point(px(0.), px(3.)))
                    .child(list),
            )
    }

    fn slider(&self, field: Slider, t: Theme, cx: &Context<Self>) -> Div {
        let label = self.lang.text(match field {
            Slider::Scale => ["Size", "大小", "大小"],
            Slider::Opacity => ["Opacity", "透明度", "透明度"],
        });
        let percent = self
            .drag
            .filter(|d| d.field == field)
            .map_or_else(|| field.percent(&self.settings), |d| d.percent);
        let (lo, hi) = field.range();
        let fraction = (percent - lo) as f32 / (hi - lo) as f32;
        let rail = Rc::new(Cell::new(Bounds::default()));
        let measure = rail.clone();
        let bar = div()
            .relative()
            .w_full()
            .h(px(4.))
            .rounded_full()
            .bg(t.accent_soft)
            .child(
                div()
                    .h_full()
                    .w(relative(fraction))
                    .rounded_full()
                    .bg(t.accent),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .ml(px(-7.))
                    .top(px(-5.))
                    .size(px(14.))
                    .rounded_full()
                    .bg(t.ink)
                    .border_2()
                    .border_color(t.paper),
            );
        let track = div()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.first() {
                    measure.set(*b);
                }
            })
            .id(("slider", field as usize))
            .tab_index(0)
            .role(Role::Slider)
            .aria_label(label)
            .aria_min_numeric_value(lo as f64)
            .aria_max_numeric_value(hi as f64)
            .aria_numeric_value(percent as f64)
            .aria_numeric_value_step(5.)
            .aria_value(format!("{percent}%"))
            .flex()
            .flex_col()
            .justify_center()
            .h(px(21.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |s| s.border_color(t.accent))
            .cursor_pointer()
            .child(bar.mt(px(8.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let mut drag = Drag {
                        field,
                        rail: rail.get(),
                        percent,
                    };
                    drag.percent = drag.preview_at(event.position.x);
                    this.drag = Some(drag);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let value = field.percent(&this.settings);
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => value - 5,
                    "right" | "up" => value + 5,
                    "home" => lo,
                    "end" => hi,
                    _ => return,
                };
                this.write(|s| field.set(s, next), cx);
                cx.stop_propagation();
            }));
        section(t)
            .h(px(65.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(8.))
                    .line_height(px(15.))
                    .child(caption(label, t))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{percent}%")),
                    ),
            )
            .child(track)
    }

    fn drag_events(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        // Window-level release also handles a fast click or a drag that ends off the rail.
        let moved = cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if let Some(drag) = &mut this.drag {
                let percent = drag.preview_at(event.position.x);
                if !event.dragging() {
                    this.drag = None;
                } else if percent != drag.percent {
                    drag.percent = percent;
                } else {
                    return;
                }
                cx.notify();
            }
        });
        let released = cx.listener(|this, event: &MouseUpEvent, _, cx| {
            if event.button == MouseButton::Left
                && let Some(drag) = this.drag.take()
            {
                let percent = drag.preview_at(event.position.x);
                this.write(|s| drag.field.set(s, percent), cx);
            }
        });
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |e, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        moved(e, w, cx);
                    }
                });
                window.on_mouse_event(move |e, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        released(e, w, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn toggle(&self, field: Toggle, t: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let on = field.value(&self.settings);
        let label = field.label(self.lang);
        button(("toggle", field as usize), label, t)
            .w_full()
            .min_w_0()
            .role(Role::Switch)
            .aria_toggled(on.into())
            .min_h(px(27.))
            .px(px(2.))
            .py(px(4.))
            .gap(px(6.))
            .rounded(px(6.))
            .justify_between()
            .flex_shrink_0()
            .child(div().min_w_0().flex_1().child(label))
            .child(
                div()
                    .w(px(30.))
                    .h(px(17.))
                    .flex_shrink_0()
                    .p(px(2.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .bg(if on { t.ink } else { t.off })
                    .when(on, |el| el.justify_end())
                    .child(div().size(px(13.)).rounded_full().bg(if t.paper.r < 0.5 {
                        t.paper
                    } else {
                        rgb(0xffffff)
                    })),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.write(
                    |s| {
                        let enabled = field.value(s);
                        field.set(s, !enabled);
                    },
                    cx,
                );
            }))
    }

    fn footer(&self, t: Theme, cx: &Context<Self>) -> Div {
        let reset = self
            .lang
            .text(["Reset position", "回到右下角", "回到右下角"]);
        let quit = self.lang.text(["Quit", "退出", "結束"]);
        let mut actions = vec![
            (reset, SettingsAction::ResetPosition),
            (quit, SettingsAction::Quit),
        ];
        #[cfg(windows)]
        if desktop_shortcut_available() {
            let shortcut = self.lang.text([
                "Create desktop shortcut",
                "创建桌面快捷方式",
                "建立桌面捷徑",
            ]);
            actions.insert(1, (shortcut, SettingsAction::CreateDesktopShortcut));
        }
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(8.))
            .pt(px(11.))
            .pb(px(2.))
            .border_t_1()
            .border_color(t.line)
            .children(actions.into_iter().map(|(label, action)| {
                button(action.line(), label, t)
                    .flex_1()
                    .h(px(31.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .justify_center()
                    .rounded(px(9.))
                    .border_color(t.line)
                    .bg(t.control)
                    .text_color(if action == SettingsAction::Quit {
                        t.danger
                    } else {
                        t.muted
                    })
                    .child(label)
                    .on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.send_action(action, window, cx)
                        }),
                    )
            }))
    }

    fn reminder_fields(&self, t: Theme) -> Div {
        let text = self.lang.text(["Reminder text", "提醒内容", "提醒內容"]);
        let interval = self
            .lang
            .text(["Interval (minutes)", "间隔（分钟）", "間隔（分鐘）"]);
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(8.))
                    .child(caption(text, t))
                    .child(input_box("reminder-text", &self.reminder_text, t, None)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(8.))
                    .child(caption(interval, t))
                    .child(input_box(
                        "reminder-interval",
                        &self.reminder_interval,
                        t,
                        Some(96.),
                    )),
            )
    }

    fn sync_code_input(&mut self, window: &mut Window, t: Theme, cx: &mut Context<Self>) {
        let label = self.lang.text(["Color code", "毛色码", "毛色碼"]);
        let placeholder = self.lang.text([
            "Color code (paste, then import)",
            "毛色码（粘贴后点导入）",
            "毛色碼（貼上後點匯入）",
        ]);
        self.coat_code.update(cx, |state, cx| {
            if state.presentation().placeholder().as_ref() != placeholder {
                state.set_placeholder(placeholder, window, cx);
            }
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
            );
            state.set_editor_style(InputEditorStyle {
                foreground: t.ink.into(),
                muted_foreground: t.muted.into(),
                background: t.control.into(),
                caret: t.ink.into(),
                selection: t.accent_soft.into(),
                ..Default::default()
            });
        });
    }

    fn sync_reminder_inputs(&mut self, window: &mut Window, t: Theme, cx: &mut Context<Self>) {
        let text_label = self.lang.text(["Reminder text", "提醒内容", "提醒內容"]);
        let interval_label = self
            .lang
            .text(["Interval (minutes)", "间隔（分钟）", "間隔（分鐘）"]);
        for (input, value, label) in [
            (
                &self.reminder_text,
                self.settings.reminder_text.replace(['\r', '\n'], ""),
                text_label,
            ),
            (
                &self.reminder_interval,
                self.settings.reminder_interval_minutes.to_string(),
                interval_label,
            ),
        ] {
            input.update(cx, |state, cx| {
                if !state.focus_handle(cx).is_focused(window) && state.value().as_ref() != value {
                    state.set_value(value, window, cx);
                }
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
                );
                state.set_editor_style(InputEditorStyle {
                    foreground: t.ink.into(),
                    muted_foreground: t.muted.into(),
                    background: t.control.into(),
                    caret: t.ink.into(),
                    selection: t.accent_soft.into(),
                    ..Default::default()
                });
            });
        }
        let placeholder =
            self.lang
                .text(["e.g. Time for water", "例如：该喝水了", "例如：該喝水了"]);
        self.reminder_text.update(cx, |state, cx| {
            if state.presentation().placeholder().as_ref() != placeholder {
                state.set_placeholder(placeholder, window, cx);
            }
        });
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::for_setting(&self.settings.theme, window.appearance());
        self.sync_reminder_inputs(window, t, cx);
        self.sync_cat_inputs(window, t, cx);
        self.sync_code_input(window, t, cx);
        let body = div()
            .id("body")
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .pr(px(10.))
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll)
            .child(self.coat_grid(t, cx))
            .when(self.active_cat().is_some(), |el| {
                el.child(self.custom_controls(t, cx))
            })
            .child(self.mcp_controls(t, cx))
            .child(self.slider(Slider::Scale, t, cx))
            .child(self.slider(Slider::Opacity, t, cx))
            .children(
                [Menu::Language, Menu::Layout, Menu::Sleep]
                    .map(|field| self.menu_row(field, t, cx)),
            )
            .child(
                section(t)
                    .gap(px(2.))
                    .child(div().pb(px(8.)).child(caption(
                        self.lang.text(["Live capture", "直播采集", "直播擷取"]),
                        t,
                    )))
                    .child(self.toggle(Toggle::StreamBackdrop, t, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .mb(px(8.))
                            .child(caption(Menu::CaptureBackground.label(self.lang), t))
                            .child(self.dropdown(Menu::CaptureBackground, 112., t, cx)),
                    ),
            )
            .child(
                section(t)
                    .gap(px(2.))
                    .children(Toggle::GENERAL.map(|field| self.toggle(field, t, cx))),
            )
            .child(
                section(t)
                    .child(div().pb(px(8.)).child(caption(
                        self.lang.text(["Reminders", "定时提醒", "定時提醒"]),
                        t,
                    )))
                    .child(self.toggle(Toggle::ReminderVoice, t, cx))
                    .child(self.toggle(Toggle::ReminderBubble, t, cx))
                    .child(self.reminder_fields(t)),
            )
            .child(self.input_permissions(t, cx));
        div()
            .id("settings")
            .relative()
            .size_full()
            .tab_group()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .flex()
            .flex_col()
            .overflow_hidden()
            .px(px(13.))
            .pt(px(12.))
            .pb(px(11.))
            .rounded(px(16.))
            .border_1()
            .border_color(t.line)
            .bg(t.paper)
            .text_color(t.ink)
            .font_family("Segoe UI")
            .text_size(px(12.))
            .line_height(px(16.))
            .child(self.header(t, cx))
            .child(
                div()
                    .id("scroll-area")
                    .relative()
                    .flex()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body)
                    .child(
                        Scrollbar::vertical(&self.body_scroll)
                            .id("settings-scrollbar")
                            .mode(ScrollbarMode::Always)
                            .styles(|style| {
                                style
                                    .track(|track| {
                                        track
                                            .width(px(6.))
                                            .bg(transparent_black())
                                            .border_color(transparent_black())
                                    })
                                    .thumb(|thumb| {
                                        thumb
                                            .width(px(6.))
                                            .inset(px(0.))
                                            .radius(px(3.))
                                            .bg(Rgba { a: 0.24, ..t.ink })
                                    })
                            }),
                    ),
            )
            .when_some(
                self.problem.filter(|error| *error != Problem::InvalidCode),
                |el, error| {
                    el.child(
                        div()
                            .text_size(px(11.))
                            .text_color(t.danger)
                            .child(self.lang.text(match error {
                                Problem::Read => [
                                    "Could not read settings.",
                                    "无法读取设置。",
                                    "無法讀取設定。",
                                ],
                                Problem::Write => [
                                    "Could not save this change.",
                                    "未能保存更改。",
                                    "未能儲存變更。",
                                ],
                                Problem::CatsRead => [
                                    "Could not read custom cats.",
                                    "无法读取自定义猫。",
                                    "無法讀取自訂貓。",
                                ],
                                Problem::CatWrite => [
                                    "Could not save this appearance.",
                                    "未能保存外观。",
                                    "未能儲存外觀。",
                                ],
                                Problem::InvalidCode => [
                                    "Invalid appearance JSON.",
                                    "外观代码不是有效的 JSON 对象。",
                                    "外觀代碼不是有效的 JSON 物件。",
                                ],
                                Problem::Clipboard => [
                                    "No text available to copy or paste.",
                                    "未能复制或粘贴文本。",
                                    "未能複製或貼上文字。",
                                ],
                                Problem::Disconnected => [
                                    "The pet is no longer connected.",
                                    "与小猫的连接已断开。",
                                    "與小貓的連線已中斷。",
                                ],
                            })),
                    )
                },
            )
            .when_some(self.photo_error.as_ref(), |el, error| {
                el.child(div().text_size(px(11.)).text_color(t.danger).child(format!(
                        "{} {error}",
                        self.lang.text([
                            "Could not read photo:",
                            "无法读取照片：",
                            "無法讀取照片："
                        ])
                    )))
            })
            .when_some(self.notice, |el, notice| {
                el.child(
                    div()
                        .py(px(5.))
                        .text_size(px(11.))
                        .text_color(t.muted)
                        .child(notice),
                )
            })
            .when(self.action_pipe, |el| el.child(self.footer(t, cx)))
            .child(
                div()
                    .h(px(20.))
                    .pt(px(6.))
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(t.muted)
                    .text_center()
                    .child(format!("7paws v{}", env!("CARGO_PKG_VERSION"))),
            )
            .when_some(self.color.as_ref(), |el, color| {
                el.child(self.color_popup(color, t, cx))
            })
            .when_some(self.menu.as_ref(), |el, menu| {
                el.child(self.popup(menu, t, cx))
            })
            .when(self.update_open, |el| el.child(self.update_popup(t, cx)))
            .child(self.drag_events(cx))
    }
}

fn section(t: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .py(px(10.))
        .px(px(2.))
        .border_b_1()
        .border_color(t.line)
}

fn input_box(
    id: &'static str,
    input: &Entity<InputState>,
    t: Theme,
    width: Option<f32>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(29.))
        .w_full()
        .text_size(px(11.))
        .when_some(width, |el, width| el.w(px(width)))
        .px(px(8.))
        .py(px(5.))
        .rounded(px(9.))
        .bg(t.control)
        .border_1()
        .border_color(t.line)
        .child(Input::new(input))
}

fn title_button(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    quiet: bool,
    spinning: bool,
    t: Theme,
) -> Stateful<Div> {
    let color = if quiet { t.muted } else { t.ink };
    base_button(id, label, t)
        .size(px(22.))
        .justify_center()
        .rounded_full()
        .bg(Rgba {
            a: if quiet { 0.08 } else { 0. },
            ..t.ink
        })
        .hover(move |style| {
            style.bg(Rgba {
                a: if quiet { 0.16 } else { 0.08 },
                ..t.ink
            })
        })
        .child(
            svg()
                .path(icon.path())
                .size(px(14.))
                .text_color(color)
                .when(spinning, |svg| {
                    svg.with_timed_transformation(TimedTransformation::rotation(
                        Duration::from_millis(800),
                        Transformation::default(),
                    ))
                }),
        )
        .tooltip(move |_, cx| cx.new(|_| HeaderTooltip { label, theme: t }).into())
}

fn action_button(id: &'static str, label: &'static str, t: Theme) -> Stateful<Div> {
    button(id, label, t)
        .h(px(31.))
        .px(px(8.))
        .justify_center()
        .rounded(px(9.))
        .border_color(t.line)
        .bg(t.control)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn caption(text: &'static str, t: Theme) -> Div {
    div()
        .text_size(px(11.))
        .line_height(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.muted)
        .child(text)
}

fn swatch(color: u32, t: Theme) -> Div {
    div()
        .size(px(13.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
        .border_1()
        .border_color(t.line)
}

fn button(id: impl Into<ElementId>, name: impl Into<SharedString>, t: Theme) -> Stateful<Div> {
    base_button(id, name, t).hover(move |style| style.bg(t.hover))
}

// GPUI accepts one hover style, so specialized buttons start without it.
fn base_button(id: impl Into<ElementId>, name: impl Into<SharedString>, t: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .role(Role::Button)
        .aria_label(name)
        .flex()
        .items_center()
        .cursor_pointer()
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |s| s.border_color(t.accent))
}
