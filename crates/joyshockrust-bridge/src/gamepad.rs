//! Virtual gamepad controls from a controller report.

use joyshockrust_config::profile::{RuntimeOptions, gyro::Options};
use joyshockrust_core::Controls;
use joyshockrust_input::InputReport;
use joyshockrust_mapping::{
    gamepad::{GamepadMapping, RemapState},
    touchpad::ClickState,
};

/// The virtual gamepad controls for one report under the active profile.
pub fn controls(
    runtime: &RuntimeOptions,
    active_gyro: Option<Options>,
    report: &InputReport,
    layer_state: &mut RemapState,
    touch_click: &mut ClickState,
) -> Controls {
    GamepadMapping {
        stick_curve: runtime.stick_curve,
        flick_stick: active_gyro
            .filter(|options| options.flick_stick.is_some())
            .map(|options| options.flick_stick_side),
        suppressed: runtime
            .keyboard
            .as_ref()
            .map_or_else(Default::default, |keyboard| keyboard.gamepad_mask.buttons),
        touchpad: runtime.touchpad.as_ref(),
        trigger_stages: runtime.trigger_stages,
        trigger_full_travel: runtime.trigger_full_travel,
        trigger_analog_routes: runtime.trigger_analog_routes,
        remaps: &runtime.remaps,
    }
    .apply(
        report.controls,
        report.touch_contacts,
        layer_state,
        touch_click,
    )
}
