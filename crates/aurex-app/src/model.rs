//! The one place that changes things. Windows read from it and call its methods.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use aurex_core::{
    Color, Config, Desk, DeskDevice, Engine, Fx, Layer, Placement, Profile, Rgb,
    config::DeviceSettings,
    engine::{Frame, Scene, showcase},
    profile::{Now, winner},
};
use aurex_drivers::Options;
use gpui::{App, Context, Entity, Task, Window};

use crate::{
    audio::Listener,
    scene::{Cam, Detail, Rect, Shot, relight},
    system::{self, OpenApp, Rival},
    text::fill,
};

/// Edits closer together than this are one step for Undo, so dragging a slider is one step.
const SAME_EDIT: Duration = Duration::from_millis(700);
const TOAST: Duration = Duration::from_secs(5);

/// A picture that a window wants to show.
#[derive(Clone, PartialEq)]
pub struct Want {
    pub cam: Cam,
    pub detail: Detail,
    pub light: Light,
    pub room: f32,
}

#[derive(Clone, PartialEq)]
pub enum Light {
    /// What the devices are showing.
    Live,
    /// A look on the full desk, whatever is connected.
    Look(Vec<Layer>),
    /// Fixed colors.
    Still(Vec<Color>),
}

struct View {
    want: Want,
    shot: Option<Shot>,
    /// What is on screen, eased toward where it should be.
    rect: Option<Rect>,
    moved: Instant,
    /// Seen since the last round of drawing. Views nobody asks for are dropped.
    asked: bool,
    done: Option<(Want, Rect, u64)>,
}

/// Pictures being shown, by name.
#[derive(Default)]
pub struct Views {
    map: HashMap<String, View>,
    round: u64,
    busy: bool,
    /// Something on screen moves with time even if no picture changed.
    pub animated: bool,
    /// Replaced pictures, and whether the tray panel showed them.
    old: Vec<(bool, Arc<gpui::RenderImage>)>,
}

impl Views {
    pub fn ask(&mut self, key: &str, want: Want) {
        match self.map.get_mut(key) {
            Some(v) => {
                if v.want.cam != want.cam {
                    v.rect = None;
                }
                (v.want, v.asked) = (want, true);
            }
            None => {
                let v = View { want, shot: None, rect: None, moved: Instant::now(), asked: true, done: None };
                self.map.insert(key.into(), v);
            }
        }
    }

    /// The picture, and the part of it to show, moving smoothly toward `to`.
    pub fn show(&mut self, key: &str, to: Rect) -> (Option<Shot>, Rect) {
        let Some(v) = self.map.get_mut(key) else { return (None, to) };
        let dt = v.moved.elapsed().as_secs_f32().min(0.12);
        v.moved = Instant::now();
        let r = match v.rect {
            None => to,
            Some(r) => {
                let k = 1.0 - (-dt * 7.0).exp();
                let go = |a: f32, b: f32| if (b - a).abs() < 5e-4 { b } else { a + (b - a) * k };
                Rect { x: go(r.x, to.x), y: go(r.y, to.y), w: go(r.w, to.w), h: go(r.h, to.h) }
            }
        };
        v.rect = Some(r);
        (v.shot.clone().filter(|_| v.done.as_ref().is_some_and(|d| d.0.cam == v.want.cam)), r)
    }

    pub fn rect(&self, key: &str) -> Option<Rect> {
        self.map.get(key)?.rect
    }

    /// Pictures that were replaced. Their graphics memory is freed by the window that showed them.
    pub fn replaced(&mut self, tray: bool) -> Vec<Arc<gpui::RenderImage>> {
        let (mine, rest) = std::mem::take(&mut self.old).into_iter().partition(|o| o.0 == tray);
        self.old = rest;
        mine.into_iter().map(|o| o.1).collect()
    }
}

/// Pictures in the tray panel have names that start with this, as each window has its own memory.
pub const TRAY: &str = "tray";

pub type Undo = Rc<dyn Fn(&mut Model, &mut Context<Model>)>;

pub struct Toast {
    pub text: String,
    pub undo: Option<Undo>,
    until: Instant,
}

