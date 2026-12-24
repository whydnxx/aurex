//! ENE lighting controllers on memory sticks, the "Aura compatible" kind.

use crate::{
    Error, Result,
    smbus::{Hardware, LightAddress, Transfer, transfer},
};

/// Sticks that were not given an address of their own all answer here at once.
const SHARED: u8 = 0x77;
/// The one model this was tried on.
pub const MODEL: [u8; 16] = *b"AUDA0-E6K5-0101\0";
pub const MAX_LIGHTS: usize = 32;

const NAME: u16 = 0x1000;
const LIGHTS: u16 = 0x1C02;
const COLORS: u16 = 0x8100;
const COLORS_END: u16 = COLORS + 3 * MAX_LIGHTS as u16;
const DIRECT: u16 = 0x8020;
const APPLY: u16 = 0x80A0;

const PICK: u8 = 0x00;
const WRITE: u8 = 0x01;
const READ: u8 = 0x81;

/// Registers that may be changed, and to what. 0xAA in `APPLY` would save for good: never.
fn allowed(register: u16, value: u8) -> bool {
    match register {
        COLORS..COLORS_END => true,
        DIRECT => value <= 1,
        APPLY => value == 1,
        _ => false,
    }
}

fn pick(hw: &mut impl Hardware, at: LightAddress, register: u16) -> Result<()> {
    transfer(hw, at, Transfer::WriteWord { command: PICK, value: register.swap_bytes() }).map(drop)
}

fn get(hw: &mut impl Hardware, at: LightAddress, register: u16) -> Result<u8> {
    pick(hw, at, register)?;
    transfer(hw, at, Transfer::ReadData { command: READ })
}

fn set(hw: &mut impl Hardware, at: LightAddress, register: u16, value: u8) -> Result<()> {
    if !allowed(register, value) {
        return Err(Error::Invalid);
    }
    pick(hw, at, register)?;
    transfer(hw, at, Transfer::WriteData { command: WRITE, value }).map(drop)
}

/// Reads only, until something answers exactly like an ENE controller.
fn is_ene(hw: &mut impl Hardware, at: LightAddress) -> Result<bool> {
    match transfer(hw, at, Transfer::ReadByte) {
        Ok(_) => {}
        Err(Error::NoAnswer) => return Ok(false),
        Err(e) => return Err(e),
    }
    for i in 0..16 {
        match transfer(hw, at, Transfer::ReadData { command: 0xA0 + i }) {
            Ok(v) if v == i => {}
            Ok(_) | Err(Error::NoAnswer) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// One stick that may be lit. Only [`find`] makes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stick {
    at: LightAddress,
    lights: u8,
    /// What the controller has, in its own order. `None` until a whole frame got through.
    last: Option<[u8; 3 * MAX_LIGHTS]>,
}

impl Stick {
    pub fn address(&self) -> u8 {
        self.at.get()
    }

    pub fn lights(&self) -> usize {
        usize::from(self.lights)
    }

    /// Shows red, green, blue per light. Only what changed is sent. The same frame twice sends
    /// everything, in case the stick lost it while the computer slept.
    pub fn show(&mut self, hw: &mut impl Hardware, rgb: &[u8]) -> Result<()> {
        if rgb.len() != 3 * self.lights() {
            return Err(Error::Invalid);
        }
        // The controller takes red, blue, green.
        let mut next = [0; 3 * MAX_LIGHTS];
        for (to, &[red, green, blue]) in next.as_chunks_mut().0.iter_mut().zip(rgb.as_chunks().0) {
            *to = [red, blue, green];
        }
        // Taken out first: after an error nobody knows what the stick shows.
        let last = self.last.take().filter(|l| *l != next);
        for (i, (register, &value)) in (COLORS..COLORS_END).zip(&next).take(rgb.len()).enumerate() {
            if last.as_ref().and_then(|l| l.get(i)) != Some(&value) {
                set(hw, self.at, register, value)?;
            }
        }
        if last.is_none() {
            set(hw, self.at, DIRECT, 1)?;
            set(hw, self.at, APPLY, 1)?;
        }
        self.last = Some(next);
        Ok(())
    }
}

/// The stick at an address, if it is of the known model. Changes no color.
pub fn find(hw: &mut impl Hardware, at: LightAddress) -> Result<Option<Stick>> {
    if at.get() == SHARED || !is_ene(hw, at)? {
        return Ok(None);
    }
    for (register, expected) in (NAME..).zip(MODEL) {
        // The name may end early, and what follows it is not part of it.
        if get(hw, at, register)? != expected {
            return Ok(None);
        }
    }
    let lights = get(hw, at, LIGHTS)?;
    let known = (1..=MAX_LIGHTS).contains(&usize::from(lights));
    Ok(known.then_some(Stick { at, lights, last: None }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    #[test]
    fn nothing_is_ever_saved() {
        let mut hw = Fake::sticks(&[0x71]);
        let at = LightAddress::new(0x71).unwrap();
        for register in 0..=u16::MAX {
            for value in [0, 1, 2, 0xAA, 0xFF] {
                let fine = (0x8100..0x8160).contains(&register)
                    || register == 0x8020 && value <= 1
                    || register == 0x80A0 && value == 1;
                assert_eq!(allowed(register, value), fine, "{register:#x} {value:#x}");
                if !fine {
                    assert_eq!(set(&mut hw, at, register, value), Err(Error::Invalid));
                }
            }
        }
        assert!(hw.wire.is_empty());
    }

    #[test]
    fn finding_changes_no_register() {
        let mut hw = Fake::sticks(&[0x71]);
        let s = find(&mut hw, LightAddress::new(0x71).unwrap()).unwrap().unwrap();
        assert_eq!((s.address(), s.lights()), (0x71, 8));
        assert!(hw.registers.is_empty());
    }

    #[test]
    fn sends_red_blue_green_and_then_only_changes() {
        let mut hw = Fake::sticks(&[0x71]);
        let mut s = find(&mut hw, LightAddress::new(0x71).unwrap()).unwrap().unwrap();
        let mut frame = [1, 2, 3].repeat(8);
        s.show(&mut hw, &frame).unwrap();
        assert_eq!([0, 1, 2].map(|i| hw.registers[&(0x71, 0x8100 + i)]), [1, 3, 2]);
        assert_eq!((hw.registers[&(0x71, 0x8020)], hw.registers[&(0x71, 0x80A0)]), (1, 1));
        assert_eq!(hw.registers.len(), 26);

        hw.wire.clear();
        frame[4] = 9;
        s.show(&mut hw, &frame).unwrap();
        assert_eq!(hw.wire.len(), 2);
        assert_eq!(hw.registers[&(0x71, 0x8105)], 9);

        hw.wire.clear();
        s.show(&mut hw, &frame).unwrap();
        assert_eq!(hw.wire.len(), 2 * 26);
    }

    #[test]
    fn after_an_error_everything_is_sent_again() {
        let mut hw = Fake::sticks(&[0x71]);
        let mut s = find(&mut hw, LightAddress::new(0x71).unwrap()).unwrap().unwrap();
        s.show(&mut hw, &[5; 24]).unwrap();
        hw.at.clear();
        assert_eq!(s.show(&mut hw, &[6; 24]), Err(Error::NoAnswer));
        hw.at.push(0x71);
        hw.wire.clear();
        s.show(&mut hw, &[6; 24]).unwrap();
        assert_eq!(hw.wire.len(), 2 * 26);
    }
}
