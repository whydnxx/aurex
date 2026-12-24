//! A controller and sticks that behave like the real ones, down to single registers.

use std::collections::HashMap;

use crate::{ene::MODEL, smbus::{Hardware, Reg}};

/// One transfer as other chips on the bus would see it.
#[derive(Debug)]
pub struct Wire {
    pub address: u8,
    pub port: u8,
}

#[derive(Default)]
pub struct Fake {
    /// Addresses that answer.
    pub at: Vec<u8>,
    pub name: [u8; 16],
    pub port: u8,
    pub port_changes: usize,
    pub locked: bool,
    pub lock_refused: bool,
    pub foreign_busy: bool,
    pub stuck: bool,
    pub waited: u32,
    pub wire: Vec<Wire>,
    /// Registers of the sticks that were changed.
    pub registers: HashMap<(u8, u16), u8>,
    chosen: HashMap<u8, u16>,
    host: [u8; 9],
}

impl Fake {
    pub fn sticks(at: &[u8]) -> Self {
        Self { at: at.to_vec(), name: MODEL, ..Default::default() }
    }

    fn start(&mut self, control: u8) {
        let [_, _, _, command, address, d0, d1, ..] = self.host;
        let (to, reading) = (address >> 1, address & 1 == 1);
        self.wire.push(Wire { address: to, port: self.port & 0x18 });
        if self.stuck {
            self.host[0] = 0x01;
            return;
        }
        if !self.at.contains(&to) {
            self.host[0] = 0x04;
            return;
        }
        self.host[0] = 0x02;
        let chosen = self.chosen.get(&to).copied().unwrap_or(0);
        match (control & 0x1C, reading, command) {
            (0x04, true, _) => self.host[5] = 0xFF,
            (0x08, true, 0xA0..=0xAF) => self.host[5] = command - 0xA0,
            (0x08, true, 0x81) => {
                self.host[5] = match chosen {
                    0x1000..0x1010 => self.name[usize::from(chosen - 0x1000)],
                    0x1C02 => 8,
                    r => self.registers.get(&(to, r)).copied().unwrap_or(0),
                }
            }
            (0x0C, false, 0x00) => drop(self.chosen.insert(to, u16::from_be_bytes([d0, d1]))),
            (0x08, false, 0x01) => drop(self.registers.insert((to, chosen), d0)),
            other => panic!("unexpected transfer {other:x?}"),
        }
    }
}

impl Hardware for Fake {
    fn read(&mut self, reg: Reg) -> u8 {
        match reg {
            Reg::Status if self.foreign_busy => 0x01,
            Reg::Lock => u8::from(self.locked) << 4,
            r => self.host[r as usize],
        }
    }

    fn write(&mut self, reg: Reg, value: u8) {
        match reg {
            // Writing a one clears it.
            Reg::Status => self.host[0] &= !value,
            Reg::Lock if value & 0x20 != 0 => self.locked = false,
            Reg::Lock => self.locked = value & 0x10 != 0 && !self.lock_refused,
            Reg::Control if value & 0x40 != 0 => {
                assert!(self.locked, "a transfer without the lock");
                self.start(value);
            }
            r => self.host[r as usize] = value,
        }
    }

    fn port(&mut self) -> u8 {
        self.port
    }

    fn set_port(&mut self, value: u8) {
        self.port_changes += 1;
        self.port = value;
    }

    fn pause(&mut self, microseconds: u32) {
        self.waited += microseconds;
    }
}
