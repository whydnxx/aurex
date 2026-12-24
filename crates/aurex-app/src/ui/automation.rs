use aurex_core::{Rule, When, profile::{Now, winner}};

use super::*;

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const IDLE: [u32; 5] = [1, 5, 10, 30, 60];

/// An icon and a few words for when a rule applies.
pub fn describe(w: &When) -> (&'static str, String) {
    match w {
        When::Time { from, to, .. } => ("time", fill("{0} to {1}", &[&hour(*from), &hour(*to)])),
        When::App { exe } if exe.is_empty() => ("app", "No app chosen".into()),
        When::App { exe } => ("app", fill("While {0} is open", &[exe])),
        When::Idle { minutes } => ("idle", fill("After {0} idle minutes", &[&minutes.to_string()])),
    }
}

/// What the time rules do on one day: from hour, to hour, rule number.
fn blocks(rules: &[Rule], day: usize) -> Vec<(u8, u8, u64)> {
    let mut out: Vec<(u8, u8, u64)> = vec![];
    let timed: Vec<Rule> = rules.iter().filter(|r| matches!(r.when, When::Time { .. })).cloned().collect();
    for hour in 0..24 {
        let Some(r) = winner(&timed, &Now { weekday: day, hour, ..Now::default() }) else { continue };
        match out.last_mut() {
            Some(b) if b.1 == hour && b.2 == r.id => b.1 += 1,
            _ => out.push((hour, hour + 1, r.id)),
        }
    }
    out
}

