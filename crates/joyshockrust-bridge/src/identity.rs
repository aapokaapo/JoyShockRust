//! Which supported controller is connected and how.

use joyshockrust_input::{DeviceModel, Transport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub model: DeviceModel,
    pub transport: Transport,
}

impl Identity {
    /// `None` for a model JoyShockRust does not support.
    pub fn from_vid_pid(vendor: u16, product: u16, transport: Transport) -> Option<Self> {
        let model = DeviceModel::from_vid_pid(vendor, product);
        (!matches!(model, DeviceModel::Other { .. })).then_some(Self { model, transport })
    }

    pub fn model_name(self) -> &'static str {
        match self.model {
            DeviceModel::DualSense => "DualSense",
            DeviceModel::DualSenseEdge => "DualSense Edge",
            DeviceModel::Other { .. } => "unknown model",
        }
    }
}

pub fn transport_name(transport: Transport) -> &'static str {
    match transport {
        Transport::Usb => "wired",
        Transport::Bluetooth => "Bluetooth",
        Transport::Other => "unknown transport",
    }
}
