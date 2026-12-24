//! Colors of the interface. Gold means "selected" and nothing else has a color, so nothing
//! competes with the lights.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, rgb, rgba};

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub ground: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub field: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub quiet: Hsla,
    /// Gold that can be read as text on a panel.
    pub accent: Hsla,
    /// Gold behind dark text.
    pub gold: Hsla,
    pub fill: Hsla,
    pub glow: Hsla,
}

pub const INK: u32 = 0x161616;

pub fn theme() -> Theme {
    let c = |x: u32| -> Hsla { rgb(x).into() };
    if LIGHT.load(Ordering::Relaxed) {
        Theme {
            ground: c(0xb9b9b9), panel: c(0xd6d6d6), raised: c(0xe6e6e6), field: c(0xf3f3f3), line: c(0xa9a9a9),
            text: c(0x161616), quiet: c(0x4a4a4a), accent: c(0x7d5100), gold: c(0xE9B84E), fill: c(0xc4c4c4),
            glow: rgba(0xE9B84E99).into(),
        }
    } else {
        Theme {
            ground: c(0x0c0d0f), panel: c(0x17181b), raised: c(0x212327), field: c(0x101114), line: c(0x34373d),
            text: c(0xecedef), quiet: c(0xa3a7ae), accent: c(0xE9B84E), gold: c(0xE9B84E), fill: c(0x3b3f46),
            glow: rgba(0xE9B84E3D).into(),
        }
    }
}
