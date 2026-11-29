//! Every file and directory name JoyShockRust uses under the user's config
//! and runtime directories, and the functions that build those paths.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub const APP_DIRECTORY: &str = "joyshockrust";
/// The startup profile, `<config>/joyshockrust/profile.toml`.
pub const PROFILE_FILE: &str = "profile.toml";
pub const PROFILES_DIRECTORY: &str = "profiles";
/// Appended to the startup profile's name for the remembered selection,
/// `profile.toml.active`.
pub const ACTIVE_SELECTION_SUFFIX: &str = ".active";
/// Controller selection preferences, next to the startup profile.
pub const CONTROLLER_FILE: &str = "controller.toml";
/// Per-controller gyro bias files, `gyro-calibration/<id>.toml`.
pub const GYRO_CALIBRATION_DIRECTORY: &str = "gyro-calibration";
/// The tray's remembered virtual output choices.
pub const OUTPUTS_FILE: &str = "outputs";
pub const DESKTOP_APP_ID: &str = "io.github.aapokaapo.JoyShockRust";
/// The calibration window runs as its own, non-unique application.
pub const CALIBRATION_APP_ID: &str = "io.github.aapokaapo.JoyShockRust.Calibration";
/// Installed binaries, found next to each other.
pub const BRIDGE_BINARY: &str = "joyshockrust-linux";
pub const EDITOR_BINARY: &str = "joyshockrust-editor";
/// systemd user units shipped in `dist/systemd`.
pub const BRIDGE_UNIT: &str = "joyshockrust.service";
pub const TRAY_UNIT: &str = "joyshockrust-tray.service";
pub const LAUNCH_UNIT: &str = "joyshockrust-launch.service";

/// `<DESKTOP_APP_ID>.desktop`, the launcher and autostart entry's file name.
pub fn desktop_file_name() -> String {
    format!("{DESKTOP_APP_ID}.desktop")
}

pub fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Callers such as the tray can supply their own already-checked HOME.
pub fn config_home(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg.filter(|path| path.is_absolute()).or_else(|| {
        home.filter(|path| path.is_absolute())
            .map(|path| path.join(".config"))
    })
}

pub fn config_home_from_env() -> Option<PathBuf> {
    config_home(absolute_env("XDG_CONFIG_HOME"), absolute_env("HOME"))
}

/// `<config>/joyshockrust`, given the user's config home.
pub fn app_config_directory(config_home: &Path) -> PathBuf {
    config_home.join(APP_DIRECTORY)
}

/// `<config>/joyshockrust/profile.toml`.
pub fn startup_profile(config_home: &Path) -> PathBuf {
    app_config_directory(config_home).join(PROFILE_FILE)
}

/// `<config>/joyshockrust/profiles`.
pub fn profiles_directory(config_home: &Path) -> PathBuf {
    app_config_directory(config_home).join(PROFILES_DIRECTORY)
}

/// The startup profile under the config home taken from the environment.
pub fn startup_profile_from_env() -> io::Result<PathBuf> {
    config_home_from_env()
        .map(|home| startup_profile(&home))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no absolute XDG_CONFIG_HOME or HOME",
            )
        })
}

/// Some clients have historically accepted a relative runtime directory.
pub fn runtime_socket(name: &str, absolute_required: bool) -> Option<PathBuf> {
    let path = env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)?;
    (!absolute_required || path.is_absolute()).then(|| path.join(APP_DIRECTORY).join(name))
}

/// [`runtime_socket`] with the error every client reports when it is missing.
pub fn runtime_socket_or_error(name: &str, absolute_required: bool) -> io::Result<PathBuf> {
    runtime_socket(name, absolute_required)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "XDG_RUNTIME_DIR is unset"))
}

pub fn profile_paths(directory: &Path, startup: Option<&Path>) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml") && path.is_file())
        .collect();
    paths.sort();
    if let Some(startup) = startup.filter(|path| path.is_file()) {
        paths.insert(0, startup.to_owned());
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_unit_and_desktop_files_carry_these_names() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist");
        for unit in [BRIDGE_UNIT, TRAY_UNIT, LAUNCH_UNIT] {
            assert!(dist.join("systemd").join(unit).is_file(), "{unit}");
        }
        assert!(dist.join("desktop").join(desktop_file_name()).is_file());
    }

    #[test]
    fn absolute_xdg_can_replace_home_and_relative_xdg_falls_back() {
        assert_eq!(
            config_home(Some("/config".into()), None),
            Some("/config".into())
        );
        assert_eq!(
            config_home(Some("relative".into()), Some("/home/user".into())),
            Some("/home/user/.config".into())
        );
        assert_eq!(config_home(Some("".into()), Some("relative".into())), None);
    }
}
