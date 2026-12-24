//! The SMBus controller in AMD chipsets (PCI 1022:790B), only as far as lights need it.

use crate::{Error, Result};

/// PCI identity: AMD, "FCH SMBus Controller", at bus 0, device 20, function 0.
pub const VENDOR: u16 = 0x1022;
pub const DEVICE: u16 = 0x790B;
/// From this revision on, the power management registers are in memory, where Linux reads them too.
pub const OLDEST: u8 = 0x51;
/// Where those registers are. Bytes 0 and 1 describe the bus, byte 2 picks one of its ports.
pub const PM: u64 = 0xFED8_0300;
/// The only place the controller's ports are expected. Anything else is left alone.
pub const BASE: u16 = 0x0B00;

const PORT_MASK: u8 = 0x18;

/// The controller's base from bytes 0 and 1 of [`PM`], if it is switched on where it belongs.
pub fn base(low: u8, high: u8) -> Option<u16> {
    let base = u16::from(high) << 8;
    (low & 0x10 != 0 && base == BASE).then_some(base)
}

pub fn supported(vendor: u16, device: u16, revision: u8) -> bool {
    vendor == VENDOR && device == DEVICE && (OLDEST..0xFF).contains(&revision)
}

/// An address where memory lights live. No other address can be put in one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LightAddress(u8);

impl LightAddress {
    pub const FIRST: u8 = 0x70;
    pub const LAST: u8 = 0x77;

    pub fn new(address: u8) -> Option<Self> {
        (Self::FIRST..=Self::LAST).contains(&address).then_some(Self(address))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (Self::FIRST..=Self::LAST).filter_map(Self::new)
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

/// Offsets of the controller's registers from its base.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Reg {
    Status = 0,
    Control = 2,
    Command = 3,
    Address = 4,
    Data0 = 5,
    Data1 = 6,
    Lock = 8,
}

/// What the driver supplies, and tests imitate.
pub trait Hardware {
    fn read(&mut self, reg: Reg) -> u8;
    fn write(&mut self, reg: Reg, value: u8);
    /// Byte 2 of [`PM`].
    fn port(&mut self) -> u8;
    fn set_port(&mut self, value: u8);
    fn pause(&mut self, microseconds: u32);
}

/// The few transfers that ENE controllers need.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transfer {
    ReadByte,
    ReadData { command: u8 },
    WriteData { command: u8, value: u8 },
    WriteWord { command: u8, value: u16 },
}

mod status {
    pub const BUSY: u8 = 0x01;
    pub const NO_ANSWER: u8 = 0x04;
    pub const COLLISION: u8 = 0x08;
    pub const FAILED: u8 = 0x10;
}
const START: u8 = 0x40;
const LOCK_TAKE: u8 = 0x10;
const LOCK_GIVE: u8 = 0x20;

/// Does one transfer. Gives what was read, or 0 for a write.
///
/// Programs must also hold the `Global\Access_SMBUS.HTP.Method` mutex, as hardware tools agreed to:
/// the lock used here is only between the processor and the firmware.
pub fn transfer(hw: &mut impl Hardware, at: LightAddress, what: Transfer) -> Result<u8> {
    take(hw)?;
    let result = with_port(hw, at, what);
    let lock = hw.read(Reg::Lock);
    hw.write(Reg::Lock, (lock & !LOCK_TAKE) | LOCK_GIVE);
    result
}

fn take(hw: &mut impl Hardware) -> Result<()> {
    for _ in 0..50 {
        let lock = hw.read(Reg::Lock);
        hw.write(Reg::Lock, lock | LOCK_TAKE);
        if hw.read(Reg::Lock) & LOCK_TAKE != 0 {
            return Ok(());
        }
        hw.pause(100);
    }
    Err(Error::Busy)
}

/// Memory is on port 0. Whatever was picked before comes back afterwards.
fn with_port(hw: &mut impl Hardware, at: LightAddress, what: Transfer) -> Result<u8> {
    // Someone else's transfer is still running: touch nothing, not even the port.
    if hw.read(Reg::Status) & status::BUSY != 0 {
        return Err(Error::Busy);
    }
    let before = hw.port();
    let moved = before & PORT_MASK != 0;
    if moved {
        hw.set_port(before & !PORT_MASK);
    }
    let result = run(hw, at, what);
    // After a timeout the transfer may still be on the wire. Switching the port then would send
    // the rest of it to other chips.
    if moved && result != Err(Error::Timeout) {
        hw.set_port(before);
    }
    result
}

fn clear(hw: &mut impl Hardware) -> u8 {
    let s = hw.read(Reg::Status);
    if s != 0 {
        hw.write(Reg::Status, s);
    }
    s
}

