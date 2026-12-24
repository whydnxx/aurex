//! Icons, fonts and pictures, built into the program.

use std::borrow::Cow;

use anyhow::Result;
use gpui::{App, AssetSource, SharedString};

pub struct Assets;

include!(concat!(env!("OUT_DIR"), "/svgs.rs"));

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(SVGS.binary_search_by_key(&path, |s| s.0).ok().map(|i| Cow::Borrowed(SVGS[i].1)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(SVGS.iter().filter(|s| s.0.starts_with(path)).map(|s| s.0.into()).collect())
    }
}

macro_rules! font {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $name, ".ttf")).as_slice()
    };
}

pub fn load_fonts(cx: &App) -> Result<()> {
    let fonts = [
        font!("Barlow-Regular"),
        font!("Barlow-Medium"),
        font!("Barlow-SemiBold"),
        font!("BarlowSemiCondensed-Medium"),
        font!("BarlowSemiCondensed-SemiBold"),
        font!("ChakraPetch-Medium"),
        font!("ChakraPetch-SemiBold"),
    ];
    cx.text_system().add_fonts(fonts.map(|f| for_windows(f).into()).to_vec())
}

/// Two changes to a font that only matter to how Windows treats it.
fn for_windows(font: &[u8]) -> Vec<u8> {
    let mut font = font.to_vec();
    // "Semi Condensed" in a name is read as a width of the family Barlow, which then can't be
    // found by its full name. Without such words it is a family of its own.
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let (from, to) = (wide("Barlow Semi Condensed"), wide("Barlow Aurex Detailed"));
    let mut i = 0;
    while i + from.len() <= font.len() {
        if font[i..].starts_with(&from) {
            font[i..i + from.len()].copy_from_slice(&to);
        }
        i += 1;
    }
    // Snapping to whole pixels closes the gap under the dot of an i at our text size, so ask for
    // smoothing only. The table is a version, a count, and pairs of size and flags.
    let table = font[12..].chunks_exact(16).take(64).find(|t| t.starts_with(b"gasp"));
    if let Some(at) = table.map(|t| u32::from_be_bytes([t[8], t[9], t[10], t[11]]) as usize) {
        for k in 0..font[at + 3] as usize {
            font[at + 4 + k * 4 + 2..at + 4 + k * 4 + 4].copy_from_slice(&[0, 0x0A]);
        }
    }
    font
}

macro_rules! scene {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/scene/", $name)).as_slice()
    };
}

pub struct CamFiles {
    pub room: &'static [u8],
    pub ids: &'static [u8],
    /// Each holds nine grey pictures, three by three: the light of one zone each.
    pub zones: &'static [&'static [u8]],
}

pub static DESK: CamFiles = CamFiles {
    room: scene!("desk-room.jpg"),
    ids: scene!("desk-id.png"),
    zones: &[scene!("desk-0.jpg"), scene!("desk-1.jpg"), scene!("desk-2.jpg"), scene!("desk-3.jpg"), scene!("desk-4.jpg")],
};
pub static KEYBOARD: CamFiles =
    CamFiles { room: scene!("kb-room.jpg"), ids: scene!("kb-id.png"), zones: &[scene!("kb-0.jpg"), scene!("kb-1.jpg")] };
pub static CASE: CamFiles =
    CamFiles { room: scene!("pc-room.jpg"), ids: scene!("pc-id.png"), zones: &[scene!("pc-0.jpg"), scene!("pc-1.jpg")] };
