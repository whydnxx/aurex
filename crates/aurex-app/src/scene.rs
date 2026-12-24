//! Relights pre-rendered pictures of a desk with the colors that are playing.
//!
//! Every picture was rendered once per group of lights, in grey. Coloring each group and adding
//! them up gives the same result as rendering again, so it can run many times a second.

use std::sync::{Arc, LazyLock, OnceLock};

use anyhow::{Context, Result, ensure};
use aurex_core::{Color, desk::SCENE};
use gpui::RenderImage;
use image::{Frame, RgbaImage, imageops};
use rayon::prelude::*;

use crate::assets::{CASE, CamFiles, DESK, KEYBOARD};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cam {
    Desk,
    Keyboard,
    Case,
}

impl Cam {
    fn key(self) -> &'static str {
        ["desk", "kb", "pc"][self as usize]
    }

    fn files(self) -> &'static CamFiles {
        [&DESK, &KEYBOARD, &CASE][self as usize]
    }

    /// Where an object is in this picture: x, y, width, height, 0..=1.
    pub fn object(self, slot: usize) -> Option<[f32; 4]> {
        let name = aurex_core::Kind::ALL[slot].id();
        serde_json::from_value(SCENE.json["cams"][self.key()]["box"][name].clone()).ok()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Detail {
    Tiny,
    Low,
    Full,
}

impl Detail {
    fn size(self) -> (usize, usize) {
        [(160, 90), (640, 360), (1280, 720)][self as usize]
    }
}

/// A part of a picture, 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const ALL: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

    fn grown(self, by: f32) -> Rect {
        let (x, y) = ((self.x - by).max(0.0), (self.y - by).max(0.0));
        Rect { x, y, w: (self.x + self.w + by).min(1.0) - x, h: (self.y + self.h + by).min(1.0) - y }
    }
}

struct Zone {
    device: usize,
    strength: f32,
    lights: Vec<usize>,
}

/// Pixels handled together. A block that a zone leaves dark is skipped, which is most of them.
const BLOCK: usize = 32;

struct Layer {
    grey: Vec<u8>,
    lit: Vec<bool>,
}

struct Picture {
    w: usize,
    h: usize,
    room: Vec<u8>,
    room_strength: f32,
    zones: Vec<(Zone, Layer)>,
    /// Pixels that show one light directly: position, light, device.
    own: Vec<(u32, u16, u16)>,
}

/// Which light is at each pixel, for clicking and painting. 0 is none.
pub struct Lights {
    w: usize,
    h: usize,
    ids: Vec<u8>,
}

static PICTURES: [[OnceLock<Option<Picture>>; 3]; 3] = [const { [const { OnceLock::new() }; 3] }; 3];
static LIGHTS: [LazyLock<Option<Lights>>; 3] = [
    LazyLock::new(|| lights(Cam::Desk).ok()),
    LazyLock::new(|| lights(Cam::Keyboard).ok()),
    LazyLock::new(|| lights(Cam::Case).ok()),
];

fn lights(cam: Cam) -> Result<Lights> {
    let i = image::load_from_memory(cam.files().ids)?.to_rgb8();
    Ok(Lights { w: i.width() as usize, h: i.height() as usize, ids: i.pixels().map(|p| p[0]).collect() })
}

/// The light at or near a point.
pub fn pick(cam: Cam, u: f32, v: f32) -> Option<usize> {
    let l = LIGHTS[cam as usize].as_ref()?;
    let (x, y) = (u * l.w as f32, v * l.h as f32);
    (0..8).find_map(|r| {
        (0..9).find_map(|a| {
            let (r, a) = (r as f32 * 1.5, a as f32 * 0.7);
            let (px, py) = (x + a.cos() * r, y + a.sin() * r);
            if px < 0.0 || py < 0.0 || px >= l.w as f32 || py >= l.h as f32 {
                return None;
            }
            (l.ids[py as usize * l.w + px as usize] as usize).checked_sub(1)
        })
    })
}

