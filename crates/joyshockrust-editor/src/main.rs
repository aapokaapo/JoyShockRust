use joyshockrust_ipc::control::ResistancePreview;
use std::{
    env, io,
    path::{Path, PathBuf},
};

use adw::{gtk, prelude::*};

mod bindings;
mod calibration;
mod calibration_navigation;
mod controller;
mod controller_input;
mod controller_mesh;
mod flick_preview;
mod gyro_activation;
mod gyro_space;
mod imu_monitor;
mod key_capture;
mod live_preview;
mod response_plot;
mod sensitivity;
mod stick_keys;
mod touchpad;
mod trigger_travel;
mod triggers;
mod ui;

use joyshockrust_config::{
    linux_keys::LinuxKeys,
    new_profile_text,
    paths::{self, DESKTOP_APP_ID, PROFILE_FILE, config_home_from_env},
    profile,
    profile_file::{self, WriteMode},
};

fn profile_filename(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("Enter a profile name without path separators or control characters.".into());
    }
    Ok(if name.ends_with(".toml") {
        name.to_owned()
    } else {
        format!("{name}.toml")
    })
}

/// The active representation stays available until the other is needed.
struct Draft {
    text: std::cell::OnceCell<String>,
    document: std::cell::OnceCell<Result<toml_edit::DocumentMut, String>>,
}

impl Draft {
    fn from_text(text: String) -> Self {
        Self {
            text: std::cell::OnceCell::from(text),
            document: std::cell::OnceCell::new(),
        }
    }

    fn from_document(document: toml_edit::DocumentMut) -> Self {
        Self {
            text: std::cell::OnceCell::new(),
            document: std::cell::OnceCell::from(Ok(document)),
        }
    }

    fn text(&self) -> &str {
        self.text.get_or_init(|| {
            self.document
                .get()
                .and_then(|document| document.as_ref().ok())
                .expect("a draft always has text or a parsed document")
                .to_string()
        })
    }

    fn document(&self) -> Result<toml_edit::DocumentMut, String> {
        self.document
            .get_or_init(|| {
                self.text()
                    .parse()
                    .map_err(|error: toml_edit::TomlError| error.to_string())
            })
            .clone()
    }

    #[cfg(test)]
    fn append_text(&mut self, text: &str) {
        let mut edited = self.text().to_owned();
        edited.push_str(text);
        *self = Self::from_text(edited);
    }
}

struct Editor {
    directory: PathBuf,
    profiles: Vec<PathBuf>,
    profile_busy: bool,
    path: Option<PathBuf>,
    original: String,
    draft: Draft,
    name: String,
    selected: &'static str,
    calibration: sensitivity::CalibrationDraft,
    link_gyro_sensitivity: bool,
    invalid_gyro_sensitivity: [Option<String>; 2],
    trigger_preview_active: bool,
}

impl Editor {
    fn open(directory: PathBuf, path: Option<PathBuf>) -> io::Result<Self> {
        let original = match &path {
            Some(path) => {
                let loaded = profile_file::load(path)?;
                loaded.report(path);
                loaded.text
            }
            None => new_profile_text(),
        };
        Ok(Self {
            profiles: list_profiles(&directory, path.as_deref()),
            profile_busy: false,
            directory,
            path,
            draft: Draft::from_text(original.clone()),
            original,
            name: String::new(),
            selected: "cross",
            calibration: sensitivity::CalibrationDraft::default(),
            link_gyro_sensitivity: false,
            invalid_gyro_sensitivity: [None, None],
            trigger_preview_active: false,
        })
    }

    fn has_unsaved_changes(&self) -> bool {
        self.draft.text() != self.original
            || (self.path.is_none() && !self.name.trim().is_empty())
            || self.draft_error().is_some()
    }

    fn preview_trigger(&mut self, preview: ResistancePreview) -> io::Result<()> {
        triggers::send_preview_message(&preview.encode())?;
        self.trigger_preview_active = true;
        Ok(())
    }

    fn clear_trigger_preview(&mut self) {
        if self.trigger_preview_active {
            if let Err(error) = triggers::send_preview_message(&ResistancePreview::Reset.encode()) {
                eprintln!("Could not end adaptive trigger preview: {error}");
            }
            self.trigger_preview_active = false;
        }
    }

