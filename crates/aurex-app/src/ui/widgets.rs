//! The small set of controls every page is made of.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use aurex_core::{Color, Kind, Layer, Rgb, Stop, color::grad, effect::eval_stack};
use gpui::{
    App, Background, BorderStyle, Bounds, Canvas, ClickEvent, Div, ElementId, Entity, FontWeight, HitboxBehavior,
    Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollHandle,
    SharedString, Stateful, Svg, Window, anchored, canvas, deferred, div, linear_color_stop, linear_gradient, point,
    prelude::*, px, quad, relative, rgb, size, svg,
};

use super::theme::{INK, theme};
use crate::{
    model::{Model, Want},
    scene::Rect,
};

pub const HEAD: &str = "Chakra Petch";
/// Barlow Semi Condensed, under the name `assets` gives it.
pub const NARROW: &str = "Barlow Aurex Detailed";
/// Height of buttons, fields and sliders.
pub const CONTROL: f32 = 28.0;

pub fn hue(c: Color) -> Hsla {
    Rgb::from_color(c).hsla()
}

pub trait ToHsla {
    fn hsla(self) -> Hsla;
}

impl ToHsla for Rgb {
    fn hsla(self) -> Hsla {
        rgb(self.u32()).into()
    }
}

// ---- text ----

pub fn head(text: impl Into<SharedString>, size: f32) -> Div {
    div().font_family(HEAD).font_weight(FontWeight::SEMIBOLD).text_size(px(size)).line_height(relative(1.25)).child(text.into())
}

pub fn quiet(text: impl Into<SharedString>) -> Div {
    div().text_color(theme().quiet).child(text.into())
}

pub fn small(text: impl Into<SharedString>) -> Div {
    div().font_family(NARROW).font_weight(FontWeight::MEDIUM).child(text.into())
}

pub fn strong(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::MEDIUM).child(text.into())
}

// ---- pictures ----

pub fn icon(name: &str, s: f32, color: impl Into<Hsla>) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(px(s)).flex_none().text_color(color)
}

/// A device drawn in two parts: its body in the text color, its lit part in the color it shows.
pub fn device_icon(kind: Kind, s: f32, lamp: Option<Color>) -> Div {
    let lit = match lamp {
        Some(c) if c.iter().any(|&x| x >= 12.0) => {
            let k = (200.0 / c[0].max(c[1]).max(c[2])).max(1.0);
            hue(c.map(|x| x * k))
        }
        _ => rgb(0x5a5e66).into(),
    };
    let part = |p: &str, c: Hsla| svg().absolute().inset_0().size_full().path(format!("devices/{}-{p}.svg", kind.id())).text_color(c);
    div().relative().flex_none().size(px(s)).child(part("lit", lit)).child(part("body", theme().text))
}

pub fn has_logo(brand: &str) -> Option<&'static str> {
    aurex_drivers::BRANDS.iter().find(|b| b.name.eq_ignore_ascii_case(brand)).and_then(|b| b.logo)
}

/// The maker's logo, or its name in plain type if there is no official file.
pub fn brand(name: &str, s: f32, color: Hsla) -> Div {
    let d = div().flex_none().flex().justify_end().min_w(px(s + 2.0)).text_color(color);
    match has_logo(name) {
        Some(l) => d.child(svg().path(format!("logos/{l}.svg")).size(px(s)).text_color(color)),
        None => d.child(small(name.to_string()).whitespace_nowrap().max_w(px(92.0)).overflow_hidden().text_ellipsis()),
    }
}

pub fn mark(s: f32) -> Div {
    let t = theme();
    let part = |p: &str, c: Hsla| svg().absolute().inset_0().size_full().path(format!("icons/mark-{p}.svg")).text_color(c);
    div().relative().flex_none().size(px(s)).child(part("lamp", t.gold)).child(part("a", t.text))
}

// ---- shapes ----

