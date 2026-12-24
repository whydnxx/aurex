use aurex_core::{Placement, desk::ASPECT, effect::eval_stack};
use gpui::{Bounds, PathBuilder, Pixels, point, size};

use super::*;

/// Room around the lights of a device on the plan, in pixels.
const EDGE: f32 = 18.0;

/// Half the size of the area that takes hold of a corner, in pixels.
const GRAB: f32 = 9.0;

/// Height of a row in the device list. Dragging counts in rows, so they must all have it.
const ROW: f32 = 32.0;

const CORNERS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

/// Where the outline of a device has a corner, in pixels on a plan of width `w`.
fn corner(p: &Placement, c: [f32; 2], w: f32) -> [f32; 2] {
    let h = w * ASPECT;
    let (x, y) = (c[0] * (p.w * w + EDGE) / 2.0, c[1] * (p.h * h + EDGE) / 2.0);
    let (sin, cos) = p.r.to_radians().sin_cos();
    [p.x * w + x * cos - y * sin, p.y * h + x * sin + y * cos]
}

/// Whether a point of the plan is on a device, and whether it is near the outline.
fn covers(p: &Placement, x: f32, y: f32, w: f32) -> (bool, bool) {
    let (dx, dy) = ((x - p.x) * w, (y - p.y) * w * ASPECT);
    let (s, c) = p.r.to_radians().sin_cos();
    let (a, b) = (dx * c + dy * s, dy * c - dx * s);
    let (hw, hh) = (((p.w * w + EDGE) / 2.0).max(EDGE), ((p.h * w * ASPECT + EDGE) / 2.0).max(EDGE));
    let on = a.abs() < hw && b.abs() < hh;
    (on, on && (a.abs() > hw - EDGE || b.abs() > hh - EDGE))
}

