use aurex_core::Blend;

use super::*;

/// Below this width the toolbars keep only their icons.
const TIGHT: f32 = 1130.0;

impl Main {
    fn add_layer(&mut self, fx: Fx, s: &Snap, cx: &mut Context<Self>) {
        let on = self.selected(s).map(|i| &s.desk().devices[i]).filter(|_| fx != Fx::Paint);
        let layer = Layer { devices: on.map(|d| vec![d.info.id.clone()]), ..Layer::default_for(fx) };
        let name = fx.info().name;
        let text = match on {
            Some(d) => fill("{0} added on top, only for {1}.", &[name, &s.name(d)]),
            None => fill("{0} added on top.", &[name]),
        };
        (self.lay, self.stop) = (0, 0);
        // The panel on the right is about the new layer, not the brush.
        self.tool = if fx == Fx::Paint { Tool::Paint } else { Tool::Select };
        self.act(cx, |m, cx| {
            m.new_step();
            m.edit(cx, |l| l.insert(0, layer));
            m.say(text, None, cx);
        });
    }

    /// Changes the list of layers as one step.
    fn stack(&mut self, lay: usize, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Layer>)) {
        self.act(cx, |m, cx| {
            m.new_step();
            m.edit(cx, f);
            m.new_step();
        });
        (self.lay, self.stop) = (lay, 0);
        cx.notify();
    }

    fn device_list(&self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let mut list = div().pb(px(12.0)).child(
            div().flex().items_center().gap(px(7.0)).h(px(38.0)).px(px(12.0)).child(icon("devices", 18.0, t.quiet)).child(head("Devices", 15.0)),
        );
        if s.desk().devices.is_empty() {
            list = list.child(quiet(if s.scanning { "Looking for lights…" } else { "No devices found" }).px(px(12.0)));
        }
        for (i, d) in s.desk().devices.iter().enumerate() {
            let id = d.info.id.clone();
            let (pick, mute, solo) = (id.clone(), id.clone(), id.clone());
            let alone = s.solo.as_ref() == Some(&id);
            let mini = |key: String, label: &'static str, on: bool| {
                div()
                    .id(SharedString::from(key))
                    .flex_none()
                    .h(px(22.0))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if on { t.gold } else { t.line })
                    .text_size(px(12.0))
                    .font_family(NARROW)
                    .cursor_pointer()
                    .tab_index(0)
                    .map(|x| if on { x.bg(t.gold).text_color(rgb(INK)) } else { x.text_color(t.quiet).hover(|s| s.text_color(t.text).border_color(t.quiet)) })
                    .focus_visible(|s| s.border_color(t.accent))
                    .child(label)
            };
            let mut line = self
                .item(format!("st-{id}"), self.sel.as_ref() == Some(&id))
                .pl(px(12.0))
                .pr(px(10.0))
                .py(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .child(s.icon(i, 20.0))
                                .child(strong(s.name(d)).flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis()),
                        )
                        .child(if d.ready() {
                            meter(&s.frame.colors[i]).w_full().h(px(5.0)).into_any_element()
                        } else {
                            small(status_text(d)).text_color(t.quiet).into_any_element()
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = (this.sel.as_ref() != Some(&pick)).then(|| pick.clone());
                    this.select_device(id, cx);
                }));
            if d.ready() {
                line = line
                    .child(mini(format!("off-{id}"), "Off", d.off).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.act(cx, |m, cx| m.set_device(&mute, cx, |d| d.off = !d.off));
                    })))
                    .child(mini(format!("solo-{id}"), "Solo", alone).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.act(cx, |m, cx| m.set_solo((!alone).then(|| solo.clone()), cx));
                    })));
            }
            list = list.child(line);
        }
        list.into_any_element()
    }

    fn layer_list(&self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let n = s.cfg.layers.len();
        let lay = self.lay;
        let has = lay < n;
        let names: Vec<SharedString> = aurex_core::EFFECTS.iter().map(|e| e.name.into()).collect();
        let tight = s.width < TIGHT;
        let say = |label: &'static str| if tight { "" } else { label };
        let add_label = match self.selected(s) {
            Some(i) => fill("Add layer for {0}", &[&s.name(&s.desk().devices[i])]),
            None => "Add layer".into(),
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(38.0))
            .px(px(12.0))
            .child(icon("studio", 18.0, t.quiet))
            .child(head("Layers", 15.0).mr(px(6.0)))
            .child(
                select("add-layer", add_label, names, cx.processor(|this, i: usize, window, cx| {
                    let s = this.snap(window, cx);
                    this.add_layer(aurex_core::EFFECTS[i].fx, &s, cx)
                }))
                .flex_1()
                .min_w_0()
                .max_w(px(190.0)),
            )
            .child(div().flex_1())
            .child(btn("lay-up", "up", "", false, has && lay > 0, cx.listener(move |this, _, _, cx| this.stack(lay - 1, cx, |l| l.swap(lay, lay - 1)))))
            .child(btn("lay-down", "down", "", false, has && lay + 1 < n, cx.listener(move |this, _, _, cx| this.stack(lay + 1, cx, |l| l.swap(lay, lay + 1)))))
            .child(btn("lay-dup", "dup", say("Duplicate"), false, has, cx.listener(move |this, _, _, cx| {
                this.stack(lay, cx, |l| {
                    let copy = l[lay].clone();
                    l.insert(lay, copy);
                })
            })))
            .child(btn("lay-del", "trash", say("Delete"), false, has, cx.listener(move |this, _, _, cx| {
                this.stack(lay.saturating_sub(1), cx, |l| {
                    l.remove(lay);
                })
            })));
        let mut rows = div();
        if n == 0 {
            rows = rows.child(quiet("No layers, so every light is off. Add one above to start.").px(px(12.0)).py(px(18.0)));
        }
        for (i, l) in s.cfg.layers.iter().enumerate() {
            let paint = l.fx == Fx::Paint;
            let blend = match l.blend {
                Blend::Normal => "Normal",
                Blend::Add => "Add light",
                Blend::Multiply => "Multiply",
            };
            rows = rows.child(
                self.item(format!("layer-{i}"), i == lay)
                    .h(px(44.0))
                    .border_t_1()
                    .border_color(t.ground)
                    .pr(px(12.0))
                    .gap(px(10.0))
                    .child(
                        div()
                            .id(("eye", i))
                            .flex_none()
                            .size(px(43.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .tab_index(0)
                            .hover(|s| s.bg(t.fill))
                            .focus_visible(|s| s.bg(t.fill))
                            .child(icon(if l.on { "eye" } else { "eyeoff" }, 16.0, if l.on { t.text } else { t.quiet }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.act(cx, |m, cx| m.edit(cx, |x| x[i].on = !x[i].on));
                            })),
                    )
                    .child(icon(l.fx.info().id, 17.0, if i == lay { t.accent } else { t.quiet }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(116.0))
                            .line_height(gpui::relative(1.25))
                            .child(strong(l.fx.info().name).whitespace_nowrap())
                            .child(small(s.who(l)).text_size(px(12.0)).text_color(t.quiet).whitespace_nowrap().overflow_hidden().text_ellipsis()),
                    )
                    .child(timeline(l, &self.model, cx).flex_1().min_w_0().h(px(28.0)).when(!l.on, |d| d.opacity(0.3)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(84.0))
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .line_height(gpui::relative(1.25))
                            .text_color(t.quiet)
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(small(blend))
                            .child(small(format!("{}%", l.opacity.round()))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        (this.lay, this.stop) = (i, 0);
                        if !paint {
                            this.tool = Tool::Select;
                        }
                        cx.notify();
                    })),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .child(bar)
            .child(scroll("layers-scroll", &self.scroller("layers"), rows).flex_1())
            .into_any_element()
    }

    /// The gradient with a handle for every color. Dragging the bar moves the nearest one.
    fn stops_bar(&self, l: &Layer, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme();
        let chosen = self.stop.min(l.stops.len().max(1) - 1);
        let handles = l.stops.iter().enumerate().map(|(i, s)| {
            div()
                .absolute()
                .left(gpui::relative(s.p))
                .ml(px(-7.0))
                .top(px(-4.0))
                .w(px(14.0))
                .h(px(34.0))
                .border_1()
                .border_color(gpui::black())
                .child(div().size_full().border_2().border_color(if i == chosen { t.gold } else { gpui::white() }).bg(s.c.hsla()))
        });
        let bar = div()
            .id("stops")
            .relative()
            .h(px(28.0))
            .mx(px(7.0))
            .my(px(4.0))
            .cursor_ew_resize()
            .tab_index(0)
            .border_1()
            .border_color(t.line)
            .focus_visible(|s| s.border_color(t.accent))
            .child(ramp(l.stops.clone()))
            .children(handles)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let by = match e.keystroke.key.as_str() {
                    "left" => -0.01,
                    "right" => 0.01,
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(p) = this.layer(cx).and_then(|l| l.stops.get(this.stop).map(|s| s.p)) {
                    this.move_stop(p + by, cx);
                }
            }));
        let grab = cx.processor(|this, (p, first): (gpui::Point<f32>, bool), _, cx| {
            if first {
                let Some(l) = this.layer(cx) else { return };
                let near = (0..l.stops.len()).min_by(|&a, &b| (l.stops[a].p - p.x).abs().total_cmp(&(l.stops[b].p - p.x).abs()));
                this.stop = near.unwrap_or(0);
                this.hue = None;
                cx.notify();
            } else {
                this.move_stop(p.x, cx);
            }
        });
        drag_from(bar, move |p, first, window, cx| grab((p, first), window, cx))
    }

    /// Colors keep their order, so a stop can go no further than its neighbours.
    fn move_stop(&mut self, p: f32, cx: &mut Context<Self>) {
        let i = self.stop;
        self.patch(cx, |l| {
            if l.stops.len() > 1 && i < l.stops.len() {
                let lo = if i > 0 { l.stops[i - 1].p } else { 0.0 };
                let hi = l.stops.get(i + 1).map_or(1.0, |s| s.p);
                l.stops[i].p = p.clamp(lo, hi);
            }
        });
    }

    fn inspector(&self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let l = s.cfg.layers.get(self.lay);
        let painting = self.tool == Tool::Paint;
        let mut p = div().flex().flex_col().gap(px(14.0)).p(px(12.0));
        p = if painting {
            p.child(
                div()
                    .child(div().flex().items_center().gap(px(7.0)).child(icon("paint", 18.0, t.quiet)).child(head("Paint", 15.0)))
                    .child(quiet("Drag over the lights in the picture. Zoom to a device to reach single keys.")),
            )
        } else if let Some(l) = l {
            let i = l.fx.info();
            p.child(
                div()
                    .child(div().flex().items_center().gap(px(7.0)).child(icon(i.id, 18.0, t.quiet)).child(head(i.name, 15.0)))
                    .child(quiet(i.text)),
            )
        } else {
            p.child(div().child(head("No layer selected", 15.0)).child(quiet("Add a layer to change its colors and motion.")))
        };
        let stops = l.filter(|l| l.fx.has_stops());
        if let Some(l) = stops.filter(|_| !painting) {
            p = p.child(div().flex().flex_col().gap(px(10.0)).child(self.stops_bar(l, cx)).child(self.stop_buttons(l, true, cx)));
        }
        if painting || stops.is_some() {
            let [h, sat, v] = self.hsv(cx);
            let pure = |s: f32, v: f32| Rgb::from_color(aurex_core::color::hsv(h, s, v));
            let two = |a: Rgb, b: Rgb| vec![aurex_core::Stop { c: a, p: 0.0 }, aurex_core::Stop { c: b, p: 1.0 }];
            let line = |label: &'static str, el: AnyElement| {
                div().flex().items_center().gap(px(8.0)).h(px(28.0)).child(div().w(px(74.0)).flex_none().child(label)).child(div().flex_1().min_w_0().child(el))
            };
            let hue = color_bar("hue", rainbow(), h, cx.processor(move |this, x: f32, _, cx| {
                this.set_hsv(x.min(0.999), if sat < 0.05 { 1.0 } else { sat }, if v < 0.02 { 1.0 } else { v }, cx)
            }));
            let satb = color_bar("sat", two(pure(0.0, 1.0), pure(1.0, 1.0)), sat, cx.processor(move |this, x: f32, _, cx| this.set_hsv(h, x, v.max(0.02), cx)));
            let val = color_bar("val", two(Rgb::hex(0), pure(sat, 1.0)), v, cx.processor(move |this, x: f32, _, cx| this.set_hsv(h, sat, x.max(0.02), cx)));
            p = p.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(line("Hue", hue.into_any_element()))
                    .child(line("Saturation", satb.into_any_element()))
                    .child(line("Lightness", val.into_any_element()))
                    .child(line(
                        "Hex",
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(div().flex_none().size(px(CONTROL)).rounded(px(3.0)).bg(self.color(cx).hsla()))
                            .child(div().flex_1().min_w_0().child(self.hex.clone()))
                            .into_any_element(),
                    )),
            );
        }
        if let Some(l) = l {
            let i = l.fx.info();
            if l.fx == Fx::Paint {
                let n: usize = l.paint.values().map(|m| m.len()).sum();
                let text = if n == 0 { "Choose the paint tool and drag over the lights.".into() } else { count(n, "{0} light painted.", "{0} lights painted.") };
                p = p.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(quiet(text).flex_1().min_w_0())
                        .child(btn("clear-paint", "close", "Clear", false, n > 0, cx.listener(|this, _, _, cx| this.patch(cx, |l| l.paint.clear())))),
                );
            }
            let mut c = div().flex().flex_col().gap(px(6.0));
            if i.speed {
                c = c.child(self.param("speed", "speed", "Speed", Range { v: l.speed, lo: 0.0, hi: 100.0, unit: "" }, cx, |l, v| l.speed = v));
            }
            if i.size {
                c = c.child(self.param("size", "size", "Size", Range { v: l.size, lo: 5.0, hi: 100.0, unit: "" }, cx, |l, v| l.size = v));
            }
            c = c.child(self.param("opacity", "opacity", "Opacity", Range { v: l.opacity, lo: 0.0, hi: 100.0, unit: "%" }, cx, |l, v| l.opacity = v));
            const BLENDS: [(Blend, &str); 3] = [(Blend::Normal, "Normal"), (Blend::Add, "Add light"), (Blend::Multiply, "Multiply")];
            let now = BLENDS.iter().find(|b| b.0 == l.blend).map_or("", |b| b.1);
            c = c.child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .when(i.dir, |d| d.child(self.directions(l, cx).flex_1()))
                    .child(
                        select("blend", now, BLENDS.map(|b| b.1.into()).to_vec(), cx.processor(|this, i: usize, _, cx| this.patch(cx, |l| l.blend = BLENDS[i].0)))
                            .flex_1()
                            .min_w_0(),
                    ),
            );
            p = p.child(c);
            if l.fx != Fx::Paint {
                let mut tags = div().flex().flex_wrap().gap(px(4.0)).child(btn("whole", "", "Whole desk", l.devices.is_none(), true, cx.listener(|this, _, _, cx| {
                    this.patch(cx, |l| l.devices = None)
                })));
                for d in s.desk().ready() {
                    let id = d.info.id.clone();
                    let on = l.devices.as_ref().is_some_and(|x| x.contains(&id));
                    tags = tags.child(btn(SharedString::from(format!("on-{id}")), "", s.name(d), on, true, cx.listener(move |this, _, _, cx| {
                        this.patch(cx, |l| {
                            let mut x = l.devices.take().unwrap_or_default();
                            if on { x.retain(|q| *q != id) } else { x.push(id.clone()) }
                            l.devices = (!x.is_empty()).then_some(x);
                        })
                    })));
                }
                p = p.child(div().child(strong("Plays on").mb(px(6.0))).child(tags));
            }
        }
        p.into_any_element()
    }

    pub(super) fn studio(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let (left, right) = if s.width < 1180.0 { (226.0, 252.0) } else { (256.0, 292.0) };
        // The picture gets its natural height and the layers get the rest, within reason.
        let room = s.height - 43.0 - 38.0;
        let least = s.cfg.layers.len().clamp(2, 4) as f32 * 44.0 + 38.0;
        let layers = (room - (s.width - left - right) * 9.0 / 16.0).max(least).min((room * 0.55).max(least));
        let tools = [(Tool::Select, "cursor", "Select"), (Tool::Paint, "brush", "Paint"), (Tool::Pick, "dropper", "Pick a color")];
        let tight = s.width < TIGHT;
        let say = |label: &'static str| if tight { "" } else { label };
        let zoomable = self.selected(s).is_some_and(|i| s.slot(i).is_some());
        let r = Range { v: s.cfg.room as f32, lo: 0.0, hi: 100.0, unit: "%" };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(38.0))
            .px(px(12.0))
            .bg(t.panel)
            .children(tools.map(|(tool, ic, label)| {
                btn(ic, ic, if tight && self.tool != tool { "" } else { label }, self.tool == tool, true, cx.listener(move |this, _, _, cx| {
                    this.tool = tool;
                    this.hue = None;
                    cx.notify();
                }))
            }))
            .child(
                btn("zoom", if self.zoomed { "zout" } else { "zin" }, say(if self.zoomed { "Show whole desk" } else { "Zoom to device" }), false, zoomable, cx.listener(|this, _, _, cx| {
                    this.zoomed = !this.zoomed;
                    cx.notify();
                }))
                .ml(px(6.0)),
            )
            .child(div().flex_1())
            .child(
                slider("room", "room", "Room light", r, cx.processor(|this, v: f32, _, cx| this.act(cx, |m, cx| m.change(cx, |c| c.room = v as u8))))
                    .w(px(if tight { 150.0 } else { 200.0 })),
            );
        let stage = self.stage(s, cx);
        div()
            .size_full()
            .flex()
            .gap(px(1.0))
            .child(scroll("studio-left", &self.scroller("sl"), self.device_list(s, cx)).w(px(left)).h_full().flex_none().bg(t.panel))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(div().flex_1().min_h_0().child(stage))
                    .child(bar)
                    .child(div().flex_none().h(px(layers)).child(self.layer_list(s, cx))),
            )
            .child(scroll("studio-right", &self.scroller("sr"), self.inspector(s, cx)).w(px(right)).h_full().flex_none().bg(t.panel))
            .into_any_element()
    }
}
