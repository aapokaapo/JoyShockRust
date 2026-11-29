//! Aim mode selection with a description and a 3D sketch of each gyro space.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    f64::consts::TAU,
    rc::Rc,
    time::Instant,
};

use adw::{gtk, prelude::*};
use joyshockrust_ipc::telemetry::ImuReading;
use joyshockrust_motion::{AimMode, Calibration, ImuSample, MotionConfig, MotionEngine};

use crate::live_preview::LivePreview;

type Vec3 = [f64; 3];

/// Name and description shown for each aim mode.
pub fn describe(mode: AimMode) -> (&'static str, &'static str) {
    match mode {
        AimMode::Gyro => (
            "Local · Yaw",
            "Turn the controller about its own vertical axis to aim sideways. \
             The axes follow the controller, so the feel changes with how you hold it. \
             JoyShockMapper LOCAL, Steam Input Yaw.",
        ),
        AimMode::LocalRoll => (
            "Local · Roll",
            "Tilt the controller sideways like a steering wheel to aim sideways. \
             Pitch still aims up and down. Steam Input Roll.",
        ),
        AimMode::LocalCombined => (
            "Local · Yaw and roll",
            "Either turning or tilting aims sideways at full speed, with the direction of \
             whichever is larger. Works in most grips without gravity. \
             Steam Input Local Space.",
        ),
        AimMode::PlayerTurn => (
            "Player · Turn",
            "Turning about your own vertical axis aims sideways, however the controller is \
             pitched. Rotation up to about 60° off that axis still counts in full, and \
             gravity errors never bend the aim. Recommended for most players. \
             JoyShockMapper PLAYER_TURN, Steam Input Player Space.",
        ),
        AimMode::PlayerLean => (
            "Player · Lean",
            "Leaning the controller left or right about your forward axis aims sideways, \
             however it is pitched, with the same forgiving 60° range. \
             JoyShockMapper PLAYER_LEAN.",
        ),
        AimMode::WorldTurn => (
            "World · Turn",
            "Only rotation exactly about gravity aims sideways, and pitch is measured \
             against the horizon. Most consistent with the game world, but errors in the \
             gravity estimate pass straight into the aim. JoyShockMapper WORLD_TURN, \
             Steam Input World Space. Previously named sensor fusion aim.",
        ),
        AimMode::WorldLean => (
            "World · Lean",
            "Only rotation exactly about the horizontal forward axis aims sideways. \
             It fades as the controller rolls onto its side. JoyShockMapper WORLD_LEAN.",
        ),
    }
}

