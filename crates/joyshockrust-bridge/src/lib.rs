//! Bridge logic that does not depend on the operating system.
//!
//! The Linux bridge owns hidraw, uinput, udev and sockets. This crate holds
//! what it computes from reports, profiles and commands: controller
//! identity, output selection, gamepad mapping, trigger and haptic output
//! encoding, calibration sampling and benchmark statistics.

pub mod adaptive_trigger;
pub mod benchmark;
pub mod calibration;
pub mod emulation;
pub mod gamepad;
pub mod haptics;
pub mod identity;
pub mod trigger_travel;

pub use identity::Identity;
