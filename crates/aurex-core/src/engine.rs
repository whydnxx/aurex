//! The frame loop. It runs without the window, so lights keep moving from the tray.
//!
//! Threads: one computes frames, one looks for hardware, and each open controller has its own
//! writer. A writer only ever sees the newest frame, so a slow device drops frames instead of
//! falling behind, and never delays the others.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    color::{BLACK, Color, Rgb},
    config::DeviceSettings,
    desk::{Desk, SCENE, Status},
    device::{Backend, Bus, Controller, DeviceInfo, Found, LedLayout},
    effect::{BANDS, Fx, Inputs, KeyPress, Layer, Meter, eval},
};

const SCAN_EVERY: Duration = Duration::from_secs(5);
/// Unchanged colors are sent again this often, for devices that forget or miss a frame.
const REFRESH: Duration = Duration::from_secs(2);
const FLASH: f64 = 1.6;

/// What should be playing.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub layers: Vec<Layer>,
    pub on: bool,
    /// 0..=100
    pub master: u8,
    pub solo: Option<String>,
}

/// Colors of every light on every device, in the order of `desk.devices`.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub t: f64,
    /// Goes up only when a color changed.
    pub seq: u64,
    pub desk: Arc<Desk>,
    pub colors: Vec<Vec<Color>>,
}

impl Frame {
    /// Colors for the rendered desk. Lights with no real counterpart stay dark.
    pub fn picture(&self) -> Vec<Color> {
        self.desk.scene.iter().map(|m| m.map_or(BLACK, |(d, i)| self.colors[d][i])).collect()
    }
}

/// Runs layers over one device.
fn light(layers: &[Layer], id: &str, n: usize, at: impl Fn(usize) -> [f32; 2], t: f64, inputs: &Inputs) -> Vec<Color> {
    let playing: Vec<&Layer> = layers.iter().rev().filter(|l| l.on && l.plays_on(id)).collect();
    let meter = playing.iter().any(|l| l.fx == Fx::Sound).then(|| Meter::new((0..n).map(&at)));
    (0..n)
        .map(|i| {
            let [u, v] = at(i);
            playing.iter().fold(BLACK, |c, l| {
                let (x, a) = if l.fx == Fx::Paint {
                    match l.paint.get(id).and_then(|m| m.get(&(i as u32))) {
                        Some(p) => (p.color(), 1.0),
                        None => return c,
                    }
                } else if let (Fx::Sound, Some(m)) = (l.fx, &meter) {
                    m.eval(l, [u, v], inputs)
                } else {
                    eval(l, u, v, t, inputs)
                };
                if a > 0.0 { l.blend.over(c, x, a * l.opacity / 100.0) } else { c }
            })
        })
        .collect()
}

pub fn render(desk: &Desk, scene: &Scene, t: f64, inputs: &Inputs) -> Vec<Vec<Color>> {
    desk.devices
        .iter()
        .map(|d| {
            let id = d.info.id.as_str();
            let n = d.shape.len();
            let silent = !scene.on || !d.ready() || d.off || scene.solo.as_deref().is_some_and(|s| s != id);
            if silent {
                return vec![BLACK; n];
            }
            let gain = scene.master as f32 / 100.0 * d.trim[3] as f32 / 100.0;
            let k: [f32; 3] = std::array::from_fn(|i| d.trim[i] as f32 / 100.0 * gain);
            let mut out = light(&scene.layers, id, n, |i| d.light(i), t, inputs);
            for c in &mut out {
                *c = std::array::from_fn(|i| c[i] * k[i]);
            }
            out
        })
        .collect()
}

/// A look on the full rendered desk, whatever hardware is connected. Used for thumbnails.
/// Layers limited to certain devices count for all, or the thumbnail would be mostly dark.
pub fn showcase(layers: &[Layer], t: f64, inputs: &Inputs) -> Vec<Color> {
    let open: Vec<Layer> = layers.iter().map(|l| Layer { devices: None, ..l.clone() }).collect();
    let mut out = vec![BLACK; SCENE.leds.len()];
    for slot in &SCENE.slots {
        for (&i, c) in slot.iter().zip(light(&open, "", slot.len(), |k| SCENE.leds[slot[k]].1, t, inputs)) {
            out[i] = c;
        }
    }
    out
}

type Mail = Vec<Vec<Rgb>>;

