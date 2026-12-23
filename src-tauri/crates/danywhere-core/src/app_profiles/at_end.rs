//! DanyWhere: what follows when a dictation's profile is chosen again as
//! its recording ends ([`super::choose_at_end`]): the dictation runs with
//! the end's profile from now on, its pills name it, the overlay's sign of
//! a server asks about the run with that profile's settings
//! (`server_sign::told`), and where the transcription differs the
//! recording is transcribed in one go with that profile's model. The key
//! the recording ends by is followed into that profile
//! (`end_keys::followed`): where it means nothing there, the dictation
//! stays in the profile it began in.

use super::{choose_at_end, CurrentDictation, DictationProfile};
use crate::end_keys::{followed, EndChoice, Followed};
use crate::profiles::ProfileValues;
use crate::server_sign::SignRun;
use crate::settings::AppSettings;
use crate::surface::Surface;
use crate::workflow::stored::check_names::End;

/// Chooses the dictation's profile again from the stored settings and the
/// application in front at its end (`frontmost`), and carries out a
/// change: `current` takes the end's profile, `surface` hears its pills and
/// the run its sign asks about, and `transcribe_whole_with` gets the model
/// the recording is transcribed with where the transcription differs (a
/// live decode made with the start's values no longer fits); `end`, how
/// the recording ended, is followed into the end's profile by its key
/// (`end_keys::followed`), and where the key means nothing there nothing
/// changes. Whether the transcription differs, and the end.
pub fn settle_at_end(
    stored: &AppSettings,
    current: &CurrentDictation,
    frontmost: Option<&str>,
    surface: &dyn Surface,
    transcribe_whole_with: &dyn Fn(&str),
    end: &EndChoice,
) -> Settled {
    let start = current.own();
    let Some(change) = choose_at_end(stored, start.as_ref(), frontmost) else {
        return Settled::unchanged(end);
    };
    let end = match key_followed(stored, start.as_ref(), change.own.as_ref(), end) {
        Followed::In(end) => end,
        Followed::Began(end) => {
            log::info!(
                "The key the recording ends by means nothing in the profile of the application \
                 in front; it ends in the profile it began in"
            );
            return Settled::unchanged(&end);
        }
    };
    current.set(change.own.clone());
    // The settings the rest of the dictation runs with
    // (`dictation_snapshot`): the sign asks about the same run.
    let settings = current.settings(stored);
    // Whether it post-processes is its end's to say, right after.
    let checks = crate::words_go::with_end_s_check(&settings, End::Choice(&end));
    surface.set_dictation_profile(
        &settings,
        change.shown,
        Some(SignRun {
            text: &checks,
            ..SignRun::dictation(&settings, None)
        }),
    );
    if change.transcription_differs {
        transcribe_whole_with(&settings.selected_model);
    }
    Settled {
        transcription_differs: change.transcription_differs,
        end,
    }
}

/// The key a dictation that runs with `start` ends by (`end`), followed
/// into `own`, the profile the end chose (`None` for either: the active
/// one), A239, 4: where it means nothing there, the dictation stays in the
/// profile it began in, and ends with that profile's end. The one rule for
/// the end ([`settle_at_end`]) and for what the pill names while the
/// recording runs ([`super::shown_if_it_ended_now`]).
pub(super) fn key_followed(
    stored: &AppSettings,
    start: Option<&DictationProfile>,
    own: Option<&DictationProfile>,
    end: &EndChoice,
) -> Followed {
    let values_of = |profile: Option<&DictationProfile>| {
        profile.map_or_else(
            || ProfileValues::from_settings(stored),
            |profile| profile.values.clone(),
        )
    };
    followed(&values_of(start), &values_of(own), end)
}

/// What [`settle_at_end`] settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    /// The transcription runs with other values than the start's, so the
    /// dictation's end transcribes the recording as a whole.
    pub transcription_differs: bool,
    /// The end, in the profile the dictation ends in.
    pub end: EndChoice,
}

