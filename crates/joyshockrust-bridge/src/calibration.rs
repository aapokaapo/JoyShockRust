//! Gyro bias sampling and game turn helpers for calibration.

use std::time::Duration;

use joyshockrust_input::{FactoryCalibration, ImuStream, RawImuSample, TimestampUpdate};
use joyshockrust_motion::{
    Calibration, ImuSample, MotionConfig, MotionEngine, StationaryCalibration,
};

/// A gyro bias the motion engine accepts.
pub fn gyro_bias(gyro_bias_dps: [f32; 3]) -> Result<Calibration, &'static str> {
    let bias = Calibration { gyro_bias_dps };
    MotionEngine::new(MotionConfig::default(), bias).map_err(|_| "Invalid gyro bias.")?;
    Ok(bias)
}

/// Measures the gyro bias while the controller rests.
pub struct GyroBiasSampler {
    input: ImuStream,
    estimate: StationaryCalibration,
}

impl GyroBiasSampler {
    pub fn new(factory: FactoryCalibration) -> Self {
        Self {
            input: ImuStream::new(
                factory,
                joyshockrust_input::ticks_in_nanoseconds(MotionConfig::default().max_gap_ns) as u32,
            )
            .expect("valid sensor gap limit"),
            estimate: StationaryCalibration::default(),
        }
    }

    /// The bias once a full stationary window has been observed.
    pub fn observe(&mut self, sample: RawImuSample) -> Option<Calibration> {
        let timed = self.input.observe(sample);
        let elapsed = match timed.timing {
            TimestampUpdate::FirstSample => Duration::ZERO,
            TimestampUpdate::Advanced { elapsed, .. } => elapsed,
            TimestampUpdate::Gap { .. } => {
                self.estimate.reset();
                Duration::ZERO
            }
            TimestampUpdate::Repeated { .. } | TimestampUpdate::OutOfOrder { .. } => return None,
        };
        let calibrated = timed.calibrated();
        self.estimate.observe(ImuSample {
            timestamp_ns: elapsed.as_nanos() as u64,
            gyro_dps: calibrated.gyro_dps,
            accel_g: calibrated.accel_g,
        })
    }
}

/// Splits a calibration turn into 100 mouse movements that add up to `counts`.
pub fn turn_steps(counts: i32) -> impl Iterator<Item = i32> {
    (1..=100).map(move |step| counts * step / 100 - counts * (step - 1) / 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_preserves_exact_counts_for_small_and_large_turns() {
        for counts in [1, 37, 100, 14_401, 1_000_000] {
            let steps: Vec<_> = turn_steps(counts).collect();
            assert_eq!(steps.iter().sum::<i32>(), counts);
            assert!(
                steps
                    .iter()
                    .all(|&delta| (0..=(counts as u32).div_ceil(100) as i32).contains(&delta))
            );
        }
    }
}
