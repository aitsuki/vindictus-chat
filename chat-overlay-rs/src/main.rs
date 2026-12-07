#![windows_subsystem = "windows"]

mod clipboard;
mod config;
mod diagnostics;
mod filter;
mod history;
mod native;
mod palette;
mod settings;

use clipboard::Paste;
use config::Config;
use diagnostics::log;
use filter::{Filter, Preview, PreviewMark};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
};
use history::History;
use native::{COMPACT_HEIGHT, DEFAULT_WIDTH, Desktop, Event, Game};
use settings::SharedConfig;
use std::{
    cell::RefCell,
    ptr::null_mut,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};

const LIMIT: usize = 1024;
const PRODUCT: &str = "VindictusChat";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let _instance = match native::SingleInstance::acquire() {
        Ok(Some(instance)) => instance,
        Ok(None) => return,
        Err(error) => {
            log(format_args!(
                "single-instance initialization failed: {error}"
            ));
            native::show_fatal("无法初始化聊天悬浮框，请查看诊断日志。");
            return;
        }
    };
    log(format_args!("starting {PRODUCT} {VERSION}"));
    std::panic::set_hook(Box::new(|info| {
        if let Some(location) = info.location() {
            log(format_args!(
                "panic at {}:{}",
                location.file(),
                location.line()
            ));
        } else {
            log("panic (no source location)");
        }
    }));
    let filter = match Filter::load() {
        Ok(filter) => filter,
        Err(error) => {
            log(format_args!("word list initialization failed: {error}"));
            native::show_fatal("无法加载内置词表。");
            return;
        }
    };
    let config = Rc::new(RefCell::new(Config::load(&filter)));
    let filter = Rc::new(filter);
    Application::new().run(move |cx| {
        gpui_component::init(cx);
        palette::apply(cx);
        let bounds = Bounds::centered(
            None,
            size(px(DEFAULT_WIDTH as f32), px(COMPACT_HEIGHT as f32)),
            cx,
        );
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(PRODUCT.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(300.), px(44.))),
            is_minimizable: false,
            show: false,
            focus: false,
            ..Default::default()
        };
        if let Err(error) = cx.open_window(options, |window, cx| {
            let (tx, rx) = mpsc::channel();
            let desktop = Desktop::attach(window, tx, &config.borrow());
            let editor = cx.new(|cx| Editor::new(window, cx, filter, config, desktop, rx));
            cx.new(|cx| Root::new(editor, window, cx))
        }) {
            log(format_args!("window initialization failed: {error:#}"));
            native::show_fatal("无法打开聊天悬浮框，请查看诊断日志。");
            cx.quit();
        }
    });
    log("overlay exited");
}

struct Editor {
    input: Entity<InputState>,
    filter: Rc<Filter>,
    config: SharedConfig,
    settings_window: Option<WindowHandle<Root>>,
    history: History,
    desktop: Option<Desktop>,
    game: Option<Game>,
    last_foreground: bool,
    follow_at: Instant,
    send: Option<Dispatch>,
    _input_events: Subscription,
}