/// The newest frame for one controller.
#[derive(Default)]
struct Mailbox {
    next: Mutex<Option<Mail>>,
    wake: Condvar,
    closed: AtomicBool,
}

struct Link {
    key: String,
    ids: Vec<String>,
    mail: Arc<Mailbox>,
}

struct Known {
    info: DeviceInfo,
    status: Status,
}

struct State {
    scene: Scene,
    inputs: Inputs,
    fps: u32,
    settings: BTreeMap<String, DeviceSettings>,
    packs_off: BTreeSet<String>,
    known: Vec<Known>,
    links: Vec<Link>,
    desk: Arc<Desk>,
    flash: Option<(String, f64)>,
    scanned: bool,
    scans: u64,
}

impl State {
    fn rebuild(&mut self) {
        let hw: Vec<_> = self.known.iter().map(|k| (k.info.clone(), k.status)).collect();
        self.desk = Arc::new(Desk::build(&hw, &self.settings, &self.packs_off));
    }

    fn note(&mut self, info: DeviceInfo, status: Status) {
        match self.known.iter_mut().find(|k| k.info.id == info.id) {
            Some(k) => *k = Known { info, status },
            None => self.known.push(Known { info, status }),
        }
    }

    fn drop_link(&mut self, key: &str) {
        let Some(i) = self.links.iter().position(|l| l.key == key) else { return };
        let link = self.links.remove(i);
        for k in self.known.iter_mut().filter(|k| link.ids.contains(&k.info.id)) {
            k.status = Status::Lost;
        }
        self.rebuild();
    }
}

struct Shared {
    state: Mutex<State>,
    frame: Mutex<Arc<Frame>>,
    start: Instant,
    stop: AtomicBool,
}

/// A panic in one thread must not take the lights down with it, so poisoning is ignored.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Order {
    Scan,
    Backends(Vec<Box<dyn Backend>>),
    Lost(String),
    Stop,
}

pub struct Engine {
    shared: Arc<Shared>,
    orders: mpsc::Sender<Order>,
    threads: Vec<thread::JoinHandle<()>>,
}

