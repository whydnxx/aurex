//! Finds USB lighting devices and hands them to the driver that knows them.

use std::collections::HashSet;

use anyhow::{Context, Result};
use aurex_core::{Backend, Bus, Controller, DeviceInfo, Found, Kind, LedLayout};
use hidapi::{HidApi, HidDevice};

use crate::{aura::Aura, lamparray::LampArray, pack::Pack};

/// One HID interface, as listed by the system.
pub struct Port<'a> {
    pub hid: &'a hidapi::DeviceInfo,
    api: &'a HidApi,
}

impl Port<'_> {
    pub fn id(&self) -> (u16, u16) {
        (self.hid.vendor_id(), self.hid.product_id())
    }

    pub fn open(&self) -> Result<HidDevice> {
        self.hid.open_device(self.api).context("could not open the device")
    }

    pub fn product(&self) -> String {
        self.hid.product_string().unwrap_or("").trim().to_string()
    }

    /// Identity that survives replugging into the same port, and any port if there is a serial.
    pub fn stable(&self) -> String {
        let (v, p) = self.id();
        match self.hid.serial_number().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => format!("{v:04x}:{p:04x}:{s}"),
            None => {
                let path = self.hid.path().to_string_lossy();
                format!("{v:04x}:{p:04x}:{:08x}", path.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193)))
            }
        }
    }
}

pub trait UsbDriver: Send {
    fn matches(&self, port: &Port) -> bool;
    /// `key` identifies the connection and is what the controller must report as its own.
    fn open(&self, port: &Port, key: String) -> Result<Box<dyn Controller>>;
}

/// A maker whose lighting devices Aurex can at least recognise.
pub struct Brand {
    pub name: &'static str,
    /// Logo file name, for the makers with one.
    pub logo: Option<&'static str>,
    pub vendors: &'static [u16],
    pub makes: &'static str,
    pub native: Option<&'static str>,
}

pub static BRANDS: [Brand; 10] = [
    Brand { name: "ASUS", logo: Some("asus"), vendors: &[0x0B05], makes: "Aura motherboards, graphics cards, keyboards", native: Some("Aura motherboards and their 5 V headers") },
    Brand { name: "Corsair", logo: Some("corsair"), vendors: &[0x1B1C], makes: "Memory, coolers, fans, keyboards, mice", native: None },
    Brand { name: "Gigabyte", logo: None, vendors: &[0x1044, 0x048D], makes: "RGB Fusion motherboards and graphics cards", native: None },
    Brand { name: "HyperX", logo: Some("hyperx"), vendors: &[0x0951, 0x03F0], makes: "Keyboards, mice, microphones", native: None },
    Brand { name: "Lian Li", logo: None, vendors: &[0x0CF2], makes: "UNI FAN controllers, Strimer cables", native: None },
    Brand { name: "Logitech", logo: Some("logitech"), vendors: &[0x046D], makes: "G series keyboards, mice, headsets", native: None },
    Brand { name: "MSI", logo: Some("msi"), vendors: &[0x1462, 0x0DB0], makes: "Mystic Light motherboards and graphics cards", native: None },
    Brand { name: "NZXT", logo: Some("nzxt"), vendors: &[0x1E71], makes: "HUE 2, Kraken, RGB & Fan Controller", native: None },
    Brand { name: "Razer", logo: Some("razer"), vendors: &[0x1532], makes: "Chroma keyboards, mice, headsets, mats", native: None },
    Brand { name: "SteelSeries", logo: Some("steelseries"), vendors: &[0x1038], makes: "Apex keyboards, Rival mice, mats", native: None },
];

