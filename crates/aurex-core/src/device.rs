//! What a piece of hardware is, and the two traits that make it work with Aurex.

use std::collections::HashSet;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::color::Rgb;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Keyboard,
    Mouse,
    Strip,
    Fans,
    Memory,
    Gpu,
    Board,
    Headset,
    Mousepad,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Keyboard, Kind::Mouse, Kind::Strip, Kind::Fans, Kind::Memory,
        Kind::Gpu, Kind::Board, Kind::Headset, Kind::Mousepad, Kind::Other,
    ];

    /// The matching object in the rendered desk, if it has one.
    pub fn slot(self) -> Option<usize> {
        (self as usize <= Kind::Board as usize).then_some(self as usize)
    }

    pub fn id(self) -> &'static str {
        match self {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
            Kind::Strip => "strip",
            Kind::Fans => "fans",
            Kind::Memory => "memory",
            Kind::Gpu => "gpu",
            Kind::Board => "board",
            Kind::Headset => "headset",
            Kind::Mousepad => "mousepad",
            Kind::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Keyboard => "Keyboard",
            Kind::Mouse => "Mouse",
            Kind::Strip => "Light strip",
            Kind::Fans => "Fans",
            Kind::Memory => "Memory",
            Kind::Gpu => "Graphics card",
            Kind::Board => "Motherboard",
            Kind::Headset => "Headset",
            Kind::Mousepad => "Mouse pad",
            Kind::Other => "Other lights",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Bus {
    Usb,
    SmBus,
    I2c,
    /// Reached through another program, such as OpenRGB.
    Bridge,
    Virtual,
}

impl Bus {
    pub fn label(self) -> &'static str {
        match self {
            Bus::Usb => "USB",
            Bus::SmBus => "SMBus",
            Bus::I2c => "I²C",
            Bus::Bridge => "OpenRGB",
            Bus::Virtual => "Sample",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum LedLayout {
    /// Each light's place within the device, -0.5..=0.5 each way.
    Points(Vec<[f32; 2]>),
    /// A run of lights in order, drawn along whatever shape the device's kind has.
    Line(usize),
    /// Like `Line`, but the hardware can't say how many lights are plugged in, so the user does.
    Chain { default: usize, max: usize },
}

#[derive(Clone, PartialEq, Debug)]
pub struct DeviceInfo {
    /// Stable across restarts and replugging. Settings and layers refer to it.
    pub id: String,
    pub name: String,
    pub brand: String,
    pub kind: Kind,
    pub bus: Bus,
    pub firmware: String,
    pub leds: LedLayout,
}

/// One open connection. It may carry several devices, like a motherboard and its headers.
///
/// Calls come from a thread of its own, so a slow device never holds up the others.
pub trait Controller: Send {
    /// Stable identity of the connection. Backends skip keys that are already open.
    fn key(&self) -> &str;
    fn devices(&self) -> &[DeviceInfo];
    /// Shows one frame. An error means the device is gone; it is closed and looked for again.
    fn write(&mut self, device: usize, colors: &[Rgb]) -> Result<()>;
}

pub enum Found {
    Controller(Box<dyn Controller>),
    /// Aurex recognises the hardware but has no way to drive it yet.
    Unsupported(DeviceInfo),
}

/// A way of finding hardware. This is the extension point for new manufacturers.
pub trait Backend: Send {
    fn id(&self) -> &'static str;
    /// Looks for hardware. `open` lists the controller keys already in use.
    fn scan(&mut self, open: &HashSet<String>) -> Vec<Found>;
}
