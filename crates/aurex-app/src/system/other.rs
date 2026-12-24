//! Platforms without their own support yet: Aurex runs, minus what needs the system's help.

use std::path::PathBuf;

use aurex_core::profile::Now;

use super::OpenApp;

pub struct OnePerUser;

impl OnePerUser {
    pub fn claim(_show: impl Fn() + Send + 'static, _quit: impl Fn() + Send + 'static) -> Option<OnePerUser> {
        Some(OnePerUser)
    }
}

pub fn now() -> (Now, bool) {
    (Now::default(), false)
}

pub fn open_apps() -> Vec<OpenApp> {
    vec![]
}

pub fn stop_service(_name: &'static str) {}

pub fn close(_exe: &str) -> bool {
    false
}

pub fn set_autostart(_on: bool) -> anyhow::Result<()> {
    anyhow::bail!("not available on this system yet")
}

pub fn autostart() -> Option<bool> {
    None
}

pub fn started_at_sign_in() -> bool {
    false
}

pub fn own_folder() -> Option<PathBuf> {
    None
}

pub fn held_keys() -> Vec<u8> {
    vec![]
}

pub fn sees_sleep(_f: impl Fn(bool) + Send + Sync + 'static) {}

pub fn version() -> String {
    std::env::consts::OS.into()
}
