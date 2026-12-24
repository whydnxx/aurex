use aurex_core::{Bus, LedLayout};
use aurex_drivers::BRANDS;

use super::*;

/// What a header can have plugged in.
const PLUGGED: [Kind; 5] = [Kind::Fans, Kind::Strip, Kind::Board, Kind::Gpu, Kind::Other];

impl Main {
    fn rivals(&self, s: &Snap, cx: &mut Context<Self>) -> Vec<AnyElement> {
        s.rivals
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let rival = r.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(12.0))
                    .py(px(10.0))
                    .bg(theme().gold)
                    .text_color(rgb(INK))
                    .child(icon("warn", 18.0, rgb(INK)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(260.0))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(fill("{0} is also running.", &[r.name])))
                            .child("Two apps are driving the same lights, so they may flicker."),
                    )
                    .child(btn(("rival", i), "close", fill("Close {0}", &[r.name]), false, true, cx.listener(move |this, _, _, cx| {
                        this.act(cx, |m, cx| m.close_rival(&rival, cx))
                    })))
                    .into_any_element()
            })
            .collect()
    }

    fn table(&self, s: &Snap, chosen: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let firmware = s.width > 1100.0;
        let cell = |w: f32| div().flex_none().w(gpui::relative(w)).pr(px(10.0)).overflow_hidden().whitespace_nowrap();
        let cols: [(&str, f32); 7] = if firmware {
            [("Device", 0.31), ("Brand", 0.1), ("Lights now", 0.17), ("Connection", 0.11), ("Lights", 0.07), ("Firmware", 0.1), ("Status", 0.14)]
        } else {
            [("Device", 0.35), ("Brand", 0.11), ("Lights now", 0.16), ("Connection", 0.12), ("Lights", 0.08), ("", 0.0), ("Status", 0.18)]
        };
        let line = |bus: Bus| if bus == Bus::Usb { "usb" } else { "board" };
        let mut table = div().child(
            div().flex().items_center().h(px(32.0)).px(px(12.0)).text_color(t.quiet).children(cols.iter().filter(|c| c.1 > 0.0).map(|c| cell(c.1).child(c.0))),
        );
        for (i, d) in s.desk().devices.iter().enumerate() {
            let id = d.info.id.clone();
            let (ic, color) = match d.status {
                Status::Ready if d.off => ("offl", t.quiet),
                Status::Ready => ("check", t.quiet),
                Status::Empty | Status::PackOff => ("offl", t.quiet),
                _ => ("warn", t.accent),
            };
            table = table.child(
                self.item(format!("dev-{id}"), chosen == Some(i))
                    .gap_0()
                    .min_h(px(52.0))
                    .px(px(12.0))
                    .border_t_1()
                    .border_color(t.ground)
                    .child(
                        cell(cols[0].1).flex().items_center().gap(px(12.0)).child(s.icon(i, 32.0)).child(
                            div()
                                .min_w_0()
                                .line_height(gpui::relative(1.25))
                                .child(strong(s.name(d)).overflow_hidden().text_ellipsis())
                                .child(small(format!("{} {}", d.info.brand, d.info.name)).text_color(t.quiet).overflow_hidden().text_ellipsis()),
                        ),
                    )
                    .child(cell(cols[1].1).flex().child(brand(&d.info.brand, 22.0, t.text)))
                    .child(cell(cols[2].1).child(if d.ready() { meter(&s.frame.colors[i]).w(gpui::relative(0.9)).h(px(14.0)) } else { meter(&[]).w(gpui::relative(0.9)).h(px(14.0)) }))
                    .child(cell(cols[3].1).flex().items_center().gap(px(7.0)).child(icon(line(d.info.bus), 16.0, t.quiet)).child(d.info.bus.label()))
                    .child(cell(cols[4].1).child(if d.ready() { d.shape.len().to_string() } else { "0".into() }))
                    .when(firmware, |x| x.child(cell(cols[5].1).child(small(d.info.firmware.clone()).overflow_hidden().text_ellipsis())))
                    .child(cell(cols[6].1).flex().items_center().gap(px(6.0)).text_color(color).child(icon(ic, 16.0, color)).child(status_text(d)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sel = Some(id.clone());
                        cx.notify();
                    })),
            );
        }
        table.into_any_element()
    }

    fn openrgb_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.model.read(cx).cfg.settings.openrgb;
        btn("openrgb", if on { "scan" } else { "api" }, if on { "Look for OpenRGB again" } else { "Connect to OpenRGB" }, true, true, cx.listener(|this, _, _, cx| {
            this.act(cx, |m, cx| {
                m.cfg.settings.openrgb = true;
                m.reconnect(cx);
            })
        }))
    }

    fn device_panel(&self, i: usize, s: &Snap, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let d = &s.desk().devices[i];
        let id = d.info.id.clone();
        let (cam, object) = self.camera(s, Some(i));
        let want = Want { cam, detail: Detail::Low, light: Light::Live, room: 0.5 };
        let mut p = div().flex().flex_col().gap(px(14.0)).p(px(12.0)).child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(s.icon(i, 34.0))
                .child(div().flex_1().min_w_0().child(head(s.name(d), 15.0)).child(quiet(format!("{} {}", d.info.brand, d.info.name))))
                .child(brand(&d.info.brand, 26.0, t.text)),
        );
        // Headers can't tell what is plugged in, so that is asked here.
        if let (LedLayout::Chain { default, max }, true) = (&d.info.leds, matches!(d.status, Status::Ready | Status::Empty)) {
            let n = s.cfg.devices.get(&id).and_then(|c| c.leds).unwrap_or(*default);
            let (a, b) = (id.clone(), id.clone());
            p = p.child(
                div()
                    .child(strong("What is plugged in here?"))
                    .child(quiet("This connector can't tell. Set 0 lights if it is empty.").pb(px(7.0)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(select("plugged", d.kind.label(), PLUGGED.map(|k| k.label().into()).to_vec(), cx.processor(move |this, k: usize, _, cx| {
                                this.act(cx, |m, cx| m.set_device(&a, cx, |d| d.kind = Some(PLUGGED[k])))
                            })))
                            .child(slider("count", "", "Number of lights", Range { v: n as f32, lo: 0.0, hi: *max as f32, unit: "" }, cx.processor(
                                move |this, v: f32, _, cx| this.act(cx, |m, cx| m.set_device(&b, cx, |d| d.leds = Some(v as usize))),
                            ))),
                    ),
            );
        }
        let forget = id.clone();
        p = match d.status {
            Status::Ready => {
                let (flash, off) = (id.clone(), id.clone());
                let trims = ["Red", "Green", "Blue", "Brightness"].into_iter().enumerate().map(|(k, label)| {
                    let id = id.clone();
                    slider(("trim", k), "", label, Range { v: d.trim[k] as f32, lo: 0.0, hi: 100.0, unit: "%" }, cx.processor(move |this, v: f32, _, cx| {
                        this.act(cx, |m, cx| m.set_device(&id, cx, |d| d.trim[k] = v as u8))
                    }))
                });
                let trims: Vec<_> = trims.collect();
                p.child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(btn("flash", "flash", "Identify", false, true, cx.listener(move |this, _, _, cx| this.act(cx, |m, _| m.engine.flash(&flash)))).flex_1())
                        .child(btn("edit-dev", "paint", "Edit lights", false, true, cx.listener(|this, _, _, cx| {
                            this.zoomed = true;
                            this.go(Page::Studio, cx);
                        })).flex_1()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(div().flex_1().min_w_0().child(strong("Lights on this device")).child(quiet("Turn off to keep it dark whatever is playing.")))
                        .child(switch("dev-on", !d.off, true, cx.listener(move |this, _, _, cx| this.act(cx, |m, cx| m.set_device(&off, cx, |d| d.off = !d.off))))),
                )
                .child(
                    div()
                        .child(strong("Color correction"))
                        .child(quiet("Lower a channel until white looks the same on every device.").pb(px(7.0)))
                        .child(div().flex().flex_col().gap(px(6.0)).children(trims)),
                )
            }
            Status::Lost => p
                .child(quiet("Its settings are kept. The lights come back on their own when you plug it in."))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(btn("retry", "scan", "Try to reconnect", true, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.rescan(cx)))))
                        .child(btn("forget", "trash", "Remove from list", false, true, cx.listener(move |this, _, _, cx| {
                            this.sel = None;
                            this.act(cx, |m, _| m.engine.forget(&forget))
                        }))),
                ),
            Status::Unsupported => p
                .child("Aurex recognizes this device but can't drive it directly yet. It can through OpenRGB, a free program that knows many more devices: start OpenRGB, turn on its SDK server, then connect.")
                .child(div().flex().child(self.openrgb_button(cx))),
            Status::PackOff => {
                let brand = d.info.brand.clone();
                p.child(quiet("You turned this brand off, so Aurex leaves the device alone.")).child(div().flex().child(btn(
                    "pack-on",
                    "power",
                    fill("Turn on {0}", &[&d.info.brand]),
                    true,
                    true,
                    cx.listener(move |this, _, _, cx| this.act(cx, |m, cx| m.set_pack(&brand, true, cx))),
                )))
            }
            Status::Empty => p,
        };
        div()
            .child(picture(&self.model, "device", want, object, nothing, cx).w_full().h(px(w * 10.0 / 16.0)))
            .child(p)
            .into_any_element()
    }

    fn packs_page(&self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let cols = ((s.width - 56.0) / 290.0).floor().clamp(1.0, 4.0) as u16;
        let mut grid = div().grid().grid_cols(cols).gap(px(10.0));
        for b in &BRANDS {
            let on = !s.cfg.packs_off.contains(b.name);
            let mine: Vec<usize> = (0..s.desk().devices.len()).filter(|&i| s.desk().devices[i].info.brand.eq_ignore_ascii_case(b.name)).collect();
            let (how, color) = match b.native {
                Some(_) => ("Built in", t.accent),
                None => ("Through OpenRGB", t.quiet),
            };
            let used = if mine.is_empty() {
                div().child(quiet("Nothing connected"))
            } else {
                div().flex().gap(px(8.0)).children(mine.iter().take(4).map(|&i| s.icon(i, 22.0)))
            };
            grid = grid.child(
                widget().gap(px(12.0)).px(px(18.0)).pt(px(18.0)).pb(px(10.0)).child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(34.0))
                        .child(match b.logo {
                            Some(l) => gpui::svg().path(format!("logos/{l}.svg")).size(px(34.0)).text_color(t.text),
                            None => icon("pack", 28.0, t.quiet),
                        })
                        .child(switch(b.name, on, true, cx.listener(move |this, _, _, cx| this.act(cx, |m, cx| m.set_pack(b.name, !on, cx))))),
                )
                .child(div().relative().flex_1().min_h(px(56.0)).child(head(b.name, 17.0)).child(quiet(b.native.unwrap_or(b.makes))))
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_between()
                        .min_h(px(40.0))
                        .pr(px(8.0))
                        .border_t_1()
                        .border_color(t.line)
                        .child(used)
                        .child(small(how).text_color(color)),
                ),
            );
        }
        let content = div().px(px(28.0)).py(px(24.0)).child(
            div()
                .max_w(px(1240.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().max_w(px(560.0)).child("Aurex talks to some hardware by itself: ASUS Aura boards, and anything that follows the Windows Dynamic Lighting standard. OpenRGB covers the rest, and a pack can add a USB device of your own."))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(self.openrgb_button(cx))
                        .child(btn("packs-folder", "pack", "Open packs folder", false, true, cx.listener(|this, _, _, cx| {
                            let dir = Model::dir().join("packs");
                            match std::fs::create_dir_all(&dir) {
                                Ok(()) => cx.open_with_system(&dir),
                                Err(e) => this.act(cx, |m, cx| m.say(e.to_string(), None, cx)),
                            }
                        })))
                        .child(btn("packs-reload", "reset", "Load packs again", false, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.reconnect(cx))))),
                )
                .child(grid),
        );
        scroll("packs-scroll", &self.scroller("packs"), content).size_full().bg(t.panel).into_any_element()
    }

    pub(super) fn devices(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(38.0))
            .px(px(12.0))
            .bg(t.panel)
            .child(tab("tab-devices", "devices", "Devices", !self.packs, cx.listener(|this, _, _, cx| {
                this.packs = false;
                cx.notify();
            })))
            .child(tab("tab-packs", "pack", "Brand packs", self.packs, cx.listener(|this, _, _, cx| {
                this.packs = true;
                cx.notify();
            })))
            .child(div().flex_1())
            .child(btn("scan", "scan", if s.scanning { "Scanning…" } else { "Scan again" }, false, !s.scanning, cx.listener(|this, _, _, cx| {
                this.act(cx, |m, cx| m.rescan(cx))
            })));
        let page = div().size_full().flex().flex_col().gap(px(1.0)).child(bar);
        if self.packs {
            return page.child(div().flex_1().min_h_0().child(self.packs_page(s, cx))).into_any_element();
        }
        if s.desk().devices.is_empty() {
            let want = Want { cam: Cam::Desk, detail: Detail::Low, light: Light::Live, room: 0.16 };
            return page
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .bg(t.panel)
                        .child(picture(&self.model, "empty", want, None, nothing, cx).flex_1().min_h_0().w_full())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .p(px(16.0))
                                .child(
                                    div()
                                        .child(div().flex().items_center().gap(px(7.0)).child(icon("plugoff", 18.0, t.accent)).child(head(if s.scanning { "Looking for lights…" } else { "No devices found" }, 15.0)))
                                        .child(quiet("Check that the RGB cable or USB plug is connected. If Aurex doesn't know the brand, OpenRGB may.")),
                                )
                                .child(div().flex().child(self.openrgb_button(cx))),
                        ),
                )
                .into_any_element();
        }
        let chosen = self.selected(s).unwrap_or(0);
        self.sel = Some(s.desk().devices[chosen].info.id.clone());
        let w = if s.width < 1180.0 { 252.0 } else { 292.0 };
        let list = div().children(self.rivals(s, cx)).child(self.table(s, Some(chosen), cx));
        page.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(1.0))
                .child(scroll("devices-scroll", &self.scroller("devices"), list).flex_1().h_full().bg(t.panel))
                .child(scroll("device-side", &self.scroller("device"), self.device_panel(chosen, s, w, cx)).w(px(w)).h_full().flex_none().bg(t.panel)),
        )
        .into_any_element()
    }
}
