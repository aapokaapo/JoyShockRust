//! The desktop's remembered virtual output choices.
//!
//! The bridge keeps gamepad and gyro mouse selections for the life of its
//! process. The tray stores the choices the user made here and sends them
//! again to each bridge it sees, so they survive restarts.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::paths::APP_DIRECTORY;

pub const OUTPUTS_FILE: &str = "outputs";

const MASTER: &str = "emulation_master";
const GAMEPAD: &str = "virtual_gamepad";
const GYRO_MOUSE: &str = "gyro_mouse";

/// Each field is `None` until the user changes that switch, which leaves
/// the bridge's own startup choice in effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputChoices {
    pub master: Option<bool>,
    pub gamepad: Option<bool>,
    pub gyro_mouse: Option<bool>,
}

impl OutputChoices {
    pub fn path(config_home: &Path) -> PathBuf {
        config_home.join(APP_DIRECTORY).join(OUTPUTS_FILE)
    }

    /// Unknown keys and values are ignored so that a damaged or newer file
    /// still restores what it can.
    pub fn parse(text: &str) -> Self {
        let mut choices = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Ok(value) = value.trim().parse::<bool>() else {
                continue;
            };
            match key.trim() {
                MASTER => choices.master = Some(value),
                GAMEPAD => choices.gamepad = Some(value),
                GYRO_MOUSE => choices.gyro_mouse = Some(value),
                _ => {}
            }
        }
        choices
    }

    pub fn render(self) -> String {
        [
            (MASTER, self.master),
            (GAMEPAD, self.gamepad),
            (GYRO_MOUSE, self.gyro_mouse),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| format!("{key}={value}\n")))
        .collect()
    }

    /// A missing file means nothing has been chosen yet.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Replaces the file atomically so a crash leaves the old or the new
    /// choices, never a partial file.
    pub fn save(self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a file path"))?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a file path"))?;
        fs::create_dir_all(parent)?;
        let mut temporary_name = std::ffi::OsString::from(".");
        temporary_name.push(name);
        temporary_name.push(format!(".{}.tmp", std::process::id()));
        let temporary = parent.join(temporary_name);
        let result = (|| {
            let mut file = File::create(&temporary)?;
            file.write_all(self.render().as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_and_skip_unset_or_invalid_lines() {
        let choices = OutputChoices {
            master: None,
            gamepad: Some(false),
            gyro_mouse: Some(true),
        };
        assert_eq!(choices.render(), "virtual_gamepad=false\ngyro_mouse=true\n");
        assert_eq!(OutputChoices::parse(&choices.render()), choices);
        assert_eq!(
            OutputChoices::parse("emulation_master = false\ngyro_mouse=maybe\nfuture=true\nnoise"),
            OutputChoices {
                master: Some(false),
                ..OutputChoices::default()
            }
        );
    }

    #[test]
    fn save_creates_the_directory_and_replaces_the_file() {
        let root =
            std::env::temp_dir().join(format!("joyshockrust-outputs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let path = OutputChoices::path(&root);
        assert_eq!(
            OutputChoices::load(&path).unwrap(),
            OutputChoices::default()
        );

        let first = OutputChoices {
            gamepad: Some(true),
            ..OutputChoices::default()
        };
        first.save(&path).unwrap();
        assert_eq!(OutputChoices::load(&path).unwrap(), first);
        let second = OutputChoices {
            gyro_mouse: Some(false),
            ..first
        };
        second.save(&path).unwrap();
        assert_eq!(OutputChoices::load(&path).unwrap(), second);
        assert_eq!(
            fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1,
            "no temporary file is left behind"
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