impl Settled {
    fn unchanged(end: &EndChoice) -> Self {
        Self {
            transcription_differs: false,
            end: end.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    use super::*;
    use crate::profiles::ensure_profiles;
    use crate::server_sign::told::testing::SignBoard;
    use crate::server_sign::ServerSign;
    use crate::sharplight_server::ServerKind;
    use crate::speech_server::testing::{offered, SERVER_NAME};
    use crate::surface::testing::RecordingSurface;

    const ON_SERVER: &str = "parakeet-ultra";
    const HERE: &str = "a-model-only-this-computer-runs";
    const MAIL: &str = "com.apple.mail";

    fn on_server() -> String {
        crate::catalog::app_model_id(ON_SERVER)
            .expect("a model of the catalog")
            .to_string()
    }

    /// Choosing by application with a Sharplight server set; the profile in
    /// use dictates with `in_use`, the profile "mail", for Mail, with
    /// `mail`.
    fn stored(in_use: &str, mail: &str) -> AppSettings {
        let mut settings = AppSettings {
            selected_model: in_use.to_string(),
            profile_auto_by_app: true,
            server_kind: ServerKind::Sharplight,
            sharplight_address: "https://sharplight.example/v1".to_string(),
            // The overlay shows: a hidden one asks for no sign
            // (`DictationState::dictation_profile`).
            overlay_style: crate::settings::OverlayStyle::Live,
            ..Default::default()
        };
        ensure_profiles(&mut settings);
        let mut profile = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.selected_model = mail.to_string();
        });
        profile.apps = vec![MAIL.to_string()];
        settings.profiles.push(profile);
        settings
    }

    /// The overlay with its sign told on a board where the server writes
    /// [`ON_SERVER`] and [`HERE`]'s files are here.
    fn overlay() -> (RecordingSurface, Arc<SignBoard>) {
        let board = Arc::new(SignBoard::default());
        board.link.connected(vec![offered(ON_SERVER, false, true)]);
        board.files_here(HERE);
        let surface = RecordingSurface::default();
        surface.tell_signs_to(board.clone());
        (surface, board)
    }

    fn cloud() -> Option<ServerSign> {
        Some(ServerSign::Server {
            name: SERVER_NAME.to_string(),
        })
    }

    #[test]
    fn at_end_the_sign_asks_with_the_profile_the_recording_ends_in() {
        // Started in the profile in use, ended in Mail: both ways.
        for (in_use, mail, expected) in [
            (HERE.to_string(), on_server(), cloud()),
            (on_server(), HERE.to_string(), None),
        ] {
            let settings = stored(&in_use, &mail);
            let (surface, board) = overlay();
            let current = CurrentDictation::default();
            let loaded = RefCell::new(Vec::new());
            let settled = settle_at_end(
                &settings,
                &current,
                Some(MAIL),
                &surface,
                &|model| loaded.borrow_mut().push(model.to_string()),
                &EndChoice::InsertOnly,
            );
            assert!(settled.transcription_differs);
            assert_eq!(loaded.into_inner(), vec![mail.clone()]);
            assert_eq!(board.told(), vec![expected], "{in_use} -> {mail}");
            assert_eq!(surface.sign_run_model(), Some(mail.clone()));
            // The rest of the dictation runs with the same model.
            assert_eq!(current.settings(&settings).selected_model, mail);
        }
    }

    #[test]
    fn at_end_in_the_same_profile_nothing_changes() {
        let settings = stored(HERE, &on_server());
        let (surface, board) = overlay();
        let current = CurrentDictation::default();
        let settled = settle_at_end(
            &settings,
            &current,
            Some("com.apple.TextEdit"),
            &surface,
            &|_| panic!("nothing loads"),
            &EndChoice::InsertOnly,
        );
        assert!(!settled.transcription_differs);
        assert_eq!(board.told(), vec![]);
        assert!(surface.take().is_empty());
    }