impl Engine {
    pub fn start(
        backends: Vec<Box<dyn Backend>>,
        scene: Scene,
        fps: u32,
        settings: BTreeMap<String, DeviceSettings>,
        packs_off: BTreeSet<String>,
    ) -> Engine {
        let mut state = State {
            scene, inputs: Inputs::default(), fps, settings, packs_off,
            known: vec![], links: vec![], desk: Arc::default(), flash: None, scanned: false, scans: 0,
        };
        state.rebuild();
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            frame: Mutex::default(),
            start: Instant::now(),
            stop: AtomicBool::new(false),
        });
        let (orders, inbox) = mpsc::channel();
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            thread::Builder::new().name(name.into()).spawn(f).expect("the system can start a thread")
        };
        let (a, b, tx) = (shared.clone(), shared.clone(), orders.clone());
        let threads = vec![
            spawn("aurex-frames", Box::new(move || frames(&a))),
            spawn("aurex-scan", Box::new(move || scan(&b, backends, inbox, tx))),
        ];
        Engine { shared, orders, threads }
    }

    pub fn frame(&self) -> Arc<Frame> {
        lock(&self.shared.frame).clone()
    }

    /// The desk as of now, without waiting for the next frame.
    pub fn desk(&self) -> Arc<Desk> {
        lock(&self.shared.state).desk.clone()
    }

    pub fn time(&self) -> f64 {
        self.shared.start.elapsed().as_secs_f64()
    }

    /// False until the first look for hardware has finished.
    pub fn scanned(&self) -> bool {
        lock(&self.shared.state).scanned
    }

    pub fn scans(&self) -> u64 {
        lock(&self.shared.state).scans
    }

    pub fn update(&self, f: impl FnOnce(&mut Scene)) {
        f(&mut lock(&self.shared.state).scene)
    }

    pub fn set_fps(&self, fps: u32) {
        lock(&self.shared.state).fps = fps;
    }

    pub fn configure(&self, settings: BTreeMap<String, DeviceSettings>, packs_off: BTreeSet<String>) {
        let mut s = lock(&self.shared.state);
        s.settings = settings;
        s.packs_off = packs_off;
        s.rebuild();
    }

    pub fn press(&self, u: f32, v: f32) {
        let t = self.time();
        let p = &mut lock(&self.shared.state).inputs.presses;
        p.push(KeyPress { u, v, t });
        let extra = p.len().saturating_sub(12);
        p.drain(..extra);
    }

    pub fn set_bands(&self, bands: Option<[f32; BANDS]>) {
        lock(&self.shared.state).inputs.bands = bands;
    }

    pub fn inputs(&self) -> Inputs {
        lock(&self.shared.state).inputs.clone()
    }

    /// Blinks one device white so it can be told apart.
    pub fn flash(&self, id: &str) {
        let t = self.time();
        lock(&self.shared.state).flash = Some((id.into(), t));
    }

    pub fn rescan(&self) {
        let _ = self.orders.send(Order::Scan);
    }

    /// Closes everything and starts over with other backends.
    pub fn set_backends(&self, backends: Vec<Box<dyn Backend>>) {
        let _ = self.orders.send(Order::Backends(backends));
    }

    /// Drops a device that is gone from the list.
    pub fn forget(&self, id: &str) {
        let mut s = lock(&self.shared.state);
        s.known.retain(|k| k.info.id != id || k.status == Status::Ready);
        s.rebuild();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let _ = self.orders.send(Order::Stop);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn frames(shared: &Shared) {
    let mut next = Instant::now();
    let mut seq = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let t = shared.start.elapsed().as_secs_f64();
        let (desk, scene, inputs, fps, flash) = {
            let mut s = lock(&shared.state);
            s.inputs.presses.retain(|p| t - p.t < 4.0);
            if s.flash.as_ref().is_some_and(|f| t - f.1 > FLASH) {
                s.flash = None;
            }
            (s.desk.clone(), s.scene.clone(), s.inputs.clone(), s.fps, s.flash.clone())
        };
        let mut colors = render(&desk, &scene, t, &inputs);
        if let Some((id, at)) = flash
            && let Some(i) = desk.find(&id)
        {
            let lit = ((t - at) * 5.0) as i64 % 2 == 0;
            colors[i].fill(if lit { [255.0; 3] } else { BLACK });
        }

        for link in &lock(&shared.state).links {
            let mail: Mail = link
                .ids
                .iter()
                .map(|id| match desk.find(id) {
                    // A brand that is turned off belongs to someone else now: send nothing.
                    Some(i) if desk.devices[i].status == Status::Ready => colors[i].iter().map(|&c| Rgb::from_color(c)).collect(),
                    _ => vec![],
                })
                .collect();
            *lock(&link.mail.next) = Some(mail);
            link.mail.wake.notify_one();
        }

        let old = lock(&shared.frame).clone();
        if old.colors != colors || !Arc::ptr_eq(&old.desk, &desk) {
            seq += 1;
        }
        *lock(&shared.frame) = Arc::new(Frame { t, seq, desk, colors });

        next += Duration::from_secs_f64(1.0 / fps.clamp(1, 120) as f64);
        let now = Instant::now();
        // After sleep or a stall, carry on from now instead of rushing to catch up.
        if next > now { thread::sleep(next - now) } else { next = now }
    }
}

fn writer(mut dev: Box<dyn Controller>, mail: &Mailbox, orders: &mpsc::Sender<Order>) {
    let mut last: Vec<(Vec<Rgb>, Instant)> = dev.devices().iter().map(|_| (vec![], Instant::now())).collect();
    loop {
        let colors = {
            let mut next = lock(&mail.next);
            loop {
                if mail.closed.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(m) = next.take() {
                    break m;
                }
                next = mail.wake.wait_timeout(next, Duration::from_millis(500)).unwrap_or_else(PoisonError::into_inner).0;
            }
        };
        for (i, c) in colors.into_iter().enumerate() {
            let (old, at) = &mut last[i];
            if c.is_empty() || (*old == c && at.elapsed() < REFRESH) {
                continue;
            }
            // Shortening a chain must not leave the lights past its new end glowing.
            let send = if old.len() > c.len() {
                let mut x = c.clone();
                x.resize(old.len(), Rgb(0, 0, 0));
                x
            } else {
                c.clone()
            };
            if let Err(e) = dev.write(i, &send) {
                log::warn!("{} stopped answering: {e:#}", dev.key());
                let _ = orders.send(Order::Lost(dev.key().to_string()));
                return;
            }
            (*old, *at) = (c, Instant::now());
        }
    }
}

fn close_all(shared: &Shared, writers: &mut Vec<thread::JoinHandle<()>>) {
    for l in lock(&shared.state).links.drain(..) {
        l.mail.closed.store(true, Ordering::Relaxed);
        l.mail.wake.notify_all();
    }
    for w in writers.drain(..) {
        let _ = w.join();
    }
}

