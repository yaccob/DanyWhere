use super::*;
use danywhere_core::accessibility_choice::testing::{with_choice, with_system_trusted, STATES};
use danywhere_core::app_profiles::testing::FixedFrontmost;

/// The menu title in `Info.plist` (`NSMenuItem` → `default`); the code
/// reads it from the bundle, because the test builds (`DanyWhere Dev`,
/// `DanyWhere NoAX`) get their own name in front.
const SERVICE_MENU_TITLE: &str = "DanyWhere: Insert Last Dictation";
// DanyWhere: moved here from `send_context` with the key it checks.
#[test]
fn the_retired_services_entry_is_found_by_the_insert_services_title() {
    assert_eq!(
        retired_service_status_key(
            "com.pais.handy.dev",
            "DanyWhere Dev: Insert Last Dictation"
        )
        .as_deref(),
        Some(
            "com.pais.handy.dev - DanyWhere Dev: End Dictation with Context and Insert - endDictationWithContextAndInsert"
        )
    );
    assert_eq!(
        retired_service_status_key("com.yaccob.danywhere", "DanyWhere: Insert Last Dictation")
            .as_deref(),
        Some(
            "com.yaccob.danywhere - DanyWhere: End Dictation with Context and Insert - endDictationWithContextAndInsert"
        )
    );
    assert_eq!(
        retired_service_status_key("com.yaccob.danywhere", "Something Else"),
        None
    );
}

/// A file of the app's package (`src-tauri`, two folders above this
/// crate's).
fn read_manifest_file(relative: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_default()
}

/// The first `<string>` value after `<key>{key}</key>` in a plist.
fn string_after_key<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let rest = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = start + rest[start..].find("</string>")?;
    Some(&rest[start..end])
}

// -----------------------------------------------------------------
// The shortcut also ends a dictation (user, 2026-11-12): a call during
// a dictation stops the recording and inserts the text once it's ready.
// -----------------------------------------------------------------

use danywhere_core::tray_state::TrayIconState;

#[test]
fn a_call_while_recording_ends_the_recording_and_waits() {
    assert_eq!(
        plan_call(true, TrayIconState::Recording),
        CallPlan::StopAndWait
    );
}

#[test]
fn a_call_while_transcribing_waits_for_the_text() {
    assert_eq!(plan_call(true, TrayIconState::Transcribing), CallPlan::Wait);
}

#[test]
fn a_call_without_a_dictation_answers_right_away() {
    assert_eq!(plan_call(true, TrayIconState::Idle), CallPlan::AnswerNow);
}

#[test]
fn with_accessibility_a_call_never_ends_or_waits_for_a_dictation() {
    for phase in [
        TrayIconState::Idle,
        TrayIconState::Recording,
        TrayIconState::Transcribing,
    ] {
        assert_eq!(plan_call(false, phase), CallPlan::AnswerNow, "{phase:?}");
    }
}

#[test]
fn a_waiting_call_gets_the_delivered_text() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert_eq!(slot.take(), None, "nothing delivered yet");
    assert!(slot.deliver("Hallo Welt"));
    assert_eq!(slot.take(), Some("Hallo Welt".to_string()));
}

#[test]
fn a_call_waits_until_its_text_is_delivered() {
    let slot = WaitSlot::new();
    assert!(!slot.is_waiting());
    assert!(slot.begin());
    assert!(slot.is_waiting());
    assert!(slot.deliver("Hallo Welt"));
    assert!(!slot.is_waiting(), "the text is there");
    assert_eq!(slot.take(), Some("Hallo Welt".to_string()));
    assert!(!slot.is_waiting());
}

#[test]
fn without_a_waiting_call_nothing_is_delivered() {
    let slot = WaitSlot::new();
    assert!(!slot.deliver("Hallo Welt"));
    assert_eq!(slot.take(), None);
}

#[test]
fn only_one_call_waits_at_a_time() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(
        !slot.begin(),
        "a second call must not wait for the same text"
    );
}

#[test]
fn a_call_that_gave_up_frees_the_slot_and_refuses_later_text() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert_eq!(slot.give_up(), None);
    assert!(
        !slot.deliver("zu spät"),
        "nobody waits any more: the text must take the normal path"
    );
    assert!(slot.begin(), "the next call may wait again");
}