/// A filled shape whose corners are cut, clockwise from the top left.
pub fn paint_cut(b: Bounds<Pixels>, cut: [f32; 4], fill: impl Into<Background>, window: &mut Window) {
    let (l, t, r, bt) = (b.left(), b.top(), b.right(), b.bottom());
    let [a, c, d, e] = cut.map(px);
    let pts = [
        point(l + a, t), point(r - c, t), point(r, t + c), point(r, bt - d), point(r - d, bt), point(l + e, bt),
        point(l, bt - e), point(l, t + a),
    ];
    let mut p = PathBuilder::fill();
    p.add_polygon(&pts, true);
    if let Ok(path) = p.build() {
        window.paint_path(path, fill);
    }
}

/// Background with a line around it and cut corners. The line changes under the pointer.
pub fn cut(corners: [f32; 4], fill: Hsla, line: Hsla, hover: Hsla) -> Canvas<gpui::Hitbox> {
    canvas(
        |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
        move |b, hit, window, _| {
            let line = if hit.is_hovered(window) { hover } else { line };
            paint_cut(b, corners, line, window);
            paint_cut(b.inset(px(1.0)), corners.map(|c| (c - 0.4).max(0.0)), fill, window);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// A panel with its lower right corner cut.
pub fn widget() -> Div {
    let t = theme();
    div().relative().flex().flex_col().min_w_0().child(cut([0.0, 0.0, 16.0, 0.0], t.panel, t.line, t.line))
}

// ---- buttons ----

fn pressable(el: Stateful<Div>, enabled: bool, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    if enabled { el.cursor_pointer().tab_index(0).on_click(f) } else { el.opacity(0.45) }
}

pub fn btn(
    id: impl Into<ElementId>,
    ic: &str,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme();
    let label = label.into();
    let (fill, line, hover, text) =
        if on { (t.gold, t.gold, t.gold, rgb(INK).into()) } else { (t.raised, t.line, t.quiet, t.text) };
    let d = div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .h(px(CONTROL))
        .px(px(10.0))
        .whitespace_nowrap()
        .text_color(text)
        // A style that changes nothing, but makes the window redraw when the pointer arrives.
        .hover(|s| s.text_color(text))
        .focus_visible(|s| s.border_1().border_color(t.accent))
        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
        .child(cut([0.0, 0.0, 8.0, 0.0], fill, line, hover))
        .when(!ic.is_empty(), |d| d.child(icon(ic, 15.0, text)))
        .when(!label.is_empty(), |d| d.child(label));
    pressable(d, enabled, f)
}

/// A quiet button that reads as a link.
pub fn link(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme();
    let d = div()
        .id(id)
        .flex_none()
        .h(px(CONTROL))
        .flex()
        .items_center()
        .text_color(t.accent)
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.underline())
        .focus_visible(|s| s.underline())
        .child(label.into());
    pressable(d, enabled, f)
}

pub fn tab(
    id: impl Into<ElementId>,
    ic: &str,
    label: impl Into<SharedString>,
    on: bool,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme();
    let d = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.0))
        .h(px(CONTROL))
        .px(px(10.0))
        .border_b_2()
        .border_color(if on { t.gold } else { gpui::transparent_black() })
        .text_color(if on { t.text } else { t.quiet })
        .hover(|s| s.text_color(t.text))
        .focus_visible(|s| s.bg(t.raised))
        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD).bg(fade_up(t.glow)))
        .child(icon(ic, 16.0, if on { t.accent } else { t.quiet }))
        .child(label.into());
    pressable(d, true, f)
}

pub fn fade_up(c: Hsla) -> Background {
    linear_gradient(0.0, linear_color_stop(c, 0.0), linear_color_stop(c.opacity(0.0), 0.8))
}

pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let t = theme();
    let d = div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(34.0))
        .h(px(18.0))
        .rounded_full()
        .border_1()
        .border_color(if on { t.gold } else { t.quiet })
        .bg(if on { t.gold } else { t.field })
        .focus_visible(|s| s.border_2().border_color(t.accent))
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(if on { 18.0 } else { 2.0 }))
                .size(px(12.0))
                .rounded_full()
                .bg(if on { rgb(INK).into() } else { t.quiet }),
        );
    pressable(d, enabled, f)
}

