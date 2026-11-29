//! TOML key names of the profile schema.
//!
//! The editor changes profiles as TOML documents rather than through the
//! serde types in [`super`], so it names keys directly. These constants are
//! those names, and the tests check that the schema accepts every one, so a
//! renamed field fails here instead of in a user's profile.

pub const STICK_CURVE_LEFT: &str = "stick_curve_left";
pub const STICK_CURVE_RIGHT: &str = "stick_curve_right";
/// The `[gyro]` table. Its keys are in [`gyro`].
pub const GYRO: &str = "gyro";

pub mod gyro {
    pub const AIM_MODE: &str = "aim_mode";
    pub const BINDING: &str = "binding";
    pub const CALIBRATION_HOLD: &str = "calibration_hold";
    pub const FLICK_STICK: &str = "flick_stick";
    pub const FLICK_STICK_SIDE: &str = "flick_stick_side";
    pub const FLICK_ENGAGE_PERCENT: &str = "flick_engage_percent";
    pub const FLICK_DURATION_MS: &str = "flick_duration_ms";
    pub const FLICK_AXIAL_THRESHOLD_DEG: &str = "flick_axial_threshold_deg";
    pub const FLICK_STEERING_SENSITIVITY: &str = "flick_steering_sensitivity";
    pub const THRESHOLD_DPS: &str = "threshold_dps";
    pub const ACCEL_START_DPS: &str = "accel_start_dps";
    pub const ACCEL_END_DPS: &str = "accel_end_dps";
    pub const ACCEL_MULTIPLIER: &str = "accel_multiplier";
    pub const ACCEL_ENABLED: &str = "accel_enabled";
    pub const SENSITIVITY_X: &str = "sensitivity_x";
    pub const SENSITIVITY_Y: &str = "sensitivity_y";
    pub const REAL_WORLD_CALIBRATION: &str = "real_world_calibration";
    pub const IN_GAME_SENS: &str = "in_game_sens";

    #[cfg(test)]
    pub(crate) const ALL: [&str; 18] = [
        AIM_MODE,
        BINDING,
        CALIBRATION_HOLD,
        FLICK_STICK,
        FLICK_STICK_SIDE,
        FLICK_ENGAGE_PERCENT,
        FLICK_DURATION_MS,
        FLICK_AXIAL_THRESHOLD_DEG,
        FLICK_STEERING_SENSITIVITY,
        THRESHOLD_DPS,
        ACCEL_START_DPS,
        ACCEL_END_DPS,
        ACCEL_MULTIPLIER,
        ACCEL_ENABLED,
        SENSITIVITY_X,
        SENSITIVITY_Y,
        REAL_WORLD_CALIBRATION,
        IN_GAME_SENS,
    ];
}