impl Picture {
    fn load(cam: Cam, detail: Detail) -> Result<Picture> {
        let (w, h) = detail.size();
        let (files, json) = (cam.files(), &SCENE.json["cams"][cam.key()]);
        let fit = |i: RgbaImage| {
            if i.dimensions() == (w as u32, h as u32) { i } else { imageops::resize(&i, w as u32, h as u32, imageops::Triangle) }
        };
        let room = fit(image::load_from_memory(files.room)?.to_rgba8()).pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let zones: Vec<(usize, f32, Vec<usize>)> = serde_json::from_value(json["zones"].clone())?;
        let sheets: Vec<image::GrayImage> =
            files.zones.par_iter().map(|b| Ok(image::load_from_memory(b)?.to_luma8())).collect::<Result<_>>()?;
        ensure!(zones.len() <= sheets.len() * 9, "zone pictures are missing");
        let zones = zones
            .into_par_iter()
            .enumerate()
            .map(|(i, (device, strength, lights))| {
                let sheet = &sheets[i / 9];
                let (sw, sh, j) = (sheet.width() / 3, sheet.height() / 3, i as u32 % 9);
                let cut = imageops::crop_imm(sheet, j % 3 * sw, j / 3 * sh, sw, sh).to_image();
                let cut = if (sw, sh) == (w as u32, h as u32) { cut } else { imageops::resize(&cut, w as u32, h as u32, imageops::Triangle) };
                let mut grey = cut.into_raw();
                // JPEG noise in the black. Any higher and the edge of the cut shows in dark corners.
                grey.iter_mut().filter(|g| **g < 2).for_each(|g| *g = 0);
                let lit = grey.chunks(BLOCK).map(|b| b.iter().any(|&g| g > 0)).collect();
                (Zone { device, strength, lights }, Layer { grey, lit })
            })
            .collect();
        let ids = image::load_from_memory(files.ids)?.to_rgb8();
        let own = (0..w * h)
            .filter_map(|p| {
                let x = ((p % w) as f32 + 0.5) * ids.width() as f32 / w as f32;
                let y = ((p / w) as f32 + 0.5) * ids.height() as f32 / h as f32;
                let c = ids.get_pixel(x as u32, y as u32);
                (c[0] > 0).then(|| (p as u32, c[0] as u16 - 1, (c[1] as f32 / 30.0).round() as u16 - 1))
            })
            .collect();
        let room_strength = json["room"].as_f64().context("room strength")? as f32;
        Ok(Picture { w, h, room, room_strength, zones, own })
    }
}

fn picture(cam: Cam, detail: Detail) -> Option<&'static Picture> {
    PICTURES[cam as usize][detail as usize]
        .get_or_init(|| Picture::load(cam, detail).inspect_err(|e| log::error!("{cam:?} picture: {e:#}")).ok())
        .as_ref()
}

/// Tables indexed by the square root, which spends their steps where the eye does.
struct Curves {
    /// Linear light to screen value.
    screen: Vec<f32>,
    /// Brightest channel to the factor that rolls it off, and how far it washes to white.
    roll: Vec<(f32, f32)>,
    grain: Vec<f32>,
}

const STEPS: usize = 2048;
const BRIGHTEST: f32 = 36.0;

static CURVES: LazyLock<Curves> = LazyLock::new(|| Curves {
    screen: (0..=STEPS).map(|i| (i as f32 / STEPS as f32).powi(2).powf(1.0 / 2.2) * 255.0).collect(),
    roll: (0..=STEPS)
        .map(|i| {
            let m = (i as f32 / STEPS as f32).powi(2) * BRIGHTEST;
            let k = if m > 1e-6 { (1.0 - (-m * 1.25).exp()) / m } else { 1.25 };
            let w = ((m - 2.0) / 5.0).clamp(0.0, 1.0);
            (k, w * w * (3.0 - 2.0 * w) * 0.45)
        })
        .collect(),
    grain: (0..4096u32).map(|i| (i.wrapping_mul(2654435761).rotate_left(13).wrapping_mul(0x9E3779B1) >> 16) as f32 / 65536.0).collect(),
});