// ---- dragging ----

type Grab = Rc<dyn Fn(Point<f32>, bool, &mut Window, &mut App)>;

thread_local! {
    static DRAG: RefCell<Option<(Bounds<Pixels>, Grab)>> = const { RefCell::new(None) };
    static MENU: RefCell<Option<String>> = const { RefCell::new(None) };
    static MENU_CLOSED: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

fn within(p: Point<Pixels>, b: Bounds<Pixels>) -> Point<f32> {
    point((p.x - b.left()) / b.size.width.max(px(1.0)), (p.y - b.top()) / b.size.height.max(px(1.0)))
}

/// Calls `f` with the pointer's place in the element, 0..=1 each way, while the button is held.
/// The place goes past those limits when the pointer leaves the element.
pub fn draggable(el: Stateful<Div>, f: impl Fn(Point<f32>, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    drag_from(el, move |p, _, window, cx| f(p, window, cx))
}

/// Like `draggable`, and also tells whether this is the press that starts the drag.
pub fn drag_from(el: Stateful<Div>, f: impl Fn(Point<f32>, bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let area = Rc::new(Cell::new(Bounds::default()));
    let (seen, f): (_, Grab) = (area.clone(), Rc::new(f));
    el.child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0().size_full()).on_mouse_down(
        MouseButton::Left,
        move |e: &MouseDownEvent, window, cx| {
            DRAG.set(Some((area.get(), f.clone())));
            f(within(e.position, area.get()), true, window, cx);
        },
    )
}

/// Put one of these in every window, so a drag goes on wherever the pointer is.
pub fn drag_tracker() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|e: &MouseMoveEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    DRAG.set(None);
                }
                if let Some((b, f)) = DRAG.with_borrow(Clone::clone) {
                    f(within(e.position, b), false, window, cx);
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, _, _| {
                if phase.capture() {
                    DRAG.set(None);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

pub struct Range {
    pub v: f32,
    pub lo: f32,
    pub hi: f32,
    pub unit: &'static str,
}

/// A slider that carries its own name and value.
pub fn slider(
    id: impl Into<ElementId>,
    ic: &str,
    label: impl Into<SharedString>,
    r: Range,
    f: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme();
    let part = ((r.v - r.lo) / (r.hi - r.lo)).clamp(0.0, 1.0);
    let f = Rc::new(f);
    let keys = f.clone();
    let (v, lo, hi) = (r.v, r.lo, r.hi);
    let el = div()
        .id(id)
        .relative()
        .h(px(CONTROL))
        .min_w_0()
        .rounded(px(3.0))
        .overflow_hidden()
        .bg(t.field)
        .border_1()
        .border_color(t.line)
        .hover(|s| s.border_color(t.quiet))
        .focus_visible(|s| s.border_color(t.accent))
        .cursor_ew_resize()
        .tab_index(0)
        .child(div().absolute().left_0().top_0().bottom_0().w(relative(part)).bg(t.fill).border_r_2().border_color(t.accent))
        .child(
            div()
                .absolute()
                .inset_0()
                .px(px(9.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .when(!ic.is_empty(), |d| d.child(icon(ic, 15.0, t.quiet)))
                .child(div().flex_1().whitespace_nowrap().child(label.into()))
                .child(format!("{}{}", r.v.round(), r.unit)),
        )
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let step = if e.keystroke.modifiers.shift { 10.0 } else { 1.0 };
            let by = match e.keystroke.key.as_str() {
                "left" | "down" => -step,
                "right" | "up" => step,
                _ => return,
            };
            cx.stop_propagation();
            keys((v + by).clamp(lo, hi), window, cx);
        });
    draggable(el, move |p, window, cx| f((lo + p.x.clamp(0.0, 1.0) * (hi - lo)).round(), window, cx))
}

/// A bar of color to choose from, with a handle.
pub fn color_bar(id: impl Into<ElementId>, stops: Vec<Stop>, v: f32, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let t = theme();
    let f = Rc::new(f);
    let keys = f.clone();
    let el = div()
        .id(id)
        .relative()
        .w_full()
        .h(px(20.0))
        .cursor_ew_resize()
        .tab_index(0)
        .rounded(px(2.0))
        .border_1()
        .border_color(t.line)
        .focus_visible(|s| s.border_color(t.accent))
        .child(ramp(stops))
        .child(
            div().absolute().top(px(-4.0)).left(relative(v.clamp(0.0, 1.0))).ml(px(-4.0)).w(px(8.0)).h(px(26.0)).border_2().border_color(gpui::white()).child(
                div().absolute().inset(px(-3.0)).border_1().border_color(gpui::black()),
            ),
        )
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let by = match e.keystroke.key.as_str() {
                "left" => -0.01,
                "right" => 0.01,
                _ => return,
            };
            cx.stop_propagation();
            keys((v + by).clamp(0.0, 1.0), window, cx);
        });
    draggable(el, move |p, window, cx| f(p.x.clamp(0.0, 1.0), window, cx))
}

/// A gradient with any number of colors, as one two-color piece after another.
pub fn ramp(stops: Vec<Stop>) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| paint_ramp(b, &stops, window)).absolute().inset_0().size_full()
}