    fn draft_error(&self) -> Option<&'static str> {
        self.calibration.error.or_else(|| {
            self.invalid_gyro_sensitivity
                .iter()
                .any(Option::is_some)
                .then_some(sensitivity::GYRO_SENSITIVITY_ERROR)
        })
    }

    fn checked_text(&self) -> Result<&str, String> {
        if let Some(error) = self.draft_error() {
            return Err(error.into());
        }
        Ok(self.draft.text())
    }

    fn save_request(&self) -> Result<SaveRequest, String> {
        let text = self.checked_text()?.to_owned();
        let (path, original) = if let Some(path) = &self.path {
            (path.clone(), Some(self.original.clone()))
        } else {
            (self.directory.join(profile_filename(&self.name)?), None)
        };
        Ok(SaveRequest {
            path,
            text,
            original,
            directory: self.directory.clone(),
        })
    }

    fn finish_save(&mut self, saved: SavedProfile) -> Result<String, String> {
        self.path = Some(saved.path.clone());
        self.original = saved.text;
        self.profiles = saved.profiles;
        match saved.activation {
            None => Ok("Profile saved.".into()),
            Some(Ok(())) => {
                self.trigger_preview_active = false;
                Ok("Profile saved and applied.".into())
            }
            Some(Err(error)) => Err(format!(
                "Saved {}. Could not activate it: {error}",
                saved.path.display()
            )),
        }
    }
}

fn list_profiles(directory: &Path, path: Option<&Path>) -> Vec<PathBuf> {
    let startup = directory.parent().map(|root| root.join(PROFILE_FILE));
    let mut paths = joyshockrust_config::paths::profile_paths(directory, startup.as_deref());
    if let Some(path) = path.filter(|path| !paths.iter().any(|known| known == path)) {
        paths.insert(0, path.to_owned());
    }
    paths
}

fn validate_profile_text(text: &str) -> Result<(), String> {
    profile::parse(text, &LinuxKeys)
        .map(drop)
        .map_err(|error| error.to_string())
}

struct SaveRequest {
    path: PathBuf,
    text: String,
    original: Option<String>,
    directory: PathBuf,
}

struct SavedProfile {
    path: PathBuf,
    text: String,
    profiles: Vec<PathBuf>,
    activation: Option<io::Result<()>>,
}

