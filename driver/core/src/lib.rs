//! What the driver may do, and nothing else.
//!
//! Memory sticks share one bus with the chips that hold their settings (SPD, 0x50-0x57) and make
//! their power (0x48-0x4F). A stray write there can keep a computer from starting. So the driver
//! offers no bus access at all: a program can ask which sticks have lights and hand over colors.
//! Three layers keep it that way, from the outside in:
//!
//! 1. [`request`] knows two requests, "find" and "show". Neither carries an address or a register.
//! 2. [`ene`] writes only the registers for live colors, never the one that saves them for good.
//! 3. [`smbus`] can only be given a [`smbus::LightAddress`], which can't hold another address.
#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), forbid(unsafe_code))]

pub mod ene;
pub mod request;
pub mod security;
pub mod smbus;

#[cfg(test)]
mod fake;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// The request makes no sense.
    Invalid,
    /// The answer doesn't fit.
    TooSmall,
    /// Another program or the firmware is using the bus. Trying again later is fine.
    Busy,
    /// Nothing answered at the address.
    NoAnswer,
    /// The transfer went wrong on the wire.
    Bus,
    /// The transfer did not end in time.
    Timeout,
}

pub type Result<T> = core::result::Result<T, Error>;