#[derive(Clone)]
pub struct Shot {
    pub image: Arc<RenderImage>,
    /// The part of the picture the image holds.
    pub part: Rect,
}

/// Draws one picture. `colors` has one entry per light in the scene.
pub fn relight(cam: Cam, detail: Detail, part: Rect, colors: &[Color], room: f32) -> Option<Shot> {
    let p = picture(cam, detail)?;
    let part = part.grown(0.04);
    let (x0, y0) = ((part.x * p.w as f32) as usize, (part.y * p.h as f32) as usize);
    let x1 = (((part.x + part.w) * p.w as f32).ceil() as usize).clamp(x0 + 1, p.w);
    let y1 = (((part.y + part.h) * p.h as f32).ceil() as usize).clamp(y0 + 1, p.h);
    let (w, h) = (x1 - x0, y1 - y0);

    let linear: Vec<[f32; 3]> = colors.iter().map(|c| c.map(|x| (x / 255.0).max(0.0).powf(2.2))).collect();
    let average: Vec<[f32; 3]> = p
        .zones
        .iter()
        .map(|(z, _)| {
            let n = z.lights.len().max(1) as f32;
            std::array::from_fn(|q| z.lights.iter().map(|&l| linear[l][q]).sum::<f32>() / n)
        })
        .collect();
    let room = room * p.room_strength;
    let curves = &*CURVES;

    let mut out = vec![0u8; w * h * 4];
    out.par_chunks_mut(w * 4 * 8).enumerate().for_each(|(chunk, out)| {
        let mut sum = [vec![0f32; w], vec![0f32; w], vec![0f32; w]];
        for (r, out) in out.chunks_mut(w * 4).enumerate() {
            let row = (y0 + chunk * 8 + r) * p.w;
            let [red, green, blue] = &mut sum;
            for (i, c) in p.room[(row + x0) * 3..(row + x1) * 3].chunks_exact(3).enumerate() {
                let v = |c: u8| (c as f32 / 255.0).powi(3) * room;
                (red[i], green[i], blue[i]) = (v(c[0]), v(c[1]), v(c[2]));
            }
            for ((zone, layer), c) in p.zones.iter().zip(&average) {
                if c[0] + c[1] + c[2] < 1e-4 {
                    continue;
                }
                let k = zone.strength / (255.0 * 255.0 * 255.0);
                let [cr, cg, cb] = c.map(|x| x * k);
                let mut x = x0;
                while x < x1 {
                    let block = (row + x) / BLOCK;
                    let end = ((block + 1) * BLOCK - row).min(x1);
                    if layer.lit[block] {
                        let grey = &layer.grey[row + x..row + end];
                        let (red, green, blue) = (&mut red[x - x0..end - x0], &mut green[x - x0..end - x0], &mut blue[x - x0..end - x0]);
                        for (((g, r), gr), b) in grey.iter().zip(red).zip(green).zip(blue) {
                            let v = *g as f32;
                            let v = v * v * v;
                            *r += v * cr;
                            *gr += v * cg;
                            *b += v * cb;
                        }
                    }
                    x = end;
                }
            }
            // Pixels on a light itself show that light, not the average of its group.
            let from = p.own.partition_point(|o| (o.0 as usize) < row + x0);
            for &(at, light, device) in p.own[from..].iter().take_while(|o| (o.0 as usize) < row + x1) {
                let (at, i) = (at as usize, at as usize - row - x0);
                let own = &linear[light as usize];
                for ((zone, layer), c) in p.zones.iter().zip(&average) {
                    let g = layer.grey[at];
                    if g > 0 && zone.device == device as usize {
                        let v = (g as f32 / 255.0).powi(3) * zone.strength;
                        red[i] += v * (own[0] - c[0]);
                        green[i] += v * (own[1] - c[1]);
                        blue[i] += v * (own[2] - c[2]);
                    }
                }
            }
            for (i, px) in out.chunks_exact_mut(4).enumerate() {
                let c = [red[i], green[i], blue[i]];
                let m = c[0].max(c[1]).max(c[2]).max(0.0);
                let (k, white) = curves.roll[((m / BRIGHTEST).sqrt().min(1.0) * STEPS as f32) as usize];
                let grain = curves.grain[((row + i) * 7 + r * 13) & 4095];
                let to = |x: f32| {
                    let x = (x * k * (1.0 - white) + white).clamp(0.0, 1.0);
                    (curves.screen[(x.sqrt() * STEPS as f32) as usize] + grain).max(2.0) as u8
                };
                // GPUI expects blue first.
                px.copy_from_slice(&[to(c[2]), to(c[1]), to(c[0]), 255]);
            }
        }
    });
    let image = RgbaImage::from_raw(w as u32, h as u32, out)?;
    let f = |v: usize, all: usize| v as f32 / all as f32;
    Some(Shot {
        image: Arc::new(RenderImage::new(vec![Frame::new(image)])),
        part: Rect { x: f(x0, p.w), y: f(y0, p.h), w: f(w, p.w), h: f(h, p.h) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pixel that is missing or fully black shows as a speck in the dark parts.
    #[test]
    fn no_pixel_is_missing() {
        for k in 0..12 {
            let c: Vec<Color> = (0..SCENE.leds.len()).map(|i| [((i * 37 + k * 50) % 256) as f32, ((i * 11) % 90) as f32, ((i * k * 7) % 256) as f32]).collect();
            let s = relight(Cam::Desk, Detail::Full, Rect::ALL, &c, 0.42).unwrap();
            let bad = s.image.as_bytes(0).unwrap().chunks(4).filter(|p| p[3] != 255 || p[0] < 2 || p[1] < 2 || p[2] < 2).count();
            assert_eq!(bad, 0);
        }
    }

    fn mean(s: &Shot) -> f32 {
        let b = s.image.as_bytes(0).unwrap();
        b.iter().map(|&x| x as f32).sum::<f32>() / b.len() as f32
    }

    #[test]
    fn lights_light_the_room() {
        for cam in [Cam::Desk, Cam::Keyboard, Cam::Case] {
            let n = SCENE.leds.len();
            let dark = relight(cam, Detail::Tiny, Rect::ALL, &vec![[0.0; 3]; n], 0.0).unwrap();
            let lit = relight(cam, Detail::Tiny, Rect::ALL, &vec![[255.0, 120.0, 0.0]; n], 0.0).unwrap();
            assert!(mean(&lit) > mean(&dark) + 5.0, "{cam:?}: {} vs {}", mean(&lit), mean(&dark));
        }
    }

    #[test]
    fn every_light_can_be_clicked_somewhere() {
        let mut seen = std::collections::BTreeSet::new();
        for cam in [Cam::Desk, Cam::Keyboard, Cam::Case] {
            let l = LIGHTS[cam as usize].as_ref().unwrap();
            seen.extend(l.ids.iter().filter(|&&i| i > 0).map(|&i| i as usize - 1));
        }
        assert!(seen.iter().all(|&i| i < SCENE.leds.len()));
        // The strip is behind the monitor, where only its glow can be seen.
        let hidden = |i: &usize| SCENE.leds[*i].0 == aurex_core::Kind::Strip as usize;
        let missing: Vec<usize> = (0..SCENE.leds.len()).filter(|i| !seen.contains(i) && !hidden(i)).collect();
        assert!(missing.len() <= 4, "{missing:?}");
    }

    /// `cargo test --release -p aurex-app speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let c = vec![[255.0, 120.0, 30.0]; SCENE.leds.len()];
        for d in [Detail::Tiny, Detail::Low, Detail::Full] {
            let t = std::time::Instant::now();
            relight(Cam::Desk, d, Rect::ALL, &c, 0.5);
            let load = t.elapsed();
            let t = std::time::Instant::now();
            for _ in 0..50 {
                relight(Cam::Desk, d, Rect::ALL, &c, 0.5);
            }
            println!("{d:?}: load {load:?}, frame {:?}", t.elapsed() / 50);
        }
    }
}