#[test]
fn a_text_delivered_at_the_last_moment_is_not_lost() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(slot.deliver("gerade noch"));
    assert_eq!(slot.give_up(), Some("gerade noch".to_string()));
}

#[test]
fn after_the_text_was_taken_the_slot_is_free() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(slot.deliver("eins"));
    assert_eq!(slot.take(), Some("eins".to_string()));
    assert!(!slot.deliver("zwei"));
    assert!(slot.begin());
}

#[test]
fn a_waiting_call_keeps_waiting_while_the_dictation_runs() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert_eq!(next_wait_step(&slot, true, false), WaitStep::KeepWaiting);
}

#[test]
fn a_waiting_call_inserts_the_text_once_it_arrives() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(slot.deliver("fertig"));
    assert_eq!(
        next_wait_step(&slot, true, false),
        WaitStep::Insert("fertig".into())
    );
}

#[test]
fn a_text_that_arrives_as_the_dictation_ends_is_inserted() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(slot.deliver("fertig"));
    assert_eq!(
        next_wait_step(&slot, false, false),
        WaitStep::Insert("fertig".into())
    );
}

#[test]
fn a_dictation_that_ends_without_text_ends_the_wait() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert_eq!(
        next_wait_step(&slot, false, false),
        WaitStep::EndedWithoutText
    );
    assert!(!slot.deliver("später"), "the slot must be free again");
}

#[test]
fn a_waiting_call_gives_up_at_the_deadline() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert_eq!(next_wait_step(&slot, true, true), WaitStep::GaveUp);
    assert!(
        !slot.deliver("zu spät"),
        "the text must take the normal path"
    );
}

#[test]
fn a_text_delivered_at_the_deadline_is_still_inserted() {
    let slot = WaitSlot::new();
    assert!(slot.begin());
    assert!(slot.deliver("knapp"));
    assert_eq!(
        next_wait_step(&slot, true, true),
        WaitStep::Insert("knapp".into())
    );
}

#[test]
fn the_calling_app_waits_longer_than_danywhere() {
    let plist = read_manifest_file("Info.plist");
    let timeout_ms: u128 = string_after_key(&plist, "NSTimeout")
        .and_then(|value| value.parse().ok())
        .expect("Info.plist sets NSTimeout in milliseconds");
    assert!(
        timeout_ms >= WAIT_FOR_DICTATION.as_millis() + 5_000,
        "NSTimeout {timeout_ms} ms must leave DanyWhere's {} ms wait room to answer",
        WAIT_FOR_DICTATION.as_millis()
    );
}

#[test]
fn inserts_nothing_while_a_dictation_is_in_progress() {
    assert_eq!(
        service_reply(true, Some("the previous dictation"), ""),
        ServiceReply::NotReady
    );
}

#[test]
fn inserts_the_last_dictation() {
    assert_eq!(
        service_reply(false, Some("Hallo Welt"), ""),
        ServiceReply::Insert("Hallo Welt".into())
    );
}

#[test]
fn adds_the_text_of_the_append_field() {
    assert_eq!(
        service_reply(false, Some("Hallo"), " "),
        ServiceReply::Insert("Hallo ".into())
    );
    assert_eq!(
        service_reply(false, Some("Hallo"), "\nMfG"),
        ServiceReply::Insert("Hallo\nMfG".into())
    );
}

#[test]
fn inserts_nothing_without_a_dictation() {
    assert_eq!(service_reply(false, None, ""), ServiceReply::Nothing);
    assert_eq!(
        service_reply(false, Some("  \n"), " "),
        ServiceReply::Nothing
    );
}

#[test]
fn builds_the_key_system_settings_use_for_the_shortcut() {
    assert_eq!(
        status_key("com.yaccob.danywhere", SERVICE_MENU_TITLE, SERVICE_MESSAGE),
        "com.yaccob.danywhere - DanyWhere: Insert Last Dictation - insertLastDictation"
    );
}

#[test]
fn shows_the_default_shortcut_with_mac_symbols() {
    assert_eq!(
        display_key_equivalent(DEFAULT_KEY_EQUIVALENT).as_deref(),
        Some("⌥⌃⌘V")
    );
}

