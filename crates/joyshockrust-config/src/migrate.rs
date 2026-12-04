//! Rewrites older profile spellings to the current ones.
//!
//! The profile parser accepts only the current spelling. Profiles read from
//! disk pass through [`migrate`] first, and the bridge and editor write the
//! result back, so each older spelling is converted once and in one place.
//! The rewrites keep the profile's behaviour, with one exception: a physical
//! button with keyboard or mouse bindings gets an explicit
//! `[keyboard.button_output]` route, which keeps it out of the virtual
//! gamepad.

use joyshockrust_core::DEFAULT_TRIGGER_THRESHOLDS;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

use crate::profile::keys;

/// A profile rewritten to the current spelling.
#[derive(Debug, PartialEq, Eq)]
pub struct Migrated {
    pub text: String,
    /// One line per rewrite, for the log.
    pub changes: Vec<String>,
}

/// Returns `None` when the profile already uses only current spellings.
pub fn migrate(source: &str) -> Result<Option<Migrated>, toml_edit::TomlError> {
    let mut doc: DocumentMut = source.parse()?;
    let mut changes = Vec::new();
    aim_mode(&mut doc, &mut changes);
    stick_curve(&mut doc, &mut changes);
    bridge_controller_fields(&mut doc, &mut changes);
    for side in SIDES {
        trigger_travel(&mut doc, side, &mut changes);
        trigger_bindings(&mut doc, side, &mut changes);
    }
    button_outputs(&mut doc, &mut changes);
    Ok((!changes.is_empty()).then(|| Migrated {
        text: doc.to_string(),
        changes,
    }))
}

const SIDES: [&str; 2] = ["l2", "r2"];
const AIM_MODE_RENAMES: [(&str, &str); 2] =
    [("sensor-fusion", "world-turn"), ("local-yaw", "gyro")];
const BRIDGE_CONTROLLER_FIELDS: [&str; 3] = ["transport", "model", "controller_id"];

fn replace(slot: &mut Value, new: impl Into<Value>) {
    let decor = slot.decor().clone();
    *slot = new.into();
    *slot.decor_mut() = decor;
}

fn aim_mode(doc: &mut DocumentMut, changes: &mut Vec<String>) {
    let Some(slot) = doc
        .get_mut(keys::GYRO)
        .and_then(Item::as_table_like_mut)
        .and_then(|gyro| gyro.get_mut(keys::gyro::AIM_MODE))
        .and_then(Item::as_value_mut)
    else {
        return;
    };
    if let Some(&(old, new)) = AIM_MODE_RENAMES
        .iter()
        .find(|(old, _)| slot.as_str() == Some(old))
    {
        replace(slot, new);
        changes.push(format!("gyro.aim_mode \"{old}\" is now \"{new}\""));
    }
}

/// A shared `stick_curve` applied to each stick without its own curve.
fn stick_curve(doc: &mut DocumentMut, changes: &mut Vec<String>) {
    let Some(shared) = doc.remove("stick_curve") else {
        return;
    };
    let Some(shared) = shared.as_value().cloned() else {
        doc.insert("stick_curve", shared);
        return;
    };
    for key in [keys::STICK_CURVE_LEFT, keys::STICK_CURVE_RIGHT] {
        if !doc.contains_key(key) {
            let mut value = shared.clone();
            value.decor_mut().clear();
            doc.insert(key, Item::Value(value));
        }
    }
    changes.push(format!(
        "stick_curve is now {} and {}",
        keys::STICK_CURVE_LEFT,
        keys::STICK_CURVE_RIGHT
    ));
}

/// Controller selection moved to controller.toml, and the profile's copies
/// have been ignored since, so removing them keeps behaviour unchanged.
fn bridge_controller_fields(doc: &mut DocumentMut, changes: &mut Vec<String>) {
    let Some(bridge) = doc.get_mut("bridge").and_then(Item::as_table_like_mut) else {
        return;
    };
    let mut removed = Vec::new();
    for key in BRIDGE_CONTROLLER_FIELDS {
        if bridge.remove(key).is_some() {
            removed.push(key);
        }
    }
    if removed.is_empty() {
        return;
    }
    if bridge.is_empty() {
        doc.remove("bridge");
    }
    changes.push(format!(
        "removed ignored bridge.{} (controller selection is in {})",
        removed.join(", bridge."),
        crate::paths::CONTROLLER_FILE
    ));
}

