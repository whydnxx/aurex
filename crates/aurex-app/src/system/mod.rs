//! Everything that differs between operating systems, behind one small interface.
//!
//! A new platform adds a file with the same functions as `other.rs`, which does nothing.

use aurex_core::profile::Now;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
use other as os;

pub use os::{
    OnePerUser, autostart, close, held_keys, now, open_apps, own_folder, sees_sleep, set_autostart, started_at_sign_in, stop_service, version,
};

/// A program with a window, offered when making a rule.
#[derive(Clone, PartialEq, Debug)]
pub struct OpenApp {
    pub exe: String,
    pub title: String,
}

/// Another lighting program that would write to the same devices.
#[derive(Clone, Debug, PartialEq)]
pub struct Rival {
    pub name: &'static str,
    /// Empty if it drives every brand.
    pub brand: &'static str,
    pub exe: &'static str,
    /// Its name as a Windows service, if it is one and so has no window or icon to quit.
    pub service: Option<&'static str>,
}

const RIVALS: [Rival; 12] = [
    Rival { name: "Corsair iCUE", brand: "Corsair", exe: "icue.exe", service: None },
    Rival { name: "ASUS Aura (Armoury Crate)", brand: "ASUS", exe: "lightingservice.exe", service: Some("LightingService") },
    Rival { name: "Razer Synapse", brand: "Razer", exe: "razerappengine.exe", service: None },
    Rival { name: "Razer Synapse", brand: "Razer", exe: "razer synapse 3.exe", service: None },
    Rival { name: "Logitech G HUB", brand: "Logitech", exe: "lghub.exe", service: None },
    Rival { name: "NZXT CAM", brand: "NZXT", exe: "nzxt cam.exe", service: None },
    Rival { name: "SteelSeries GG", brand: "SteelSeries", exe: "steelseriesgg.exe", service: None },
    Rival { name: "MSI Mystic Light", brand: "MSI", exe: "ledkeeper2.exe", service: None },
    Rival { name: "L-Connect", brand: "Lian Li", exe: "l-connect 3.exe", service: None },
    Rival { name: "HyperX NGENUITY", brand: "HyperX", exe: "ngenuity2.exe", service: None },
    Rival { name: "RGB Fusion", brand: "Gigabyte", exe: "rgbfusion.exe", service: None },
    Rival { name: "SignalRGB", brand: "", exe: "signalrgb.exe", service: None },
];

/// Lighting programs that are running and touch one of these brands.
pub fn rivals(now: &Now, brands: &[String]) -> Vec<Rival> {
    let mut out: Vec<Rival> = vec![];
    for r in &RIVALS {
        let ours = r.brand.is_empty() || brands.iter().any(|b| b.eq_ignore_ascii_case(r.brand));
        if ours && !brands.is_empty() && now.apps.iter().any(|a| a == r.exe) && !out.iter().any(|o| o.name == r.name) {
            out.push(r.clone());
        }
    }
    out
}

/// A key's place on the keyboard, 0..=1 each way, for the key press effect.
pub fn key_place(vk: u8) -> Option<[f32; 2]> {
    const ROWS: [(&[u8], f32); 6] = [
        (&[0x1B, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B, 0x2C, 0x2E], 0.0),
        (&[0xC0, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xBD, 0xBB, 0x08, 0x24], 0.0),
        (&[0x09, 0x51, 0x57, 0x45, 0x52, 0x54, 0x59, 0x55, 0x49, 0x4F, 0x50, 0xDB, 0xDD, 0xDC, 0x21], 0.4),
        (&[0x14, 0x41, 0x53, 0x44, 0x46, 0x47, 0x48, 0x4A, 0x4B, 0x4C, 0xBA, 0xDE, 0x0D, 0x22], 0.7),
        (&[0xA0, 0x5A, 0x58, 0x43, 0x56, 0x42, 0x4E, 0x4D, 0xBC, 0xBE, 0xBF, 0xA1, 0x26, 0x23], 1.0),
        (&[0xA2, 0x5B, 0xA4, 0x20, 0xA5, 0x5D, 0xA3, 0x25, 0x28, 0x27], 0.0),
    ];
    // The space bar throws the last row off the grid, so it has its own places.
    const LAST: [f32; 10] = [0.0, 1.2, 2.5, 6.0, 9.6, 10.6, 11.4, 12.2, 13.2, 14.0];
    ROWS.iter().enumerate().find_map(|(y, (keys, shift))| {
        let x = keys.iter().position(|&k| k == vk)?;
        let x = if y == 5 { LAST[x] } else { (x as f32 + shift).min(14.0) };
        Some([x / 14.0, y as f32 / 5.0])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_roughly_where_they_are() {
        let at = |k| key_place(k).unwrap();
        assert!(at(b'A')[0] < at(b'L')[0]);
        assert!(at(b'Q')[1] < at(b'Z')[1]);
        assert!((at(0x20)[0] - 0.43).abs() < 0.05);
        assert!((0..=255u8).filter_map(key_place).flatten().all(|v| (0.0..=1.0).contains(&v)));
    }

    #[test]
    fn only_rivals_for_our_hardware_count() {
        let now = Now { apps: vec!["icue.exe".into(), "lightingservice.exe".into()], ..Now::default() };
        let names = |b: &[&str]| rivals(&now, &b.iter().map(|s| s.to_string()).collect::<Vec<_>>()).into_iter().map(|r| r.brand).collect::<Vec<_>>();
        assert_eq!(names(&["ASUS"]), ["ASUS"]);
        assert!(names(&[]).is_empty());
    }
}
