# Platform architecture for Windows and macOS bridges

Status: **Proposed** (2026-11-28). This is a design document, not a record
of implemented behaviour. Nothing here changes the Linux bridge until the
phases below are accepted one by one. Claims about Windows and macOS APIs
are marked *unverified* where they still need evidence (source link and
date, per [AGENTS.md](../AGENTS.md)) before a backend relies on them.

## Goal

Make it possible to add a `joyshockrust-windows` and a `joyshockrust-macos`
bridge crate next to `joyshockrust-linux`, without duplicating the session
logic and without changing Linux behaviour, latency or the existing
contracts (profile TOML, IPC wire formats, replay checksums).

The guiding rule: **one platform-neutral bridge library owns the session,
and each OS crate is a thin backend plus a wait loop.**

## Where we are today

Issues #14–#19 already moved most of the pipeline out of the Linux crate.
The portable layers are in place:

| Crate | Portable today? | Remaining OS coupling |
|---|---|---|
| `joyshockrust-core` | Yes | None |
| `joyshockrust-input` | Yes | None (pure report decoding and timebase) |
| `joyshockrust-motion` | Yes | None |
| `joyshockrust-mapping` | Yes | Key IDs are opaque `u16`s, filled by an injected `KeyResolver` |
| `joyshockrust-config` | Mostly | `linux_keys` (evdev names), `paths` (XDG only), `linux-profile` feature pulls `evdev` |
| `joyshockrust-ipc` | Codecs mostly | `control.rs` and `status.rs` use `std::os::unix::ffi::OsStrExt` for path payloads, so the codecs do not compile on Windows. Transport is `ipc::unix` only, with a Linux abstract socket in `unix.rs` |
| `joyshockrust-linux` | No | Owns the session loop *and* every OS backend (see below) |
| `joyshockrust-tray` | No | `ksni` (StatusNotifierItem), `systemctl --user`, XDG autostart, Unix sockets |
| `joyshockrust-editor` | No | GTK 4 forced to Wayland, XKB keycode capture to evdev codes, calibration navigation still opens hidraw directly (`controller_input.rs`, `calibration_navigation.rs`) |

The workspace also does not build on Windows or macOS as a whole: the
Linux crate compiles to a stub `main`, but tray and editor are not gated.

### What inside `joyshockrust-linux` is really Linux-specific

`joyshockrust-linux` is about 14,800 lines. Roughly half is session logic
that only touches the OS through `File`, `evdev` and `nix` handles passed
around by value. The split below is the core of this proposal.

| Concern | Linux implementation | Files | Platform-neutral part to extract |
|---|---|---|---|
| Device discovery and hotplug | udev enumerate and monitor, hidraw sysfs parents | `discovery.rs`, `inventory.rs`, `hidraw.rs` | `ControllerFilter`, selection policy, candidate ranking, inventory snapshot building |
| HID I/O | `/dev/hidrawN` nonblocking reads, feature reports via `ioctl` | `hidraw.rs` | Factory calibration parsing, identity from report descriptor/feature data |
| Session loop | `poll` over hidraw, IPC, FF and deadlines | `main.rs` (`serve_session`, `forward_reports`), `reload.rs::wait` | Everything inside the `SessionEvent` match: emulation switching, profile apply, release-on-switch, preview/status capture |
| Virtual gamepad | uinput `VirtualDevice` | `gamepad.rs` | Already in `mapping::gamepad`; Linux only maps `Button`/`GamepadAxis` to evdev codes |
| Keyboard and mouse output | uinput | `keyboard.rs`, `gyro_mouse.rs` | Batch encoding is already in `mapping`; gyro mouse orchestration, hold detector and shortcut calibration are portable |
| Rumble from games | Reads FF uploads from the uinput pad and replays them on the physical evdev node (kernel `hid-playstation`) | `rumble.rs` | Effect slot bookkeeping. Other OSes must encode rumble into DualSense output reports themselves |
| Adaptive triggers | Writes output reports to hidraw | `adaptive_trigger.rs` | Packet encoding (`encode_effect`, `packet`) is pure protocol and belongs in `input` |
| Haptic cues | ALSA PCM over USB, evdev FF fallback | `haptics.rs` | Cue sequencing and waveforms |
| Touchpad | Grabs the kernel's native touchpad evdev node | `touchpad.rs` | Click state is portable; the grab is a Linux-only visibility feature |
| IPC server | Unix datagrams and streams, `nix::poll` | `reload.rs`, `status.rs`, `status_updates.rs`, `preview_updates.rs`, `reload/calibration.rs` | Request parsing, `Update` resolution, lease state, snapshot rendering, preview ring |
| Persistence | XDG config paths | `controller_config.rs`, `gyro_calibration.rs`, `reload/profile_work.rs` | All of it once `config::paths` is per-OS |
| Service lifecycle | `sd_notify`, systemd user units | `systemd.rs`, `dist/systemd` | Readiness signal as a callback |
| Launcher | Process spawning, `.desktop` | `launch.rs` | Start-if-not-running logic |

