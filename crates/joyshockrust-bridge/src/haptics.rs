//! Haptic cues and the PCM waveforms that play them on the DualSense actuators.

#[derive(Clone, Copy)]
pub enum Cue {
    CalibrationStart,
    CalibrationDone,
    GyroCalibrationDone,
    OutputsReady,
    Detent,
}

/// Frames per second of the controller's four-channel haptic PCM stream.
pub const SAMPLE_RATE: usize = 48_000;

/// Four-channel, 16-bit little-endian PCM for one cue.
pub fn waveform(cue: Cue) -> Vec<u8> {
    let (length_ms, frequency, level) = match cue {
        Cue::CalibrationStart => (86, 125.0, 0.42),
        Cue::CalibrationDone => (150, 180.0, 0.44),
        Cue::GyroCalibrationDone => (360, 155.0, 0.78),
        Cue::OutputsReady => (135, 110.0, 0.55),
        Cue::Detent => (15, 210.0, 0.36),
    };
    let frames = length_ms * SAMPLE_RATE / 1000;
    let mut bytes = Vec::with_capacity(frames * 8);
    for frame in 0..frames {
        let time = frame as f64 / SAMPLE_RATE as f64;
        let progress = frame as f64 / frames as f64;
        let envelope = match cue {
            Cue::CalibrationDone | Cue::GyroCalibrationDone => {
                (std::f64::consts::TAU * progress).sin().powi(2)
            }
            _ => (std::f64::consts::PI * progress).sin().powi(2),
        };
        let signal = (std::f64::consts::TAU * frequency * time).sin() * envelope * level;
        let sample = (signal * f64::from(i16::MAX)) as i16;
        // USB audio channels 1–2 are audible output. Only 3–4 drive the actuators.
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_cues_use_only_the_actuator_channels() {
        for cue in [
            Cue::CalibrationStart,
            Cue::CalibrationDone,
            Cue::GyroCalibrationDone,
            Cue::OutputsReady,
            Cue::Detent,
        ] {
            let pcm = waveform(cue);
            let (frames, remaining) = pcm.as_chunks::<8>();
            assert!(remaining.is_empty());
            assert!(frames.iter().all(|frame| frame[..4] == [0; 4]));
            assert!(frames.iter().any(|frame| frame[4..] != [0; 4]));
        }
    }

    #[test]
    fn gyro_completion_is_stronger_and_longer_than_the_other_cues() {
        let start = waveform(Cue::CalibrationStart);
        let done = waveform(Cue::GyroCalibrationDone);
        let ready = waveform(Cue::OutputsReady);
        let previous_done = waveform(Cue::CalibrationDone);
        let peak = |pcm: &[u8]| {
            pcm.as_chunks::<8>()
                .0
                .iter()
                .map(|frame| i16::from_le_bytes([frame[4], frame[5]]).unsigned_abs())
                .max()
                .unwrap()
        };
        assert!(done.len() > previous_done.len() * 2);
        assert!(peak(&done) > peak(&previous_done) * 3 / 2);
        assert!(peak(&done) > peak(&start));
        assert!(done.len() > ready.len() && peak(&done) > peak(&ready));
    }
}