fn trigger_table<'a>(doc: &'a mut DocumentMut, side: &str) -> Option<&'a mut dyn TableLike> {
    doc.get_mut("triggers")
        .and_then(Item::as_table_like_mut)
        .and_then(|triggers| triggers.get_mut(side))
        .and_then(Item::as_table_like_mut)
}

/// `full_travel_percent` becomes `travel_limit_percent` where both mean the
/// same thing: when stages are already relative to travel, or when a
/// `travel_limit_percent` overrides it anyway.
fn trigger_travel(doc: &mut DocumentMut, side: &str, changes: &mut Vec<String>) {
    let Some(settings) = trigger_table(doc, side) else {
        return;
    };
    if !settings.contains_key("full_travel_percent") {
        return;
    }
    if settings.contains_key("travel_limit_percent") {
        settings.remove("full_travel_percent");
        changes.push(format!(
            "removed triggers.{side}.full_travel_percent, overridden by travel_limit_percent"
        ));
    } else if settings
        .get("full_pull_exclusive")
        .and_then(Item::as_bool)
        .unwrap_or(false)
    {
        let value = settings.remove("full_travel_percent").expect("checked");
        settings.insert("travel_limit_percent", value);
        changes.push(format!(
            "triggers.{side}.full_travel_percent is now travel_limit_percent"
        ));
    }
}

fn stage_thresholds(doc: &DocumentMut, side: &str) -> Option<[u8; 4]> {
    let Some(configured) = doc
        .get("triggers")
        .and_then(|triggers| triggers.get(side))
        .and_then(|settings| settings.get("thresholds"))
    else {
        return Some(DEFAULT_TRIGGER_THRESHOLDS);
    };
    let values: Vec<u8> = configured
        .as_array()?
        .iter()
        .map(|value| {
            value
                .as_integer()
                .and_then(|value| u8::try_from(value).ok())
        })
        .collect::<Option<_>>()?;
    values.try_into().ok()
}

fn bool_at(doc: &DocumentMut, path: [&str; 3]) -> bool {
    doc.get(path[0])
        .and_then(|item| item.get(path[1]))
        .and_then(|item| item.get(path[2]))
        .and_then(Item::as_bool)
        .unwrap_or(false)
}

/// Explicit thresholds that match a configured stage exactly become that
/// stage's name: `l2:<full pull>:<full release>` is `l2:full`, and the
/// four-value partial form is `l2:partial` when both read the same
/// keep-partial setting.
fn trigger_bindings(doc: &mut DocumentMut, side: &str, changes: &mut Vec<String>) {
    let Some(thresholds) = stage_thresholds(doc, side) else {
        return;
    };
    let same_keep_partial = bool_at(doc, ["keyboard", "keep_partial", side])
        == bool_at(doc, ["triggers", side, "keep_partial"]);
    let as_percent = |text: &str| {
        let value: f32 = text.parse().ok()?;
        let percent = value * 100.0;
        ((percent - percent.round()).abs() < 1e-3).then(|| percent.round())
    };
    let matches = |values: &[&str], expected: &[u8]| {
        values.len() == expected.len()
            && values
                .iter()
                .zip(expected)
                .all(|(text, &want)| as_percent(text) == Some(f32::from(want)))
    };
    let Some(bindings) = doc
        .get_mut("keyboard")
        .and_then(Item::as_table_like_mut)
        .and_then(|keyboard| keyboard.get_mut("bindings"))
    else {
        return;
    };
    let mut rename = |slot: &mut Value| {
        let Some(spec) = slot.as_str() else {
            return;
        };
        let mut fields = spec.split(':');
        if fields.next() != Some(side) {
            return;
        }
        let values: Vec<&str> = fields.collect();
        let stage = if matches(&values, &thresholds[2..]) {
            "full"
        } else if same_keep_partial && matches(&values, &thresholds) {
            "partial"
        } else {
            return;
        };
        let old = spec.to_owned();
        let new = format!("{side}:{stage}");
        replace(slot, new.as_str());
        changes.push(format!(
            "keyboard binding trigger \"{old}\" is now \"{new}\""
        ));
    };
    if let Some(tables) = bindings.as_array_of_tables_mut() {
        for table in tables.iter_mut() {
            if let Some(slot) = table.get_mut("trigger").and_then(Item::as_value_mut) {
                rename(slot);
            }
        }
    } else if let Some(array) = bindings.as_array_mut() {
        for table in array.iter_mut().filter_map(Value::as_inline_table_mut) {
            if let Some(slot) = table.get_mut("trigger") {
                rename(slot);
            }
        }
    }
}

