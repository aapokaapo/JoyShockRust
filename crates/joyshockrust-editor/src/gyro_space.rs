//! Aim mode selection with a description and a 3D sketch of each gyro space.

use std::{cell::Cell, f64::consts::TAU, rc::Rc};

use adw::{gtk, prelude::*};
use joyshockrust_motion::AimMode;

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
pub fn group(current: &str, changed: impl Fn(&str) + 'static) -> adw::PreferencesGroup {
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
        .content_height(220)
        .margin_top(6)
        .build();
    area.update_property(&[gtk::accessible::Property::Label("Gyro space illustration")]);
    let legend = gtk::Label::builder()
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .label("Blue · Sideways aim axis    Orange · Up and down axis    Dashed · Forgiven range")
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

    let started = std::time::Instant::now();
    let phase = Rc::new(Cell::new(0.0));
    area.set_draw_func({
        let phase = phase.clone();
        move |area, cr, width, height| {
            if let Some(mode) = mode.get() {
                let style = area.style_context();
                let fg = style.color();
                let colors = Colors {
                    fg: rgb(fg),
                    turn: rgb(style.lookup_color("accent_color").unwrap_or(fg)),
                    pitch: rgb(style.lookup_color("warning_color").unwrap_or(fg)),
                };
                draw(
                    cr,
                    f64::from(width),
                    f64::from(height),
                    mode,
                    phase.get(),
                    colors,
                );
            }
        }
    });
    area.add_tick_callback(move |area, _| {
        if area.settings().is_gtk_enable_animations() {
            phase.set(started.elapsed().as_secs_f64());
            area.queue_draw();
        }
        gtk::glib::ControlFlow::Continue
    });

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    panel.append(&description);
    panel.append(&area);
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
    pub turn: Vec3,
    pub pitch: Vec3,
}

