//! DanyWhere: the recording overlay's own events (`src-tauri/src/overlay.rs`
//! sends them, `src/overlay/RecordingOverlay.tsx` listens). Each type's name
//! in kebab case is the name it had on the bus.

use danywhere_core::app_profiles::OverlayProfile;
use danywhere_core::notices::Notice;
use danywhere_core::overlay_look::DictationSelection;
use serde::Serialize;
use specta::Type;

use crate::overlay::DictationInstruction;

/// The overlay is to show `0`, one of its states (`recording`, `streaming`,
/// `transcribing`, `notice`, …), and fade in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct ShowOverlay(pub String);

/// The overlay is to fade out; the window hides a moment later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct HideOverlay;

/// The microphone delivers: the recording's clock starts and the overlay
/// stops arming.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct RecordingReady;

/// The microphone's level in 16 buckets, about 30 times a second.
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
pub struct MicLevel(pub Vec<f32>);

/// The notice the overlay shows next (sent before its state).
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayNotice(pub Notice);

/// The text waits for the "Insert Last Dictation" service; `keys` is the
/// service's shortcut, if it has one (sent before the state `ready`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayReady {
    pub keys: Option<String>,
}

/// The word list switched on, or `None` for none (sent before the state
/// `word_list`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayWordList {
    pub name: Option<String>,
}

/// The profile a switch went to (sent before the state `profile`). Its type
/// can't be called `OverlayProfile`, the payload's own name, so its name on
/// the bus is said by hand ([`tauri_specta::Event`] below).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProfileSwitchShown(pub OverlayProfile);

impl tauri_specta::Event for ProfileSwitchShown {
    const NAME: &'static str = "overlay-profile";
}

/// The profile of the dictation that starts, as its pill shows it; `None`
/// while the defaults apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayDictationProfile(pub Option<OverlayProfile>);

/// Whether the dictation in progress sends context (the speech bubble).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayDictationContext(pub bool);

/// The dictation in progress went on to a spoken instruction; `None`: it
/// didn't, or no more.
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayDictationInstruction(pub Option<DictationInstruction>);

/// The text selected when the dictation in progress started; `None`: none.
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
pub struct OverlayDictationSelection(pub Option<DictationSelection>);

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::app_profiles::ProfileMode;
    use serde_json::json;
    use tauri_specta::Event;

    // The names the overlay listens for, as they were before they were
    // typed.
    #[test]
    fn each_keeps_its_bus_name() {
        assert_eq!(ShowOverlay::NAME, "show-overlay");
        assert_eq!(HideOverlay::NAME, "hide-overlay");
        assert_eq!(RecordingReady::NAME, "recording-ready");
        assert_eq!(MicLevel::NAME, "mic-level");
        assert_eq!(OverlayNotice::NAME, "overlay-notice");
        assert_eq!(OverlayReady::NAME, "overlay-ready");
        assert_eq!(OverlayWordList::NAME, "overlay-word-list");
        assert_eq!(ProfileSwitchShown::NAME, "overlay-profile");
        assert_eq!(OverlayDictationProfile::NAME, "overlay-dictation-profile");
        assert_eq!(OverlayDictationContext::NAME, "overlay-dictation-context");
        assert_eq!(
            OverlayDictationInstruction::NAME,
            "overlay-dictation-instruction"
        );
        assert_eq!(
            OverlayDictationSelection::NAME,
            "overlay-dictation-selection"
        );
    }

    // A wrapper of one value sends that value alone, as the bus carried it
    // before; one without a value sends null, as `()` did.
    #[test]
    fn each_payload_is_what_it_was() {
        assert_eq!(
            serde_json::to_value(ShowOverlay("recording".into())).unwrap(),
            json!("recording")
        );
        assert_eq!(serde_json::to_value(HideOverlay).unwrap(), json!(null));
        assert_eq!(serde_json::to_value(RecordingReady).unwrap(), json!(null));
        assert_eq!(
            serde_json::to_value(MicLevel(vec![0.5, 0.0])).unwrap(),
            json!([0.5, 0.0])
        );
        assert_eq!(
            serde_json::to_value(OverlayReady { keys: None }).unwrap(),
            json!({ "keys": null })
        );
        assert_eq!(
            serde_json::to_value(OverlayWordList {
                name: Some("Medicine".into())
            })
            .unwrap(),
            json!({ "name": "Medicine" })
        );
        let profile = OverlayProfile {
            name: "Mail".into(),
            mode: ProfileMode::Auto,
        };
        assert_eq!(
            serde_json::to_value(ProfileSwitchShown(profile.clone())).unwrap(),
            json!({ "name": "Mail", "mode": "auto" })
        );
        assert_eq!(
            serde_json::to_value(OverlayDictationProfile(None)).unwrap(),
            json!(null)
        );
        assert_eq!(
            serde_json::to_value(OverlayDictationProfile(Some(profile))).unwrap(),
            json!({ "name": "Mail", "mode": "auto" })
        );
        assert_eq!(
            serde_json::to_value(OverlayDictationContext(true)).unwrap(),
            json!(true)
        );
        assert_eq!(
            serde_json::to_value(OverlayDictationInstruction(Some(DictationInstruction {
                text_ready: true,
                heard: None,
            })))
            .unwrap(),
            json!({ "textReady": true, "heard": null })
        );
        assert_eq!(
            serde_json::to_value(OverlayDictationSelection(Some(DictationSelection {
                chars: 12,
                truncated: false,
            })))
            .unwrap(),
            json!({ "chars": 12, "truncated": false })
        );
    }
}