/// Builds the aim mode group. `changed` receives the TOML value to store.
/// The illustration follows the live controller when the bridge reports IMU data.
pub fn group(
    current: &str,
    live: &LivePreview,
    changed: impl Fn(&str) + 'static,
) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Aim input")
        .description(
            "Choose which controller rotation aims sideways. Pitch always aims up and down. \
             Player and world spaces use gravity from the accelerometer.",
        )
        .build();
    let parsed = current.parse::<AimMode>().ok();
    // Show legacy names such as sensor-fusion as the mode they select.
    let current = match parsed {
        Some(mode) => mode.as_str(),
        None => current,
    };
    let mode = Rc::new(Cell::new(parsed));

    let description = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .margin_top(12)
        .build();
    let area = gtk::DrawingArea::builder()
        .content_height(260)
        .margin_top(6)
        .build();
    area.update_property(&[gtk::accessible::Property::Label("Gyro space illustration")]);
    area.set_hexpand(true);
    let mouse = gtk::DrawingArea::builder()
        .content_width(TRACE_SIZE)
        .content_height(TRACE_SIZE)
        .valign(gtk::Align::Center)
        .margin_top(6)
        .build();
    mouse.update_property(&[gtk::accessible::Property::Label(
        "Mouse movement in the selected gyro space",
    )]);
    let source = gtk::Label::builder()
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .build();
    let legend = gtk::Label::builder()
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .label(
            "Blue · Sideways aim axis    Orange · Up and down axis    Dashed · Forgiven range    \
             Right · Mouse movement this rotation produces",
        )
        .build();
    let show = {
        let description = description.clone();
        let area = area.clone();
        let mode = mode.clone();
        move |selected: Option<AimMode>| {
            mode.set(selected);
            description.set_text(selected.map_or(
                "This aim mode is not recognised. Choose one of the listed modes.",
                |mode| describe(mode).1,
            ));
            area.queue_draw();
        }
    };
    show(parsed);

    let row = crate::controller::required_dropdown(
        "Aim mode",
        current,
        AimMode::ALL
            .into_iter()
            .map(|mode| (mode.as_str().into(), describe(mode).0.into())),
        move |value| {
            show(value.parse().ok());
            changed(value);
        },
    );
    group.add(&row);

    let started = Instant::now();
    let pose = Rc::new(RefCell::new(Pose::default()));
    let trace = Rc::new(RefCell::new(Trace::new(started)));
    let demo_time = move |area: &gtk::DrawingArea| {
        if area.settings().is_gtk_enable_animations() {
            started.elapsed().as_secs_f64()
        } else {
            1.2
        }
    };
    area.set_draw_func({
        let pose = pose.clone();
        let mode = mode.clone();
        move |area, cr, width, height| {
            let Some(mode) = mode.get() else {
                return;
            };
            let style = area.style_context();
            let fg = style.color();
            let colors = Colors {
                fg: rgb(fg),
                bg: rgb(style
                    .lookup_color("window_bg_color")
                    .unwrap_or(gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0))),
                turn: rgb(style.lookup_color("accent_color").unwrap_or(fg)),
                pitch: rgb(style.lookup_color("warning_color").unwrap_or(fg)),
            };
            let pose = pose.borrow();
            let device = if pose.live {
                pose.orientation.axes()
            } else {
                // Without a controller, demonstrate the space with a gentle sway.
                demo_orientation(demo_time(area)).axes()
            };
            draw(
                cr,
                f64::from(width),
                f64::from(height),
                mode,
                device,
                colors,
            );
        }
    });
    let set_source = {
        let source = source.clone();
        move |live: bool| {
            source.set_text(if live {
                "Live controller orientation. Gravity sets the tilt and heading slowly recentres."
            } else {
                "Demonstration motion. Connect a controller to move the model with its IMU."
            });
        }
    };
    set_source(false);
    mouse.set_draw_func({
        let trace = trace.clone();
        let mode = mode.clone();
        move |area, cr, width, height| {
            let style = area.style_context();
            let fg = rgb(style.color());
            let accent = rgb(style.lookup_color("accent_color").unwrap_or(style.color()));
            let trace = trace.borrow();
            let points = if mode.get().is_some() {
                trace.points()
            } else {
                &VecDeque::new()
            };
            draw_trace(cr, f64::from(width), f64::from(height), points, fg, accent);
        }
    });
    live.watch(&area, {
        let pose = pose.clone();
        let trace = trace.clone();
        let mode = mode.clone();
        // The watch handlers live on `area`. Strong references here would
        // keep every rebuilt Gyro page alive for the life of the editor.
        let area = area.downgrade();
        let mouse = mouse.downgrade();
        move |frame| {
            let (Some(area), Some(mouse)) = (area.upgrade(), mouse.upgrade()) else {
                return;
            };
            let reading = frame
                .and_then(|frame| frame.history.imu)
                .map(|(imu, _)| imu);
            let now = Instant::now();
            let mut pose = pose.borrow_mut();
            let was_live = pose.live;
            pose.observe(reading, now);
            if pose.live != was_live {
                set_source(pose.live);
                trace.borrow_mut().reset();
            }
            if let (Some(reading), Some(mode)) = (reading, mode.get()) {
                trace
                    .borrow_mut()
                    .feed(mode, now, reading.gyro_dps, reading.accel_g);
            }
            area.queue_draw();
            mouse.queue_draw();
        }
    });
    area.add_tick_callback({
        let mouse = mouse.clone();
        move |area, _| {
            if !pose.borrow().live && area.settings().is_gtk_enable_animations() {
                if let Some(mode) = mode.get() {
                    trace
                        .borrow_mut()
                        .feed_demo(mode, Instant::now(), demo_time(area));
                }
                area.queue_draw();
                mouse.queue_draw();
            }
            gtk::glib::ControlFlow::Continue
        }
    });

    let scene = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    scene.append(&area);
    scene.append(&mouse);
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    panel.append(&description);
    panel.append(&scene);
    panel.append(&source);
    panel.append(&legend);
    group.add(&panel);
    group
}

fn rgb(color: gtk::gdk::RGBA) -> Vec3 {
    [color.red(), color.green(), color.blue()].map(f64::from)
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub fg: Vec3,
    pub bg: Vec3,
    pub turn: Vec3,
    pub pitch: Vec3,
}

/// Unit quaternion `[w, x, y, z]` rotating device axes into world axes.
/// World and device axes: X right, Y up, Z toward the player.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Orientation([f64; 4]);

impl Default for Orientation {
    fn default() -> Self {
        Self([1.0, 0.0, 0.0, 0.0])
    }
}

impl Orientation {
    fn from_axis_angle(axis: Vec3, angle: f64) -> Self {
        let length = dot(axis, axis).sqrt();
        if length < 1e-12 || angle == 0.0 {
            return Self::default();
        }
        let (sin, cos) = (angle / 2.0).sin_cos();
        let [x, y, z] = scale(axis, sin / length);
        Self([cos, x, y, z])
    }

    fn then(self, other: Self) -> Self {
        // Hamilton product `self * other`.
        let [a1, b1, c1, d1] = self.0;
        let [a2, b2, c2, d2] = other.0;
        let q = [
            a1 * a2 - b1 * b2 - c1 * c2 - d1 * d2,
            a1 * b2 + b1 * a2 + c1 * d2 - d1 * c2,
            a1 * c2 - b1 * d2 + c1 * a2 + d1 * b2,
            a1 * d2 + b1 * c2 - c1 * b2 + d1 * a2,
        ];
        let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        Self(q.map(|v| v / norm))
    }

    fn inverse(self) -> Self {
        let [w, x, y, z] = self.0;
        Self([w, -x, -y, -z])
    }

    /// Rotation vector `axis * angle`, in radians.
    fn rotation_vector(self) -> Vec3 {
        let [w, x, y, z] = if self.0[0] < 0.0 {
            self.0.map(|v| -v)
        } else {
            self.0
        };
        let sin = (x * x + y * y + z * z).sqrt();
        if sin < 1e-12 {
            return [0.0; 3];
        }
        scale([x, y, z], 2.0 * sin.atan2(w) / sin)
    }

    fn rotate(self, v: Vec3) -> Vec3 {
        let [w, x, y, z] = self.0;
        let u = [x, y, z];
        let t = scale(cross(u, v), 2.0);
        add(add(v, scale(t, w)), cross(u, t))
    }