pub fn paint_ramp(b: Bounds<Pixels>, stops: &[Stop], window: &mut Window) {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return };
    let mut at = vec![Stop { c: first.c, p: 0.0 }];
    at.extend_from_slice(stops);
    at.push(Stop { c: last.c, p: 1.0 });
    for w in at.windows(2) {
        let (x0, x1) = (b.left() + b.size.width * w[0].p, b.left() + b.size.width * w[1].p);
        if x1 > x0 {
            let piece = Bounds::from_corners(point(x0, b.top()), point(x1, b.bottom()));
            let g = linear_gradient(90.0, linear_color_stop(w[0].c.hsla(), 0.0), linear_color_stop(w[1].c.hsla(), 1.0));
            window.paint_quad(gpui::fill(piece, g));
        }
    }
}

pub fn rainbow() -> Vec<Stop> {
    let c = [0xFF0000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFF0000];
    c.iter().enumerate().map(|(i, &c)| Stop { c: Rgb::hex(c), p: i as f32 / 6.0 }).collect()
}

// ---- menus ----

/// A list that drops down. `f` gets the number of the option that was picked.
pub fn select(
    id: &str,
    value: impl Into<SharedString>,
    options: Vec<SharedString>,
    f: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let t = theme();
    let open = MENU.with_borrow(|m| m.as_deref() == Some(id));
    let (key, f) = (id.to_string(), Rc::new(f));
    let close = {
        let key = key.clone();
        move |window: &mut Window| {
            MENU.set(None);
            MENU_CLOSED.set(Some((key.clone(), Instant::now())));
            window.refresh();
        }
    };
    let (close_out, close_key) = (close.clone(), close.clone());
    let button = div()
        .id(SharedString::from(key.clone()))
        .h(px(CONTROL))
        .w_full()
        .min_w_0()
        .pl(px(8.0))
        .pr(px(5.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(if open { t.accent } else { t.line })
        .bg(t.field)
        .hover(|s| s.border_color(t.quiet))
        .focus_visible(|s| s.border_color(t.accent))
        .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(value.into()))
        .child(icon("chev", 13.0, t.quiet));
    let toggle = key.clone();
    let button = pressable(button, true, move |_, window, _| {
        // The press that closed the menu by landing outside it must not open it again.
        let just = MENU_CLOSED.take().is_some_and(|(k, at)| k == toggle && at.elapsed() < Duration::from_millis(400));
        MENU.set((!open && !just).then(|| toggle.clone()));
        window.refresh();
    })
    .on_key_down(move |e: &KeyDownEvent, window, cx| {
        if open && e.keystroke.key == "escape" {
            cx.stop_propagation();
            close_key(window);
        }
    });
    let mut root = div().relative().child(button);
    if open {
        let items = options.into_iter().enumerate().map(|(i, o)| {
            let (f, close) = (f.clone(), close.clone());
            div()
                .id(("option", i))
                .px(px(10.0))
                .py(px(5.0))
                .whitespace_nowrap()
                .cursor_pointer()
                .tab_index(0)
                .hover(|s| s.bg(t.fill))
                .focus_visible(|s| s.bg(t.fill))
                .child(o)
                .on_click(move |_, window, cx| {
                    close(window);
                    f(i, window, cx);
                })
        });
        let list = div()
            .id(SharedString::from(format!("{key}-list")))
            .occlude()
            .min_w(px(120.0))
            .max_h(px(320.0))
            .overflow_y_scroll()
            .py(px(4.0))
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .on_mouse_down_out(move |_, window, _| close_out(window))
            .children(items);
        root = root.child(
            div().absolute().left_0().top(px(CONTROL + 2.0)).child(deferred(anchored().snap_to_window_with_margin(px(8.0)).child(list)).priority(3)),
        );
    }
    root
}

// ---- scrolling ----

/// Content that scrolls, with a bar that shows there is more.
pub fn scroll(id: &'static str, h: &ScrollHandle, content: impl IntoElement) -> Div {
    let (t, handle) = (theme(), h.clone());
    let bar = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (max, seen) = (handle.max_offset().y, b.size.height);
            if max <= px(1.0) {
                return;
            }
            let len = (seen * (seen / (seen + max))).max(px(24.0));
            let y = b.top() + (seen - len) * (-handle.offset().y / max).clamp(0.0, 1.0);
            let thumb = Bounds::new(point(b.right() - px(5.0), y), size(px(3.0), len));
            window.paint_quad(quad(thumb, px(1.5), t.line, px(0.0), t.line, BorderStyle::Solid));
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    div()
        .relative()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().id(id).flex_1().min_h_0().w_full().overflow_y_scroll().track_scroll(h).child(content))
        .child(bar)
}

