//! Where devices stand. Effects run across the desk, so position decides what each light shows.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use serde::{Deserialize, Serialize};

use crate::{
    config::DeviceSettings,
    device::{DeviceInfo, Kind, LedLayout},
};

/// Height of the desk plan as a share of its width. `y` is a share of the height.
pub const ASPECT: f32 = 0.5625;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Placement {
    /// Centre.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Degrees, clockwise.
    #[serde(default)]
    pub r: f32,
}

impl Placement {
    /// Maps a point within the device (-0.5..=0.5) to the desk.
    pub fn at(&self, p: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.r.to_radians().sin_cos();
        let (x, y) = (p[0] * self.w, p[1] * self.h * ASPECT);
        [self.x + x * cos - y * sin, self.y + (x * sin + y * cos) / ASPECT]
    }

    /// Resizes so that one corner lands on `to` while the opposite corner stays. A corner is
    /// -1 or 1 each way, in the device's own axes.
    pub fn stretch(&mut self, corner: [f32; 2], to: [f32; 2]) {
        const LEAST: f32 = 0.01;
        let fixed = self.at([-corner[0] / 2.0, -corner[1] / 2.0]);
        let (dx, dy) = (to[0] - fixed[0], (to[1] - fixed[1]) * ASPECT);
        let (sin, cos) = self.r.to_radians().sin_cos();
        self.w = ((dx * cos + dy * sin) * corner[0]).clamp(LEAST, 1.0);
        self.h = ((dy * cos - dx * sin) * corner[1] / ASPECT).clamp(LEAST, 1.0);
        let now = self.at([-corner[0] / 2.0, -corner[1] / 2.0]);
        self.x += fixed[0] - now[0];
        self.y += fixed[1] - now[1];
    }
}

/// The lights that exist in the rendered pictures, grouped into slots by device kind.
pub struct SceneLights {
    /// Slot and position on the desk of every rendered light.
    pub leds: Vec<(usize, [f32; 2])>,
    /// Per slot, the light numbers in order.
    pub slots: Vec<Vec<usize>>,
    pub places: Vec<Placement>,
    pub json: serde_json::Value,
}

pub static SCENE: LazyLock<SceneLights> = LazyLock::new(|| {
    let json: serde_json::Value = serde_json::from_str(include_str!("scene.json")).expect("scene.json is part of the build");
    let leds: Vec<(usize, [f32; 2])> = serde_json::from_value::<Vec<(usize, f32, f32)>>(json["leds"].clone())
        .expect("scene.json lists lights")
        .into_iter()
        .map(|(s, u, v)| (s, [u, v]))
        .collect();
    let count = leds.iter().map(|l| l.0).max().map_or(0, |m| m + 1);
    let slots: Vec<Vec<usize>> = (0..count).map(|s| (0..leds.len()).filter(|&i| leds[i].0 == s).collect()).collect();
    let places = slots
        .iter()
        .map(|ix| {
            let span = |axis: usize| {
                let it = ix.iter().map(|&i| leds[i].1[axis]);
                (it.clone().fold(f32::MAX, f32::min), it.fold(f32::MIN, f32::max))
            };
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            Placement { x: (x0 + x1) / 2.0, y: (y0 + y1) / 2.0, w: x1 - x0, h: y1 - y0, r: 0.0 }
        })
        .collect();
    SceneLights { leds, slots, places, json }
});

impl SceneLights {
    /// A rendered light's place within its own slot, -0.5..=0.5 each way.
    fn local(&self, light: usize) -> [f32; 2] {
        let (slot, p) = self.leds[light];
        let b = &self.places[slot];
        let part = |v: f32, c: f32, size: f32| if size > 1e-5 { (v - c) / size } else { 0.0 };
        [part(p[0], b.x, b.w), part(p[1], b.y, b.h)]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ready,
    /// It was here, and stopped answering or was unplugged.
    Lost,
    /// Recognised, but nothing installed can drive it.
    Unsupported,
    /// The user turned this brand off.
    PackOff,
    /// A header with nothing plugged in.
    Empty,
}

#[derive(Clone, Debug)]
pub struct DeskDevice {
    pub info: DeviceInfo,
    pub kind: Kind,
    pub status: Status,
    pub place: Placement,
    /// Each light within the device, -0.5..=0.5 each way.
    pub shape: Vec<[f32; 2]>,
    pub trim: [u8; 4],
    pub off: bool,
}

impl DeskDevice {
    pub fn ready(&self) -> bool {
        self.status == Status::Ready
    }