## Target layout

```mermaid
flowchart TB
  subgraph portable[Platform-neutral libraries]
    CORE[core] --> INPUT[input<br/>decode + output-report encode]
    INPUT --> MOTION[motion]
    INPUT --> MAPPING[mapping]
    MOTION --> MAPPING
    MAPPING --> CONFIG[config<br/>profiles, canonical keys, per-OS paths]
    CONFIG --> IPC[ipc<br/>codecs + transport trait]
    IPC --> BRIDGE[bridge<br/>session state machine, commands,<br/>status, preview, calibration, workers]
  end
  subgraph backends[Per-OS bridge crates]
    LINUX[joyshockrust-linux<br/>udev/hidraw, uinput, poll, systemd]
    WIN[joyshockrust-windows<br/>HID API, SendInput, named pipes, logon task]
    MAC[joyshockrust-macos<br/>IOHIDManager, CGEvent, Unix sockets, LaunchAgent]
  end
  BRIDGE --> LINUX
  BRIDGE --> WIN
  BRIDGE --> MAC
  subgraph ui[Desktop clients]
    TRAY[tray<br/>portable menu model + ksni / tray-icon]
    EDITOR[editor<br/>GTK 4, backend-neutral]
  end
  IPC --> TRAY
  IPC --> EDITOR
```

### New crate: `joyshockrust-bridge`

A library crate with no OS dependencies. It owns what the Linux crate's
`serve_session` and `reload` modules do today, expressed as a **sans-IO
state machine** driven by the backend:

```rust
pub enum Event<'a> {
    Report { bytes: &'a [u8], received: Instant },
    Command(ipc::control::Request<'a>),
    GameFeedback(FeedbackRequest),   // rumble/LED requests from the virtual pad
    Deadline(Instant),               // gesture, calibration, preview timers
    Disconnected,
}

impl<P: Platform> Session<P> {
    pub fn handle(&mut self, event: Event<'_>, io: &mut P::Io) -> Result<Flow, P::Error>;
    pub fn next_deadline(&self) -> Option<Instant>;
}
```

The `SessionEvent` enum and `ControlFlow` results in `main.rs` are already
this shape, so extraction is mostly moving code and replacing concrete
`File`/`VirtualDevice` arguments with trait objects of the backend.

The platform seam is a small set of traits with associated types, used by
static dispatch so the report path stays monomorphic and allocation-free:

