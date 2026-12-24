//! Drives everything a running OpenRGB can reach, over its SDK server on this computer.
//!
//! This is what covers memory and graphics cards: they sit on internal buses that need a signed
//! kernel driver, which OpenRGB already ships.

use std::{
    collections::HashSet,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use aurex_core::{Backend, Bus, Controller, DeviceInfo, Found, Kind, LedLayout, Rgb};

const KEY: &str = "openrgb";
const PORT: u16 = 6742;
const PROTOCOL: u32 = 4;
const COUNT: u32 = 0;
const DATA: u32 = 1;
const VERSION: u32 = 40;
const NAME: u32 = 50;
const LIST_CHANGED: u32 = 100;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;

#[derive(Default)]
pub struct OpenRgbBackend {
    /// Sat out after a fault, so a broken server isn't asked every few seconds.
    skip: u32,
}

impl Backend for OpenRgbBackend {
    fn id(&self) -> &'static str {
        "openrgb"
    }

    fn scan(&mut self, open: &HashSet<String>) -> Vec<Found> {
        if open.contains(KEY) {
            return vec![];
        }
        if self.skip > 0 {
            self.skip -= 1;
            return vec![];
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], PORT));
        let Ok(tcp) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else { return vec![] };
        // The board is already driven directly; two programs writing to it would flicker.
        let aura = open.iter().any(|k| k.starts_with("usb:0b05"));
        match Session::open(tcp, aura) {
            Ok(s) => vec![Found::Controller(Box::new(s))],
            Err(e) => {
                log::warn!("OpenRGB: {e:#}");
                self.skip = 6;
                vec![]
            }
        }
    }
}

struct Session {
    tcp: TcpStream,
    devices: Vec<DeviceInfo>,
    /// OpenRGB's number for each device, and whether it is under our control yet.
    remote: Vec<(u32, bool)>,
}

fn header(dev: u32, id: u32, len: usize) -> Vec<u8> {
    let mut b = b"ORGB".to_vec();
    for v in [dev, id, len as u32] {
        b.extend(v.to_le_bytes());
    }
    b
}

fn send(tcp: &mut TcpStream, dev: u32, id: u32, body: &[u8]) -> Result<()> {
    let mut b = header(dev, id, body.len());
    b.extend(body);
    tcp.write_all(&b)?;
    Ok(())
}

fn receive(tcp: &mut TcpStream) -> Result<(u32, Vec<u8>)> {
    let mut h = [0; 16];
    tcp.read_exact(&mut h)?;
    ensure!(&h[..4] == b"ORGB", "that is not an OpenRGB server");
    let at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let len = at(12) as usize;
    ensure!(len < 16 << 20, "oversized reply");
    let mut body = vec![0; len];
    tcp.read_exact(&mut body)?;
    Ok((at(8), body))
}

fn wait_for(tcp: &mut TcpStream, id: u32) -> Result<Vec<u8>> {
    for _ in 0..32 {
        let (got, body) = receive(tcp)?;
        if got == id {
            return Ok(body);
        }
    }
    bail!("no reply to request {id}")
}

fn first_u32(b: &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(b.get(..4).context("short reply")?.try_into()?))
}

impl Session {
    fn open(mut tcp: TcpStream, skip_asus_board: bool) -> Result<Session> {
        tcp.set_read_timeout(Some(Duration::from_secs(3)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(2)))?;
        tcp.set_nodelay(true)?;
        send(&mut tcp, 0, NAME, b"Aurex\0")?;
        send(&mut tcp, 0, VERSION, &PROTOCOL.to_le_bytes())?;
        // The oldest servers don't answer the version question at all.
        let version = first_u32(&wait_for(&mut tcp, VERSION).context("this OpenRGB is too old")?)?.min(PROTOCOL);
        send(&mut tcp, 0, COUNT, &[])?;
        let count = first_u32(&wait_for(&mut tcp, COUNT)?)?;
        let (mut devices, mut remote) = (vec![], vec![]);
        for i in 0..count.min(256) {
            send(&mut tcp, i, DATA, &version.to_le_bytes())?;
            let body = wait_for(&mut tcp, DATA)?;
            let mut d = describe(&body, version).with_context(|| format!("device {i}"))?;
            let empty = matches!(&d.leds, LedLayout::Points(p) if p.is_empty()) || d.leds == LedLayout::Line(0);
            if empty || (skip_asus_board && d.kind == Kind::Board && d.brand.eq_ignore_ascii_case("asus")) {
                continue;
            }
            let twins = devices.iter().filter(|o: &&DeviceInfo| o.id == d.id || o.id.starts_with(&format!("{}#", d.id))).count();
            if twins > 0 {
                d.id = format!("{}#{}", d.id, twins + 1);
            }
            devices.push(d);
            remote.push((i, false));
        }
        tcp.set_nonblocking(true)?;
        Ok(Session { tcp, devices, remote })
    }

