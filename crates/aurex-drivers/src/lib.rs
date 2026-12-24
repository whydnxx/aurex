//! Hardware support. Each way of reaching devices is a [`Backend`]; USB devices share one
//! backend, so the bus is listed once per scan and each [`UsbDriver`] only picks what it knows.

pub mod aura;
pub mod lamparray;
pub mod openrgb;
pub mod pack;
pub mod sample;
pub mod usb;

use std::path::PathBuf;

use aurex_core::Backend;

pub use usb::{BRANDS, Brand, UsbBackend, UsbDriver};

pub struct Options {
    /// Folder with the user's own device packs.
    pub packs: Option<PathBuf>,
    pub openrgb: bool,
    pub samples: bool,
}

pub fn backends(o: &Options) -> Vec<Box<dyn Backend>> {
    let packs = o.packs.as_deref().map(pack::load_dir).unwrap_or_default();
    let mut out: Vec<Box<dyn Backend>> = vec![];
    match UsbBackend::new(packs) {
        Ok(b) => out.push(Box::new(b)),
        Err(e) => log::error!("USB devices are unavailable: {e:#}"),
    }
    if o.openrgb {
        out.push(Box::new(openrgb::OpenRgbBackend::default()));
    }
    if o.samples {
        out.push(Box::new(sample::SampleBackend));
    }
    out
}
