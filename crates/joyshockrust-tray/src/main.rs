use joyshockrust_config::{
    controller::{ModelSelection, Selection},
    outputs::OutputChoices,
    paths,
};
use joyshockrust_ipc::{
    RELOAD_SOCKET, STATUS_SOCKET,
    control::{ControlCommand, OutputTarget},
    inventory::{Access, Controller},
    status::{
        self, Battery, ControllerState, Field, NONE, ProfileSource, STATUS_VERSION,
        decode_profile_path, hidraw_device_name,
    },
    stream::{self, Stamp, Topic},
    unix::{
        ControlClient,
        subscriptions::{Subscription, read_inventory},
    },
};

mod instance;

use std::{
    env, fs, io,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Child, Command},
    sync::mpsc,
    time::{Duration, Instant},
};

use ksni::{
    MenuItem,
    blocking::TrayMethods,
    menu::{CheckmarkItem, StandardItem, SubMenu},
};

/// Named after `paths::DESKTOP_APP_ID`; a test checks that they agree.
const DESKTOP_ENTRY: &str =
    include_str!("../../../dist/desktop/io.github.aapokaapo.JoyShockRust.desktop");
const REFRESH: Duration = Duration::from_secs(1);
const PROFILE_REFRESH: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Status {
    controller: String,
    connection_icon: &'static str,
    rate: String,
    battery: Option<String>,
    active_node: Option<String>,
    profile: String,
    active_profile: Option<PathBuf>,
    outputs_paused: bool,
    emulation_master: Option<bool>,
    gamepad_selected: Option<bool>,
    gyro_mouse_selected: Option<bool>,
    /// Changes when the bridge restarts, so remembered output choices are
    /// sent to every new bridge process.
    bridge: u128,
}

impl Status {
    fn parse(reply: &str) -> Option<Self> {
        let raw_field = |key: Field| key.value(reply);
        let field = |key| raw_field(key).filter(|&value| value != NONE);
        if field(Field::Version) != Some(STATUS_VERSION) {
            return None;
        }
        let connected =
            ControllerState::parse(field(Field::Controller)?)? == ControllerState::Connected;
        let model = match field(Field::Model).and_then(status::Model::parse) {
            Some(status::Model::DualSense) => "DualSense",
            Some(status::Model::DualSenseEdge) => "DualSense Edge",
            Some(status::Model::Unknown) | None => "Controller",
        };
        let transport = field(Field::Transport)
            .and_then(status::Transport::parse)
            .filter(|_| connected);
        let connection_icon = match transport {
            Some(status::Transport::Usb) => "drive-harddisk-usb-symbolic",
            Some(status::Transport::Bluetooth) => "bluetooth-symbolic",
            Some(status::Transport::Unknown) | None => "",
        };
        let controller = if connected {
            model
        } else {
            "No active controller"
        }
        .into();
        let rate = field(Field::ReportRateHz)
            .filter(|_| connected)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map_or_else(|| "—".into(), |rate| format!("{rate:.1} Hz"));
        let battery = match field(Field::BatteryState)
            .and_then(Battery::parse)
            .filter(|_| transport == Some(status::Transport::Bluetooth))
        {
            Some(Battery::Discharging) => Some(
                field(Field::BatteryPercent)
                    .and_then(|value| value.parse::<u8>().ok())
                    .filter(|&value| value <= 100)
                    .map_or_else(
                        || "🔋".into(),
                        |value| {
                            let icon = if value <= 10 { "🪫" } else { "🔋" };
                            format!("{icon} {value}%")
                        },
                    ),
            ),
            Some(Battery::Charging) => Some("🔋⚡".into()),
            Some(Battery::Full) => Some("🔋".into()),
            Some(Battery::NotCharging) => Some("🔋⏸".into()),
            Some(Battery::Unknown) | None => None,
        };
        let fallback_profile = match field(Field::ProfileSource).and_then(ProfileSource::parse) {
            Some(ProfileSource::Loaded) => "Loaded profile",
            Some(ProfileSource::Startup) => "Startup profile",
            Some(ProfileSource::CommandLine) => "Command-line mappings",
            Some(ProfileSource::Defaults) | None => "Default mappings",
        };
        let profile = raw_field(Field::ProfileName)
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback_profile);
        let enabled = |key| field(key).and_then(|value| value.parse::<bool>().ok());
        Some(Self {
            controller,
            connection_icon,
            rate,
            battery,
            active_node: field(Field::ActiveHidraw)
                .filter(|_| connected)
                .map(str::to_owned),
            profile: profile.into(),
            active_profile: field(Field::ProfilePathHex).and_then(decode_profile_path),
            outputs_paused: field(Field::OutputsPaused) == Some("true"),
            emulation_master: enabled(Field::EmulationMasterEnabled),
            gamepad_selected: enabled(Field::VirtualGamepadSelected),
            gyro_mouse_selected: enabled(Field::GyroMouseSelected),
            bridge: 0,
        })
    }
}

