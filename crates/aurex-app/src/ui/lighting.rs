use super::*;

const GROUPS: [(Option<Group>, &str, &str); 4] =
    [(None, "aall", "All"), (Some(Group::Calm), "acalm", "Calm"), (Some(Group::Moving), "amoving", "Moving"), (Some(Group::Reactive), "areactive", "Reactive")];

const STANDARD: [u32; 8] = [0xFF0000, 0xFF6400, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFFFFFF];

impl Main {
    /// The desk, with a box around the selected device. Clicking a device selects it.
    pub(super) fn stage(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let chosen = self.selected(s);
        let (cam, object) = if self.zoomed && self.page == Page::Studio { self.camera(s, chosen) } else { (Cam::Desk, None) };
        let boxed = chosen.filter(|_| !self.zoomed || self.page != Page::Studio);
        let boxed = boxed.and_then(|i| Some((cam.object(s.slot(i)?)?, s.name(&s.desk().devices[i]))));
        let want = Want { cam, detail: self.detail(s), light: Light::Live, room: room_light(s.cfg.room) };
        let text = window_text();
        let pic = picture(
            &self.model,
            "stage",
            want,
            object,
            move |b, r, window, cx| {
                let Some((o, name)) = boxed else { return };
                let x = |v: f32| b.left() + b.size.width * ((v - r.x) / r.w);
                let y = |v: f32| b.top() + b.size.height * ((v - r.y) / r.h);
                let area = gpui::Bounds::from_corners(
                    gpui::point(x(o[0] - 0.012), y(o[1] - 0.019)),
                    gpui::point(x(o[0] + o[2] + 0.012), y(o[1] + o[3] + 0.019)),
                );
                window.paint_quad(gpui::outline(area, t.gold, gpui::BorderStyle::Solid));
                let run = text.to_run(name.len());
                let line = window.text_system().shape_line(name.into(), px(12.0), &[run], None);
                let tag = gpui::Bounds::new(area.origin - gpui::point(px(0.0), px(18.0)), gpui::size(line.width() + px(12.0), px(18.0)));
                window.paint_quad(gpui::fill(tag, t.gold));
                let _ = line.paint(tag.origin + gpui::point(px(6.0), px(1.0)), px(16.0), gpui::TextAlign::Left, None, window, cx);
            },
            cx,
        );
        let el = div().id("stage").relative().size_full().overflow_hidden().bg(gpui::black()).child(pic.size_full()).map(|d| {
            if self.page == Page::Studio && self.tool != Tool::Select { d.cursor_crosshair() } else { d.cursor_default() }
        });
        let touch = cx.processor(move |this, (p, fresh): (gpui::Point<f32>, bool), _, cx| {
            if (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y) {
                this.touch(cam, p, fresh, cx);
            }
        });
        drag_from(el, move |p, first, window, cx| touch((p, first), window, cx)).into_any_element()
    }

