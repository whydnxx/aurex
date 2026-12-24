//! The main window.

mod automation;
mod devices;
mod home;
mod layout;
mod lighting;
mod profiles;
mod settings;
mod setup;
mod studio;
pub mod text_field;
pub mod theme;
pub mod tray;
pub mod widgets;

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use aurex_core::{Color, Config, Desk, DeskDevice, Fx, Group, Kind, Layer, Rgb, Status, engine::Frame};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle, SharedString, Subscription, Window,
    WindowControlArea, div, prelude::*, px, rgb,
};

use crate::{
    model::{Light, Model, Want, drop_old, short_name},
    scene::{Cam, Detail},
    system::{OpenApp, Rival},
    text::fill,
};
use text_field::{TextField, follow};
use theme::{INK, theme};
use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Devices,
    Lighting,
    Studio,
    Layout,
    Profiles,
    Automation,
    Settings,
}

impl Page {
    /// The page with this name, for the `--page` option.
    pub fn named(s: &str) -> Option<Page> {
        PAGES.iter().find(|p| p.1 == s).map(|p| p.0)
    }
}

const PAGES: [(Page, &str, &str); 8] = [
    (Page::Home, "home", "Home"),
    (Page::Devices, "devices", "Devices"),
    (Page::Lighting, "lighting", "Lighting"),
    (Page::Studio, "studio", "Studio"),
    (Page::Layout, "layout", "Layout"),
    (Page::Profiles, "profiles", "Profiles"),
    (Page::Automation, "automation", "Automation"),
    (Page::Settings, "settings", "Settings"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Paint,
    Pick,
}

/// What a page needs to know, taken once per frame.
struct Snap {
    cfg: Config,
    frame: Arc<Frame>,
    can_undo: bool,
    solo: Option<String>,
    rivals: Vec<Rival>,
    apps: Vec<OpenApp>,
    scanning: bool,
    /// Width right of the menu.
    width: f32,
    height: f32,
}

impl Snap {
    fn desk(&self) -> &Desk {
        &self.frame.desk
    }

    fn name(&self, d: &DeskDevice) -> String {
        short_name(self.desk(), d)
    }

    fn lamp(&self, i: usize) -> Option<Color> {
        let c = self.frame.colors.get(i)?;
        c.get(c.len() / 2).copied()
    }

    fn icon(&self, i: usize, s: f32) -> impl IntoElement + use<> {
        device_icon(self.desk().devices[i].kind, s, self.lamp(i))
    }

    /// The object in the desk picture that stands for this device.
    fn slot(&self, i: usize) -> Option<usize> {
        let slot = self.desk().devices.get(i)?.kind.slot()?;
        self.desk().scene.iter().flatten().any(|m| m.0 == i).then_some(slot)
    }

    fn who(&self, l: &Layer) -> String {
        if l.fx == Fx::Paint {
            return count(l.paint.values().map(|m| m.len()).sum(), "{0} light", "{0} lights");
        }
        match &l.devices {
            None => "Whole desk".into(),
            Some(ids) => {
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|id| self.desk().find(id))
                    .map(|i| self.name(&self.desk().devices[i]))
                    .collect();
                if names.is_empty() { "Devices not connected".into() } else { names.join(", ") }
            }
        }
    }
}

fn count(n: usize, one: &'static str, many: &'static str) -> String {
    fill(if n == 1 { one } else { many }, &[&n.to_string()])
}

fn room_light(room: u8) -> f32 {
    (room as f32 / 100.0).powf(1.6) * 2.4
}

pub fn profile_icon(id: &str) -> &'static str {
    match id {
        "gold" => "pgold",
        "focus" => "pfocus",
        "race" => "prace",
        "storm" => "pstorm",
        "reef" => "preef",
        _ => "pany",
    }
}

fn hour(h: u8) -> String {
    format!("{h:02}:00")
}