/// Controller orientation at `time` seconds as device axes in world space.
/// World and device axes: X right, Y up, Z toward the player.
fn orientation(time: f64) -> [Vec3; 3] {
    let pitch = (25.0 + 30.0 * (time * 0.55).sin()).to_radians();
    let roll = (22.0 * (time * 0.37).sin()).to_radians();
    // Pitch about world X after rolling about device Z.
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();
    let rotate = |v: Vec3| {
        let rolled = [v[0] * cr - v[1] * sr, v[0] * sr + v[1] * cr, v[2]];
        [
            rolled[0],
            rolled[1] * cp - rolled[2] * sp,
            rolled[1] * sp + rolled[2] * cp,
        ]
    };
    [
        rotate([1.0, 0.0, 0.0]),
        rotate([0.0, 1.0, 0.0]),
        rotate([0.0, 0.0, 1.0]),
    ]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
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

/// Draws a controller, the world floor and the axes used by `mode`.
pub fn draw(
    cr: &gtk::cairo::Context,
    width: f64,
    height: f64,
    mode: AimMode,
    time: f64,
    colors: Colors,
) {
    let size = (width.min(height * 1.6) * 0.19).max(1.0);
    let center = (width / 2.0, height * 0.52);
    // Camera behind, right of and above the player, looking forward.
    let (sy, cy) = (-0.55f64).sin_cos();
    let (sx, cx) = 0.38f64.sin_cos();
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
    let floor = -1.05;
    for step in -4..=4 {
        let t = f64::from(step) * 0.4;
        line([t, floor, -1.6], [t, floor, 1.6]);
        line([-1.6, floor, t], [1.6, floor, t]);
    }
    let _ = cr.stroke();

    let device = orientation(time);
    let [right, up_axis, back] = device;
    let body = |x: f64, y: f64, z: f64| {
        add(
            add(scale(right, x * 0.95), scale(up_axis, y * 0.16)),
            scale(back, z * 0.5),
        )
    };
    // Faces as corner sign patterns, drawn far to near.
    let faces: [[(f64, f64, f64); 4]; 6] = [
        [(-1., 1., -1.), (1., 1., -1.), (1., 1., 1.), (-1., 1., 1.)],
        [
            (-1., -1., -1.),
            (1., -1., -1.),
            (1., -1., 1.),
            (-1., -1., 1.),
        ],
        [(-1., -1., 1.), (1., -1., 1.), (1., 1., 1.), (-1., 1., 1.)],
        [
            (-1., -1., -1.),
            (1., -1., -1.),
            (1., 1., -1.),
            (-1., 1., -1.),
        ],
        [(1., -1., -1.), (1., 1., -1.), (1., 1., 1.), (1., -1., 1.)],
        [
            (-1., -1., -1.),
            (-1., 1., -1.),
            (-1., 1., 1.),
            (-1., -1., 1.),
        ],
    ];
    let mut faces: Vec<_> = faces
        .iter()
        .map(|face| {
            let corners = face.map(|(x, y, z)| body(x, y, z));
            let depth = corners.iter().map(|&c| view(c).2).sum::<f64>();
            (depth, corners)
        })
        .collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    cr.set_line_width(1.2);
    for (_, corners) in &faces {
        let start = point(corners[0]);
        cr.move_to(start.0, start.1);
        for &corner in &corners[1..] {
            let (x, y) = point(corner);
            cr.line_to(x, y);
        }
        cr.close_path();
        source(colors.fg, 0.10);
        let _ = cr.fill_preserve();
        source(colors.fg, 0.45);
        let _ = cr.stroke();
    }
    // Thumbsticks on top and triggers on the far edge show which way is up and forward.
    for side in [-0.45, 0.45] {
        let stick = body(side, 1.0, 0.1);
        let (x, y) = point(stick);
        cr.arc(x, y, size * 0.07, 0.0, TAU);
        source(colors.fg, 0.55);
        let _ = cr.fill();
        line(body(side - 0.18, 1.0, -1.0), body(side + 0.18, 1.0, -1.0));
        cr.set_line_width(4.0);
        let _ = cr.stroke();
        cr.set_line_width(1.2);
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
        let length = 1.25;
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
        arrow(scale(axis, -1.3), scale(axis, 1.45), colors.turn, 2.5);
        ring(axis, 1.05, 0.32, colors.turn);
    }
    arrow(
        scale(axes.pitch, -1.5),
        scale(axes.pitch, 1.6),
        colors.pitch,
        2.5,
    );
    ring(axes.pitch, 1.3, 0.22, colors.pitch);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let device = orientation(1.0);
        let local = axes(AimMode::Gyro, device);
        assert!(local.turn[0][1] < 0.99);
        assert_eq!(axes(AimMode::WorldTurn, device).turn, vec![[0.0, 1.0, 0.0]]);
        for mode in [AimMode::PlayerLean, AimMode::WorldLean] {
            assert!(axes(mode, device).turn[0][1].abs() < 1e-9);
        }
        assert!(axes(AimMode::WorldTurn, device).pitch[1].abs() < 1e-9);
        assert_eq!(axes(AimMode::LocalCombined, device).turn.len(), 2);
    }

    /// Renders every mode to `GYRO_SPACE_RENDER_DIR` as raw RGBA images.
    #[test]
    #[ignore = "writes images for visual review"]
    fn render_gyro_spaces() {
        let Some(dir) = std::env::var_os("GYRO_SPACE_RENDER_DIR") else {
            return;
        };
        let colors = Colors {
            fg: [0.15, 0.15, 0.18],
            turn: [0.21, 0.52, 0.89],
            pitch: [0.90, 0.38, 0.0],
        };
        for mode in AimMode::ALL {
            let mut surface =
                gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 440, 220).unwrap();
            {
                let cr = gtk::cairo::Context::new(&surface).unwrap();
                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.paint().unwrap();
                draw(&cr, 440.0, 220.0, mode, 1.2, colors);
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
