//! Color math. Channels are `f32` in 0..=255 so layers can be summed before rounding.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub type Color = [f32; 3];
pub const BLACK: Color = [0.0; 3];

/// A color as the user picks it. Stored in files as `#RRGGBB`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(v: u32) -> Self {
        Self((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(s, 16).ok().map(Self::hex)
    }

    pub fn u32(self) -> u32 {
        (self.0 as u32) << 16 | (self.1 as u32) << 8 | self.2 as u32
    }

    pub fn color(self) -> Color {
        [self.0 as f32, self.1 as f32, self.2 as f32]
    }

    pub fn from_color(c: Color) -> Self {
        let q = |x: f32| x.round().clamp(0.0, 255.0) as u8;
        Self(q(c[0]), q(c[1]), q(c[2]))
    }

    /// Hue, saturation and value, each in 0..=1.
    pub fn hsv(self) -> [f32; 3] {
        let [r, g, b] = self.color().map(|x| x / 255.0);
        let max = r.max(g).max(b);
        let d = max - r.min(g).min(b);
        let h = if d == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / d + 6.0) % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        [h / 6.0, if max > 0.0 { d / max } else { 0.0 }, max]
    }
}

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("{s:?} is not a #RRGGBB color")))
    }
}

pub fn fract(x: f32) -> f32 {
    x - x.floor()
}

pub fn hsv(h: f32, s: f32, v: f32) -> Color {
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        (v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn sat(c: Color) -> f32 {
    let max = c[0].max(c[1]).max(c[2]);
    if max > 0.0 { 1.0 - c[0].min(c[1]).min(c[2]) / max } else { 0.0 }
}

/// Blends in linear-ish light, then restores saturation: a plain blend of two strong
/// colors passes through grey, which looks like a fault on real LEDs.
pub fn mix(a: Color, b: Color, k: f32) -> Color {
    let c: Color = std::array::from_fn(|i| (a[i] * a[i] * (1.0 - k) + b[i] * b[i] * k).sqrt());
    let max = c[0].max(c[1]).max(c[2]);
    let (s, want) = (sat(c), sat(a) * (1.0 - k) + sat(b) * k);
    if s < 0.02 || s >= want { c } else { c.map(|x| (max - (max - x) * want / s).max(0.0)) }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stop {
    pub c: Rgb,
    pub p: f32,
}

/// Samples a gradient. `wrap` joins the last color back to the first, for moving effects.
pub fn grad(stops: &[Stop], x: f32, wrap: bool) -> Color {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return BLACK };
    if stops.len() == 1 {
        return first.c.color();
    }
    let x = if wrap { fract(x) } else { x };
    for w in stops.windows(2) {
        if x >= w[0].p && x <= w[1].p {
            return mix(w[0].c.color(), w[1].c.color(), (x - w[0].p) / (w[1].p - w[0].p).max(1e-4));
        }
    }
    if !wrap {
        return if x < first.p { first } else { last }.c.color();
    }
    let span = 1.0 - last.p + first.p;
    let along = if x > last.p { x - last.p } else { x + 1.0 - last.p };
    mix(last.c.color(), first.c.color(), if span < 1e-4 { 0.0 } else { along / span })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip_and_rejects_junk() {
        assert_eq!(Rgb::parse("#e9b84e").unwrap().to_string(), "#E9B84E");
        assert!(Rgb::parse("#12345").is_none());
        assert!(Rgb::parse("#+12345").is_none());
        assert!(Rgb::parse("ééé").is_none());
    }

    #[test]
    fn hsv_round_trip() {
        for v in [0xFF0000, 0x00FF00, 0x2456FF, 0xE9B84E, 0x101010, 0xFF00FF] {
            let c = Rgb::hex(v);
            let [h, s, l] = c.hsv();
            assert_eq!(Rgb::from_color(hsv(h, s, l)), c);
        }
    }

    #[test]
    fn mixing_opposites_stays_saturated() {
        let c = mix([255.0, 0.0, 0.0], [0.0, 255.0, 255.0], 0.5);
        assert!(c.iter().all(|x| x.is_finite()));
        let c = mix([255.0, 160.0, 0.0], [120.0, 30.0, 255.0], 0.5);
        assert!(sat(c) > 0.9, "{c:?}");
    }

    #[test]
    fn wrapped_gradient_is_continuous_at_the_seam() {
        let s = [Stop { c: Rgb::hex(0xFF0000), p: 0.0 }, Stop { c: Rgb::hex(0x0000FF), p: 0.8 }];
        let (a, b) = (grad(&s, 0.9999, true), grad(&s, 0.0001, true));
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 6.0), "{a:?} {b:?}");
    }
}
