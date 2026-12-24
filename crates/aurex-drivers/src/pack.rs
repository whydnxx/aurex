//! Device packs: support for a USB device described in a JSON file, without writing Rust.
//! `docs/packs.md` explains the format for people who want to add their own.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail, ensure};
use aurex_core::{Bus, Controller, DeviceInfo, Kind, LedLayout, Rgb};
use hidapi::HidDevice;
use serde::Deserialize;

use crate::usb::{Port, UsbDriver, version};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub brand: String,
    pub name: String,
    pub kind: Kind,
    /// `"vid:pid"` in hex. A pack only ever talks to devices it lists.
    pub usb: Vec<String>,
    #[serde(default)]
    pub usage_page: Option<String>,
    #[serde(default)]
    pub usage: Option<String>,
    #[serde(default)]
    pub interface: Option<i32>,
    pub lights: Lights,
    /// Sent once after connecting.
    #[serde(default)]
    pub start: Vec<String>,
    pub packet: Packet,
    /// Sent after the packets of each frame.
    #[serde(default)]
    pub end: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Lights {
    Count(usize),
    /// Positions, 0 to 1 from the top left.
    At(Vec<[f32; 2]>),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Packet {
    /// Bytes per packet, including the report number.
    pub size: usize,
    /// Hex bytes, with `{packet}`, `{first}`, `{count}` and `{last}` filled in.
    pub head: String,
    pub per: usize,
    #[serde(default)]
    pub order: Order,
    #[serde(default)]
    pub feature: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Rgb,
    Grb,
    Bgr,
}

fn number(s: &str) -> Result<u16> {
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).with_context(|| format!("{s:?} is not a hex number"))
}

/// Turns `"00 40 {first}"` into bytes.
fn bytes(s: &str, fill: &[(&str, usize)]) -> Result<Vec<u8>> {
    s.split_whitespace()
        .map(|w| match w.strip_prefix('{').and_then(|w| w.strip_suffix('}')) {
            Some(name) => fill
                .iter()
                .find(|f| f.0 == name)
                .map(|f| f.1 as u8)
                .with_context(|| format!("{w} is not a known placeholder")),
            None => u8::from_str_radix(w, 16).with_context(|| format!("{w:?} is not a hex byte")),
        })
        .collect()
}

impl Pack {
    pub fn parse(text: &str) -> Result<Pack> {
        let p: Pack = serde_json::from_str(text)?;
        for u in &p.usb {
            let (v, d) = u.split_once(':').context("usb entries look like \"1234:5678\"")?;
            number(v)?;
            number(d)?;
        }
        for n in p.usage_page.iter().chain(&p.usage) {
            number(n)?;
        }
        ensure!(p.count() > 0, "a pack needs at least one light");
        ensure!((1..=4096).contains(&p.packet.size) && p.packet.per > 0, "the packet size is out of range");
        for s in p.start.iter().chain(&p.end) {
            ensure!(bytes(s, &[])?.len() <= p.packet.size, "{s:?} is longer than a packet");
        }
        p.frame(&vec![Rgb(0, 0, 0); p.count()])?;
        Ok(p)
    }

    fn count(&self) -> usize {
        match &self.lights {
            Lights::Count(n) => *n,
            Lights::At(p) => p.len(),
        }
    }

    fn padded(&self, mut b: Vec<u8>) -> Result<Vec<u8>> {
        if b.len() > self.packet.size {
            bail!("{} bytes do not fit in a packet of {}", b.len(), self.packet.size);
        }
        b.resize(self.packet.size, 0);
        Ok(b)
    }

