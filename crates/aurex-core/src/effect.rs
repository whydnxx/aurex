//! Effects are pure functions of position and time, so the same code lights real hardware
//! and every preview in the app.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::color::{BLACK, Color, Rgb, Stop, fract, grad, hsv, mix};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fx {
    Fill,
    Gradient,
    Breathe,
    Twinkle,
    Ember,
    Wave,
    Spectrum,
    Ripple,
    Plasma,
    Comet,
    Scanner,
    Rain,
    Blocks,
    Lightning,
    Press,
    Sound,
    Paint,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Calm,
    Moving,
    Reactive,
    Paint,
}

pub struct FxInfo {
    pub fx: Fx,
    /// Also the icon file name.
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub text: &'static str,
    pub speed: bool,
    pub size: bool,
    pub dir: bool,
    pub colors: &'static [u32],
}

const fn info(
    fx: Fx,
    id: &'static str,
    name: &'static str,
    group: Group,
    text: &'static str,
    (speed, size, dir): (bool, bool, bool),
    colors: &'static [u32],
) -> FxInfo {
    FxInfo { fx, id, name, group, text, speed, size, dir, colors }
}

const Y: bool = true;
const N: bool = false;

/// In the order of the `Fx` enum.
pub static EFFECTS: [FxInfo; 17] = [
    info(Fx::Fill, "fill", "Fill", Group::Calm, "One color on every light.", (N, N, N), &[0xFFB000]),
    info(Fx::Gradient, "gradient", "Gradient", Group::Calm, "A fixed blend across the desk.", (N, N, Y), &[0xFF5A00, 0x7A1CFF]),
    info(Fx::Breathe, "breathe", "Breathe", Group::Calm, "Fades in and out, one color at a time.", (Y, N, N), &[0xFFB000, 0xFF3D0A]),
    info(Fx::Twinkle, "twinkle", "Twinkle", Group::Calm, "Single lights glint at random.", (Y, N, N), &[0xFFFFFF, 0xFFC66B]),
    info(Fx::Ember, "ember", "Ember", Group::Calm, "Slow heat that rises and dies back.", (Y, Y, N), &[0x5A0800, 0xFF3A00, 0xFFC23D]),
    info(Fx::Wave, "wave", "Wave", Group::Moving, "Your colors travel from device to device.", (Y, Y, Y), &[0xFFB000, 0xFF3D0A, 0x7A1CFF]),
    info(Fx::Spectrum, "spectrum", "Spectrum", Group::Moving, "Every hue, in order.", (Y, Y, Y), &[0xFFFFFF]),
    info(Fx::Ripple, "ripple", "Ripple", Group::Moving, "Rings spread from the keyboard.", (Y, Y, N), &[0x00D5FF, 0x0A35FF, 0xA020FF]),
    info(Fx::Plasma, "plasma", "Plasma", Group::Moving, "Liquid color with no direction.", (Y, Y, N), &[0x00E0B8, 0x0070FF, 0x5B2BFF]),
    info(Fx::Comet, "comet", "Comet", Group::Moving, "A bright head with a fading tail.", (Y, Y, Y), &[0xFFFFFF, 0xFF7A1E]),
    info(Fx::Scanner, "scanner", "Scanner", Group::Moving, "Sweeps out and back.", (Y, Y, Y), &[0xFFFFFF, 0xFF1F2E]),
    info(Fx::Rain, "rain", "Rain", Group::Moving, "Drops fall at different speeds.", (Y, N, Y), &[0xC8F3FF, 0x1467FF]),
    info(Fx::Blocks, "blocks", "Blocks", Group::Moving, "A patchwork that keeps changing.", (Y, Y, N), &[0xFFB000, 0xFF2E63, 0x2456FF]),
    info(Fx::Lightning, "lightning", "Lightning", Group::Moving, "Rare, sudden strikes.", (Y, N, N), &[0xFFFFFF, 0x8FB8FF]),
    info(Fx::Press, "press", "Key press", Group::Reactive, "Rings burst from each key you press.", (Y, Y, N), &[0xFFFFFF, 0xFFB000, 0xFF3D0A]),
    info(Fx::Sound, "sound", "Sound bars", Group::Reactive, "Follows whatever is playing on this PC.", (N, N, N), &[0x00E08A, 0xFFD000, 0xFF2A2A]),
    info(Fx::Paint, "paint", "Painted lights", Group::Paint, "Colors you set light by light.", (N, N, N), &[0xFFB000]),
];

