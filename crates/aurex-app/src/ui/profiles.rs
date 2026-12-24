use super::*;

impl Main {
    pub(super) fn profiles(&mut self, s: &Snap, cx: &mut Context<Self>) -> AnyElement {
        let t = theme();
        let Some(v) = s.cfg.profiles.iter().find(|p| p.id == self.viewed).or(s.cfg.profiles.first()).cloned() else {
            return div().into_any_element();
        };
        self.viewed = v.id.clone();
        let using = v.id == s.cfg.current;

        let layers = s.cfg.layers.clone();
        let mut list = div().child(
            div().flex().items_center().justify_between().min_h(px(43.0)).px(px(12.0)).child(head("Profiles", 21.0)).child(btn(
                "new-profile",
                "plus",
                "New from current",
                false,
                true,
                cx.listener(move |this, _, window, cx| {
                    let layers = layers.clone();
                    let name = "New profile";
                    this.viewed = this.model.update(cx, |m, cx| m.add_profile(name.into(), layers, cx));
                    this.begin_naming(name, window, cx);
                }),
            )),
        );
        for p in &s.cfg.profiles {
            let (id, now) = (p.id.clone(), p.id == s.cfg.current);
            let info = p.layers.iter().map(|l| l.fx.info().name).collect::<Vec<_>>().join(", ");
            list = list.child(
                self.item(format!("p-{}", p.id), p.id == v.id)
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(t.ground)
                    .child(self.thumb(format!("list-{}", p.id), &p.layers, cx).flex_none().w(px(96.0)).h(px(54.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(strong(p.name.clone()).whitespace_nowrap().overflow_hidden().text_ellipsis())
                            .child(small(info).text_color(t.quiet).whitespace_nowrap().overflow_hidden().text_ellipsis())
                            .when(now, |d| d.child(small("In use").text_color(t.accent))),
                    )
                    .child(icon(profile_icon(&p.id), 18.0, if now { t.accent } else { t.quiet }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.viewed = id.clone();
                        this.naming = false;
                        cx.notify();
                    })),
            );
        }

        let when: Vec<String> = s.cfg.rules.iter().filter(|r| r.on && r.profile == v.id).map(|r| automation::describe(&r.when).1).collect();
        let when = if when.is_empty() { "Only when you choose it".into() } else { when.join(", ") };
        let title = if self.naming {
            div()
                .flex()
                .items_end()
                .gap(px(6.0))
                .child(div().w(px(260.0)).child(quiet("Profile name").pb(px(3.0))).child(self.name.clone()))
                .child(btn("save-name", "", "Save name", true, true, cx.listener(|this, _, _, cx| this.end_naming(cx))))
        } else {
            div().child(
                div()
                    .child(div().flex().items_center().gap(px(8.0)).child(icon(profile_icon(&v.id), 20.0, t.accent)).child(head(v.name.clone(), 19.0)))
                    .child(quiet(when)),
            )
        };
        let (id, name, copied) = (v.id.clone(), v.name.clone(), v.layers.clone());
        let (use_id, edit_id, del_id, rename) = (id.clone(), id.clone(), id, name.clone());
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(btn("use", "check", if using { "In use" } else { "Use this profile" }, true, !using, cx.listener(move |this, _, _, cx| {
                (this.lay, this.stop) = (0, 0);
                this.act(cx, |m, cx| m.use_profile(&use_id, cx))
            })))
            .child(btn("edit", "studio", "Edit in Studio", false, true, cx.listener(move |this, _, _, cx| {
                if !using {
                    (this.lay, this.stop) = (0, 0);
                    this.act(cx, |m, cx| m.use_profile(&edit_id, cx));
                }
                this.go(Page::Studio, cx);
            })))
            .child(btn("rename", "edit", "Rename", false, true, cx.listener(move |this, _, window, cx| this.begin_naming(&rename, window, cx))))
            .child(btn("copy", "dup", "Duplicate", false, true, cx.listener(move |this, _, window, cx| {
                let (name, layers) = (fill("{0} copy", &[&name]), copied.clone());
                this.viewed = this.model.update(cx, |m, cx| m.add_profile(name.clone(), layers, cx));
                this.begin_naming(&name, window, cx);
            })))
            .child(btn("delete", "trash", "Delete", false, s.cfg.profiles.len() > 1, cx.listener(move |this, _, _, cx| {
                this.naming = false;
                this.act(cx, |m, cx| m.delete_profile(&del_id, cx))
            })));
        let rows = v.layers.iter().map(|l| {
            let colors = if l.fx == Fx::Spectrum { rainbow() } else { l.stops.clone() };
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .min_h(px(28.0))
                .child(icon(l.fx.info().id, 17.0, t.quiet))
                .child(strong(l.fx.info().name).w(px(84.0)).flex_none().whitespace_nowrap())
                .child(swatch(colors).flex_1().h(px(10.0)))
                .child(small(s.who(l)).w(px(110.0)).flex_none().text_color(t.quiet).whitespace_nowrap().overflow_hidden().text_ellipsis())
        });
        let want = Want { cam: Cam::Desk, detail: self.detail(s), light: Light::Look(v.layers.clone()), room: 0.42 };
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(
                div()
                    .flex_shrink(1.0)
                    .min_h_0()
                    .h(px((s.width - 301.0) * 9.0 / 16.0))
                    .child(picture(&self.model, format!("view-{}", v.id), want, None, nothing, cx).size_full()),
            )
            .child(
                div()
                    .flex_grow(1.0)
                    .flex_shrink_0()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_x(px(40.0))
                    .gap_y(px(16.0))
                    .px(px(16.0))
                    .pt(px(14.0))
                    .pb(px(18.0))
                    .bg(t.panel)
                    .child(div().flex_1().min_w(px(260.0)).flex().flex_col().gap(px(10.0)).child(title).child(actions))
                    .child(div().flex_1().min_w(px(300.0)).max_w(px(480.0)).children(rows)),
            );
        div()
            .size_full()
            .flex()
            .gap(px(1.0))
            .child(scroll("profile-list", &self.scroller("profiles"), list).w(px(300.0)).h_full().flex_none().bg(t.panel))
            .child(main)
            .into_any_element()
    }
}
