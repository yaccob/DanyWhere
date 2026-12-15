//! DanyWhere: what a change of the profile values in use needs beyond
//! storing them (contract V4 of the plan of 2026-11-19): switching the
//! profile in use, deleting it, or changing a default that the profile in
//! use follows (`profile_layers`).
//!
//! [`apply`] is the one place these effects run after a switch, a delete or
//! a change through `profile_layers`' commands: the speech model, the
//! post-processing shortcuts, the window, the tray and the prompts' warning,
//! and [`apply_profile_value_effects`]. Strand D adds the shortcuts
//! (`shortcut::sync_profile_shortcuts`) there at integration.
//!
//! The settings commands do it for a value the user changes: the microphone
//! stream is reopened, the overlay moves or comes on. The same values change
//! when another profile comes into use (a switch, `profiles::after_switch`)
//! or a default a profile follows changes; [`apply_profile_value_effects`]
//! does then what the commands do, for every value that differs between the
//! settings before and after.
//!
//! Values a dictation reads when it runs (sounds, paste method, VAD, the
//! post-processing provider and key …) need nothing here. A dictation with
//! another profile than the one in use gets its own values passed without
//! any of this (`app_profiles::choose_at_start`); its microphone is opened
//! for its recording (`AudioRecordingManager::try_start_recording`).

use crate::events::CoreEvent;
use crate::machinery::{Machinery, MicrophoneStep};
use crate::notices::NoticeStoreHost;
use crate::settings::{AppSettings, OverlayStyle};
use crate::settings_access::SettingsAccess;

/// What a change from `before` to `after` (both as stored, the flat fields
/// holding the values in use) needs beyond storing: load the speech model,
/// the effects of the profile values ([`apply_profile_value_effects`]),
/// register the shortcuts of the profile that applies now
/// (`shortcut::profile_sync::sync_profile_shortcuts`, which also covers the
/// post-processing shortcuts), tell the window, the tray and the prompts'
/// warning. Call it after the settings are written.
pub fn apply<A: Machinery + NoticeStoreHost + SettingsAccess>(
    app: &A,
    before: &AppSettings,
    after: &AppSettings,
) {
    if let Some(model_id) = model_to_load(before, after) {
        app.load_model(model_id);
    }
    apply_profile_value_effects(app, before, after);
    app.sync_profile_shortcuts(before, after);
    app.send(CoreEvent::SettingsChanged {
        setting: "profiles",
    });
    app.rebuild_tray_menu();
    crate::prompt_frame::prompts_changed(app);
}

/// The speech model to load: the one in use, when it changed.
pub fn model_to_load<'a>(before: &AppSettings, after: &'a AppSettings) -> Option<&'a str> {
    (before.selected_model != after.selected_model && !after.selected_model.is_empty())
        .then_some(after.selected_model.as_str())
}

/// What a change of the values in use needs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileValueEffects {
    /// The microphone stays open between dictations (`true`) or not; set
    /// when it changed.
    pub microphone_mode: Option<bool>,
    /// The microphone, its channel or the headset option changed: the
    /// stream, if open, is opened again with them.
    pub microphone: bool,
    /// The overlay is shown (`true`) or not; set when the style changed.
    pub overlay_enabled: Option<bool>,
    /// The overlay is placed again (another position or style).
    pub place_overlay: bool,
}