impl Editor {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        filter: Rc<Filter>,
        config: SharedConfig,
        desktop: anyhow::Result<Desktop>,
        rx: mpsc::Receiver<Event>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入单行聊天正文…")
                .validate(|s, _| {
                    s.encode_utf16().count() <= LIMIT && !s.chars().any(char::is_control)
                })
        });
        let input_events = cx.subscribe(&input, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let desktop = match desktop {
            Ok(desktop) => {
                let native = desktop.clone();
                cx.spawn_in(window, async move |editor, cx| {
                    native.configure_frame();
                    loop {
                        let alive = cx
                            .update(|window, cx| {
                                editor.update(cx, |editor, cx| editor.tick(&rx, window, cx))
                            })
                            .is_ok_and(|result| result.is_ok());
                        native.apply_window_actions();
                        if !alive {
                            break;
                        }
                        Timer::after(Duration::from_millis(32)).await;
                    }
                })
                .detach();
                Some(desktop)
            }
            Err(error) => {
                log(format_args!("native initialization failed: {error:#}"));
                cx.defer(|cx| {
                    native::show_fatal("无法初始化 Windows 托盘悬浮窗，请查看诊断日志。");
                    cx.quit();
                });
                None
            }
        };
        Self {
            input,
            filter,
            config,
            settings_window: None,
            history: History::default(),
            desktop,
            game: None,
            last_foreground: false,
            follow_at: Instant::now(),
            send: None,
            _input_events: input_events,
        }
    }

    fn tick(&mut self, rx: &mpsc::Receiver<Event>, window: &mut Window, cx: &mut Context<Self>) {
        for event in rx.try_iter().take(32) {
            if self.send.is_some() {
                continue;
            }
            match event {
                Event::Hotkey => self.on_hotkey(window, cx),
                Event::Preview => {
                    self.game = None;
                    self.show(null_mut(), window, cx);
                }
                Event::Settings => self.open_settings(cx),
                Event::Confirm => self.start_send(cx),
                Event::Dismiss => self.hide(cx),
                Event::Exit => {
                    self.desktop.as_ref().unwrap().remove_tray();
                    cx.quit();
                    return;
                }
                Event::SavePosition => {
                    if let Some(desktop) = &self.desktop {
                        desktop.save_position();
                    }
                }
            }
        }
        if self.send.is_some() {
            self.advance_send(window, cx);
        } else if self.follow_at <= Instant::now() {
            self.follow_at = Instant::now() + Duration::from_millis(125);
            self.follow(cx);
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_window.is_some_and(|handle| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        }) {
            return;
        }
        let Some(desktop) = self.desktop.clone() else {
            return;
        };
        match settings::open(self.filter.clone(), self.config.clone(), desktop, cx) {
            Ok(handle) => {
                self.settings_window = Some(handle);
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
            Err(error) => {
                log(format_args!("settings window failed: {error:#}"));
                self.settings_window = None;
            }
        }
    }

    fn on_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let desktop = self.desktop.as_ref().unwrap();
        let foreground = native::foreground();
        if foreground == desktop.hwnd() && desktop.visible() {
            if !desktop.composing() {
                self.hide(cx);
            }
            return;
        }
        let Some(mut game) = Game::identify(foreground) else {
            return;
        };
        self.game = game.capture_focus().then_some(game);
        self.last_foreground = false;
        self.follow_at = Instant::now() + Duration::from_millis(125);
        if self.game.is_none() {
            log("hotkey: game focus unavailable");
        }
        self.show(foreground, window, cx);
    }

    fn show(
        &self,
        anchor: windows_sys::Win32::Foundation::HWND,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.desktop.as_ref().unwrap().show(anchor, true);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        let desktop = self.desktop.as_ref().unwrap();
        desktop.hide();
        self.game = None;
        self.last_foreground = false;
        cx.notify();
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(game) = self.game else { return };
        let desktop = self.desktop.as_ref().unwrap();
        if !game.exists() {
            log("follow: game window closed");
            self.hide(cx);
            return;
        }
        let foreground = native::foreground();
        let game_foreground = foreground == game.hwnd;
        if game.minimized() || (!game_foreground && foreground != desktop.hwnd()) {
            if desktop.visible() {
                desktop.hide();
            }
            self.last_foreground = false;
            return;
        }
        if game_foreground && !self.last_foreground {
            if desktop.visible() {
                desktop.raise();
            } else {
                desktop.show(game.hwnd, false);
            }
        }
        self.last_foreground = game_foreground;
    }

    fn navigate_history(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if self.send.is_some()
            || key.modifiers != Modifiers::default()
            || !self.input.read(cx).focus_handle(cx).is_focused(window)
            || self.desktop.as_ref().is_none_or(Desktop::composing)
        {
            return;
        }
        let next = match key.key.as_str() {
            "up" => self.history.older(&self.input.read(cx).value()),
            "down" => self.history.newer(),
            _ => return,
        };
        if let Some(draft) = next {
            cx.stop_propagation();
            self.input
                .update(cx, |input, cx| input.set_value(draft, window, cx));
        }
    }

    fn outgoing(&self, draft: &str) -> Preview {
        let preview = self
            .filter
            .preview(draft, &self.config.borrow().replacements, LIMIT);
        if valid(draft) && !valid(&preview.send_text) {
            // Preserve the existing fallback if a custom replacement makes
            // the outgoing message invalid.
            return self.filter.preview(draft, &Default::default(), LIMIT);
        }
        preview
    }

    fn start_send(&mut self, cx: &mut Context<Self>) {
        if self.send.is_some() {
            return;
        }
        let Some(game) = self.game else { return };
        let desktop = self.desktop.as_ref().unwrap();
        if native::foreground() != desktop.hwnd() || desktop.composing() {
            return;
        }
        let draft = self.input.read(cx).value();
        if !valid(&draft) {
            log("send: rejected invalid draft");
        } else {
            log("send: user confirmed");
            let content = self.outgoing(&draft).send_text;
            self.send = Some(Dispatch::new(game, draft.to_string(), content));
        }
        cx.notify();
    }

    fn advance_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut send = self.send.take().unwrap();
        let desktop = self.desktop.as_ref().unwrap();
        match send.advance(desktop) {
            Ok(false) => self.send = Some(send),
            Ok(true) => {
                let Dispatch { draft, paste, .. } = send;
                drop(paste);
                self.history.record(draft);
                log("send: submit key delivered; server receipt not checked");
                self.game = None;
                self.input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                cx.notify();
            }
            Err(error) => {
                log(format_args!("send: stopped at {:?}: {error:#}", send.stage));
                let game = send.game;
                drop(send);
                let foreground = native::foreground();
                if foreground == game.hwnd || foreground == desktop.hwnd() {
                    // Restore access to the unsent draft without taking focus.
                    if foreground == game.hwnd && !desktop.visible() {
                        desktop.show(game.hwnd, false);
                    }
                } else {
                    self.game = None;
                }
                cx.notify();
            }
        }
    }
}