#[test]
fn puts_option_first_then_orders_as_macos_menus_do() {
    assert_eq!(display_key_equivalent("$@^~k").as_deref(), Some("⌥⌃⇧⌘K"));
    assert_eq!(display_key_equivalent("@$v").as_deref(), Some("⇧⌘V"));
    assert_eq!(display_key_equivalent("^$v").as_deref(), Some("⌃⇧V"));
}

#[test]
fn no_shortcut_for_an_empty_key_equivalent() {
    assert_eq!(display_key_equivalent(""), None);
    assert_eq!(display_key_equivalent("@~"), None);
}

#[test]
fn sets_the_default_shortcut_once() {
    assert!(should_set_default_shortcut(false, false));
}

#[test]
fn never_sets_the_default_shortcut_again() {
    // The user may have removed it in System Settings since.
    assert!(!should_set_default_shortcut(true, false));
}

#[test]
fn leaves_a_shortcut_the_user_chose_alone() {
    assert!(!should_set_default_shortcut(false, true));
}

#[test]
fn turns_a_recorded_combination_into_the_services_notation() {
    assert_eq!(
        key_equivalent_from_binding("ctrl+option+command+v").as_deref(),
        Ok("@~^v")
    );
    assert_eq!(
        key_equivalent_from_binding("command+shift+k").as_deref(),
        Ok("@$k")
    );
}

#[test]
fn accepts_every_spelling_of_the_modifiers() {
    assert_eq!(
        key_equivalent_from_binding("control+alt+cmd+J").as_deref(),
        Ok("@~^j")
    );
    assert_eq!(
        key_equivalent_from_binding("meta+ctrl+b").as_deref(),
        Ok("@^b")
    );
}

#[test]
fn accepts_digits_and_punctuation() {
    assert_eq!(
        key_equivalent_from_binding("command+option+,").as_deref(),
        Ok("@~,")
    );
    assert_eq!(
        key_equivalent_from_binding("ctrl+command+1").as_deref(),
        Ok("@^1")
    );
}

#[test]
fn needs_command_or_control() {
    assert_eq!(
        key_equivalent_from_binding("option+v"),
        Err(ShortcutProblem::NeedsCommandOrControl)
    );
    assert_eq!(
        key_equivalent_from_binding("shift+v"),
        Err(ShortcutProblem::NeedsCommandOrControl)
    );
}

#[test]
fn needs_a_key_besides_the_modifiers() {
    assert_eq!(
        key_equivalent_from_binding("ctrl+command"),
        Err(ShortcutProblem::NoKey)
    );
}

#[test]
fn rejects_keys_that_are_not_one_character() {
    assert_eq!(
        key_equivalent_from_binding("ctrl+command+space"),
        Err(ShortcutProblem::UnsupportedKey("space".into()))
    );
    assert_eq!(
        key_equivalent_from_binding("command+f5"),
        Err(ShortcutProblem::UnsupportedKey("f5".into()))
    );
    assert_eq!(
        key_equivalent_from_binding("command+a+b"),
        Err(ShortcutProblem::UnsupportedKey("a+b".into()))
    );
}

#[test]
fn finds_a_danywhere_shortcut_that_already_uses_the_combination() {
    let mut bindings = danywhere_core::settings::get_default_settings().bindings;
    bindings
        .get_mut("paste_last_transcript")
        .unwrap()
        .current_binding = "ctrl+shift+v".into();
    assert_eq!(
        conflicting_binding("shift+ctrl+v", &bindings).as_deref(),
        Some("paste_last_transcript")
    );
    assert_eq!(
        conflicting_binding("control+shift+V", &bindings).as_deref(),
        Some("paste_last_transcript")
    );
    assert_eq!(
        conflicting_binding("ctrl+option+command+v", &bindings),
        None
    );
}

#[test]
fn stores_the_shortcut_as_system_settings_does() {
    assert_eq!(
        status_entry_value("@~^v"),
        "{ \"key_equivalent\" = \"@~^v\"; }"
    );
}

// -----------------------------------------------------------------
// The dictation shortcut also inserts (user, 2026-11-12): two more
// services carry the dictation shortcuts as their key equivalents.
// -----------------------------------------------------------------

fn binding(id: &str, keys: &str) -> (String, danywhere_core::settings::ShortcutBinding) {
    (
        id.to_string(),
        danywhere_core::settings::ShortcutBinding {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        },
    )
}

use danywhere_core::settings::DictationServiceWhenIdle;