    fn touch(&mut self, cam: Cam, p: gpui::Point<f32>, first: bool, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let Some(r) = m.views.borrow().rect("stage") else { return };
        let (u, v) = (r.x + p.x * r.w, r.y + p.y * r.h);
        let (desk, frame) = (m.desk(), m.frame());
        let light = crate::scene::pick(cam, u, v);
        let tool = if self.page == Page::Studio { self.tool } else { Tool::Select };
        match tool {
            Tool::Paint => {
                let lights: Vec<(String, u32)> = light
                    .map(|l| desk.lights_behind(l))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(d, i)| (desk.devices[d].info.id.clone(), i as u32))
                    .collect();
                if !lights.is_empty() {
                    let c = self.brush;
                    if let Some(i) = self.model.update(cx, |m, cx| m.paint(&lights, c, cx)) {
                        self.lay = i;
                    }
                }
            }
            Tool::Pick => {
                let c = light.and_then(|l| frame.desk.scene.get(l).copied().flatten()).map(|(d, i)| Rgb::from_color(frame.colors[d][i]));
                if let (Some(c), true) = (c, first) {
                    (self.brush, self.tool) = (c, Tool::Paint);
                    let text = fill("Picked {0}. Paint with it.", &[&c.to_string()]);
                    self.act(cx, |m, cx| m.say(text, None, cx));
                }
            }
            Tool::Select => {
                if !first {
                    return;
                }
                if let Some((d, i)) = light.and_then(|l| desk.scene[l]) {
                    let [u, v] = desk.devices[d].light(i);
                    m.engine.press(u, v);
                }
                if self.zoomed && self.page == Page::Studio {
                    return;
                }
                let slot = light.map(|l| aurex_core::desk::SCENE.leds[l].0).or_else(|| {
                    // The strip's box covers the whole monitor, so everything else goes first.
                    [1usize, 0, 4, 5, 6, 3, 2].into_iter().find(|&s| {
                        cam.object(s).is_some_and(|o| {
                            u > o[0] - 0.01 && u < o[0] + o[2] + 0.01 && v > o[1] - 0.015 && v < o[1] + o[3] + 0.015
                        })
                    })
                });
                let id = slot.and_then(|s| desk.devices.iter().find(|d| d.ready() && d.kind.slot() == Some(s))).map(|d| d.info.id.clone());
                self.select_device(id, cx);
            }
        }
    }

    pub(super) fn wheel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let [h, s, v] = self.hsv(cx);
        let (a, r) = (h * std::f32::consts::TAU, s * 0.5);
        let color = self.color(cx).hsla();
        let d = div()
            .id("wheel")
            .relative()
            .size(px(196.0))
            .flex_none()
            .cursor_crosshair()
            .tab_index(0)
            .rounded_full()
            .focus_visible(|s| s.border_2().border_color(theme().accent))
            .child(gpui::img(wheel_image()).size_full())
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(0.5 + r * a.sin()))
                    .top(gpui::relative(0.5 - r * a.cos()))
                    .ml(px(-10.0))
                    .mt(px(-10.0))
                    .size(px(20.0))
                    .rounded_full()
                    .border_1()
                    .border_color(gpui::black())
                    .child(div().size_full().rounded_full().border(px(3.0)).border_color(gpui::white()).bg(color)),
            )
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| {
                let (dh, ds) = match e.keystroke.key.as_str() {
                    "left" => (-1.0 / 72.0, 0.0),
                    "right" => (1.0 / 72.0, 0.0),
                    "up" => (0.0, 0.04),
                    "down" => (0.0, -0.04),
                    _ => return,
                };
                cx.stop_propagation();
                this.set_hsv((h + dh).rem_euclid(1.0), (s + ds).clamp(0.0, 1.0), if v < 0.1 { 1.0 } else { v }, cx);
            }));
        draggable(d, cx.processor(|this, p: gpui::Point<f32>, _, cx| {
            let (x, y) = (p.x * 2.0 - 1.0, p.y * 2.0 - 1.0);
            let v = this.color(cx).hsv()[2];
            let h = (x.atan2(-y) / std::f32::consts::TAU).rem_euclid(1.0);
            this.set_hsv(h, x.hypot(y).min(1.0), if v < 0.1 { 1.0 } else { v }, cx);
        }))
    }

    pub(super) fn lighting(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let l = s.cfg.layers.get(self.lay).cloned();
        let side = if s.width < 1000.0 { 280.0 } else { 320.0 };

        let mut head_row = div().flex().flex_none().items_center().gap(px(8.0)).min_h(px(36.0)).px(px(12.0)).py(px(4.0)).child(head("Lighting", 21.0).mr(px(10.0)));
        for (g, ic, label) in GROUPS {
            head_row = head_row.child(tab(ic, ic, label, self.group == g, cx.listener(move |this, _, _, cx| {
                this.group = g;
                cx.notify();
            })));
        }
        let playing = l.as_ref().filter(|_| s.cfg.layers.len() == 1).map(|l| l.fx);
        let shown: Vec<Fx> = aurex_core::EFFECTS.iter().filter(|f| f.fx != Fx::Paint && self.group.is_none_or(|g| f.group == g)).map(|f| f.fx).collect();
        let tiles: Vec<_> = shown.into_iter().map(|fx| self.tile(fx, playing == Some(fx), (14, 8), cx).h(px(98.0))).collect();
        let cols = if s.width < 1000.0 { 6 } else { 8 };
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(div().flex_1().min_h_0().child(self.stage(s, cx)))
            .child(
                div().flex_none().flex().flex_col().bg(t.panel).child(head_row).child(
                    div().grid().grid_cols(cols).gap(px(8.0)).px(px(12.0)).pt(px(2.0)).pb(px(12.0)).min_h(px(218.0)).children(tiles),
                ),
            );

        let mut panel = div().flex().flex_col().gap(px(12.0)).px(px(14.0)).py(px(12.0));
        panel = match &l {
            None => panel.child(div().child(head("No effect yet", 15.0)).child(quiet("Choose one from the tiles."))),
            Some(l) => panel.child(
                div()
                    .child(div().flex().items_center().gap(px(7.0)).child(icon(l.fx.info().id, 18.0, t.quiet)).child(head(l.fx.info().name, 19.0)))
                    .child(quiet(l.fx.info().text)),
            ),
        };
        if s.cfg.layers.len() > 1 {
            let mut r = div().flex().flex_wrap().items_center().gap(px(6.0));
            for (i, l) in s.cfg.layers.iter().enumerate() {
                r = r.child(btn(("pick-layer", i), "", l.fx.info().name, i == self.lay, true, cx.listener(move |this, _, _, cx| {
                    (this.lay, this.stop) = (i, 0);
                    cx.notify();
                })));
            }
            panel = panel.child(r.child(div().flex_1()).child(link("edit-layers", "Edit layers", true, cx.listener(|this, _, _, cx| this.go(Page::Studio, cx)))));
        }
        if let Some(l) = l.as_ref().filter(|l| l.fx.has_stops()) {
            let stop = self.stop.min(l.stops.len() - 1);
            let mut chips = div().flex().flex_wrap().items_center().gap(px(8.0));
            for (i, x) in l.stops.iter().enumerate() {
                chips = chips.child(
                    div()
                        .id(("chip", i))
                        .w(px(34.0))
                        .h(px(CONTROL))
                        .p(px(2.0))
                        .border_2()
                        .border_color(if i == stop { t.accent } else { t.line })
                        .cursor_pointer()
                        .tab_index(0)
                        .focus_visible(|s| s.border_color(t.text))
                        .child(div().size_full().bg(x.c.hsla()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stop = i;
                            cx.notify();
                        })),
                );
            }
            let standard: Vec<_> = STANDARD.into_iter().enumerate().map(|(i, c)| {
                div()
                    .id(("standard", i))
                    .relative()
                    .flex_1()
                    .h(px(26.0))
                    .cursor_pointer()
                    .tab_index(0)
                    .hover(|s| s.opacity(0.85))
                    .focus_visible(|s| s.border_2().border_color(t.accent))
                    .child(cut([0.0, 0.0, 0.0, 7.0], rgb(c).into(), t.line, t.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hue = None;
                        this.set_color(Rgb::hex(c), cx);
                    }))
            }).collect();
            let labelled = |label: &'static str, f: &Entity<TextField>| div().flex_1().min_w_0().child(quiet(label)).child(f.clone());
            panel = panel
                .child(div().flex().justify_center().child(self.wheel(cx)))
                .child(chips.child(div().flex_1()).child(self.stop_buttons(l, false, cx)))
                .child(div().flex().gap(px(6.0)).children(standard))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().w(px(88.0)).flex_none().child(labelled("Hex", &self.hex)))
                        .child(labelled("R", &self.channels[0]))
                        .child(labelled("G", &self.channels[1]))
                        .child(labelled("B", &self.channels[2])),
                );
        }
        if let Some(l) = &l {
            let i = l.fx.info();
            let [h, sat, v] = self.hsv(cx);
            let mut p = div().flex().flex_col().gap(px(6.0));
            if l.fx.has_stops() {
                let r = Range { v: v * 100.0, lo: 2.0, hi: 100.0, unit: "%" };
                p = p.child(slider("value", "bright", "Color brightness", r, cx.processor(move |this, v: f32, _, cx| this.set_hsv(h, sat, v / 100.0, cx))));
            }
            if i.speed {
                p = p.child(self.param("speed", "speed", "Speed", Range { v: l.speed, lo: 0.0, hi: 100.0, unit: "" }, cx, |l, v| l.speed = v));
            }
            if i.size {
                p = p.child(self.param("size", "size", "Size", Range { v: l.size, lo: 5.0, hi: 100.0, unit: "" }, cx, |l, v| l.size = v));
            }
            if i.dir {
                p = p.child(self.directions(l, cx));
            }
            panel = panel.child(p);
        }

        let targets = l.as_ref().and_then(|l| l.devices.clone());
        let mut sync = div().pb(px(12.0));
        let all: Vec<String> = s.desk().ready().map(|d| d.info.id.clone()).collect();
        for (i, d) in s.desk().devices.iter().enumerate() {
            let id = d.info.id.clone();
            let usable = d.ready() && l.is_some();
            let on = usable && targets.as_ref().is_none_or(|t| t.contains(&id));
            let (pick, all, targets) = (id.clone(), all.clone(), targets.clone());
            sync = sync.child(
                self.item(format!("sync-{id}"), self.sel.as_ref() == Some(&id))
                    .min_h(px(34.0))
                    .px(px(14.0))
                    .child(s.icon(i, 22.0))
                    .child(strong(s.name(d)).flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis())
                    .when(!d.ready(), |x| x.child(small(status_text(d)).text_color(t.quiet)))
                    .child(brand(&d.info.brand, 20.0, t.quiet))
                    .child(switch(SharedString::from(format!("sw-{id}")), on, usable, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let mut x = targets.clone().unwrap_or_else(|| all.clone());
                        if on { x.retain(|q| *q != id) } else { x.push(id.clone()) }
                        let whole = all.iter().all(|q| x.contains(q));
                        this.patch(cx, |l| l.devices = (!whole).then_some(x));
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = (this.sel.as_ref() != Some(&pick)).then(|| pick.clone());
                        this.select_device(id, cx);
                    })),
            );
        }
        let limited = targets.is_some();
        let panel = div()
            .child(panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(36.0))
                    .px(px(14.0))
                    .py(px(4.0))
                    .border_t_1()
                    .border_color(t.ground)
                    .child(head("Synced devices", 15.0))
                    .child(link("sync-all", "Sync all", limited, cx.listener(|this, _, _, cx| this.patch(cx, |l| l.devices = None)))),
            )
            .child(sync);
        div()
            .size_full()
            .flex()
            .gap(px(1.0))
            .child(main)
            .child(scroll("light-side", &self.scroller("light"), panel).w(px(side)).h_full().flex_none().bg(t.panel))
            .into_any_element()
    }
}

fn window_text() -> gpui::TextStyle {
    gpui::TextStyle {
        font_family: "Barlow".into(),
        font_weight: FontWeight::SEMIBOLD,
        color: rgb(INK).into(),
        ..Default::default()
    }
}

/// Every hue around, white in the middle.
fn wheel_image() -> Arc<gpui::RenderImage> {
    thread_local!(static IMAGE: Arc<gpui::RenderImage> = {
        const N: u32 = 392;
        let r = N as f32 / 2.0;
        let i = image::RgbaImage::from_fn(N, N, |x, y| {
            let (dx, dy) = ((x as f32 + 0.5 - r) / r, (y as f32 + 0.5 - r) / r);
            let d = dx.hypot(dy);
            let c = aurex_core::color::hsv((dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0), d.min(1.0), 1.0);
            image::Rgba([c[2] as u8, c[1] as u8, c[0] as u8, (((1.0 - d) * r).clamp(0.0, 1.0) * 255.0) as u8])
        });
        Arc::new(gpui::RenderImage::new(vec![image::Frame::new(i)]))
    });
    IMAGE.with(Clone::clone)
}
