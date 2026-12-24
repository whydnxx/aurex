use aurex_core::Settings;

use super::*;
use crate::system;

const FPS: [(u32, &str); 2] = [(30, "30, uses less power"), (60, "60, smoothest")];

fn line(ic: &str, label: &'static str, text: &'static str) -> gpui::Div {
    let t = theme();
    div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .min_h(px(48.0))
        .border_b_1()
        .border_color(t.line)
        .child(icon(ic, 18.0, t.quiet))
        .child(div().flex_1().min_w_0().py(px(7.0)).child(label).when(!text.is_empty(), |d| d.child(quiet(text))))
}

impl Main {
    fn setting(&self, id: &'static str, label: &'static str, text: &'static str, on: bool, cx: &mut Context<Self>, f: fn(&mut Settings, bool)) -> gpui::Div {
        line(id, label, text).child(switch(id, on, true, cx.listener(move |this, _, _, cx| {
            this.act(cx, |m, cx| {
                if id == "login"
                    && let Err(e) = system::set_autostart(!on)
                {
                    return m.say(fill("Could not change it: {0}", &[&e.to_string()]), None, cx);
                }
                m.change(cx, |c| f(&mut c.settings, !on));
                if matches!(id, "api" | "devices") {
                    m.reconnect(cx);
                }
            })
        })))
    }

    pub(super) fn settings(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let g = &s.cfg.settings;
        let section = |name: &'static str| div().child(head(name, 15.0).pb(px(4.0)));
        let general = section("General")
            .child(self.setting("login", "Start when I sign in", "Your lights come on with the computer.", g.autostart, cx, |s, v| s.autostart = v))
            .child(self.setting("tray", "Keep running when the window is closed", "Aurex stays next to the clock.", g.keep_in_tray, cx, |s, v| s.keep_in_tray = v))
            .child(self.setting("lock", "Lights off when the screen is locked", "", g.off_when_locked, cx, |s, v| s.off_when_locked = v))
            .child(self.setting("sleep", "Lights off when the computer sleeps", "", g.off_when_asleep, cx, |s, v| s.off_when_asleep = v));
        let theme_button = |id: &'static str, light: bool, cx: &mut Context<Self>| {
            btn(id, "", id, g.light_theme == light, true, cx.listener(move |this, _, _, cx| {
                theme::set_light(light);
                this.act(cx, |m, cx| m.change(cx, |c| c.settings.light_theme = light))
            }))
        };
        let fps = FPS.iter().find(|f| f.0 == g.fps).map_or(g.fps.to_string(), |f| f.1.to_string());
        let looks = section("Appearance and performance")
            .child(line("theme", "Theme", "").child(div().flex().gap(px(4.0)).child(theme_button("Dark", false, cx)).child(theme_button("Light", true, cx))))
            .child(line("fps", "Light updates per second", "").child(
                select("fps-pick", fps, FPS.map(|f| f.1.into()).to_vec(), cx.processor(|this, i: usize, _, cx| {
                    this.act(cx, |m, cx| {
                        m.engine.set_fps(FPS[i].0);
                        m.change(cx, |c| c.settings.fps = FPS[i].0)
                    })
                }))
                .w(px(190.0)),
            ))
            .child(self.setting("gpu", "Sharp previews", "Turn off if a game needs the processor.", g.sharp_preview, cx, |s, v| s.sharp_preview = v));
        let keys = [("power", "Lights on or off", "L"), ("next", "Next profile", "N"), ("bright", "Brighter", "Up arrow"), ("sleep", "Dimmer", "Down arrow")];
        let keys = section("Shortcuts").children(keys.map(|(ic, label, k)| {
            line(ic, label, "").min_h(px(40.0)).child(div().flex().gap(px(4.0)).children(["Ctrl", "Alt", k].map(|k| {
                div().px(px(7.0)).py(px(1.0)).rounded(px(3.0)).border_1().border_color(t.line).bg(t.raised).text_size(px(12.0)).child(k)
            })))
        }));
        let more = section("More devices")
            .child(self.setting("api", "Connect to OpenRGB", "Drives the devices OpenRGB knows. It has to be running with its SDK server on. Nothing leaves this computer.", g.openrgb, cx, |s, v| s.openrgb = v))
            .child(self.setting("devices", "Show sample devices", "Seven pretend devices, to try things without the hardware.", g.samples, cx, |s, v| s.samples = v));
        let last = div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .pb(px(20.0))
            .child(btn("again", "setup", "Run setup again", false, true, cx.listener(|this, _, _, cx| {
                this.setup = Some(0);
                cx.notify();
            })))
            .child(btn("report", "report", "Copy problem report", false, true, cx.listener(|this, _, _, cx| {
                this.act(cx, |m, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(m.report()));
                    m.say("Report copied.".into(), None, cx);
                })
            })));
        let content = div().px(px(28.0)).py(px(24.0)).child(
            div()
                .max_w(px(760.0))
                .mx_auto()
                .flex()
                .flex_col()
                .gap(px(30.0))
                .child(head("Settings", 21.0))
                .child(general)
                .child(looks)
                .child(keys)
                .child(more)
                .child(last)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(12.0))
                        .pb(px(20.0))
                        .child(div().flex_1().min_w(px(300.0)).child(strong(concat!("Aurex ", env!("CARGO_PKG_VERSION")))).child(quiet(
                            "Copyright © 2026 WYCA. Free software under the GNU General Public License, version 3. It comes without any warranty.",
                        )))
                        .child(btn("license", "report", "Read the license", false, true, cx.listener(|_, _, _, cx| {
                            cx.open_url("https://www.gnu.org/licenses/gpl-3.0.html")
                        }))),
                ),
        );
        scroll("settings-scroll", &self.scroller("settings"), content).size_full().bg(t.panel).into_any_element()
    }
}
