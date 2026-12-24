//! ASUS Aura motherboard controllers on USB.
//!
//! Colors go out in "direct" mode, which the controller keeps in memory only. The command that
//! writes to its flash is deliberately never sent, so a restart always brings back the lighting
//! set in the BIOS or by ASUS software.

use std::{thread::sleep, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use aurex_core::{Bus, Controller, DeviceInfo, Kind, LedLayout, Rgb};
use hidapi::HidDevice;

use crate::usb::{Port, UsbDriver};

const PIDS: [u16; 5] = [0x18F3, 0x1939, 0x19AF, 0x1AA6, 0x1BED];
const LEN: usize = 65;
const REPORT: u8 = 0xEC;
const PER_PACKET: usize = 20;
/// Lights a 5 V header can address.
const HEADER_MAX: usize = 120;
const HEADER_DEFAULT: usize = 30;

pub struct Aura;

impl UsbDriver for Aura {
    fn matches(&self, port: &Port) -> bool {
        let (vid, pid) = port.id();
        vid == 0x0B05 && PIDS.contains(&pid) && port.hid.usage_page() == 0xFF72 && port.hid.usage() == 0x00A1
    }

    fn open(&self, port: &Port, key: String) -> Result<Box<dyn Controller>> {
        let mut link = Link(port.open()?);
        let board = Board::read(&mut link)?;
        log::debug!("Aura controller: {board:?}");
        link.start(&board)?;
        Ok(Box::new(AuraController::new(link, board, key)))
    }
}

pub struct Link(HidDevice);

fn packet(body: &[u8]) -> [u8; LEN] {
    let mut p = [0; LEN];
    p[0] = REPORT;
    p[1..=body.len()].copy_from_slice(body);
    p
}

impl Link {
    pub fn new(d: HidDevice) -> Self {
        Link(d)
    }

    fn send(&self, body: &[u8]) -> Result<()> {
        self.0.write(&packet(body)).context("write failed")?;
        Ok(())
    }

    /// Sends a question and returns the reply, which starts with `reply`.
    fn ask(&self, body: &[u8], reply: u8) -> Result<[u8; LEN]> {
        let mut buf = [0; LEN];
        while self.0.read_timeout(&mut buf, 0)? > 0 {}
        self.send(body)?;
        for _ in 0..4 {
            if self.0.read_timeout(&mut buf, 500)? == 0 {
                bail!("no answer to command {:02X}", body[0]);
            }
            if buf[1] == reply {
                return Ok(buf);
            }
        }
        bail!("unexpected answer to command {:02X}", body[0])
    }

    fn start(&self, board: &Board) -> Result<()> {
        self.send(&[0x52, 0x53, 0x00, 0x01])?;
        let _ = self.0.read_timeout(&mut [0; LEN], 100);
        sleep(Duration::from_millis(50));
        for c in board.fixed.iter().map(|f| f.0).chain(board.headers.iter().copied()) {
            self.send(&[0x35, c, 0, 0, 0xFF])?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub firmware: String,
    /// Channel for effects, and number of lights on the board itself.
    pub fixed: Option<(u8, usize)>,
    /// Effect channel of each addressable header.
    pub headers: Vec<u8>,
}

impl Board {
    /// Asks what is there. This changes nothing on the controller.
    pub fn read(link: &mut Link) -> Result<Board> {
        let fw = link.ask(&[0x82], 0x02).context("reading the firmware version")?;
        let firmware = String::from_utf8_lossy(&fw[2..18]).trim_matches(['\0', ' ']).to_string();
        let r = link.ask(&[0xB0], 0x30).context("reading the board layout")?;
        let mut channels = vec![];
        for c in 0..16 {
            link.send(&[0x31, c])?;
            let Ok(r) = link.ask(&[0xB1], 0x31) else { break };
            if r[2] != c || r[3] == 0 {
                break;
            }
            channels.push((c, r[3]));
        }
        Ok(Self::from_tables(firmware, &r[4..64], &channels))
    }

    fn from_tables(firmware: String, table: &[u8], channels: &[(u8, u8)]) -> Board {
        let (argb, leds) = (table[0x02] as usize, table[0x1B] as usize);
        let mut fixed = channels.iter().find(|c| c.1 & 0xF0 == 0x10).map(|c| c.0);
        let mut headers: Vec<(u8, u8)> =
            channels.iter().filter(|c| c.1 & 0xF0 == 0x20).map(|c| (c.1 & 0x0F, c.0)).collect();
        headers.sort();
        let mut headers: Vec<u8> = headers.into_iter().map(|h| h.1).collect();
        // Older controllers don't answer the channel question; their order is fixed instead.
        if headers.len() != argb || (leds > 0 && fixed.is_none()) {
            if firmware.starts_with("AULA3-AR32") {
                (fixed, headers) = (Some(argb as u8), (0..argb as u8).collect());
            } else {
                (fixed, headers) = (Some(0), (1..=argb as u8).collect());
            }
        }
        Board { firmware, fixed: fixed.filter(|_| leds > 0).map(|c| (c, leds)), headers }
    }
}

/// One frame for one channel, split into as many packets as it takes.
fn direct(channel: u8, colors: &[Rgb]) -> Vec<[u8; LEN]> {
    let count = colors.len().div_ceil(PER_PACKET);
    colors
        .chunks(PER_PACKET)
        .enumerate()
        .map(|(i, part)| {
            let first = i * PER_PACKET;
            let mut ch = channel;
            if i + 1 == count {
                ch |= 0x80;
            }
            if first > 255 {
                ch |= 0x10;
            }
            let mut body = vec![0x40, ch, first as u8, part.len() as u8];
            body.extend(part.iter().flat_map(|c| [c.0, c.1, c.2]));
            packet(&body)
        })
        .collect()
}

struct AuraController {
    link: Link,
    key: String,
    devices: Vec<DeviceInfo>,
    /// Direct-mode channel of each device.
    channels: Vec<u8>,
}

impl AuraController {
    fn new(link: Link, board: Board, key: String) -> Self {
        let info = |suffix: &str, name: String, kind, leds| DeviceInfo {
            id: format!("{key}:{suffix}"),
            name,
            brand: "ASUS".into(),
            kind,
            bus: Bus::Usb,
            firmware: board.firmware.clone(),
            leds,
        };
        let (mut devices, mut channels) = (vec![], vec![]);
        if let Some((_, n)) = board.fixed {
            devices.push(info("board", "Aura motherboard".into(), Kind::Board, LedLayout::Line(n)));
            channels.push(0x04);
        }
        for i in 0..board.headers.len() {
            // Most builds have fans on the first header. The user can say otherwise.
            let kind = if i == 0 { Kind::Fans } else { Kind::Strip };
            let leds = LedLayout::Chain { default: HEADER_DEFAULT, max: HEADER_MAX };
            devices.push(info(&format!("header{}", i + 1), format!("ARGB header {}", i + 1), kind, leds));
            channels.push(i as u8);
        }
        Self { link, key, devices, channels }
    }
}

impl Controller for AuraController {
    fn key(&self) -> &str {
        &self.key
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn write(&mut self, device: usize, colors: &[Rgb]) -> Result<()> {
        ensure!(colors.len() <= HEADER_MAX, "too many lights for one channel");
        for p in direct(self.channels[device], colors) {
            self.link.0.write(&p).context("write failed")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_split_and_the_last_packet_is_marked() {
        let c: Vec<Rgb> = (0..45).map(|i| Rgb(i, 1, 2)).collect();
        let p = direct(1, &c);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0][..8], [0xEC, 0x40, 0x01, 0, 20, 0, 1, 2]);
        assert_eq!(p[1][..6], [0xEC, 0x40, 0x01, 20, 20, 20]);
        assert_eq!(p[2][..6], [0xEC, 0x40, 0x81, 40, 5, 40]);
        assert!(p[2][5 + 15..].iter().all(|&b| b == 0));
    }

    #[test]
    fn layout_from_channel_answers_or_the_old_fixed_order() {
        let mut t = [0u8; 60];
        (t[0x02], t[0x1B]) = (2, 3);
        let b = Board::from_tables("X".into(), &t, &[(0, 0x20), (1, 0x21), (2, 0x10)]);
        assert_eq!((b.fixed, b.headers), (Some((2, 3)), vec![0, 1]));
        let b = Board::from_tables("X".into(), &t, &[]);
        assert_eq!((b.fixed, b.headers), (Some((0, 3)), vec![1, 2]));
        let b = Board::from_tables("AULA3-AR32-0207".into(), &t, &[]);
        assert_eq!((b.fixed, b.headers), (Some((2, 3)), vec![0, 1]));
        t[0x1B] = 0;
        assert_eq!(Board::from_tables("X".into(), &t, &[]).fixed, None);
    }
}
