//! DanyWhere: what follows when a dictation's profile is chosen again as
//! its recording ends ([`super::choose_at_end`]): the dictation runs with
//! the end's profile from now on, its pills name it, the overlay's sign of
//! a server asks about the run with that profile's settings
//! (`server_sign::told`), and where the transcription differs the
//! recording is transcribed in one go with that profile's model.

use super::{choose_at_end, CurrentDictation};
use crate::server_sign::SignRun;
use crate::settings::AppSettings;
use crate::surface::Surface;

/// Chooses the dictation's profile again from the stored settings and the
/// application in front at its end (`frontmost`), and carries out a
/// change: `current` takes the end's profile, `surface` hears its pills and
/// the run its sign asks about, and `transcribe_whole_with` gets the model
/// the recording is transcribed with where the transcription differs (a
/// live decode made with the start's values no longer fits). Whether it
/// differs, so that the dictation's end transcribes it as a whole.
pub fn settle_at_end(
    stored: &AppSettings,
    current: &CurrentDictation,
    frontmost: Option<&str>,
    surface: &dyn Surface,
    transcribe_whole_with: &dyn Fn(&str),
) -> bool {
    let Some(change) = choose_at_end(stored, current.own().as_ref(), frontmost) else {
        return false;
    };
    current.set(change.own.clone());
    // The settings the rest of the dictation runs with
    // (`dictation_snapshot`): the sign asks about the same run.
    let settings = current.settings(stored);
    // Whether it post-processes is its end's to say, right after.
    surface.set_dictation_profile(
        &settings,
        change.shown,
        Some(SignRun::dictation(&settings, None)),
    );
    if change.transcription_differs {
        transcribe_whole_with(&settings.selected_model);
    }
    change.transcription_differs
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
            let differs = settle_at_end(&settings, &current, Some(MAIL), &surface, &|model| {
                loaded.borrow_mut().push(model.to_string())
            });
            assert!(differs);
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
        let differs = settle_at_end(
            &settings,
            &current,
            Some("com.apple.TextEdit"),
            &surface,
            &|_| panic!("nothing loads"),
        );
        assert!(!differs);
        assert_eq!(board.told(), vec![]);
        assert!(surface.take().is_empty());
    }
}