fn run(hw: &mut impl Hardware, at: LightAddress, what: Transfer) -> Result<u8> {
    clear(hw);
    if hw.read(Reg::Status) != 0 {
        return Err(Error::Busy);
    }
    let (kind, reading) = match what {
        Transfer::ReadByte => (0x04, true),
        Transfer::ReadData { .. } => (0x08, true),
        Transfer::WriteData { .. } => (0x08, false),
        Transfer::WriteWord { .. } => (0x0C, false),
    };
    hw.write(Reg::Address, at.get() << 1 | u8::from(reading));
    match what {
        Transfer::ReadByte => {}
        Transfer::ReadData { command } => hw.write(Reg::Command, command),
        Transfer::WriteData { command, value } => {
            hw.write(Reg::Command, command);
            hw.write(Reg::Data0, value);
        }
        Transfer::WriteWord { command, value } => {
            let [low, high] = value.to_le_bytes();
            hw.write(Reg::Command, command);
            hw.write(Reg::Data0, low);
            hw.write(Reg::Data1, high);
        }
    }
    hw.write(Reg::Control, kind);
    hw.write(Reg::Control, kind | START);

    // The busy bit takes a moment to appear, and the shortest transfer takes about this long.
    hw.pause(200);
    let mut left = 1250;
    while hw.read(Reg::Status) & status::BUSY != 0 {
        if left == 0 {
            return Err(Error::Timeout);
        }
        left -= 1;
        hw.pause(20);
    }
    let value = if reading { hw.read(Reg::Data0) } else { 0 };
    let s = clear(hw);
    if s & status::NO_ANSWER != 0 {
        Err(Error::NoAnswer)
    } else if s & (status::COLLISION | status::FAILED) != 0 {
        Err(Error::Bus)
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    #[test]
    fn only_light_addresses_exist() {
        for a in 0..=u8::MAX {
            assert_eq!(LightAddress::new(a).is_some(), (0x70..=0x77).contains(&a), "{a:#x}");
        }
        assert_eq!(LightAddress::all().count(), 8);
    }

    #[test]
    fn only_the_expected_controller_is_used() {
        assert!(supported(0x1022, 0x790B, 0x71));
        assert!(!supported(0x1022, 0x790B, 0x4A));
        assert!(!supported(0x8086, 0x790B, 0x71));
        assert!(!supported(0xFFFF, 0xFFFF, 0xFF));
        assert_eq!(base(0x10, 0x0B), Some(0x0B00));
        assert_eq!(base(0x00, 0x0B), None);
        assert_eq!(base(0x10, 0x0C), None);
        assert_eq!(base(0xFF, 0xFF), None);
    }

    #[test]
    fn port_and_lock_come_back() {
        let mut hw = Fake::sticks(&[0x71]);
        hw.port = 0xE8;
        let a = LightAddress::new(0x71).unwrap();
        assert_eq!(transfer(&mut hw, a, Transfer::ReadData { command: 0xA3 }), Ok(3));
        assert_eq!(transfer(&mut hw, LightAddress::new(0x72).unwrap(), Transfer::ReadByte), Err(Error::NoAnswer));
        assert_eq!(hw.port, 0xE8);
        assert!(!hw.locked);
        assert!(hw.wire.iter().all(|w| w.port == 0));
    }

    #[test]
    fn someone_elses_transfer_is_left_alone() {
        let mut hw = Fake::sticks(&[0x71]);
        hw.foreign_busy = true;
        hw.port = 0x08;
        assert_eq!(transfer(&mut hw, LightAddress::new(0x71).unwrap(), Transfer::ReadByte), Err(Error::Busy));
        assert_eq!((hw.port, hw.port_changes, hw.wire.len(), hw.locked), (0x08, 0, 0, false));
    }

    #[test]
    fn a_firmware_that_keeps_the_lock_is_respected() {
        let mut hw = Fake::sticks(&[0x71]);
        hw.lock_refused = true;
        assert_eq!(transfer(&mut hw, LightAddress::new(0x71).unwrap(), Transfer::ReadByte), Err(Error::Busy));
        assert!(hw.wire.is_empty());
    }

    #[test]
    fn a_stuck_transfer_ends_and_does_not_move_to_another_port() {
        let mut hw = Fake::sticks(&[0x71]);
        hw.stuck = true;
        hw.port = 0x08;
        assert_eq!(transfer(&mut hw, LightAddress::new(0x71).unwrap(), Transfer::ReadByte), Err(Error::Timeout));
        assert_eq!(hw.port, 0);
        assert!(hw.waited < 50_000, "waited {} us", hw.waited);
    }
}