/// A guess good enough for a list: the maker, and the kind from the product name and usage.
fn recognise(port: &Port) -> Option<DeviceInfo> {
    let (vid, pid) = port.id();
    let brand = BRANDS.iter().find(|b| b.vendors.contains(&vid))?;
    let product = port.product();
    let low = product.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    // These vendor ids belong to large companies whose other USB devices have no lights.
    let shared = matches!(vid, 0x03F0 | 0x0951 | 0x048D);
    if shared && !has(&["hyperx", "rgb", "fusion", "it8297", "it5702", "it5711"]) {
        return None;
    }
    if has(&["receiver", "webcam", "camera", "brio", "c920", "bluetooth", "wireless adapter"]) {
        return None;
    }
    let usage = (port.hid.usage_page(), port.hid.usage());
    let kind = if has(&["headset", "headphone", "cloud", "kraken 7", "blackshark", "arctis"]) {
        Kind::Headset
    } else if has(&["mat", "firefly", "goliathus", "polaris", "qck"]) {
        Kind::Mousepad
    } else if has(&["fan", "hue", "strimer", "lighting node", "commander", "kraken", "icue link"]) {
        Kind::Fans
    } else if has(&["keyboard", "blackwidow", "huntsman", "apex", "alloy", "k70", "k95", "ornata"]) || usage == (1, 6) {
        Kind::Keyboard
    } else if has(&["mouse", "deathadder", "viper", "basilisk", "rival", "aerox", "pulsefire"]) || usage == (1, 2) {
        Kind::Mouse
    } else if has(&["mystic", "aura", "fusion", "motherboard", "led controller"]) {
        Kind::Board
    } else {
        return None;
    };
    Some(DeviceInfo {
        id: format!("usb:{vid:04x}:{pid:04x}"),
        name: if product.is_empty() { format!("{} {}", brand.name, kind.label()) } else { product },
        brand: brand.name.into(),
        kind,
        bus: Bus::Usb,
        firmware: version(port.hid.release_number()),
        leds: LedLayout::Line(0),
    })
}

/// USB stores versions as binary-coded decimal.
pub fn version(bcd: u16) -> String {
    format!("{:x}.{:02x}", bcd >> 8, bcd & 0xFF)
}

pub struct UsbBackend {
    api: HidApi,
    drivers: Vec<Box<dyn UsbDriver>>,
    /// Reported once each, not on every scan.
    complained: HashSet<String>,
}

impl UsbBackend {
    pub fn new(packs: Vec<Pack>) -> Result<Self> {
        let mut drivers: Vec<Box<dyn UsbDriver>> = vec![];
        // The user's own packs come first, so they can replace a built-in driver.
        drivers.extend(packs.into_iter().map(|p| Box::new(p) as Box<dyn UsbDriver>));
        drivers.push(Box::new(Aura));
        drivers.push(Box::new(LampArray));
        Ok(Self { api: HidApi::new()?, drivers, complained: HashSet::new() })
    }

    pub fn ports(&self) -> impl Iterator<Item = Port<'_>> {
        self.api.device_list().map(|hid| Port { hid, api: &self.api })
    }
}

impl Backend for UsbBackend {
    fn id(&self) -> &'static str {
        "usb"
    }

    fn scan(&mut self, open: &HashSet<String>) -> Vec<Found> {
        if let Err(e) = self.api.refresh_devices() {
            log::warn!("could not list USB devices: {e}");
            return vec![];
        }
        let mut found = vec![];
        let mut driven: HashSet<(u16, u16)> = HashSet::new();
        let mut known: Vec<DeviceInfo> = vec![];
        let mut complaints = vec![];
        for port in self.ports() {
            if let Some(d) = self.drivers.iter().find(|d| d.matches(&port)) {
                let key = format!("usb:{}", port.stable());
                if open.contains(&key) {
                    driven.insert(port.id());
                    continue;
                }
                match d.open(&port, key.clone()) {
                    Ok(c) => {
                        driven.insert(port.id());
                        found.push(Found::Controller(c));
                    }
                    Err(e) => {
                        if !self.complained.contains(&key) {
                            log::warn!("{} ({key}): {e:#}", port.product());
                            complaints.push(key);
                        }
                        known.extend(recognise(&port));
                    }
                }
            } else if let Some(i) = recognise(&port) {
                known.push(i);
            }
        }
        self.complained.extend(complaints);
        // A device lists several interfaces. Show it once, and not at all if it is being driven.
        let mut seen: HashSet<String> = driven.iter().map(|(v, p)| format!("usb:{v:04x}:{p:04x}")).collect();
        known.retain(|i| seen.insert(i.id.clone()));
        found.extend(known.into_iter().map(Found::Unsupported));
        found
    }
}