// ---- light ----

/// What a device shows, as twelve steps.
pub fn meter(colors: &[Color]) -> Canvas<()> {
    let n = colors.len();
    let c: Vec<Hsla> = (0..12).map(|i| if n == 0 { gpui::black() } else { hue(colors[((i as f32 + 0.5) / 12.0 * n as f32) as usize]) }).collect();
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let w = b.size.width / 12.0;
            for (i, c) in c.iter().enumerate() {
                let x = b.left() + w * i as f32;
                window.paint_quad(gpui::fill(Bounds::new(point(x, b.top()), size(w + px(0.5), b.size.height)), *c));
            }
        },
    )
}

/// An effect on a grid of small lights.
pub fn field(layers: Vec<Layer>, model: &Entity<Model>, (nx, ny): (usize, usize), cx: &App) -> Canvas<()> {
    let m = model.read(cx);
    m.views.borrow_mut().animated = true;
    let (t, inputs) = (m.engine.time(), m.engine.inputs());
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            window.paint_quad(gpui::fill(b, rgb(0x0b0b0b)));
            let cell = size(b.size.width / nx as f32, b.size.height / ny as f32);
            let dot = size(cell.width * 0.66, cell.height * 0.66);
            for y in 0..ny {
                for x in 0..nx {
                    let (u, v) = ((x as f32 + 0.5) / nx as f32, (y as f32 + 0.5) / ny as f32);
                    let c = eval_stack(&layers, u, v, t, &inputs);
                    let c = [c[0].max(30.0), c[1].max(31.0), c[2].max(34.0)];
                    let at = point(b.left() + cell.width * (x as f32 + 0.17), b.top() + cell.height * (y as f32 + 0.17));
                    window.paint_quad(gpui::fill(Bounds::new(at, dot), hue(c)));
                }
            }
        },
    )
}