#[test]
fn an_end_service_ends_a_recording_or_waits_for_its_text() {
    for when_idle in [
        DictationServiceWhenIdle::StartRecording,
        DictationServiceWhenIdle::DoNothing,
    ] {
        assert_eq!(
            plan_end_call(true, TrayIconState::Recording, when_idle),
            EndCallPlan::StopAndWait
        );
        assert_eq!(
            plan_end_call(true, TrayIconState::Transcribing, when_idle),
            EndCallPlan::Wait
        );
    }
}

#[test]
fn an_end_service_called_while_idle_starts_a_recording_by_default() {
    assert_eq!(
        plan_end_call(
            true,
            TrayIconState::Idle,
            DictationServiceWhenIdle::default()
        ),
        EndCallPlan::StartRecording
    );
}

#[test]
fn an_end_service_called_while_idle_can_do_nothing() {
    assert_eq!(
        plan_end_call(
            true,
            TrayIconState::Idle,
            DictationServiceWhenIdle::DoNothing
        ),
        EndCallPlan::Nothing
    );
}

#[test]
fn with_accessibility_an_end_service_does_nothing() {
    for phase in [
        TrayIconState::Idle,
        TrayIconState::Recording,
        TrayIconState::Transcribing,
    ] {
        assert_eq!(
            plan_end_call(false, phase, DictationServiceWhenIdle::StartRecording),
            EndCallPlan::Nothing
        );
    }
}

#[test]
fn settings_from_before_the_choice_start_a_recording() {
    let mut value = serde_json::to_value(danywhere_core::settings::get_default_settings()).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .remove("dictation_service_when_idle");
    let settings: danywhere_core::settings::AppSettings = serde_json::from_value(value).unwrap();
    assert_eq!(
        settings.dictation_service_when_idle,
        DictationServiceWhenIdle::StartRecording
    );
    assert_eq!(
        serde_json::to_value(DictationServiceWhenIdle::DoNothing).unwrap(),
        "do_nothing"
    );
}

#[test]
fn each_service_has_its_own_message() {
    assert_eq!(ServiceKind::InsertLastDictation.message(), SERVICE_MESSAGE);
    assert_eq!(ServiceKind::EndDictation.message(), "endDictationAndInsert");
    assert_eq!(
        ServiceKind::EndDictationWithPostProcess.message(),
        "endDictationWithPostProcessAndInsert"
    );
    // The context service is gone (2026-11-15).
    assert!(ServiceKind::ALL
        .iter()
        .all(|kind| kind.message() != RETIRED_SERVICE_MESSAGE));
    for kind in ServiceKind::ALL {
        assert_eq!(ServiceKind::from_message(kind.message()), Some(kind));
    }
    assert_eq!(ServiceKind::from_message("somethingElse"), None);
}

#[test]
fn each_end_service_belongs_to_its_dictation_shortcut() {
    assert_eq!(ServiceKind::EndDictation.post_processes(), Some(false));
    assert_eq!(
        ServiceKind::EndDictationWithPostProcess.post_processes(),
        Some(true)
    );
    assert_eq!(ServiceKind::InsertLastDictation.post_processes(), None);
}

/// An installation from before 2026-12-16 with its factory shortcuts
/// (variant b): a second hold shortcut on a combination of its own.
fn variant_b_settings() -> danywhere_core::settings::AppSettings {
    danywhere_core::end_keys::with_variant_b_keys(danywhere_core::settings::get_default_settings())
}

#[test]
fn the_end_services_stand_for_the_first_start_and_post_processing_hold_shortcut() {
    let settings = variant_b_settings();
    let services = service_bindings(&settings, &FixedFrontmost::default());
    let ids: Vec<(ServiceKind, Option<String>)> = services
        .into_iter()
        .map(|(kind, binding)| (kind, binding.map(|b| b.id)))
        .collect();
    assert_eq!(
        ids,
        vec![
            (
                ServiceKind::EndDictation,
                Some("start_key:start".to_string())
            ),
            (
                ServiceKind::EndDictationWithPostProcess,
                Some("hold_key:hold_no_space".to_string())
            ),
        ]
    );
}