    fn frame(&self, colors: &[Rgb]) -> Result<Vec<Vec<u8>>> {
        let n = colors.len().div_ceil(self.packet.per);
        let mut out = vec![];
        for (i, part) in colors.chunks(self.packet.per).enumerate() {
            let fill = [("packet", i), ("first", i * self.packet.per), ("count", part.len()), ("last", (i + 1 == n) as usize)];
            let mut b = bytes(&self.packet.head, &fill)?;
            b.extend(part.iter().flat_map(|c| match self.packet.order {
                Order::Rgb => [c.0, c.1, c.2],
                Order::Grb => [c.1, c.0, c.2],
                Order::Bgr => [c.2, c.1, c.0],
            }));
            out.push(self.padded(b)?);
        }
        for e in &self.end {
            out.push(self.padded(bytes(e, &[])?)?);
        }
        Ok(out)
    }
}

/// Reads every `.json` in a folder. A broken file is reported and skipped.
pub fn load_dir(dir: &Path) -> Vec<Pack> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    let mut files: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|f| {
            let pack = fs::read_to_string(&f).map_err(Into::into).and_then(|t| Pack::parse(&t));
            pack.inspect_err(|e| log::error!("pack {}: {e:#}", f.display())).ok()
        })
        .collect()
}

impl UsbDriver for Pack {
    fn matches(&self, port: &Port) -> bool {
        let (vid, pid) = port.id();
        let is = |want: &Option<String>, have: u16| want.as_ref().is_none_or(|w| number(w).is_ok_and(|n| n == have));
        self.usb.iter().any(|u| u.eq_ignore_ascii_case(&format!("{vid:04x}:{pid:04x}")))
            && is(&self.usage_page, port.hid.usage_page())
            && is(&self.usage, port.hid.usage())
            && self.interface.is_none_or(|i| i == port.hid.interface_number())
    }

    fn open(&self, port: &Port, key: String) -> Result<Box<dyn Controller>> {
        let dev = port.open()?;
        let info = DeviceInfo {
            id: key.clone(),
            name: self.name.clone(),
            brand: self.brand.clone(),
            kind: self.kind,
            bus: Bus::Usb,
            firmware: version(port.hid.release_number()),
            leds: match &self.lights {
                Lights::Count(n) => LedLayout::Line(*n),
                Lights::At(p) => LedLayout::Points(p.iter().map(|p| [p[0] - 0.5, p[1] - 0.5]).collect()),
            },
        };
        let c = PackController { dev, pack: self.clone(), key, info: [info] };
        for s in &self.start {
            c.send(&self.padded(bytes(s, &[])?)?)?;
        }
        Ok(Box::new(c))
    }
}

struct PackController {
    dev: HidDevice,
    pack: Pack,
    key: String,
    info: [DeviceInfo; 1],
}

impl PackController {
    fn send(&self, b: &[u8]) -> Result<()> {
        if self.pack.packet.feature {
            self.dev.send_feature_report(b)?;
        } else {
            self.dev.write(b)?;
        }
        Ok(())
    }
}

impl Controller for PackController {
    fn key(&self) -> &str {
        &self.key
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.info
    }

    fn write(&mut self, _: usize, colors: &[Rgb]) -> Result<()> {
        self.pack.frame(colors)?.iter().try_for_each(|p| self.send(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_example_works() {
        let p = Pack::parse(include_str!("../../../docs/example-pack.json")).unwrap();
        let f = p.frame(&(0..p.count()).map(|i| Rgb(i as u8, 100, 200)).collect::<Vec<_>>()).unwrap();
        assert_eq!(f.len(), 3, "two color packets and one to finish");
        assert_eq!(f[0][..8], [0x00, 0x40, 0x00, 0x14, 100, 0, 200, 100]);
        assert_eq!(f[1][..5], [0x00, 0x40, 0x14, 0x04, 100]);
        assert!(f.iter().all(|x| x.len() == 65));
    }

    #[test]
    fn mistakes_are_caught_when_loading() {
        let ok = include_str!("../../../docs/example-pack.json");
        for (from, to) in [("{first}", "{frist}"), ("\"per\": 20", "\"per\": 40"), ("1234:5678", "12345678"), ("\"start\"", "\"begin\"")] {
            let bad = ok.replace(from, to);
            assert_ne!(ok, bad);
            assert!(Pack::parse(&bad).is_err(), "{to} should be refused");
        }
    }
}
