use std::{
    error::Error,
    ffi::OsString,
    fs::{self, File},
    io::{self, Write},
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use joyshockrust_input::{FactoryCalibration, ImuStream, RawImuSample, TimestampUpdate};
use joyshockrust_motion::{
    Calibration, ImuSample, MotionConfig, MotionEngine, StationaryCalibration,
};
use serde::{Deserialize, Serialize};

use crate::{
    ReportTimers, SessionEvent,
    controller_config::ControllerConfig,
    discovery, forward_reports,
    haptics::{Cue, Haptics},
    hidraw::{self, ControllerId},
    profile,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredBias {
    gyro_bias_dps: [f32; 3],
}

fn bias_path(id: ControllerId) -> io::Result<PathBuf> {
    Ok(profile::default_path()?
        .with_file_name(joyshockrust_config::paths::GYRO_CALIBRATION_DIRECTORY)
        .join(format!("{id}.toml")))
}

/// The latest bias each controller received in this bridge process.
///
/// Pausing outputs, a calibration session or an emulation change reopens the
/// gyro mouse. A rest calibration finished at startup is not written to disk,
/// so without this record it would be lost and the startup calibration would
/// run again. Every completed or saved bias replaces the entry, so the most
/// recent measurement wins over an older file.
static SESSION_BIAS: Mutex<Vec<(ControllerId, Calibration)>> = Mutex::new(Vec::new());

fn session_bias(id: ControllerId) -> Option<Calibration> {
    SESSION_BIAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(known, _)| *known == id)
        .map(|&(_, bias)| bias)
}

/// Keep a completed bias for later gyro mouse sessions of this controller.
pub fn remember(id: ControllerId, bias: Calibration) {
    let mut known = SESSION_BIAS.lock().unwrap_or_else(PoisonError::into_inner);
    match known.iter_mut().find(|(known, _)| *known == id) {
        Some(entry) => entry.1 = bias,
        None => known.push((id, bias)),
    }
}

fn validated_bias(gyro_bias_dps: [f32; 3]) -> Result<Calibration, &'static str> {
    let bias = Calibration { gyro_bias_dps };
    MotionEngine::new(MotionConfig::default(), bias).map_err(|_| "Invalid gyro bias.")?;
    Ok(bias)
}

pub fn load(device: &File) -> Option<Calibration> {
    let id = hidraw::controller_id(device).ok().flatten()?;
    if let Some(bias) = session_bias(id) {
        return Some(bias);
    }
    let result = (|| -> Result<Calibration, Box<dyn Error>> {
        let path = bias_path(id)?;
        let contents = fs::read_to_string(path)?;
        let bias: StoredBias = toml::from_str(&contents)?;
        Ok(validated_bias(bias.gyro_bias_dps)?)
    })();
    match result {
        Ok(bias) => Some(bias),
        Err(error) => {
            if !error
                .downcast_ref::<io::Error>()
                .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
            {
                eprintln!("Could not load controller gyro calibration: {error}");
            }
            None
        }
    }
}

pub(crate) fn guard_window_process(parent: i32) -> Result<(), Box<dyn Error>> {
    // Release calibration resources if the window exits, even during setup.
    nix::sys::prctl::set_pdeathsig(nix::sys::signal::Signal::SIGKILL)?;
    if nix::unistd::getppid().as_raw() != parent {
        return Err("calibration window has closed".into());
    }
    Ok(())
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), Box<dyn Error>> {
    let mode = args.next();
    match mode.as_deref().and_then(|arg| arg.to_str()) {
        Some("--measure") => {
            let node = args.next().ok_or("expected a controller node")?;
            let parent = parse_number(args.next())?;
            if args.next().is_some() || parent <= 1 {
                return Err("expected a controller node and calibration window process ID".into());
            }
            guard_window_process(parent)?;
            measure(Path::new(&node))?;
        }
        Some("--save") => {
            let id = args.next();
            let id = id
                .as_deref()
                .and_then(|arg| arg.to_str())
                .ok_or("expected a controller ID")?;
            let bias = [
                parse_number(args.next())?,
                parse_number(args.next())?,
                parse_number(args.next())?,
            ];
            if args.next().is_some() {
                return Err("expected a controller ID and three bias values".into());
            }
            save_for(id, bias)?;
        }
        _ => return Err("expected --measure or --save".into()),
    }
    Ok(())
}