/// Variant b (user, 2026-11-26): the post-processing service keeps the
/// second factory combination, the first hold shortcut with one of its
/// own, whatever the profile's mode (later for NoAX).
#[test]
fn the_post_processing_service_stands_for_the_first_hold_shortcut_of_its_own() {
    let mut settings = variant_b_settings();
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    let services = service_bindings(&settings, &FixedFrontmost::default());
    let ids: Vec<(ServiceKind, Option<String>)> = services
        .into_iter()
        .map(|(kind, binding)| (kind, binding.map(|b| b.id)))
        .collect();
    assert_eq!(
        ids,
        vec![
            (
                ServiceKind::EndDictation,
                Some("start_key:start".to_string())
            ),
            (
                ServiceKind::EndDictationWithPostProcess,
                Some(format!(
                    "hold_key:{}",
                    danywhere_core::start_keys::HOLD_NO_SPACE_ID
                ))
            ),
        ]
    );
}

/// A new installation (2026-12-16) holds on the start combination
/// alone, so the post-processing service stands for no shortcut; on
/// Linux the instruction's combination stays a hold shortcut of its
/// own, and the service stands for it, as it did before.
#[test]
fn in_a_new_installation_the_post_processing_service_stands_for_no_shortcut_but_on_linux() {
    let settings = danywhere_core::settings::get_default_settings();
    let services = service_bindings(&settings, &FixedFrontmost::default());
    let ids: Vec<(ServiceKind, Option<String>)> = services
        .into_iter()
        .map(|(kind, binding)| (kind, binding.map(|b| b.id)))
        .collect();
    let post = match danywhere_core::settings::system_platform() {
        danywhere_core::append_text::KeyPlatform::Linux => Some(format!(
            "hold_key:{}",
            danywhere_core::start_keys::HOLD_NO_SPACE_ID
        )),
        _ => None,
    };
    assert_eq!(
        ids,
        vec![
            (
                ServiceKind::EndDictation,
                Some("start_key:start".to_string())
            ),
            (ServiceKind::EndDictationWithPostProcess, post),
        ]
    );
}

/// The two end services standing for `plain` and `post`.
fn services(
    plain: &str,
    post: &str,
) -> Vec<(
    ServiceKind,
    Option<danywhere_core::settings::ShortcutBinding>,
)> {
    vec![
        (
            ServiceKind::EndDictation,
            Some(binding("start_key:start", plain).1),
        ),
        (
            ServiceKind::EndDictationWithPostProcess,
            Some(binding("hold_key:hold_post", post).1),
        ),
    ]
}

#[test]
fn a_dictation_shortcut_with_space_becomes_a_key_equivalent() {
    assert_eq!(dictation_key_equivalent("ctrl+space"), Ok("^ ".to_string()));
    assert_eq!(
        dictation_key_equivalent("ctrl+shift+space"),
        Ok("^$ ".to_string())
    );
    assert_eq!(
        dictation_key_equivalent("ctrl+option+shift+space"),
        Ok("~^$ ".to_string())
    );
    assert_eq!(
        dictation_key_equivalent("ctrl+shift+command+space"),
        Ok("@^$ ".to_string())
    );
}

#[test]
fn a_dictation_shortcut_with_command_or_control_becomes_a_key_equivalent() {
    assert_eq!(
        dictation_key_equivalent("command+shift+d"),
        Ok("@$d".to_string())
    );
    assert_eq!(
        dictation_key_equivalent("option+shift+command+space"),
        Ok("@~$ ".to_string())
    );
}

#[test]
fn a_dictation_shortcut_with_only_option_is_refused() {
    // ⌥ with a character key types a character (⌥Space a no-break
    // space), so the press never reaches the service: ⌥Space and ⌥⇧Space
    // did nothing on the company Mac, ⌃ worked (user, 2026-11-13).
    for binding in ["option+space", "option+shift+space", "option+d"] {
        assert_eq!(
            dictation_key_equivalent(binding),
            Err(ShortcutProblem::NeedsCommandOrControl),
            "{binding}"
        );
    }
    // A function key types nothing, with ⌥ or without.
    assert_eq!(
        dictation_key_equivalent("option+f5"),
        Ok("~\u{F708}".to_string())
    );
}

#[test]
fn writing_a_shortcut_records_the_time() {
    assert_eq!(
        shortcuts_written_at(Some(100), true, true, 500, Some(450)),
        Some(500)
    );
    assert_eq!(shortcuts_written_at(None, true, true, 500, None), Some(500));
}