    pub fn light(&self, i: usize) -> [f32; 2] {
        self.place.at(self.shape[i])
    }
}

#[derive(Clone, Debug, Default)]
pub struct Desk {
    pub devices: Vec<DeskDevice>,
    /// For every rendered light, the device and light it stands for.
    pub scene: Vec<Option<(usize, usize)>>,
}

/// Lays `n` lights along the shape a kind has in the rendered desk.
fn run(kind: Kind, n: usize) -> Vec<[f32; 2]> {
    let path: Vec<[f32; 2]> = match kind.slot() {
        Some(s) => SCENE.slots[s].iter().map(|&i| SCENE.local(i)).collect(),
        None => vec![[-0.5, 0.0], [0.5, 0.0]],
    };
    if n == 1 {
        return vec![[0.0, 0.0]];
    }
    let last = (path.len() - 1) as f32;
    (0..n)
        .map(|i| {
            let x = i as f32 / (n - 1) as f32 * last;
            let (a, f) = (x.floor() as usize, x.fract());
            let b = (a + 1).min(path.len() - 1);
            [path[a][0] + (path[b][0] - path[a][0]) * f, path[a][1] + (path[b][1] - path[a][1]) * f]
        })
        .collect()
}

/// Where a device starts out. `nth` counts devices of the same kind before it.
pub fn default_place(kind: Kind, nth: usize) -> Placement {
    let mut p = match kind {
        Kind::Headset => Placement { x: 0.08, y: 0.55, w: 0.05, h: 0.09, r: 0.0 },
        Kind::Mousepad => {
            let m = SCENE.places[Kind::Mouse as usize];
            Placement { w: 0.16, h: 0.2, ..m }
        }
        Kind::Other => Placement { x: 0.5, y: 0.1, w: 0.16, h: 0.03, r: 0.0 },
        k => SCENE.places[k as usize],
    };
    let step = nth as f32 * 0.045;
    p.x = (p.x + step * 0.6).min(0.96);
    p.y = (p.y + step).min(0.96);
    p
}

impl Desk {
    pub fn build(
        hardware: &[(DeviceInfo, Status)],
        settings: &BTreeMap<String, DeviceSettings>,
        packs_off: &BTreeSet<String>,
    ) -> Desk {
        let mut seen = [0usize; Kind::ALL.len()];
        let none = DeviceSettings::default();
        let devices: Vec<DeskDevice> = hardware
            .iter()
            .map(|(info, status)| {
                let s = settings.get(&info.id).unwrap_or(&none);
                let kind = s.kind.unwrap_or(info.kind);
                let shape = match &info.leds {
                    LedLayout::Points(p) => p.clone(),
                    LedLayout::Line(n) => run(kind, *n),
                    LedLayout::Chain { default, max } => run(kind, s.leds.unwrap_or(*default).min(*max)),
                };
                let status = match status {
                    Status::Ready if packs_off.contains(&info.brand) => Status::PackOff,
                    Status::Ready if shape.is_empty() => Status::Empty,
                    s => *s,
                };
                let nth = seen[kind as usize];
                seen[kind as usize] += 1;
                DeskDevice {
                    info: info.clone(),
                    kind,
                    status,
                    place: s.place.unwrap_or_else(|| default_place(kind, nth)),
                    shape,
                    trim: s.trim,
                    off: s.off,
                }
            })
            .collect();
        let scene = Self::map_scene(&devices);
        Desk { devices, scene }
    }

    /// The rendered desk has one object per kind, so the first ready device of a kind plays it.
    fn map_scene(devices: &[DeskDevice]) -> Vec<Option<(usize, usize)>> {
        let mut out = vec![None; SCENE.leds.len()];
        for (slot, lights) in SCENE.slots.iter().enumerate() {
            let Some((d, dev)) = devices.iter().enumerate().find(|(_, d)| d.ready() && d.kind.slot() == Some(slot)) else {
                continue;
            };
            let n = dev.shape.len();
            for (k, &light) in lights.iter().enumerate() {
                let led = match &dev.info.leds {
                    LedLayout::Points(p) => {
                        let q = SCENE.local(light);
                        let far = |a: &[f32; 2]| (a[0] - q[0]).powi(2) * 6.0 + (a[1] - q[1]).powi(2);
                        (0..n).min_by(|&a, &b| far(&p[a]).total_cmp(&far(&p[b]))).unwrap_or(0)
                    }
                    _ => k * n / lights.len(),
                };
                out[light] = Some((d, led));
            }
        }
        out
    }

    /// Every real light that a rendered light stands for. Painting one paints them all.
    pub fn lights_behind(&self, light: usize) -> Vec<(usize, usize)> {
        let Some((d, led)) = self.scene.get(light).copied().flatten() else { return vec![] };
        let dev = &self.devices[d];
        if matches!(dev.info.leds, LedLayout::Points(_)) {
            return vec![(d, led)];
        }
        let slot = &SCENE.slots[SCENE.leds[light].0];
        let k = slot.iter().position(|&i| i == light).unwrap_or(0);
        let n = dev.shape.len();
        let end = ((k + 1) * n / slot.len()).max(led + 1);
        (led..end).map(|i| (d, i)).collect()
    }