impl Fx {
    pub fn info(self) -> &'static FxInfo {
        &EFFECTS[self as usize]
    }

    /// Effects that are mostly dark look right only when they add light to what is below.
    pub fn default_blend(self) -> Blend {
        match self {
            Fx::Press | Fx::Lightning | Fx::Twinkle | Fx::Comet | Fx::Scanner => Blend::Add,
            _ => Blend::Normal,
        }
    }

    pub fn has_stops(self) -> bool {
        !matches!(self, Fx::Spectrum | Fx::Paint)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Multiply,
}

impl Blend {
    pub fn over(self, base: Color, c: Color, a: f32) -> Color {
        std::array::from_fn(|i| match self {
            Blend::Normal => base[i] * (1.0 - a) + c[i] * a,
            Blend::Add => (base[i] + c[i] * a).min(255.0),
            Blend::Multiply => base[i] * (1.0 - a + a * c[i] / 255.0),
        })
    }
}

/// Painted colors: device id, then light number.
pub type PaintMap = BTreeMap<String, BTreeMap<u32, Rgb>>;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub fx: Fx,
    pub stops: Vec<Stop>,
    pub speed: f32,
    pub size: f32,
    /// 0 right, 1 down, 2 left, 3 up.
    pub dir: u8,
    pub opacity: f32,
    pub blend: Blend,
    pub on: bool,
    /// `None` plays on every device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub paint: PaintMap,
}

impl Layer {
    pub fn new(fx: Fx, colors: &[u32]) -> Self {
        let last = colors.len().saturating_sub(1).max(1) as f32;
        Self {
            fx,
            stops: colors.iter().enumerate().map(|(i, &c)| Stop { c: Rgb::hex(c), p: i as f32 / last }).collect(),
            speed: 40.0,
            size: 50.0,
            dir: 0,
            opacity: 100.0,
            blend: Blend::Normal,
            on: true,
            devices: None,
            paint: BTreeMap::new(),
        }
    }

    pub fn default_for(fx: Fx) -> Self {
        Self::new(fx, fx.info().colors)
    }