#[test]
fn the_recorded_time_stays_until_the_next_write() {
    assert_eq!(
        shortcuts_written_at(Some(100), false, true, 500, Some(450)),
        Some(100)
    );
    // Taking the shortcuts away (e.g. Accessibility granted) leaves it.
    assert_eq!(
        shortcuts_written_at(Some(100), false, false, 500, Some(450)),
        Some(100)
    );
}

#[test]
fn shortcuts_from_before_the_time_was_kept_get_the_services_files_time() {
    // DanyWhere 0.1.5 wrote them without keeping the time.
    assert_eq!(
        shortcuts_written_at(None, false, true, 500, Some(450)),
        Some(450)
    );
    assert_eq!(
        shortcuts_written_at(None, false, true, 500, None),
        Some(500)
    );
}

#[test]
fn no_shortcuts_no_time() {
    assert_eq!(
        shortcuts_written_at(None, false, false, 500, Some(450)),
        None
    );
}

#[test]
fn function_keys_become_appkits_function_key_characters() {
    assert_eq!(dictation_key_equivalent("f5"), Ok("\u{F708}".to_string()));
    assert_eq!(
        dictation_key_equivalent("shift+f13"),
        Ok("$\u{F710}".to_string())
    );
}

#[test]
fn a_dictation_shortcut_that_would_type_is_refused() {
    for binding in ["space", "shift+a", "a", "shift+space"] {
        assert_eq!(
            dictation_key_equivalent(binding),
            Err(ShortcutProblem::TypesCharacter),
            "{binding}"
        );
    }
}

#[test]
fn a_dictation_shortcut_needs_a_key_and_a_supported_one() {
    assert_eq!(
        dictation_key_equivalent("ctrl+option"),
        Err(ShortcutProblem::NoKey)
    );
    assert_eq!(
        dictation_key_equivalent("ctrl+backspace"),
        Err(ShortcutProblem::UnsupportedKey("backspace".to_string()))
    );
}

#[test]
fn the_dictation_services_take_the_dictation_shortcuts() {
    let bindings = services("ctrl+space", "ctrl+shift+space");
    assert_eq!(
        dictation_service_shortcuts(&bindings, true),
        vec![
            (ServiceKind::EndDictation, Some("^ ".to_string())),
            (
                ServiceKind::EndDictationWithPostProcess,
                Some("^$ ".to_string())
            ),
        ]
    );
}

#[test]
fn option_only_dictation_shortcuts_give_their_services_none() {
    // The defaults up to 0.1.5: the press never reached the service.
    let bindings = services("option+space", "option+shift+space");
    assert_eq!(
        dictation_service_shortcuts(&bindings, true),
        vec![
            (ServiceKind::EndDictation, None),
            (ServiceKind::EndDictationWithPostProcess, None),
        ]
    );
}

#[test]
fn the_dictation_services_have_no_shortcut_when_the_option_is_off() {
    let bindings = services("ctrl+space", "ctrl+shift+space");
    assert_eq!(
        dictation_service_shortcuts(&bindings, false),
        vec![
            (ServiceKind::EndDictation, None),
            (ServiceKind::EndDictationWithPostProcess, None),
        ]
    );
}

#[test]
fn a_shortcut_that_cant_be_a_key_equivalent_leaves_its_service_without_one() {
    let bindings = services("ctrl+backspace", "ctrl+shift+space");
    assert_eq!(
        dictation_service_shortcuts(&bindings, true),
        vec![
            (ServiceKind::EndDictation, None),
            (
                ServiceKind::EndDictationWithPostProcess,
                Some("^$ ".to_string())
            ),
        ]
    );
}

#[test]
fn function_key_characters_are_written_as_plist_escapes() {
    assert_eq!(
        status_entry_value("$\u{F710}"),
        "{ \"key_equivalent\" = \"$\\UF710\"; }"
    );
    assert_eq!(status_entry_value("~ "), "{ \"key_equivalent\" = \"~ \"; }");
}