    /// Device numbers from top to bottom. A device the user has not ordered lies on every larger one.
    pub fn stacked(&self, order: &[String]) -> Vec<usize> {
        let mut out: Vec<usize> = order.iter().filter_map(|id| self.find(id)).collect();
        // The strip runs around everything, so it starts at the bottom.
        let area = |i: usize| {
            let d = &self.devices[i];
            d.place.w * d.place.h + if d.kind == Kind::Strip { 9.0 } else { 0.0 }
        };
        for i in 0..self.devices.len() {
            if !out.contains(&i) {
                let at = out.iter().position(|&j| area(j) > area(i)).unwrap_or(out.len());
                out.insert(at, i);
            }
        }
        out
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.info.id == id)
    }

    pub fn ready(&self) -> impl Iterator<Item = &DeskDevice> {
        self.devices.iter().filter(|d| d.ready())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::device::Bus;

    pub fn device(id: &str, kind: Kind, leds: LedLayout) -> DeviceInfo {
        DeviceInfo {
            id: id.into(), name: id.into(), brand: "Test".into(), kind, bus: Bus::Virtual,
            firmware: String::new(), leds,
        }
    }

    fn build(hw: &[(DeviceInfo, Status)], s: &BTreeMap<String, DeviceSettings>) -> Desk {
        Desk::build(hw, s, &BTreeSet::new())
    }

    #[test]
    fn rotation_keeps_real_proportions() {
        let p = Placement { x: 0.5, y: 0.5, w: 0.2, h: 0.1, r: 90.0 };
        let [x, y] = p.at([0.5, 0.0]);
        assert!((x - 0.5).abs() < 1e-5);
        assert!((y - (0.5 + 0.1 / ASPECT)).abs() < 1e-5);
    }

    #[test]
    fn a_stretched_device_keeps_its_other_corner() {
        for r in [0.0, 30.0, -120.0] {
            let mut p = Placement { x: 0.4, y: 0.5, w: 0.2, h: 0.1, r };
            let fixed = p.at([0.5, -0.5]);
            let to = Placement { w: 0.3, h: 0.25, ..p }.at([-0.5, 0.5]);
            p.stretch([-1.0, 1.0], to);
            let (a, b) = (p.at([0.5, -0.5]), p.at([-0.5, 0.5]));
            for (x, y) in [(a[0], fixed[0]), (a[1], fixed[1]), (b[0], to[0]), (b[1], to[1])] {
                assert!((x - y).abs() < 1e-4, "{x} {y} at {r}");
            }
            // Past the fixed corner it gets small instead of turning inside out.
            p.stretch([-1.0, 1.0], [fixed[0] + (fixed[0] - to[0]), fixed[1] + (fixed[1] - to[1])]);
            assert!(p.w > 0.0 && p.h > 0.0);
        }
    }

    #[test]
    fn small_devices_lie_on_large_ones_until_ordered() {
        let hw = [Kind::Strip, Kind::Board, Kind::Memory].map(|k| (device(&format!("{k:?}"), k, LedLayout::Line(4)), Status::Ready));
        let d = build(&hw, &BTreeMap::new());
        assert_eq!(d.stacked(&[]), [2, 1, 0]);
        let order = ["gone", "Strip", "Board"].map(String::from);
        assert_eq!(d.stacked(&order), [2, 0, 1]);
    }

    #[test]
    fn chain_length_comes_from_the_user() {
        let hw = [(device("a", Kind::Strip, LedLayout::Chain { default: 30, max: 120 }), Status::Ready)];
        assert_eq!(build(&hw, &BTreeMap::new()).devices[0].shape.len(), 30);
        let set = |leds| BTreeMap::from([("a".to_string(), DeviceSettings { leds: Some(leds), ..Default::default() })]);
        assert_eq!(build(&hw, &set(500)).devices[0].shape.len(), 120);
        assert_eq!(build(&hw, &set(0)).devices[0].status, Status::Empty);
    }

    #[test]
    fn every_real_light_can_be_reached_from_the_picture() {
        for n in [1, 3, 30, 120] {
            let d = build(&[(device("a", Kind::Fans, LedLayout::Line(n)), Status::Ready)], &BTreeMap::new());
            let mut got: Vec<usize> = (0..SCENE.leds.len()).flat_map(|i| d.lights_behind(i)).map(|x| x.1).collect();
            got.sort();
            got.dedup();
            assert_eq!(got, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn lost_devices_leave_the_picture() {
        let info = device("a", Kind::Mouse, LedLayout::Line(2));
        assert!(build(&[(info.clone(), Status::Ready)], &BTreeMap::new()).scene.iter().any(Option::is_some));
        assert!(build(&[(info, Status::Lost)], &BTreeMap::new()).scene.iter().all(Option::is_none));
    }
}