fn valid(draft: &str) -> bool {
    !draft.trim().is_empty()
        && !draft.trim_start().starts_with('/')
        && draft.encode_utf16().count() <= LIMIT
        && !draft.chars().any(char::is_control)
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.send.is_some();
        let sending_enabled = self.game.is_some();
        let value = self.input.read(cx).value();
        let can_send = sending_enabled && valid(&value) && !busy;
        let muted = rgb(palette::MUTED);
        let helper = div()
            .id("draft-helper")
            .ml(px(21.))
            .min_w_0()
            .max_h(px(32.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .text_xs()
            .line_height(px(16.));
        let preview = self.outgoing(&value);
        let helper = (!preview.highlights.is_empty()).then(|| {
            let highlights = preview.highlights.into_iter().map(|(range, kind)| {
                let (ink, background) = match kind {
                    PreviewMark::Sensitive => (palette::INK, palette::SENSITIVE_BG),
                    PreviewMark::CustomReplacement => {
                        (palette::REPLACEMENT_INK, palette::REPLACEMENT_BG)
                    }
                };
                (
                    range,
                    HighlightStyle {
                        color: Some(rgb(ink).into()),
                        background_color: Some(rgb(background).into()),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )
            });
            helper
                .text_color(muted)
                .child(StyledText::new(preview.text).with_highlights(highlights))
        });
        let desktop = self.desktop.clone();
        let padding_y = px(6.);
        let border = px(1.);
        let grip = div()
            .w(px(15.))
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_move()
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .children((0..3).map(|_| {
                        div().flex().gap(px(3.)).children(
                            (0..2)
                                .map(|_| div().size(px(3.)).rounded_full().bg(rgb(palette::GRIP))),
                        )
                    })),
            );
        div()
            .on_children_prepainted(move |children, _, _| {
                if let (Some(desktop), Some(first), Some(last)) =
                    (&desktop, children.first(), children.last())
                {
                    // Use the laid-out height: the helper's two-line maximum
                    // is a scroll limit, not space to reserve for one line.
                    let content = last.bottom() - first.top() + (padding_y + border) * 2.;
                    desktop.set_content_height(f32::from(content).ceil() as i32);
                }
            })
            .size_full()
            .on_key_down(cx.listener(Self::navigate_history))
            .bg(rgb(palette::SURFACE))
            .text_color(rgb(palette::INK))
            .border_1()
            .border_color(rgb(palette::BORDER))
            .flex()
            .flex_col()
            .px(px(8.))
            .py(padding_y)
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(grip)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.input).small().disabled(busy)),
                    )
                    .child(
                        Button::new("send")
                            .small()
                            .primary()
                            .label(if sending_enabled {
                                "发送"
                            } else {
                                "仅预览"
                            })
                            .disabled(!can_send)
                            .on_click(cx.listener(|this, _, _, cx| this.start_send(cx))),
                    )
                    .child(
                        div()
                            .id("hide")
                            .size(px(22.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_color(muted)
                            .text_lg()
                            .child("×")
                            .hover(|style| style.bg(rgb(palette::HOVER)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.send.is_none() {
                                    this.hide(cx);
                                }
                            })),
                    ),
            )
            .children(helper)
    }
}

