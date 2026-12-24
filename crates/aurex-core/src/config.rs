//! What Aurex remembers. One JSON file, written atomically.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    desk::Placement,
    device::Kind,
    effect::Layer,
    profile::{Profile, Rule},
};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub autostart: bool,
    pub keep_in_tray: bool,
    pub off_when_locked: bool,
    pub off_when_asleep: bool,
    pub fps: u32,
    pub sharp_preview: bool,
    pub light_theme: bool,
    /// Drive more hardware through a running OpenRGB.
    pub openrgb: bool,
    pub samples: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autostart: false,
            keep_in_tray: true,
            off_when_locked: true,
            off_when_asleep: true,
            fps: 60,
            sharp_preview: true,
            light_theme: false,
            openrgb: true,
            samples: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    /// Red, green, blue and brightness, in percent.
    pub trim: [u8; 4],
    pub off: bool,
    /// For chains whose length the hardware can't report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leds: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Placement>,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self { trim: [100; 4], off: false, leds: None, kind: None, place: None }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub profiles: Vec<Profile>,
    /// The profile in use.
    pub current: String,
    /// What is playing: the current profile plus any unsaved edits.
    pub layers: Vec<Layer>,
    pub dirty: bool,
    pub rules: Vec<Rule>,
    pub on: bool,
    pub master: u8,
    /// Brightness of the room in the preview.
    pub room: u8,
    pub devices: BTreeMap<String, DeviceSettings>,
    /// Which device lies on which on the layout, top first. Devices that are not in it go by size.
    pub stack: Vec<String>,
    pub packs_off: BTreeSet<String>,
    pub settings: Settings,
    pub setup_done: bool,
}

impl Default for Config {
    fn default() -> Self {
        let profiles = Profile::starters();
        Self {
            current: profiles[0].id.clone(),
            layers: profiles[0].layers.clone(),
            profiles,
            dirty: false,
            rules: vec![],
            on: true,
            master: 100,
            room: 42,
            devices: BTreeMap::new(),
            stack: vec![],
            packs_off: BTreeSet::new(),
            settings: Settings::default(),
            setup_done: false,
        }
    }
}

impl Config {
    /// Repairs what a hand-edited file could break.
    fn checked(mut self) -> Self {
        if self.profiles.is_empty() {
            self.profiles = Profile::starters();
        }
        if !self.profiles.iter().any(|p| p.id == self.current) {
            self.current = self.profiles[0].id.clone();
            self.layers = self.profiles[0].layers.clone();
            self.dirty = false;
        }
        let ids: Vec<_> = self.profiles.iter().map(|p| p.id.clone()).collect();
        self.rules.retain(|r| ids.contains(&r.profile));
        self.master = self.master.min(100);
        self.room = self.room.min(100);
        self.settings.fps = if self.settings.fps <= 30 { 30 } else { 60 };
        self
    }

    /// Reads the file. A damaged one is kept beside it as `.damaged` and defaults are used.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    log::error!("could not read {}: {e}", path.display());
                }
                return Self::default();
            }
        };
        match serde_json::from_str::<Config>(&text) {
            Ok(c) => c.checked(),
            Err(e) => {
                log::error!("{} is damaged ({e}); starting fresh", path.display());
                let _ = fs::rename(path, path.with_extension("damaged"));
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp: PathBuf = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aurex-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d.join("config.json")
    }

    #[test]
    fn saves_and_loads() {
        let p = temp("roundtrip");
        let mut c = Config { master: 40, ..Config::default() };
        c.devices.insert("x".into(), DeviceSettings { leds: Some(12), ..Default::default() });
        c.save(&p).unwrap();
        c.save(&p).unwrap(); // replaces an existing file
        assert_eq!(Config::load(&p), c);
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn damaged_file_is_kept_aside() {
        let p = temp("damaged");
        fs::write(&p, "{ not json").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        assert!(p.with_extension("damaged").exists());
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn unknown_current_profile_falls_back() {
        let c = Config { current: "gone".into(), ..Config::default() }.checked();
        assert_eq!(c.current, "gold");
    }
}
