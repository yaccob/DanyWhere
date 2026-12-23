//! DanyWhere: the end shortcuts DanyWhere's input method catches during a
//! recording without Accessibility, so that their own key goes through after
//! the text (`danywhere_core::input_method_catch`; stage 2 of
//! `src-tauri/macos/input-method/PROTOCOL.md`).
//!
//! Each pass of the shortcuts (`profile_sync`) arms the input method for the
//! ends the workflow the recording follows has caught ([`wanted`]), and leaves
//! their combinations unregistered while a text field has the input method
//! ([`leave_out`]): a system shortcut on the key takes the press before the
//! input method sees it. Without a text field (the focus elsewhere, another
//! input source chosen) the system shortcut is registered as before, so the
//! key still ends the recording. A caught key is the end shortcut's press
//! and release, handed to the shortcut handler as a system shortcut's are
//! ([`listen`]); each text field that comes or goes has the shortcuts pass
//! again while a recording runs, and a field lost then is brought back
//! once per armed catch (`InputMethod::keep_field`): on the test stand
//! (2026-12-19) TextEdit's field lost the input method 46 ms after the
//! recording's start, so the input method never saw the end key. A catch
//! armed while no field has it brings one back too (`catch_keys` says so):
//! there a field went 2 ms before the catch, when nothing was armed.
//!
//! Without Accessibility the factory ends that press a key follow the input
//! source ([`follow_input_method`], `end_keys::following_input_method`): they
//! stay while it is added, since their own key goes through, and go while
//! it isn't.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use tauri::{AppHandle, Manager};

use super::profile_sync::Registered;
use danywhere_core::input_method_catch::{self, CatchKey, CaughtEnd};
use danywhere_core::settings::AppSettings;

/// The ends the input method is armed for now, which a caught key is looked
/// up in; kept in the app's state by [`listen`].
#[derive(Default)]
struct ArmedFor(Mutex<Vec<CaughtEnd>>);

/// The shortcuts to have registered now: `desired`'s for whether a
/// recording runs, without the ends of `now` the input method catches while
/// a text field has it ([`leave_out`]). Arms the input method for those ends
/// during a recording, and disarms it otherwise. Which ends those are say
/// the shortcuts wanted and the workflow the recording follows, of the keys
/// of `layer` (`profile_sync::keys_meant`), so the input method is armed
/// for the very key the shortcut would have.
pub(super) fn wanted(
    app: &AppHandle,
    now: &AppSettings,
    layer: &str,
    desired: impl FnOnce(bool) -> Registered,
) -> Registered {
    let recording = super::profile_sync::RECORDING.load(Ordering::SeqCst);
    let mut wanted = desired(recording);
    let Some(armed_for) = app.try_state::<ArmedFor>() else {
        return wanted;
    };
    let input_method = danywhere_platform::input_method::current();
    // Armed only for the recording's own hold: a recording whose start took
    // none (its start profile's text goes another way, or the source read
    // as not added then) keeps its end keys as the system's, so its key
    // never goes out with another dictation's text.
    let hold = if recording {
        crate::app_ports::dictation_state(app).recording_hold().id()
    } else {
        None
    };
    let caught = match hold {
        Some(_) => {
            let workflows = super::profile_sync::kept_workflows(app);
            let (_, kept) = super::profile_sync::keys_meant(
                now,
                layer,
                danywhere_core::append_text::KeyPlatform::current(),
                &workflows,
            );
            input_method_catch::caught_ends(now, &kept, wanted.values(), || input_method.added())
        }
        None => {
            if recording {
                log::debug!(
                    "The recording holds no input source: its end keys stay system shortcuts"
                );
            }
            Vec::new()
        }
    };
    let keys: Vec<CatchKey> = caught.iter().map(|end| end.key).collect();
    if input_method.catch_keys(&keys, input_method_catch::HOLD_MS, hold) {
        // Armed while no field has it: a field that went before this catch
        // told the listener below nothing it could keep.
        std::thread::spawn(|| danywhere_platform::input_method::current().keep_field());
    }
    *armed_for.0.lock().unwrap_or_else(PoisonError::into_inner) = caught.clone();
    if !caught.is_empty() {
        if input_method.has_field() {
            leave_out(&mut wanted, &caught);
        } else {
            log::debug!(
                "No text field has DanyWhere's input method: {} end key(s) stay system shortcuts",
                caught.len()
            );
        }
    }
    wanted
}

/// Takes the ends `caught` out of the shortcuts `wanted`.
pub(super) fn leave_out(wanted: &mut Registered, caught: &[CaughtEnd]) {
    for end in caught {
        if wanted.remove(&end.binding_id).is_some() {
            log::debug!(
                "{}: {} is left to DanyWhere's input method",
                end.binding_id,
                end.combination
            );
        }
    }
}

