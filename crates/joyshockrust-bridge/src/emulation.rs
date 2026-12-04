//! The desktop's output switches for the running bridge.

use joyshockrust_config::profile::gyro::Options;
use joyshockrust_ipc::control::OutputTarget;

/// Which outputs the desktop has switched on or off for the running bridge.
#[derive(Clone, Copy)]
pub struct Emulation {
    /// Off pauses every output.
    pub master: bool,
    /// Overrides whether the profile's gyro mouse runs.
    pub gyro_override: Option<bool>,
}
impl Default for Emulation {
    fn default() -> Self {
        Self {
            master: true,
            gyro_override: None,
        }
    }
}
impl Emulation {
    pub fn gamepad(self, selected: bool) -> bool {
        self.master && selected
    }

    pub fn gyro(self, configured: Option<Options>) -> Option<Options> {
        if !self.master {
            return None;
        }
        match self.gyro_override {
            Some(true) => Some(configured.unwrap_or_default()),
            Some(false) => None,
            None => configured,
        }
    }

    pub fn changed(
        self,
        target: OutputTarget,
        enabled: bool,
        gamepad: bool,
    ) -> Option<(Self, bool)> {
        if !self.master && target != OutputTarget::Master {
            return None;
        }
        let (gamepad, gyro_override) = match target {
            OutputTarget::Gamepad => (enabled, self.gyro_override),
            OutputTarget::GyroMouse => (gamepad, Some(enabled)),
            OutputTarget::Both => (enabled, Some(enabled)),
            OutputTarget::Master => (gamepad, self.gyro_override),
        };
        let master = if target == OutputTarget::Master {
            enabled
        } else {
            self.master
        };
        Some((
            Self {
                master,
                gyro_override,
            },
            gamepad,
        ))
    }
}