/// Commands that bring a bridge's output switches in line with the choices
/// the user made in an earlier session, in an order the bridge accepts. The
/// bridge rejects individual switches while the master switch is off.
/// Returns `None` while outputs are paused, so restoring waits until the
/// pause ends.
fn restore_commands(choices: OutputChoices, status: &Status) -> Option<Vec<(OutputTarget, bool)>> {
    if status.outputs_paused {
        return None;
    }
    let master_on = status.emulation_master.unwrap_or(true);
    let master = choices
        .master
        .filter(|&wanted| status.emulation_master != Some(wanted));
    let children = [
        (
            OutputTarget::Gamepad,
            choices.gamepad,
            status.gamepad_selected,
        ),
        (
            OutputTarget::GyroMouse,
            choices.gyro_mouse,
            status.gyro_mouse_selected,
        ),
    ]
    .into_iter()
    .filter_map(|(target, wanted, current)| {
        wanted
            .filter(|&wanted| current != Some(wanted))
            .map(|wanted| (target, wanted))
    });
    let mut commands = Vec::new();
    if master_on {
        commands.extend(children);
        commands.extend(master.map(|wanted| (OutputTarget::Master, wanted)));
    } else if master == Some(true) {
        commands.push((OutputTarget::Master, true));
        commands.extend(children);
    }
    Some(commands)
}

fn remember(choices: &mut OutputChoices, target: OutputTarget, enabled: bool) {
    match target {
        OutputTarget::Master => choices.master = Some(enabled),
        OutputTarget::Gamepad => choices.gamepad = Some(enabled),
        OutputTarget::GyroMouse => choices.gyro_mouse = Some(enabled),
        OutputTarget::Both => {
            choices.gamepad = Some(enabled);
            choices.gyro_mouse = Some(enabled);
        }
    }
}