    fn axes(self) -> [Vec3; 3] {
        [
            self.rotate([1.0, 0.0, 0.0]),
            self.rotate([0.0, 1.0, 0.0]),
            self.rotate([0.0, 0.0, 1.0]),
        ]
    }
}

/// Seconds for the accelerometer to pull tilt halfway back to gravity.
const TILT_CORRECTION_SECONDS: f64 = 0.4;
/// Seconds to drift the heading back toward facing forward. Controllers
/// have no magnetometer, so heading is otherwise unbounded drift.
const HEADING_RECENTER_SECONDS: f64 = 3.0;
/// Readings further apart than this restart integration instead of jumping.
const MAX_STEP_SECONDS: f64 = 0.1;

/// Controller orientation estimated from the bridge's IMU preview readings.
#[derive(Default)]
struct Pose {
    orientation: Orientation,
    last: Option<Instant>,
    live: bool,
}

impl Pose {
    fn observe(&mut self, reading: Option<ImuReading>, now: Instant) {
        let Some(reading) = reading else {
            *self = Self::default();
            return;
        };
        let elapsed = self
            .last
            .map(|last| now.saturating_duration_since(last).as_secs_f64())
            .filter(|&dt| dt <= MAX_STEP_SECONDS);
        self.last = Some(now);
        let accel = reading.accel_g.map(f64::from);
        let gyro = reading.gyro_dps.map(f64::from);
        match elapsed {
            Some(dt) if self.live => self.step(gyro, accel, dt),
            _ => {
                if let Some(level) = level_from_gravity(accel) {
                    self.orientation = level;
                }
            }
        }
        self.live = true;
    }

    fn step(&mut self, gyro_dps: Vec3, accel_g: Vec3, dt: f64) {
        // Gyro rates are about device axes, so they apply on the right.
        let rate = gyro_dps.map(f64::to_radians);
        let speed = dot(rate, rate).sqrt();
        self.orientation = self
            .orientation
            .then(Orientation::from_axis_angle(rate, speed * dt));

        // Pull the estimated up axis toward the measured one.
        let magnitude = dot(accel_g, accel_g).sqrt();
        if (0.8..=1.2).contains(&magnitude) {
            let measured = self.orientation.rotate(scale(accel_g, 1.0 / magnitude));
            let axis = cross(measured, [0.0, 1.0, 0.0]);
            let angle = dot(axis, axis).sqrt().atan2(measured[1]);
            let gain = -(-dt / TILT_CORRECTION_SECONDS).exp_m1();
            self.orientation =
                Orientation::from_axis_angle(axis, angle * gain).then(self.orientation);
        }

        // Turn the controller's forward direction back toward the screen.
        let forward = self.orientation.rotate([0.0, 0.0, -1.0]);
        if forward[0].hypot(forward[2]) > 0.2 {
            let heading = (-forward[0]).atan2(-forward[2]);
            let gain = -(-dt / HEADING_RECENTER_SECONDS).exp_m1();
            self.orientation = Orientation::from_axis_angle([0.0, 1.0, 0.0], -heading * gain)
                .then(self.orientation);
        }
    }
}

/// The orientation facing forward whose up axis matches the measured gravity.
fn level_from_gravity(accel_g: Vec3) -> Option<Orientation> {
    let magnitude = dot(accel_g, accel_g).sqrt();
    if !(0.5..=1.5).contains(&magnitude) {
        return None;
    }
    let up = scale(accel_g, 1.0 / magnitude);
    // Rotate the device's measured up direction onto world up.
    let axis = cross(up, [0.0, 1.0, 0.0]);
    let angle = dot(axis, axis).sqrt().atan2(up[1]);
    Some(Orientation::from_axis_angle(axis, angle))
}

/// Demonstration orientation at `time` seconds: the controller sways in
/// heading, pitch and roll at unrelated rates.
fn demo_orientation(time: f64) -> Orientation {
    let heading = (28.0 * (time * 0.45).sin()).to_radians();
    let pitch = (25.0 + 30.0 * (time * 0.55).sin()).to_radians();
    let roll = (22.0 * (time * 0.37).sin()).to_radians();
    Orientation::from_axis_angle([0.0, 1.0, 0.0], heading)
        .then(Orientation::from_axis_angle([1.0, 0.0, 0.0], pitch))
        .then(Orientation::from_axis_angle([0.0, 0.0, 1.0], -roll))
}

/// Side of the square mouse movement panel, in pixels.
const TRACE_SIZE: i32 = 180;
/// Seconds of mouse movement kept in the trail.
const TRACE_SECONDS: f64 = 3.0;
/// Seconds for the cursor to drift halfway back to the centre, so a turn
/// stays visible without leaving the panel.
const TRACE_RECENTER_SECONDS: f64 = 1.5;
/// Panel half-widths per degree of aim.
const TRACE_SCALE: f64 = 1.0 / 20.0;

/// Mouse movement produced by the real motion engine in the selected space.
struct Trace {
    engine: MotionEngine,
    mode: Option<AimMode>,
    start: Instant,
    last: Option<Instant>,
    demo: Option<(f64, Orientation)>,
    cursor: [f64; 2],
    points: VecDeque<(Instant, [f64; 2])>,
}

impl Trace {
    fn new(start: Instant) -> Self {
        let config = MotionConfig {
            // The same pointer directions as the bridge's gyro mouse.
            sensitivity_x: -1.0,
            sensitivity_y: -1.0,
            max_gap_ns: 200_000_000,
        };
        Self {
            engine: MotionEngine::new(config, Calibration::default()).expect("valid trace config"),
            mode: None,
            start,
            last: None,
            demo: None,
            cursor: [0.0; 2],
            points: VecDeque::new(),
        }
    }