impl ProfileValueEffects {
    /// Whether nothing needs doing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What the change from `before` to `after` needs.
pub fn effects_of(before: &AppSettings, after: &AppSettings) -> ProfileValueEffects {
    let style_changed = before.overlay_style != after.overlay_style;
    ProfileValueEffects {
        microphone_mode: (before.always_on_microphone != after.always_on_microphone)
            .then_some(after.always_on_microphone),
        microphone: before.selected_microphone != after.selected_microphone
            || before.clamshell_microphone != after.clamshell_microphone
            || before.selected_channel != after.selected_channel
            || before.airpods_mode != after.airpods_mode,
        overlay_enabled: style_changed.then_some(overlay_shown(after.overlay_style)),
        place_overlay: style_changed || before.overlay_position != after.overlay_position,
    }
}

/// Does what the change of the values in use from `before` to `after`
/// needs. The microphone is reopened on a thread of its own, since opening
/// a device can take seconds; a dictation is never running then (a profile
/// switch waits for it).
pub fn apply_profile_value_effects<A: Machinery + NoticeStoreHost>(
    app: &A,
    before: &AppSettings,
    after: &AppSettings,
) {
    let effects = effects_of(before, after);
    if effects.is_empty() {
        return;
    }
    log::debug!("Profile values in use changed: {effects:?}");
    if let Some(enabled) = effects.overlay_enabled {
        app.set_overlay_enabled(enabled);
    }
    if effects.place_overlay {
        app.update_overlay_position();
    }
    let steps = microphone_steps(&effects, after);
    if !steps.is_empty() {
        app.run_microphone_steps(steps);
    }
}

/// What the microphone does for `effects`, with the values in use `after`:
/// closing first and opening last opens the stream only once.
pub fn microphone_steps(effects: &ProfileValueEffects, after: &AppSettings) -> Vec<MicrophoneStep> {
    let mut steps = Vec::new();
    if effects.microphone_mode == Some(false) {
        steps.push(MicrophoneStep::OnDemand);
    }
    if effects.microphone {
        steps.push(MicrophoneStep::Reopen {
            channel: after.selected_channel,
            take_headset: after.airpods_mode,
        });
    }
    if effects.microphone_mode == Some(true) {
        steps.push(MicrophoneStep::AlwaysOn);
    }
    steps
}

/// Whether the overlay is shown with `style`.
fn overlay_shown(style: OverlayStyle) -> bool {
    style != OverlayStyle::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::OverlayPosition;

    fn settings() -> AppSettings {
        AppSettings::default()
    }

    #[test]
    fn the_same_values_need_nothing() {
        let before = settings();
        assert!(effects_of(&before, &before.clone()).is_empty());
    }

    #[test]
    fn values_a_dictation_reads_when_it_runs_need_nothing() {
        let before = settings();
        let mut after = before.clone();
        after.audio_feedback = !before.audio_feedback;
        after.mute_while_recording = !before.mute_while_recording;
        after.raise_microphone_level = !before.raise_microphone_level;
        after.vad_enabled = !before.vad_enabled;
        after.custom_words = vec!["Sayuri".to_string()];
        after.post_process_timeout_secs += 10;
        after.selected_output_device = Some("Speakers".to_string());
        assert!(effects_of(&before, &after).is_empty());
    }

    #[test]
    fn another_microphone_reopens_the_stream() {
        let before = settings();
        let changes: [fn(&mut AppSettings); 4] = [
            |s| s.selected_microphone = Some("USB".to_string()),
            |s| s.clamshell_microphone = Some("Desk".to_string()),
            |s| s.selected_channel = Some(1),
            |s| s.airpods_mode = true,
        ];
        for change in changes {
            let mut after = before.clone();
            change(&mut after);
            assert_eq!(
                effects_of(&before, &after),
                ProfileValueEffects {
                    microphone: true,
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn the_microphone_mode_follows_the_profile() {
        let before = settings();
        let mut after = before.clone();
        after.always_on_microphone = !before.always_on_microphone;
        assert_eq!(
            effects_of(&before, &after).microphone_mode,
            Some(after.always_on_microphone)
        );
        assert!(!effects_of(&before, &after).microphone);
    }

    #[test]
    fn the_overlay_comes_on_or_off_and_moves_with_its_style() {
        let mut before = settings();
        before.overlay_style = OverlayStyle::None;
        let mut after = before.clone();
        after.overlay_style = OverlayStyle::Live;
        assert_eq!(
            effects_of(&before, &after),
            ProfileValueEffects {
                overlay_enabled: Some(true),
                place_overlay: true,
                ..Default::default()
            }
        );
        // Minimal and Live are both shown: placed again, still enabled.
        let mut minimal = after.clone();
        minimal.overlay_style = OverlayStyle::Minimal;
        assert_eq!(
            effects_of(&after, &minimal),
            ProfileValueEffects {
                overlay_enabled: Some(true),
                place_overlay: true,
                ..Default::default()
            }
        );
        assert_eq!(
            effects_of(&after, &before).overlay_enabled,
            Some(overlay_shown(OverlayStyle::None))
        );
    }

    #[test]
    fn another_overlay_position_moves_the_overlay() {
        let mut before = settings();
        before.overlay_position = OverlayPosition::Bottom;
        let mut after = before.clone();
        after.overlay_position = OverlayPosition::Top;
        assert_eq!(
            effects_of(&before, &after),
            ProfileValueEffects {
                place_overlay: true,
                ..Default::default()
            }
        );
    }

    // DanyWhere: the effects go through the ports (strand W4b): the
    // machinery loads the model, runs the microphone's steps and registers
    // the shortcuts; the window and the tray hear of it.
    #[test]
    fn a_change_runs_through_the_machinery_and_tells_the_window_and_the_tray() {
        use crate::events::CoreEvent;
        use crate::machinery::testing::MachineryCall;
        use crate::surface::testing::SurfaceCall;
        let before = settings();
        let app = crate::fake_app::FakeApp::with(&before);
        let mut after = before.clone();
        after.selected_model = "canary".to_string();
        after.always_on_microphone = !before.always_on_microphone;
        after.selected_channel = Some(2);
        after.overlay_position = if before.overlay_position == OverlayPosition::Top {
            OverlayPosition::Bottom
        } else {
            OverlayPosition::Top
        };
        apply(&app, &before, &after);
        let steps = microphone_steps(&effects_of(&before, &after), &after);
        assert_eq!(
            app.machinery.take(),
            vec![
                MachineryCall::LoadModel("canary".to_string()),
                MachineryCall::Microphone(steps),
                MachineryCall::SyncProfileShortcuts(
                    before.selected_model.clone(),
                    "canary".to_string()
                ),
            ]
        );
        assert_eq!(
            app.surface.take(),
            vec![
                SurfaceCall::UpdateOverlayPosition,
                SurfaceCall::RebuildTrayMenu
            ]
        );
        assert!(matches!(
            app.sink.take().as_slice(),
            [CoreEvent::SettingsChanged {
                setting: "profiles"
            }]
        ));
    }

    #[test]
    fn nothing_to_do_for_the_values_asks_nothing_of_the_machinery_but_the_shortcuts() {
        use crate::machinery::testing::MachineryCall;
        let before = settings();
        let app = crate::fake_app::FakeApp::with(&before);
        apply(&app, &before, &before.clone());
        assert_eq!(
            app.machinery.take(),
            vec![MachineryCall::SyncProfileShortcuts(
                before.selected_model.clone(),
                before.selected_model.clone()
            )]
        );
    }

    #[test]
    fn the_microphone_closes_first_and_opens_last() {
        let mut after = settings();
        after.selected_channel = Some(1);
        after.airpods_mode = true;
        let reopen = MicrophoneStep::Reopen {
            channel: Some(1),
            take_headset: true,
        };
        let effects = |mode| ProfileValueEffects {
            microphone_mode: mode,
            microphone: true,
            ..Default::default()
        };
        assert_eq!(
            microphone_steps(&effects(Some(false)), &after),
            vec![MicrophoneStep::OnDemand, reopen]
        );
        assert_eq!(
            microphone_steps(&effects(Some(true)), &after),
            vec![reopen, MicrophoneStep::AlwaysOn]
        );
        assert_eq!(microphone_steps(&effects(None), &after), vec![reopen]);
        assert_eq!(
            microphone_steps(
                &ProfileValueEffects {
                    microphone_mode: Some(true),
                    ..Default::default()
                },
                &after
            ),
            vec![MicrophoneStep::AlwaysOn]
        );
    }

    #[test]
    fn a_new_model_in_use_is_loaded_an_empty_one_is_not() {
        let before = AppSettings::default();
        let mut after = before.clone();
        assert_eq!(model_to_load(&before, &after), None);
        after.selected_model = "canary".to_string();
        assert_eq!(model_to_load(&before, &after), Some("canary"));
        let mut emptied = after.clone();
        emptied.selected_model = String::new();
        assert_eq!(model_to_load(&after, &emptied), None);
    }
}
