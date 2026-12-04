# Architecture decision log

The dated phase entries record decisions and implementation at the time.
Use [Architecture](ARCHITECTURE.md) for current runtime behavior and the
[implementation plan](IMPLEMENTATION_PLAN.md#current-status) for current
acceptance work.

## Shared configuration and IPC

2026-11-25. Use shared core input names and geometry, and keep
deterministic gyro sensitivity and radial stick response in motion.
The config crate owns common raw profile structures, trigger
compatibility and desktop paths. Linux resolves keyboard outputs and
virtual-device capabilities, and the editor continues to edit TOML
documents in place. Gesture state and timers stay in the application
paths that own their effects. [Workspace boundaries](ARCHITECTURE.md#workspace)

The IPC crate defines the existing wire keys and codecs. Socket
lifecycle, addressed versus unnamed request handling, polling and
preview expiry stay with the bridge. Legacy TOML shapes and field
precedence, status ordering, socket paths and request sizes retain
their existing contracts. [IPC codecs](../crates/joyshockrust-ipc/src)

## One definition for shared names and values

2026-11-30. A name or value that two crates, or a crate and a file in
`dist/`, must agree on is defined once in the lowest crate both already
depend on, never in the planned `joyshockrust-bridge`, so the tray and
editor need not depend on it. Wire values (status enums, `NONE`,
`CLIENT_DEADLINE`, socket names) live in `ipc`; file names, paths,
units, binaries, app IDs and profile keys in `config`; device timing
in `input`. Files that cannot import a constant (`dist/`) are tied to
it by a test. [Paths](../crates/joyshockrust-config/src/paths.rs)

## Only the current profile spelling

2026-11-30. The profile validator accepts only the current spelling.
`config::migrate` rewrites older spellings with `toml_edit`, keeping
comments, and every reader of a profile file (bridge startup and reload,
CLI load and install, tray, editor) runs it and saves the result back.
A rewrite is made only where behaviour stays exactly the same: aim mode
aliases, the shared `stick_curve`, the ignored `[bridge]` controller
fields, `full_travel_percent` where it equals the travel limit, and
explicit trigger thresholds that equal a configured stage. Trigger
bindings with their own thresholds and `full_travel_percent` with
absolute stages are distinct features, not older spellings, and stay
supported. A relative `XDG_RUNTIME_DIR` is ignored by every client, and
the tray reads only the `*_selected` output fields. [Migration](../crates/joyshockrust-config/src/migrate.rs)

## Portable pointer and virtual gamepad processing

2026-11-26. `PointerMotion` owns gyro and Flick Stick state and returns
integer X/Y counts. The input crate supplies factory scaling and sensor
timing. Preserve independent fractional carry and Flick Stick's
resume timing during calibration to retain the existing report deltas.
The mapping crate owns normalized gamepad routing, target ranges and
change detection. It commits published state after the output adapter
accepts the event batch. Linux owns the devices, physical activation
checks and calibration persistence. [Motion issue](https://github.com/aapokaapo/JoyShockRust/issues/14) · [Mapping issue](https://github.com/aapokaapo/JoyShockRust/issues/15)

## Portable keyboard and mouse routing

2026-11-26. Keep gesture state, deadlines, shared-key ownership, stick
zones and touchpad pointer actions in the mapping crate. The bridge
supplies timestamps and resolves host key names when it loads a profile.
Mapping returns key changes and relative motion through an output sink.
It commits held keys after the sink accepts the batch. Per-session bitsets
and reusable event buffers keep report processing allocation-free.
[Mapping issue](https://github.com/aapokaapo/JoyShockRust/issues/15)

## Shared profile compilation and persistence

2026-11-26. Compile profiles in `joyshockrust-config` using the existing
motion and mapping rules and an injected key resolver. Linux builds
share an evdev key-name resolver. The bridge still decides whether a
profile's settings can be applied to its running session.

Stage writes beside the destination and use an exclusive directory
lock during the final comparison and publish for JoyShockRust writers.
New profiles use a no-clobber operation. Editor and game calibration
updates compare the original bytes under that lock. External applications
can write without acquiring the lock, so edits that race after the
comparison can still be replaced. Profile saving retains the TOML text
and uses a separate result for activation. The editor runs file operations
and control requests on a worker and leaves newer draft edits unsaved.
[Profile issue](https://github.com/aapokaapo/JoyShockRust/issues/16)

## Event-driven controller inventory

2026-11-26. Bind a read-only inventory stream beside the status socket
with the suffix `.inventory`. Limit access to the service user. The
inventory worker owns its udev monitor, enumeration and socket I/O. It
publishes an initial snapshot and subsequent changes, including when a
controller session is active. The tray reconnects and clears stale entries
on disconnect. An empty list, an unreadable node and an unavailable
inventory have distinct representations.

Version 1 frames have a request ID and a length. Snapshots carry a
worker instance ID and an increasing revision. The worker accepts eight
clients and bounds a snapshot to 128 controllers. It coalesces unsent
updates and closes a connection if a newer snapshot would replace a
partially sent frame. Handshakes and pending writes have a two-second
deadline. Legacy status, CLI diagnostics and control commands retain their
existing endpoints. [IPC issue](https://github.com/aapokaapo/JoyShockRust/issues/17)

## Desktop status subscription

2026-11-26. Add a private `.updates` endpoint beside the one-shot
status socket. Reuse the inventory transport's version, request IDs,
revision ordering, client limits and slow-reader policy. Existing
inventory frames keep their wire layout. Status frames carry the same
status fields as the one-shot reply.

The worker wakes the bridge for an initial snapshot. The bridge then
captures snapshots between report batches on state changes, with
successive updates coalesced to a 250 ms interval. It renders no
subscription snapshots when nobody is listening. Socket I/O for desktop
clients stays on the worker. The tray clears stale status on disconnect
and subscribes again after a restart. [IPC issue](https://github.com/aapokaapo/JoyShockRust/issues/17)

The IPC crate owns the shared Unix subscription client and server,
including connection limits and partial I/O. The bridge supplies udev
inventory and schedules status snapshots at report boundaries. Only
bridge builds enable the server feature. [Transport](../crates/joyshockrust-ipc/src/unix/subscriptions.rs)

## Typed desktop controls and editor drafts

2026-11-26. The editor keeps the parsed TOML document between structured
edits and preserves invalid raw drafts. The tray and editor send their
control commands through the existing IPC wire format. The gyro widgets
read both live fields from one reply, and IPC defines the value formats
for the status telemetry. The deterministic RWC sweep and detents are in
motion. [Profile issue](https://github.com/aapokaapo/JoyShockRust/issues/16) · [IPC issue](https://github.com/aapokaapo/JoyShockRust/issues/17)

2026-11-26. Decode addressed requests and unnamed trigger previews in
`joyshockrust-ipc`. The bridge retains socket addressing, validates
controller filters and dispatches typed commands at report boundaries.
The codec accepts existing raw, named and path-bearing profile packets.
Malformed addressed control messages receive the existing rejection reply
without changing the last profile result. Profile errors are reported
in profile queue order. Preview senders continue to receive no reply.
[Command codec](../crates/joyshockrust-ipc/src/control.rs) · [IPC issue](https://github.com/aapokaapo/JoyShockRust/issues/17)

## ADR-001 — Linux-first Rust 2024
**Accepted.** New implementation, not direct C++ port. Keep safe Rust and clear module boundaries.

## ADR-002 — hidraw as primary physical input
**Accepted.** No SDL3/JoyShockLibrary dependency in hot input path. udev discovery and kernel-driver coexistence require validation.

## ADR-003 — event-driven + deadlines
**Accepted.** Read on fd readiness; use deadline timers for timed mapping actions. No artificial global polling tick.

## ADR-004 — dedicated controller processing thread
**Accepted provisionally.** One owner for active controller state. The current bridge uses one active session in its readiness loop. Measure scheduling and latency before changing ownership.

## ADR-005 — pure deterministic motion library
**Accepted.** No I/O, clock access, threads, Tokio or per-sample allocations. Calibration persistence outside library.

## ADR-006 — separate control plane
**Accepted.** Unix socket IPC, TOML and systemd user service. The tray and editor are separate clients. The current bridge serves status and control descriptors in its readiness loop. Tokio stays outside that path.

## ADR-007 — output and visibility
**Accepted.** uinput initially, UHID researched for protocol emulation. Per-game environment filtering preferred when proven; no claim of universal HID/evdev hiding.

## ADR-008 — provisional performance goals
**Accepted as targets, not evidence.** See `TESTING_AND_PERFORMANCE.md`.

## Phase 0 findings and open decisions

Reviewed 2026-11-22. The existing ADRs stand. Source revisions and physical validation requirements are recorded in the [reference analysis](REFERENCE_ANALYSIS.md).

- **Device and interface.** The pinned Linux driver matches USB Sony `054c:0df2` and expects report `0x01` at 64 bytes. The target firmware, actual interface number and endpoint, Edge-specific buttons and physical kernel coexistence still need capture. Select by udev USB ancestry and corroborate with raw fd identity and descriptor evidence. [Linux probe and IDs](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-playstation.c#L2823-L2907) · [USB parser branch](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-playstation.c#L1432-L1453)
- **Timebase.** Preserve raw device ticks and optional receive time separately. Decide cadence ranges and reset/gap thresholds after reviewing continuous captures. Modular wrap is deterministic to test. Missed input and repeated sensor timestamps must be observable. [Linux device time conversion](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-playstation.c#L1546-L1562)
- **Calibration.** Keep raw sensor counts until the device-specific conversion has been validated. Linux and SDL use different gyro bias and gain calculations. Choose a conversion after checking the USB feature reply, known orientations and reference motions. Keep factory calibration, runtime bias estimation and bias persistence separate. [Linux calibration](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-playstation.c#L1052-L1112) · [SDL calibration](https://github.com/libsdl-org/SDL/blob/402fc52af4e731184ad6a704068b5ccd27d8f1b8/src/joystick/hidapi/SDL_hidapi_ps5.c#L617-L675)
- **Permissions and visibility.** Verify active-seat and headless read access and keep the kernel driver bound. Treat physical/virtual visibility as backend-specific. Device access and filter behavior remain open for the target host. [systemd active-seat ACL](https://github.com/systemd/systemd/blob/781d9d0789379d1ea1f2ecefb804d41e9c8b6c38/src/udev/udev-builtin-uaccess.c#L108-L163) · [SDL filter](https://github.com/libsdl-org/SDL/blob/402fc52af4e731184ad6a704068b5ccd27d8f1b8/include/SDL3/SDL_hints.h#L897-L913)
- **Workspace and licensing.** Begin with a pure types crate and an input parser crate with no external dependencies. Choose the project distribution license before incorporating external implementation or third-party captures. Record provenance for all shared fixtures. See the [workspace proposal](IMPLEMENTATION_PLAN.md#phase-1--minimal-workspace-and-parser) and [licensing notes](REFERENCE_ANALYSIS.md#licensing-and-reuse).

For changes, add a dated ADR with context, alternatives, consequences and validation plan.

## Live editor input previews

2026-11-24. The first touchpad preview polled the bridge status socket
and used the latest touch positions from the same decoded reports as the
touch mappings. The editor draws those positions over its draft grid
independently of profile activation. The touch snapshot distinguishes
finger release from connection loss.
The touchpad preview projects zone boundaries and contact positions
onto the same tapered surface so both follow the illustrated pad.
Buttons and Touchpad share the bundled DualSense SVG. Touchpad crops the
artwork in view-box coordinates so the grid stays aligned when resized.
The editor applies valid dimensions to the draft when the row or column
value changes and retains the live preview across those edits.
Response charts reuse the bridge's stick travel and projected gyro speed
and apply the editor's draft curve settings to those inputs.

2026-11-26. Normal editor previews share a single versioned
`.preview` subscription per window while any preview widget is mapped.
The bridge owns HID acquisition and captures ordered normalized buttons,
sticks, triggers and touch points in a 96-report ring. Calibrated IMU
values are included once per snapshot. A worker sends snapshots to
desktop clients at a 16 ms publication interval during active input.
Clients consume unseen reports by sequence number. If a client lags
past the retained window or the session changes, Flick Stick drops its
state and waits for the stick to return to neutral before rearming. The
existing calibration windows keep their dedicated controller readers.
[Telemetry issue](https://github.com/aapokaapo/JoyShockRust/issues/18) · [Preview verification](TESTING_AND_PERFORMANCE.md#editor-telemetry-verification)

## D-pad remapping

2026-11-24. The bridge expands the physical hat into cardinal directions
at the mapping boundary. It combines mapped outputs into the virtual hat
after processing base rules, layers and touchpad targets. Opposite
directions cancel on their axis.

## Analog and adaptive triggers

2026-11-24. Per-trigger profile settings define two analog stages with
separate pull and release points. The editor uses one continuous action
per stage and retains legacy threshold strings and gesture bindings.
The bridge sends opt-in resistance on connection and on every profile
apply, including an identical reapply. It addresses only configured
actuators and actuators it needs to clear. Trigger-only HID reports leave
rumble and lights under kernel control. DualSense and Edge use the same
trigger framing in the reference implementation reviewed 2026-11-24.
The CLI can test either side without a JoyShockRust profile. The user
confirmed resistance on DualSense and DualSense Edge. On Edge, the
active onboard profile's **Trigger Effect Intensity** was **Off** during
the failed test. Enabling it restored resistance.
[Linux report framing](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-playstation.c#L1235-L1306) · [DualSense payload reference](https://github.com/x-iso/FlexInput/blob/6efeb8945f2edcb4591c7920d02915b6579cee8a/crates/devices/src/gyro.rs#L2418-L2457)
[DualSense and Edge detection](https://github.com/nowrep/dualsensectl/blob/d3ae2fa272e1bf9a5c08a0ded3f374b40f7c73ac/main.c#L346-L364) · [Trigger reports](https://github.com/nowrep/dualsensectl/blob/d3ae2fa272e1bf9a5c08a0ded3f374b40f7c73ac/main.c#L795-L882)

2026-11-24. The editor sends trigger previews asynchronously through the
local control socket. The bridge writes the selected side in the
control event, leaving the profile, virtual device state and last
reload status alone. Closing the editor or switching drafts requests
restoration of the active profile's effects. A new controller session
starts with the active profile.

2026-11-24. Trigger travel uses the bridge's raw normalized input
snapshot. Polling starts when the chart is mapped, including when the
user selects a trigger in an inspector that is already visible. The
Partial band shows suppression from the Full Pull threshold when stage
overlap is disabled. The focused editor sends the selected trigger's draft
thresholds through the control socket and refreshes them while the
chart is mapped. The bridge applies the existing hysteresis at report
cadence and queues a detent on a stage transition or when the selected
trigger reaches its travel limit. The limit cue rearms one percentage
point below the limit. The preview
expires when the editor stops refreshing it. It uses the controller
haptics worker with USB PCM and evdev rumble fallback.

2026-11-24. Full Pull selects an analog trigger or a digital output in
the editor. An analog selection uses the travel limit for saturation.
The chart draws the same scaling as a blue live marker alongside the
physical position.
Digital stage thresholds and preview gates use percentages of the
configured travel. The chart plots the range and stage bands on one
physical axis. The profile retains prior routing and threshold
semantics for legacy settings.

## Optional desktop device access

Reviewed 2026-11-24. Ship separate hidraw and uinput fallback rules for
active-seat installations where diagnostics reports a permission error.
The hidraw rule matches the HID parent name for the supported Sony
products on USB or Bluetooth. The kernel uses a bus, vendor and product
prefix when naming those devices. Both rules rely on the distribution's
seat-late ACL processing and leave device mode assignment to the
distribution. Keep the optional runtime touchpad grab as the way to
avoid duplicate desktop pointer input. [Linux HID naming](https://github.com/torvalds/linux/blob/7d0a66e4bb9081d75c82ec4957c50034cb0ea449/drivers/hid/hid-core.c#L2944-L2948) · [systemd seat-late rule](https://github.com/systemd/systemd/blob/781d9d0789379d1ea1f2ecefb804d41e9c8b6c38/rules.d/73-seat-late.rules.in#L10-L16) · [Device access setup](../README.md#optional-device-access-rules)

## Project license

2026-11-23. JoyShockRust uses MIT for its own source and documentation.
Retain upstream notices for any reused material and document its source
before importing it. [Project license](../LICENSE) · [Third-party notices](../THIRD_PARTY_NOTICES.md)

## Desktop profile selection

The tray profile submenu controls the loaded profile. The editor's own
picker controls the file being edited and asks before discarding a draft.
Save & Apply remains the action that applies the draft to the bridge.
When run with an optional startup profile, the bridge remembers successful
live profile selections in a separate file next to the startup profile.
An explicit unload is remembered as default mappings. The startup file
is still the target of a startup profile reload and serves as fallback
if a remembered profile cannot be opened or validated.

2026-11-26. A single bridge worker reads and compiles live profile
requests with the shared configuration crate and persists the active
selection after the bridge adopts it. The report loop owns adoption
and publishes the new active profile immediately. The command reply
and last reload result follow the persistence attempt. Persistence
errors are logged and the adopted profile remains active. One profile
operation runs at a time with up to four queued requests. Excess
requests receive the existing rejection reply. Status and emulation
commands can proceed during profile preparation and persistence.
[Profile worker](../crates/joyshockrust-linux/src/reload/profile_work.rs) · [Profile reload acceptance](TESTING_AND_PERFORMANCE.md#profile-reload-acceptance)

Gamepad and gyro mouse selections are process-local and independent.
The master switch suppresses both outputs while retaining the selections.
Status exposes the master, individual choices, and effective output states.

2026-11-29. The tray remembers the master, gamepad and gyro mouse switches
the user sets in `$XDG_CONFIG_HOME/joyshockrust/outputs`, replacing the file
atomically after the bridge accepts each change. Each new bridge process
the tray sees, identified by its status stream instance, receives the
remembered choices once outputs are not paused. Individual switches are
sent before the master is turned off, and after it is turned on, because
the bridge rejects them while the master is off. Switches the user has
never changed keep the bridge's startup choice. The bridge itself stays
free of desktop state.

## Bridge-owned calibration sessions

2026-11-26. Before this change the tray paused outputs, started the
calibration window and resumed outputs when the window exited. The window
started its own measurement and save processes. A tray crash could leave
outputs paused, and the resume discarded a pause the user had set
before calibrating. [Calibration issue](https://github.com/aapokaapo/JoyShockRust/issues/19)

The bridge now owns the session. It listens on a stream socket next to
the reload socket (`reload.sock.calibration`) and serves one session at
a time. A second client receives `busy`. The connection is the
session's lifetime. The calibration window sends `begin` with the
session kind and controller node. The bridge then asks its main loop
for an output lease through a bounded channel and wake descriptor,
like the profile worker. Nothing is added to the per-report path. The
main loop pauses outputs and records whether they were already paused.
When the session ends, it restores that state. This happens on `end`,
window exit or crash (end of stream), idle timeout and measurement
failure. It never resumes blindly. While a lease is held, a resume
request from the tray or CLI is rejected. A pause request is applied and
becomes the state to restore.

Measurements run in worker processes started from the bridge
executable with the existing `--gyro-calibration --measure` and
`--calibrate-game --measure-stick` modes. The workers exit with the
bridge thread that started them. The session forwards their progress as
typed messages and kills them on cancel, disconnect or timeout. Each
completed measurement gets a number. Save requests name that number,
and the bridge saves the values it recorded, not values sent by the
client. A save for an earlier or unknown measurement is rejected as
stale. Starting a new measurement invalidates the previous one. Gyro
bias storage and RWC profile writes use the same functions as the CLI.

Bounds: 5 seconds for the `begin` request and for each lease change,
30 seconds for a gyro measurement, 10 minutes for an RWC sweep, and
10 minutes without a request while nothing is measuring. Session IDs
start from a clock-derived value, so IDs differ across bridge restarts.
A lease lives only in bridge memory. If the bridge restarts, the window
sees end of stream and reports that calibration was cancelled. The new
bridge starts with outputs unpaused, and the next `begin` starts a new
session. Leases require automatic discovery, so the session socket is
not served when the bridge runs against a fixed hidraw path.

The tray only launches the window. The editor's calibration windows
require a running bridge. The CLI calibration modes are unchanged.

## Desktop process lifecycle

2026-11-23. The input bridge stays supervised by systemd in the user
session. The separate tray process owns the StatusNotifierItem menu and
uses the bridge's existing control and status interfaces. Put the login
preference in XDG autostart, which launches the same tray unit as the
application menu. Systemd serializes launches of the tray unit. The
tray's Quit action stops the bridge before its menu disappears. Both
services stop with the graphical session. A tray restart is ordered
after a simultaneous bridge restart, so the tray can start the bridge
when opened without propagating a stop job during a tray restart.
Desktop polling and command execution stay outside the input process.
[systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html)
· [graphical-session.target](https://www.freedesktop.org/software/systemd/man/latest/systemd.special.html#graphical-session.target)
[XDG Autostart](https://specifications.freedesktop.org/autostart-spec/latest/)
· [StatusNotifierItem](https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/)

2026-11-27. The application menu entry now starts the oneshot
`joyshockrust-launch.service`. It wants and follows the tray unit and asks
the running tray, over a socket in `$XDG_RUNTIME_DIR`, to start the bridge
and show the editor. The login autostart entry the tray writes still starts
only the tray unit, so logging in does not open a window. Each part starts
only when it is not already running. Starting an active unit is a no-op for
the bridge and tray units. The tray holds an exclusive lock in the runtime
directory, so a second tray process exits. The profile editor is a unique
GApplication on the session bus, so a second editor process presents the
open window and exits. Calibration windows keep their separate non-unique
application ID. The tray's files sit outside the bridge's runtime directory
because systemd removes that directory when the bridge stops.
[GApplication uniqueness](https://docs.gtk.org/gio/class.Application.html)
· [systemd.service Type=oneshot](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html#Type=)

2026-11-29. The tray keeps running when no StatusNotifierWatcher is
available, for example at login before the panel has registered one or on
GNOME without an AppIndicator extension. Before this, the tray exited with
`Watcher(ServiceUnknown)`, so the launch unit started neither the bridge
nor the editor. The tray now still starts the bridge and serves launcher
requests, and its icon appears when a watcher registers. Inside the launch
unit, the launcher no longer starts the tray directly as a fallback, because
systemd would kill it with the oneshot unit's control group. It reports the
tray unit's failure instead.
[ksni assume_sni_available](https://docs.rs/ksni/0.3.7/ksni/struct.TrayServiceBuilder.html#method.assume_sni_available)
· [systemd.exec INVOCATION_ID](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#%24INVOCATION_ID)

2026-11-24. The desktop launcher uses the editor's bundled DualSense SVG.
The user installation places it in the `hicolor` fallback theme.
[Icon Theme Specification](https://specifications.freedesktop.org/icon-theme-spec/latest/)

The running profile editor uses the desktop entry's application ID
so Wayland shells can associate its window with the installed icon.
[XDG Shell application ID](https://wayland.app/protocols/xdg-shell#xdg_toplevel:request:set_app_id)

For tray RWC calibration, the bridge ends its active output session
before acknowledging the pause and keeps serving control requests.
Discovery resumes with the existing profile and controller filter.
Since 2026-11-26 the bridge owns the calibration session. See
[Bridge-owned calibration sessions](#bridge-owned-calibration-sessions).
The calibration window opens the selected hidraw node read-only and
watches it through a bounded nonblocking source on the GTK main loop.
It handles navigation presses only while focused. Options remains
available to the measurement worker. The review screen uses the same
RWC calculation as the save command.
The window runs the same Flick Stick sweep as the interactive CLI.
Measurement emits line-delimited status on readiness and Options
transitions. Measurement and saving are separate commands. The
save command validates and atomically updates the profile.

The tray also offers controller gyro calibration. A dedicated measurement
reads the selected controller without creating a virtual pointer, using
factory calibration and the same five-second stationary window as gyro
startup and the controller shortcut.
Saving is explicit and stores the residual bias by stable controller ID.
The bridge reads that correction when opening gyro output. A saved
correction takes precedence over optional session-start estimation.

2026-11-23. An opt-in physical hold binding starts the stationary
estimator after the button is released and the start cue has time to
settle. The report loop hands off persistence and feedback through
bounded queues. Calibration cues and RWC detents use native USB
actuator PCM. An audio worker finds the playback device under the
same USB parent as the active controller. It sends 48 kHz four-channel
PCM and keeps the audible channels silent. Bluetooth actuator streaming
is pending hardware validation. RWC detents use the angular sweep
before conversion to mouse counts. The diagnostic command uses the same
PCM player and angular detector for standalone testing.
Gyro calibration completion uses a longer, higher-amplitude double pulse.
A separate ready cue follows activation of both virtual outputs. A worker
handles these cues using USB PCM or evdev rumble so playback stays outside
report processing.

[USB audio descriptor](https://github.com/nondebug/dualsense/blob/02338358b6b4be2d64dbf661ae2a47842156cfcf/lsusb-descriptor-info.txt#L143-L156) · [Actuator channel routing](https://github.com/nondebug/dualsense/blob/02338358b6b4be2d64dbf661ae2a47842156cfcf/web-haptics-polyfill/README.md#L19-L24)

The editor is a separate native window. Its controller diagram
selects a physical input, and the inspector edits keyboard and mouse
gestures and base gamepad remaps. Advanced TOML preserves access to
the rest of the profile schema. The editor uses the bridge CLI for
validation and applying profiles. New profiles use a no-clobber save.
Existing profiles use the bridge's validated atomic replacement.
The desktop editor uses the native Wayland window backend.
2026-11-23. The physical-control selection and target-picker pattern
was inspired by the DualSense Tester profile page.
[DualSense Tester mapping page](https://github.com/daidr/dualsense-tester/blob/5bc7ecee9f9bd09c7a562b5f0f2cbc0c35c710f9/src/router/DualSenseEdge/views/_Profile/pages/CustomButtonMapping.vue)

The editor groups buttons, stick response and gyro aim into separate
pages. The visual response preview shows the same radial power curve
that the bridge uses for virtual gamepad axes. Each stick may override
the shared profile exponent. The game calibration fields write only
when both values and their ratio pass validation.
[DualSense Tester stick settings](https://github.com/daidr/dualsense-tester/blob/5bc7ecee9f9bd09c7a562b5f0f2cbc0c35c710f9/src/router/DualSenseEdge/views/_Profile/pages/JoystickSensitivity.vue)

2026-11-23. The editor uses GTK 4 and libadwaita for adaptive navigation,
preference rows, feedback and dialogs. Only the controller outline and
curve plots use custom drawing. The toolkit handles system appearance.
[GNOME Human Interface Guidelines](https://developer.gnome.org/hig/patterns/index.html)

The editor’s Touchpad page updates the existing grid and region TOML.
Resizing rejects a dimension change if it would invalidate a cell
referenced by gamepad, keyboard or gyro bindings. Touch and click reuse
the keyboard gesture editor. Gyro uses the profile's single activation
binding. Moving a simple touch binding keeps the existing sensitivity
and calibration settings. Button, trigger and chord bindings remain
editable in Advanced TOML. Saving uses the bridge's existing validation.

The stick keyboard dialog writes into the existing `keyboard.sticks`
records and validates the proposed profile through the bridge. Direction
keys and both zone radii are edited together. The bridge is responsible
for enforcing radius ordering and the requirement for a movement key
when a zone uses keep sprint. The dialog keeps existing deadzone and
direction hysteresis settings.

The profile editor can choose the virtual gamepad identity. A live
change replaces the virtual gamepad and preserves the physical input
session. Profiles without a type use the startup identity. Analog
partial-only trigger gestures use two hysteresis gates and suppress
partial tap actions if the same pull reaches the full stage by default.
The per-trigger `keyboard.keep_partial` setting keeps the lower gate
active through full travel when enabled.

The Gyro tab sets the aim reference frame per profile. Device-axis
gyro aim is the default. Fusion uses an estimate of gravity to project
the bias-corrected gyro rates before pointer scaling. Live changes reset
the reference frame and timing without reopening the virtual mouse.

Aim modes follow JoyShockMapper's `GYRO_SPACE` options and Steam Input's
turn axis choices: local yaw (`gyro`), local roll, local yaw and roll
combined, player turn and lean, and world turn and lean. Local combined
uses the length of the yaw and roll rates with the sign of the larger one.
Player space takes only the direction from gravity and limits rotation
far from the turn or lean axis with a relax factor of 2, about ±60°, so
gravity error never bends the aim. World turn keeps the earlier fusion
projection. The old `sensor-fusion` name is migrated to `world-turn`. World lean
projects onto the horizontal axis in the controller's yaw-roll plane.
Pitch uses the device X axis in local and player space and the horizontal
X projection in world space. Gravity modes fall back to the matching
local axis until gravity is known. The editor shows a description and a
shaded 3D controller model with each space's axes. The model follows the
bridge's live calibrated IMU preview: gyro rates rotate it, the
accelerometer pulls its tilt toward gravity with a 0.4 s time constant,
and its heading recentres over about 3 s because there is no magnetometer.
The preview carries only the latest reading, so the editor integrates it
over the time between updates and restarts from gravity after a 100 ms
pause. Without live data it plays a demonstration sway, which stays
still when GTK animations are disabled. A square panel beside the model
shows the mouse movement this rotation produces in the selected space. It
feeds the same readings, or rates and gravity derived from the
demonstration pose, into the motion crate's `process_aim` with the
gyro mouse's pointer signs. The cursor drifts back to the centre over
about 1.5 s and leaves a 3 s trail, so the shape of the motion stays visible. The axis signs assume PlayStation device axes, with Y up
and Z toward the player when the controller is flat, and still need a
physical check for roll and lean.
[GyroWiki player space article, reviewed 2026-11-29](http://gyrowiki.jibbsmart.com/blog:player-space-gyro-and-alternatives-explained),
[JoyShockMapper 3.2.1 changelog](https://github.com/Electronicks/JoyShockMapper/blob/master/CHANGELOG.md)

The Gyro tab edits the profile’s single activation binding. Its button,
touch, chord and trigger choices use the bridge’s existing profile schema.
The touchpad’s cell editor edits the same binding for single touch inputs.

The gyro editor offers 0–20 sliders for fine adjustment and text fields
for the full 0–100 profile range. Opening a profile or typing a value
above 20 keeps the recorded sensitivity and caps only the slider position.
Linking uses the horizontal value as the starting point and edits both
TOML values together. The link switch is part of the editor session. The gyro acceleration
switch is saved with the profile. Disabling it retains the configured
curve and keeps applying the minimum-speed cutoff. The default cutoff
of 0.2°/s suppresses small residual bias after calibration. An explicit
zero retains unfiltered slow aim. Speed-dependent gain uses the average
speed over the same device-time interval as the integrated aim delta,
so the gain is independent of which end of the interval is faster.

The status reply includes a display filename and, when known, the
active profile's absolute path as encoded bytes. RWC uses the exact path
to preselect a destination even when profiles share a filename. Live
loads carry path metadata and the TOML bytes. The bridge still accepts
legacy name-only and name-free loads. Rejections preserve the current
profile identity, and unloading clears it.

Each physical source with keyboard or mouse bindings has an exclusive
route in `keyboard.button_output`. A keyboard route may also send mouse
buttons and scrolling. Loading migrates older profiles without routes, so
a bound button no longer reaches the virtual gamepad as well. A claimed source
is filtered before virtual gamepad remapping so another source can still
send the same virtual target. Trigger claims cover both the digital button
and the analog axis. D-pad claims preserve any remaining component of a
diagonal. Chord and layer activation still read physical input.

The editor captures one physical keyboard key in the focused Wayland window.
The GTK Wayland backend adds 8 to the Linux keycode, so the editor removes
that offset and serializes the evdev key name already accepted by the bridge.
Esc, a click in the window or a 10-second timeout dismisses the capture
without changing the binding. **Unbind** clears it explicitly.
[GTK 4.18.6 Wayland key delivery, checked 2026-11-24](https://github.com/GNOME/gtk/blob/4.18.6/gdk/wayland/gdkseat-wayland.c#L1423-L1433)
