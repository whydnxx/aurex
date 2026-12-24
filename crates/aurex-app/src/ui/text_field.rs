//! A one-line text field: enough for names and color codes.

use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, SharedString, Window, div, prelude::*,
    px,
};

use super::{theme::theme, widgets::CONTROL};

type Handler = Box<dyn Fn(&str, &mut Window, &mut App)>;

pub struct TextField {
    focus: FocusHandle,
    text: String,
    /// Counted in characters.
    caret: usize,
    all: bool,
    max: usize,
    /// Runs on every change.
    on_change: Option<Handler>,
    on_enter: Option<Handler>,
}

impl TextField {
    pub fn new(max: usize, cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle(), text: String::new(), caret: 0, all: false, max, on_change: None, on_enter: None }
    }

    pub fn on_change(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    pub fn on_enter(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_enter = Some(Box::new(f));
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the text and selects it, ready to be typed over.
    pub fn begin(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text = text.into();
        (self.caret, self.all) = (text.chars().count(), true);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |c| c.0)
    }

    fn insert(&mut self, s: &str) {
        if self.all {
            self.text.clear();
            (self.caret, self.all) = (0, false);
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.text.chars().count() >= self.max {
                break;
            }
            let i = self.byte(self.caret);
            self.text.insert(i, c);
            self.caret += 1;
        }
    }

    fn remove(&mut self, at: Option<usize>) {
        if self.all {
            self.text.clear();
            (self.caret, self.all) = (0, false);
        } else if let Some(at) = at.filter(|&a| a < self.text.chars().count()) {
            let i = self.byte(at);
            self.text.remove(i);
            self.caret = at;
        }
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let len = self.text.chars().count();
        let before = self.text.clone();
        let command = k.modifiers.secondary(cx) && !k.modifiers.alt;
        match k.key.as_str() {
            "tab" => return,
            "escape" => window.blur(cx),
            "enter" => {
                let (this, text) = (cx.entity(), self.text.clone());
                window.defer(cx, move |window, cx| {
                    let f = this.update(cx, |t, _| t.on_enter.take());
                    if let Some(f) = f {
                        f(&text, window, cx);
                        this.update(cx, |t, _| t.on_enter = Some(f));
                    }
                });
            }
            "a" if command => self.all = len > 0,
            "c" | "x" if command => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
                if k.key == "x" {
                    self.all = true;
                    self.remove(None);
                }
            }
            "v" if command => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.insert(t.trim());
                }
            }
            "backspace" => self.remove(self.caret.checked_sub(1)),
            "delete" => self.remove(Some(self.caret)),
            "left" => (self.caret, self.all) = (if self.all { 0 } else { self.caret.saturating_sub(1) }, false),
            "right" => (self.caret, self.all) = (if self.all { len } else { (self.caret + 1).min(len) }, false),
            "home" => (self.caret, self.all) = (0, false),
            "end" => (self.caret, self.all) = (len, false),
            _ if command => return,
            _ => match &k.key_char {
                Some(c) => self.insert(&c.clone()),
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
        if self.text != before && self.on_change.is_some() {
            let (this, text) = (cx.entity(), self.text.clone());
            window.defer(cx, move |window, cx| {
                let f = this.update(cx, |t, _| t.on_change.take());
                if let Some(f) = f {
                    f(&text, window, cx);
                    this.update(cx, |t, _| t.on_change = Some(f));
                }
            });
        }
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme();
        let on = self.focus.is_focused(window);
        let (a, b) = self.text.split_at(self.byte(self.caret));
        let (a, b): (SharedString, SharedString) = (a.to_string().into(), b.to_string().into());
        let caret = div().w(px(1.0)).h(px(15.0)).bg(if on && !self.all { t.accent } else { gpui::transparent_black() });
        div()
            .id("field")
            .track_focus(&self.focus)
            .tab_index(0)
            .w_full()
            .h(px(CONTROL))
            .px(px(8.0))
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(3.0))
            .border_1()
            .border_color(if on { t.accent } else { t.line })
            .bg(t.field)
            .cursor_text()
            .whitespace_nowrap()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.all = !this.text.is_empty();
                    this.caret = this.text.chars().count();
                    window.focus(&this.focus, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::key))
            .child(div().flex().items_center().when(on && self.all, |d| d.bg(t.glow)).child(a).child(caret).child(b))
    }
}

/// Shows a value that also changes elsewhere, leaving alone what is being typed.
pub fn follow(field: &Entity<TextField>, value: &str, window: &Window, cx: &mut App) {
    if !field.read(cx).focus.is_focused(window) && field.read(cx).text != value {
        field.update(cx, |f, _| {
            f.text = value.into();
            (f.caret, f.all) = (0, false);
        });
    }
}