fn scan(shared: &Shared, mut backends: Vec<Box<dyn Backend>>, inbox: mpsc::Receiver<Order>, orders: mpsc::Sender<Order>) {
    let mut writers: Vec<thread::JoinHandle<()>> = vec![];
    loop {
        writers.retain(|w| !w.is_finished());
        let mut unsupported: Vec<DeviceInfo> = vec![];
        for b in &mut backends {
            let open: HashSet<String> = lock(&shared.state).links.iter().map(|l| l.key.clone()).collect();
            for found in b.scan(&open) {
                match found {
                    Found::Unsupported(info) => unsupported.push(info),
                    Found::Controller(dev) => {
                        let mail = Arc::new(Mailbox::default());
                        {
                            let mut s = lock(&shared.state);
                            s.links.push(Link {
                                key: dev.key().into(),
                                ids: dev.devices().iter().map(|d| d.id.clone()).collect(),
                                mail: mail.clone(),
                            });
                            for d in dev.devices() {
                                log::info!("connected {} ({} lights)", d.name, count(&d.leds));
                                s.note(d.clone(), Status::Ready);
                            }
                            s.rebuild();
                        }
                        let tx = orders.clone();
                        let w = thread::Builder::new().name("aurex-write".into()).spawn(move || writer(dev, &mail, &tx));
                        writers.push(w.expect("the system can start a thread"));
                    }
                }
            }
        }
        {
            let mut s = lock(&shared.state);
            // Hardware that another program already drives for us is not missing support.
            let bridged = |i: &DeviceInfo| {
                s.known.iter().any(|k| {
                    k.info.bus == Bus::Bridge && k.status == Status::Ready && k.info.kind == i.kind && k.info.brand.eq_ignore_ascii_case(&i.brand)
                })
            };
            unsupported.retain(|i| !bridged(i));
            let before: Vec<_> = s.known.iter().filter(|k| k.status == Status::Unsupported).map(|k| k.info.id.clone()).collect();
            let now: Vec<_> = unsupported.iter().map(|i| i.id.clone()).collect();
            if before != now {
                s.known.retain(|k| k.status != Status::Unsupported);
                for i in unsupported {
                    // A driver may have taken it over since.
                    if !s.known.iter().any(|k| k.info.id == i.id) {
                        s.known.push(Known { info: i, status: Status::Unsupported });
                    }
                }
                s.rebuild();
            }
            s.scanned = true;
            s.scans += 1;
        }

        match inbox.recv_timeout(SCAN_EVERY) {
            Ok(Order::Scan) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Order::Lost(key)) => {
                lock(&shared.state).drop_link(&key);
                // Give a device that is just resetting a moment before trying again.
                thread::sleep(Duration::from_millis(300));
            }
            Ok(Order::Backends(b)) => {
                close_all(shared, &mut writers);
                backends = b;
                let mut s = lock(&shared.state);
                s.known.clear();
                s.rebuild();
            }
            Ok(Order::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                close_all(shared, &mut writers);
                return;
            }
        }
    }
}

