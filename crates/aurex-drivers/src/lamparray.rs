//! HID LampArray, the open USB standard behind Windows Dynamic Lighting. One driver covers any
//! maker that follows it.

use anyhow::{Context, Result, ensure};
use aurex_core::{Bus, Controller, DeviceInfo, Kind, LedLayout, Rgb};
use hidapi::HidDevice;

use crate::usb::{BRANDS, Port, UsbDriver, version};

const PAGE: u16 = 0x59;
const PER_REPORT: usize = 8;

pub struct LampArray;

/// Report numbers are chosen by the maker, so they are read from the descriptor.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Reports {
    attributes: u8,
    lamp_request: u8,
    lamp_response: u8,
    multi: u8,
    control: u8,
}

impl Reports {
    fn parse(desc: &[u8]) -> Option<Reports> {
        let (mut r, mut page, mut usage) = (Reports::default(), 0u32, 0u32);
        // The number may come just before its collection or first thing inside it. Either way it
        // is settled by the time the collection reaches its feature fields.
        let (mut collection, mut id) = (0u32, 0u8);
        let mut i = 0;
        while i < desc.len() {
            let tag = desc[i];
            let len = [0, 1, 2, 4][(tag & 3) as usize];
            let data = desc.get(i + 1..i + 1 + len)?;
            let v = data.iter().rev().fold(0u32, |a, &b| a << 8 | b as u32);
            match tag & 0xFC {
                0x04 => page = v,
                0x08 => usage = if len == 4 { v } else { page << 16 | v },
                0x84 => id = v as u8,
                0xA0 => collection = usage,
                0xB0 if collection >> 16 == PAGE as u32 => {
                    let slot = match collection & 0xFFFF {
                        0x02 => Some(&mut r.attributes),
                        0x20 => Some(&mut r.lamp_request),
                        0x22 => Some(&mut r.lamp_response),
                        0x50 => Some(&mut r.multi),
                        0x70 => Some(&mut r.control),
                        _ => None,
                    };
                    if let Some(s) = slot {
                        *s = id;
                    }
                }
                _ => {}
            }
            i += 1 + len;
        }
        [r.attributes, r.lamp_request, r.lamp_response, r.multi, r.control].iter().all(|&x| x != 0).then_some(r)
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn kind(k: u32) -> Kind {
    match k {
        1 => Kind::Keyboard,
        2 => Kind::Mouse,
        6 => Kind::Strip,
        7 => Kind::Fans,
        _ => Kind::Other,
    }
}

impl UsbDriver for LampArray {
    fn matches(&self, port: &Port) -> bool {
        port.hid.usage_page() == PAGE && port.hid.usage() == 1
    }

    fn open(&self, port: &Port, key: String) -> Result<Box<dyn Controller>> {
        let dev = port.open()?;
        let mut desc = [0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let n = dev.get_report_descriptor(&mut desc).context("reading the report descriptor")?;
        let reports = Reports::parse(&desc[..n]).context("the lamp reports are incomplete")?;

        let mut b = [0u8; 64];
        b[0] = reports.attributes;
        ensure!(dev.get_feature_report(&mut b)? >= 23, "short attributes report");
        let count = u16_at(&b, 1) as usize;
        let (w, h) = (u32_at(&b, 3).max(1) as f32, u32_at(&b, 7).max(1) as f32);
        let kind = kind(u32_at(&b, 15));
        ensure!((1..=4096).contains(&count), "it reports {count} lights");

        let mut points = Vec::with_capacity(count);
        for i in 0..count as u16 {
            let [lo, hi] = i.to_le_bytes();
            dev.send_feature_report(&[reports.lamp_request, lo, hi])?;
            let mut b = [0u8; 64];
            b[0] = reports.lamp_response;
            ensure!(dev.get_feature_report(&mut b)? >= 15, "short lamp report");
            let at = |o, size: f32| (u32_at(&b, o) as f32 / size - 0.5).clamp(-0.5, 0.5);
            points.push([at(3, w), at(7, h)]);
        }
        // 0: the device stops playing its own effect and listens.
        dev.send_feature_report(&[reports.control, 0])?;

        let (vid, _) = port.id();
        let brand = BRANDS.iter().find(|b| b.vendors.contains(&vid)).map(|b| b.name.to_string());
        let info = DeviceInfo {
            id: key.clone(),
            name: port.product(),
            brand: brand.or(port.hid.manufacturer_string().map(Into::into)).unwrap_or_default(),
            kind,
            bus: Bus::Usb,
            firmware: version(port.hid.release_number()),
            leds: LedLayout::Points(points),
        };
        Ok(Box::new(Lamps { dev, reports, key, info: [info] }))
    }
}

struct Lamps {
    dev: HidDevice,
    reports: Reports,
    key: String,
    info: [DeviceInfo; 1],
}

fn multi_update(report: u8, first: usize, colors: &[Rgb], last: bool) -> [u8; 51] {
    let mut b = [0u8; 51];
    (b[0], b[1], b[2]) = (report, colors.len() as u8, last as u8);
    for (i, c) in colors.iter().enumerate() {
        b[3 + i * 2..5 + i * 2].copy_from_slice(&((first + i) as u16).to_le_bytes());
        b[19 + i * 4..23 + i * 4].copy_from_slice(&[c.0, c.1, c.2, 0xFF]);
    }
    b
}

impl Controller for Lamps {
    fn key(&self) -> &str {
        &self.key
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.info
    }

    fn write(&mut self, _: usize, colors: &[Rgb]) -> Result<()> {
        let n = colors.len().div_ceil(PER_REPORT);
        for (i, part) in colors.chunks(PER_REPORT).enumerate() {
            self.dev.send_feature_report(&multi_update(self.reports.multi, i * PER_REPORT, part, i + 1 == n))?;
        }
        Ok(())
    }
}

impl Drop for Lamps {
    /// Hands the lights back to the device's own effect.
    fn drop(&mut self) {
        let _ = self.dev.send_feature_report(&[self.reports.control, 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_numbers_come_from_the_descriptor() {
        for before in [true, false] {
            let mut d = vec![0x05, 0x59, 0x09, 0x01, 0xA1, 0x01];
            for (usage, id) in [(0x02, 1), (0x20, 2), (0x22, 3), (0x50, 4), (0x60, 5), (0x70, 6)] {
                if before {
                    d.extend([0x85, id, 0x09, usage, 0xA1, 0x02]);
                } else {
                    d.extend([0x09, usage, 0xA1, 0x02, 0x85, id]);
                }
                d.extend([0x09, 0x03, 0xB1, 0x03, 0xC0]);
            }
            d.push(0xC0);
            let r = Reports::parse(&d).unwrap();
            assert_eq!(r, Reports { attributes: 1, lamp_request: 2, lamp_response: 3, multi: 4, control: 6 });
        }
    }

    #[test]
    fn update_layout() {
        let b = multi_update(4, 256, &[Rgb(1, 2, 3), Rgb(4, 5, 6)], true);
        assert_eq!(b[..7], [4, 2, 1, 0, 1, 1, 1]);
        assert_eq!(b[19..27], [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