    /// True if OpenRGB announced that its device list changed.
    fn list_changed(&mut self) -> Result<bool> {
        let mut b = [0; 16];
        match self.tcp.peek(&mut b) {
            Ok(0) => bail!("OpenRGB was closed"),
            Ok(16) => Ok(b[8..12] == LIST_CHANGED.to_le_bytes()),
            Ok(_) => Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

impl Controller for Session {
    fn key(&self) -> &str {
        KEY
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn write(&mut self, device: usize, colors: &[Rgb]) -> Result<()> {
        ensure!(!self.list_changed()?, "its device list changed");
        self.tcp.set_nonblocking(false)?;
        let (id, ours) = &mut self.remote[device];
        if !*ours {
            send(&mut self.tcp, *id, CUSTOM_MODE, &[])?;
            *ours = true;
        }
        let mut b = Vec::with_capacity(6 + colors.len() * 4);
        b.extend((6 + colors.len() as u32 * 4).to_le_bytes());
        b.extend((colors.len() as u16).to_le_bytes());
        b.extend(colors.iter().flat_map(|c| [c.0, c.1, c.2, 0]));
        send(&mut self.tcp, *id, UPDATE_LEDS, &b)?;
        self.tcp.set_nonblocking(true)?;
        Ok(())
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.0.len() >= n, "the description ends early");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?) as usize)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn text(&mut self) -> Result<String> {
        let n = self.u16()?;
        Ok(String::from_utf8_lossy(self.take(n)?).trim_matches(['\0', ' ']).to_string())
    }
}

fn kind(k: u32) -> Kind {
    match k {
        0 => Kind::Board,
        1 => Kind::Memory,
        2 => Kind::Gpu,
        3 | 15 => Kind::Fans,
        4 => Kind::Strip,
        5 | 18 | 19 => Kind::Keyboard,
        6 => Kind::Mouse,
        7 => Kind::Mousepad,
        8 | 9 => Kind::Headset,
        _ => Kind::Other,
    }
}

fn describe(body: &[u8], version: u32) -> Result<DeviceInfo> {
    let mut r = Reader(body);
    r.u32()?; // length again
    let kind = kind(r.u32()?);
    let name = r.text()?;
    let brand = if version >= 1 { r.text()? } else { String::new() };
    r.text()?; // description
    let firmware = r.text()?;
    let serial = r.text()?;
    let location = r.text()?;
    let modes = r.u16()?;
    r.u32()?; // active mode
    for _ in 0..modes {
        r.text()?;
        // value, flags, speed range, [brightness range], color count range, speed, [brightness],
        // direction, color mode
        r.take(4 * if version >= 3 { 12 } else { 9 })?;
        let n = r.u16()?;
        r.take(n * 4)?;
    }
    let mut points = vec![];
    let mut has_map = false;
    for _ in 0..r.u16()? {
        r.text()?;
        r.take(12)?; // type, smallest and largest size
        let n = r.u32()? as usize;
        ensure!(n <= 65536, "a zone reports {n} lights");
        let from = points.len();
        points.extend((0..n).map(|i| [if n > 1 { i as f32 / (n - 1) as f32 - 0.5 } else { 0.0 }, 0.0]));
        if r.u16()? > 0 {
            let (h, w) = (r.u32()? as usize, r.u32()? as usize);
            ensure!(h.saturating_mul(w) <= 65536, "a zone map is {w} by {h}");
            for y in 0..h {
                for x in 0..w {
                    let led = r.u32()? as usize;
                    if led < n {
                        let part = |v: usize, max: usize| if max > 1 { v as f32 / (max - 1) as f32 - 0.5 } else { 0.0 };
                        points[from + led] = [part(x, w), part(y, h)];
                        has_map = true;
                    }
                }
            }
        }
        if version >= 4 {
            for _ in 0..r.u16()? {
                r.text()?;
                r.take(12)?;
            }
        }
    }
    let leds = r.u16()?;
    // Lights outside every zone exist on some devices; they still need a color in each update.
    points.resize(leds, [0.0, 0.0]);
    let place = if serial.is_empty() { &location } else { &serial };
    Ok(DeviceInfo {
        id: format!("openrgb:{name}:{place}"),
        brand: if brand.is_empty() { name.split(' ').next().unwrap_or("").to_string() } else { brand },
        name,
        kind,
        bus: Bus::Bridge,
        firmware,
        leds: if has_map { LedLayout::Points(points) } else { LedLayout::Line(leds) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    fn text(b: &mut Vec<u8>, s: &str) {
        b.extend((s.len() as u16 + 1).to_le_bytes());
        b.extend(s.as_bytes());
        b.push(0);
    }

    fn keyboard() -> Vec<u8> {
        let mut b = 0u32.to_le_bytes().to_vec();
        b.extend(5u32.to_le_bytes());
        for s in ["K1", "Razer", "desc", "1.2", "SER", "HID: x"] {
            text(&mut b, s);
        }
        b.extend(1u16.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        text(&mut b, "Direct");
        b.extend([0; 48]);
        b.extend(1u16.to_le_bytes());
        b.extend([9; 4]);
        b.extend(1u16.to_le_bytes()); // zones
        text(&mut b, "Keys");
        for v in [2u32, 3, 3, 3] {
            b.extend(v.to_le_bytes());
        }
        b.extend(24u16.to_le_bytes());
        for v in [2u32, 2, 0, 1, u32::MAX, 2] {
            b.extend(v.to_le_bytes());
        }
        b.extend(1u16.to_le_bytes());
        text(&mut b, "Seg");
        b.extend([0; 12]);
        b.extend(3u16.to_le_bytes()); // lights
        b
    }

    #[test]
    fn reads_a_keyboard_with_a_key_map() {
        let d = describe(&keyboard(), 4).unwrap();
        assert_eq!((d.name.as_str(), d.brand.as_str(), d.firmware.as_str(), d.kind), ("K1", "Razer", "1.2", Kind::Keyboard));
        assert_eq!(d.leds, LedLayout::Points(vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5]]));
    }

    #[test]
    fn a_cut_off_description_is_an_error_not_a_crash() {
        let b = keyboard();
        for n in 0..b.len() {
            assert!(describe(&b[..n], 4).is_err());
        }
    }

    #[test]
    fn talks_to_a_server_and_takes_control_once() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            assert_eq!(receive(&mut s).unwrap().0, NAME);
            assert_eq!(receive(&mut s).unwrap().0, VERSION);
            send(&mut s, 0, VERSION, &5u32.to_le_bytes()).unwrap();
            assert_eq!(receive(&mut s).unwrap().0, COUNT);
            send(&mut s, 0, COUNT, &2u32.to_le_bytes()).unwrap();
            for _ in 0..2 {
                assert_eq!(receive(&mut s).unwrap(), (DATA, 4u32.to_le_bytes().to_vec()));
                send(&mut s, 0, DATA, &keyboard()).unwrap();
            }
            (0..3).map(|_| receive(&mut s).unwrap()).collect::<Vec<_>>()
        });
        let mut s = Session::open(TcpStream::connect(addr).unwrap(), false).unwrap();
        assert_eq!(s.devices.len(), 2);
        assert_ne!(s.devices[0].id, s.devices[1].id, "identical devices need different ids");
        s.write(0, &[Rgb(1, 2, 3)]).unwrap();
        s.write(0, &[Rgb(4, 5, 6)]).unwrap();
        let got = server.join().unwrap();
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [CUSTOM_MODE, UPDATE_LEDS, UPDATE_LEDS]);
        assert_eq!(got[1].1, [10, 0, 0, 0, 1, 0, 1, 2, 3, 0]);
        thread::sleep(Duration::from_millis(50));
        assert!(s.write(0, &[Rgb(0, 0, 0)]).is_err(), "a closed server is noticed");
    }
}
