//! The two things a program can ask of the driver, as `DeviceIoControl` requests.

use crate::{
    Error, Result,
    ene::{self, Stick},
    smbus::{Hardware, LightAddress},
};

/// Programs open `\\.\AurexMemoryLights`.
pub const NAME: &str = "AurexMemoryLights";
/// Goes up when a request changes, so programs notice a driver of another version.
pub const VERSION: u8 = 1;

/// A code in Windows' own format: an unlisted device, the buffered method, read and write access.
const fn code(function: u32) -> u32 {
    0x22 << 16 | 3 << 14 | function << 2
}

/// Looks for sticks. Answers [`FOUND_LEN`] bytes: version, number of sticks, and for each of eight
/// places the address and the number of lights, or zeros.
pub const FIND: u32 = code(0x801);
/// Lights one stick: its place in the answer to [`FIND`], then red, green, blue for each light.
pub const SHOW: u32 = code(0x802);

pub const MAX_STICKS: usize = 8;
pub const FOUND_LEN: usize = 2 + 2 * MAX_STICKS;

/// The driver's whole memory.
#[derive(Default)]
pub struct Lights {
    sticks: [Option<Stick>; MAX_STICKS],
}

impl Lights {
    pub const fn new() -> Self {
        Self { sticks: [None; MAX_STICKS] }
    }

    /// Answers a request. `buffer` holds `input` bytes from the program, and afterwards the answer,
    /// which may be up to `output` bytes. Gives the answer's length.
    pub fn handle(&mut self, hw: &mut impl Hardware, code: u32, buffer: &mut [u8], input: usize, output: usize) -> Result<usize> {
        match code {
            FIND => {
                let answer = buffer.get_mut(..output).and_then(|b| b.get_mut(..FOUND_LEN)).ok_or(Error::TooSmall)?;
                self.find(hw)?;
                self.describe(answer);
                Ok(FOUND_LEN)
            }
            SHOW => {
                let (&place, rgb) = buffer.get(..input).and_then(|b| b.split_first()).ok_or(Error::Invalid)?;
                let stick = self.sticks.get_mut(usize::from(place)).and_then(Option::as_mut).ok_or(Error::Invalid)?;
                stick.show(hw, rgb)?;
                Ok(0)
            }
            _ => Err(Error::Invalid),
        }
    }

    fn find(&mut self, hw: &mut impl Hardware) -> Result<()> {
        // Forgotten first, so a search that fails leaves nothing to write to.
        self.sticks = [None; MAX_STICKS];
        let mut found = [None; MAX_STICKS];
        let mut free = found.iter_mut();
        for at in LightAddress::all() {
            if let Some(stick) = ene::find(hw, at)?
                && let Some(place) = free.next()
            {
                *place = Some(stick);
            }
        }
        self.sticks = found;
        Ok(())
    }

    fn describe(&self, answer: &mut [u8]) {
        let sticks = self.sticks.iter().map(|s| s.as_ref().map_or([0; 2], |s| [s.address(), s.lights() as u8]));
        let count = self.sticks.iter().flatten().count() as u8;
        for (to, from) in answer.iter_mut().zip([VERSION, count].into_iter().chain(sticks.flatten())) {
            *to = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    fn ask(l: &mut Lights, hw: &mut Fake, code: u32, input: &[u8], output: usize) -> Result<Vec<u8>> {
        let mut b = input.to_vec();
        b.resize(input.len().max(output), 0);
        let n = l.handle(hw, code, &mut b, input.len(), output)?;
        assert!(n <= output);
        b.truncate(n);
        Ok(b)
    }

    #[test]
    fn finds_and_lights_both_sticks() {
        let (mut hw, mut l) = (Fake::sticks(&[0x71, 0x73]), Lights::new());
        let found = ask(&mut l, &mut hw, FIND, &[], 64).unwrap();
        assert_eq!(found[..8], [1, 2, 0x71, 8, 0x73, 8, 0, 0]);
        assert_eq!(found.len(), FOUND_LEN);
        let mut frame = vec![1];
        frame.extend([10, 20, 30].repeat(8));
        ask(&mut l, &mut hw, SHOW, &frame, 0).unwrap();
        assert_eq!(hw.registers[&(0x73, 0x8100)], 10);
        assert!(!hw.registers.contains_key(&(0x71, 0x8100)));
    }

    #[test]
    fn unknown_and_shared_controllers_are_left_alone() {
        let mut other = Fake::sticks(&[0x71]);
        other.name = *b"DIMM_LED-0103\0\0\0";
        for mut hw in [other, Fake::sticks(&[0x77]), Fake::sticks(&[])] {
            let mut l = Lights::new();
            assert_eq!(ask(&mut l, &mut hw, FIND, &[], FOUND_LEN).unwrap()[1], 0);
            assert_eq!(ask(&mut l, &mut hw, SHOW, &[0; 25], 0), Err(Error::Invalid));
            assert!(hw.registers.is_empty());
        }
    }

    #[test]
    fn nothing_is_lit_before_it_was_found() {
        let (mut hw, mut l) = (Fake::sticks(&[0x71]), Lights::new());
        assert_eq!(ask(&mut l, &mut hw, SHOW, &[0; 25], 0), Err(Error::Invalid));
        assert!(hw.wire.is_empty());
    }

    #[test]
    fn a_failed_search_forgets_the_sticks() {
        let (mut hw, mut l) = (Fake::sticks(&[0x71]), Lights::new());
        ask(&mut l, &mut hw, FIND, &[], FOUND_LEN).unwrap();
        hw.foreign_busy = true;
        assert_eq!(ask(&mut l, &mut hw, FIND, &[], FOUND_LEN), Err(Error::Busy));
        hw.foreign_busy = false;
        assert_eq!(ask(&mut l, &mut hw, SHOW, &[0; 25], 0), Err(Error::Invalid));
    }

    /// Every chip on the bus answers here, and the requests are nonsense. Whatever happens, only
    /// lights may be reached, and only their live colors may change.
    #[test]
    fn no_request_reaches_anything_but_lights() {
        let everyone: Vec<u8> = (0..=0x7F).collect();
        let (mut hw, mut l) = (Fake::sticks(&everyone), Lights::new());
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..20_000 {
            let code = match random() % 8 {
                0 if round % 50 == 0 => FIND,
                0 => random() as u32,
                1 => SHOW ^ 1 << (random() % 32),
                _ => SHOW,
            };
            let len = if random() % 2 == 0 { 25 } else { random() as usize % 300 };
            let mut input: Vec<u8> = (0..len).map(|_| random() as u8).collect();
            if let Some(first) = input.first_mut()
                && random() % 4 != 0
            {
                *first %= 9;
            }
            let _ = ask(&mut l, &mut hw, code, &input, random() as usize % 80);
        }
        assert!(hw.registers.len() > 100, "the test should have lit something");
        for w in &hw.wire {
            assert!((0x70..=0x77).contains(&w.address), "{w:x?}");
            assert_eq!(w.port, 0);
        }
        for (&(address, register), &value) in &hw.registers {
            assert!((0x70..=0x76).contains(&address));
            assert!((0x8100..0x8160).contains(&register) || [(0x8020, 1), (0x80A0, 1)].contains(&(register, value)));
        }
    }
}
