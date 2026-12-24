use gpui::Stateful;

use super::*;

const QUICK: [Fx; 6] = [Fx::Wave, Fx::Spectrum, Fx::Breathe, Fx::Ripple, Fx::Comet, Fx::Fill];

impl Main {
    /// An effect as a tile that shows it running.
    pub(super) fn tile(&self, fx: Fx, on: bool, grid: (usize, usize), cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let t = theme();
        let i = fx.info();
        // Key press shows nothing until a key is pressed, so its tile borrows the ripple.
        let demo = Layer { speed: 45.0, ..if fx == Fx::Press { Layer::new(Fx::Ripple, i.colors) } else { Layer::default_for(fx) } };
        let bars = fx == Fx::Sound;
        div()
            .id(i.id)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .cursor_pointer()
            .tab_index(0)
            .hover(|s| s.text_color(t.text))
            .focus_visible(|s| s.border_1().border_color(t.accent))
            .child(if on {
                cut([0.0; 4], t.raised, t.gold, t.gold)
            } else {
                cut([0.0, 0.0, 10.0, 0.0], t.raised, t.line, t.quiet)
            })
            .child(
                div().flex_1().min_h_0().p(px(1.0)).child(if bars {
                    sound_tile(self.model.read(cx).engine.time(), grid).size_full()
                } else {
                    field(vec![demo], &self.model, grid, cx).size_full()
                }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.0))
                    .h(px(26.0))
                    .pl(px(6.0))
                    .pr(px(4.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD).border_b_2().border_color(t.gold).bg(fade_up(t.glow)))
                    .child(icon(i.id, 15.0, if on { t.accent } else { t.quiet }))
                    .child(small(i.name)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.use_effect(fx, cx)))
    }

    pub(super) fn home(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let two = s.width < 1000.0;
        let ready = s.desk().ready().count();
        let none = ready == 0 && !s.scanning;
        let title = |ic: &'static str, label: &'static str| {
            div().flex().items_center().gap(px(7.0)).child(icon(ic, 18.0, t.quiet)).child(head(label, 15.0))
        };
        let top = |ic, label, go: &'static str, page: Page, cx: &mut Context<Self>| {
            div().flex().flex_none().items_center().justify_between().min_h(px(42.0)).px(px(12.0)).py(px(4.0)).child(title(ic, label)).child(link(
                ic,
                go,
                true,
                cx.listener(move |this, _, _, cx| {
                    this.packs = false;
                    this.go(page, cx)
                }),
            ))
        };

        let now = if !s.cfg.on {
            "All lights are off".to_string()
        } else if s.cfg.layers.is_empty() {
            "No effect yet".to_string()
        } else {
            let over = " over ";
            let names = s.cfg.layers.iter().filter(|l| l.on).map(|l| l.fx.info().name).collect::<Vec<_>>().join(over);
            let n = s.desk().ready().filter(|d| s.cfg.layers.iter().any(|l| l.on && l.plays_on(&d.info.id))).count();
            format!("{names}, {}", count(n, "on {0} device", "on {0} devices"))
        };
        let profile = s.cfg.profiles.iter().find(|p| p.id == s.cfg.current);
        let card = div()
            .absolute()
            .left_0()
            .bottom_0()
            .pt(px(18.0))
            .pl(px(22.0))
            .pr(px(34.0))
            .pb(px(20.0))
            .child(
                gpui::canvas(|_, _, _| {}, move |b, _, w, _| paint_cut(b, [0.0, 22.0, 0.0, 0.0], t.panel, w)).absolute().inset_0().size_full(),
            );
        let card = if none {
            card.child(div().relative().flex().items_center().gap(px(12.0)).child(icon("plugoff", 28.0, t.accent)).child(head("No devices found", 26.0)))
                .child(quiet("Check that the RGB cable or USB plug is connected, then scan again.").relative().pt(px(5.0)).pb(px(14.0)).text_size(px(15.0)))
                .child(
                    div()
                        .relative()
                        .flex()
                        .gap(px(6.0))
                        .child(btn("rescan", "scan", "Scan again", true, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.rescan(cx)))))
                        .child(btn("packs", "pack", "See supported brands", false, true, cx.listener(|this, _, _, cx| {
                            this.packs = true;
                            this.go(Page::Devices, cx);
                        }))),
                )
        } else {
            card.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(icon(profile_icon(&s.cfg.current), 30.0, t.accent))
                    .child(head(profile.map(|p| p.name.clone()).unwrap_or_default(), 32.0)),
            )
            .child(quiet(now).relative().pt(px(5.0)).pb(px(14.0)).text_size(px(15.0)))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(px(6.0))
                    .child(btn("go-light", "lighting", "Change lighting", true, true, cx.listener(|this, _, _, cx| this.go(Page::Lighting, cx))))
                    .child(btn("go-studio", "studio", "Edit in Studio", false, true, cx.listener(|this, _, _, cx| this.go(Page::Studio, cx)))),
            )
        };
        let hero = div()
            .relative()
            .flex_grow(1.0)
            .flex_shrink_0()
            .flex_basis(px((s.width * 0.42).min(s.height - 43.0 - 330.0).max(260.0)))
            .overflow_hidden()
            .bg(gpui::black())
            .child(self.live(s, "home", room_light(s.cfg.room), cx))
            .child(card);

        let single = (s.cfg.layers.len() == 1).then(|| s.cfg.layers[0].fx);
        let tiles = QUICK.map(|fx| self.tile(fx, single == Some(fx), (12, 7), cx).h(px(110.0)));
        let effects = widget().child(top("lighting", "Effects", "All effects", Page::Lighting, cx)).child(
            div().relative().flex_1().grid().grid_cols(3).gap(px(8.0)).px(px(12.0)).pt(px(2.0)).pb(px(14.0)).children(tiles),
        );

        let mut list = div().relative().pb(px(10.0));
        for p in s.cfg.profiles.iter().take(5) {
            let on = p.id == s.cfg.current;
            let id = p.id.clone();
            list = list.child(
                self.item(format!("hp-{}", p.id), on)
                    .min_h(px(42.0))
                    .px(px(12.0))
                    .py(px(3.0))
                    .child(self.thumb(format!("home-{}", p.id), &p.layers, cx).flex_none().w(px(64.0)).h(px(36.0)))
                    .child(strong(p.name.clone()).flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap())
                    .child(icon(profile_icon(&p.id), 16.0, if on { t.accent } else { t.quiet }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        (this.lay, this.stop) = (0, 0);
                        this.viewed = id.clone();
                        this.act(cx, |m, cx| m.use_profile(&id, cx))
                    })),
            );
        }
        let profiles = widget().child(top("profiles", "Profiles", "Manage", Page::Profiles, cx)).child(list);

        let mut list = div().relative().pb(px(10.0));
        if s.desk().devices.is_empty() {
            let text = if s.scanning { "Looking for lights…" } else { "Nothing connected" };
            list = list.child(quiet(text).px(px(12.0)));
        }
        for (i, d) in s.desk().devices.iter().enumerate().take(7) {
            let id = d.info.id.clone();
            list = list.child(
                self.item(format!("hd-{id}"), false)
                    .min_h(px(30.0))
                    .px(px(12.0))
                    .child(s.icon(i, 22.0))
                    .child(div().w(px(96.0)).flex_none().overflow_hidden().whitespace_nowrap().text_ellipsis().child(s.name(d)))
                    .child(if d.ready() && !d.off {
                        meter(&s.frame.colors[i]).flex_1().h(px(8.0)).into_any_element()
                    } else {
                        let c = if d.ready() || d.status == Status::Empty { t.quiet } else { t.accent };
                        div().flex_1().min_w_0().text_color(c).whitespace_nowrap().overflow_hidden().text_ellipsis().child(status_text(d)).into_any_element()
                    })
                    .child(brand(&d.info.brand, 20.0, t.quiet))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sel = Some(id.clone());
                        this.packs = false;
                        this.go(Page::Devices, cx);
                    })),
            );
        }
        let devices = widget().child(top("devices", "Devices", "All devices", Page::Devices, cx)).child(list);

        let mut list = div().relative().px(px(12.0)).pb(px(10.0));
        if s.cfg.rules.is_empty() {
            list = list.child(quiet("Let a profile come on by itself: at a time of day, with a game, or when you step away."));
        }
        for r in s.cfg.rules.iter().take(4) {
            let (id, on) = (r.id, r.on);
            let (ic, when) = automation::describe(&r.when);
            let name = s.cfg.profiles.iter().find(|p| p.id == r.profile).map(|p| p.name.clone()).unwrap_or_default();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_h(px(52.0))
                    .child(icon(ic, 19.0, t.accent))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(strong(name)).child(quiet(when).text_ellipsis()))
                    .child(switch(("hr", id as usize), on, true, cx.listener(move |this, _, _, cx| {
                        this.act(cx, |m, cx| m.change(cx, |c| {
                            if let Some(r) = c.rules.iter_mut().find(|r| r.id == id) {
                                r.on = !r.on;
                            }
                        }))
                    }))),
            );
        }
        let rules = widget().child(top("automation", "Automation", "Edit rules", Page::Automation, cx)).child(list);

        let content = div().flex().flex_col().gap(px(10.0)).p(px(10.0)).min_h(px(s.height - 44.0)).child(hero).child(
            div().flex_none().grid().grid_cols(if two { 2 } else { 4 }).gap(px(10.0)).child(effects).child(profiles).child(devices).child(rules),
        );
        scroll("home-scroll", &self.scroller("home"), content).size_full().into_any_element()
    }

    /// A row in a list that can be picked.
    pub(super) fn item(&self, id: String, on: bool) -> Stateful<gpui::Div> {
        let t = theme();
        div()
            .id(SharedString::from(id))
            .relative()
            .flex()
            .items_center()
            .gap(px(9.0))
            .w_full()
            .cursor_pointer()
            .tab_index(0)
            .hover(|s| s.bg(t.raised.opacity(0.6)))
            .focus_visible(|s| s.bg(t.fill))
            .when(on, |d| d.bg(t.raised).child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(t.gold)))
    }
}

/// The sound effect without sound: bars that move on their own, only for its tile.
fn sound_tile(t: f64, (nx, ny): (usize, usize)) -> gpui::Canvas<()> {
    let stops = Layer::default_for(Fx::Sound).stops;
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            window.paint_quad(gpui::fill(b, rgb(0x0b0b0b)));
            let cell = gpui::size(b.size.width / nx as f32, b.size.height / ny as f32);
            for x in 0..nx {
                let k = x as f64;
                let level = (0.55 + 0.3 * (t * 3.1 + k * 0.9).sin() + 0.2 * (t * 5.3 + k * 2.1).sin()) * (1.0 - k / nx as f64 * 0.45);
                for y in 0..ny {
                    let h = 1.0 - (y as f32 + 0.5) / ny as f32;
                    let c = if h < level as f32 { at(&stops, h).hsla() } else { rgb(0x1e1f22).into() };
                    let p = gpui::point(b.left() + cell.width * (x as f32 + 0.17), b.top() + cell.height * (y as f32 + 0.17));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(p, gpui::size(cell.width * 0.66, cell.height * 0.66)), c));
                }
            }
        },
    )
}