impl Main {
    fn rule(&mut self, id: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Rule)) {
        self.act(cx, |m, cx| {
            m.change(cx, |c| {
                if let Some(r) = c.rules.iter_mut().find(|r| r.id == id) {
                    f(r);
                }
            })
        });
    }

    fn rule_row(&self, s: &Snap, i: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme();
        let r = &s.cfg.rules[i];
        let id = r.id;
        let key = |k: &str| format!("rule-{id}-{k}");
        let kinds = ["Between", "While an app is open", "When idle for"];
        let kind = match r.when {
            When::Time { .. } => 0,
            When::App { .. } => 1,
            When::Idle { .. } => 2,
        };
        let first_app = s.apps.first().map(|a| a.exe.clone()).unwrap_or_default();
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(t.line)
            .child(switch(("rule-on", id as usize), r.on, true, cx.listener(move |this, _, _, cx| this.rule(id, cx, |r| r.on = !r.on))).mr(px(6.0)))
            .child(icon(describe(&r.when).0, 18.0, if r.on { t.accent } else { t.quiet }))
            .child(
                select(&key("kind"), kinds[kind], kinds.map(|k| k.into()).to_vec(), cx.processor(move |this, k: usize, _, cx| {
                    let exe = first_app.clone();
                    this.rule(id, cx, |r| {
                        r.when = match k {
                            0 => When::Time { from: 18, to: 22, days: [true; 7] },
                            1 => When::App { exe },
                            _ => When::Idle { minutes: 10 },
                        }
                    })
                }))
                .w(px(180.0)),
            );
        match &r.when {
            When::Time { from, to, days } => {
                let hours: Vec<SharedString> = (0..24).map(|h| hour(h).into()).collect();
                row = row
                    .child(
                        select(&key("from"), hour(*from), hours.clone(), cx.processor(move |this, h: usize, _, cx| {
                            this.rule(id, cx, |r| if let When::Time { from, .. } = &mut r.when { *from = h as u8 })
                        }))
                        .w(px(78.0)),
                    )
                    .child("and")
                    .child(
                        select(&key("to"), hour(*to), hours, cx.processor(move |this, h: usize, _, cx| {
                            this.rule(id, cx, |r| if let When::Time { to, .. } = &mut r.when { *to = h as u8 })
                        }))
                        .w(px(78.0)),
                    );
                let mut week = div().flex();
                for (d, on) in days.iter().copied().enumerate() {
                    week = week.child(
                        div()
                            .id(SharedString::from(key(&format!("day{d}"))))
                            .h(px(CONTROL))
                            .min_w(px(30.0))
                            .px(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(t.line)
                            .font_family(NARROW)
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .tab_index(0)
                            .map(|x| if on { x.bg(t.fill).font_weight(FontWeight::SEMIBOLD) } else { x.text_color(t.quiet).hover(|s| s.bg(t.raised)) })
                            .focus_visible(|s| s.border_color(t.accent))
                            .child(DAYS[d])
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rule(id, cx, |r| if let When::Time { days, .. } = &mut r.when { days[d] = !days[d] })
                            })),
                    );
                }
                row = row.child(week);
            }
            When::App { exe } => {
                let mut apps: Vec<(String, SharedString)> =
                    s.apps.iter().map(|a| (a.exe.clone(), format!("{} ({})", a.title.chars().take(40).collect::<String>(), a.exe).into())).collect();
                if !exe.is_empty() && !apps.iter().any(|a| a.0.eq_ignore_ascii_case(exe)) {
                    apps.insert(0, (exe.clone(), exe.clone().into()));
                }
                let value = if exe.is_empty() { "Open the app, then choose it here".to_string() } else { exe.clone() };
                let labels = apps.iter().map(|a| a.1.clone()).collect();
                row = row
                    .child(
                        select(&key("app"), value, labels, cx.processor(move |this, k: usize, _, cx| {
                            let exe = apps[k].0.clone();
                            this.rule(id, cx, |r| r.when = When::App { exe })
                        }))
                        .w(px(240.0)),
                    )
                    .child(btn(SharedString::from(key("refresh")), "scan", "", false, true, cx.listener(|this, _, _, cx| this.act(cx, |m, cx| m.list_open_apps(cx)))));
            }
            When::Idle { minutes } => {
                let label = |m: u32| count(m as usize, "{0} minute", "{0} minutes");
                row = row.child(
                    select(&key("idle"), label(*minutes), IDLE.map(|m| label(m).into()).to_vec(), cx.processor(move |this, k: usize, _, cx| {
                        this.rule(id, cx, |r| r.when = When::Idle { minutes: IDLE[k] })
                    }))
                    .w(px(120.0)),
                );
            }
        }
        let p = s.cfg.profiles.iter().find(|p| p.id == r.profile);
        let names = s.cfg.profiles.iter().map(|p| p.name.clone().into()).collect();
        let ids: Vec<String> = s.cfg.profiles.iter().map(|p| p.id.clone()).collect();
        row.child("use")
            .child(swatch(p.and_then(|p| p.tone()).map(|l| l.stops.clone()).unwrap_or_default()).w(px(28.0)).h(px(14.0)))
            .child(
                select(&key("prof"), p.map(|p| p.name.clone()).unwrap_or_default(), names, cx.processor(move |this, k: usize, _, cx| {
                    let p = ids[k].clone();
                    this.rule(id, cx, |r| r.profile = p)
                }))
                .w(px(150.0)),
            )
            .child(div().flex_1())
            .child(btn(SharedString::from(key("up")), "up", "Move up", false, i > 0, cx.listener(move |this, _, _, cx| {
                this.act(cx, |m, cx| m.change(cx, |c| c.rules.swap(i, i - 1)))
            })))
            .child(btn(SharedString::from(key("del")), "trash", "Delete", false, true, cx.listener(move |this, _, _, cx| {
                this.act(cx, |m, cx| {
                    let old = m.cfg.rules.clone();
                    m.change(cx, |c| c.rules.retain(|r| r.id != id));
                    let undo = Rc::new(move |m: &mut Model, cx: &mut Context<Model>| m.change(cx, |c| c.rules = old.clone()));
                    m.say("Rule deleted.".into(), Some(undo), cx);
                })
            })))
    }

    pub(super) fn automation(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let current = s.cfg.current.clone();
        let top = div()
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap(px(12.0))
            .child(div().child(head("Automation", 21.0)).child(quiet("Rules switch profiles for you. When two apply at once, the higher one wins.")))
            .child(btn("add-rule", "plus", "Add rule", true, true, cx.listener(move |this, _, _, cx| {
                let profile = current.clone();
                this.act(cx, |m, cx| {
                    m.change(cx, |c| {
                        let id = c.rules.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                        let days = [false, false, false, false, true, true, false];
                        c.rules.insert(0, Rule { id, on: true, when: When::Time { from: 18, to: 22, days }, profile });
                    })
                })
            })));
        let rules = if s.cfg.rules.is_empty() {
            div().py(px(18.0)).border_t_1().border_b_1().border_color(t.line).child(quiet("No rules yet. Your lights stay on the profile you choose."))
        } else {
            div().border_b_1().border_color(t.line).children((0..s.cfg.rules.len()).map(|i| self.rule_row(s, i, cx)))
        };
        const ROW: f32 = 30.0;
        let at = |h: u8| gpui::relative(h as f32 / 24.0);
        let mut grid = div().relative().h(px(ROW * 7.0));
        for d in 0..7 {
            grid = grid.child(div().absolute().left_0().right_0().top(px(ROW * d as f32)).h(px(ROW - 1.0)).bg(t.field));
        }
        let mut ticks = div().relative().h(px(22.0));
        for h in [0u8, 6, 12, 18] {
            ticks = ticks.child(small(hour(h)).absolute().left(at(h)).pl(px(5.0)).text_color(t.quiet));
            grid = grid.child(div().absolute().top_0().bottom_0().left(at(h)).w(px(1.0)).bg(t.line));
        }
        for d in 0..7 {
            for (from, to, id) in blocks(&s.cfg.rules, d) {
                let Some(p) = s.cfg.rules.iter().find(|r| r.id == id).and_then(|r| s.cfg.profiles.iter().find(|p| p.id == r.profile)) else { continue };
                grid = grid.child(
                    div()
                        .absolute()
                        .left(at(from))
                        .w(at(to - from))
                        .top(px(ROW * d as f32 + 1.0))
                        .h(px(ROW - 3.0))
                        .rounded(px(2.0))
                        .overflow_hidden()
                        .child(ramp(p.tone().map(|l| l.stops.clone()).unwrap_or_default()))
                        .when(to - from > 2, |x| {
                            x.child(
                                small(p.name.clone())
                                    .absolute()
                                    .left(px(4.0))
                                    .top(px(5.0))
                                    .px(px(6.0))
                                    .bg(rgb(0x121212))
                                    .text_color(gpui::white())
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .whitespace_nowrap(),
                            )
                        }),
                );
            }
        }
        let week = div()
            .child(head("This week", 15.0).mb(px(10.0)))
            .child(
                div()
                    .flex()
                    .child(div().w(px(40.0)).flex_none().pt(px(22.0)).children(DAYS.map(|d| quiet(d).h(px(ROW)).line_height(px(ROW)))))
                    .child(div().flex_1().min_w_0().child(ticks).child(grid)),
            )
            .child(quiet("Empty hours keep the profile you chose last. App and idle rules can cut in at any time.").pt(px(10.0)).pl(px(40.0)));
        let content = div().px(px(28.0)).py(px(24.0)).child(
            div().max_w(px(1180.0)).mx_auto().flex().flex_col().gap(px(26.0)).child(top).child(rules).child(week),
        );
        scroll("automation-scroll", &self.scroller("automation"), content).size_full().bg(t.panel).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_night_shows_on_both_days_and_the_higher_rule_covers() {
        let mut fri = [false; 7];
        fri[4] = true;
        let r = |id, from, to, days| Rule { id, on: true, when: When::Time { from, to, days }, profile: "gold".into() };
        let rules = [r(1, 23, 1, [true; 7]), r(2, 20, 2, fri)];
        assert_eq!(blocks(&rules, 4), [(0, 1, 1), (20, 23, 2), (23, 24, 1)]);
        assert_eq!(blocks(&rules, 5), [(0, 1, 1), (1, 2, 2), (23, 24, 1)]);
    }
}