fn count(l: &LedLayout) -> usize {
    match l {
        LedLayout::Points(p) => p.len(),
        LedLayout::Line(n) => *n,
        LedLayout::Chain { default, .. } => *default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{desk::tests::device, device::Kind, effect::Blend};

    type Log = Arc<Mutex<Vec<(usize, Vec<Rgb>)>>>;

    struct Fake {
        devices: Vec<DeviceInfo>,
        log: Log,
        broken: Arc<AtomicBool>,
    }

    impl Controller for Fake {
        fn key(&self) -> &str {
            "fake"
        }
        fn devices(&self) -> &[DeviceInfo] {
            &self.devices
        }
        fn write(&mut self, d: usize, c: &[Rgb]) -> anyhow::Result<()> {
            anyhow::ensure!(!self.broken.load(Ordering::Relaxed), "unplugged");
            lock(&self.log).push((d, c.to_vec()));
            Ok(())
        }
    }

    struct FakeBackend(Log, Arc<AtomicBool>);

    impl Backend for FakeBackend {
        fn id(&self) -> &'static str {
            "fake"
        }
        fn scan(&mut self, open: &HashSet<String>) -> Vec<Found> {
            if open.contains("fake") || self.1.load(Ordering::Relaxed) {
                return vec![];
            }
            let devices = vec![
                device("a", Kind::Strip, LedLayout::Chain { default: 4, max: 10 }),
                device("b", Kind::Board, LedLayout::Line(2)),
            ];
            vec![Found::Controller(Box::new(Fake { devices, log: self.0.clone(), broken: self.1.clone() }))]
        }
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn start() -> (Engine, Log, Arc<AtomicBool>) {
        let (log, broken) = (Log::default(), Arc::new(AtomicBool::new(false)));
        let scene = Scene { layers: vec![Layer::new(Fx::Fill, &[0xFF8000])], on: true, master: 100, solo: None };
        let e = Engine::start(vec![Box::new(FakeBackend(log.clone(), broken.clone()))], scene, 60, BTreeMap::new(), BTreeSet::new());
        (e, log, broken)
    }

    fn last(log: &Log, d: usize) -> Option<Vec<Rgb>> {
        lock(log).iter().rev().find(|x| x.0 == d).map(|x| x.1.clone())
    }

    #[test]
    fn colors_reach_the_hardware() {
        let (e, log, _) = start();
        until("both devices", || last(&log, 0) == Some(vec![Rgb(255, 128, 0); 4]) && last(&log, 1) == Some(vec![Rgb(255, 128, 0); 2]));
        e.update(|s| s.master = 50);
        until("half brightness", || last(&log, 1) == Some(vec![Rgb(128, 64, 0); 2]));
        e.update(|s| s.on = false);
        until("dark", || last(&log, 0) == Some(vec![Rgb(0, 0, 0); 4]));
    }

    #[test]
    fn unchanged_frames_are_not_sent_again() {
        let (_e, log, _) = start();
        until("first frame", || last(&log, 1).is_some());
        thread::sleep(Duration::from_millis(300));
        assert!(lock(&log).len() <= 3, "{} writes for a still picture", lock(&log).len());
    }

    #[test]
    fn shortened_chain_turns_off_its_tail() {
        let (e, log, _) = start();
        until("first frame", || last(&log, 0).is_some());
        let set = BTreeMap::from([("a".to_string(), DeviceSettings { leds: Some(2), ..Default::default() })]);
        e.configure(set, BTreeSet::new());
        let on = Rgb(255, 128, 0);
        until("dark tail", || last(&log, 0) == Some(vec![on, on, Rgb(0, 0, 0), Rgb(0, 0, 0)]));
    }

    #[test]
    fn unplugged_device_is_marked_and_comes_back() {
        let (e, log, broken) = start();
        until("connected", || last(&log, 0).is_some());
        broken.store(true, Ordering::Relaxed);
        e.update(|s| s.master = 10);
        until("lost", || e.desk().devices.iter().all(|d| d.status == Status::Lost));
        broken.store(false, Ordering::Relaxed);
        e.rescan();
        until("back", || e.desk().devices.iter().all(|d| d.ready()));
        assert_eq!(e.desk().devices.len(), 2, "no duplicates after reconnecting");
    }

    #[test]
    fn a_brand_that_is_off_gets_nothing() {
        let (e, log, _) = start();
        until("connected", || last(&log, 0).is_some());
        e.configure(BTreeMap::new(), BTreeSet::from(["Test".to_string()]));
        until("pack off", || e.frame().desk.devices.iter().all(|d| d.status == Status::PackOff));
        thread::sleep(Duration::from_millis(100));
        lock(&log).clear();
        e.update(|s| s.master = 20);
        thread::sleep(Duration::from_millis(200));
        assert!(lock(&log).is_empty());
    }

    #[test]
    fn painted_lights_sit_on_top_of_what_is_below() {
        let hw = [(device("a", Kind::Strip, LedLayout::Line(3)), Status::Ready)];
        let desk = Desk::build(&hw, &BTreeMap::new(), &BTreeSet::new());
        let mut paint = Layer { blend: Blend::Normal, ..Layer::default_for(Fx::Paint) };
        paint.paint.entry("a".into()).or_default().insert(1, Rgb(0, 0, 255));
        let scene = Scene { layers: vec![paint, Layer::new(Fx::Fill, &[0xFF0000])], on: true, master: 100, solo: None };
        let c = render(&desk, &scene, 0.0, &Inputs::default());
        assert_eq!(c[0], [[255.0, 0.0, 0.0], [0.0, 0.0, 255.0], [255.0, 0.0, 0.0]]);
    }
}
