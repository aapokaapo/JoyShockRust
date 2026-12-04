# JoyShockRust — development guide

JoyShockRust maps a DualSense or DualSense Edge on Linux to a virtual
gamepad, keyboard or mouse. It supports USB and Bluetooth, a background
user service, a tray and a native Wayland profile editor. The project draws
on behavior from JoyShockMapper.
[JoyShockMapper](https://github.com/Electronicks/JoyShockMapper)

## License

JoyShockRust’s original source and documentation are available under the
[MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md)
for JoyShockMapper attribution and dependency licensing.

## Mission
Correct controller behavior first; then low input-to-output latency, low jitter, low CPU/memory overhead, maintainability, and feature parity. Prefer a small working vertical slice to a broad unfinished rewrite.

## Locked decisions
- Rust stable, edition 2024; Linux first.
- Direct **hidraw** controller acquisition for DualSense and DualSense Edge over USB or Bluetooth.
- Event-driven report acquisition (`epoll`/nonblocking reads or equivalent), plus deadline-based timers for timed actions. **No global periodic polling loop by default.**
- One active controller session owns input, motion and output state.
- Platform-agnostic, deterministic `joyshockrust-motion` crate; no I/O or runtime dependencies.
- Linux `uinput` for keyboard/mouse/generic gamepad, and investigate `UHID` for protocol-faithful virtual controllers.
- Local Unix socket control plane, TOML profiles and a systemd user service. The tray and editor run separately.
- No Tokio in the hot path; use it in the control plane only if warranted.
- Controller hiding through launch-environment settings is **optional, per-game, backend-specific**, never presumed universal.

## Documentation

- Installation: the [combined desktop setup](#install-the-service-tray-and-editor-together),
  or the separate [user service](#systemd-user-service) and
  [desktop tray](#desktop-tray) instructions. For removal, see
  [Uninstall](#uninstall).
- Current development focus: the
  [implementation plan](docs/IMPLEMENTATION_PLAN.md#current-status).
- What is implemented and how it was checked: the
  [feature matrix](docs/FEATURE_MATRIX.md) and
  [current acceptance priorities](docs/TESTING_AND_PERFORMANCE.md#current-acceptance-priorities).
- A visual tour of the profile editor: the
  [editor screenshot gallery](docs/EDITOR_SCREENSHOTS.md).
- Development: the [repository instructions](AGENTS.md),
  [architecture](docs/ARCHITECTURE.md) and [local checks](#local-checks).

Use `test` for changes under validation and `main` for accepted changes.

Read in this order before changing the design:

1. [AGENTS.md](AGENTS.md)
2. [Product requirements](docs/PRODUCT_REQUIREMENTS.md)
3. [Architecture](docs/ARCHITECTURE.md)
4. [hidraw input](docs/INPUT_HIDRAW.md)
5. [Motion contract](docs/MOTION_CONTRACT.md)
6. [Output and visibility](docs/OUTPUT_AND_VISIBILITY.md)
7. [Implementation plan](docs/IMPLEMENTATION_PLAN.md)
8. [Testing and performance](docs/TESTING_AND_PERFORMANCE.md)

The original project investigation is recorded in the
[Phase 0 reference analysis](docs/REFERENCE_ANALYSIS.md). The
[decision log](docs/DECISIONS.md) keeps the design decisions.

## Status

The current focus is physical acceptance of the desktop controls and the
latest button routing, gyro and Flick Stick changes. Earlier user tests
confirmed controller input, reconnect and rumble on USB and Bluetooth,
Xbox Series virtual output, Steam filtering and a four-turn game calibration
run. See the test record for their scope. Hardware sign-off for the current
editor and calibrated aim, game-specific compatibility and measured
performance baselines remain open.

[Implementation plan](docs/IMPLEMENTATION_PLAN.md#current-status) · [Feature matrix](docs/FEATURE_MATRIX.md) · [Acceptance priorities](docs/TESTING_AND_PERFORMANCE.md#current-acceptance-priorities)

## Local checks

From the workspace root with stable Rust, rustfmt and Clippy installed. The
Linux bridge also needs `pkg-config` and the libudev development files
(`libudev-dev` on Debian/Ubuntu or `systemd-devel` on Fedora).
Workspace checks include the editor and need the GTK 4 and libadwaita
development packages listed under [Installation](#installation).

Install the formatter for the Cargo toolchain you use:

- Fedora-packaged Cargo: `sudo dnf install rustfmt`.
- Rustup-managed Cargo: `rustup component add rustfmt` from the workspace root.

The Fedora package `fmt` is a C++ formatting library. Use
`cargo fmt --version` to verify that Cargo can find rustfmt.

```sh
cargo fetch --locked
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline --workspace
cargo run --locked --offline -p joyshockrust-input --example replay
```

The example replays synthetic packets and prints a Cross press and release alongside device time.

## USB capture and live diagnostics

The default test suite replays 300 stationary reports from a wired DualSense
Edge in `crates/joyshockrust-input/tests/fixtures/dualsense_edge_usb.bin`.
The replay checks neutral controls, forward timestamps, and stationary IMU
ranges using nominal sensor scales. To run just the capture test:

```sh
cargo test -p joyshockrust-input --test usb_replay replays_captured_dualsense_edge_usb
```

On Linux, pass the readable hidraw node for the wired controller to the live dump.
It prints decoded controls, raw IMU counts, and the rate inferred from each
forward device timestamp interval.

```sh
cargo run -p joyshockrust-input --example live_usb_dump -- /dev/hidrawN
```

## TOML profiles

Start with the [example profile](profiles/dualsense-edge.toml):

```sh
cargo run --locked -p joyshockrust-linux -- --check-profile profiles/dualsense-edge.toml
cargo run --locked -p joyshockrust-linux -- --profile profiles/dualsense-edge.toml
```

Profiles require `version = 1`. The optional `[gyro]` table enables the gyro
mouse. Its `aim_mode` picks the gyro space: `gyro` (local yaw, the
default), `local-roll`, `local-combined`, `player-turn`, `player-lean`,
`world-turn` or `world-lean`. The optional `[gyro.binding]` table takes `mode` and `input`. Modes are
`hold`, `disable-while-held`, `toggle`, `tap-hold`, `double-tap`, `chord`
and `trigger`. Input names a digital button, a touch region, a chord, or an
analog trigger, depending on the mode. The [gyro-except-L2 profile](profiles/gyro-except-l2.toml)
keeps gyro aim enabled until the digital L2 button is pressed.
Use `joyshockrust-linux --install-profile SOURCE [DESTINATION]` to validate
a saved preset and copy it into place, preserving its comments and formatting.
The default destination is `$XDG_CONFIG_HOME/joyshockrust/profile.toml`, or
`$HOME/.config/joyshockrust/profile.toml` when `XDG_CONFIG_HOME` is unset or
relative. The command creates parent directories as needed and replaces an
existing regular file. Symbolic link destinations are rejected. Reload the
running service to apply the installed profile.

The profile is loaded at startup. Use `--reload-profile` or
`systemctl --user reload joyshockrust.service` for a synchronous reload
result. Invalid edits preserve the last valid configuration. A manually
started bridge with reload support can also reload on SIGHUP. Choose the
profile or the equivalent CLI mapping flags for that run. You can still
pass a hidraw path with `--profile`.

Set horizontal and vertical gyro sensitivity independently in the
`[gyro]` table.

```toml
[gyro]
sensitivity_x = 12.0
sensitivity_y = 2.0
```

Each axis defaults to 4 counts per degree and accepts values from 0 to 100.
A value of 0 disables gyro motion on that axis. A sensitivity-only change
keeps the existing gyro mouse and calibration. Flick Stick has its own
sensitivity setting.

With the user service running, load a preset into the active bridge.

```sh
"$HOME/.local/bin/joyshockrust-linux" --load-profile profiles/gyro-except-l2.toml
```

This replaces the live mappings and gyro settings as a complete profile.
The service replies after applying or rejecting it. Loading a preset or
reloading the startup profile keeps the current controller selection.
A profile that omits `[bridge].gamepad` uses the startup gamepad identity.
The service remembers the loaded file or the **Default mappings** choice
across restarts. If the remembered file cannot be loaded, it falls back to
the startup profile. Use `--unload-profile` to select default mappings and
clear profile-driven gyro and keyboard/mouse button output. Use
`--reload-profile` to read and select the startup profile from disk.
`--install-profile` writes the preset to disk.

Use `[bridge]` for virtual output settings such as Xbox Series output
and rumble.

```toml
[bridge]
gamepad = "xbox-series"
rumble = true
```

The gamepad options are `generic`, `xbox360` and `xbox-series`. The profile
sets the startup identity, rumble and `virtual_gamepad` default. A live
profile can select a different gamepad identity. Loading a profile
without a gamepad choice restores the startup identity. To switch
virtual gamepad emulation for the current process, use
`joyshockrust-linux --set-gamepad off` or `--set-gamepad on`. The command
keeps the physical controller session, gyro and keyboard mappings active.
The selected state persists through reconnects and profile loads.

### Bindable controller inputs

Use these exact lowercase names in TOML profiles.

| Controls | TOML names |
|---|---|
| Face buttons | `cross`, `circle`, `square`, `triangle` |
| Shoulder buttons | `l1`, `r1` |
| Digital trigger presses | `l2`, `r2` |
| Stick clicks | `l3`, `r3` |
| System buttons | `create`, `options`, `ps`, `mute` |
| Whole touchpad click | `touchpad` |
| DualSense Edge function buttons | `fn-left`, `fn-right` |
| DualSense Edge rear paddles | `paddle-left`, `paddle-right` |
| D-pad directions | `dpad-up`, `dpad-right`, `dpad-down`, `dpad-left` |

All listed digital inputs are valid as `remap_buttons` sources and as
`layer_remaps` sources or modifiers. The button names above the D-pad
row also work in `gyro.binding.input` for digital activation modes, in
`gyro.calibration_hold.button`, in `keyboard.bindings.button` and
`keyboard.bindings.chord`, and as keys in `[keyboard.button_output]`.
The four D-pad directions work in keyboard button bindings, keyboard
chords and `[keyboard.button_output]`. A diagonal activates its two
cardinal inputs independently. On the virtual D-pad, perpendicular
outputs combine into a diagonal and opposite outputs cancel on their axis.

For analog trigger travel, use `l2` or `r2` in
`keyboard.bindings.trigger` or in a gyro binding with `mode = "trigger"`.
Append press and release thresholds, as in `r2:0.60:0.40`. Keyboard
trigger bindings can also specify separate full-pull thresholds, as in
`l2:0.45:0.35:0.95:0.85`. A keyboard chord uses the `trigger:` prefix
for an analog member, as in `chord = ["l1", "trigger:r2:0.60:0.40"]`.

With a configured `[touchpad]` grid, `touch:ROW:COLUMN` and
`click:ROW:COLUMN` are also valid keyboard button or chord inputs.
Gyro activation and gyro chords accept `touch:ROW:COLUMN`. Rows and columns
start at 1. For example, `input = "l1,touch:1:2"` with `mode = "chord"`
requires L1 and a touch in the second column of the first row.

Virtual gamepad targets for `remap_buttons`, `layer_remaps` and
`[[touchpad.regions]]` are `cross`, `circle`, `square`, `triangle`,
`l1`, `r1`, `l3`, `r3`, `create`, `options`, `ps`, and the four D-pad directions.
The generic virtual gamepad also emits digital `l2` and `r2` targets.
Analog axes are independent of button remaps.

### Controller selection

The controller settings file is
`${XDG_CONFIG_HOME:-$HOME/.config}/joyshockrust/controller.toml`.
Its optional `transport` and `model` fields default to `"auto"` and
`"any"` so USB and Bluetooth DualSense and DualSense Edge are eligible.
Values for `transport` are `"usb"`, `"bluetooth"` and `"auto"`.
Values for `model` are `"dualsense"`, `"dualsense-edge"` and `"any"`.
Profiles do not select controllers.

The bridge saves the last selected controller's HID ID as
`last_controller_id` when it can read the ID. At startup it prefers that
controller if it is available, otherwise it uses the first usable
controller in discovery order. Without a match it stays running, reports
`controller=waiting`, and connects when an eligible controller appears.
Only one controller is active at a time.

Run `joyshockrust-linux --list-controllers --show-controller-id` to list
connected controllers and find their HID IDs. Compare the listed hidraw
paths with `active_hidraw` in `--status` to identify the current device.
Use `--select-controller ID` to select a device
in a running discovery service or use `any` to clear the live ID filter.
Add a model or transport flag to change those filters in the same command.

```sh
joyshockrust-linux --select-controller any --controller-model dualsense-edge --auto-transport
```

The command retains the loaded profile. Changed model and transport
filters are saved to the controller settings file. An explicit ID filter
waits for that controller for the current run. The next process treats
the last active ID as a preference and can fall back to another controller.
Controller selection also works before a profile is loaded. For a manual
run, start the bridge with `--reload-socket PATH` and pass that path as
the final argument to `--select-controller` or `--load-profile`.
To override the settings at startup for a single run, use `--usb`, `--bluetooth`,
`--auto-transport`, `--controller-model MODEL` or `--controller-id ID`.

### Keyboard and mouse profiles

Every physical button, D-pad direction or trigger with a binding in
`[[keyboard.bindings]]` needs a route in `[keyboard.button_output]`.
A route is exclusive. For example, `cross = "keyboard"` keeps physical
Cross out of virtual gamepad passthrough and allows keyboard gestures
for that source, which may also send mouse buttons or scroll. Use
`"mouse"` for a source that sends only mouse buttons and scrolling. For
L2 or R2, the route also suppresses the analog gamepad axis. Touch
regions and chords need no route. When the bridge or editor loads an
older profile without routes, it adds `"keyboard"` for each bound source
that sends a keyboard key and `"mouse"` for the rest, and saves the
file.

The [gyro and keyboard example](profiles/gyro-keyboard.toml) enables gyro
mouse and Flick Stick, maps the left stick to WASD, and assigns three gestures
on Cross to three keys. `[bridge].virtual_gamepad = false` runs the
profile with keyboard and mouse output.

```toml
[[keyboard.bindings]]
button = "cross"
tap = "KEY_SPACE"
hold = "KEY_LEFTSHIFT"
double_tap = "KEY_R"
```

Targets are Linux `KEY_*` names. Each binding reads a physical button or
a direction such as `dpad-up`. A diagonal activates both matching
directions. A hold-only binding presses its key immediately. When a
binding combines tap and hold, a release before `hold_ms` counts as a
tap and a longer press activates the hold. Two short releases less
than `double_tap_ms` apart trigger the double-tap action. A single tap
waits for that window when a double-tap binding is configured. Both
settings are optional positive integers in milliseconds and default to
200 and 300 respectively. Tap outputs hold the virtual key briefly so
games can observe the press.

Give `tap`, `hold`, or `double_tap` an array of distinct keyboard keys or
mouse buttons to send a shortcut or modified click. Ctrl, Shift, Alt and
Meta are pressed first and released last. An output that another active
binding still holds stays down.

```toml
[[keyboard.bindings]]
button = "create"
tap = ["KEY_LEFTCTRL", "KEY_TAB"]
```

```toml
[[keyboard.bindings]]
button = "r1"
tap = ["KEY_LEFTSHIFT", "BTN_LEFT"]
```

Use `trigger` in place of `button` for an analog L2 or R2 binding.
The editor uses named stages such as `l2:partial` and `l2:full`.
Set that side's boundaries under `[triggers.l2]` or `[triggers.r2]`.

```toml
[triggers.l2]
thresholds = [45, 35, 95, 85] # Partial pull, partial release, full pull, full release in percent
travel_limit_percent = 60
keep_partial = false
adaptive = { mode = "resistance", start = 3, strength = 3 }

[[keyboard.bindings]]
trigger = "l2:partial"
hold = "KEY_Q"
```

Set `travel_limit_percent` from 1 to 100. Stage thresholds are percentages
of that travel. For virtual gamepad routing, set `full_pull_exclusive = true`
and choose a `full_button`. An omitted target uses the matching analog
trigger. The targets `l2` and `r2` select an analog axis; any other target
uses the two digital stages and allows `partial_button`.
`full_travel_percent` scales only the analog trigger output and keeps the
stage thresholds on the full physical travel. Changing the Full Pull
output in the editor converts it to `travel_limit_percent`.

A trigger binding can also give its own thresholds instead of a stage
name. The optional suffix sets the engagement and release thresholds on a
scale from 0 to 1. The defaults are 0.45 and 0.35. Bindings at different
thresholds can overlap, so a deeper pull can add a second key. For a
partial-only binding, add a second pair of thresholds, for example
`l2:0.45:0.35:0.95:0.85`. It uses the first pair for the lower edge and
the second pair to switch to the full stage. A full pull suppresses the
partial tap during that pull by default. To keep the partial stage
active through full travel, set `l2 = true` or `r2 = true` under
`[keyboard.keep_partial]` for the relevant trigger.

```toml
[[keyboard.bindings]]
trigger = "l2:0.35:0.25"
hold = "KEY_Q"
```

Button and trigger gestures also accept `BTN_LEFT`, `BTN_RIGHT`,
`BTN_MIDDLE`, `BTN_SIDE` and `BTN_EXTRA`. For example, hold the left
mouse button while pulling R2 past its configured threshold.

```toml
[[keyboard.bindings]]
trigger = "r2:0.6:0.4"
hold = "BTN_LEFT"
```

These gestures are sent by **JoyShockRust Button Mouse**, which also
works in profiles with gyro disabled. Gyro and Flick Stick movement
continue through **JoyShockRust Gyro Mouse** when enabled.

Set `tap` or `double_tap` to a scroll action to emit one mouse wheel
step. Directions are `up`, `down`, `left` and `right`.

```toml
[[keyboard.bindings]]
button = "dpad-up"
tap = { scroll = "up" }

[[keyboard.bindings]]
button = "dpad-down"
tap = { scroll = "down" }
```

Use `hold` to repeat a wheel step while the binding stays pressed.
`scroll_repeat_ms` sets the interval in milliseconds and defaults to 100.
A hold-only binding starts immediately. A binding that also has a tap or
double-tap action starts scrolling at its `hold_ms` threshold.

```toml
[[keyboard.bindings]]
button = "dpad-right"
hold = { scroll = "right" }
scroll_repeat_ms = 80
```

Use `[keyboard.touch_scroll]` to scroll by swiping the touchpad. Each
configured axis emits one wheel step per specified distance in touchpad
coordinate units. Omit an axis to disable it. In one-finger mode, the
bridge follows the same finger until it lifts.
Set `fingers = 2` to scroll from the midpoint between two touches. Lifting
either finger ends the swipe. The default is `fingers = 1`.
Use `invert_vertical` and `invert_horizontal` to reverse the corresponding
touch swipe direction. Both default to `false`. Button-bound wheel actions
keep their configured directions.
Set `axis_lock = true` to scroll along only one axis per swipe. The first
wheel step selects the axis. If both axes reach a step in the same
report, the one with more steps wins, with ties favoring vertical.
Without the lock, a diagonal swipe can scroll on both axes.

```toml
[keyboard.touch_scroll]
fingers = 2
vertical_step = 120
horizontal_step = 180
invert_vertical = true
axis_lock = true
```

Use `[keyboard.touch_pointer]` to move the virtual pointer with one
finger. The sensitivity on each axis defaults to 0.5 counts per touchpad
unit. Allowed values are 0–100, and 0 disables movement on that axis.
Set `invert_x = true` or `invert_y = true` to reverse the corresponding
pointer axis. These settings affect pointer movement only and both
default to `false`.
Set `motion_threshold` to suppress small initial movements. The pointer
begins moving when the finger exceeds that distance from its starting
position. It uses the current report's motion and discards earlier
movement. The threshold is in touchpad units and defaults to 0 (off).
Combine this with `fingers = 2` under `[keyboard.touch_scroll]` to move
the pointer with one finger and scroll with two.

```toml
[keyboard.touch_pointer]
sensitivity_x = 0.5
sensitivity_y = 0.5
motion_threshold = 10
tap_to_click = true
two_finger_tap_to_click = true
tap_window_ms = 200
tap_max_travel = 40
```

`tap_to_click` enables one-finger clicks, with `BTN_LEFT` as the default
output. `two_finger_tap_to_click` enables two-finger clicks, with
`BTN_RIGHT` as the default output. Both settings are off by default
and can be enabled independently. Use `tap_button` or
`two_finger_tap_button` to change the corresponding output to
`BTN_LEFT`, `BTN_RIGHT`, `BTN_MIDDLE`, `BTN_SIDE` or `BTN_EXTRA`.
For example, `two_finger_tap_button = "BTN_MIDDLE"` sends a middle click
when two-finger taps are enabled. Both tap gestures use
`tap_window_ms`, a positive whole number that defaults to 200. A tap
must be shorter than this window from first contact to final lift.
Each finger must stay within `tap_max_travel` touchpad units of its
starting point. This radial distance defaults to 40 and can be set to 0
to require stationary contacts. A scroll step or mechanical press on the
pad cancels the tap.

If the desktop also uses the physical controller touchpad, set
`grab_touchpad = true` under `[keyboard]` in the profile. Loading or
unloading the profile updates the reservation immediately. The CLI flag
`--grab-touchpad` requests the reservation for the entire run. The bridge
reserves only the active controller's native touchpad evdev node. Touch
input still reaches the profile through hidraw.

```toml
[keyboard]
grab_touchpad = true

[keyboard.touch_pointer]
```

`native_touchpad_grab_requested` shows the effective request and
`native_touchpad_grabbed=true` confirms the reservation. If access fails,
the bridge logs the reason and continues serving the profile.

Load the [desktop touchpad profile](profiles/touchpad-desktop.toml) for
one-finger pointing, left and right tap clicks, and two-finger scrolling.
Press the physical pad and move one finger to drag. This profile requests
the native touchpad grab.

```sh
"$HOME/.local/bin/joyshockrust-linux" --load-profile profiles/touchpad-desktop.toml
```

Use `--unload-profile` to exit the desktop profile. To switch virtual
gamepad output independently, use `--set-gamepad off` or `--set-gamepad on`.

Use `chord` in place of `button` or `trigger` to require two active
inputs. Either press order works. The second input completes the chord,
and releasing either input ends it. Separate bindings for the member
inputs run independently. Chords accept buttons, D-pad directions and
touchpad regions. Use a `trigger:` prefix for analog travel.

```toml
[[keyboard.bindings]]
chord = ["l1", "trigger:r2:0.6:0.4"]
hold = "BTN_RIGHT"
```

Use `[[keyboard.sticks]]` to bind an analog stick. This example uses
`KEY_LEFTSHIFT` in the outer zone and keeps the current WASD direction
held while entering or leaving that zone.

```toml
[[keyboard.sticks]]
side = "left"
deadzone = 0.2
deadzone_release = 0.15
direction_hysteresis_deg = 5.0
up = "KEY_W"
left = "KEY_A"
down = "KEY_S"
right = "KEY_D"
outer = { key = "KEY_LEFTSHIFT", threshold = 0.8, release = 0.7 }
```

`side` accepts `left` or `right`. Radius is measured from the center,
with 1.0 representing full deflection along an axis. Direction keys engage
above `deadzone` and release at or below `deadzone_release`. The release
value can be anywhere from zero to `deadzone` and defaults to `deadzone`.
Diagonals can hold two direction keys. Set `direction_hysteresis_deg` to
reduce switching near the straight-to-diagonal boundary. For example,
5° adds the second key at 27.5° from a straight axis and holds it until
the angle falls below 17.5°. The default is 0°. Valid values are below
22.5°. The outer
key engages at `threshold` and releases at `release`. The separate
release threshold prevents flickering near the boundary. A profile can
omit `outer` for direction keys alone.

If the game uses the same key to toggle sprint on and off, add
`mode = "toggle"` to `outer`. This sends a short key press each time
the stick enters or leaves the outer zone, including a return to center.
WASD follows the stick throughout. Start with sprint off in the game.
JoyShockRust tracks the stick zone, so games that cancel sprint on their
own can fall out of sync. A toggle key must be exclusive to its zone.
In `profiles/gyro-keyboard.toml`, change or remove the Cross `hold`
binding if Left Shift is the toggle key.

Use `mode = "keep_sprint"` when the game ends sprint by itself once the
movement keys are released. The outer zone sends one short press per
continuous movement. Backing off or changing direction while a stick
direction remains mapped keeps that sprint going. Releasing all mapped
stick directions re-arms the next sprint, including on return to center.
This mode also requires an exclusive sprint key. The default mode is
`hold`.

For a game that runs by default and holds Shift to walk, add an
`inner` zone to the same `[[keyboard.sticks]]` table as the WASD
bindings.

```toml
[[keyboard.sticks]]
side = "left"
deadzone = 0.2
up = "KEY_W"
left = "KEY_A"
down = "KEY_S"
right = "KEY_D"
inner = { key = "KEY_LEFTSHIFT", threshold = 0.5, release = 0.6 }
```

Load the complete [keyboard walk profile](profiles/keyboard-walk.toml)
into the running service.

```sh
"$HOME/.local/bin/joyshockrust-linux" --load-profile profiles/keyboard-walk.toml
```

When the stick leaves its deadzone, the inner zone engages at or below
`threshold`. It stays engaged until the radius reaches `release` or
movement returns to the deadzone. If omitted, `release` defaults to
`threshold + 0.1`, capped at 1.0. These values must satisfy
`deadzone < threshold < release <= 1`. WASD continues to follow the
stick across the zone boundary, including diagonals.

Use `mode = "toggle"` if Shift toggles walking. This pulses Shift on both
entry and exit. Use `mode = "keep_sprint"` if one press should last until
movement stops and the game resets the mode on its own. This pulses once
per continuous movement. Pulse keys must be exclusive to their zones.
An `inner` and an `outer` binding can coexist on the same stick. Each
has its own thresholds and timing.

Keyboard mappings can be reloaded. Changing the virtual gamepad setting
requires a restart. If the game also detects the physical gamepad, use
the applicable [per-game visibility settings](#per-game-sdl-controller-visibility).

### Touchpad regions

Add a `[touchpad]` grid to a version 1 profile for DualSense or DualSense
Edge over USB or Bluetooth. This example splits the surface into two halves
and gives each half a separate touch and click binding.

```toml
[touchpad]
columns = 2
rows = 1

[[touchpad.regions]]
column = 1
row = 1
touch = "cross"
click = "square"

[[touchpad.regions]]
column = 2
row = 1
touch = "circle"
click = "triangle"
```

Rows and columns start at 1 in the top-left corner. The grid supports up to
25 cells, and a 1×1 grid covers the whole surface. Each region can define
`touch`, `click`, or both. Targets use the same virtual gamepad button names
as button remaps. Digital `l2` and `r2` targets are available with generic
output.

Both contacts can hold their respective touch targets. Moving across a
boundary updates the held touch buttons. Pressing the pad also holds the
click target from the first active contact slot until the pad is released.
If that cell has no click binding or there is no active contact, the
ordinary `touchpad` button mapping applies. Region targets go directly to
the virtual gamepad and may share a target with a physical button. Region
changes can be applied with `--load-profile` or a service reload.
[Touchpad acceptance test](docs/TESTING_AND_PERFORMANCE.md#touchpad-grid-acceptance)

#### Touch region as a gyro input

This version 1 profile enables gyro aim while either finger touches the
right half of the pad.

```toml
version = 1

[touchpad]
rows = 1
columns = 2

[gyro.binding]
mode = "hold"
input = "touch:1:2"
```

`touch:ROW:COLUMN` selects a cell in the same grid used for gamepad
bindings. Both coordinates start at 1. A cell can control gyro with or
without its own `[[touchpad.regions]]` entry. Leaving the cell or lifting
the last finger releases the input. Use `disable-while-held` to turn gyro
aim off during the touch. Touch regions also work with `toggle`, `tap-hold`,
`double-tap` and `chord`. For example, `input = "l1,touch:1:2"` with
`mode = "chord"` requires both inputs. The existing `touchpad` input
selects the physical click.

#### Touchpad regions as keyboard and mouse inputs

Use `touch:ROW:COLUMN` or `click:ROW:COLUMN` as `button` in a keyboard
binding. Either finger can activate a touch input. A click input uses
the first active contact at the moment the pad is pressed and keeps
that region until release. Tap, hold and double-tap work for both.
The grid can be shared with gyro and gamepad mappings.

```toml
[touchpad]
rows = 1
columns = 2

[[keyboard.bindings]]
button = "touch:1:1"
hold = "KEY_TAB"

[[keyboard.bindings]]
button = "click:1:2"
hold = "BTN_LEFT"
```

## Device diagnostics

Run the following from your local desktop session to list supported
DualSense and DualSense Edge hidraw nodes across USB and Bluetooth and
check access to them and `/dev/uinput`.

```sh
cargo run --locked -p joyshockrust-linux -- --diagnose --auto-transport --controller-model any
```

Append a hidraw path to check that node directly. Diagnostics opens the
devices as the current user and exits without creating virtual outputs.
If the controller is listed as `readable` and `/dev/uinput` reports
`read-write open OK`, the current device permissions are sufficient.

Use `--diagnose --profile PATH` to check a specific profile before
starting or restarting the bridge. It prints the effective controller
filter and labels supported controllers outside that filter as
`excluded by controller filter`. An optional `--bluetooth` or
`--auto-transport` overrides the controller settings file's transport for this check.
Add `--show-controller-id` when you need to see individual HID IDs.

Use `--benchmark-reports COUNT` for a bounded live bridge benchmark. It
reports processing, host and device report interval percentiles plus
timestamp discontinuity counts after handling the requested count.
Use `--benchmark-timeout SECONDS` to set the report collection deadline.
The summary also reports CPU time and the process's peak resident memory.
[Live benchmark instructions](docs/TESTING_AND_PERFORMANCE.md#live-bridge-benchmark)

### Optional device access rules

Install only the rule for the node that reports `Permission denied`.
Valve's Steam device rules already cover these HID devices and uinput
when the corresponding rules are installed. The fallback rules use
`uaccess` for the active local seat. [Valve hidraw rules](https://github.com/ValveSoftware/steam-devices/blob/22ec85e5ff5ea2e15c56d71a41bcbef46356cd60/60-steam-input.rules#L40-L50) · [Valve uinput rule](https://github.com/ValveSoftware/steam-devices/blob/22ec85e5ff5ea2e15c56d71a41bcbef46356cd60/60-steam-input.rules#L4-L5)

- For `/dev/hidrawN`, install the DualSense and DualSense Edge rule,
  reload udev rules, then unplug and reconnect USB or disconnect and
  reconnect Bluetooth.

  ```sh
  sudo install -Dm644 dist/udev/70-joyshockrust-hidraw.rules /etc/udev/rules.d/70-joyshockrust-hidraw.rules
  sudo udevadm control --reload-rules
  ```

- For `/dev/uinput`, install the rule and retrigger the uinput device.
  If the node is missing, load the kernel module first with
  `sudo modprobe uinput`. Access to this node allows the local user to
  create virtual keyboards, mice and gamepads.

  ```sh
  sudo install -Dm644 dist/udev/70-joyshockrust-uinput.rules /etc/udev/rules.d/70-joyshockrust-uinput.rules
  sudo udevadm control --reload-rules
  sudo udevadm trigger --action=add --subsystem-match=misc --sysname-match=uinput
  sudo udevadm settle
  ```

Repeat diagnostics as your normal desktop user. A headless or lingering
service without an active seat needs its own device access policy. For
duplicate touchpad pointer movement, use the [profile's session-scoped
touchpad grab](#touchpad-regions). The [optional rumble
rule](#virtual-gamepad-on-linux) covers the separate physical evdev
force-feedback node.

## Installation

Run these commands from the repository root as your desktop user. Stop
any bridge or tray processes you started manually. The bridge build
requires stable Rust, `pkg-config` and libudev development files
(`systemd-devel` on Fedora or `libudev-dev` on Debian/Ubuntu).

For the desktop installation, use a Wayland session and install GTK 4
and libadwaita 1.5 or newer with their development packages
(`gtk4-devel libadwaita-devel` on Fedora or
`libgtk-4-dev libadwaita-1-dev` on Debian/Ubuntu). If diagnostics reports
a permission error, see the [optional device access rules](#optional-device-access-rules).
The controller illustration uses the system GdkPixbuf SVG loader.

### Install the service, tray and editor together

Copy and run this block to install or update the desktop setup. It starts
both user services and adds JoyShockRust to the application menu. Existing
profiles remain in place. Without a profile, the bridge uses default
mappings.

```sh
(
  set -e
  config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
  data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-linux
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-tray
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-editor
  install -Dm644 dist/systemd/joyshockrust.service "$config_dir/systemd/user/joyshockrust.service"
  install -Dm644 dist/systemd/joyshockrust-tray.service "$config_dir/systemd/user/joyshockrust-tray.service"
  install -Dm644 dist/systemd/joyshockrust-launch.service "$config_dir/systemd/user/joyshockrust-launch.service"
  install -Dm644 dist/desktop/io.github.aapokaapo.JoyShockRust.desktop "$data_dir/applications/io.github.aapokaapo.JoyShockRust.desktop"
  install -Dm644 crates/joyshockrust-editor/assets/dualsense.svg "$data_dir/icons/hicolor/scalable/apps/io.github.aapokaapo.JoyShockRust.svg"
  systemctl --user daemon-reload
  systemctl --user restart joyshockrust.service joyshockrust-tray.service
)
```

For a headless setup, use the [systemd user service](#systemd-user-service)
instructions. To add desktop controls to an existing bridge, use the
[desktop tray](#desktop-tray) instructions.

### systemd user service

Install or update just the bridge and its user unit.

```sh
(
  set -e
  config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-linux
  install -Dm644 dist/systemd/joyshockrust.service "$config_dir/systemd/user/joyshockrust.service"
  systemctl --user daemon-reload
  systemctl --user restart joyshockrust.service
)
```

View the service log with `journalctl --user -u joyshockrust.service -f`.

The service starts with default mappings when the startup profile is
absent. Controller selection and `--load-profile` are available in that
state. To set up a startup profile, create or edit
`${XDG_CONFIG_HOME:-$HOME/.config}/joyshockrust/profile.toml` and run
`systemctl --user reload joyshockrust.service` to load the changes. The
command waits for the result and exits with an error if the bridge rejects
the profile. The journal includes the rejection reason. Reload
keeps the virtual gamepad. Changing gyro settings may recreate the mouse
and restart its calibration. If the profile is invalid or unreadable at
startup, the service stops. Correct the profile, check it with
`joyshockrust-linux --check-profile PATH` using the profile file, then
start the service again.
Use `systemctl --user enable joyshockrust.service` to start it with the
user manager, or `systemctl --user stop joyshockrust.service` to stop it.
The service needs the same hidraw and uinput access as a manual run.

### Desktop tray

Use this block if the [bridge and its user unit](#systemd-user-service)
are already installed. It adds or updates the tray, GTK editor, tray
unit and desktop launcher.

```sh
(
  set -e
  config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
  data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-tray
  cargo install --locked --root "$HOME/.local" --path crates/joyshockrust-editor
  install -Dm644 dist/systemd/joyshockrust-tray.service "$config_dir/systemd/user/joyshockrust-tray.service"
  install -Dm644 dist/systemd/joyshockrust-launch.service "$config_dir/systemd/user/joyshockrust-launch.service"
  install -Dm644 dist/desktop/io.github.aapokaapo.JoyShockRust.desktop "$data_dir/applications/io.github.aapokaapo.JoyShockRust.desktop"
  install -Dm644 crates/joyshockrust-editor/assets/dualsense.svg "$data_dir/icons/hicolor/scalable/apps/io.github.aapokaapo.JoyShockRust.svg"
  systemctl --user daemon-reload
  systemctl --user restart joyshockrust-tray.service
)
```

The tray starts the bridge and shows the connection icon and decoded
report rate in Hz. Opening **JoyShockRust** from the application menu
starts the bridge, the tray and the profile editor, each only if it is
not already running. If the editor is already open, its window is brought
forward instead of opening a second one. From a terminal, run
`systemctl --user start joyshockrust-launch.service` for the same result,
or `systemctl --user start joyshockrust-tray.service` to start only the
tray and the bridge. **Start with system** starts only the tray and the
bridge at login.
On Bluetooth, the same row shows the battery icon and the percentage
while discharging. Under **Active controller**, open the submenu to
choose a connected controller with an HID ID or select **Automatic**.
The running bridge sends controller list updates to the tray on hotplug.
Controllers without access or an HID ID appear as disabled entries.
Under **Active profile**, open the submenu to load a different
profile from `$config_dir/joyshockrust/profiles/` or choose **Default
mappings** to unload it. The user service restores the last active
profile or the explicit **Default mappings** choice on restart. If a
remembered file cannot be loaded, it falls back to the startup profile.
**Quit JoyShockRust** stops the bridge and closes the tray.

**Gamepad and gyro mouse** is the master switch. With it off, both
outputs are disabled and the **Gyro mouse** and **Gamepad emulation**
choices are grayed out. Turning the master back on restores the two
selections. Enabling gyro mouse on a profile without gyro settings uses
the default gyro mapping. These settings apply for the life of the
bridge process. The corresponding CLI flags are
`--set-emulation-master`, `--set-gyro-mouse` and `--set-gamepad`, each
followed by `on` or `off`.

**Profile editor** opens the editor on the active file when available.

![JoyShockRust profile editor showing the DualSense layout and keyboard bindings for Cross](docs/screenshots/editor-buttons.png)

The [editor screenshot gallery](docs/EDITOR_SCREENSHOTS.md) also shows stick
mapping, touchpad regions, gyro settings and the Advanced TOML view.

Use the profile dropdown inside the editor to open a saved profile or
choose **New profile**. Use **Save & Apply** to make a profile active.
The editor follows the system’s light or dark appearance. The page
switcher moves to the bottom when the window is narrow.
Select a physical control on the DualSense diagram. The selected control
has a filled highlight and an outline. The Edge Fn buttons are under L3
and R3, with the matching paddles below them. Configure touch and
click actions in **Touchpad**. Existing whole-touchpad click bindings
can be edited in **Advanced**.
Choose one **Output type** per physical button.
For digital buttons, **Keyboard** and **Mouse** support separate tap, hold and double-tap
actions and suppress that physical button on the virtual gamepad.
For a keyboard action, choose **Bind key…** and press the desired key.
While the editor waits, press **Esc** or click anywhere in its window to
cancel. Listening also ends automatically after 10 seconds. Use
**Unbind** to remove a key or mouse button. Mouse buttons are selected
from the dropdown. The same key listener is available for stick directions,
stick zones and touchpad gestures.
**Virtual gamepad** shows the base remap where available. Changing type
removes actions from the previous type. Choose **No action** to clear a
gesture or **Same as controller** to remove the base remap. Existing
TOML profiles retain their original routing until you choose an output
type for the button. Use **Advanced** for chords and layers.

Select L2 or R2 and choose its **Full pull** output first. In **Virtual
gamepad** mode, **Same as controller** routes the analog axis to the
matching virtual trigger. Selecting either virtual trigger uses the
**Trigger travel limit (%)** as the point of maximum output. The
engagement and release controls apply to digital stages.

Selecting a non-trigger button, key or mouse button enables **Partial
pull** as an optional second action. The travel limit is editable in
all output modes. At a 60% travel limit, an analog trigger reaches
maximum at 60% physical travel and an 80% digital Full Pull engages at
48% physical travel. Release thresholds use the same scale. **Keep
partial action at full pull** lets both digital actions stay active.
Trigger bindings with their own thresholds can be edited in **Advanced**.

The **Trigger travel** chart shows the configured range and the selected
trigger's live physical position in gray. The blue marker shows the
scaled travel, reaching 100% at the configured limit. A band for each
assigned digital stage shows its thresholds. Solid lines mark engagement,
dashed lines mark release, and the lighter band shows the gap between
them. The Partial band turns gray from the Full Pull threshold when
**Keep partial action at full pull** is off. While the editor is focused,
entering or leaving either stage plays a short haptic tick on the
controller. Reaching the travel limit also plays a tick, including with
analog output. Valid threshold edits take effect in this preview immediately.

Under **Adaptive trigger**, choose **Resistance** and set the start zone
and strength for the selected trigger, or choose **Off**. The editor
previews these changes immediately on the controller connected to the
running bridge. **Save & Apply** keeps them in the active profile.
Closing the editor or switching the draft restores the active profile's
effects. Reconnecting also applies the active profile. The bridge needs
write access to hidraw.

On DualSense Edge, enable **Trigger Effect Intensity** in the
controller's active onboard profile. When this is **Off**, a successful
HID write can still produce no resistance. Set the rear L2 and R2
travel sliders to the longest setting for the test. To isolate the
effect from your JoyShockRust profile, close the bridge and test each
trigger separately.

```sh
cargo run --locked -p joyshockrust-linux -- --test-adaptive-triggers left
cargo run --locked -p joyshockrust-linux -- --test-adaptive-triggers right
```

The test applies resistance for eight seconds and then clears it. If
multiple controllers are connected, append the desired `/dev/hidrawN`.

In **Touchpad**, set the number of rows and columns, select a grid
cell, and assign separate virtual gamepad buttons to **Touch** and
**Click**. The preview and draft grid update as you change the dimensions.
The preview highlights the selected zone and tracks up to two fingers on
the active controller. Choose **No action**
to clear a mapping. Clear or update the
bindings in any cells you want to remove before shrinking the grid.
The **Keyboard and mouse** groups assign tap, hold and double-tap actions
separately for touch and click.

Under **Gyro → Gyro activation**, choose an activation mode and select
a **Touch region** as its input. Clearing the binding leaves configured
gyro aim always on.

The **Sticks** page previews each stick's response curve. The gray dot
shows physical travel and the blue dot shows travel after applying the
draft exponent. Each
exponent ranges from 0.25 to 4.00 in 0.05 increments. An exponent of 1.00
is linear. A lower exponent increases response near the center. The
profile keys are `stick_curve_left` and `stick_curve_right`, and an
omitted key leaves that stick linear. Under each stick,
open **Keyboard mapping** to assign direction keys and configure the
inner and outer zones. Each zone offers **Hold**, **Toggle** and **Keep
sprint**. Set the engage radius as a fraction of full deflection and
leave the release radius empty to use the bridge default. Select
**Update Mapping** to validate the settings and return to the profile,
then **Save & Apply** to load them into the running bridge.

Under **Gyro → Aim input → Aim mode**, choose **Gyro aim** for
controller-axis aiming or **Sensor fusion aim** for gravity-referenced
aiming. Gyro aim is the default. Fusion estimates up from gyro and
accelerometer readings while aim movement comes from gyro rotation.
Use **Save & Apply** to switch modes in the running bridge.

In **Gyro → Gyro activation**, choose **Always active** or select a
physical button, touch region, two-input chord, or analog trigger. The
available modes include enabling or disabling while held and toggling
on a press, tap, or double tap. The analog trigger mode lets you set
separate press and release thresholds.

The **Gyro** page has matching horizontal and vertical sensitivity
sliders. Enable **Link horizontal and vertical** to use one slider and
one numeric field for both axes. Linking copies the horizontal value to
the vertical axis. Turning the link off lets you adjust them separately
again. Saving stores both axis values in the profile. The sliders cover
0–20 counts per degree in increments of 0.1.
Type any value from 0 to 100 in the fields, using a decimal point or comma.
For values above 20, the field shows the actual sensitivity and the slider
rests at its upper limit. Edit RWC
and in-game sensitivity in the **Game calibration** text fields.
Changing these settings creates a `[gyro]` section if needed, which
enables the profile's gyro mouse.

Under **Gyro response**, set a minimum aim speed and the start and end
speeds for acceleration, in degrees per second. The acceleration
multiplier ramps up between those speeds and caps at the selected value.
Turn off **Gyro acceleration** to suspend the boost while retaining its
settings. **Minimum speed** still applies independently. Its default of
0.2°/s filters small residual movement after calibration. Set it to 0 to
use every measured movement.
The gyro response chart compares projected aim speed with the configured
threshold and acceleration curve and a linear reference. The gray dot
shows live aim speed using the bridge's active projection. The blue dot
shows the speed after applying the draft threshold and acceleration.
The chart describes the response before axis sensitivity and game
calibration. **Live calibrated IMU**
shows angular velocity on three read-only sliders, one per controller axis.
Zero is at the center. The sliders reach their ends at ±180°/s and the
numeric readouts still show faster turns. Acceleration is displayed in g.
The readings include factory calibration and the stationary gyro bias
currently applied by the bridge.

Under **Sticks → Flick Stick → Flick Stick input**, choose **Off**,
**Left stick** or **Right stick**. The selected stick controls horizontal
mouse turns and its virtual gamepad axes stay centered. **Engagement**
sets the required stick travel and **Flick duration** controls how fast the
first turn completes. The defaults are 90% and 100 ms.
**Axial threshold** snaps the initial flick to
the nearest cardinal direction inside the chosen angle, with a smooth
transition outside it. The default is 4°. While the stick is held,
**Steering sensitivity** scales subsequent turns from their physical
angle changes. Its default is 0.50, so a 30° movement after the flick
turns the camera about 15° with a calibrated profile. At 0, only the
initial flick moves the camera. At 1, held steering uses the full
sensitivity. Separate charts compare the initial turn and held steering
to a linear reference. The live stick preview shows both the gray physical
input and blue adjusted angle on the same diagram, with the configured
engagement ring.

Open the profile actions menu to **Validate Profile** or **Save** to
disk. The editor uses the same validation rules as `--check-profile`.
If the file changed since you opened it, reopen it before saving again.
**Save & Apply** saves the profile and sends that version to the running
bridge. If activation fails, the editor reports where it saved the file
and shows the active profile when available. Use Ctrl+S to save or
Ctrl+Shift+S to save and apply.

Select **Calibrate game sensitivity (RWC)** while a controller is connected. The tray opens the Wayland
calibration window, and the bridge pauses virtual outputs while the window
is open. Closing the window restores the outputs as they were before
calibration. If you had paused them, they stay paused. During measurement, the right stick uses its physical
angle with full resolution near the cardinal directions. Enter the game's
mouse sensitivity and select **Start Measurement**. Wait for **Ready**, then focus the game, aim at a landmark
and press Options with the right stick centered. The window shows when
measurement starts and whether the stick needs to be centered or more
movement is needed. Sweep the stick around its edge until the camera has
completed one or more whole turns and has returned to the landmark. Center
the stick and press Options again. Return to the calibration window and
enter the number of complete turns. The active profile is preselected if
its file is available. **Save game calibration** shows both the calculated RWC
and the in-game sensitivity. The RWC value updates when you change the
turn count. Choose another profile or use **Browse Profiles…**
to find a different file. Select **Save Calibration** to store the result.

In either calibration window, use **D-pad up/down** to move focus,
**Cross** to activate the focused button and **Circle** to close. In the
game calibration window, **D-pad left/right** adjusts the focused value
or changes the selected profile. **L1/R1** adjusts sensitivity in
smaller steps. Return focus to the calibration window after the in-game
measurement. The system file picker opened by **Browse Profiles…**
uses keyboard and mouse.

Select **Done** to resume the bridge with the same in-memory profile and
controller selection. To apply the saved calibration, select the
updated profile in **Profiles**. If the tray was interrupted and the
bridge is still paused, use **Resume virtual outputs** or run
`joyshockrust-linux --set-outputs resume`.

Check **Start with system** to enable desktop login startup. If you
previously enabled the bridge unit directly, run
`systemctl --user disable joyshockrust.service` once so the tray controls
login startup. The tray requires a StatusNotifierItem host. Some desktops,
including GNOME setups, may need an AppIndicator extension.

Query the running service with `$HOME/.local/bin/joyshockrust-linux --status`.
The command prints `controller=waiting` or `controller=connected` and
`gyro_configured=true` or `gyro_configured=false`. The `transport` field
reports `usb`, `bluetooth` or `none`. The `model` field reports
`dualsense`, `dualsense_edge` or `none`. The `selected_transport` and
`selected_model` fields show the effective filter even when the bridge
is waiting. `controller_id_configured` shows whether the filter requires
an individual HID ID. The gyro field describes
the loaded profile. A hold or toggle binding can still suppress mouse output.
The `battery_state` and `battery_percent` fields report the controller's
latest battery reading. The percentage is an estimate in coarse steps.
A missing reading is shown as `none`, including when the controller is
disconnected. When factory calibration and a sample are available, the
`imu` field contains gyro X/Y/Z in °/s followed by acceleration X/Y/Z in g.
The active stationary bias is applied to the gyro values.
The `reports_decoded` and `reports_rejected` fields count HID decoder
results for the current connection. The `report_rate_hz` field estimates
decoded reports per second using host time after the first successful read
batch. It shows `none` until at least a second has elapsed and a later
batch has supplied a valid report. The counters reset to zero on disconnect.
The `report_full_batches` field counts batches that read all 32 report
slots, including any parser rejections.
`uinput_gamepad_batches` and `uinput_mouse_batches` count synchronized
event batches successfully submitted by the gamepad and gyro mouse.
`uinput_keyboard_batches` and `uinput_mouse_button_batches` count batches
from the keyboard and button mouse, including wheel steps. Both include timer-driven events and
releases sent on profile reload. All four counters reset on disconnect.
`controller_sessions_started` and `controller_sessions_ended` count
session transitions since the bridge process started.
The `last_reload` field reports `not_attempted` when a startup profile path
is configured, or `unavailable` when no path has been set. It reports
`applied` or `rejected` after a profile update. To reload the startup file directly, run
`$HOME/.local/bin/joyshockrust-linux --reload-profile`.
The `profile_source` field shows which mappings are active. Its values
are `defaults`, `command_line`, `startup` and `loaded`. A rejected load
leaves the previously active source in effect.
The `active_hidraw` field reports the device path for the active session
and reads `none` while waiting for a controller.
`virtual_gamepad_enabled` shows the effective emulation setting, including
while the controller is disconnected.
`virtual_gamepad_sysfs` shows the current virtual gamepad's Linux sysfs
path when available and reads `none` when the device is absent.
The status and reload sockets are under `$XDG_RUNTIME_DIR/joyshockrust/`
and are removed when the service stops. A relative `XDG_RUNTIME_DIR` is
ignored.

### Older profile spellings

The bridge, tray and editor accept only the current profile format. When
they read a profile file that uses an older spelling, they rewrite it to
the current one and save it back, keeping comments and layout, and log
each change. The rewrites are:

| Older spelling | Current spelling |
| --- | --- |
| `gyro.aim_mode = "sensor-fusion"` | `"world-turn"` |
| `gyro.aim_mode = "local-yaw"` | `"gyro"` |
| `stick_curve = X` | `stick_curve_left = X` and `stick_curve_right = X` (an existing per-stick value wins) |
| `[bridge]` `transport`, `model`, `controller_id` | Removed; they were ignored. Controller selection is in `controller.toml`. |
| `full_travel_percent` with `full_pull_exclusive = true`, or next to `travel_limit_percent` | `travel_limit_percent` |
| A trigger binding whose thresholds equal a configured stage, such as `l2:0.95:0.85` | `l2:full`, or `l2:partial` for the four-value form |

A profile that cannot be saved, for example a read-only file, is still
loaded in the current spelling, and the log says why it was not saved.

## Uninstall

These steps apply to the user installation above. Run them as the user
who installed JoyShockRust. Use the same install root and XDG directories
you used during installation.

### Remove JoyShockRust and keep profiles and calibration

1. Save any open profile edits and close the editor and calibration
   windows. Stop any bridge or tray you started manually. If you installed
   the tray unit, stop it first so it cannot start the bridge again.
   Disable and stop the bridge while its unit file is still installed.

   ```sh
   systemctl --user stop joyshockrust-tray.service
   systemctl --user disable --now joyshockrust.service
   ```

2. Remove the installed user units, application launcher and login
   autostart entry. The systemd unit removes its runtime directory and
   sockets on stop. For manual runs, remove any leftover sockets at the
   paths you supplied to `--status-socket` and `--reload-socket` after all
   JoyShockRust processes have exited.

   ```sh
   config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
   data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
   rm -f -- \
     "$config_dir/systemd/user/joyshockrust.service" \
     "$config_dir/systemd/user/joyshockrust-tray.service" \
     "$config_dir/systemd/user/joyshockrust-launch.service" \
     "$config_dir/autostart/io.github.aapokaapo.JoyShockRust.desktop" \
     "$data_dir/applications/io.github.aapokaapo.JoyShockRust.desktop" \
     "$data_dir/icons/hicolor/scalable/apps/io.github.aapokaapo.JoyShockRust.svg"
   systemctl --user daemon-reload
   ```

3. Uninstall the Cargo packages. If you installed only the bridge, pass
   only `joyshockrust-linux`. For binaries installed by copying them
   manually, remove the corresponding executable copies instead.

   ```sh
   cargo uninstall --root "$HOME/.local" \
     joyshockrust-linux joyshockrust-tray joyshockrust-editor
   ```

4. If you installed any optional JoyShockRust udev rules, remove them and
   reload udev rules. Reconnect the controller to refresh its device
   permissions. The removal of the uinput rule applies when the device
   node is recreated, for example after a reboot. If you added
   `--launch-sdl` wrappers to
   Steam launch options or other launchers, remove those entries as well.

   ```sh
   sudo rm -f -- \
     /etc/udev/rules.d/70-joyshockrust-hidraw.rules \
     /etc/udev/rules.d/70-joyshockrust-uinput.rules \
     /etc/udev/rules.d/70-joyshockrust-rumble.rules
   sudo udevadm control --reload-rules
   ```

Your profiles, remembered controller and profile selection, and saved
gyro calibration are kept under
`${XDG_CONFIG_HOME:-$HOME/.config}/joyshockrust/`. To restore login startup
after reinstalling, turn on **Start with system** again in the tray.

### Also remove profiles and calibration

Run the steps above first. Back up any profiles or calibration you want
to keep. Then remove the JoyShockRust configuration directory. This
deletes the startup profile, saved profiles, controller preferences,
remembered active profile and per-controller gyro bias.

```sh
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
if [ -e "$config_dir/joyshockrust" ] || [ -L "$config_dir/joyshockrust" ]; then
  rm -rI -- "$config_dir/joyshockrust"
fi
```

Review and remove any JoyShockRust profiles you saved elsewhere, such as
files chosen in the editor or passed as explicit installation destinations.
If you built JoyShockRust from a source checkout, run `cargo clean` there
to remove its build artifacts. The source checkout can be deleted
separately after saving any local work.

## Virtual gamepad on Linux

Run the Linux bridge with read access to a DualSense or DualSense Edge USB hidraw node and
write access to `/dev/uinput`. With no arguments it uses udev discovery and
waits for the next connection when the controller is unplugged. Pass a
specific node to run a single session.

```sh
cargo run --locked -p joyshockrust-linux
cargo run --locked -p joyshockrust-linux -- /dev/hidrawN
```

The bridge exposes **JoyShockRust Virtual Gamepad** with standard buttons,
D-pad, sticks and analog triggers. It releases held controls when the input
session ends. Games can still see the physical controller. See the
[uinput and Steam acceptance tests](docs/TESTING_AND_PERFORMANCE.md#virtual-gamepad-acceptance).

For modern Xbox output, pass `--gamepad xbox-series` to expose
**JoyShockRust Virtual Xbox Series X|S Gamepad**. It advertises the wired
Xbox Series input ID, scales analog triggers to 0–1023, and maps the
DualSense Edge touchpad click to Xbox Share. Use `--gamepad xbox360` when
testing Xbox 360 compatibility. Both modes support TOML profiles, including
bindings that use the physical trigger buttons. The output mode applies
for the entire bridge run. Steam Input and Proton need hardware testing.

Add `--rumble` to forward game vibration to the connected physical
controller. The bridge uses the force feedback evdev node belonging to
the same controller, which must be writable. Look for
`Rumble forwarding ready` in the log. On each connection, the bridge
allows up to one second for the physical evdev node and its permissions.
If the node is still unavailable, the bridge reports the reason and starts
the virtual gamepad without rumble.
For a permission error in a local desktop session, the optional
[udev rule](dist/udev/70-joyshockrust-rumble.rules) grants active-seat
access to the force feedback nodes of supported DualSense controllers.

```sh
sudo install -Dm644 dist/udev/70-joyshockrust-rumble.rules /etc/udev/rules.d/70-joyshockrust-rumble.rules
sudo udevadm control --reload-rules
```

Disconnect and reconnect the controller to apply the rule. With the bridge
running and rumble ready, run the following in another terminal to request a
short pulse without launching a game.

```sh
cargo run --locked -p joyshockrust-linux --example rumble_test
```

If several JoyShockRust virtual gamepads are present, append
`-- /dev/input/eventN` to select the virtual event node. The test sends the
effect and you verify the physical pulse. If the pulse is missing, set
`JOYSHOCKRUST_RUMBLE_TRACE=1` when starting the bridge to log uploads and
playback writes. The example's `--physical /dev/input/eventN` option uses
the physical node from `Rumble forwarding ready` to exercise the kernel
driver directly.
[Rumble forwarding acceptance](docs/TESTING_AND_PERFORMANCE.md#rumble-forwarding-acceptance)

Add `--stick-curve 2` to soften small movements on both virtual gamepad
sticks. The radial curve preserves direction, center, and full travel.
Exponent 1 is linear. Values below 1 amplify small movement and values
above 1 reduce it. The accepted range is 0.25–4.

Use repeatable `--remap-button SOURCE=TARGET` options to change virtual
gamepad buttons, for example `--remap-button cross=circle --remap-button circle=cross`.
Rules use physical button names and apply simultaneously. Gyro bindings
continue to read physical buttons. Remapping L2 or R2 changes its digital
button. Analog trigger travel is forwarded independently.

Layer rules use a separate, repeatable `--layer-remap MODIFIER:SOURCE=TARGET`
option. For example, use `--layer-remap l1:cross=circle --layer-remap r1:cross=square`.
Rules sharing a modifier belong to the same layer. At most one layer is
active. Once selected, it stays active until its modifier is released.
Other modifiers act like ordinary buttons while it is active. A modifier
held across layer exit must be pressed again to select its layer.
If multiple new modifiers arrive in the same report while no layer is
active, the last-declared layer wins. Unmapped buttons use base rules. The modifier still follows its own button mapping.

Replace the former `--remap-layer l1 --remap-button cross=circle` syntax
with `--layer-remap l1:cross=circle`.

## Per-game SDL controller visibility

Keep the JoyShockRust bridge running and launch a native SDL game with
`joyshockrust-linux --launch-sdl -- GAME [ARGS...]`. The launcher passes
the supported physical DualSense IDs to SDL's ignore list for that process.
For a Steam title, set its launch options to
`/absolute/path/to/joyshockrust-linux --launch-sdl -- %command%`.
The game's input backend determines whether the hint takes effect.
[Per-game visibility details](docs/OUTPUT_AND_VISIBILITY.md#physical-controller-visibility)

## DualSense and DualSense Edge over Bluetooth

Pair the controller in the Linux Bluetooth settings. The default
automatic filter includes both USB and Bluetooth. Use `--bluetooth`
to restrict this run to Bluetooth.

```sh
cargo run --locked -p joyshockrust-linux -- --diagnose --bluetooth
cargo run --locked -p joyshockrust-linux -- --bluetooth --gamepad xbox-series
```

Append `--gyro-mouse` to use the controller's Bluetooth factory calibration
for pointer output. Bluetooth discovery accepts full reports with a valid
checksum and waits for reconnection after the device disconnects.

Use `--auto-transport` to accept either connection in one run. When opening
a session, the bridge checks for the remembered eligible controller first.
Without a match, it prefers USB before Bluetooth and Edge before standard
DualSense within each transport. A session stays on its chosen controller
until disconnect or an explicit controller change. The standard DualSense uses USB product ID
`0ce6`. `--diagnose --auto-transport` lists candidates for both transports.

## Experimental gyro mouse

On Linux, enable relative pointer output from a DualSense or DualSense Edge:

```sh
cargo run --locked -p joyshockrust-linux -- --gyro-mouse
```

The bridge reads the controller's factory calibration and creates
**JoyShockRust Gyro Mouse** alongside the virtual gamepad. You can append
`/dev/hidrawN` to select one device explicitly. The default sensitivity is
four relative counts per degree on both axes. A TOML profile can set each
axis independently. To measure residual gyro bias,
add `--calibrate-gyro`, put the controller on a stable surface, and wait for
`Gyro rest calibration complete`. Pointer output starts when the calibration
window completes. The bias is measured again on each reconnect.
Add `--gyro-hold l2` (or `--gyro-hold-l2`) to move the pointer only while
L2 is held. Alternatively, use `--gyro-toggle r3` to switch gyro aiming on
and off with each R3 press. A toggle starts off on every connection.
For analog travel, use `--gyro-trigger l2` or `--gyro-trigger r2:0.60:0.40`.
The default trigger engages at 45% travel and releases at 35%. Custom
thresholds use `SIDE:PRESS:RELEASE` in the range 0–1, with the release
threshold below the press threshold. Select one binding per session.
Any binding can be combined with `--calibrate-gyro`. Use
`--gyro-tap-hold r3` to toggle on a tap or enable aim temporarily on a
hold of at least 200 ms. Releasing a long hold restores the latched state.
Use `--gyro-double-tap r3` to toggle only after two short taps. Each tap
must be shorter than 200 ms and the releases at most 300 ms apart.
Use `--gyro-chord l1,r1` to aim while holding both buttons, in either order.

See [bindable controller inputs](#bindable-controller-inputs) for the
digital button names used by the gyro flags.

[USB gyro test](docs/TESTING_AND_PERFORMANCE.md#usb-gyro-mouse-acceptance)

## Controller gyroscope calibration

With a controller connected, choose **Calibrate Controller Gyro** from the
tray. Put the controller on a flat, stable surface and select **Start Gyro
Calibration**. Keep it still for five uninterrupted seconds, then select
**Save Gyro Calibration** and **Done**. The bridge restores the previous
output state and uses the correction whenever it opens gyro output for that controller. Calibration
is stored by controller ID in `$XDG_CONFIG_HOME/joyshockrust/gyro-calibration/`
or under `~/.config` if XDG_CONFIG_HOME is unset. Cancel before saving to
discard the measurement. A saved correction takes precedence over the
optional session-start stationary calibration. Look for
`Applied saved controller gyro calibration` in the bridge log to verify
the stored correction was loaded.

In the profile editor, open **Gyro → Controller gyro calibration** and
choose **PS button** under **Hold button**. Save and apply the profile.
Hold PS for 1.5 seconds, release it, and leave the controller still. The
new correction applies immediately and is saved for this controller.
The shortcut reads the physical button, and the usual button mapping
still runs. To customize the hold duration in TOML, use:

```toml
[gyro.calibration_hold]
button = "ps"
hold_ms = 1500
```

For advanced haptics, connect the controller by USB and install
`alsa-utils` for `aplay`. A single pulse marks the start of gyro
calibration and a stronger, longer double pulse marks completion.
A separate single pulse marks when the virtual gamepad and gyro mouse
are both ready, including after reconnecting or enabling the second
output. If startup requires gyro calibration, the completion pulse
marks readiness. On Bluetooth or when USB PCM playback is unavailable,
these cues use the controller’s evdev rumble if accessible. During USB
RWC measurement, sweeping the stick produces short tactile detents every
15 degrees of relative stick rotation.

### Test USB actuator haptics from the command line

Connect the controller via USB and run:

```sh
joyshockrust-linux --test-haptics
joyshockrust-linux --test-haptics --pattern sweep
```

The first command plays the calibration start and completion cues, the
outputs-ready pulse and a series of detents. Use `--pattern start`,
`done`, `ready` or `detent` to isolate an effect. The sweep command runs for 12 seconds and counts detents as you
rotate the right stick. Add the controller's `/dev/hidrawN` path to select
it explicitly. The commands report the ALSA device and playback errors.
Playback success reports what ALSA accepted. Check the tactile feedback
on the controller.

Use `aplay -l` to find the controller's playback device. To try a known
endpoint directly, pass `--pcm hw:CARD,DEVICE` with the card and device
numbers from that list. `--pcm null` checks the software playback path
without a controller or a physical effect.

## Game sensitivity calibration

Use the right stick to turn the camera through whole rotations. Enable raw
mouse input in the game when available. Stop the normal JoyShockRust bridge
for the measurement so its gyro or gamepad output cannot affect the turn.

```sh
joyshockrust-linux --calibrate-game --profile /path/to/game.toml
```

1. Enter the game's mouse sensitivity at the terminal.
2. Focus the game, aim at a landmark and press the controller's Options
   button with the right stick centered.
3. Tilt the right stick up and rotate it while counting full camera turns.
   Use several turns for better precision. Return to the same landmark,
   center the stick and press Options again.
4. Return to the terminal and enter the number of complete turns. The command
   prints and saves `real_world_calibration` and `in_game_sens` in the
   profile's `[gyro]` table.

The command uses the separate controller settings. Append a `/dev/hidrawN` path
to select one controller explicitly. The calibration mouse runs only
for the measurement. For a known number of counts and measured turns,
the calculator form remains available.

```sh
joyshockrust-linux --calibrate-game 9000 2.0 1.25
```

```toml
[gyro]
real_world_calibration = 40.0
in_game_sens = 2.0
sensitivity_x = 1.0
sensitivity_y = 1.0
# flick_stick = 1.0
```

The factor `real_world_calibration / in_game_sens` scales both gyro axes
and optional Flick Stick output. Both fields default to `1.0`. With the
factor calibrated, `sensitivity_x = 1.0` is a starting point for a 1:1
horizontal turn. Tune the vertical axis separately. If the game exposes
no numeric sensitivity, use `1.0` and recalibrate after a game setting
change. Load the resulting preset with `--load-profile`.
[JoyShockMapper scaling](https://github.com/Electronicks/JoyShockMapper/blob/e148efe0b6ff4ad2ce0fc8c2560fa1028097b1a7/JoyShockMapper/src/main.cpp#L1166-L1174)

## Experimental Flick Stick

Add `--flick-stick 4` with `--gyro-mouse` to use the right stick for
horizontal mouse turns. The argument sets relative counts per degree and
accepts values from 0.01 to 100. Flicking from center turns toward the stick
angle over 100 ms. After the initial flick, rotations use relative
stick motion until the stick returns within 25% of center.
The virtual gamepad's right-stick axes are centered while this mode is
enabled. Gyro gating still controls gyro input independently.

For a TOML profile, set `flick_stick` in `[gyro]` to enable the mode and
set its base turn sensitivity. `flick_stick_side` accepts `left` or
`right` and defaults to `right`. Set `flick_engage_percent` from 30 to
100 or `flick_duration_ms` from 10 to 500 to override the defaults.
The RWC workflow continues to measure on the right stick using its
physical angle and full steering sensitivity.
Set `flick_axial_threshold_deg` to a
value from 0 to 30. Use 0 to disable cardinal snapping. Set
`flick_steering_sensitivity` in the same table to a value from 0 to 1.
Gyro response
uses `threshold_dps`, `accel_start_dps`, `accel_end_dps`, and
`accel_multiplier` in the same table. Set `accel_enabled` to `true` or
`false` to control the boost independently. Profiles without this setting
use acceleration if their multiplier exceeds 1.
See the [Flick Stick test](docs/TESTING_AND_PERFORMANCE.md#flick-stick-acceptance).