| Trait | Responsibility | Linux | Windows | macOS |
|---|---|---|---|---|
| `Controller` | Nonblocking report read, `get_feature`, `write_output`, `identity()` | hidraw `File` | HID handle | `IOHIDDevice` |
| `Discovery` | Enumerate candidates, hotplug events, inventory snapshots | udev | `CM_Register_Notification` + HID enumeration | `IOHIDManager` matching callbacks |
| `GamepadSink` | Accept `mapping::GamepadChanges`, expose feedback requests | uinput | optional ViGEmBus (VIIPER as fallback) | none at first |
| `KeyboardMouseSink` | Accept `mapping::keyboard::Event` batches | uinput | `SendInput` | `CGEventPost` |
| `Feedback` | Turn rumble and cue requests into controller output | evdev FF on the physical node | output report via `input::output` | output report via `input::output` |
| `HapticsAudio` (optional) | PCM haptics over USB audio | ALSA | WASAPI | Core Audio |
| `Lifecycle` | Ready/stopping notification | `sd_notify` | no-op or event log | no-op |

Commit rules stay as today: mapping commits published state only after the
sink accepts a batch, so a failed `SendInput` or `CGEventPost` gets the
same release-and-retry handling as a failed uinput write.

Each backend keeps its **own wait loop**, because the native waiting
primitives differ and AGENTS.md rules out an async executor on the hot path:

- **Linux**: unchanged `poll` loop over hidraw, IPC sockets, FF descriptor and
  the next deadline.
- **Windows**: overlapped `ReadFile` on the HID handle plus named-pipe
  events, waited on with `WaitForMultipleObjects` and the deadline as the
  timeout. One thread owns the session, as on Linux.
- **macOS**: IOKit delivers input reports as callbacks on a `CFRunLoop`. The
  simplest design that keeps one owner is to run the session on that run
  loop thread, with IPC sockets added as `CFFileDescriptor` sources and
  deadlines as a `CFRunLoopTimer`. *Alternative*: a reader thread pushing
  into a bounded SPSC ring that the session thread drains. Measure both;
  prefer the single-thread version if latency is equal.

What stays in the backend is therefore only discovery, handle opening,
the wait loop, output devices and service glue. A rough target is that
`joyshockrust-linux` shrinks to a few thousand lines.

### `joyshockrust-input`: add output-report encoding

Adaptive trigger packets already live as pure functions in the Linux
crate. Move them into `input::output` together with new encoders for
rumble motors, lightbar and player LEDs, for both USB (report `0x02`) and
Bluetooth (report `0x31` with CRC). Linux keeps forwarding rumble through
the kernel FF interface; Windows and macOS write the encoded reports
directly. The encoders get the same synthetic tests as the decoders.

### `joyshockrust-config`: canonical keys and per-OS paths

**Key names.** Profiles store evdev names such as `KEY_W` and `BTN_LEFT`,
and `Key.id` is the evdev code. Keep that vocabulary as the canonical,
platform-neutral profile format so existing profiles keep working
everywhere:

- Replace `linux_keys` (which needs the `evdev` crate) with a plain const
  table `keys` mapping canonical names to the Linux input-event-codes
  numbers. Those numbers are a stable ABI, so the table needs no OS crate.
- Each backend translates canonical codes once at profile compile time:
  Windows to scan codes (with `KEYEVENTF_SCANCODE`, so games reading raw
  input see physical keys) or virtual keys, macOS to `CGKeyCode`.
- A key that the platform cannot produce is a profile compile error on
  that platform, reported through the existing validation path, not a
  silent drop.

**Paths.** `config::paths` becomes per-OS behind the same functions:

| | Linux | Windows | macOS |
|---|---|---|---|
| Config and profiles | `$XDG_CONFIG_HOME/joyshockrust` | `%APPDATA%\JoyShockRust` | `~/Library/Application Support/JoyShockRust` |
| Runtime endpoints | `$XDG_RUNTIME_DIR/joyshockrust/*.sock` | `\\.\pipe\joyshockrust-<user SID>-*` | Per-user `$TMPDIR/joyshockrust/*.sock` |

`profile_file` (staged writes, directory lock, no-clobber publish) is
already written against `std::fs`; check the rename and lock semantics on
NTFS before enabling it on Windows (*unverified*: replacing an open file).

### `joyshockrust-ipc`: transport trait, Windows named pipes