    fn reset(&mut self) {
        *self = Self::new(self.start);
    }

    fn points(&self) -> &VecDeque<(Instant, [f64; 2])> {
        &self.points
    }

    /// Integrate one calibrated reading taken at `now` in `mode`.
    fn feed(&mut self, mode: AimMode, now: Instant, gyro_dps: [f32; 3], accel_g: [f32; 3]) {
        if self.mode != Some(mode) {
            self.reset();
            self.mode = Some(mode);
        }
        let sample = ImuSample {
            timestamp_ns: now.saturating_duration_since(self.start).as_nanos() as u64,
            gyro_dps,
            accel_g,
        };
        let delta = self.engine.process_aim(mode, sample).unwrap_or_else(|_| {
            // Repeated timestamps, pauses or invalid readings start a new segment.
            self.engine.reset_segment();
            let _ = self.engine.process_aim(mode, sample);
            [0.0; 2]
        });
        let dt = self.last.map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f64()
        });
        self.last = Some(now);
        let keep = (-dt / TRACE_RECENTER_SECONDS).exp();
        self.cursor = std::array::from_fn(|axis| {
            (self.cursor[axis] * keep + f64::from(delta[axis]) * TRACE_SCALE).clamp(-1.0, 1.0)
        });
        self.points.push_back((now, self.cursor));
        while self.points.front().is_some_and(|&(time, _)| {
            now.saturating_duration_since(time).as_secs_f64() > TRACE_SECONDS
        }) {
            self.points.pop_front();
        }
    }

    /// Derive gyro and gravity readings from the demonstration motion.
    fn feed_demo(&mut self, mode: AimMode, now: Instant, time: f64) {
        let orientation = demo_orientation(time);
        let previous = self.demo.replace((time, orientation));
        let Some((previous_time, previous)) = previous.filter(|&(t, _)| time > t) else {
            return;
        };
        let rate = scale(
            previous.inverse().then(orientation).rotation_vector(),
            1.0 / (time - previous_time),
        );
        let up = orientation.inverse().rotate([0.0, 1.0, 0.0]);
        self.feed(
            mode,
            now,
            rate.map(|r| r.to_degrees() as f32),
            up.map(|g| g as f32),
        );
    }
}