#[test]
fn info_plist_declares_the_dictation_services() {
    let plist = read_manifest_file("Info.plist");
    for kind in ServiceKind::ALL {
        assert!(
            plist.contains(&format!("<string>{}</string>", kind.message())),
            "{kind:?}"
        );
    }
    assert!(plist.contains("<string>DanyWhere: End Dictation and Insert</string>"));
    assert!(
        plist.contains("<string>DanyWhere: End Dictation with Post-processing and Insert</string>")
    );
    // The context service is gone (2026-11-15).
    assert!(!plist.contains(RETIRED_SERVICE_MESSAGE));
    assert!(!plist.contains("End Dictation with Context"));
    // Every service waits as long as the first one.
    assert_eq!(plist.matches("<key>NSTimeout</key>").count(), 3);
    assert_eq!(plist.matches("<key>NSPortName</key>").count(), 3);
}

#[test]
fn the_german_services_menu_translates_the_dictation_services() {
    let strings = read_manifest_file("macos/de.lproj/ServicesMenu.strings");
    assert!(strings.contains(
        "\"DanyWhere: End Dictation and Insert\" = \"DanyWhere: Diktat beenden und einfügen\";"
    ));
    assert!(strings.contains(
        "\"DanyWhere: End Dictation with Post-processing and Insert\" = \"DanyWhere: Diktat mit Nachbearbeitung beenden und einfügen\";"
    ));
    assert!(!strings.contains("End Dictation with Context"));
}

#[test]
fn says_not_ready_only_when_the_overlay_shows_no_session() {
    assert!(shows_not_ready_notice(false));
    assert!(!shows_not_ready_notice(true));
}

#[test]
fn info_plist_declares_the_service() {
    let plist = read_manifest_file("Info.plist");
    assert!(plist.contains("<key>NSServices</key>"), "no NSServices");
    assert!(plist.contains(&format!("<string>{SERVICE_MESSAGE}</string>")));
    assert!(plist.contains(&format!("<string>{SERVICE_MENU_TITLE}</string>")));
    // Same as productName, as in the tested service app.
    assert_eq!(string_after_key(&plist, "NSPortName"), Some("DanyWhere"));
    assert!(plist.contains("<string>NSStringPboardType</string>"));
    // The service takes nothing from the app it is called in.
    assert!(!plist.contains("NSSendTypes"));
}

#[test]
fn the_german_services_menu_translates_the_title() {
    let strings = read_manifest_file("macos/de.lproj/ServicesMenu.strings");
    assert!(strings.contains(&format!(
        "\"{SERVICE_MENU_TITLE}\" = \"DanyWhere: Letztes Diktat einfügen\";"
    )));
}

#[test]
fn without_accessibility_paste_last_is_the_services_shortcut() {
    assert!(paste_last_is_service_shortcut(true, "ctrl+shift+v", true));
    assert!(paste_last_is_service_shortcut(
        true,
        "ctrl+option+command+v",
        true
    ));
}

#[test]
fn paste_last_stays_danywheres_own_otherwise() {
    // With Accessibility DanyWhere pastes itself.
    assert!(!paste_last_is_service_shortcut(false, "ctrl+shift+v", true));
    // No services (Windows, Linux).
    assert!(!paste_last_is_service_shortcut(true, "ctrl+shift+v", false));
    // ⌥⇧V, the macOS default up to 0.1.5, types a character instead.
    assert!(!paste_last_is_service_shortcut(
        true,
        "option+shift+v",
        true
    ));
    assert!(!paste_last_is_service_shortcut(true, "f5", true));
}

#[test]
fn the_service_takes_paste_lasts_shortcut_without_accessibility() {
    assert_eq!(
        insert_service_shortcut_plan(true, Some("ctrl+shift+v")),
        InsertServiceShortcutPlan::Follow("^$v".to_string())
    );
}

#[test]
fn the_service_keeps_its_old_default_when_paste_last_cant_be_its_shortcut() {
    assert_eq!(
        insert_service_shortcut_plan(true, Some("option+shift+v")),
        InsertServiceShortcutPlan::DefaultOnce
    );
    assert_eq!(
        insert_service_shortcut_plan(true, None),
        InsertServiceShortcutPlan::DefaultOnce
    );
}

#[test]
fn with_accessibility_the_services_shortcut_is_left_alone() {
    assert_eq!(
        insert_service_shortcut_plan(false, Some("ctrl+shift+v")),
        InsertServiceShortcutPlan::Leave
    );
}