/// Store a measured bias for the controller with the given stable ID.
pub(crate) fn save_for(id: &str, bias: [f32; 3]) -> Result<(), Box<dyn Error>> {
    let id = ControllerId::parse(id).ok_or("expected a controller ID")?;
    save(&bias_path(id)?, bias)?;
    // A running bridge applies the saved bias when outputs resume.
    remember(
        id,
        Calibration {
            gyro_bias_dps: bias,
        },
    );
    Ok(())
}

fn save(path: &Path, bias: [f32; 3]) -> Result<(), Box<dyn Error>> {
    validated_bias(bias)?;
    let text = toml::to_string(&StoredBias {
        gyro_bias_dps: bias,
    })?;
    profile::replace_file(path, text.as_bytes())?;
    Ok(())
}

pub struct BiasWriter(SyncSender<Calibration>);

impl BiasWriter {
    pub fn open(input: &File) -> io::Result<Option<Self>> {
        let Some(id) = hidraw::controller_id(input)? else {
            return Ok(None);
        };
        let path = bias_path(id)?;
        let (sender, receiver) = sync_channel::<Calibration>(1);
        thread::Builder::new()
            .name("gyro-calibration-save".into())
            .spawn(move || {
                while let Ok(calibration) = receiver.recv() {
                    if let Err(error) = save(&path, calibration.gyro_bias_dps) {
                        eprintln!("Could not save controller gyro calibration: {error}");
                    }
                }
            })?;
        Ok(Some(Self(sender)))
    }

    pub fn send(&self, calibration: Calibration) {
        let _ = self.0.try_send(calibration);
    }
}

fn parse_number<T: std::str::FromStr>(arg: Option<OsString>) -> Result<T, &'static str> {
    arg.as_deref()
        .and_then(|arg| arg.to_str())
        .and_then(|value| value.parse().ok())
        .ok_or("invalid or missing calibration number")
}

fn measure(node: &Path) -> Result<(), Box<dyn Error>> {
    let (mut device, identity) =
        discovery::open_controller(node, ControllerConfig::load().filter())?;
    let id = hidraw::controller_id(&device)?
        .ok_or("This controller has no stable identifier for calibration.")?;
    let factory = hidraw::read_factory_calibration(&device, identity.transport)?;
    let mut sampler = Sampler::new(factory);
    let mut measured = None;
    let haptics = Haptics::open_controller(&device, identity.transport);
    println!("ready");
    io::stdout().flush()?;
    if let Some(haptics) = &haptics {
        haptics.send(Cue::CalibrationStart);
    }
    let settle_at = Instant::now()
        + if haptics.is_some() {
            Duration::from_millis(500)
        } else {
            Duration::ZERO
        };
    forward_reports(
        &mut device,
        identity,
        None,
        None,
        None,
        ReportTimers {
            stop_at: Some(Instant::now() + Duration::from_secs(15)),
            ..Default::default()
        },
        |event| {
            if let SessionEvent::Report(report) = event
                && Instant::now() >= settle_at
                && let Some(bias) = sampler.observe(report.imu)
            {
                measured = Some(bias);
                return Ok(ControlFlow::Break(()));
            }
            Ok(ControlFlow::Continue(()))
        },
    )?;
    let [x, y, z] = measured
        .ok_or("Controller disconnected before gyro calibration finished.")?
        .gyro_bias_dps;
    if let Some(haptics) = haptics {
        haptics.finish(Cue::GyroCalibrationDone);
    }
    println!("bias {id} {x} {y} {z}");
    Ok(())
}

struct Sampler {
    input: ImuStream,
    estimate: StationaryCalibration,
}

impl Sampler {
    fn new(factory: FactoryCalibration) -> Self {
        Self {
            input: ImuStream::new(
                factory,
                joyshockrust_input::ticks_in_nanoseconds(MotionConfig::default().max_gap_ns) as u32,
            )
            .expect("valid sensor gap limit"),
            estimate: StationaryCalibration::default(),
        }
    }

    fn observe(&mut self, sample: RawImuSample) -> Option<Calibration> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_bias_is_kept_per_controller_for_reopened_sessions() {
        let first = ControllerId::parse("0a:11:22:33:44:55").unwrap();
        let second = ControllerId::parse("0b:11:22:33:44:55").unwrap();
        let bias = |x| Calibration {
            gyro_bias_dps: [x, 0.0, 0.0],
        };
        assert!(session_bias(first).is_none());
        remember(first, bias(0.5));
        remember(second, bias(-0.25));
        remember(first, bias(0.125));
        assert_eq!(session_bias(first).unwrap().gyro_bias_dps[0], 0.125);
        assert_eq!(session_bias(second).unwrap().gyro_bias_dps[0], -0.25);
    }
}