pub struct Main {
    model: Entity<Model>,
    page: Page,
    /// Setup step, while it is showing.
    setup: Option<u8>,
    focus: FocusHandle,
    /// Selected device.
    sel: Option<String>,
    zoomed: bool,
    tool: Tool,
    brush: Rgb,
    lay: usize,
    stop: usize,
    /// Greys have no hue, so the last one is remembered while colors pass through grey.
    hue: Option<f32>,
    group: Option<Group>,
    viewed: String,
    naming: bool,
    name: Entity<TextField>,
    hex: Entity<TextField>,
    channels: [Entity<TextField>; 3],
    packs: bool,
    /// Where in a device the pointer took hold of it, on the layout plan.
    /// How far the thing being dragged is from the pointer, and which corner it is if any.
    grip: (f32, f32),
    corner: Option<[f32; 2]>,
    scrolls: RefCell<HashMap<&'static str, ScrollHandle>>,
    _watch: Subscription,
}

impl Main {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let me = cx.weak_entity();
        let field = |max: usize, cx: &mut Context<Self>, f: fn(&mut Main, &str, &mut Context<Main>)| {
            let me = me.clone();
            cx.new(|cx| {
                TextField::new(max, cx).on_change(move |s, _, cx| {
                    let _ = me.update(cx, |m, cx| f(m, s, cx));
                })
            })
        };
        let hex = field(7, cx, |m, s, cx| {
            if let Some(c) = Rgb::parse(s) {
                m.set_color(c, cx);
            }
        });
        fn channel(m: &mut Main, i: usize, s: &str, cx: &mut Context<Main>) {
            if let Ok(v) = s.parse::<u32>() {
                let mut c = m.color(cx);
                *[&mut c.0, &mut c.1, &mut c.2][i] = v.min(255) as u8;
                m.set_color(c, cx);
            }
        }
        let channels = [
            field(3, cx, |m, s, cx| channel(m, 0, s, cx)),
            field(3, cx, |m, s, cx| channel(m, 1, s, cx)),
            field(3, cx, |m, s, cx| channel(m, 2, s, cx)),
        ];
        let enter = cx.weak_entity();
        let name = cx.new(|cx| {
            TextField::new(28, cx).on_enter(move |_, _, cx| {
                let _ = enter.update(cx, |m, cx| m.end_naming(cx));
            })
        });
        let cfg = &model.read(cx).cfg;
        Self {
            page: Page::Home,
            setup: (!cfg.setup_done).then_some(0),
            viewed: cfg.current.clone(),
            focus,
            sel: None,
            zoomed: false,
            tool: Tool::Select,
            brush: Rgb::hex(0xFFB000),
            lay: 0,
            stop: 0,
            hue: None,
            group: None,
            naming: false,
            name,
            hex,
            channels,
            packs: false,
            grip: (0.0, 0.0),
            corner: None,
            scrolls: RefCell::default(),
            _watch: cx.observe(&model, |_, _, cx| cx.notify()),
            model,
        }
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.naming = false;
        if page == Page::Automation {
            self.model.update(cx, |m, cx| m.list_open_apps(cx));
        }
        cx.notify();
    }

    fn snap(&self, window: &Window, cx: &App) -> Snap {
        let view = window.viewport_size();
        let rail = if view.width < px(1240.0) { 76.0 } else { 200.0 };
        let m = self.model.read(cx);
        Snap {
            cfg: m.cfg.clone(),
            frame: m.frame(),
            can_undo: m.can_undo(),
            solo: m.solo.clone(),
            rivals: m.rivals.clone(),
            apps: m.open_apps.clone(),
            scanning: m.scanning(),
            width: f32::from(view.width) - rail,
            height: view.height.into(),
        }
    }

    fn scroller(&self, id: &'static str) -> ScrollHandle {
        self.scrolls.borrow_mut().entry(id).or_default().clone()
    }

    fn act(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Model, &mut Context<Model>)) {
        self.model.update(cx, f);
    }

    // ---- the layer being edited ----

    fn layer(&self, cx: &App) -> Option<Layer> {
        self.model.read(cx).cfg.layers.get(self.lay).cloned()
    }

    fn patch(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Layer)) {
        let lay = self.lay;
        self.model.update(cx, |m, cx| {
            m.edit(cx, |layers| {
                if let Some(l) = layers.get_mut(lay) {
                    f(l);
                }
            })
        });
    }

    fn color(&self, cx: &App) -> Rgb {
        if self.page == Page::Studio && self.tool == Tool::Paint {
            return self.brush;
        }
        let l = self.layer(cx);
        l.and_then(|l| l.stops.get(self.stop.min(l.stops.len().max(1) - 1)).map(|s| s.c)).unwrap_or(Rgb::hex(0xFFB000))
    }

    fn set_color(&mut self, c: Rgb, cx: &mut Context<Self>) {
        if self.page == Page::Studio && self.tool == Tool::Paint {
            self.brush = c;
            cx.notify();
            return;
        }
        let stop = self.stop;
        self.patch(cx, |l| {
            let i = stop.min(l.stops.len().max(1) - 1);
            if let Some(s) = l.stops.get_mut(i) {
                s.c = c;
            }
        });
    }

    fn hsv(&self, cx: &App) -> [f32; 3] {
        let [h, s, v] = self.color(cx).hsv();
        [if s < 0.01 { self.hue.unwrap_or(h) } else { h }, s, v]
    }

    fn set_hsv(&mut self, h: f32, s: f32, v: f32, cx: &mut Context<Self>) {
        self.hue = Some(h);
        self.set_color(Rgb::from_color(aurex_core::color::hsv(h, s, v)), cx);
    }

    fn add_stop(&mut self, cx: &mut Context<Self>) {
        let mut chosen = self.stop;
        self.patch(cx, |l| {
            let n = l.stops.len();
            if n == 0 || n > 6 {
                return;
            }
            if n == 1 {
                l.stops[0].p = 0.0;
                l.stops.push(aurex_core::Stop { c: Rgb::hex(0x2456FF), p: 1.0 });
                chosen = 1;
                return;
            }
            let i = chosen.min(n - 1);
            let j = if i < n - 1 { i } else { i - 1 };
            let p = (l.stops[j].p + l.stops[j + 1].p) / 2.0;
            l.stops.insert(j + 1, aurex_core::Stop { c: at(&l.stops, p), p });
            chosen = j + 1;
        });
        self.stop = chosen;
    }

    fn remove_stop(&mut self, cx: &mut Context<Self>) {
        let stop = self.stop;
        self.patch(cx, |l| {
            if l.stops.len() > 1 {
                l.stops.remove(stop.min(l.stops.len() - 1));
            }
        });
        self.stop = stop.saturating_sub(1);
    }

    /// Puts one effect in place of everything that plays, keeping which devices it is for.
    fn use_effect(&mut self, fx: Fx, cx: &mut Context<Self>) {
        let old = self.model.read(cx).cfg.layers.clone();
        // One layer for the whole desk is enough to have meant the whole desk.
        let named: Option<Vec<_>> = old.iter().filter(|l| l.fx != Fx::Paint).map(|l| l.devices.clone()).collect();
        let devices = named.filter(|d| !d.is_empty()).map(|d| {
            let mut all = d.concat();
            all.sort();
            all.dedup();
            all
        });
        (self.lay, self.stop) = (0, 0);
        self.model.update(cx, |m, cx| {
            m.new_step();
            m.cfg.on = true;
            m.edit(cx, |l| *l = vec![Layer { devices, ..Layer::default_for(fx) }]);
            let undo = Rc::new(move |m: &mut Model, cx: &mut Context<Model>| m.edit(cx, |l| *l = old.clone()));
            m.say(fill("{0} is on.", &[fx.info().name]), Some(undo), cx);
        });
    }

    fn begin_naming(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = true;
        self.name.update(cx, |f, cx| f.begin(name, window, cx));
        cx.notify();
    }

    fn end_naming(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_string();
        if !name.is_empty() {
            let id = self.viewed.clone();
            self.act(cx, |m, cx| m.rename_profile(&id, &name, cx));
            self.naming = false;
        }
        cx.notify();
    }

    fn select_device(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.sel != id {
            self.zoomed = self.zoomed && id.is_some();
            self.sel = id;
        }
        cx.notify();
    }

    fn selected(&self, s: &Snap) -> Option<usize> {
        s.desk().find(self.sel.as_deref()?)
    }

    /// Which picture to show, and what to center on.
    fn camera(&self, s: &Snap, i: Option<usize>) -> (Cam, Option<[f32; 4]>) {
        let Some(slot) = i.and_then(|i| s.slot(i)) else { return (Cam::Desk, None) };
        match Kind::ALL[slot] {
            Kind::Keyboard => (Cam::Keyboard, None),
            Kind::Mouse | Kind::Strip => (Cam::Desk, Cam::Desk.object(slot)),
            _ => (Cam::Case, None),
        }
    }

    fn detail(&self, s: &Snap) -> Detail {
        if s.cfg.settings.sharp_preview { Detail::Full } else { Detail::Low }
    }

    fn live(&self, s: &Snap, key: &str, room: f32, cx: &App) -> AnyElement {
        let want = Want { cam: Cam::Desk, detail: self.detail(s), light: Light::Live, room };
        picture(&self.model, key, want, None, nothing, cx).size_full().into_any_element()
    }

    fn thumb(&self, key: String, layers: &[Layer], cx: &App) -> gpui::Canvas<()> {
        let want = Want { cam: Cam::Desk, detail: Detail::Tiny, light: Light::Look(layers.to_vec()), room: 0.3 };
        picture(&self.model, key, want, None, nothing, cx)
    }

    // ---- frame around every page ----

    fn header(&mut self, s: &Snap, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme();
        let names: Vec<SharedString> = s.cfg.profiles.iter().map(|p| p.name.clone().into()).collect();
        let ids: Vec<String> = s.cfg.profiles.iter().map(|p| p.id.clone()).collect();
        let current = s.cfg.profiles.iter().find(|p| p.id == s.cfg.current).map(|p| p.name.clone()).unwrap_or_default();
        div()
            .id("header")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(43.0))
            .pl(px(12.0))
            .bg(t.panel)
            // Windows takes the first area under the mouse, and this one is painted first. Everything in
            // it that can be clicked must occlude it, or Windows sees only a title bar to drag.
            .window_control_area(WindowControlArea::Drag)
            .child(quiet("Profile"))
            .child(
                select("profile", current, names, cx.processor(move |this, i: usize, _, cx| {
                    (this.lay, this.stop) = (0, 0);
                    this.viewed = ids[i].clone();
                    this.act(cx, |m, cx| m.use_profile(&ids[i], cx));
                }))
                .w(px(150.0))
                .occlude(),
            )
            .when(s.cfg.dirty, |d| {
                d.child(btn("save", "save", "Save changes", false, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.save_profile(cx)))).occlude())
            })
            .child(btn("undo", "undo", "Undo", false, s.can_undo, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.undo(cx)))).occlude())
            .child(div().flex_1())
            .child(self.master(s, cx).w(px(190.0)).occlude())
            .child(self.power(s, cx).occlude())
            .child(window_buttons(window))
    }

    fn master(&self, s: &Snap, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let r = Range { v: s.cfg.master as f32, lo: 0.0, hi: 100.0, unit: "%" };
        slider("master", "bright", "Master", r, cx.processor(|this, v: f32, _, cx| this.act(cx, |m, cx| m.change(cx, |c| c.master = v as u8))))
    }

    fn power(&self, s: &Snap, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let label = if s.cfg.on { "Turn off" } else { "Turn on" };
        btn("power", "power", label, !s.cfg.on, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.change(cx, |c| c.on = !c.on))))
    }

    fn nav(&self, rail: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme();
        let wide = rail > 100.0;
        let title = |s: &'static str| {
            if wide {
                div().pt(px(14.0)).pb(px(5.0)).px(px(18.0)).text_size(px(12.0)).text_color(t.quiet).child(s)
            } else {
                div().h(px(1.0)).my(px(7.0)).mx(px(16.0)).bg(t.line)
            }
        };
        let mut nav = div().flex().flex_col().flex_none().w(px(rail)).h_full().bg(t.panel).child(
            div()
                .id("logo")
                .window_control_area(WindowControlArea::Drag)
                .flex()
                .items_center()
                .gap(px(11.0))
                .h(px(64.0))
                .px(px(if wide { 18.0 } else { 25.0 }))
                .child(mark(26.0))
                .when(wide, |d| d.child(head("Aurex", 22.0))),
        );
        for (page, ic, label) in PAGES {
            match page {
                Page::Lighting => nav = nav.child(title("Create")),
                Page::Profiles => nav = nav.child(title("Switch")),
                Page::Settings => nav = nav.child(div().flex_1()),
                _ => {}
            }
            let on = self.page == page;
            let color = if on { t.text } else { t.quiet };
            nav = nav.child(
                div()
                    .id(ic)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .map(|d| if wide { d.h(px(46.0)).px(px(18.0)).gap(px(13.0)) } else { d.h(px(62.0)).flex_col().justify_center().gap(px(6.0)) })
                    .when(page == Page::Settings, |d| d.mb(px(10.0)))
                    .font_family(HEAD)
                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_size(px(if wide { 15.0 } else { 11.0 }))
                    .text_color(color)
                    .cursor_pointer()
                    .tab_index(0)
                    .map(|d| {
                        if on {
                            d.bg(gpui::linear_gradient(100.0, gpui::linear_color_stop(t.glow, 0.0), gpui::linear_color_stop(t.glow.opacity(0.0), 0.78)))
                        } else {
                            d.hover(|s| s.bg(t.raised).text_color(t.text))
                        }
                    })
                    .focus_visible(|s| s.bg(t.raised))
                    .when(on, |d| {
                        d.child(
                            gpui::canvas(|_, _, _| {}, move |b, _, w, _| paint_cut(b, [0.0, 4.9, 4.9, 0.0], t.gold, w))
                                .absolute()
                                .left_0()
                                .top_0()
                                .w(px(5.0))
                                .h_full(),
                        )
                    })
                    .child(icon(ic, 20.0, if on { t.accent } else { color }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page, cx))),
            );
        }
        nav
    }

    fn toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let m = self.model.read(cx);
        let toast = m.toast.as_ref()?;
        let undo = toast.undo.is_some();
        Some(
            div().absolute().top(px(54.0)).left_0().right_0().flex().justify_center().child(
                div()
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .min_h(px(38.0))
                    .px(px(14.0))
                    .rounded(px(3.0))
                    .bg(rgb(0xf0f0f0))
                    .text_color(rgb(INK))
                    .shadow_lg()
                    .child(toast.text.clone())
                    .when(undo, |d| {
                        d.child(
                            div()
                                .id("toast-undo")
                                .cursor_pointer()
                                .tab_index(0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .underline()
                                .child("Undo")
                                .on_click(cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.undo_toast(cx)))),
                        )
                    }),
            ),
        )
    }

    fn keys(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let command = k.modifiers.secondary(cx) && !k.modifiers.alt;
        match k.key.as_str() {
            "tab" if k.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "z" if command => self.act(cx, |m, cx| m.undo(cx)),
            "s" if command => self.act(cx, |m, cx| m.save_profile(cx)),
            _ => return,
        }
        cx.stop_propagation();
    }

    // ---- choosing colors, shared by Lighting and Studio ----

    fn stop_buttons(&self, l: &Layer, stretch: bool, cx: &mut Context<Self>) -> gpui::Div {
        let one = l.stops.len() < 2;
        let add = btn("stop-add", "plus", if stretch { "Add color" } else { "Add" }, false, l.stops.len() < 7, cx.listener(|this, _, _, cx| this.add_stop(cx)));
        let remove = btn("stop-remove", "minus", if stretch { "Remove color" } else { "Remove" }, false, !one, cx.listener(|this, _, _, cx| this.remove_stop(cx)));
        div().flex().flex_wrap().gap(px(6.0)).child(add.when(stretch, |d| d.flex_1())).child(remove.when(stretch, |d| d.flex_1()))
    }

    fn param(&self, id: &'static str, ic: &str, label: &'static str, r: Range, cx: &mut Context<Self>, f: fn(&mut Layer, f32)) -> impl IntoElement + use<> {
        slider(id, ic, label, r, cx.processor(move |this, v: f32, _, cx| this.patch(cx, |l| f(l, v))))
    }

    fn directions(&self, l: &Layer, cx: &mut Context<Self>) -> gpui::Div {
        let turn = |i: usize| gpui::Transformation::rotate(gpui::radians(i as f32 * std::f32::consts::FRAC_PI_2));
        div().flex().gap(px(4.0)).children((0..4usize).map(|i| {
            let on = l.dir as usize == i;
            let color = if on { rgb(INK).into() } else { theme().text };
            btn(("dir", i), "", "", on, true, cx.listener(move |this, _, _, cx| this.patch(cx, |l| l.dir = i as u8)))
                .flex_1()
                .px_0()
                .child(icon("dir", 15.0, color).with_transformation(turn(i)))
        }))
    }
}

