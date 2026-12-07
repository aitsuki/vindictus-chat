use crate::{
    PRODUCT, VERSION,
    config::{Config, parse_hotkey},
    diagnostics::log,
    filter::{Filter, ReplacementProblem},
    native::{Desktop, HotkeyPause},
    palette,
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
};
use std::{cell::RefCell, rc::Rc};

pub type SharedConfig = Rc<RefCell<Config>>;

fn settings_title() -> String {
    format!("{PRODUCT} v{VERSION}")
}

pub fn open(
    filter: Rc<Filter>,
    config: SharedConfig,
    desktop: Desktop,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<Root>> {
    let size = size(px(640.), px(594.));
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(settings_title().into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        window_min_size: Some(gpui::size(px(480.), px(460.))),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let settings = cx.new(|cx| Settings::new(filter, config, desktop, window, cx));
        cx.new(|cx| Root::new(settings, window, cx))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShortcutSlot {
    Primary,
    Backup,
}

struct Settings {
    filter: Rc<Filter>,
    config: SharedConfig,
    desktop: Desktop,
    recorder_focus: FocusHandle,
    recording: Option<(ShortcutSlot, HotkeyPause)>,
    search: Entity<InputState>,
    replacement: Entity<InputState>,
    matching: Vec<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    key_notice: String,
    word_notice: Option<(SharedString, String)>,
    _search: Subscription,
    _replacement: Subscription,
    _recorder_blur: Subscription,
    _window_activation: Subscription,
}

impl Settings {
    fn new(
        filter: Rc<Filter>,
        config: SharedConfig,
        desktop: Desktop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let recorder_focus = cx.focus_handle();
        let recorder_blur = cx.on_blur(&recorder_focus, window, |this, _, cx| {
            this.cancel_recording(cx);
        });
        let window_activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_recording(cx);
            }
        });
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("输入整句话，查看命中的敏感词…"));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder("输入替换词"));
        let replacement_subscription = cx.subscribe(&replacement, |this, input, event, cx| {
            if let InputEvent::Change = event {
                let value = input.read(cx).value();
                if this
                    .word_notice
                    .as_ref()
                    .is_some_and(|(for_value, _)| for_value != &value)
                {
                    this.word_notice = None;
                }
                cx.notify();
            }
        });
        let subscription = cx.subscribe_in(&search, window, |this, search, event, _, cx| {
            if let InputEvent::Change = event {
                let value = search.read(cx).value();
                this.update_search(&value);
                cx.notify();
            }
        });
        let matching = (0..filter.catalogue.len()).collect();
        Self {
            filter,
            config,
            desktop,
            recorder_focus,
            recording: None,
            search,
            replacement,
            matching,
            selected: None,
            scroll: UniformListScrollHandle::default(),
            key_notice: String::new(),
            word_notice: None,
            _search: subscription,
            _replacement: replacement_subscription,
            _recorder_blur: recorder_blur,
            _window_activation: window_activation,
        }
    }

    fn update_search(&mut self, input: &str) {
        self.matching = if input.trim().is_empty() {
            (0..self.filter.catalogue.len()).collect()
        } else {
            self.filter.matching_words(input)
        };
        if self
            .selected
            .is_some_and(|index| !self.matching.contains(&index))
        {
            self.selected = None;
        }
        self.word_notice = None;
        if !self.matching.is_empty() {
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
    }

    fn select(&mut self, index: usize, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        self.word_notice = None;
        let word = &self.filter.catalogue[index];
        let value = self
            .config
            .borrow()
            .replacements
            .get(&word.key)
            .unwrap_or(&word.default)
            .clone();
        self.replacement.update(cx, |input, cx| {
            input.set_value(value, window, cx);
            if focus {
                input.focus(window, cx);
            }
        });
        cx.notify();
    }

    fn begin_recording(&mut self, slot: ShortcutSlot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((current, _)) = &mut self.recording {
            if *current == slot {
                self.cancel_recording(cx);
                return;
            }
            *current = slot;
        } else {
            self.recording = Some((slot, self.desktop.pause_hotkeys()));
        }
        self.key_notice = match slot {
            ShortcutSlot::Primary => "请按下快捷键，Esc 取消。",
            ShortcutSlot::Backup => "请按下快捷键，Backspace 清除，Esc 取消。",
        }
        .into();
        self.recorder_focus.focus(window);
        cx.notify();
    }

    fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            self.key_notice = "已取消录入。".into();
            cx.notify();
        }
    }

    fn record_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&(slot, _)) = self.recording.as_ref() else {
            return;
        };
        if !self.recorder_focus.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        if event.keystroke.key == "escape" {
            self.cancel_recording(cx);
            return;
        }
        let key = &event.keystroke;
        if key.key == "backspace" && key.modifiers == Modifiers::default() {
            match slot {
                ShortcutSlot::Backup => self.commit_shortcut(slot, String::new(), cx),
                ShortcutSlot::Primary => {
                    self.key_notice = "主快捷键不能清除。请按下新的快捷键，或按 Esc 取消。".into();
                    cx.notify();
                }
            }
            return;
        }
        let mut parts = Vec::new();
        if key.modifiers.control {
            parts.push("Ctrl".to_owned());
        }
        if key.modifiers.alt {
            parts.push("Alt".to_owned());
        }
        if key.modifiers.shift {
            parts.push("Shift".to_owned());
        }
        if key.modifiers.platform {
            parts.push("Win".to_owned());
        }
        parts.push(match key.key.as_str() {
            "insert" => "Ins".into(),
            "delete" => "Del".into(),
            "pageup" => "PgUp".into(),
            "pagedown" => "PgDn".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "space" => "Space".into(),
            key => key.to_ascii_uppercase(),
        });
        let label = parts.join("+");
        if parse_hotkey(&label).is_ok() {
            self.commit_shortcut(slot, label, cx);
        } else {
            self.key_notice = "不支持这个快捷键，请尝试 Ins、F8 或 Ctrl+Shift+K。".into();
            cx.notify();
        }
    }

    fn shortcut_control(&self, slot: ShortcutSlot, cx: &Context<Self>) -> AnyElement {
        let config = self.config.borrow();
        let (id, title, value) = match slot {
            ShortcutSlot::Primary => ("record-primary", "主快捷键", &config.primary),
            ShortcutSlot::Backup => ("record-backup", "备用快捷键", &config.backup),
        };
        let active = self
            .recording
            .as_ref()
            .is_some_and(|(recording, _)| *recording == slot);
        let current = if value.is_empty() { "未设置" } else { value };
        div()
            .flex_1()
            .min_w_0()
            .text_sm()
            .child(title)
            .child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .h(px(28.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(palette::BORDER))
                    .bg(if active {
                        rgb(palette::SELECTED)
                    } else {
                        rgb(palette::PANEL)
                    })
                    .hover(|style| style.bg(rgb(palette::HOVER)))
                    .cursor_pointer()
                    .child(div().min_w_0().truncate().child(current.to_owned()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(palette::MUTED))
                            .child(if active { "录入中…" } else { "录入" }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_recording(slot, window, cx)
                    })),
            )
            .into_any_element()
    }

    fn commit_shortcut(&mut self, slot: ShortcutSlot, label: String, cx: &mut Context<Self>) {
        // Restore the old registrations before attempting the change, so the
        // native registration transaction can roll them back on conflict.
        self.recording = None;
        let previous = self.config.borrow().clone();
        let mut next = previous.clone();
        let cleared = slot == ShortcutSlot::Backup && label.is_empty();
        match slot {
            ShortcutSlot::Primary => next.primary = label,
            ShortcutSlot::Backup => next.backup = label,
        }
        self.key_notice = match self.desktop.apply_hotkeys(&next) {
            Err(error) => format!("{error:#}"),
            Ok(()) => match next.save() {
                Ok(()) => {
                    *self.config.borrow_mut() = next;
                    if cleared {
                        "已清除备用快捷键。"
                    } else {
                        "快捷键已保存并生效。"
                    }
                    .into()
                }
                Err(error) => {
                    if self.desktop.apply_hotkeys(&previous).is_err() {
                        log("settings: failed to restore old hotkeys");
                    }
                    log("settings: failed to save shortcut configuration");
                    error.to_string()
                }
            },
        };
        cx.notify();
    }

    fn describe_problem(&self, problem: ReplacementProblem) -> String {
        match problem {
            ReplacementProblem::Empty => "请输入替换词。".into(),
            ReplacementProblem::Multiline => "替换词不能换行。".into(),
            ReplacementProblem::ControlCharacter => "替换词不能含制表符等控制字符。".into(),
            ReplacementProblem::SlashCommand => "替换词不能以 / 开头。".into(),
            ReplacementProblem::TooLong(length) => {
                format!("替换词太长：当前 {length} 个 UTF-16 单元，最多 64 个。")
            }
            ReplacementProblem::Matches {
                words,
                skipped_separators,
            } => {
                let words = words
                    .iter()
                    .map(|&word| format!("「{}」", self.filter.catalogue[word].text))
                    .collect::<Vec<_>>()
                    .join("、");
                if skipped_separators {
                    format!("命中{words}：匹配时会忽略空格和部分标点，不能保存为替换词。")
                } else {
                    format!("命中{words}，不能保存为替换词。")
                }
            }
        }
    }

    fn save_word(&mut self, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected else { return };
        let word = &self.filter.catalogue[index];
        let value = self.replacement.read(cx).value();
        let default = reset || value.trim() == word.default;
        if !reset && self.filter.replacement_problem(&value).is_some() {
            cx.notify();
            return;
        }
        let mut next = self.config.borrow().clone();
        if default {
            next.replacements.remove(&word.key);
        } else {
            next.replacements
                .insert(word.key.clone(), value.trim().into());
        }
        match next.save() {
            Ok(()) => {
                *self.config.borrow_mut() = next;
                self.select(index, false, window, cx);
                let value = self.replacement.read(cx).value();
                let notice = if default {
                    "已恢复默认星号"
                } else {
                    "替换词已保存"
                };
                self.word_notice = Some((value, notice.into()));
            }
            Err(error) => {
                log("settings: failed to save replacement configuration");
                self.word_notice = Some((value, error.to_string()));
            }
        }
        cx.notify();
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = rgb(palette::MUTED);
        let replacement = self.replacement.read(cx).value();
        let problem = self
            .selected
            .and_then(|_| self.filter.replacement_problem(&replacement));
        let can_save = self.selected.is_some() && problem.is_none();
        let notice = problem
            .map(|problem| self.describe_problem(problem))
            .or_else(|| {
                self.word_notice
                    .as_ref()
                    .filter(|(value, _)| value == &replacement)
                    .map(|(_, message)| message.clone())
            });
        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(palette::TITLE))
            .border_b_1()
            .border_color(rgb(palette::BORDER))
            .child(
                div()
                    .flex_1()
                    .font_semibold()
                    .window_control_area(WindowControlArea::Drag)
                    .child(settings_title()),
            )
            .child(
                Button::new("close-settings")
                    .small()
                    .label("关闭")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_recording(cx);
                        window.remove_window();
                    })),
            );
        let shortcuts = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_shrink_0()
            .child(div().font_semibold().child("快捷键"))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(self.shortcut_control(ShortcutSlot::Primary, cx))
                    .child(self.shortcut_control(ShortcutSlot::Backup, cx)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(if self.key_notice.is_empty() {
                        "点击录入后直接按键，成功后自动保存。录入备用键时按 Backspace 清除。"
                            .to_owned()
                    } else {
                        self.key_notice.clone()
                    }),
            );
        let list = uniform_list(
            "word-list",
            self.matching.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let config = this.config.borrow();
                range
                    .filter_map(|row| this.matching.get(row).copied())
                    .map(|index| {
                        let word = &this.filter.catalogue[index];
                        let replacement = config
                            .replacements
                            .get(&word.key)
                            .unwrap_or(&word.default)
                            .clone();
                        div()
                            .id(index)
                            .w_full()
                            .h(px(30.))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(rgb(palette::DIVIDER))
                            .when(this.selected == Some(index), |row| {
                                row.bg(rgb(palette::SELECTED))
                            })
                            .hover(|row| row.bg(rgb(palette::HOVER)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select(index, true, window, cx)
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(word.text.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(palette::MUTED))
                                    .child(replacement),
                            )
                    })
                    .collect()
            }),
        )
        .track_scroll(self.scroll.clone())
        .size_full()
        .text_sm();
        let selected = self
            .selected
            .map(|index| self.filter.catalogue[index].text.clone());
        let words =
            div()
                .flex()
                .flex_col()
                .min_h_0()
                .flex_1()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().font_semibold().child("敏感词替换"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("{} 项", self.matching.len())),
                        ),
                )
                .child(Input::new(&self.search).small())
                .child(
                    div()
                        .border_1()
                        .border_color(rgb(palette::BORDER))
                        .rounded_md()
                        .bg(rgb(palette::PANEL))
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(if self.matching.is_empty() {
                            div()
                                .p_3()
                                .text_sm()
                                .text_color(muted)
                                .child("这句话没有命中敏感词")
                                .into_any_element()
                        } else {
                            list.into_any_element()
                        }),
                )
                .child(div().text_xs().text_color(muted).truncate().child(
                    selected.as_ref().map_or_else(
                        || "选中列表中的词后，即可编辑替换内容。".into(),
                        |word| format!("正在编辑：{word}"),
                    ),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.replacement)
                                    .small()
                                    .disabled(selected.is_none()),
                            ),
                        )
                        .child(
                            Button::new("save-word")
                                .small()
                                .primary()
                                .label("保存替换词")
                                .disabled(!can_save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_word(false, window, cx)
                                })),
                        )
                        .child(
                            Button::new("reset-word")
                                .small()
                                .label("恢复星号")
                                .disabled(selected.is_none())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_word(true, window, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .id("replacement-notice")
                        .min_h(px(16.))
                        .max_h(px(64.))
                        .flex_shrink_0()
                        .overflow_y_scroll()
                        .text_xs()
                        .text_color(rgb(palette::INK))
                        .children(notice),
                );
        div()
            .id("settings-panel")
            .track_focus(&self.recorder_focus)
            .on_key_down(cx.listener(Self::record_key))
            .size_full()
            .bg(rgb(palette::SURFACE))
            .text_color(rgb(palette::INK))
            .flex()
            .flex_col()
            .child(title)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .p_4()
                    .child(shortcuts)
                    .child(words),
            )
    }
}