- Make every codec compile everywhere: encode path payloads as UTF-8
  (reject non-UTF-8 paths at the client with a clear error) instead of raw
  Unix bytes. Linux keeps accepting the existing byte payloads for
  compatibility; only new clients need the stricter form.
- Introduce `ipc::transport` with two implementations behind the current
  `ControlClient`, subscription server and publisher APIs:
  - `unix`: today's code for Linux and macOS. The abstract socket name in
    `unix.rs` is Linux-only; macOS uses a filesystem path in the runtime
    directory.
  - `windows`: named pipes. Message mode replaces request/reply datagrams;
    byte mode carries the framed subscription streams unchanged. Restrict
    the pipe DACL to the current user, which replaces Unix directory
    permissions as the access check.
- Wire formats, bounds (8 clients, 128 controllers, 2 s deadlines) and
  slow-reader disconnects stay identical, so the tray and editor do not
  care which transport they run on.

### Per-OS bridge crates

Each is a binary crate with the same CLI surface (the CLI parser moves to
`bridge::cli`, with a hook for platform-only test subcommands such as
`--test-haptics --pcm`).

**`joyshockrust-windows`**

| Area | Proposal | Notes |
|---|---|---|
| HID | `windows` crate: `SetupDi`/`CM_Get_Device_Interface_List`, `CreateFile`, overlapped `ReadFile`, `HidD_GetFeature`/`HidD_SetOutputReport` | `hidapi` is an alternative; native gives overlapped I/O for the wait loop |
| Bluetooth full mode | Read feature report `0x05` as on Linux to switch to report `0x31` | *Unverified* on the Windows BT HID stack |
| Keyboard and mouse | `SendInput` with scan codes and relative `MOUSEEVENTF_MOVE` | *Unverified*: whether "Enhance pointer precision" alters relative deltas for games using raw input |
| Virtual gamepad | Optional `vigem` feature using ViGEmBus (Xbox 360 target) | See [Windows virtual gamepad](#windows-virtual-gamepad). Keyboard and mouse first |
| Visibility | Document HidHide as an optional user-installed tool | Steam and games can read the physical DualSense directly, the same double-input problem as Linux |
| Service | Per-user logon task or `HKCU\...\Run`, **not** a Windows service | Services run in session 0 and cannot inject input into the user's desktop |
| Unsafe code | `#[allow(unsafe_code)]` only in an `ffi` module with documented invariants, as `hidraw.rs` does today | Workspace lint stays `forbid` elsewhere |

#### Windows virtual gamepad

Windows has no supported user-mode API for creating a game controller, so
every option ships or depends on a driver. The decision is to use
**ViGEmBus**. It is archived upstream (November 2023, 1.22.0) and gets no
fixes, but its signed driver is already installed on many gaming PCs, it
is proven with XInput games, and its per-report cost is small (about
17 µs reported). Options checked on 2026-11-28:

| Option | How it works | Devices | Licence and cost | Verdict |
|---|---|---|---|---|
| [ViGEmBus](https://github.com/nefarius/ViGEmBus) | KMDF bus driver, production-signed, used by DS4Windows and many other mappers | Xbox 360 (XInput), DualShock 4 | BSD-3-Clause; Rust client [`vigem-client`](https://crates.io/crates/vigem-client) | **Chosen** (decided 2026-11-28). Archived upstream in November 2023 at 1.22.0, but still the most widely installed and proven option |
| [VIIPER](https://github.com/Alia5/VIIPER) | User-space USB device emulation over USB/IP. On Windows it uses the [usbip-win2](https://github.com/vadimgrn/usbip-win2) kernel driver, which is attestation/WHLK signed through OSSign | Xbox 360, DualShock 4, DualSense and Edge, Switch 2 Pro, HID keyboard and mouse | Server GPL-3.0 as a separate process; MIT clients including the Rust [`viiper-client`](https://crates.io/crates/viiper-client) | **Fallback.** Signed and maintained driver, Rust client, rumble back to the client, DualSense target. Pre-1.0 |
| [libvirtualhid](https://github.com/lizardByte/libvirtualhid) (LizardByte) | UMDF2 driver on the Virtual HID Framework, with a broker service | Xbox One/Series (XInputHID), DualShock 4, DualSense, Switch Pro; no Xbox 360 | Library MIT, Windows driver source-available; Windows gamepads need a paid licence with an online check | Rejected: paid, online licence check, not open source |
| [HIDMaestro](https://github.com/hifihedgehog/HIDMaestro) | UMDF2 driver signed with a locally generated certificate | Very wide, Xbox through XInput, DualSense through HID | .NET SDK only | Rejected: installs a self-signed certificate into the machine root store; no C or Rust API |
| [padbus](https://github.com/paulwongkwan/padbus) | Fork of the ViGEmBus kernel driver | Xbox 360, DualShock 4 | BSD-3-Clause | Rejected: single-maintainer fork without users, signing unclear |
| [WinUHid](https://github.com/cgutman/WinUHid) | UMDF virtual HID framework (uhid-like) | Not documented yet | MIT | Watch: promising licence and design, too little documentation to rely on today |
| Own driver | KMDF HID source driver on [VHF](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/virtual-hid-framework--vhf-) (kernel mode only per Microsoft) | Anything HID | Ours, but needs an EV certificate and attestation signing | Long-term fallback only: driver development and signing cost |

Design consequences:

- `GamepadSink` gets a `vigem` implementation behind an optional cargo
  feature, using the `vigem-client` crate (talks to the bus driver
  directly, no `ViGEmClient.dll`). The user installs ViGEmBus themselves;
  the bridge reports "ViGEmBus not installed" in status and keeps keyboard
  and mouse output working without it.
- Start with the Xbox 360 target, which every XInput game accepts. The
  DualShock 4 target is a later option.
- Rumble from games arrives as ViGEm notifications on a client thread.
  Forward them over a bounded channel with an event handle that the
  Windows wait loop includes, so they become `GameFeedback` events on the
  session thread, the same as uinput FF on Linux.
- *Unverified*: `vigem-client` maintenance state and DS4 notification
  support; check before phase 5.
- Because the driver gets no fixes, keep the sink trait narrow so
  **VIIPER** can replace it without touching the bridge if a Windows
  update breaks ViGEmBus. VIIPER would also add a DualSense target. Its
  server is GPL-3.0 but runs as a separate process over TCP, so no GPL
  code would be linked.

**`joyshockrust-macos`**

| Area | Proposal | Notes |
|---|---|---|
| HID | `IOHIDManager` matching on `SUPPORTED_CONTROLLER_IDS`, input report callbacks, `IOHIDDeviceGetReport`/`SetReport` | Via `objc2-io-kit`/`io-kit-sys` or `hidapi` |
| Permissions | Input Monitoring (HID reads) and Accessibility (event posting) | The bridge must report a missing permission in status, not fail silently |
| Keyboard and mouse | `CGEventCreateKeyboardEvent` / mouse events with delta fields, `CGEventPost` | *Unverified*: which games read these deltas versus raw HID mice |
| Virtual gamepad | Not in the first version | A virtual HID gamepad needs a DriverKit extension and an Apple entitlement (*unverified*) |
| Visibility | Optional `kIOHIDOptionsTypeSeizeDevice` while the bridge owns the controller | Opt-in only, matching the Linux rule not to hide devices globally by default |
| Service | LaunchAgent plist in `~/Library/LaunchAgents`, `launchctl bootstrap gui/<uid>` | Replaces the systemd user units |
| Distribution | Signed and notarised app bundle | Needed for permissions to persist across updates |

### Tray

Split `joyshockrust-tray` into a portable **model** (menu state, actions,
status/inventory subscriptions, restart ordering) and a small **front end**:
`ksni` on Linux, `tray-icon` on Windows and macOS. Service actions go
through a `ServiceControl` trait (`start`, `stop`, `restart`, `is_running`,
`set_autostart`) implemented by systemd, the Windows logon task and
launchd. The single-instance socket in `instance.rs` uses the IPC
transport.

### Editor

GTK 4 and libadwaita do run on Windows and macOS, so keep one editor and
remove the Linux assumptions rather than writing new UIs now:

- Only force the Wayland backend on Linux.
- Replace the XKB-keycode-minus-8 capture in `key_capture.rs` with a
  GDK keyval to canonical key name table, so capture works on every
  backend.
- Calibration windows still read the controller themselves through
  hidraw and `glib::unix_fd_add_local`. Drive their navigation from the
  bridge's preview subscription instead, so the editor never opens a
  device and works unchanged on every OS.

Packaging GTK for Windows and macOS is the heaviest cost here. Revisit a
native or web-based editor only if that cost proves too high; the IPC
boundary makes the editor replaceable without touching the bridge.

## Migration plan

Each phase is one or a few PRs. Linux behaviour, replay checksums and the
benchmarks in [TESTING_AND_PERFORMANCE.md](../TESTING_AND_PERFORMANCE.md)
must stay unchanged after every phase.

1. **Portable foundation.** Add `windows-latest` and `macos-latest` CI jobs
   that run `cargo test` for core, input, motion, mapping, config (without
   Linux features) and ipc codecs. Fix the `OsStrExt` path codecs, make
   `config::paths` per-OS, replace `linux_keys` with the canonical key
   table. Gate tray and editor so the workspace checks on every OS.
2. **Extract `joyshockrust-bridge`.** First introduce the traits around
   today's device opens (`open_mouse`, `open_gamepad`, rumble, adaptive
   triggers, touchpad) while the loop stays in the Linux crate. Then move
   the `SessionEvent` handling, command resolution, status, preview and
   calibration leases into the bridge. Move the session behaviour tests to
   the bridge with a fake backend so they run on all three OSes.
3. **Output-report encoders** in `input::output` (triggers, rumble,
   lightbar, LEDs) with synthetic tests.
4. **IPC transport trait** and the Windows named-pipe implementation;
   macOS uses the Unix implementation with path sockets.
5. **`joyshockrust-windows` MVP**: discovery, USB and BT reads, gyro mouse,
   keyboard and mouse mapping, profiles, CLI and status IPC. Then rumble and
   adaptive triggers, then the optional ViGEmBus gamepad.
6. **`joyshockrust-macos` MVP** with the same scope, minus the virtual
   gamepad.
7. **Desktop integration**: tray front ends, `ServiceControl`
   implementations, editor portability, installers.

Phases 1–4 are useful on their own: they make more of the Linux bridge
testable without hardware or Linux, and they do not depend on any
decision about third-party drivers.

## Decisions to take before phase 5

1. Native Windows/IOKit APIs or `hidapi` for HID access. Native fits the
   single-owner wait loops better; `hidapi` is less code.
2. Windows virtual gamepad driver: decided 2026-11-28, ViGEmBus with
   VIIPER as fallback.
3. Minimum OS versions (for example Windows 10 22H2, macOS 13).
4. GTK editor on all platforms versus a separate UI later.
5. Whether the new crates are developed in this workspace with CI on all
   three OSes from day one (recommended).

## Risks

- **Hardware evidence.** Bluetooth mode switching, report rates and
  output reports on Windows and macOS must be measured on real controllers
  before features are marked working in the feature matrix.
- **Input injection fidelity.** `SendInput` and `CGEventPost` may not reach
  every game the way uinput devices do. This needs a game test matrix per
  OS.
- **Double input.** Without HidHide or seizing, games may see both the
  physical DualSense and the bridge output, as on Linux without the SDL
  visibility option.
- **Refactor regressions.** Phase 2 touches the hottest code. Keep the
  existing replay checksums and allocation tests as gates for every PR.