/// Without Accessibility, lets the factory ends that press a key follow
/// whether DanyWhere's input source is `added` (`None`: asked here, which
/// may wait for the main thread, so never on it). Writes only where the
/// list changed, which the windows hear of as of every stored change.
/// Called at the start, at each look of the settings at the input method's
/// state and after "Continue without Accessibility".
pub fn follow_input_method(app: &AppHandle, added: Option<bool>) {
    let settings = crate::settings_store::get_settings(app);
    if !danywhere_core::accessibility_choice::AccessibilityChoice::of(&settings)
        .runs_without_accessibility()
    {
        return;
    }
    let added = added.unwrap_or_else(|| danywhere_platform::input_method::current().added());
    // Looked at on a copy first: the settings ask every second.
    let platform = danywhere_core::append_text::KeyPlatform::current();
    let following = |settings: &AppSettings| {
        danywhere_core::end_keys::following_input_method(settings, added, platform)
    };
    if following(&settings).is_none() {
        return;
    }
    // A source that can't be read in time reads as not added: they go only
    // where it still reads so a moment later.
    if !added {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if danywhere_platform::input_method::current().added() {
            return;
        }
    }
    let mut changed = false;
    let stored = crate::settings_store::update_settings(app, |settings| {
        if let Some(ends) = following(settings) {
            settings.end_keys = ends;
            changed = true;
        }
        Ok(())
    });
    if let Err(e) = stored {
        log::warn!("The factory end shortcuts couldn't follow the input source: {e}");
        return;
    }
    if !changed {
        return;
    }
    log::info!(
        "The factory end shortcuts that press a key {} (DanyWhere's input source {})",
        if added { "are back" } else { "went" },
        if added { "is added" } else { "isn't added" }
    );
    super::profile_sync::sync_now(app);
}

/// The end `key` was caught for, among those armed for.
fn end_of(armed_for: &[CaughtEnd], key: CatchKey) -> Option<CaughtEnd> {
    armed_for.iter().find(|end| end.key == key).cloned()
}

/// At startup, once the input method is installed: a caught key is its
/// end's press and release; a text field that comes or goes has the
/// shortcuts pass again during a recording. Only macOS has the input method.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn listen(app: &AppHandle) {
    app.manage(ArmedFor::default());
    let (on_caught, on_field) = (app.clone(), app.clone());
    danywhere_platform::input_method::current().when_keys_come(
        Box::new(move |key| {
            let end = on_caught.try_state::<ArmedFor>().and_then(|armed_for| {
                end_of(
                    &armed_for.0.lock().unwrap_or_else(PoisonError::into_inner),
                    key,
                )
            });
            let Some(end) = end else {
                log::debug!("Input method: caught a key no end is armed for");
                return;
            };
            log::info!(
                "Input method: caught {}'s key, which goes through after the text",
                end.binding_id
            );
            let app = on_caught.clone();
            // Off the link's thread, which brings the text's answer.
            super::off_handler_thread(move || {
                let combination = Some(end.combination.as_str());
                super::handler::handle_shortcut_event(
                    &app,
                    &end.binding_id,
                    &end.combination,
                    true,
                    Instant::now(),
                    combination,
                );
                super::handler::handle_shortcut_event(
                    &app,
                    &end.binding_id,
                    &end.combination,
                    false,
                    Instant::now(),
                    combination,
                );
                // Armed again where the recording goes on.
                super::profile_sync::sync_now(&app);
            });
        }),
        Box::new(move || {
            if !super::profile_sync::RECORDING.load(Ordering::SeqCst) {
                return;
            }
            super::profile_sync::sync_now(&on_field);
            // A field lost while the recording runs would see no end key:
            // brought back, once per armed catch, off the link's thread.
            if !danywhere_platform::input_method::current().has_field() {
                std::thread::spawn(|| danywhere_platform::input_method::current().keep_field());
            }
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::settings::ShortcutBinding;

    fn end(id: &str, combination: &str, code: u16, mods: u64) -> CaughtEnd {
        CaughtEnd {
            binding_id: danywhere_core::end_keys::binding_id(id),
            combination: combination.to_string(),
            key: CatchKey { code, mods },
        }
    }

    fn binding(id: &str, combination: &str) -> ShortcutBinding {
        ShortcutBinding {
            id: id.to_string(),
            name: String::new(),
            description: String::new(),
            default_binding: combination.to_string(),
            current_binding: combination.to_string(),
        }
    }

    #[test]
    fn the_caught_ends_stay_unregistered_and_every_other_shortcut_stays() {
        let send = end("send", "return", 36, 0);
        let mut wanted = Registered::new();
        for (id, combination) in [
            (send.binding_id.as_str(), "return"),
            ("end_key:paragraph", "option+return"),
            ("transcribe", "control+space"),
        ] {
            wanted.insert(id.to_string(), binding(id, combination));
        }
        leave_out(&mut wanted, std::slice::from_ref(&send));
        assert_eq!(
            wanted.keys().map(String::as_str).collect::<Vec<_>>(),
            ["end_key:paragraph", "transcribe"]
        );
        // Nothing caught: nothing left out.
        let before = wanted.clone();
        leave_out(&mut wanted, &[]);
        assert_eq!(wanted, before);
    }

    #[test]
    fn a_caught_key_is_the_end_armed_for_it() {
        let armed = [
            end("send", "return", 36, 0),
            end("send_line", "shift+return", 36, 1 << 17),
        ];
        assert_eq!(
            end_of(
                &armed,
                CatchKey {
                    code: 36,
                    mods: 1 << 17
                }
            ),
            Some(armed[1].clone())
        );
        assert_eq!(end_of(&armed, CatchKey { code: 48, mods: 0 }), None);
        assert_eq!(end_of(&[], CatchKey { code: 36, mods: 0 }), None);
    }
}