/// Whether any action of an input sends a keyboard key.
fn sends_keyboard_key(action: &Value) -> bool {
    let is_mouse_button = |name: &str| {
        name.parse::<evdev::KeyCode>()
            .is_ok_and(crate::linux_keys::is_mouse_button)
    };
    match action {
        Value::String(key) => !is_mouse_button(key.value()),
        Value::Array(keys) => keys
            .iter()
            .filter_map(Value::as_str)
            .any(|key| !is_mouse_button(key)),
        _ => false,
    }
}

/// Every physical button, D-pad direction or trigger with keyboard or mouse
/// bindings gets an explicit route: `keyboard` when any binding sends a
/// keyboard key, otherwise `mouse`, which covers mouse buttons and
/// scrolling. Touch regions and chords keep no route.
fn button_outputs(doc: &mut DocumentMut, changes: &mut Vec<String>) {
    let Some(keyboard) = doc.get_mut("keyboard").and_then(Item::as_table_like_mut) else {
        return;
    };
    let mut found: Vec<(String, bool)> = Vec::new();
    let mut visit = |binding: &dyn TableLike| {
        let Some(input) = binding
            .get("button")
            .or_else(|| binding.get("trigger"))
            .and_then(Item::as_str)
        else {
            return;
        };
        if input.starts_with("touch:") || input.starts_with("click:") {
            return;
        }
        let physical = input.split(':').next().unwrap_or(input).to_owned();
        let index = match found.iter().position(|(name, _)| *name == physical) {
            Some(index) => index,
            None => {
                found.push((physical, false));
                found.len() - 1
            }
        };
        found[index].1 |= ["tap", "hold", "double_tap"].into_iter().any(|gesture| {
            binding
                .get(gesture)
                .and_then(Item::as_value)
                .is_some_and(sends_keyboard_key)
        });
    };
    match keyboard.get("bindings") {
        Some(Item::ArrayOfTables(tables)) => tables.iter().for_each(|table| visit(table)),
        Some(Item::Value(Value::Array(array))) => array
            .iter()
            .filter_map(Value::as_inline_table)
            .for_each(|table| visit(table)),
        _ => {}
    }
    if found.is_empty() {
        return;
    }
    let Some(routes) = keyboard
        .entry("button_output")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
    else {
        return;
    };
    for (physical, keyboard) in found {
        if routes.contains_key(&physical) {
            continue;
        }
        let route = if keyboard { "keyboard" } else { "mouse" };
        routes.insert(&physical, toml_edit::value(route));
        changes.push(format!(
            "keyboard.button_output.{physical} is now \"{route}\""
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn migrated(source: &str) -> (String, usize) {
        let result = migrate(source).unwrap().expect("a rewrite");
        (result.text, result.changes.len())
    }

    #[test]
    fn current_profiles_are_left_alone() {
        assert_eq!(
            migrate("version = 1\nstick_curve_left = 2\n[gyro]\naim_mode = \"world-turn\"\n")
                .unwrap(),
            None
        );
    }

    #[test]
    fn aim_mode_aliases_become_current_names_keeping_comments() {
        let (text, count) = migrated("version = 1\n[gyro]\naim_mode = \"sensor-fusion\" # mine\n");
        assert_eq!(
            text,
            "version = 1\n[gyro]\naim_mode = \"world-turn\" # mine\n"
        );
        assert_eq!(count, 1);
        let (text, _) = migrated("version = 1\n[gyro]\naim_mode = 'local-yaw'\n");
        assert!(text.contains("aim_mode = \"gyro\""));
    }

    #[test]
    fn shared_stick_curve_fills_only_unset_sides() {
        let (text, _) = migrated("version = 1\nstick_curve = 2\nstick_curve_right = 1\n");
        let doc: DocumentMut = text.parse().unwrap();
        assert!(!doc.contains_key("stick_curve"));
        assert_eq!(doc["stick_curve_left"].as_integer(), Some(2));
        assert_eq!(doc["stick_curve_right"].as_integer(), Some(1));
    }

    #[test]
    fn ignored_bridge_controller_fields_are_removed() {
        let (text, _) = migrated(
            "version = 1\n[bridge]\ntransport = \"usb\"\nmodel = \"dualsense\"\ngamepad = \"xbox360\"\n",
        );
        assert_eq!(text, "version = 1\n[bridge]\ngamepad = \"xbox360\"\n");
        let (text, _) = migrated("version = 1\n[bridge]\ncontroller_id = \"00:11:22:33:44:55\"\n");
        assert_eq!(text, "version = 1\n");
    }

    #[test]
    fn full_travel_is_renamed_only_where_it_means_the_travel_limit() {
        let (text, _) = migrated(
            "version = 1\n[triggers.l2]\nfull_travel_percent = 60\nfull_pull_exclusive = true\n",
        );
        assert!(text.contains("travel_limit_percent = 60"));
        assert!(!text.contains("full_travel_percent"));
        let (text, _) = migrated(
            "version = 1\n[triggers.r2]\nfull_travel_percent = 60\ntravel_limit_percent = 80\n",
        );
        assert!(!text.contains("full_travel_percent"));
        assert!(text.contains("travel_limit_percent = 80"));
        assert_eq!(
            migrate("version = 1\n[triggers.l2]\nfull_travel_percent = 60\n").unwrap(),
            None
        );
    }

    #[test]
    fn explicit_thresholds_matching_a_stage_become_its_name() {
        let source = "version = 1\n\
            [triggers.r2]\nthresholds = [30, 20, 90, 80]\n\
            [[keyboard.bindings]]\ntrigger = \"l2:0.95:0.85\"\nhold = \"KEY_A\"\n\
            [[keyboard.bindings]]\ntrigger = \"l2:0.45:0.35:0.95:0.85\"\nhold = \"KEY_B\"\n\
            [[keyboard.bindings]]\ntrigger = \"r2:0.9:0.8\"\nhold = \"KEY_C\"\n\
            [[keyboard.bindings]]\ntrigger = \"l2:0.35:0.25\"\nhold = \"KEY_D\"\n";
        let (text, count) = migrated(source);
        assert_eq!(count, 5);
        assert!(text.contains("trigger = \"l2:full\""));
        assert!(text.contains("trigger = \"l2:partial\""));
        assert!(text.contains("trigger = \"r2:full\""));
        assert!(text.contains("trigger = \"l2:0.35:0.25\""));
    }

    #[test]
    fn partial_form_keeps_thresholds_when_keep_partial_differs() {
        let source = "version = 1\n\
            [keyboard.keep_partial]\nl2 = true\n\
            [keyboard.button_output]\nl2 = \"keyboard\"\n\
            [[keyboard.bindings]]\ntrigger = \"l2:0.45:0.35:0.95:0.85\"\nhold = \"KEY_B\"\n";
        assert_eq!(migrate(source).unwrap(), None);
    }

    #[test]
    fn inline_binding_arrays_are_rewritten_too() {
        let (text, _) = migrated(
            "version = 1\n[keyboard]\nbindings = [{ trigger = \"r2:0.95:0.85\", hold = \"KEY_A\" }]\n",
        );
        assert!(text.contains("trigger = \"r2:full\""));
    }

    #[test]
    fn bound_buttons_get_an_explicit_route() {
        let source = "version = 1\n\
            [[keyboard.bindings]]\nbutton = \"cross\"\ntap = \"KEY_SPACE\"\n\
            [[keyboard.bindings]]\nbutton = \"r1\"\ntap = [\"KEY_LEFTSHIFT\", \"BTN_LEFT\"]\n\
            [[keyboard.bindings]]\ntrigger = \"r2:0.6:0.4\"\nhold = \"BTN_LEFT\"\n\
            [[keyboard.bindings]]\nbutton = \"square\"\nhold = { scroll = \"up\" }\n\
            [[keyboard.bindings]]\nbutton = \"circle\"\ntap = \"KEY_E\"\n\
            [[keyboard.bindings]]\nchord = [\"l1\", \"r1\"]\ntap = \"KEY_Q\"\n\
            [keyboard.button_output]\ncircle = \"keyboard\"\n";
        let (text, changes) = migrated(source);
        assert_eq!(changes, 4);
        let doc: DocumentMut = text.parse().unwrap();
        let routes = &doc["keyboard"]["button_output"];
        for (button, route) in [
            ("cross", "keyboard"),
            ("r1", "keyboard"),
            ("r2", "mouse"),
            ("square", "mouse"),
            ("circle", "keyboard"),
        ] {
            assert_eq!(routes[button].as_str(), Some(route), "{button}");
        }
        assert!(routes.get("l1").is_none());
        assert_eq!(migrate(&text).unwrap(), None);
    }
}