#[derive(Debug)]
enum Stage {
    Switch,
    Reset,
    Open,
    Paste,
    Submit,
    Finish,
}

struct Dispatch {
    game: Game,
    draft: String,
    content: String,
    stage: Stage,
    due: Instant,
    paste: Option<Paste>,
}

impl Dispatch {
    fn new(game: Game, draft: String, content: String) -> Self {
        Self {
            game,
            draft,
            content,
            stage: Stage::Switch,
            due: Instant::now(),
            paste: None,
        }
    }

    fn next(&mut self, stage: Stage, millis: u64) {
        self.stage = stage;
        self.due = Instant::now() + Duration::from_millis(millis);
    }

    fn advance(&mut self, desktop: &Desktop) -> anyhow::Result<bool> {
        if Instant::now() < self.due {
            return Ok(false);
        }
        log(format_args!("send: {:?}", self.stage));
        match self.stage {
            Stage::Switch => {
                anyhow::ensure!(
                    native::foreground() == desktop.hwnd() && !desktop.composing(),
                    "悬浮窗已失去焦点或输入法仍在组词"
                );
                anyhow::ensure!(
                    self.game.exists() && !self.game.minimized(),
                    "游戏窗口已失效或最小化"
                );
                desktop.switch_to_game(self.game.hwnd);
                self.next(Stage::Reset, 120);
            }
            Stage::Reset => {
                self.game.press(VK_ESCAPE, false)?;
                self.next(Stage::Open, 150);
            }
            Stage::Open => {
                self.game.refresh()?;
                self.game.press(VK_RETURN, false)?;
                self.next(Stage::Paste, 180);
            }
            Stage::Paste => {
                self.game.refresh()?;
                self.paste = Some(Paste::put(desktop.hwnd(), &self.content).map_err(|error| {
                    log(format_args!(
                        "clipboard write failed: {:?}",
                        error.raw_os_error()
                    ));
                    anyhow::anyhow!("无法准备剪贴板")
                })?);
                self.require_clipboard()?;
                self.game.press(b'V' as u16, true)?;
                self.next(Stage::Submit, 250);
            }
            Stage::Submit => {
                self.require_clipboard()?;
                self.game.press(VK_RETURN, false)?;
                self.next(Stage::Finish, 120);
            }
            Stage::Finish => return Ok(true),
        }
        Ok(false)
    }

    fn require_clipboard(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.paste.as_ref().is_some_and(Paste::is_current),
            "剪贴板已变更"
        );
        Ok(())
    }
}
