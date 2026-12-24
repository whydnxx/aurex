//! The small panel that opens from the icon next to the clock.

use gpui::{Context, Entity, FontWeight, KeyDownEvent, ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px};

use super::{profile_icon, theme::theme, widgets::*};
use crate::{
    model::{Light, Model, TRAY, Want, drop_old},
    scene::{Cam, Detail},
};

pub const WIDTH: f32 = 340.0;
const PICTURE: f32 = WIDTH * 9.0 / 16.0;
const ROW: f32 = 46.0;

/// Room for the picture, two rows of controls and up to six profiles.
pub fn height(profiles: usize) -> f32 {
    PICTURE + 48.0 * 2.0 + ROW * profiles.min(6) as f32
}

pub struct Panel {
    model: Entity<Model>,
    open: fn(&mut gpui::App),
    focus: gpui::FocusHandle,
    scroll: ScrollHandle,
    /// Losing focus closes the panel, but only once it has had it.
    active: bool,
    _watch: [Subscription; 2],
}

impl Panel {
    pub fn new(model: Entity<Model>, open: fn(&mut gpui::App), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let watch = [
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, _| {
                if window.is_window_active() {
                    this.active = true;
                } else if this.active {
                    window.remove_window();
                }
            }),
        ];
        Self { model, open, focus, scroll: ScrollHandle::new(), active: false, _watch: watch }
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drop_old(&self.model, true, window, cx);
        let t = theme();
        let cfg = self.model.read(cx).cfg.clone();
        let want = Want { cam: Cam::Desk, detail: Detail::Low, light: Light::Live, room: 0.35 };
        let mut list = div();
        for p in &cfg.profiles {
            let (id, on) = (p.id.clone(), p.id == cfg.current);
            let look = Want { cam: Cam::Desk, detail: Detail::Tiny, light: Light::Look(p.layers.clone()), room: 0.3 };
            let thumb = picture(&self.model, format!("{TRAY}-{}", p.id), look, None, nothing, cx);
            list = list.child(
                div()
                    .id(SharedString::from(p.id.clone()))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .h(px(ROW))
                    .px(px(10.0))
                    .border_t_1()
                    .border_color(t.ground)
                    .cursor_pointer()
                    .tab_index(0)
                    .hover(|s| s.bg(t.raised))
                    .focus_visible(|s| s.bg(t.fill))
                    .when(on, |d| d.bg(t.raised).child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(t.gold)))
                    .child(thumb.flex_none().w(px(64.0)).h(px(36.0)))
                    .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(p.name.clone()))
                    .child(icon(profile_icon(&p.id), 16.0, if on { t.accent } else { t.quiet }))
                    .on_click(cx.listener(move |this, _, _, cx| this.model.update(cx, |m, cx| m.use_profile(&id, cx)))),
            );
        }
        let r = Range { v: cfg.master as f32, lo: 0.0, hi: 100.0, unit: "%" };
        let controls = div()
            .flex()
            .flex_none()
            .gap(px(6.0))
            .p(px(10.0))
            .child(
                slider("master", "bright", "Master", r, cx.processor(|this, v: f32, _, cx| {
                    this.model.update(cx, |m, cx| m.change(cx, |c| c.master = v as u8))
                }))
                .flex_1(),
            )
            .child(btn("power", "power", if cfg.on { "Turn off" } else { "Turn on" }, !cfg.on, true, cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| m.change(cx, |c| c.on = !c.on))
            })));
        div()
            .id("panel")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| match e.keystroke.key.as_str() {
                "escape" => window.remove_window(),
                "tab" if e.keystroke.modifiers.shift => window.focus_prev(cx),
                "tab" => window.focus_next(cx),
                _ => {}
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .text_color(t.text)
            .font_family("Barlow")
            .text_size(px(13.0))
            .line_height(gpui::relative(1.4))
            .child(drag_tracker())
            .child(picture(&self.model, format!("{TRAY}-live"), want, None, nothing, cx).flex_none().w_full().h(px(PICTURE)))
            .child(controls)
            .child(scroll("tray-list", &self.scroll, list).flex_1())
            .child(div().flex_none().p(px(10.0)).border_t_1().border_color(t.ground).child(btn("open", "home", "Open Aurex", false, true, cx.listener(
                |this, _, window, cx| {
                    window.remove_window();
                    let open = this.open;
                    cx.defer(open);
                },
            ))))
    }
}