/// Minimize, maximize and close, drawn by us because the title bar is ours.
fn window_buttons(window: &Window) -> impl IntoElement + use<> {
    let t = theme();
    let one = |ic: &'static str, area: WindowControlArea| {
        let close = area == WindowControlArea::Close;
        div()
            .id(ic)
            .w(px(44.0))
            .h(px(43.0))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .window_control_area(area)
            .hover(move |s| s.bg(if close { rgb(0xC42B1C).into() } else { t.raised }))
            .child(icon(ic, 14.0, t.text))
    };
    let _ = window;
    div()
        .flex()
        .flex_none()
        .child(one("wmin", WindowControlArea::Min))
        .child(one("wmax", WindowControlArea::Max))
        .child(one("close", WindowControlArea::Close))
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drop_old(&self.model, false, window, cx);
        let t = theme();
        let s = self.snap(window, cx);
        let rail = f32::from(window.viewport_size().width) - s.width;
        self.lay = self.lay.min(s.cfg.layers.len().saturating_sub(1));
        let c = self.color(cx);
        follow(&self.hex, &c.to_string(), window, cx);
        for (f, v) in self.channels.clone().iter().zip([c.0, c.1, c.2]) {
            follow(f, &v.to_string(), window, cx);
        }
        let root = div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keys))
            .relative()
            .size_full()
            .flex()
            .gap(px(1.0))
            .bg(t.ground)
            .text_color(t.text)
            .font_family("Barlow")
            .text_size(px(13.0))
            .line_height(gpui::relative(1.4))
            .child(drag_tracker());
        if let Some(step) = self.setup {
            return root.child(self.setup_page(step, &s, window, cx)).children(self.toast(cx));
        }
        let page = match self.page {
            Page::Home => self.home(&s, cx),
            Page::Lighting => self.lighting(&s, cx),
            Page::Studio => self.studio(&s, cx),
            Page::Layout => self.layout(&s, cx),
            Page::Profiles => self.profiles(&s, cx),
            Page::Automation => self.automation(&s, cx),
            Page::Devices => self.devices(&s, cx),
            Page::Settings => self.settings(&s, cx),
        };
        root.child(self.nav(rail, cx)).child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(self.header(&s, window, cx))
                .child(div().flex_1().min_h_0().w_full().child(page))
                .children(self.toast(cx)),
        )
    }
}

/// A short, honest word for how a device is doing.
fn status_text(d: &DeskDevice) -> &'static str {
    match d.status {
        Status::Ready if d.off => "Turned off",
        Status::Ready => "Ready",
        Status::Lost => "Disconnected",
        Status::Unsupported => "Needs OpenRGB",
        Status::PackOff => "Pack turned off",
        Status::Empty => "Nothing connected",
    }
}