    pub fn plays_on(&self, device: &str) -> bool {
        self.devices.as_ref().is_none_or(|d| d.iter().any(|x| x == device))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct KeyPress {
    pub u: f32,
    pub v: f32,
    pub t: f64,
}

pub const BANDS: usize = 24;

/// Live signals the reactive effects read.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub presses: Vec<KeyPress>,
    /// Loudness per frequency band in 0..=1, or `None` when nothing is listening.
    pub bands: Option<[f32; BANDS]>,
}

fn hash(x: f32, y: f32) -> f32 {
    // f64: the constant is large enough that f32 rounding shows up as visible stripes.
    let v = (x as f64 * 127.1 + y as f64 * 311.7).sin() * 43758.5453;
    (v - v.floor()) as f32
}

fn noise(x: f32, y: f64) -> f32 {
    let (a, b) = (x.floor(), y.floor());
    let s = |q: f32| q * q * (3.0 - 2.0 * q);
    let (u, v) = (s(x - a), s((y - b) as f32));
    let b = (b % 65536.0) as f32;
    (hash(a, b) * (1.0 - u) + hash(a + 1.0, b) * u) * (1.0 - v)
        + (hash(a, b + 1.0) * (1.0 - u) + hash(a + 1.0, b + 1.0) * u) * v
}

/// Position on the desk (0..=1 each way) and time in seconds in, color and opacity out.
///
/// Time is f64 and is reduced to a phase before it meets f32: Aurex can stay in the tray for
/// weeks, and f32 seconds turn into visible stutter after a few hours.
pub fn eval(l: &Layer, u: f32, v: f32, t: f64, inputs: &Inputs) -> (Color, f32) {
    let s = &l.stops[..];
    if s.is_empty() {
        return (BLACK, 0.0);
    }
    let z = (l.size / 50.0).max(0.1);
    let tt = t * (0.12 + l.speed as f64 / 50.0);
    let turn = |k: f64| (tt * k).rem_euclid(1.0) as f32;
    let count = |k: f64| ((tt * k).floor() % 65536.0) as f32;
    let angle = |k: f64| (tt * k).rem_euclid(std::f64::consts::TAU) as f32;
    let p = match l.dir {
        0 => u,
        1 => v,
        2 => 1.0 - u,
        _ => 1.0 - v,
    };
    let across = if l.dir % 2 == 1 { u } else { v };
    match l.fx {
        Fx::Fill => (s[0].c.color(), 1.0),
        Fx::Gradient => (grad(s, p, false), 1.0),
        Fx::Breathe => {
            let a = (1.0 - (turn(0.4) * std::f32::consts::TAU).cos()) / 2.0;
            (s[(tt * 0.4) as usize % s.len()].c.color(), 0.04 + 0.96 * a.powf(1.5))
        }
        Fx::Twinkle => {
            let h = hash(u * 91.7, v * 57.3);
            let k = turn(0.22) + h;
            let r = hash(h * 77.0, count(0.22) + k.floor());
            let a = if r > 0.45 { (fract(k) * std::f32::consts::PI).sin().max(0.0).powi(6) } else { 0.0 };
            (grad(s, r, false), a)
        }
        Fx::Ember => {
            let low = noise(u * 7.0 / z, (v * 5.0 / z) as f64 + tt * 0.9) * 0.62;
            let high = noise(u * 16.0 / z + 9.0, (v * 10.0 / z) as f64 + tt * 2.0) * 0.38;
            let n = ((low + high) * 1.7 - 0.42).clamp(0.0, 1.0);
            (grad(s, n, false), 0.06 + 0.94 * n)
        }
        Fx::Wave => (grad(s, p * 0.85 / z - turn(0.22), true), 1.0),
        Fx::Spectrum => (hsv(fract(p * 0.85 / z - turn(0.2)), 1.0, 1.0), 1.0),
        Fx::Ripple => (grad(s, (u - 0.22).hypot((v - 0.8) * 0.56) * 1.5 / z - turn(0.28), true), 1.0),
        Fx::Plasma => {
            let k = (u * 7.0 / z + angle(1.0)).sin()
                + (v * 6.0 / z - angle(0.8)).sin()
                + ((u + v) * 5.0 / z + angle(0.6)).sin()
                + ((u - 0.5).hypot(v - 0.4) * 11.0 / z - angle(1.1)).sin();
            (grad(s, k / 8.0 + 0.5, true), 1.0)
        }
        Fx::Comet => {
            let g = turn(0.24) * 1.9 - 0.1 - p;
            let a = if g > 0.0 { (-g * 5.5 / z).exp() } else { (g * 70.0).exp() };
            (grad(s, 1.0 - a, false), a)
        }
        Fx::Scanner => {
            let k = 1.0 - (turn(0.16) * 2.0 - 1.0).abs();
            let a = (-((p - k) * 7.0 / z).powi(2)).exp();
            (grad(s, 1.0 - a, false), a)
        }
        Fx::Rain => {
            let h = hash((across * 21.0).floor(), 3.0);
            let a = fract(turn(0.25 + 0.4 * h as f64) - p * 0.9 + h * 7.0).powi(6);
            (grad(s, 1.0 - a, false), a)
        }
        Fx::Blocks => {
            let (a, b) = ((u * 9.0 / z).floor(), (v * 6.0 / z).floor());
            let k = turn(0.35) + hash(a, b + 7.0) * 2.0;
            let i = count(0.35) + k.floor();
            let f = ((fract(k) - 0.7) / 0.3).clamp(0.0, 1.0);
            let pick = |i: f32| grad(s, hash(a + i * 3.0, b), false);
            (mix(pick(i), pick(i + 1.0), f), 1.0)
        }
        Fx::Lightning => {
            let (i, f) = (count(0.55), turn(0.55));
            if hash(i, 9.0) <= 0.35 {
                return (BLACK, 0.0);
            }
            let again = if f > 0.12 { 0.7 * (-(f - 0.12) * 14.0).exp() } else { 0.0 };
            let near = (-((u - hash(i, 4.0)) * 2.4).powi(2)).exp();
            (grad(s, (f * 3.0).clamp(0.0, 1.0), false), (((-f * 9.0).exp() + again) * near * 1.3).clamp(0.0, 1.0))
        }
        Fx::Press => {
            let (mut a, mut x) = (0.0, 0.0);
            for h in &inputs.presses {
                let e = (t - h.t) as f32 * (0.5 + l.speed / 60.0);
                if !(0.0..=1.4).contains(&e) {
                    continue;
                }
                let r = (u - h.u).hypot((v - h.v) * 0.56);
                let w = (-((r - e * 0.45) * 26.0 / z).powi(2)).exp() * (1.0 - e / 1.4);
                if w > a {
                    (a, x) = (w, e / 1.4);
                }
            }
            (grad(s, x, false), a)
        }
        Fx::Sound => {
            let Some(bands) = &inputs.bands else { return (BLACK, 0.0) };
            let level = bands[((u * BANDS as f32) as usize).min(BANDS - 1)];
            let h = 1.0 - v;
            // Every light in the lower part answers to quiet sound, so a one-LED device still moves.
            let a = ((level * 1.1 - h) * 9.0).clamp(0.0, 1.0).max(level * level * 0.5);
            (grad(s, h, false), a)
        }
        // Painted lights belong to a device, not to a place: the engine looks them up itself.
        Fx::Paint => (BLACK, 0.0),
    }
}

/// The sound effect on one device. Every device shows the whole spectrum over its own lights:
/// bars across the desk would leave everything above the keyboard dark for most of a song.
pub struct Meter {
    min: [f32; 2],
    size: [f32; 2],
}

impl Meter {
    pub fn new(lights: impl Iterator<Item = [f32; 2]>) -> Meter {
        let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in lights {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        Meter { min, size: std::array::from_fn(|i| (max[i] - min[i]).max(0.0)) }
    }

    pub fn eval(&self, l: &Layer, at: [f32; 2], inputs: &Inputs) -> (Color, f32) {
        let Some(bands) = &inputs.bands else { return (BLACK, 0.0) };
        if l.stops.is_empty() {
            return (BLACK, 0.0);
        }
        let [x, y] = std::array::from_fn(|i| if self.size[i] > 0.0 { (at[i] - self.min[i]) / self.size[i] } else { 0.0 });
        let band = |x: f32| bands[((x * BANDS as f32) as usize).min(BANDS - 1)];
        let [w, h] = self.size;
        // One light, or a few in one spot, beats with the bass.
        if w.max(h) < 0.01 {
            let level = bands[..6].iter().sum::<f32>() / 6.0;
            return (grad(&l.stops, level, false), level);
        }
        // A row or column is too thin for bars, so each light glows with its own note.
        if w.min(h) < w.max(h) * 0.2 {
            let level = band(if w > h { x } else { 1.0 - y });
            return (grad(&l.stops, level, false), level);
        }
        let (level, up) = (band(x), 1.0 - y);
        let a = ((level * 1.1 - up) * 6.0).clamp(0.0, 1.0).max(level * level * 0.4);
        (grad(&l.stops, up, false), a)
    }
}

/// Runs a stack over one point. `layers[0]` is the top. Painted layers are skipped.
pub fn eval_stack(layers: &[Layer], u: f32, v: f32, t: f64, inputs: &Inputs) -> Color {
    let mut c = BLACK;
    for l in layers.iter().rev().filter(|l| l.on) {
        let (x, a) = eval(l, u, v, t, inputs);
        if a > 0.0 {
            c = l.blend.over(c, x, a * l.opacity / 100.0);
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_enum_order() {
        for e in &EFFECTS {
            assert_eq!(e.fx.info().id, e.id);
        }
    }

    #[test]
    fn every_effect_stays_in_range() {
        let inputs = Inputs { presses: vec![KeyPress { u: 0.3, v: 0.8, t: 0.4 }], bands: Some([0.7; BANDS]) };
        for e in &EFFECTS {
            for dir in 0..4 {
                for (size, speed) in [(5.0, 0.0), (50.0, 40.0), (100.0, 100.0)] {
                    let l = Layer { dir, size, speed, ..Layer::default_for(e.fx) };
                    for i in 0..400 {
                        let f = i as f32;
                        let (c, a) = eval(&l, fract(f * 0.37), fract(f * 0.71), f as f64 * 1.7, &inputs);
                        assert!((0.0..=1.0).contains(&a), "{} alpha {a}", e.id);
                        assert!(c.iter().all(|x| (0.0..=255.5).contains(x)), "{} {c:?}", e.id);
                    }
                }
            }
        }
    }

    #[test]
    fn motion_is_still_smooth_after_a_month() {
        let l = Layer::default_for(Fx::Comet);
        let t = 30.0 * 86400.0;
        let at = |t| eval(&l, 0.5, 0.5, t, &Inputs::default()).1;
        let moved = (0..600).filter(|i| at(t + *i as f64 / 60.0) != at(t + (*i + 1) as f64 / 60.0)).count();
        assert!(moved > 500, "only {moved} of 600 frames moved");
    }

    #[test]
    fn top_layer_wins_and_hidden_layers_do_nothing() {
        let red = Layer::new(Fx::Fill, &[0xFF0000]);
        let blue = Layer::new(Fx::Fill, &[0x0000FF]);
        let i = Inputs::default();
        assert_eq!(eval_stack(&[red.clone(), blue.clone()], 0.5, 0.5, 0.0, &i), [255.0, 0.0, 0.0]);
        let hidden = Layer { on: false, ..red };
        assert_eq!(eval_stack(&[hidden, blue], 0.5, 0.5, 0.0, &i), [0.0, 0.0, 255.0]);
    }

    #[test]
    fn sound_reaches_devices_anywhere_on_the_desk() {
        let l = Layer::default_for(Fx::Sound);
        let mut bands = [0.0; BANDS];
        bands[..6].fill(0.8);
        let i = Inputs { bands: Some(bands), ..Default::default() };
        // A single light near the top beats with the bass.
        assert!(Meter::new([[0.6, 0.1]].into_iter()).eval(&l, [0.6, 0.1], &i).1 > 0.7);
        // A row near the top: bass on the left, nothing on the right.
        let row = Meter::new((0..16).map(|k| [0.6 + k as f32 * 0.01, 0.1]));
        assert!(row.eval(&l, [0.6, 0.1], &i).1 > 0.7);
        assert_eq!(row.eval(&l, [0.75, 0.1], &i).1, 0.0);
        // Bars start at the bottom of the device, not of the desk.
        let fan = Meter::new([[0.6, 0.1], [0.8, 0.4]].into_iter());
        assert!(fan.eval(&l, [0.6, 0.4], &i).1 > fan.eval(&l, [0.6, 0.1], &i).1);
        assert_eq!(fan.eval(&l, [0.6, 0.4], &Inputs::default()).1, 0.0);
    }
}
