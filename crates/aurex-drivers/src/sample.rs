//! A made-up desk, for trying Aurex without lighting hardware.

use std::collections::HashSet;

use anyhow::Result;
use aurex_core::{Backend, Bus, Controller, DeviceInfo, Found, Kind, LedLayout, Rgb, desk::SCENE};

const KEY: &str = "sample";
const DEVICES: [(&str, &str, Kind); 7] = [
    ("BlackWidow V4 75%", "Razer", Kind::Keyboard),
    ("G502 X PLUS", "Logitech", Kind::Mouse),
    ("HUE 2 strip", "NZXT", Kind::Strip),
    ("UNI FAN SL120, 3 fans", "Lian Li", Kind::Fans),
    ("Vengeance RGB, 2 sticks", "Corsair", Kind::Memory),
    ("ROG Strix GeForce RTX", "ASUS", Kind::Gpu),
    ("MPG motherboard", "MSI", Kind::Board),
];

pub struct SampleBackend;

struct Samples(Vec<DeviceInfo>);

impl Backend for SampleBackend {
    fn id(&self) -> &'static str {
        KEY
    }

    fn scan(&mut self, open: &HashSet<String>) -> Vec<Found> {
        if open.contains(KEY) {
            return vec![];
        }
        let devices = DEVICES
            .iter()
            .map(|&(name, brand, kind)| {
                let n = SCENE.slots[kind as usize].len();
                let p = SCENE.places[kind as usize];
                let points = SCENE.slots[kind as usize].iter().map(|&i| {
                    let [u, v] = SCENE.leds[i].1;
                    [(u - p.x) / p.w.max(1e-5), (v - p.y) / p.h.max(1e-5)]
                });
                let leds = match kind {
                    Kind::Keyboard | Kind::Mouse => LedLayout::Points(points.collect()),
                    _ => LedLayout::Line(n),
                };
                DeviceInfo {
                    id: format!("sample:{}", kind.id()), name: name.into(), brand: brand.into(), kind,
                    bus: Bus::Virtual, firmware: String::new(), leds,
                }
            })
            .collect();
        vec![Found::Controller(Box::new(Samples(devices)))]
    }
}

impl Controller for Samples {
    fn key(&self) -> &str {
        KEY
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.0
    }

    fn write(&mut self, _: usize, _: &[Rgb]) -> Result<()> {
        Ok(())
    }
}