impl Main {
    fn plan(&self, s: &Snap, wide: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme();
        let (frame, chosen) = (s.frame.clone(), self.selected(s));
        let stack = s.desk().stacked(&s.cfg.stack);
        let names: Vec<String> = s.desk().devices.iter().map(|d| s.name(d)).collect();
        let layers: Vec<Layer> = s.cfg.layers.iter().filter(|l| s.cfg.on && l.fx != Fx::Paint).cloned().collect();
        let m = self.model.read(cx);
        m.views.borrow_mut().animated = true;
        let (time, inputs) = (m.engine.time(), m.engine.inputs());
        let drawing = gpui::canvas(
            |_, _, _| {},
            move |b: Bounds<Pixels>, _, window, cx| {
                window.paint_quad(gpui::fill(b, rgb(0x121212)));
                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                let to = |x: f32, y: f32| b.origin + point(px(x), px(y));
                for y in 0..36 {
                    for x in 0..64 {
                        let (u, v) = ((x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 36.0);
                        let c = eval_stack(&layers, u, v, time, &inputs).map(|c| 18.0 + c * 0.2);
                        window.paint_quad(gpui::fill(Bounds::new(to(u * w - 1.5, v * h - 1.5), size(px(3.0), px(3.0))), hue(c)));
                    }
                }
                let r = (w / 330.0).max(2.0);
                // From the bottom up, each with its lights, so a device hides what it lies on.
                for &i in stack.iter().rev() {
                    let Some(d) = frame.desk.devices.get(i) else { continue };
                    let p = d.place;
                    let pts = CORNERS.map(|c| {
                        let [x, y] = corner(&p, c, w);
                        to(x, y)
                    });
                    // The strip runs around the monitor, so it must not cover what is inside.
                    if d.kind != Kind::Strip {
                        let mut f = PathBuilder::fill();
                        f.add_polygon(&pts, true);
                        if let Ok(f) = f.build() {
                            window.paint_path(f, gpui::rgba(0x0c0c0cf0));
                        }
                    }
                    let on = chosen == Some(i);
                    let mut l = PathBuilder::stroke(px(if on { 2.0 } else { 1.0 }));
                    l.add_polygon(&pts, true);
                    if let Ok(l) = l.build() {
                        window.paint_path(l, if on { t.gold } else { rgb(0x5c5c5c).into() });
                    }
                    if w > 600.0 && (on || !matches!(d.kind, Kind::Memory | Kind::Gpu)) {
                        write(&names[i], pts[0] - point(px(0.0), px(19.0)), rgb(if on { 0xE9B84E } else { 0xb4b4b4 }).into(), window, cx);
                    }
                    for k in 0..d.shape.len() {
                        let [u, v] = d.light(k);
                        let c = frame.colors.get(i).and_then(|c| c.get(k)).filter(|c| c.iter().sum::<f32>() >= 24.0).map_or(rgb(0x3a3a3a).into(), |c| hue(*c));
                        window.paint_quad(gpui::fill(Bounds::new(to(u * w - r, v * h - r), size(px(r * 2.0), px(r * 2.0))), c));
                    }
                }
            },
        );
        // The corners of the chosen device, always on top so they can be reached.
        let handles = chosen.map(|i| s.desk().devices[i].place).map(|p| {
            CORNERS.map(|c| {
                let [x, y] = corner(&p, c, wide);
                // The pointer shows the diagonal the corner lies on, also when the device is turned.
                let a = (c[1].atan2(c[0]).to_degrees() + p.r).rem_euclid(180.0);
                div()
                    .absolute()
                    .left(px(x - GRAB))
                    .top(px(y - GRAB))
                    .size(px(GRAB * 2.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| if a < 90.0 { d.cursor_nwse_resize() } else { d.cursor_nesw_resize() })
                    .child(div().size(px(8.0)).bg(t.gold).border_1().border_color(rgb(INK)))
            })
        });
        let el = div()
            .id("plan")
            .relative()
            .size_full()
            .cursor_move()
            .tab_index(0)
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(|s| s.border_color(t.accent))
            .child(drawing.size_full())
            .children(handles.into_iter().flatten())
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let (dx, dy) = match e.keystroke.key.as_str() {
                    "left" => (-0.01, 0.0),
                    "right" => (0.01, 0.0),
                    "up" => (0.0, -0.018),
                    "down" => (0.0, 0.018),
                    _ => return,
                };
                cx.stop_propagation();
                this.shift(cx, |p| (p.x, p.y) = (p.x + dx, p.y + dy));
            }));
        let grab = cx.processor(move |this, (p, first): (gpui::Point<f32>, bool), _, cx| {
            if first {
                let m = this.model.read(cx);
                let desk = m.desk();
                let q = this.sel.as_deref().and_then(|id| desk.find(id)).map(|i| desk.devices[i].place);
                this.corner = q.and_then(|q| {
                    CORNERS.into_iter().find(|c| {
                        let [x, y] = corner(&q, *c, wide);
                        (x - p.x * wide).abs() <= GRAB && (y - p.y * wide * ASPECT).abs() <= GRAB
                    })
                });
                if let (Some(q), Some(c)) = (q, this.corner) {
                    let [x, y] = q.at([c[0] / 2.0, c[1] / 2.0]);
                    this.grip = (x - p.x, y - p.y);
                    return;
                }
                let order = desk.stacked(&m.cfg.stack);
                let find = |ok: fn(Kind, (bool, bool)) -> bool| {
                    order.iter().map(|&i| &desk.devices[i]).find(|d| ok(d.kind, covers(&d.place, p.x, p.y, wide)))
                };
                // A strip is hollow: inside it, it is only taken when nothing else is there.
                let d = find(|k, (on, edge)| if k == Kind::Strip { edge } else { on }).or_else(|| find(|_, (on, _)| on));
                if let Some(d) = d {
                    this.grip = (d.place.x - p.x, d.place.y - p.y);
                }
                this.select_device(d.map(|d| d.info.id.clone()), cx);
            } else {
                let to = [p.x + this.grip.0, p.y + this.grip.1];
                match this.corner {
                    Some(c) => this.shift(cx, |q| q.stretch(c, to)),
                    None => this.shift(cx, |q| [q.x, q.y] = to),
                }
            }
        });
        drag_from(el, move |p, first, window, cx| grab((p, first), window, cx))
    }

    /// Moves the selected device, keeping it on the desk.
    fn shift(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Placement)) {
        let Some(id) = self.sel.clone() else { return };
        self.act(cx, |m, cx| {
            m.place(&id, cx, |p| {
                f(p);
                (p.x, p.y) = (p.x.clamp(0.04, 0.96), p.y.clamp(0.05, 0.95));
            })
        });
    }

    pub(super) fn layout(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let right = if s.width < 1180.0 { 252.0 } else { 292.0 };
        let w = (s.width - right - 33.0).min((s.height - 43.0 - 32.0) / ASPECT);
        let d = self.selected(s).map(|i| &s.desk().devices[i]);
        let mut side = div().flex().flex_col().gap(px(14.0)).p(px(12.0)).child(
            div().child(head("Layout", 21.0)).child(quiet("Put each device where it sits on your real desk. Effects travel across this plan, so a wave leaves the keyboard and arrives at the fans on time.")),
        );
        let want = Want { cam: Cam::Desk, detail: Detail::Low, light: Light::Live, room: 0.3 };
        side = side.child(picture(&self.model, "plan", want, None, nothing, cx).w_full().h(px((right - 24.0) * ASPECT)));
        side = side.child(match d {
            Some(d) => div().child(head(s.name(d), 15.0)).child(quiet(format!("{} {}", d.info.brand, d.info.name))),
            None => div().child(head("Nothing selected", 15.0)).child(quiet("Choose a device on the plan to move, resize or turn it.")),
        });
        if let Some(d) = d {
            let p = d.place;
            let one = |id: &'static str, label, v: f32, lo, hi, unit, cx: &mut Context<Self>, f: fn(&mut Placement, f32)| {
                slider(id, "", label, Range { v, lo, hi, unit }, cx.processor(move |this, v: f32, _, cx| this.shift(cx, |p| f(p, v))))
            };
            side = side.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(one("across", "Across", p.x * 100.0, 4.0, 96.0, "%", cx, |p, v| p.x = v / 100.0))
                    .child(one("down", "Down", p.y * 100.0, 5.0, 95.0, "%", cx, |p, v| p.y = v / 100.0))
                    .child(one("wide", "Width", p.w * 100.0, 1.0, 100.0, "%", cx, |p, v| p.w = v / 100.0))
                    .child(one("tall", "Height", p.h * 100.0, 1.0, 100.0, "%", cx, |p, v| p.h = v / 100.0))
                    .child(one("turn", "Turn", p.r, -180.0, 180.0, "°", cx, |p, v| p.r = v)),
            );
        }
        let stack = s.desk().stacked(&s.cfg.stack);
        let at = self.selected(s).and_then(|i| stack.iter().position(|&j| j == i));
        let step = |id: &'static str, ic, ok: bool, by: isize, cx: &mut Context<Self>| {
            btn(id, ic, "", false, ok, cx.listener(move |this, _, _, cx| {
                if let (Some(id), Some(at)) = (this.sel.clone(), at) {
                    this.act(cx, |m, cx| m.restack(&id, at.saturating_add_signed(by), cx));
                }
            }))
        };
        let top = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .p(px(12.0))
            .child(div().flex_1().min_w_0().child(strong("Top to bottom")).child(quiet("Drag to put a device on another.")))
            .child(step("raise", "up", at.is_some_and(|a| a > 0), -1, cx))
            .child(step("lower", "down", at.is_some_and(|a| a + 1 < stack.len()), 1, cx));
        let mut list = div().border_t_1().border_color(t.ground).child(top);
        for (row, &i) in stack.iter().enumerate() {
            let d = &s.desk().devices[i];
            let id = d.info.id.clone();
            let held = id.clone();
            // `row` is where the drag began. The rows change places under the pointer.
            // Pressing does not select, because that would move the list away from the pointer.
            let drag = cx.processor(move |this, (y, first): (f32, bool), _, cx| {
                if !first {
                    let to = (row as f32 + y).max(0.0) as usize;
                    this.act(cx, |m, cx| m.restack(&held, to, cx));
                }
            });
            list = list.child(drag_from(
                self.item(format!("pl-{id}"), self.sel.as_ref() == Some(&id))
                    .h(px(ROW))
                    .px(px(12.0))
                    .child(s.icon(i, 20.0))
                    .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(s.name(d)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_device(Some(id.clone()), cx))),
                move |p, first, window, cx| drag((p.y, first), window, cx),
            ));
        }
        let moved = s.cfg.devices.values().any(|d| d.place.is_some()) || !s.cfg.stack.is_empty();
        let side = div().child(side).child(list).child(
            div().p(px(12.0)).flex().child(btn("reset-plan", "reset", "Reset layout", false, moved, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.reset_layout(cx))))),
        );
        div()
            .size_full()
            .flex()
            .gap(px(1.0))
            .child(
                div().flex_1().min_w_0().h_full().flex().items_center().justify_center().bg(t.panel).child(div().w(px(w)).h(px(w * ASPECT)).child(self.plan(s, w, cx))),
            )
            .child(scroll("layout-side", &self.scroller("layout"), side).w(px(right)).h_full().flex_none().bg(t.panel))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_device_is_hit_where_it_is_drawn() {
        let p = Placement { x: 0.5, y: 0.5, w: 0.4, h: 0.02, r: 90.0 };
        assert!(covers(&p, 0.5, 0.5 + 0.18 / ASPECT, 1000.0).0);
        assert!(!covers(&p, 0.68, 0.5, 1000.0).0);
    }
}
