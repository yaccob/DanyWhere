//! DanyWhere: what follows when a dictation's profile is chosen again as
//! its recording ends ([`super::choose_at_end`]): the dictation runs with
//! the end's profile from now on, its pills name it, the overlay's sign of
//! a server asks about the run with that profile's settings
//! (`server_sign::told`), and where the transcription differs the
//! recording is transcribed in one go with that profile's model.
//!
//! An end counts as it was read, in the profile whose workflow said it. Only
//! where a key made it in the workflow of another profile than the one the
//! dictation ends in is it followed there, once, by what that key did
//! (`end_keys::at_event`, [`in_the_profile_it_ends_in`]).

use super::{choose_at_end, CurrentDictation, DictationProfile};
use crate::end_keys::{at_event, followed, EndChoice};
use crate::profiles::ProfileValues;
use crate::server_sign::SignRun;
use crate::settings::AppSettings;
use crate::start_keys::service_end;
use crate::surface::Surface;
use crate::workflow::complete::switched_on;
use crate::workflow::stored::check_names::{End, MadeBy};
use crate::workflow::{Followed, On};

/// Chooses the dictation's profile again from the stored settings and the
/// application in front at its end (`frontmost`), and carries out a
/// change: `current` takes the end's profile, `surface` hears its pills and
/// the run its sign asks about, and `transcribe_whole_with` gets the model
/// the recording is transcribed with where the transcription differs (a
/// live decode made with the start's values no longer fits). `end` is how the
/// recording ended, `ended` the exit it took, in the workflow the run was in, `spoken`
/// whether that was the spoken instruction.
#[allow(clippy::too_many_arguments)]
pub fn settle_at_end(
    stored: &AppSettings,
    current: &CurrentDictation,
    frontmost: Option<&str>,
    surface: &dyn Surface,
    transcribe_whole_with: &dyn Fn(&str),
    end: &EndChoice,
    ended: Option<&(Followed, String)>,
    spoken: bool,
) -> Settled {
    let start = current.own();
    let change = choose_at_end(stored, start.as_ref(), frontmost);
    let own = (change.as_ref()).map_or(start.as_ref(), |change| change.own.as_ref());
    let end = in_the_profile_it_ends_in(stored, [start.as_ref(), own], end, ended, spoken);
    let Some(change) = change else {
        return Settled {
            transcription_differs: false,
            end,
        };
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

/// `end` in the profile `own`, which the dictation ends in; it began in
/// `start` (`None` for either: the active one). It was read there where no key
/// made it (a command, a service, a button), or where the workflow it took its
/// exit in (`ended`; an empty one where the key has none there) is that
/// profile's: then it counts as it is. Else it is what the same event of the same
/// key ends one as there while the same is recorded, the instruction where `spoken`;
/// where it took no exit, the end of that key's entry. Where
/// that means nothing there, the profile it was read in only said that the key ends
/// the recording, and the end is `own`'s (A526): letting go of a key as letting go
/// of its first hold shortcut, with all that says (A569, A578), a press, and letting
/// go where it has none, as its first start shortcut, by no key of it
/// ([`EndChoice::ByNoKey`]); after an instruction where that key was one. Whether the
/// key was let go of says the exit it took, whatever end that is like.
pub(crate) fn in_the_profile_it_ends_in(
    stored: &AppSettings,
    [start, own]: [Option<&DictationProfile>; 2],
    end: &EndChoice,
    ended: Option<&(Followed, String)>,
    spoken: bool,
) -> EndChoice {
    // With the workflow a profile that follows the defaults' stores no copy of.
    let values_of = |profile: Option<&DictationProfile>| {
        let values = profile.map_or_else(
            || ProfileValues::from_settings(stored),
            |profile| profile.values.clone(),
        );
        crate::workflow::stored::followed(stored, values)
    };
    let its = own.map_or(&stored.active_profile_id, |own| &own.id);
    let taken = ended.and_then(|(ran, exit)| {
        let mut exits = ran.kept.made.workflow.exits.iter();
        exits.find(|one| one.id == *exit)
    });
    let by_key = |exit: &str| exit.is_empty() || taken.is_some_and(|one| one.on != On::Command);
    let elsewhere = ended.filter(|(ran, exit)| ran.layer != *its && by_key(exit));
    // The older way says an end in the ids of the profile it began in, a press in
    // those of the one in front.
    let older = !switched_on() && start != own && !end.is_a_press();
    let read = match elsewhere {
        Some((ran, _)) => ran.kept.values.clone(),
        None if older => values_of(start),
        None => return end.clone(),
    };
    let own = values_of(own);
    let taken = elsewhere.and(taken);
    let there = match taken {
        Some(taken) => at_event(&own, taken, spoken, &MadeBy::of(stored)),
        None => followed(&read, &own, end),
    };
    if let Some(end) = there {
        return end;
    }
    let by_kind = matches!(end, EndChoice::Held(_) | EndChoice::Instruction(_));
    let let_go = taken.map_or(by_kind, |taken| taken.on == On::Release);
    let hold = own.hold_keys.first().filter(|_| let_go);
    let as_press = || service_end(&own, false).unwrap_or(EndChoice::Start(String::new()));
    let first = hold.map(|hold| EndChoice::Held(hold.id.clone()));
    let first = first.unwrap_or_else(|| as_press().by_no_key());
    match end.after_instruction_key() {
        true => first.with_instruction_key(),
        false => first,
    }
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
                None,
                false,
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
            None,
            false,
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

    /// The exit a key takes in the workflow of the profile in use that ends as `end`.
    fn taken(settings: &AppSettings, end: &EndChoice) -> Option<(Followed, String)> {
        let ran = crate::workflow::stored::taken::testing::followed(settings);
        let mut exits = ran.kept.made.workflow.exits.iter();
        let is_it = |exit: &&crate::workflow::Exit| {
            let origin = ran.kept.made.origins.get(&exit.id);
            exit.on != On::Command && origin == Some(&crate::workflow::Origin::Ends(end.clone()))
        };
        let exit = exits.find(is_it).expect("an exit that ends so").id.clone();
        Some((ran, exit))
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
            &EndChoice::Held(held.clone()),
            taken(&settings, &EndChoice::Held(held)).as_ref(),
            false,
        );
        assert_eq!(settled.end, EndChoice::Held(there));
        assert_eq!(current.own().map(|own| own.id), Some("mail".to_string()));
    }

    #[test]
    fn a_key_held_that_means_nothing_in_the_new_profile_ends_as_that_one_ends_without_a_key() {
        // Mail holds on Space and starts on F5: ⌃Space means nothing there. Its release
        // ends the recording all the same, and the dictation is Mail's, its
        // end too: letting go stays letting go (A569).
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
            &|_| {},
            &EndChoice::Held(held.clone()),
            taken(&settings, &EndChoice::Held(held)).as_ref(),
            false,
        );
        let mail = current.own().expect("Mail's").values;
        let first = EndChoice::Held(mail.hold_keys[0].id.clone());
        assert_eq!(settled.end, first, "with all it says, an Enter too (A578)");
        assert_eq!(current.own().map(|own| own.id), Some("mail".to_string()));
        assert!(!surface.take().is_empty(), "the pills name it");
        // As they did while the key was down.
        assert_eq!(
            crate::app_profiles::shown_if_it_ended_now(&settings, None, Some(MAIL)),
            mail_shown()
        );
    }

    fn mail_shown() -> Option<crate::app_profiles::OverlayProfile> {
        Some(crate::app_profiles::OverlayProfile {
            name: "Mail".to_string(),
            mode: crate::app_profiles::ProfileMode::Auto,
        })
    }

    #[test]
    fn while_a_key_that_means_something_in_front_holds_the_recording_the_pill_names_that_profile() {
        let users = crate::workflow::tests::users_keys::users_keys();
        let settings = keys_apart(users.hold_keys.clone(), "ctrl+space");
        let held = EndChoice::Held(hold_of(&settings, "ctrl+space"));
        assert_eq!(
            crate::app_profiles::shown_if_it_ended_now(&settings, None, Some(MAIL)),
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
            taken(&settings, &held).as_ref(),
            false,
        );
        assert_eq!(current.own().map(|own| own.id), Some("mail".to_string()));
    }
}