pub struct Model {
    pub cfg: Config,
    pub engine: Engine,
    path: PathBuf,
    save_at: Option<Instant>,
    past: Vec<Vec<Layer>>,
    last_edit: Option<Instant>,
    pub solo: Option<String>,
    pub toast: Option<Toast>,
    pub views: Rc<RefCell<Views>>,
    pub rivals: Vec<Rival>,
    pub open_apps: Vec<OpenApp>,
    /// Rule in charge: its number and profile.
    rule: Option<(u64, String)>,
    /// What to go back to when no rule applies.
    home: Option<String>,
    locked: bool,
    asleep: bool,
    listener: Option<Listener>,
    listen_again: Instant,
    keys_down: BTreeSet<u8>,
    /// Frame counter at the last look, to know if anything changed.
    seen: u64,
    pub scan_from: Option<u64>,
    background: Vec<Task<()>>,
}

impl Model {
    pub fn dir() -> PathBuf {
        if let Some(d) = std::env::var_os("AUREX_CONFIG_DIR") {
            return d.into();
        }
        if let Some(d) = system::own_folder() {
            return d;
        }
        let base = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { None };
        let base = base.or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from));
        let home = || std::env::home_dir().unwrap_or_default().join(".config");
        base.unwrap_or_else(home).join("Aurex")
    }

    fn options(cfg: &Config) -> Options {
        let samples = cfg.settings.samples;
        Options {
            packs: Some(Self::dir().join("packs")),
            openrgb: cfg.settings.openrgb,
            samples,
        }
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        let path = Self::dir().join("config.json");
        let mut cfg = Config::load(&path);
        if let Some(on) = system::autostart() {
            cfg.settings.autostart = on;
        }
        crate::ui::theme::set_light(cfg.settings.light_theme);
        let scene = Scene { layers: cfg.layers.clone(), on: cfg.on, master: cfg.master, solo: None };
        // Until the user says to start looking, no device is touched.
        let engine = Engine::start(
            if cfg.setup_done { aurex_drivers::backends(&Self::options(&cfg)) } else { vec![] }, scene, cfg.settings.fps, cfg.devices.clone(), cfg.packs_off.clone(),
        );
        let mut m = Self {
            engine, path, save_at: None, past: vec![], last_edit: None, solo: None, toast: None,
            views: Rc::default(), rivals: vec![], open_apps: vec![], rule: None, home: None, locked: false, asleep: false,
            listener: None, listen_again: Instant::now(), keys_down: BTreeSet::new(), seen: 0, scan_from: None,
            background: vec![], cfg,
        };
        m.background = vec![
            cx.spawn(async move |this, cx| {
                loop {
                    let wait = this.update(cx, |m, cx| m.beat(cx)).unwrap_or(Duration::from_secs(1));
                    cx.background_executor().timer(wait).await;
                }
            }),
            cx.spawn(async move |this, cx| {
                loop {
                    let facts = cx.background_executor().spawn(async { system::now() }).await;
                    if this.update(cx, |m, cx| m.check(facts.0, facts.1, cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                }
            }),
        ];
        m
    }

    // ---- the picture loop ----

    /// Runs many times a second: feeds the reactive effects and draws the pictures on screen.
    fn beat(&mut self, cx: &mut Context<Self>) -> Duration {
        self.react();
        if self.save_at.is_some_and(|t| t <= Instant::now()) {
            self.save_now();
        }
        if self.toast.as_ref().is_some_and(|t| t.until <= Instant::now()) {
            self.toast = None;
            cx.notify();
        }
        let shown = cx.windows().into_iter().any(|w| w.update(cx, |_, w, _| w.is_visible()).unwrap_or(false));
        if !shown {
            let idle = self.listener.is_none() && !self.wants(Fx::Press);
            return Duration::from_millis(if idle { 400 } else { 33 });
        }
        self.draw(cx);
        // A window in the background stays alive at a calmer pace.
        let active = cx.active_window().is_some();
        Duration::from_millis(if active || self.listener.is_some() { 33 } else { 66 })
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let frame = self.engine.frame();
        let mut v = self.views.borrow_mut();
        if v.busy {
            return;
        }
        let changed = frame.seq != self.seen;
        self.seen = frame.seq;
        v.round += 1;
        let round = v.round;
        // Unasked views keep their picture for one more round, so switching pages doesn't blink.
        v.map.retain(|_, x| x.asked || x.moved.elapsed() < Duration::from_secs(1));
        let mut jobs = vec![];
        for (key, x) in &mut v.map {
            if !x.asked {
                continue;
            }
            x.asked = false;
            let rect = x.rect.unwrap_or(Rect::ALL);
            let small = x.want.detail == Detail::Tiny;
            let turn = key.bytes().map(u64::from).sum::<u64>();
            // Thumbnails take turns.
            if small && x.shot.is_some() && !(round + turn).is_multiple_of(6) {
                continue;
            }
            let moving = matches!(x.want.light, Light::Look(_));
            let seq = if x.want.light == Light::Live { frame.seq } else { 0 };
            let now = (x.want.clone(), rect, seq);
            if !moving && x.done.as_ref() == Some(&now) {
                continue;
            }
            jobs.push((key.clone(), now));
        }
        if jobs.is_empty() {
            if changed || v.animated {
                v.animated = false;
                drop(v);
                cx.notify();
            }
            return;
        }
        v.busy = true;
        v.animated = false;
        drop(v);
        let (t, inputs) = (self.engine.time(), self.engine.inputs());
        let work = cx.background_executor().spawn(async move {
            jobs.into_iter()
                .map(|(key, now)| {
                    let colors = match &now.0.light {
                        Light::Live => frame.picture(),
                        Light::Look(l) => showcase(l, t, &inputs),
                        Light::Still(c) => c.clone(),
                    };
                    let shot = relight(now.0.cam, now.0.detail, now.1, &colors, now.0.room);
                    (key, now, shot)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |m, cx| {
                let mut v = m.views.borrow_mut();
                v.busy = false;
                for (key, now, shot) in done {
                    if let Some(x) = v.map.get_mut(&key) {
                        let old = x.shot.take();
                        (x.shot, x.done) = (shot, Some(now));
                        v.old.extend(old.map(|o| (key.starts_with(TRAY), o.image)));
                    }
                }
                drop(v);
                cx.notify();
            });
        })
        .detach();
    }

    fn wants(&self, fx: Fx) -> bool {
        self.cfg.on && self.cfg.layers.iter().any(|l| l.on && l.fx == fx)
    }

    /// Listens to sound and keys only while an effect that uses them is playing.
    fn react(&mut self) {
        if self.wants(Fx::Sound) {
            if self.listener.as_ref().is_some_and(Listener::failed) {
                self.listener = None;
            }
            if self.listener.is_none() && self.listen_again <= Instant::now() {
                self.listen_again = Instant::now() + Duration::from_secs(1);
                self.listener = Listener::start().inspect_err(|e| log::warn!("can't listen to the sound: {e:#}")).ok();
            }
            let bands = self.listener.as_mut().map(Listener::bands);
            self.engine.set_bands(bands);
        } else if self.listener.take().is_some() {
            self.engine.set_bands(None);
        }
        if self.wants(Fx::Press) {
            let down: BTreeSet<u8> = system::held_keys().into_iter().collect();
            let desk = self.engine.desk();
            let keys = desk.ready().find(|d| d.kind == aurex_core::Kind::Keyboard).map(|d| d.place);
            let place = keys.unwrap_or_else(|| aurex_core::desk::default_place(aurex_core::Kind::Keyboard, 0));
            for &k in down.difference(&self.keys_down) {
                if let Some([x, y]) = system::key_place(k) {
                    let [u, v] = place.at([x - 0.5, y - 0.5]);
                    self.engine.press(u, v);
                }
            }
            self.keys_down = down;
        }
    }

    // ---- automation ----

    fn check(&mut self, now: Now, locked: bool, cx: &mut Context<Self>) {
        let brands: Vec<String> = self
            .engine
            .desk()
            .ready()
            .filter(|d| !matches!(d.info.bus, aurex_core::Bus::Virtual | aurex_core::Bus::Bridge))
            .map(|d| d.info.brand.clone())
            .collect();
        let rivals = system::rivals(&now, &brands);
        if rivals != self.rivals {
            self.rivals = rivals;
            cx.notify();
        }
        if locked != self.locked {
            self.locked = locked;
            self.push();
        }
        self.apply_rules(&now, cx);
    }

    fn apply_rules(&mut self, now: &Now, cx: &mut Context<Self>) {
        let next = winner(&self.cfg.rules, now).map(|r| (r.id, r.profile.clone()));
        // Never throw away work in progress: the switch happens once it is saved or undone.
        if next == self.rule || self.cfg.dirty {
            return;
        }
        let target = match &next {
            Some((_, p)) => {
                if self.rule.is_none() {
                    self.home = Some(self.cfg.current.clone());
                }
                Some(p.clone())
            }
            None => self.home.take(),
        };
        self.rule = next;
        if let Some(p) = target.filter(|p| *p != self.cfg.current) {
            self.switch(&p);
            cx.notify();
        }
    }

    pub fn sleep(&mut self, asleep: bool) {
        self.asleep = asleep;
        self.push();
    }

    pub fn list_open_apps(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let apps = cx.background_executor().spawn(async { system::open_apps() }).await;
            let _ = this.update(cx, |m, cx| {
                m.open_apps = apps;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_rival(&mut self, r: &Rival, cx: &mut Context<Self>) {
        let name = r.name.to_string();
        if let Some(service) = r.service {
            system::stop_service(service);
            self.say(fill("Windows asks for permission to stop {0}. It comes back after a restart.", &[&name]), None, cx);
            return;
        }
        if !system::close(r.exe) {
            self.say(fill("{0} has no window to close. Quit it from its icon near the clock.", &[&name]), None, cx);
            return;
        }
        self.say(fill("Asked {0} to close.", &[&name]), None, cx);
    }

    // ---- saving ----

    fn later(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(600));
    }

    pub fn save_now(&mut self) {
        self.save_at = None;
        // A rule's profile is a visitor. After a restart the user's own choice should be back.
        let mut c = self.cfg.clone();
        if let (Some(home), false) = (&self.home, c.dirty)
            && let Some(p) = c.profiles.iter().find(|p| p.id == *home)
        {
            c.layers = p.layers.clone();
            c.current = home.clone();
        }
        if let Err(e) = c.save(&self.path) {
            log::error!("could not save {}: {e}", self.path.display());
        }
    }

    /// Hands the current state to the engine and saves it soon.
    fn push(&mut self) {
        let s = &self.cfg.settings;
        let dark = (self.locked && s.off_when_locked) || (self.asleep && s.off_when_asleep);
        let scene =
            Scene { layers: self.cfg.layers.clone(), on: self.cfg.on && !dark, master: self.cfg.master, solo: self.solo.clone() };
        self.engine.update(|s| *s = scene);
        self.later();
    }

    fn push_devices(&mut self) {
        self.engine.configure(self.cfg.devices.clone(), self.cfg.packs_off.clone());
        self.later();
    }

    // ---- lighting ----

    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Layer>)) {
        let before = self.cfg.layers.clone();
        f(&mut self.cfg.layers);
        if self.cfg.layers == before {
            return;
        }
        if self.last_edit.is_none_or(|t| t.elapsed() > SAME_EDIT) || self.past.is_empty() {
            self.past.push(before);
            let extra = self.past.len().saturating_sub(40);
            self.past.drain(..extra);
        }
        self.last_edit = Some(Instant::now());
        self.cfg.dirty = true;
        self.push();
        cx.notify();
    }

    /// Makes the next edit its own Undo step.
    pub fn new_step(&mut self) {
        self.last_edit = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(l) = self.past.pop() {
            self.cfg.layers = l;
            self.last_edit = None;
            self.cfg.dirty = self.profile().is_some_and(|p| p.layers != self.cfg.layers);
            self.push();
            cx.notify();
        }
    }

    pub fn profile(&self) -> Option<&Profile> {
        self.cfg.profiles.iter().find(|p| p.id == self.cfg.current)
    }

    fn switch(&mut self, id: &str) {
        let Some(p) = self.cfg.profiles.iter().find(|p| p.id == id) else { return };
        self.cfg.layers = p.layers.clone();
        self.cfg.current = id.into();
        self.cfg.dirty = false;
        self.past.clear();
        self.last_edit = None;
        self.push();
    }

    /// The user picked a profile. It stays until a different rule takes over.
    pub fn use_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let (old, layers, dirty) = (self.cfg.current.clone(), self.cfg.layers.clone(), self.cfg.dirty);
        self.cfg.on = true;
        self.switch(id);
        self.home = self.rule.as_ref().map(|_| id.to_string());
        if dirty {
            let undo: Undo = Rc::new(move |m, _| {
                m.switch(&old);
                m.cfg.layers = layers.clone();
                m.cfg.dirty = true;
                m.push();
            });
            self.say("Unsaved changes were left behind.".into(), Some(undo), cx);
        }
        cx.notify();
    }

    pub fn next_profile(&mut self, cx: &mut Context<Self>) {
        let p = &self.cfg.profiles;
        let i = p.iter().position(|p| p.id == self.cfg.current).map_or(0, |i| (i + 1) % p.len());
        let id = p[i].id.clone();
        self.use_profile(&id, cx);
    }

    pub fn save_profile(&mut self, cx: &mut Context<Self>) {
        let (id, layers) = (self.cfg.current.clone(), self.cfg.layers.clone());
        if let Some(p) = self.cfg.profiles.iter_mut().find(|p| p.id == id) {
            p.layers = layers;
            let name = p.name.clone();
            self.cfg.dirty = false;
            self.later();
            self.say(fill("{0} saved.", &[&name]), None, cx);
        }
    }

    pub fn add_profile(&mut self, name: String, layers: Vec<Layer>, cx: &mut Context<Self>) -> String {
        let used = |id: &str| self.cfg.profiles.iter().any(|p| p.id == id);
        let id = (1..).map(|i| format!("p{i}")).find(|id| !used(id)).expect("numbers don't run out");
        self.cfg.profiles.push(Profile { id: id.clone(), name, layers });
        self.later();
        cx.notify();
        id
    }

    pub fn rename_profile(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.cfg.profiles.iter_mut().find(|p| p.id == id) {
            p.name = name.into();
            self.later();
            cx.notify();
        }
    }

    pub fn delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(i) = self.cfg.profiles.iter().position(|p| p.id == id) else { return };
        if self.cfg.profiles.len() < 2 {
            return;
        }
        let before = self.cfg.clone();
        let gone = self.cfg.profiles.remove(i);
        // Rules for it would do nothing.
        self.cfg.rules.retain(|r| r.profile != id);
        if self.home.as_deref() == Some(id) {
            self.home = None;
        }
        if self.cfg.current == id {
            let first = self.cfg.profiles[0].id.clone();
            self.switch(&first);
        }
        self.later();
        let undo: Undo = Rc::new(move |m, _| {
            m.cfg.profiles = before.profiles.clone();
            m.cfg.rules = before.rules.clone();
            m.cfg.current = before.current.clone();
            m.cfg.layers = before.layers.clone();
            m.cfg.dirty = before.dirty;
            m.push();
        });
        self.say(fill("{0} deleted.", &[&gone.name]), Some(undo), cx);
    }

    pub fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Config)) {
        f(&mut self.cfg);
        self.push();
        cx.notify();
    }

    pub fn set_solo(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.solo = id;
        self.push();
        cx.notify();
    }

    // ---- devices ----

    pub fn desk(&self) -> Arc<Desk> {
        self.engine.desk()
    }

    pub fn frame(&self) -> Arc<Frame> {
        self.engine.frame()
    }

    pub fn set_device(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut DeviceSettings)) {
        f(self.cfg.devices.entry(id.into()).or_default());
        self.push_devices();
        cx.notify();
    }

    pub fn place(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Placement)) {
        let desk = self.desk();
        let Some(d) = desk.find(id).map(|i| &desk.devices[i]) else { return };
        let mut p = d.place;
        f(&mut p);
        if (p.w, p.h) != (d.place.w, d.place.h) {
            // The order starts out by size. A device must not sink or rise while it is resized.
            self.cfg.stack = self.order();
        }
        self.set_device(id, cx, |s| s.place = Some(p));
    }

    /// Every device from top to bottom, then the unplugged ones, which keep their turn.
    fn order(&self) -> Vec<String> {
        let desk = self.desk();
        let here = desk.stacked(&self.cfg.stack).into_iter().map(|i| desk.devices[i].info.id.clone());
        here.chain(self.cfg.stack.iter().filter(|x| desk.find(x).is_none()).cloned()).collect()
    }

    /// Puts a device at a position of the stack on the layout, 0 being the top.
    pub fn restack(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let mut order = self.order();
        let Some(from) = order.iter().position(|x| x == id) else { return };
        let to = to.min(self.desk().devices.len() - 1);
        if from == to {
            return;
        }
        let it = order.remove(from);
        order.insert(to, it);
        self.change(cx, |c| c.stack = order);
    }

    pub fn reset_layout(&mut self, cx: &mut Context<Self>) {
        let old: Vec<_> = self.cfg.devices.iter().map(|(k, d)| (k.clone(), d.place)).collect();
        let stack = std::mem::take(&mut self.cfg.stack);
        self.cfg.devices.values_mut().for_each(|d| d.place = None);
        self.push_devices();
        let undo: Undo = Rc::new(move |m, _| {
            for (k, p) in &old {
                m.cfg.devices.entry(k.clone()).or_default().place = *p;
            }
            m.cfg.stack = stack.clone();
            m.push_devices();
        });
        self.say("Layout reset.".into(), Some(undo), cx);
    }

    pub fn set_pack(&mut self, brand: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.cfg.packs_off.remove(brand);
        } else {
            self.cfg.packs_off.insert(brand.into());
        }
        self.push_devices();
        cx.notify();
    }

    pub fn paint(&mut self, lights: &[(String, u32)], c: Rgb, cx: &mut Context<Self>) -> Option<usize> {
        let mut at = None;
        self.edit(cx, |layers| {
            let i = layers.iter().position(|l| l.fx == Fx::Paint).unwrap_or_else(|| {
                layers.insert(0, Layer::default_for(Fx::Paint));
                0
            });
            for (id, n) in lights {
                layers[i].paint.entry(id.clone()).or_default().insert(*n, c);
            }
            at = Some(i);
        });
        at
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        self.scan_from = Some(self.engine.scans());
        self.engine.rescan();
        cx.notify();
    }

    /// Looks for hardware again with the current settings, for example after a pack was added.
    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.scan_from = Some(self.engine.scans());
        self.engine.set_backends(aurex_drivers::backends(&Self::options(&self.cfg)));
        self.later();
        cx.notify();
    }

    pub fn scanning(&self) -> bool {
        !self.engine.scanned() || self.scan_from.is_some_and(|s| self.engine.scans() <= s)
    }

    // ---- messages ----

    pub fn say(&mut self, text: String, undo: Option<Undo>, cx: &mut Context<Self>) {
        self.toast = Some(Toast { text, undo, until: Instant::now() + TOAST });
        cx.notify();
    }

    pub fn undo_toast(&mut self, cx: &mut Context<Self>) {
        if let Some(u) = self.toast.take().and_then(|t| t.undo) {
            u(self, cx);
        }
        cx.notify();
    }

    /// Plain facts for a bug report. Leaves out names of programs, files and people.
    pub fn report(&self) -> String {
        let mut s = format!("Aurex {}\n{}\n", env!("CARGO_PKG_VERSION"), system::version());
        for d in &self.desk().devices {
            s += &format!(
                "{} {} | {:?} | {} | {} lights | firmware {} | {:?}\n",
                d.info.brand, d.info.name, d.kind, d.info.bus.label(), d.shape.len(), d.info.firmware, d.status
            );
        }
        for r in &self.rivals {
            s += &format!("also running: {}\n", r.name);
        }
        s + &format!("settings: {:?}\n", self.cfg.settings)
    }
}

/// The name shown for a device: its kind, or its own name when the kind alone is not clear.
pub fn short_name(desk: &Desk, d: &DeskDevice) -> String {
    if desk.devices.iter().filter(|o| o.kind == d.kind).count() > 1 || d.kind == aurex_core::Kind::Other {
        d.info.name.clone()
    } else {
        d.kind.label().into()
    }
}

/// Frees pictures that are no longer shown. Call while a window is being drawn.
pub fn drop_old(model: &Entity<Model>, tray: bool, window: &mut Window, cx: &App) {
    for i in model.read(cx).views.borrow_mut().replaced(tray) {
        let _ = window.drop_image(i);
    }
}