#[test]
fn without_accessibility_paste_last_refuses_what_a_service_cant_take() {
    let bindings = std::collections::HashMap::from([
        binding("paste_last_transcript", "ctrl+shift+v"),
        binding("cycle_profile", "ctrl+shift+l"),
    ]);
    assert_eq!(
        check_paste_last_binding(true, "option+shift+v", &bindings, true),
        Err(SERVICE_SHORTCUT_INVALID.to_string())
    );
    assert_eq!(
        check_paste_last_binding(true, "ctrl+shift+l", &bindings, true),
        Err("conflict:cycle_profile".to_string())
    );
    // Its own combination is no conflict.
    assert_eq!(
        check_paste_last_binding(true, "ctrl+shift+v", &bindings, true),
        Ok(())
    );
    assert_eq!(
        check_paste_last_binding(true, "ctrl+option+v", &bindings, true),
        Ok(())
    );
}

#[test]
fn with_accessibility_paste_last_takes_any_combination() {
    let bindings =
        std::collections::HashMap::from([binding("paste_last_transcript", "ctrl+shift+v")]);
    assert_eq!(
        check_paste_last_binding(false, "option+shift+v", &bindings, true),
        Ok(())
    );
    assert_eq!(
        check_paste_last_binding(true, "option+shift+v", &bindings, false),
        Ok(())
    );
}

/// Default settings with "Paste Last Transcript" on `keys` and the
/// user's choice set to `skipped`, nothing else changed.
fn paste_last_on(keys: &str, skipped: bool) -> danywhere_core::settings::AppSettings {
    let mut settings = with_choice(danywhere_core::settings::get_default_settings(), skipped);
    settings
        .bindings
        .get_mut(PASTE_LAST_BINDING)
        .unwrap()
        .current_binding = keys.to_string();
    settings
}

#[test]
fn a_new_paste_last_combination_is_checked_when_the_user_chose_to_go_without() {
    for (skipped, trusted) in STATES {
        let settings = paste_last_on("ctrl+shift+v", skipped);
        let expected = if skipped {
            Err(SERVICE_SHORTCUT_INVALID.to_string())
        } else {
            Ok(())
        };
        assert_eq!(
            with_system_trusted(trusted, || check_paste_last_change(
                &settings,
                "option+shift+v",
                true
            )),
            expected,
            "skipped {skipped}, trusted {trusted}"
        );
    }
}

#[test]
fn the_service_follows_paste_last_when_the_user_chose_to_go_without() {
    for (skipped, trusted) in STATES {
        let settings = paste_last_on("ctrl+shift+v", skipped);
        let expected = if skipped {
            InsertServiceShortcutPlan::Follow("^$v".to_string())
        } else {
            InsertServiceShortcutPlan::Leave
        };
        assert_eq!(
            with_system_trusted(trusted, || insert_service_shortcut_plan_for(&settings)),
            expected,
            "skipped {skipped}, trusted {trusted}"
        );
    }
}

#[test]
fn the_end_services_take_the_dictation_shortcuts_when_the_user_chose_to_go_without() {
    for (skipped, trusted) in STATES {
        for inserts in [true, false] {
            let mut settings =
                with_choice(danywhere_core::settings::get_default_settings(), skipped);
            settings.dictation_key_inserts = inserts;
            assert_eq!(
                with_system_trusted(trusted, || dictation_services_take_shortcuts(&settings)),
                skipped && inserts,
                "skipped {skipped}, trusted {trusted}, inserts {inserts}"
            );
        }
    }
}

#[test]
fn the_default_shortcut_is_due_once_when_the_user_chose_to_go_without() {
    for (skipped, trusted) in STATES {
        for set_once in [false, true] {
            let mut settings =
                with_choice(danywhere_core::settings::get_default_settings(), skipped);
            settings.insert_service_shortcut_set = set_once;
            assert_eq!(
                with_system_trusted(trusted, || default_shortcut_due(&settings)),
                skipped && !set_once,
                "skipped {skipped}, trusted {trusted}, set once {set_once}"
            );
        }
    }
}

#[test]
fn the_bundle_carries_the_german_services_menu() {
    let conf: serde_json::Value =
        serde_json::from_str(&read_manifest_file("tauri.conf.json")).unwrap();
    assert_eq!(
        conf["bundle"]["macOS"]["files"]["Resources/de.lproj/ServicesMenu.strings"],
        "macos/de.lproj/ServicesMenu.strings"
    );
}
