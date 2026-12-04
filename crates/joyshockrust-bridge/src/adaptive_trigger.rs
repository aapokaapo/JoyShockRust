//! DualSense adaptive trigger effects and their output reports.

use joyshockrust_core::trigger::TriggerSide;
use joyshockrust_input::Transport;
use joyshockrust_ipc::control::ResistancePreview;

pub use joyshockrust_config::profile::AdaptiveTriggerEffect as Effect;

/// The 11 trigger effect bytes of a DualSense output report.
pub fn encode_effect(effect: Effect) -> [u8; 11] {
    let mut data = [0; 11];
    match effect {
        Effect::Off => data[0] = 0x05,
        Effect::Resistance { start, strength } => {
            data[0] = 0x21;
            let active = 0x03ff_u16 & (u16::MAX << start);
            let forces = (start..10).fold(0_u32, |bits, zone| {
                bits | (u32::from(strength - 1) << (3 * zone))
            });
            data[1..3].copy_from_slice(&active.to_le_bytes());
            data[3..7].copy_from_slice(&forces.to_le_bytes());
        }
    }
    data
}
#[derive(Clone, Copy)]
pub enum Preview {
    Set { side: usize, effect: Effect },
    Reset,
}

impl From<ResistancePreview> for Preview {
    fn from(preview: ResistancePreview) -> Self {
        match preview {
            ResistancePreview::Reset => Self::Reset,
            ResistancePreview::Set {
                side,
                start,
                strength,
            } => {
                let effect = if strength == 0 {
                    Effect::Off
                } else {
                    Effect::Resistance { start, strength }
                };
                Self::Set {
                    side: usize::from(side == TriggerSide::Right),
                    effect,
                }
            }
        }
    }
}

/// A DualSense output report that updates only the given trigger effects.
/// Returns the buffer and the length to write for this transport.
pub fn output_report(
    transport: Transport,
    sequence: u8,
    [left, right]: [Option<Effect>; 2],
) -> ([u8; 78], usize) {
    let mut bytes = [0; 78];
    let (offset, len) = if transport == Transport::Bluetooth {
        bytes[..3].copy_from_slice(&[0x31, (sequence & 0x0f) << 4, 0x10]);
        (3, 78)
    } else {
        bytes[0] = 0x02;
        (1, 63)
    };
    // Only set the valid bits for the actuators being updated.
    if let Some(right) = right {
        bytes[offset] |= 0x04;
        bytes[offset + 10..offset + 21].copy_from_slice(&encode_effect(right));
    }
    if let Some(left) = left {
        bytes[offset] |= 0x08;
        bytes[offset + 21..offset + 32].copy_from_slice(&encode_effect(left));
    }
    if transport == Transport::Bluetooth {
        let crc = joyshockrust_input::bluetooth_crc32(0xa2, &bytes[..74]);
        bytes[74..].copy_from_slice(&crc.to_le_bytes());
    }
    (bytes, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_reports_enable_only_triggers_and_encode_usb_and_bluetooth() {
        let effects = [
            Some(Effect::Resistance {
                start: 8,
                strength: 8,
            }),
            Some(Effect::Off),
        ];
        let (usb, len) = output_report(Transport::Usb, 0, effects);
        assert_eq!(len, 63);
        assert_eq!(&usb[..5], &[2, 12, 0, 0, 0]);
        assert_eq!(&usb[11..22], &[5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&usb[22..33], &[0x21, 0, 3, 0, 0, 0, 0x3f, 0, 0, 0, 0]);
        let (bt, len) = output_report(Transport::Bluetooth, 15, effects);
        assert_eq!(len, 78);
        assert_eq!(&bt[..3], &[0x31, 0xf0, 0x10]);
        assert_eq!(&bt[3..34], &usb[1..32]);
        assert_eq!(&bt[74..], &[0xf0, 0x36, 0x32, 0x7b]);
        assert!(
            Effect::Resistance {
                start: 10,
                strength: 3
            }
            .validate()
            .is_err()
        );
        assert!(
            Effect::Resistance {
                start: 2,
                strength: 0
            }
            .validate()
            .is_err()
        );
    }
}