#[derive(Clone, Debug)]
enum Action {
    Select(Controller),
    DesktopChanged,
    AutoSelect,
    Load(PathBuf),
    Edit,
    /// Sent by the desktop launcher: start the bridge and show the editor.
    OpenEditor,
    CalibrateGame,
    CalibrateGyro,
    Unload,
    ResumeOutputs,
    SetEmulation(OutputTarget, bool),
    Start,
    Autostart(bool),
    Quit,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct TrayState {
    status: Option<Status>,
    inventory: Option<Vec<Controller>>,
    profiles: Vec<PathBuf>,
    autostart: bool,
    calibrating: bool,
    editor_open: bool,
    error: Option<String>,
}

struct Tray {
    actions: mpsc::Sender<Action>,
    state: TrayState,
}

fn item(label: impl Into<String>, action: Action) -> MenuItem<Tray> {
    StandardItem {
        label: label.into().replace('_', "__"),
        activate: Box::new(move |tray: &mut Tray| {
            let _ = tray.actions.send(action.clone());
        }),
        ..Default::default()
    }
    .into()
}

fn label(text: impl Into<String>) -> MenuItem<Tray> {
    StandardItem {
        label: text.into().replace('_', "__"),
        enabled: false,
        ..Default::default()
    }
    .into()
}

/// The symbolic variant of the app icon, installed from `dist/icons`.
fn tray_icon_name() -> String {
    format!("{}-symbolic", paths::DESKTOP_APP_ID)
}

impl ksni::Tray for Tray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "joyshockrust".into()
    }
    fn title(&self) -> String {
        "JoyShockRust".into()
    }
    fn icon_name(&self) -> String {
        tray_icon_name()
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let state = &self.state;
        let mut menu = if let Some(status) = &state.status {
            vec![
                StandardItem {
                    label: status.battery.as_ref().map_or_else(
                        || status.rate.clone(),
                        |battery| format!("{} · {battery}", status.rate),
                    ),
                    icon_name: status.connection_icon.into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            ]
        } else {
            vec![
                label("Bridge unavailable"),
                item("Start bridge", Action::Start),
            ]
        };
        if let Some(error) = &state.error {
            menu.push(label(error));
        }
        if state.calibrating {
            menu.push(label("Calibration in progress"));
            return menu;
        }
        if state
            .status
            .as_ref()
            .is_some_and(|status| status.outputs_paused)
        {
            menu.push(item("Resume virtual outputs", Action::ResumeOutputs));
        }
        let mut controllers = vec![item("Automatic", Action::AutoSelect)];
        match state.inventory.as_deref() {
            None => controllers.push(label("Controller list unavailable")),
            Some([]) => controllers.push(label("No supported controllers")),
            Some(inventory) => {
                for &controller in inventory {
                    let node = controller.node();
                    let active = state
                        .status
                        .as_ref()
                        .and_then(|status| status.active_node.as_deref())
                        == Some(node.as_str());
                    let prefix = if active { "✓ " } else { "" };
                    let model = match controller.model {
                        ModelSelection::DualSense => "DualSense",
                        ModelSelection::DualSenseEdge => "DualSense Edge",
                        ModelSelection::Any => unreachable!("inventory supplies a model"),
                    };
                    let transport = match controller.transport {
                        Selection::Usb => "USB",
                        Selection::Bluetooth => "Bluetooth",
                        Selection::Auto => unreachable!("inventory supplies a transport"),
                    };
                    let name = format!("{prefix}{model} · {transport} ({node})");
                    controllers.push(match controller.access {
                        Access::Readable(Some(_)) => item(name, Action::Select(controller)),
                        Access::Readable(None) => label(format!("{name} · ID unavailable")),
                        Access::Unreadable => label(format!("{name} · Unreadable")),
                    });
                }
            }
        }
        menu.push(label("Active controller"));
        menu.push(
            SubMenu {
                label: state
                    .status
                    .as_ref()
                    .map_or("No active controller", |status| &status.controller)
                    .into(),
                enabled: state.status.is_some(),
                submenu: controllers,
                ..Default::default()
            }
            .into(),
        );
        let status = state.status.as_ref();
        let active_profile = status.and_then(|status| status.active_profile.as_ref());
        let mut profiles = vec![item("Default mappings", Action::Unload)];
        for path in &state.profiles {
            if let Some(name) = path.file_stem() {
                let name = name.to_string_lossy();
                let prefix = if Some(path) == active_profile {
                    "✓ "
                } else {
                    ""
                };
                profiles.push(item(format!("{prefix}{name}"), Action::Load(path.clone())));
            }
        }
        menu.push(label("Active profile"));
        menu.push(
            SubMenu {
                label: status
                    .map_or("No active profile", |status| &status.profile)
                    .replace('_', "__"),
                enabled: state.status.is_some(),
                submenu: profiles,
                ..Default::default()
            }
            .into(),
        );
        if state
            .status
            .as_ref()
            .is_some_and(|status| status.active_node.is_some())
        {
            menu.push(item("Calibrate Controller Gyro", Action::CalibrateGyro));
            menu.push(item(
                "Calibrate game sensitivity (RWC)",
                Action::CalibrateGame,
            ));
        }

        let master = status.and_then(|status| status.emulation_master);
        let gamepad = status.and_then(|status| status.gamepad_selected);
        let gyro = status.and_then(|status| status.gyro_mouse_selected);
        let can_adjust = status.is_some_and(|status| !status.outputs_paused);
        menu.push(MenuItem::Separator);
        for (text, flag, setting, enabled) in [
            (
                "Gamepad and gyro mouse",
                OutputTarget::Master,
                master,
                can_adjust,
            ),
            (
                " Gyro mouse",
                OutputTarget::GyroMouse,
                gyro,
                can_adjust && master.unwrap_or(true),
            ),
            (
                " Gamepad emulation",
                OutputTarget::Gamepad,
                gamepad,
                can_adjust && master.unwrap_or(true),
            ),
        ] {
            let checked = setting.unwrap_or(false);
            menu.push(
                CheckmarkItem {
                    label: text.into(),
                    checked,
                    enabled: setting.is_some() && enabled,
                    activate: Box::new(move |tray: &mut Tray| {
                        if enabled && setting.is_some() {
                            let _ = tray.actions.send(Action::SetEmulation(flag, !checked));
                        }
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        menu.push(MenuItem::Separator);

        if state.editor_open {
            menu.push(label("Profile editor"));
        } else {
            menu.push(item("Profile editor", Action::Edit));
        }
        menu.push(MenuItem::Separator);
        menu.push(
            CheckmarkItem {
                label: "Start with system".into(),
                checked: state.autostart,
                activate: Box::new(|tray: &mut Tray| {
                    let _ = tray.actions.send(Action::Autostart(!tray.state.autostart));
                }),
                ..Default::default()
            }
            .into(),
        );
        if state.editor_open {
            menu.push(label("Close the profile editor before quitting"));
        } else {
            menu.push(item("Quit JoyShockRust", Action::Quit));
        }
        menu
    }
}

struct Desktop {
    bridge: PathBuf,
    config: PathBuf,
    status_socket: PathBuf,
}

impl Desktop {
    fn autostart_file(&self) -> PathBuf {
        self.config
            .join("autostart")
            .join(paths::desktop_file_name())
    }

    fn outputs_file(&self) -> PathBuf {
        OutputChoices::path(&self.config)
    }

    fn profile_paths(&self) -> Vec<PathBuf> {
        paths::profile_paths(
            &paths::profiles_directory(&self.config),
            Some(&paths::startup_profile(&self.config)),
        )
    }

    fn control(&self) -> io::Result<ControlClient> {
        paths::runtime_socket_or_error(RELOAD_SOCKET).map(ControlClient::new)
    }

    fn set_outputs_paused(&self, paused: bool) -> io::Result<()> {
        self.control()?.send(ControlCommand::OutputsPaused(paused))
    }

    fn calibrate(&self, game: bool, status: &Status) -> io::Result<Child> {
        let node = status
            .active_node
            .as_deref()
            .filter(|node| hidraw_device_name(node))
            .ok_or_else(|| io::Error::other("connect a controller to calibrate"))?;
        let mut dialog = Command::new(self.bridge.with_file_name(paths::EDITOR_BINARY));
        if game {
            dialog.args(["--calibrate-game-select", node]);
            if let Some(profile) = &status.active_profile {
                dialog.arg("--active-profile").arg(profile);
            }
            dialog.args(self.profile_paths());
        } else {
            dialog.args(["--calibrate-controller-gyro", node]);
        }
        // The window opens a bridge calibration session. The bridge pauses
        // outputs for it and restores the previous state when it ends, even
        // if the window or the tray exits unexpectedly.
        dialog.spawn()
    }

    fn open_editor(&self, state: &TrayState) -> io::Result<Child> {
        let path = state
            .status
            .as_ref()
            .and_then(|status| status.active_profile.as_ref())
            .filter(|path| path.is_file());
        Command::new(self.bridge.with_file_name(paths::EDITOR_BINARY))
            .args(path)
            .spawn()
    }

    fn run(&self, action: &Action) -> io::Result<()> {
        match action {
            Action::Select(controller) => {
                let Access::Readable(Some(id)) = controller.access else {
                    return Err(io::Error::other("controller ID is unavailable"));
                };
                self.control()?.send(ControlCommand::SelectController {
                    id: &id.to_string(),
                    model: Some(controller.model.as_str()),
                    transport: Some(controller.transport.as_str()),
                })?;
            }
            Action::DesktopChanged => unreachable!("subscriptions are handled by the tray loop"),
            Action::AutoSelect => {
                self.control()?.send(ControlCommand::SelectController {
                    id: "any",
                    model: Some("any"),
                    transport: Some("auto"),
                })?;
            }
            Action::Load(path) => {
                let loaded = joyshockrust_config::profile_file::load(path)?;
                loaded.report(path);
                self.control()?
                    .load_profile_contents(path, loaded.text.as_bytes())?;
            }
            Action::Edit | Action::OpenEditor => {
                unreachable!("the editor is handled by the tray loop")
            }
            Action::Unload => self.control()?.send(ControlCommand::UnloadProfile)?,
            Action::CalibrateGame | Action::CalibrateGyro => {
                unreachable!("calibration is handled by the tray loop")
            }
            Action::ResumeOutputs => self.set_outputs_paused(false)?,
            Action::SetEmulation(target, enabled) => {
                self.control()?.send(ControlCommand::Emulation {
                    target: *target,
                    enabled: *enabled,
                })?;
            }

            Action::Start => {
                bridge_service("start")?;
            }
            Action::Autostart(enabled) => {
                let directory = self.config.join("autostart");
                let path = self.autostart_file();
                if *enabled {
                    fs::create_dir_all(directory)?;
                    fs::write(path, autostart_entry())?;
                } else if let Err(error) = fs::remove_file(path)
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(error);
                }
            }
            Action::Quit => {
                bridge_service("stop")?;
            }
        }
        Ok(())
    }
}

/// Login autostart only brings up the tray and the bridge, not the editor
/// window that the application launcher opens.
fn autostart_exec() -> String {
    format!("Exec=systemctl --user start {}", paths::TRAY_UNIT)
}

fn autostart_entry() -> String {
    let exec = autostart_exec();
    DESKTOP_ENTRY
        .lines()
        .map(|line| {
            if line.starts_with("Exec=") {
                exec.as_str()
            } else {
                line
            }
        })
        .flat_map(|line| [line, "\n"])
        .collect()
}

fn output(command: &mut Command) -> io::Result<String> {
    let output = command.output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        Err(io::Error::other(if message.is_empty() {
            format!(
                "{}: {}",
                command.get_program().to_string_lossy(),
                output.status
            )
        } else {
            message.into()
        }))
    }
}

fn bridge_service(action: &str) -> io::Result<()> {
    output(Command::new("systemctl").args(["--user", action, paths::BRIDGE_UNIT])).map(|_| ())
}

/// Wait for a short-lived child without blocking the tray loop.
fn reap(mut child: Child) {
    std::thread::spawn(move || child.wait());
}

fn read_status(socket: &mut UnixStream, id: u32) -> io::Result<(Stamp, Option<Status>)> {
    let (stamp, body) = stream::read_status(socket, id)?;
    let mut status = Status::parse(&body)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid desktop status"))?;
    status.bridge = stamp.instance;
    Ok((stamp, Some(status)))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let open_editor = match (args.next(), args.next()) {
        (None, _) => false,
        (Some(arg), None) if arg == "--open-editor" => true,
        _ => return Err("usage: joyshockrust-tray [--open-editor]".into()),
    };
    let runtime =
        paths::absolute_env("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR must be an absolute path")?;
    if open_editor {
        return Ok(instance::open_editor(&runtime)?);
    }
    let Some(instance) = instance::Instance::acquire(&runtime)? else {
        eprintln!("The JoyShockRust tray is already running");
        return Ok(());
    };
    let home = paths::absolute_env("HOME").ok_or("HOME must be an absolute path")?;
    let desktop = Desktop {
        bridge: env::current_exe()?.with_file_name(paths::BRIDGE_BINARY),
        config: paths::config_home(paths::absolute_env("XDG_CONFIG_HOME"), Some(home))
            .expect("absolute home has a config fallback"),
        status_socket: paths::runtime_socket(STATUS_SOCKET)
            .ok_or("XDG_RUNTIME_DIR must be an absolute path")?,
    };
    let (sender, receiver) = mpsc::channel();
    let notify = || {
        let updates = sender.clone();
        move || {
            let _ = updates.send(Action::DesktopChanged);
        }
    };
    let inventory = Subscription::start(
        &desktop.status_socket,
        Topic::Inventory,
        read_inventory,
        notify(),
    )?;
    let status = Subscription::start(&desktop.status_socket, Topic::Status, read_status, notify())?;
    instance.listen(instance::forward(sender.clone(), |request| match request {
        instance::Request::OpenEditor => Action::OpenEditor,
    }))?;
    // Keep running without a StatusNotifierItem host, such as GNOME without
    // an AppIndicator extension or a login before the panel is ready. The
    // tray still starts the bridge and serves launcher requests, and the
    // icon appears once a watcher registers.
    let tray = Tray {
        actions: sender,
        state: TrayState::default(),
    }
    .assume_sni_available(true)
    .spawn()?;
    let mut state = TrayState {
        error: desktop
            .run(&Action::Start)
            .err()
            .map(|error| format!("Start failed: {error}")),
        ..TrayState::default()
    };
    let mut choices = OutputChoices::load(&desktop.outputs_file()).unwrap_or_else(|error| {
        state.error = Some(format!("Could not read output choices: {error}"));
        OutputChoices::default()
    });
    let mut restored = None;
    let mut published = TrayState::default();
    let mut last_profiles = None;
    let mut calibration: Option<Child> = None;
    let mut editor: Option<Child> = None;
    while !tray.is_closed() || calibration.is_some() {
        match editor.as_mut().map(Child::try_wait) {
            Some(Ok(Some(status))) => {
                editor = None;
                if !status.success() {
                    state.error = Some(format!("Profile editor exited with {status}"));
                }
            }
            Some(Err(error)) => {
                editor = None;
                state.error = Some(format!("Could not wait for the profile editor: {error}"));
            }
            _ => {}
        }
        state.editor_open = editor.is_some();
        let finished = match calibration.as_mut().map(Child::try_wait) {
            Some(Ok(Some(result))) => Some(if result.success() {
                None
            } else {
                Some("Calibration cancelled or failed".to_owned())
            }),
            Some(Err(error)) => Some(Some(format!("Could not wait for calibration: {error}"))),
            _ => None,
        };
        if let Some(outcome) = finished {
            calibration = None;
            state.calibrating = false;
            state.error = outcome;
        }
        state.status = status.latest();
        state.inventory = inventory.latest();
        if let Some(status) = &state.status
            && restored != Some(status.bridge)
            && calibration.is_none()
            && let Some(commands) = restore_commands(choices, status)
        {
            restored = Some(status.bridge);
            for (target, enabled) in commands {
                if let Err(error) = desktop.run(&Action::SetEmulation(target, enabled)) {
                    state.error = Some(format!("Could not restore output choices: {error}"));
                    break;
                }
            }
        }
        if last_profiles.is_none_or(|last: Instant| last.elapsed() >= PROFILE_REFRESH) {
            state.profiles = desktop.profile_paths();
            last_profiles = Some(Instant::now());
        }
        state.autostart = desktop.autostart_file().is_file();
        if published != state {
            published.clone_from(&state);
            tray.update(|tray| tray.state.clone_from(&state));
        }
        match receiver.recv_timeout(REFRESH) {
            Ok(Action::DesktopChanged) => {}
            Ok(_) if calibration.is_some() => {}
            Ok(Action::Edit) if editor.is_none() => match desktop.open_editor(&state) {
                Ok(child) => {
                    editor = Some(child);
                    state.error = None;
                }
                Err(error) => {
                    state.error = Some(format!("Could not open the profile editor: {error}"))
                }
            },
            Ok(Action::OpenEditor) => {
                // Starting an active unit does nothing, so this only starts
                // a bridge that is not already running.
                state.error = desktop
                    .run(&Action::Start)
                    .err()
                    .map(|error| format!("Start failed: {error}"));
                match desktop.open_editor(&state) {
                    // The editor is a unique application. A second process
                    // presents the open window and exits.
                    Ok(child) if editor.is_some() => reap(child),
                    Ok(child) => editor = Some(child),
                    Err(error) => {
                        state.error = Some(format!("Could not open the profile editor: {error}"))
                    }
                }
            }
            Ok(Action::Edit | Action::Quit) if editor.is_some() => {}
            Ok(action @ (Action::CalibrateGame | Action::CalibrateGyro)) => {
                let result = state
                    .status
                    .as_ref()
                    .ok_or_else(|| io::Error::other("bridge unavailable"))
                    .and_then(|status| {
                        desktop.calibrate(matches!(action, Action::CalibrateGame), status)
                    });
                match result {
                    Ok(child) => {
                        calibration = Some(child);
                        state.calibrating = true;
                        state.error = None;
                    }
                    Err(error) => {
                        state.error = Some(format!("Could not start calibration: {error}"))
                    }
                }
            }
            Ok(action) => match desktop.run(&action) {
                Ok(()) if matches!(action, Action::Quit) => break,
                Ok(()) => {
                    state.error = None;
                    if let Action::SetEmulation(target, enabled) = action {
                        remember(&mut choices, target, enabled);
                        if let Err(error) = choices.save(&desktop.outputs_file()) {
                            state.error = Some(format!("Could not save output choices: {error}"));
                        }
                    }
                }
                Err(error) => state.error = Some(format!("Action failed: {error}")),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) if calibration.is_some() => {
                std::thread::sleep(REFRESH)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    tray.shutdown().wait();
    Ok(())
}

#[cfg(test)]
mod tests {
    use ksni::Tray as _;

    use super::*;

    #[test]
    fn app_and_tray_icons_are_shipped_under_the_desktop_app_id() {
        let icons =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/icons/hicolor");
        let app = icons.join(format!("scalable/apps/{}.svg", paths::DESKTOP_APP_ID));
        let tray = icons.join(format!("symbolic/apps/{}.svg", tray_icon_name()));
        for icon in [app, tray] {
            let svg = std::fs::read_to_string(&icon).unwrap_or_else(|error| {
                panic!("{}: {error}", icon.display());
            });
            assert!(svg.trim_start().starts_with("<svg"), "{}", icon.display());
        }
    }

    #[test]
    fn login_autostart_starts_the_tray_without_opening_the_editor() {
        let entry = autostart_entry();
        assert!(DESKTOP_ENTRY.contains(&format!(
            "Exec=systemctl --user start {}\n",
            paths::LAUNCH_UNIT
        )));
        assert!(DESKTOP_ENTRY.contains(&format!("Icon={}\n", paths::DESKTOP_APP_ID)));
        assert_eq!(
            entry
                .lines()
                .filter(|line| line.starts_with("Exec="))
                .collect::<Vec<_>>(),
            [autostart_exec()]
        );
        assert_eq!(entry.lines().count(), DESKTOP_ENTRY.lines().count());
        assert!(entry.contains("Name=JoyShockRust\n"));
    }

    #[test]
    fn remembered_output_choices_are_restored_in_an_order_the_bridge_accepts() {
        let status = |master, gamepad, gyro| {
            Status::parse(&format!(
                "version=1\ncontroller=waiting\nemulation_master_enabled={master}\nvirtual_gamepad_selected={gamepad}\ngyro_mouse_selected={gyro}"
            ))
            .unwrap()
        };
        let mut choices = OutputChoices::default();
        assert_eq!(
            restore_commands(choices, &status(true, true, false)),
            Some(vec![])
        );

        remember(&mut choices, OutputTarget::GyroMouse, true);
        remember(&mut choices, OutputTarget::Gamepad, false);
        remember(&mut choices, OutputTarget::Master, false);
        assert_eq!(
            restore_commands(choices, &status(true, true, false)),
            Some(vec![
                (OutputTarget::Gamepad, false),
                (OutputTarget::GyroMouse, true),
                (OutputTarget::Master, false),
            ])
        );
        assert_eq!(
            restore_commands(choices, &status(false, false, true)),
            Some(vec![])
        );

        choices.master = Some(true);
        assert_eq!(
            restore_commands(choices, &status(false, true, true)),
            Some(vec![
                (OutputTarget::Master, true),
                (OutputTarget::Gamepad, false),
            ])
        );
        choices.master = None;
        assert_eq!(
            restore_commands(choices, &status(false, true, true)),
            Some(vec![])
        );

        let mut paused = status(true, true, false);
        paused.outputs_paused = true;
        assert_eq!(restore_commands(choices, &paused), None);

        remember(&mut choices, OutputTarget::Both, true);
        assert_eq!(
            (choices.gamepad, choices.gyro_mouse),
            (Some(true), Some(true))
        );
    }

    #[test]
    fn status_formats_discharge_level_and_clears_disconnected_telemetry() {
        let connected = "version=1\ncontroller=connected\nmodel=dualsense_edge\ntransport=bluetooth\nreport_rate_hz=249.4\nbattery_state=discharging\nbattery_percent=95\nprofile_source=loaded\nactive_hidraw=/dev/hidraw6";
        let status = Status::parse(connected).unwrap();
        assert_eq!(status.controller, "DualSense Edge");
        assert_eq!(status.connection_icon, "bluetooth-symbolic");
        assert_eq!(status.rate, "249.4 Hz");
        assert_eq!(status.battery.as_deref(), Some("🔋 95%"));
        assert_eq!(status.active_node.as_deref(), Some("/dev/hidraw6"));
        assert_eq!(status.profile, "Loaded profile");
        assert_eq!(
            Status::parse(&format!("{connected}\nprofile_name=gyro_profile.toml"))
                .unwrap()
                .profile,
            "gyro_profile.toml"
        );
        assert_eq!(
            Status::parse(&connected.replace("discharging", "charging"))
                .unwrap()
                .battery
                .as_deref(),
            Some("🔋⚡")
        );
        assert_eq!(
            Status::parse(&format!(
                "{connected}\nprofile_path_hex=2f746d702f612e746f6d6c"
            ))
            .unwrap()
            .active_profile,
            Some(PathBuf::from("/tmp/a.toml"))
        );
        let waiting = Status::parse(&connected.replace("connected", "waiting")).unwrap();
        assert_eq!(waiting.controller, "No active controller");
        assert_eq!(waiting.connection_icon, "");
        assert_eq!(waiting.active_node, None);
        assert_eq!(waiting.rate, "—");
        assert_eq!(waiting.battery, None);
        assert!(Status::parse(&connected.replace("version=1", "version=2")).is_none());
    }

    #[test]
    fn emulation_master_precedes_and_disables_its_children() {
        let (actions, receiver) = mpsc::channel();
        let mut tray = Tray {
            actions,
            state: TrayState {
                status: Status::parse(
                    "version=1\ncontroller=waiting\nemulation_master_enabled=true\nvirtual_gamepad_selected=true\ngyro_mouse_selected=false",
                ),
                ..TrayState::default()
            },
        };
        let controls = |tray: &Tray| {
            tray.menu()
                .into_iter()
                .filter_map(|entry| match entry {
                    MenuItem::Checkmark(item) if item.label != "Start with system" => Some(item),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let enabled = controls(&tray);
        assert_eq!(enabled.len(), 3);
        for (item, (text, flag, checked)) in enabled.into_iter().zip([
            ("Gamepad and gyro mouse", OutputTarget::Master, true),
            ("Gyro mouse", OutputTarget::GyroMouse, false),
            ("Gamepad emulation", OutputTarget::Gamepad, true),
        ]) {
            assert_eq!(item.label.trim(), text);
            assert_eq!(item.checked, checked);
            assert!(item.enabled);
            (item.activate)(&mut tray);
            assert!(
                matches!(receiver.try_recv().unwrap(), Action::SetEmulation(command, enabled)
                if command == flag && enabled != checked)
            );
        }

        tray.state.status = Status::parse(
            "version=1\ncontroller=waiting\nemulation_master_enabled=false\nvirtual_gamepad_enabled=false\ngyro_mouse_enabled=false\nvirtual_gamepad_selected=true\ngyro_mouse_selected=false",
        );
        let disabled = controls(&tray);
        assert!(!disabled[0].checked && disabled[0].enabled);
        assert!(!disabled[1].enabled && !disabled[2].enabled);
        assert!(!disabled[1].checked && disabled[2].checked);
        (disabled[1].activate)(&mut tray);
        (disabled[2].activate)(&mut tray);
        assert!(receiver.try_recv().is_err());
        (disabled[0].activate)(&mut tray);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Action::SetEmulation(OutputTarget::Master, true)
        ));

        tray.state.status.as_mut().unwrap().outputs_paused = true;
        assert!(controls(&tray).iter().all(|item| !item.enabled));
    }

    #[test]
    fn gyro_calibration_is_available_with_a_controller_and_without_profiles() {
        let (actions, receiver) = mpsc::channel();
        let mut tray = Tray {
            actions,
            state: TrayState {
                status: Status::parse(
                    "version=1\ncontroller=connected\nactive_hidraw=/dev/hidraw6",
                ),
                ..TrayState::default()
            },
        };
        let button = tray
            .menu()
            .into_iter()
            .find_map(|entry| match entry {
                MenuItem::Standard(item) if item.label == "Calibrate Controller Gyro" => Some(item),
                _ => None,
            })
            .unwrap();
        (button.activate)(&mut tray);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Action::CalibrateGyro
        ));
        let button = tray
            .menu()
            .into_iter()
            .find_map(|entry| match entry {
                MenuItem::Standard(item) if item.label == "Calibrate game sensitivity (RWC)" => {
                    Some(item)
                }
                _ => None,
            })
            .unwrap();
        (button.activate)(&mut tray);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Action::CalibrateGame
        ));
        tray.state.status = Status::parse("version=1\ncontroller=waiting");
        assert!(!tray.menu().into_iter().any(|entry| matches!(entry,
            MenuItem::Standard(item) if item.label == "Calibrate Controller Gyro")));
    }

    #[test]
    fn controller_and_profile_menu_actions_are_independent() {
        let controller = Controller {
            hidraw: 6,
            model: ModelSelection::DualSenseEdge,
            transport: Selection::Usb,
            access: Access::Readable(joyshockrust_config::controller::ControllerId::parse(
                "01:02:03:04:05:06",
            )),
        };
        let profile = PathBuf::from("/tmp/gyro profile.toml");
        let (actions, receiver) = mpsc::channel();
        let mut tray = Tray {
            actions,
            state: TrayState {
                status: Status::parse(
                    "version=1\ncontroller=connected\nmodel=dualsense_edge\ntransport=usb\nreport_rate_hz=1000\nbattery_state=full\nprofile_name=gyro profile.toml\nprofile_path_hex=2f746d702f6779726f2070726f66696c652e746f6d6c\nactive_hidraw=/dev/hidraw6",
                ),
                inventory: Some(vec![controller]),
                profiles: vec![profile.clone()],
                ..TrayState::default()
            },
        };
        let menu = tray.menu();
        assert!(matches!(&menu[0], MenuItem::Standard(row)
            if row.label == "1000.0 Hz" && row.icon_name == "drive-harddisk-usb-symbolic"));
        for (heading, name) in [
            ("Active controller", "DualSense Edge"),
            ("Active profile", "gyro profile.toml"),
        ] {
            let option = menu.windows(2).find_map(|entries| match entries {
                [MenuItem::Standard(label), MenuItem::SubMenu(menu)]
                    if label.label == heading && !label.enabled && menu.label == name =>
                {
                    menu.submenu.last()
                }
                _ => None,
            });
            let Some(MenuItem::Standard(option)) = option else {
                panic!("missing submenu option for {name}");
            };
            assert!(option.label.starts_with("✓ "));
            (option.activate)(&mut tray);
        }
        assert!(
            matches!(receiver.try_recv().unwrap(), Action::Select(selected) if selected == controller)
        );

        assert!(
            matches!(receiver.try_recv().unwrap(), Action::Load(selected) if selected == profile)
        );
        let button = menu
            .iter()
            .find_map(|entry| match entry {
                MenuItem::Standard(item) if item.label == "Profile editor" => Some(item),
                _ => None,
            })
            .unwrap();
        (button.activate)(&mut tray);
        assert!(matches!(receiver.try_recv().unwrap(), Action::Edit));
    }
}