    /// Choosing by application: the profile in use has macOS's factory
    /// keys, which hold on ⌃Space as `hold_space`; Mail's has the hold
    /// shortcuts `mail_holds` and its start shortcut on `mail_start`.
    fn keys_apart(mail_holds: Vec<crate::end_keys::EndKey>, mail_start: &str) -> AppSettings {
        let facts = crate::settings::SystemFacts {
            platform: Some(crate::append_text::KeyPlatform::Macos),
            ..crate::settings::SystemFacts::default()
        };
        let mut settings = crate::settings::get_default_settings_for(&facts);
        settings.profile_auto_by_app = true;
        ensure_profiles(&mut settings);
        let mut profile = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.hold_keys = mail_holds;
            values.start_keys[0].shortcut = mail_start.to_string();
        });
        profile.apps = vec![MAIL.to_string()];
        settings.profiles.push(profile);
        settings
    }

    fn hold_of(settings: &AppSettings, keys: &str) -> String {
        ProfileValues::from_settings(settings)
            .hold_keys
            .iter()
            .find(|hold| crate::key_sides::identical_press(&hold.shortcut, keys))
            .map(|hold| hold.id.clone())
            .unwrap_or_else(|| panic!("a hold shortcut on {keys}"))
    }

    #[test]
    fn a_key_held_while_the_profile_changes_ends_as_what_it_means_in_the_new_one() {
        // The user's keys in Mail: `hold_space` is Space there, with
        // post-processing and " {Enter}", and ⌃Space holds as
        // `hold_ctrl_space`. ⌃Space held in the profile in use, let go of
        // in Mail: the end is Mail's ⌃Space, not Mail's `hold_space`.
        let users = crate::workflow::tests::users_keys::users_keys();
        let settings = keys_apart(users.hold_keys.clone(), "ctrl+space");
        let held = hold_of(&settings, "ctrl+space");
        let there = users
            .hold_keys
            .iter()
            .find(|hold| crate::key_sides::identical_press(&hold.shortcut, "ctrl+space"))
            .map(|hold| hold.id.clone())
            .expect("the user holds on ctrl+space");
        assert!(
            users.hold_keys.iter().any(|hold| hold.id == held),
            "the case needs Mail to have an end of the same id on another key"
        );
        let current = CurrentDictation::default();
        let settled = settle_at_end(
            &settings,
            &current,
            Some(MAIL),
            &RecordingSurface::default(),
            &|_| {},
            &EndChoice::Held(held),
        );
        assert_eq!(settled.end, EndChoice::Held(there));
        assert_eq!(current.own().map(|own| own.id), Some("mail".to_string()));
    }

    #[test]
    fn a_key_held_that_means_nothing_in_the_new_profile_ends_in_the_profile_it_began_in() {
        // Mail holds on Space and starts on F5: ⌃Space means nothing there. Its release
        // ends the recording all the same, with the end of the profile it
        // began in, and the dictation stays there.
        let mut space = crate::workflow::tests::users_keys::users_keys().hold_keys;
        space.retain(|hold| !crate::key_sides::same_press(&hold.shortcut, "ctrl+space"));
        assert!(!space.is_empty());
        let settings = keys_apart(space, "f5");
        let held = hold_of(&settings, "ctrl+space");
        let current = CurrentDictation::default();
        let surface = RecordingSurface::default();
        let settled = settle_at_end(
            &settings,
            &current,
            Some(MAIL),
            &surface,
            &|_| panic!("nothing loads"),
            &EndChoice::Held(held.clone()),
        );
        assert_eq!(
            settled,
            Settled {
                transcription_differs: false,
                end: EndChoice::Held(held),
            }
        );
        assert_eq!(current.own(), None, "the profile in use stays");
        assert!(surface.take().is_empty(), "the pills keep their profile");
    }

    fn mail_shown() -> Option<crate::app_profiles::OverlayProfile> {
        Some(crate::app_profiles::OverlayProfile {
            name: "Mail".to_string(),
            mode: crate::app_profiles::ProfileMode::Auto,
        })
    }

    #[test]
    fn while_a_key_that_means_nothing_in_front_holds_the_recording_the_pill_names_the_profile_it_began_in(
    ) {
        // Mail holds on Space and starts on F5: ⌃Space means nothing
        // there. Held into Mail, its release would end the dictation in
        // the profile it began in, the defaults, which the pill doesn't
        // name; as the end does.
        let mut space = crate::workflow::tests::users_keys::users_keys().hold_keys;
        space.retain(|hold| !crate::key_sides::same_press(&hold.shortcut, "ctrl+space"));
        let settings = keys_apart(space, "f5");
        let held = EndChoice::Held(hold_of(&settings, "ctrl+space"));
        assert_eq!(
            crate::app_profiles::shown_if_it_ended_now(&settings, None, Some(MAIL), || Some(
                held.clone()
            )),
            None
        );
        let current = CurrentDictation::default();
        settle_at_end(
            &settings,
            &current,
            Some(MAIL),
            &RecordingSurface::default(),
            &|_| {},
            &held,
        );
        assert_eq!(current.own(), None, "the end stays in the defaults too");
        // Locked, no key holds it: a press in Mail would end it there.
        assert_eq!(
            crate::app_profiles::shown_if_it_ended_now(&settings, None, Some(MAIL), || None),
            mail_shown()
        );
    }

    #[test]
    fn while_a_key_that_means_something_in_front_holds_the_recording_the_pill_names_that_profile() {
        let users = crate::workflow::tests::users_keys::users_keys();
        let settings = keys_apart(users.hold_keys.clone(), "ctrl+space");
        let held = EndChoice::Held(hold_of(&settings, "ctrl+space"));
        assert_eq!(
            crate::app_profiles::shown_if_it_ended_now(&settings, None, Some(MAIL), || Some(
                held.clone()
            )),
            mail_shown()
        );
        let current = CurrentDictation::default();
        settle_at_end(
            &settings,
            &current,
            Some(MAIL),
            &RecordingSurface::default(),
            &|_| {},
            &held,
        );
        assert_eq!(current.own().map(|own| own.id), Some("mail".to_string()));
    }
}
