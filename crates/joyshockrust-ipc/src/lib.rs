//! JoyShockRust's local wire formats and Unix transport.

pub mod calibration;
pub mod control;
pub mod inventory;
pub mod status;
pub mod stream;
pub mod telemetry;
#[cfg(target_os = "linux")]
pub mod unix;

macro_rules! reload_socket {
    () => {
        "reload.sock"
    };
}
macro_rules! load_suffix {
    () => {
        ".load"
    };
}

/// How long either side of a local socket waits for the other before giving
/// up on that peer. Clients and the bridge's servers use the same value.
pub const CLIENT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

pub const STATUS_SOCKET: &str = "status.sock";
pub const RELOAD_SOCKET: &str = reload_socket!();
pub const LOAD_SUFFIX: &str = load_suffix!();
/// The load socket next to the default reload socket.
pub const DEFAULT_LOAD_SOCKET: &str = concat!(reload_socket!(), load_suffix!());
