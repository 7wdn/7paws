use std::{
    cell::Cell,
    io::{self, ErrorKind, Write},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use gpui_kit::assets::IconName;
use gpui_kit::{prelude::*, *};
use sevenpaws_config::{AppSettings, try_load, update};
use sevenpaws_ui_protocol::SettingsAction;

use crate::{
    controls::{Choice, Lang, Menu, Slider, Toggle},
    theme::Theme,
};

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
}

pub struct SettingsPanel {
    path: PathBuf,
    action_pipe: bool,
    settings: AppSettings,
    lang: Lang,
    focus: FocusHandle,
    triggers: [FocusHandle; Menu::COUNT],
    popup_focus: FocusHandle,
    menu: Option<OpenMenu>,
    drag: Option<Drag>,
    problem: Option<Problem>,
    _reload: Task<()>,
}

impl SettingsPanel {
    pub fn new(
        path: PathBuf,
        action_pipe: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (settings, problem) = match try_load(&path) {
            Ok(s) => (s, None),
            Err(e) => (
                AppSettings::default(),
                (e.kind() != ErrorKind::NotFound).then_some(Problem::Read),
            ),
        };
        let focus = cx.focus_handle();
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
            lang: Lang::for_settings(&settings),
            settings,
            focus,
            triggers: std::array::from_fn(|_| cx.focus_handle()),
            popup_focus: cx.focus_handle(),
            menu: None,
            drag: None,
            problem,
            _reload: reload,
        }
    }

    fn adopt(&mut self, next: AppSettings) {
        if self.settings.language != next.language {
            self.lang = Lang::for_settings(&next);
        }
        self.settings = next;
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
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
        let options = field.options();
        let active = options
            .iter()
            .position(|o| *o == field.current(&self.settings))
            .unwrap_or(0);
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
        self.write(|s| option.set(s), cx);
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
                if self.menu.is_some() {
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
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    fn header(&self, t: Theme) -> Div {
        let title = self.lang.text(["Settings", "设置", "設定"]);
        let close = self.lang.text(["Close settings", "关闭设置", "關閉設定"]);
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(34.))
            .pb(px(8.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(t.line)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child("7paws"),
                    )
                    .child(div().text_size(px(11.)).text_color(t.muted).child(title)),
            )
            .child(
                button("close", close, t)
                    .size(px(22.))
                    .justify_center()
                    .rounded_full()
                    .bg(t.hover)
                    .child(svg().path(IconName::X.path()).size(px(13.)))
                    .on_click(|_, window, _| window.remove_window()),
            )
    }

    fn menu_row(&self, field: Menu, t: Theme, cx: &Context<Self>) -> Div {
        let option = field.current(&self.settings);
        let label = field.label(self.lang);
        let name = option.label(self.lang);
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let measure = anchor.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .h(px(41.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(t.line)
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.last() {
                    measure.set(*b);
                }
            })
            .child(caption(label, t))
            .child(
                button(("menu", field as usize), format!("{label}: {name}"), t)
                    .track_focus(&self.triggers[field as usize])
                    .role(Role::ComboBox)
                    .aria_expanded(self.menu.as_ref().is_some_and(|m| m.field == field))
                    .w(px(if field == Menu::CaptureBackground {
                        148.
                    } else {
                        133.
                    }))
                    .h(px(26.))
                    .px(px(7.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(t.control)
                    .border_color(t.line)
                    .when_some(option.swatch(), |b, color| b.child(swatch(color, t)))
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
            .role(Role::ListBox)
            .aria_label(menu.field.label(self.lang))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .w(px(match menu.field {
                Menu::Coat => 216.,
                Menu::CaptureBackground => 148.,
                _ => 133.,
            }))
            .rounded(px(9.))
            .bg(t.paper)
            .border_1()
            .border_color(t.line)
            .shadow_md()
            .occlude();
        let option_button = |index: usize, option: Choice<'static>| {
            let text = option.label(self.lang);
            let selected = option == menu.field.current(&self.settings);
            div()
                .id(("option", index))
                .role(Role::ListBoxOption)
                .aria_label(text.clone())
                .aria_selected(selected)
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(24.))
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
                .when_some(option.swatch(), |el, color| el.child(swatch(color, t)))
                .child(div().min_w_0().truncate().child(text))
                .on_click(cx.listener(move |this, _, window, cx| this.choose(option, window, cx)))
        };
        let columns = if grid { 2 } else { 1 };
        for (row, options) in menu.options.chunks(columns).enumerate() {
            list = list.child(
                div()
                    .flex()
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
            .px(px(7.))
            .h(px(21.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |s| s.border_color(t.accent))
            .cursor_pointer()
            .child(bar)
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
        div()
            .flex()
            .flex_col()
            .justify_center()
            .h(px(49.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(t.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(label, t))
                    .child(
                        div()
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
            .role(Role::Switch)
            .aria_toggled(on.into())
            .h(px(27.))
            .px(px(2.))
            .rounded(px(6.))
            .justify_between()
            .flex_shrink_0()
            .child(label)
            .child(
                div()
                    .w(px(28.))
                    .h(px(16.))
                    .p(px(2.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .bg(if on { t.accent } else { t.off })
                    .when(on, |el| el.justify_end())
                    .child(div().size(px(12.)).rounded_full().bg(rgb(0xffffff))),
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
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(8.))
            .pt(px(8.))
            .border_t_1()
            .border_color(t.line)
            .children(
                [
                    (reset, SettingsAction::ResetPosition),
                    (quit, SettingsAction::Quit),
                ]
                .map(|(label, action)| {
                    button(action.line(), label, t)
                        .flex_1()
                        .h(px(28.))
                        .justify_center()
                        .rounded(px(6.))
                        .border_color(t.line)
                        .bg(t.control)
                        .when(action == SettingsAction::Quit, |el| el.text_color(t.danger))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send_action(action, window, cx)
                        }))
                }),
            )
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::for_window(window.appearance());
        let body = div()
            .id("body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(self.menu_row(Menu::Coat, t, cx))
            .child(self.slider(Slider::Scale, t, cx))
            .child(self.slider(Slider::Opacity, t, cx))
            .children([Menu::Language, Menu::Layout, Menu::Sleep].map(|m| self.menu_row(m, t, cx)))
            .child(
                div()
                    .pt(px(6.))
                    .flex_shrink_0()
                    .children(Toggle::GENERAL.map(|f| self.toggle(f, t, cx))),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(t.line)
                    .pt(px(8.))
                    .child(caption(
                        self.lang.text(["Live capture", "直播采集", "直播擷取"]),
                        t,
                    ))
                    .child(self.toggle(Toggle::StreamBackdrop, t, cx))
                    .child(self.menu_row(Menu::CaptureBackground, t, cx)),
            );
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
            .py(px(11.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.line)
            .bg(t.paper)
            .text_color(t.ink)
            .text_size(px(12.))
            .line_height(px(16.))
            .child(self.header(t))
            .child(body)
            .when_some(self.problem, |el, error| {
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
                            Problem::Disconnected => [
                                "The pet is no longer connected.",
                                "与小猫的连接已断开。",
                                "與小貓的連線已中斷。",
                            ],
                        })),
                )
            })
            .when(self.action_pipe, |el| el.child(self.footer(t, cx)))
            .when_some(self.menu.as_ref(), |el, menu| {
                el.child(self.popup(menu, t, cx))
            })
            .child(self.drag_events(cx))
    }
}

fn caption(text: &'static str, t: Theme) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.muted)
        .child(text)
}

fn swatch(color: u32, t: Theme) -> Div {
    div()
        .size(px(12.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
        .border_1()
        .border_color(t.line)
}

fn button(id: impl Into<ElementId>, name: impl Into<SharedString>, t: Theme) -> Stateful<Div> {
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
        .hover(move |s| s.bg(t.hover))
}
