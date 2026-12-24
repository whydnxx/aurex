use aurex_core::desk::SCENE;

use super::*;

const LIGHT_TEXT: u32 = 0xe4e4e4;

impl Main {
    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        self.setup = None;
        self.page = Page::Home;
        self.sel = None;
        self.act(cx, |m, cx| {
            let first = !m.cfg.setup_done;
            m.change(cx, |c| c.setup_done = true);
            // Skipped before looking: start now, as nothing has been looked for yet.
            if first && m.desk().devices.is_empty() {
                m.reconnect(cx);
            }
        });
        cx.notify();
    }

    fn step(&mut self, step: u8, cx: &mut Context<Self>) {
        self.setup = Some(step);
        cx.notify();
    }

    pub(super) fn setup_page(&mut self, step: u8, s: &Snap, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let light: gpui::Hsla = rgb(LIGHT_TEXT).into();
        let title = |x: String, size: f32| div().text_size(px(size)).line_height(gpui::relative(1.15)).font_weight(FontWeight::MEDIUM).child(x);
        let big = |b: gpui::Stateful<gpui::Div>| b.h(px(44.0)).px(px(18.0));
        let plain = |s: String| div().text_size(px(15.0)).text_color(rgb(0xb9b9b9)).child(s);
        let devices = &s.desk().devices;
        let stuck: Vec<usize> = (0..devices.len()).filter(|&i| devices[i].status == Status::Unsupported).collect();

        let want = |light, room| Want { cam: Cam::Desk, detail: self.detail(s), light, room };
        let want = match step {
            3 => want(Light::Live, 0.35),
            // Every object lights up as its device answers.
            _ => {
                let found = |l: usize| step > 0 && s.desk().scene.get(l).is_some_and(|m| m.is_some());
                let warm = Rgb::hex(0xFFD9A8).color();
                want(Light::Still((0..SCENE.leds.len()).map(|l| if found(l) { warm } else { [0.0; 3] }).collect()), 0.1)
            }
        };
        let panel = div().relative().flex().flex_col().items_start().gap(px(14.0)).w(px(430.0));
        let panel = match step {
            0 => panel
                .child(title("Let's find your lights".into(), 34.0))
                .child(plain("Aurex looks for RGB hardware connected to this computer. Each device lights up here when it answers, and its real lights will follow Aurex from then on.".into()))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(big(btn("begin", "scan", "Start looking", true, true, cx.listener(|this, _, _, cx| {
                            this.act(cx, |m, cx| m.reconnect(cx));
                            this.step(1, cx);
                        }))))
                        .child(big(btn("skip", "", "Skip setup", false, true, cx.listener(|this, _, _, cx| this.finish_setup(cx))))),
                ),
            1 => {
                let n = devices.iter().filter(|d| d.ready()).count();
                let head = if s.scanning {
                    "Looking for lights…".to_string()
                } else if n == 0 {
                    "No devices found".to_string()
                } else {
                    count(n, "Found {0} device", "Found {0} devices")
                };
                let rows = devices.iter().enumerate().map(|(i, d)| {
                    let what = if d.ready() { count(d.shape.len(), "{0} light", "{0} lights") } else { status_text(d).to_string() };
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .min_h(px(32.0))
                        .text_size(px(15.0))
                        .child(s.icon(i, 24.0))
                        .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(d.info.name.clone()))
                        .child(brand(&d.info.brand, 20.0, light))
                        .child(div().flex_none().min_w(px(62.0)).flex().justify_end().text_color(rgb(0xb0b0b0)).child(what))
                });
                let next = if stuck.is_empty() && s.rivals.is_empty() && !devices.is_empty() { 3 } else { 2 };
                panel
                    .child(title(head, 28.0))
                    .child(div().id("found").w_full().min_h(px(180.0)).max_h(px(300.0)).overflow_y_scroll().children(rows))
                    .when(!s.scanning, |p| {
                        p.child(big(btn("next", "", "Continue", true, true, cx.listener(move |this, _, _, cx| this.step(next, cx)))))
                    })
            }
            2 => {
                let line = |b: &str, text: String, el: AnyElement| {
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(rgb(0x4a4a4a))
                        .children((!b.is_empty()).then(|| brand(b, 26.0, light)))
                        .child(div().flex_1().min_w_0().text_size(px(15.0)).child(text))
                        .child(el)
                };
                let mut p = panel.child(title((if devices.is_empty() { "No lights yet" } else { "A few things to sort out" }).into(), 28.0));
                for (i, r) in s.rivals.iter().enumerate() {
                    let rival = r.clone();
                    let close = btn(("close", i), "close", "Close it", false, true, cx.listener(move |this, _, _, cx| this.act(cx, |m, cx| m.close_rival(&rival, cx))));
                    p = p.child(line(r.brand, fill("{0} is also running and would fight over the lights.", &[r.name]), close.into_any_element()));
                }
                if !stuck.is_empty() || devices.is_empty() {
                    let names = stuck.iter().map(|&i| devices[i].info.name.clone()).collect::<Vec<_>>().join(", ");
                    let text = if stuck.is_empty() {
                        "OpenRGB knows many more devices. Start it with its SDK server on, then connect.".into()
                    } else {
                        fill("{0} can be driven through OpenRGB. Start it with its SDK server on, then connect.", &[&names])
                    };
                    let connect = btn("connect", "api", "Connect", false, true, cx.listener(|this, _, _, cx| {
                        this.act(cx, |m, cx| {
                            m.cfg.settings.openrgb = true;
                            m.reconnect(cx);
                        });
                        this.step(1, cx);
                    }));
                    let brand = stuck.first().map_or("", |&i| devices[i].info.brand.as_str());
                    p = p.child(line(brand, text, connect.into_any_element()));
                }
                if devices.is_empty() {
                    let sample = btn("sample", "devices", "Show samples", false, true, cx.listener(|this, _, _, cx| {
                        this.act(cx, |m, cx| {
                            m.cfg.settings.samples = true;
                            m.reconnect(cx);
                        });
                        this.step(1, cx);
                    }));
                    p = p.child(line("", "Or try Aurex with seven pretend devices.".into(), sample.into_any_element()));
                }
                p.child(big(btn("later", "", "Continue", true, true, cx.listener(|this, _, _, cx| this.step(3, cx)))))
            }
            _ => {
                let looks = s.cfg.profiles.iter().take(5).enumerate().map(|(i, p)| {
                    let (id, on) = (p.id.clone(), p.id == s.cfg.current);
                    let tone = p.tone().map(|l| l.stops.clone()).unwrap_or_default();
                    big(btn(("look", i), "", "", on, true, cx.listener(move |this, _, _, cx| this.act(cx, |m, cx| m.use_profile(&id, cx)))))
                        .child(swatch(tone).w(px(30.0)).h(px(20.0)))
                        .child(p.name.clone())
                });
                let looks: Vec<_> = looks.collect();
                panel
                    .child(title("Pick a look to start with".into(), 28.0))
                    .child(div().flex().flex_wrap().gap(px(8.0)).children(looks))
                    .child(big(btn("open", "home", "Open Aurex", true, true, cx.listener(|this, _, _, cx| this.finish_setup(cx)))))
            }
        };
        div()
            .relative()
            .size_full()
            .bg(rgb(0x0a0a0a))
            .text_color(light)
            .child(div().absolute().inset_0().child(picture(&self.model, "setup", want, None, nothing, cx).size_full()))
            .child(
                div().absolute().left_0().bottom_0().pt(px(26.0)).pl(px(44.0)).pr(px(48.0)).pb(px(40.0)).child(
                    gpui::canvas(|_, _, _| {}, |b, _, w, _| paint_cut(b, [0.0, 22.0, 0.0, 0.0], gpui::rgba(0x0c0d0fe6), w)).absolute().inset_0().size_full(),
                ).child(panel),
            )
            .child(
                div()
                    .id("setup-bar")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(43.0))
                    .pl(px(16.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(mark(22.0))
                    .child(head("Aurex", 18.0))
                    .child(div().flex_1())
                    .child(window_buttons(window)),
            )
            .into_any_element()
    }
}