impl SaveRequest {
    fn execute(self, apply: bool) -> Result<SavedProfile, String> {
        let mode = self
            .original
            .as_deref()
            .map_or(WriteMode::New, WriteMode::Current);
        profile_file::save(&self.path, &self.text, mode)
            .map_err(|error| format!("{}: {error}", self.path.display()))?;
        let activation = apply.then(|| {
            use joyshockrust_ipc::{RELOAD_SOCKET, unix::ControlClient};

            paths::runtime_socket_or_error(RELOAD_SOCKET)
                .map(ControlClient::new)?
                .load_profile_contents(&self.path, self.text.as_bytes())
        });
        Ok(SavedProfile {
            profiles: list_profiles(&self.directory, Some(&self.path)),
            path: self.path,
            text: self.text,
            activation,
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1).peekable();
    let session = || -> Result<PathBuf, Box<dyn std::error::Error>> {
        let reload = joyshockrust_config::paths::runtime_socket(joyshockrust_ipc::RELOAD_SOCKET)
            .ok_or("expected an absolute XDG_RUNTIME_DIR for the bridge session")?;
        Ok(joyshockrust_ipc::calibration::calibration_socket_path(
            &reload,
        ))
    };
    if args.next_if(|arg| arg == "--calibrate-game").is_some() {
        let [Some(profile), Some(node), None] = [args.next(), args.next(), args.next()] else {
            return Err("usage: joyshockrust-editor --calibrate-game PROFILE HIDRAW".into());
        };
        return calibration::run(
            session()?,
            Some(calibration::GameProfiles {
                active: Some(profile.into()),
                available: Vec::new(),
            }),
            node.into(),
        );
    }
    if args
        .next_if(|arg| arg == "--calibrate-game-select")
        .is_some()
    {
        let node = args.next().ok_or("expected a controller node")?;
        let active = if args.next_if(|arg| arg == "--active-profile").is_some() {
            Some(args.next().ok_or("expected an active profile path")?.into())
        } else {
            None
        };
        let available = args.map(PathBuf::from).collect();
        return calibration::run(
            session()?,
            Some(calibration::GameProfiles { active, available }),
            node.into(),
        );
    }
    if args
        .next_if(|arg| arg == "--calibrate-controller-gyro")
        .is_some()
    {
        let [Some(node), None] = [args.next(), args.next()] else {
            return Err("usage: joyshockrust-editor --calibrate-controller-gyro HIDRAW".into());
        };
        return calibration::run(session()?, None, node.into());
    }
    let path = args.next().map(std::path::absolute).transpose()?;
    if args.next().is_some() {
        return Err("usage: joyshockrust-editor [PROFILE]".into());
    }
    let directory = paths::profiles_directory(
        &config_home_from_env().ok_or("expected an absolute XDG_CONFIG_HOME or HOME")?,
    );
    let editor = std::rc::Rc::new(std::cell::RefCell::new(Editor::open(directory, path)?));
    adw::glib::set_program_name(Some(DESKTOP_APP_ID));
    gtk::gdk::set_allowed_backends("wayland");
    // A unique application: when an editor is already open in the session,
    // this process asks it to present its window and exits.
    let app = adw::Application::builder()
        .application_id(DESKTOP_APP_ID)
        .build();
    app.connect_activate(move |app| match app.active_window() {
        Some(window) => window.present(),
        None => ui::open_window(app, editor.clone()),
    });
    if app.run_with_args(&[paths::EDITOR_BINARY]) != adw::glib::ExitCode::SUCCESS {
        return Err("Could not start the profile editor in a Wayland session".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn names_keep_new_profiles_in_the_profile_directory() {
        assert_eq!(profile_filename("  My Game  ").unwrap(), "My Game.toml");
        assert_eq!(profile_filename("Game.toml").unwrap(), "Game.toml");
        for name in ["", "../test", "/tmp/escape", "a\\b", ".hidden", "a\nb"] {
            assert!(profile_filename(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn draft_keeps_raw_errors_and_preserves_comments_through_structured_edits() {
        let invalid = "[gyro\nsensitivity_x = 1.0";
        let mut draft = Draft::from_text(invalid.into());
        assert!(draft.document().is_err());
        assert_eq!(draft.text(), invalid);

        draft = Draft::from_text("[gyro]\nsensitivity_x = 1.0 # keep\n".into());
        let mut doc = draft.document().unwrap();
        let value = doc["gyro"]["sensitivity_x"].as_value_mut().unwrap();
        crate::bindings::replace_value(value, toml_edit::Value::from(2.0));
        draft = Draft::from_document(doc);
        assert!(draft.text.get().is_none());
        assert_eq!(
            draft.document().unwrap()["gyro"]["sensitivity_x"].as_float(),
            Some(2.0)
        );
        assert_eq!(draft.text(), "[gyro]\nsensitivity_x = 2.0 # keep\n");
    }

    #[test]
    fn opening_an_older_profile_saves_it_in_the_current_spelling() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("old.toml");
        fs::write(
            &path,
            "version = 1\n[gyro]\naim_mode = \"sensor-fusion\" # mine\n",
        )
        .unwrap();
        let editor = Editor::open(directory.path().to_owned(), Some(path.clone())).unwrap();
        let current = "version = 1\n[gyro]\naim_mode = \"world-turn\" # mine\n";
        assert_eq!(editor.original, current);
        assert_eq!(fs::read_to_string(&path).unwrap(), current);
        assert!(!editor.has_unsaved_changes());
    }

    #[test]
    fn a_profile_changed_outside_the_editor_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("game.toml");
        fs::write(&path, new_profile_text()).unwrap();
        let mut editor = Editor::open(directory.path().into(), Some(path.clone())).unwrap();
        editor.draft.append_text("# Editor change\n");
        let external = "version = 1\n# External change\n";
        fs::write(&path, external).unwrap();
        let result = editor.save_request().unwrap().execute(false);
        assert!(matches!(result, Err(error) if error.contains("changed on disk")));
        assert_eq!(fs::read_to_string(path).unwrap(), external);
    }

    #[test]
    fn a_saved_snapshot_keeps_newer_edits_dirty_if_activation_fails() {
        let directory = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(directory.path().into(), None).unwrap();
        editor.name = "Game".into();
        editor.draft.append_text("# Saved edit\n");
        let snapshot = editor.save_request().unwrap();
        editor.draft.append_text("# Newer edit\n");

        let mut saved = snapshot.execute(false).unwrap();
        saved.activation = Some(Err(io::ErrorKind::ConnectionRefused.into()));
        let path = directory.path().join("Game.toml");
        let error = editor.finish_save(saved).unwrap_err();
        assert!(error.contains(&format!("Saved {}.", path.display())));
        assert!(error.contains("Could not activate"));
        assert_eq!(editor.path.as_deref(), Some(path.as_path()));
        assert_eq!(fs::read_to_string(&path).unwrap(), editor.original);
        assert!(editor.draft.text().ends_with("# Newer edit\n"));
        assert!(editor.has_unsaved_changes());
    }
}
