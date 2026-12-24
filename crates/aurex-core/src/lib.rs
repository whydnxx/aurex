//! Everything Aurex knows about light, without a window or an operating system.
//!
//! * [`effect`] turns a place and a moment into a color.
//! * [`device`] describes hardware and defines the traits a backend implements.
//! * [`desk`] puts devices on a plan, so one effect can cross all of them.
//! * [`engine`] runs the frame loop and talks to backends on its own threads.
//! * [`profile`] and [`config`] hold what is saved between runs.

pub mod color;
pub mod config;
pub mod desk;
pub mod device;
pub mod effect;
pub mod engine;
pub mod profile;

pub use color::{Color, Rgb, Stop};
pub use config::{Config, Settings};
pub use desk::{Desk, DeskDevice, Placement, Status};
pub use device::{Backend, Bus, Controller, DeviceInfo, Found, Kind, LedLayout};
pub use effect::{Blend, EFFECTS, Fx, Group, Inputs, KeyPress, Layer};
pub use engine::{Engine, Scene};
pub use profile::{Profile, Rule, When};