/// Draws the recent mouse movement as a fading trail ending at the cursor.
fn draw_trace(
    cr: &gtk::cairo::Context,
    width: f64,
    height: f64,
    points: &VecDeque<(Instant, [f64; 2])>,
    fg: Vec3,
    accent: Vec3,
) {
    let side = width.min(height) - 2.0;
    let (left, top) = ((width - side) / 2.0, (height - side) / 2.0);
    let half = side / 2.0;
    let at = |[x, y]: [f64; 2]| {
        (
            left + half + x * (half - 6.0),
            top + half + y * (half - 6.0),
        )
    };
    let source = |rgb: Vec3, alpha: f64| cr.set_source_rgba(rgb[0], rgb[1], rgb[2], alpha);

    cr.rectangle(left, top, side, side);
    source(fg, 0.05);
    let _ = cr.fill_preserve();
    source(fg, 0.25);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    source(fg, 0.15);
    cr.move_to(left + half, top + 6.0);
    cr.line_to(left + half, top + side - 6.0);
    cr.move_to(left + 6.0, top + half);
    cr.line_to(left + side - 6.0, top + half);
    let _ = cr.stroke();
    cr.set_font_size(11.0);
    source(fg, 0.55);
    cr.move_to(left + 6.0, top + 14.0);
    let _ = cr.show_text("Mouse");

    let Some(&(newest, cursor)) = points.back() else {
        return;
    };
    cr.set_line_width(2.0);
    cr.set_line_cap(gtk::cairo::LineCap::Round);
    for pair in points.iter().collect::<Vec<_>>().windows(2) {
        let (time, from) = *pair[0];
        let (_, to) = *pair[1];
        let age = newest.saturating_duration_since(time).as_secs_f64() / TRACE_SECONDS;
        source(accent, (1.0 - age).clamp(0.0, 1.0) * 0.85);
        let (a, b) = (at(from), at(to));
        cr.move_to(a.0, a.1);
        cr.line_to(b.0, b.1);
        let _ = cr.stroke();
    }
    let (x, y) = at(cursor);
    source(accent, 1.0);
    cr.arc(x, y, 4.5, 0.0, TAU);
    let _ = cr.fill();
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn scale(a: Vec3, s: f64) -> Vec3 {
    a.map(|v| v * s)
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Vec3) -> Vec3 {
    let length = dot(a, a).sqrt();
    if length < 1e-9 {
        a
    } else {
        scale(a, 1.0 / length)
    }
}

fn mix(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// What to draw for one gyro space, in world coordinates.
struct Axes {
    /// Axes whose rotation aims sideways.
    turn: Vec<Vec3>,
    pitch: Vec3,
    /// Half angle of the forgiven cone around the first turn axis.
    cone: Option<f64>,
}

fn axes(mode: AimMode, device: [Vec3; 3]) -> Axes {
    let [right, up_axis, back] = device;
    let up = [0.0, 1.0, 0.0];
    // The horizontal axis in the device yaw-roll plane, as in motion.
    let lean = unit(cross(right, up));
    let horizon_right = unit([right[0], 0.0, right[2]]);
    let lean = if dot(lean, back) < 0.0 {
        scale(lean, -1.0)
    } else {
        lean
    };
    match mode {
        AimMode::Gyro => Axes {
            turn: vec![up_axis],
            pitch: right,
            cone: None,
        },
        AimMode::LocalRoll => Axes {
            turn: vec![back],
            pitch: right,
            cone: None,
        },
        AimMode::LocalCombined => Axes {
            turn: vec![up_axis, back],
            pitch: right,
            cone: None,
        },
        AimMode::PlayerTurn => Axes {
            turn: vec![up],
            pitch: right,
            cone: Some(60f64.to_radians()),
        },
        AimMode::PlayerLean => Axes {
            turn: vec![lean],
            pitch: right,
            cone: Some(60f64.to_radians()),
        },
        AimMode::WorldTurn => Axes {
            turn: vec![up],
            pitch: horizon_right,
            cone: None,
        },
        AimMode::WorldLean => Axes {
            turn: vec![lean],
            pitch: horizon_right,
            cone: None,
        },
    }
}

/// One flat polygon of the controller model, in device coordinates.
struct Face {
    points: Vec<Vec3>,
    /// How far the shade moves from the background toward the foreground.
    ink: f64,
}

/// Generic gamepad outline seen from above: x right, z toward the player.
/// Only the right half is listed; the left half mirrors it.
const OUTLINE: [(f64, f64); 13] = [
    (0.0, -0.42),
    (0.52, -0.42),
    (0.76, -0.37),
    (0.91, -0.22),
    (1.0, 0.02),
    (1.06, 0.34),
    (1.04, 0.62),
    (0.94, 0.8),
    (0.79, 0.84),
    (0.66, 0.72),
    (0.52, 0.44),
    (0.3, 0.32),
    (0.0, 0.32),
];
const HALF_THICKNESS: f64 = 0.13;

fn outline() -> Vec<(f64, f64)> {
    let right = &OUTLINE[..OUTLINE.len() - 1];
    let mut points: Vec<_> = right.to_vec();
    // Mirror the half outline, sharing the points on the centre line.
    points.extend(OUTLINE[1..].iter().rev().map(|&(x, z)| (-x, z)));
    points
}

/// A closed prism from a top-view polygon between heights `bottom` and `top`.
fn prism(polygon: &[(f64, f64)], bottom: f64, top: f64, ink: f64, faces: &mut Vec<Face>) {
    let at = |&(x, z): &(f64, f64), y| [x, y, z];
    faces.push(Face {
        points: polygon.iter().map(|p| at(p, top)).collect(),
        ink,
    });
    faces.push(Face {
        points: polygon.iter().rev().map(|p| at(p, bottom)).collect(),
        ink,
    });
    for (index, a) in polygon.iter().enumerate() {
        let b = &polygon[(index + 1) % polygon.len()];
        faces.push(Face {
            points: vec![at(a, top), at(b, top), at(b, bottom), at(a, bottom)],
            ink,
        });
    }
}

fn circle(center: (f64, f64), radius: f64, sides: usize) -> Vec<(f64, f64)> {
    (0..sides)
        .map(|i| {
            let angle = -TAU * i as f64 / sides as f64;
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

fn rectangle(x: (f64, f64), z: (f64, f64)) -> Vec<(f64, f64)> {
    vec![(x.0, z.0), (x.0, z.1), (x.1, z.1), (x.1, z.0)]
}

/// The controller model as closed solids, each a list of faces.
fn controller_model() -> Vec<Vec<Face>> {
    let top = HALF_THICKNESS;
    let mut solids = Vec::new();
    let mut solid = |polygon: Vec<(f64, f64)>, bottom, height, ink| {
        let mut faces = Vec::new();
        prism(&polygon, bottom, height, ink, &mut faces);
        solids.push(faces);
    };
    // Faces are wound clockwise from above so their normals point outward.
    let mut body = outline();
    body.reverse();
    solid(body, -top, top, 0.16);
    solid(
        rectangle((-0.3, 0.3), (-0.4, -0.06)),
        top - 0.01,
        top + 0.02,
        0.3,
    );
    for x in [-0.36, 0.36] {
        solid(circle((x, 0.16), 0.13, 14), top - 0.01, top + 0.035, 0.42);
        solid(circle((x, 0.16), 0.08, 12), top, top + 0.11, 0.62);
    }
    for (dx, dz) in [(0.0, -0.1), (0.0, 0.1), (-0.1, 0.0), (0.1, 0.0)] {
        solid(
            circle((0.7 + dx, -0.14 + dz), 0.045, 8),
            top - 0.01,
            top + 0.035,
            0.6,
        );
        solid(
            rectangle(
                (-0.7 + dx - 0.04, -0.7 + dx + 0.04),
                (-0.14 + dz - 0.04, -0.14 + dz + 0.04),
            ),
            top - 0.01,
            top + 0.03,
            0.6,
        );
    }
    for x in [-0.62, 0.62] {
        // Shoulder triggers on the far edge.
        solid(
            rectangle((x - 0.17, x + 0.17), (-0.5, -0.36)),
            0.0,
            top + 0.06,
            0.48,
        );
    }
    solids
}

/// Draws the controller model, the world floor and the axes used by `mode`.
/// `device` holds the controller's X, Y and Z axes in world space.
pub fn draw(
    cr: &gtk::cairo::Context,
    width: f64,
    height: f64,
    mode: AimMode,
    device: [Vec3; 3],
    colors: Colors,
) {
    let size = (width.min(height * 1.6) * 0.2).max(1.0);
    let center = (width / 2.0, height * 0.5);
    // Camera behind, right of and above the player, looking forward.
    let (sy, cy) = (-0.55f64).sin_cos();
    let (sx, cx) = 0.42f64.sin_cos();
    let camera = unit([-sy * cx, sx, cy * cx]);
    let view = |p: Vec3| {
        let x = p[0] * cy + p[2] * sy;
        let z = -p[0] * sy + p[2] * cy;
        let y = p[1] * cx - z * sx;
        let depth = p[1] * sx + z * cx;
        let perspective = 4.0 / (4.0 - depth * 0.6);
        (
            center.0 + x * size * perspective,
            center.1 - y * size * perspective,
            depth,
        )
    };
    let point = |p: Vec3| {
        let (x, y, _) = view(p);
        (x, y)
    };
    let source = |rgb: Vec3, alpha: f64| cr.set_source_rgba(rgb[0], rgb[1], rgb[2], alpha);
    let line = |from: Vec3, to: Vec3| {
        let (a, b) = (point(from), point(to));
        cr.move_to(a.0, a.1);
        cr.line_to(b.0, b.1);
    };

    // Floor grid on the world's horizontal plane below the controller.
    cr.set_line_width(1.0);
    source(colors.fg, 0.12);
    let floor = -1.1;
    for step in -4..=4 {
        let t = f64::from(step) * 0.4;
        line([t, floor, -1.6], [t, floor, 1.6]);
        line([-1.6, floor, t], [1.6, floor, t]);
    }
    let _ = cr.stroke();

    let [right, up_axis, back] = device;
    let world = |p: Vec3| {
        add(
            add(scale(right, p[0]), scale(up_axis, p[1])),
            scale(back, p[2]),
        )
    };
    let light = unit([-0.4, 1.0, 0.7]);
    let polygons = |faces: Vec<Face>| {
        let mut polygons: Vec<(f64, Vec<Vec3>, Vec3)> = Vec::new();
        for face in faces {
            let points: Vec<_> = face.points.iter().map(|&p| world(p)).collect();
            let normal = unit(cross(sub(points[1], points[0]), sub(points[2], points[0])));
            if dot(normal, camera) <= 0.0 {
                continue;
            }
            let lit = dot(normal, light).max(0.0);
            let shade = mix(colors.bg, colors.fg, face.ink + 0.28 * (1.0 - lit));
            let depth = points.iter().map(|&p| view(p).2).sum::<f64>() / points.len() as f64;
            polygons.push((depth, points, shade));
        }
        polygons.sort_by(|a, b| a.0.total_cmp(&b.0));
        polygons
    };
    let mut solids = controller_model().into_iter();
    let body = polygons(solids.next().expect("controller body"));
    // Every other part sits on the top face, so it is in front of the body
    // exactly when the top face is visible.
    let mut parts: Vec<_> = solids.flat_map(polygons).collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let top_visible = dot(up_axis, camera) > 0.0;
    let ordered: Vec<_> = if top_visible {
        body.iter().chain(&parts).collect()
    } else {
        parts.iter().chain(&body).collect()
    };
    cr.set_line_width(0.8);
    cr.set_line_join(gtk::cairo::LineJoin::Round);
    for (_, points, shade) in ordered {
        let start = point(points[0]);
        cr.move_to(start.0, start.1);
        for &corner in &points[1..] {
            let (x, y) = point(corner);
            cr.line_to(x, y);
        }
        cr.close_path();
        source(*shade, 1.0);
        let _ = cr.fill_preserve();
        source(colors.fg, 0.28);
        let _ = cr.stroke();
    }

    let arrow = |from: Vec3, to: Vec3, rgb: Vec3, width: f64| {
        cr.set_line_width(width);
        source(rgb, 1.0);
        line(from, to);
        let _ = cr.stroke();
        let (a, b) = (point(from), point(to));
        let angle = (b.1 - a.1).atan2(b.0 - a.0);
        let head = 9.0;
        cr.move_to(b.0, b.1);
        cr.line_to(
            b.0 - head * (angle - 0.4).cos(),
            b.1 - head * (angle - 0.4).sin(),
        );
        cr.line_to(
            b.0 - head * (angle + 0.4).cos(),
            b.1 - head * (angle + 0.4).sin(),
        );
        cr.close_path();
        let _ = cr.fill();
    };
    let basis = |axis: Vec3| {
        let helper = if axis[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = unit(cross(axis, helper));
        (u, cross(axis, u))
    };
    // A ring with an arrowhead around `axis`, centred `offset` along it.
    let ring = |axis: Vec3, offset: f64, radius: f64, rgb: Vec3| {
        let (u, v) = basis(axis);
        let at = |angle: f64| {
            add(
                scale(axis, offset),
                add(
                    scale(u, radius * angle.cos()),
                    scale(v, radius * angle.sin()),
                ),
            )
        };
        let steps = 40;
        let sweep = TAU * 0.8;
        cr.set_line_width(2.0);
        source(rgb, 0.9);
        let start = point(at(0.0));
        cr.move_to(start.0, start.1);
        for step in 1..=steps {
            let (x, y) = point(at(sweep * f64::from(step) / f64::from(steps)));
            cr.line_to(x, y);
        }
        let _ = cr.stroke();
        arrow(at(sweep - 0.25), at(sweep), rgb, 2.0);
    };

    let axes = axes(mode, device);
    if let (Some(half_angle), Some(&axis)) = (axes.cone, axes.turn.first()) {
        let length = 1.35;
        let (u, v) = basis(axis);
        let rim = |angle: f64| {
            add(
                scale(axis, length * half_angle.cos()),
                add(
                    scale(u, length * half_angle.sin() * angle.cos()),
                    scale(v, length * half_angle.sin() * angle.sin()),
                ),
            )
        };
        cr.set_dash(&[4.0, 4.0], 0.0);
        cr.set_line_width(1.2);
        source(colors.turn, 0.6);
        let start = point(rim(0.0));
        cr.move_to(start.0, start.1);
        for step in 1..=48 {
            let (x, y) = point(rim(TAU * f64::from(step) / 48.0));
            cr.line_to(x, y);
        }
        for quarter in 0..4 {
            line([0.0; 3], rim(TAU * f64::from(quarter) / 4.0));
        }
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    }
    for &axis in &axes.turn {
        arrow(scale(axis, -1.35), scale(axis, 1.5), colors.turn, 2.5);
        ring(axis, 1.15, 0.3, colors.turn);
    }
    arrow(
        scale(axes.pitch, -1.55),
        scale(axes.pitch, 1.65),
        colors.pitch,
        2.5,
    );
    ring(axes.pitch, 1.4, 0.22, colors.pitch);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3)
    }

    fn reading(gyro_dps: [f32; 3], accel_g: [f32; 3]) -> Option<ImuReading> {
        Some(ImuReading { gyro_dps, accel_g })
    }

    #[test]
    #[ignore = "requires a Wayland compositor"]
    fn a_removed_group_releases_its_illustrations() {
        // The Gyro page is rebuilt on every visit, so a group that keeps
        // itself alive leaks a copy each time the page is opened.
        gtk::gdk::set_allowed_backends("wayland");
        adw::init().unwrap();
        let window = gtk::Window::new();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.set_child(Some(&root));
        let group = group(AimMode::ALL[0].as_str(), &LivePreview::default(), |_| {});
        let areas: Vec<_> = crate::ui::tests::descendants::<gtk::DrawingArea>(group.upcast_ref())
            .iter()
            .map(|area| area.downgrade())
            .collect();
        assert_eq!(areas.len(), 2);
        root.append(&group);
        window.present();
        let main = gtk::glib::MainContext::default();
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while !group.is_mapped() {
            assert!(Instant::now() < deadline, "group was not mapped");
            main.iteration(false);
        }
        root.remove(&group);
        drop(group);
        // Widgets can hold references briefly while pending frames finish.
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while areas.iter().any(|area| area.upgrade().is_some()) {
            assert!(
                Instant::now() < deadline,
                "the removed group kept its illustrations alive"
            );
            main.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        window.close();
    }

    #[test]
    fn every_mode_has_a_distinct_name_and_description() {
        let names: std::collections::HashSet<_> = AimMode::ALL
            .into_iter()
            .map(|mode| describe(mode).0)
            .collect();
        assert_eq!(names.len(), AimMode::ALL.len());
        assert!(
            AimMode::ALL
                .into_iter()
                .all(|mode| describe(mode).1.len() > 40)
        );
    }

    #[test]
    fn gravity_spaces_keep_their_axes_level_while_local_axes_tilt() {
        let device = demo_orientation(1.0).axes();
        let local = axes(AimMode::Gyro, device);
        assert!(local.turn[0][1] < 0.99);
        assert_eq!(axes(AimMode::WorldTurn, device).turn, vec![[0.0, 1.0, 0.0]]);
        for mode in [AimMode::PlayerLean, AimMode::WorldLean] {
            assert!(axes(mode, device).turn[0][1].abs() < 1e-9);
        }
        assert!(axes(AimMode::WorldTurn, device).pitch[1].abs() < 1e-9);
        assert_eq!(axes(AimMode::LocalCombined, device).turn.len(), 2);
    }

    #[test]
    fn first_reading_levels_the_model_from_gravity() {
        let mut pose = Pose::default();
        let now = Instant::now();
        pose.observe(reading([0.0; 3], [0.0, 1.0, 0.0]), now);
        assert!(pose.live);
        assert!(close(
            pose.orientation.rotate([0.0, 1.0, 0.0]),
            [0.0, 1.0, 0.0]
        ));
        // Lying on its right side: device X points down.
        pose.observe(None, now);
        assert!(!pose.live);
        pose.observe(reading([0.0; 3], [-1.0, 0.0, 0.0]), now);
        assert!(close(
            pose.orientation.rotate([1.0, 0.0, 0.0]),
            [0.0, -1.0, 0.0]
        ));
    }

    #[test]
    fn gyro_turns_the_model_and_gravity_corrects_tilt() {
        let mut pose = Pose::default();
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        pose.observe(reading([0.0; 3], [0.0, 1.0, 0.0]), at(0));
        // Yaw left at 90 °/s for 0.5 s while gravity stays straight down.
        for ms in (10..=500).step_by(10) {
            pose.observe(reading([0.0, 90.0, 0.0], [0.0, 1.0, 0.0]), at(ms));
        }
        let forward = pose.orientation.rotate([0.0, 0.0, -1.0]);
        let heading = (-forward[0]).atan2(-forward[2]).to_degrees();
        // 45° of yaw, less a little heading recentring.
        assert!((35.0..45.0).contains(&heading), "{heading}");
        assert!(close(
            pose.orientation.rotate([0.0, 1.0, 0.0]),
            [0.0, 1.0, 0.0]
        ));

        // Pitching up 90 °/s for 0.5 s tilts the top toward the player.
        let mut pose = Pose::default();
        pose.observe(reading([0.0; 3], [0.0, 1.0, 0.0]), at(0));
        for ms in (10..=500).step_by(10) {
            pose.observe(reading([90.0, 0.0, 0.0], [0.0, 1.0, 0.0]), at(ms));
        }
        let up = pose.orientation.rotate([0.0, 1.0, 0.0]);
        assert!(up[2] > 0.3, "{up:?}");
        // With the controller held still, gravity pulls it back to level.
        for ms in (510..=4000).step_by(10) {
            pose.observe(reading([0.0; 3], [0.0, 1.0, 0.0]), at(ms));
        }
        assert!(pose.orientation.rotate([0.0, 1.0, 0.0])[1] > 0.99);
    }

    #[test]
    fn a_long_pause_restarts_from_gravity_instead_of_jumping() {
        let mut pose = Pose::default();
        let start = Instant::now();
        pose.observe(reading([0.0; 3], [0.0, 1.0, 0.0]), start);
        pose.observe(
            reading([500.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            start + std::time::Duration::from_secs(2),
        );
        assert!(close(
            pose.orientation.rotate([0.0, 1.0, 0.0]),
            [0.0, 1.0, 0.0]
        ));
    }

    fn trace_end(mode: AimMode, gyro_dps: [f32; 3], accel_g: [f32; 3]) -> [f64; 2] {
        let start = Instant::now();
        let mut trace = Trace::new(start);
        for ms in (0..=100).step_by(10) {
            trace.feed(
                mode,
                start + std::time::Duration::from_millis(ms),
                gyro_dps,
                accel_g,
            );
        }
        trace.points.back().unwrap().1
    }

    #[test]
    fn mouse_trace_moves_like_the_gyro_mouse_in_each_space() {
        let flat = [0.0, 1.0, 0.0];
        // Turning left (positive yaw) moves the mouse left.
        let [x, y] = trace_end(AimMode::Gyro, [0.0, 90.0, 0.0], flat);
        assert!(x < -0.1 && y.abs() < 1e-6, "{x} {y}");
        // Rolling does nothing in local yaw but turns in local roll.
        assert_eq!(trace_end(AimMode::Gyro, [0.0, 0.0, 90.0], flat)[0], 0.0);
        assert!(trace_end(AimMode::LocalRoll, [0.0, 0.0, 90.0], flat)[0] < -0.1);
        // Pitching up moves the mouse up.
        assert!(trace_end(AimMode::PlayerTurn, [90.0, 0.0, 0.0], flat)[1] < -0.1);
        // Lying on its back, yaw about the device axis is roll for the player.
        let upright = [0.0, 0.0, 1.0];
        assert!(trace_end(AimMode::Gyro, [0.0, 90.0, 0.0], upright)[0] < -0.1);
        assert!(trace_end(AimMode::WorldTurn, [0.0, 90.0, 0.0], upright)[0].abs() < 1e-3);
    }

    #[test]
    fn demo_motion_produces_movement_and_mode_changes_clear_the_trail() {
        let start = Instant::now();
        let mut trace = Trace::new(start);
        for frame in 0..120 {
            let seconds = f64::from(frame) / 60.0;
            trace.feed_demo(
                AimMode::PlayerTurn,
                start + std::time::Duration::from_secs_f64(seconds),
                seconds,
            );
        }
        assert!(trace.points.len() > 100);
        assert!(
            trace
                .points
                .iter()
                .any(|&(_, [x, y])| x.abs() > 0.05 || y.abs() > 0.05)
        );
        trace.feed_demo(
            AimMode::WorldLean,
            start + std::time::Duration::from_secs(3),
            3.0,
        );
        assert!(trace.points.len() <= 1);
    }

    /// Renders every mode to `GYRO_SPACE_RENDER_DIR` as raw BGRA images.
    #[test]
    #[ignore = "writes images for visual review"]
    fn render_gyro_spaces() {
        let Some(dir) = std::env::var_os("GYRO_SPACE_RENDER_DIR") else {
            return;
        };
        let colors = Colors {
            fg: [0.15, 0.15, 0.18],
            bg: [0.98, 0.98, 0.98],
            turn: [0.21, 0.52, 0.89],
            pitch: [0.90, 0.38, 0.0],
        };
        for mode in AimMode::ALL {
            let start = Instant::now();
            let mut trace = Trace::new(start);
            let end = 6.0;
            for frame in 0..=360 {
                let seconds = end * f64::from(frame) / 360.0;
                let now = start + std::time::Duration::from_secs_f64(seconds);
                trace.feed_demo(mode, now, seconds);
            }
            let mut surface =
                gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 640, 260).unwrap();
            {
                let cr = gtk::cairo::Context::new(&surface).unwrap();
                cr.set_source_rgb(0.98, 0.98, 0.98);
                cr.paint().unwrap();
                draw(
                    &cr,
                    440.0,
                    260.0,
                    mode,
                    demo_orientation(end).axes(),
                    colors,
                );
                cr.translate(450.0, 40.0);
                draw_trace(&cr, 180.0, 180.0, trace.points(), colors.fg, colors.turn);
            }
            surface.flush();
            let data = surface.data().unwrap().to_vec();
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{}.bgra", mode.as_str())),
                data,
            )
            .unwrap();
        }
    }
}