/// One layer over the next eight seconds.
pub fn timeline(layer: &Layer, model: &Entity<Model>, cx: &App) -> Canvas<()> {
    const W: usize = 96;
    const H: usize = 5;
    let m = model.read(cx);
    m.views.borrow_mut().animated = true;
    let (l, t, inputs) = (Layer { on: true, opacity: 100.0, ..layer.clone() }, m.engine.time(), m.engine.inputs());
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if l.fx == aurex_core::Fx::Paint {
                let c: Vec<Rgb> = l.paint.values().flat_map(|m| m.values().copied()).collect();
                let w = b.size.width / c.len().max(1) as f32;
                for (i, c) in c.iter().enumerate() {
                    window.paint_quad(gpui::fill(Bounds::new(point(b.left() + w * i as f32, b.top()), size(w, b.size.height)), c.hsla()));
                }
                return;
            }
            let cell = size(b.size.width / W as f32, b.size.height / H as f32);
            for x in 0..W {
                for y in 0..H {
                    let c = eval_stack(std::slice::from_ref(&l), (y as f32 + 0.5) / H as f32, 0.45 + 0.02 * y as f32, t + x as f64 / W as f64 * 8.0, &inputs);
                    let at = point(b.left() + cell.width * x as f32, b.top() + cell.height * y as f32);
                    window.paint_quad(gpui::fill(Bounds::new(at, size(cell.width + px(0.5), cell.height + px(0.5))), hue(c)));
                }
            }
        },
    )
}

/// The part of a picture that fills an element, or the area around one object in it.
pub fn frame_of(b: Bounds<Pixels>, object: Option<[f32; 4]>) -> Rect {
    let a = b.size.width / b.size.height.max(px(1.0)) * 9.0 / 16.0;
    let mut w = a.min(1.0);
    if let Some(o) = object {
        w = (o[2].max(o[3] * a).max(0.2) * 1.5).min(1.0).min(a);
    }
    let h = w / a;
    let (cx, cy) = object.map_or((0.5, 0.5), |o| (o[0] + o[2] / 2.0, o[1] + o[3] / 2.0));
    Rect { x: (cx - w / 2.0).clamp(0.0, 1.0 - w), y: (cy - h / 2.0).clamp(0.0, 1.0 - h), w, h }
}

/// A live picture. `over` draws on top and gets the part of the picture that is showing.
pub fn picture(
    model: &Entity<Model>,
    key: impl Into<String>,
    want: Want,
    object: Option<[f32; 4]>,
    over: impl FnOnce(Bounds<Pixels>, Rect, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Canvas<()> {
    let (key, views) = (key.into(), model.read(cx).views.clone());
    views.borrow_mut().ask(&key, want);
    canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            window.paint_quad(gpui::fill(b, gpui::black()));
            let to = frame_of(b, object);
            let (shot, r) = views.borrow_mut().show(&key, to);
            if r != to {
                views.borrow_mut().animated = true;
            }
            if let Some(s) = shot {
                let (w, h) = (b.size.width / r.w, b.size.height / r.h);
                let at = point(b.left() + w * (s.part.x - r.x), b.top() + h * (s.part.y - r.y));
                let all = Bounds::new(at, size(w * s.part.w, h * s.part.h));
                let _ = window.paint_image(b, all, Default::default(), s.image, 0, false);
            }
            over(b, r, window, cx);
        },
    )
}

pub fn nothing(_: Bounds<Pixels>, _: Rect, _: &mut Window, _: &mut App) {}

/// The swatch of a gradient or a single color.
pub fn swatch(stops: Vec<Stop>) -> Div {
    div().relative().flex_none().overflow_hidden().child(ramp(stops))
}

/// One line of text, drawn at a point.
pub fn write(text: &str, at: Point<Pixels>, color: Hsla, window: &mut Window, cx: &mut App) {
    let style = gpui::TextStyle { font_family: NARROW.into(), font_weight: FontWeight::MEDIUM, color, ..Default::default() };
    let line = window.text_system().shape_line(text.to_string().into(), px(12.0), &[style.to_run(text.len())], None);
    let _ = line.paint(at, px(16.0), gpui::TextAlign::Left, None, window, cx);
}

pub fn at(stops: &[Stop], x: f32) -> Rgb {
    Rgb::from_color(grad(stops, x, false))
}

