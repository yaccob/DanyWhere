//! DanyWhere: which run the overlay's sign of a server is about, and what
//! the overlay was last told of it.
//!
//! The sign is asked about one run of audio: the settings that run is
//! transcribed with ([`SignRun::Audio`]: a dictation's profile values over
//! the stored ones, or the values of the profile a redo transcribes the
//! recording again for), or a run that sends no audio at all
//! ([`SignRun::NoAudio`]: a redo outside a dictation that only
//! post-processes). Whoever starts the run hands the sign the very
//! settings it transcribes with, so the sign never asks about another
//! profile's model than the one whose audio goes out. Every place that
//! names a dictation's profile on the overlay has to say which run it is
//! (`Surface::set_dictation_profile`, `dictation_start::StartReport::profile`).
//!
//! [`SignTold`] keeps that run and the sign last told, and tells the overlay
//! through a [`SignPort`] when the sign changed: at a run's start in any
//! case, at each of the tray's looks only when it differs.

use std::sync::{Mutex, PoisonError};

use super::ServerSign;
use crate::settings::AppSettings;

/// The run of audio the overlay's sign is about.
#[derive(Debug, Clone, Copy)]
pub enum SignRun<'a> {
    /// Audio transcribed with these settings: the dictation's, or those a
    /// redo transcribes the recording again with.
    Audio(&'a AppSettings),
    /// No audio goes anywhere for this run: no sign.
    NoAudio,
}

impl SignRun<'_> {
    /// The speech model the run transcribes with; `None` without audio.
    pub fn model(&self) -> Option<&str> {
        match self {
            SignRun::Audio(settings) => Some(settings.selected_model.as_str()),
            SignRun::NoAudio => None,
        }
    }
}

/// What the overlay's sign is asked with, and where it is told.
pub trait SignPort {
    /// The sign of a run whose audio is transcribed with `settings`, as the
    /// link, the model's files and the transcription say now
    /// ([`super::of`]).
    fn sign_for(&self, settings: &AppSettings) -> Option<ServerSign>;
    /// Tells the overlay `sign`; whether it was told.
    fn tell(&self, sign: &Option<ServerSign>) -> bool;
}

/// The run the overlay's sign is about and what the overlay was last told;
/// one per app.
#[derive(Default)]
pub struct SignTold(Mutex<State>);

#[derive(Default)]
struct State {
    /// The settings of the run last begun; `None` for a run without audio
    /// or before the first.
    run: Option<AppSettings>,
    /// The sign last told; `None` before the first of this run.
    told: Option<Option<ServerSign>>,
    /// The run last begun has an overlay that shows the sign; the tray's
    /// looks ask nothing for it otherwise.
    shown: bool,
}

impl SignTold {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A run begins (a dictation starts, its profile changes at its end, a
    /// redo for another profile starts): where `overlay_shows`, the overlay
    /// hears its sign, whatever it heard before; otherwise nothing asks for
    /// one until a run with an overlay begins.
    pub fn begin(&self, run: SignRun<'_>, overlay_shows: bool, port: &dyn SignPort) {
        let mut state = self.lock();
        if !overlay_shows {
            *state = State::default();
            return;
        }
        *state = State {
            run: match run {
                SignRun::Audio(settings) => Some(settings.clone()),
                SignRun::NoAudio => None,
            },
            told: None,
            shown: true,
        };
        tell(&mut state, port);
    }

    /// Something the sign follows may have changed (one of the tray's
    /// looks): the overlay hears the sign when it differs from what it was
    /// last told.
    pub fn look(&self, port: &dyn SignPort) {
        let mut state = self.lock();
        if !state.shown {
            return;
        }
        tell(&mut state, port);
    }

    /// The speech model of the run the sign is about now; `None` for none
    /// or one without audio.
    pub fn run_model(&self) -> Option<String> {
        self.lock()
            .run
            .as_ref()
            .map(|settings| settings.selected_model.clone())
    }
}

/// Asks the sign now and tells the overlay if it changed. Under the lock,
/// so the last one told is always the newest asked.
fn tell(state: &mut State, port: &dyn SignPort) {
    let sign = state
        .run
        .as_ref()
        .and_then(|settings| port.sign_for(settings));
    if state.told.as_ref() == Some(&sign) {
        return;
    }
    if port.tell(&sign) {
        state.told = Some(sign);
    }
}

/// A [`SignPort`] for tests: the sign of [`super::of`] with a fake link and
/// a holder that are set, and every sign told kept in order.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::collections::HashSet;
    use std::sync::{Mutex, PoisonError};

    use super::SignPort;
    use crate::dictation_place::SelectedModel;
    use crate::server_dictation::ServerCredential;
    use crate::server_sign::{Holder, ServerSign};
    use crate::settings::AppSettings;
    use crate::speech_server::testing::FakeLink;

    /// The overlay and what the sign is asked with: the server behind
    /// `link`, the models whose files are here, who holds a model.
    #[derive(Default)]
    pub struct SignBoard {
        pub link: FakeLink,
        files_here: Mutex<HashSet<String>>,
        holder: Mutex<Option<Holder>>,
        told: Mutex<Vec<Option<ServerSign>>>,
    }

    impl SignBoard {
        /// The files of `model` are here.
        pub fn files_here(&self, model: &str) {
            self.files_here
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(model.to_string());
        }

        /// `holder` holds a model now (nobody at first).
        pub fn held_by(&self, holder: Holder) {
            *self.holder.lock().unwrap_or_else(PoisonError::into_inner) = Some(holder);
        }

        /// Every sign told, in order.
        pub fn told(&self) -> Vec<Option<ServerSign>> {
            self.told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        /// The sign told last; `None` before the first.
        pub fn shown(&self) -> Option<Option<ServerSign>> {
            self.told().last().cloned()
        }
    }

    impl SignPort for SignBoard {
        fn sign_for(&self, settings: &AppSettings) -> Option<ServerSign> {
            let id = settings.selected_model.as_str();
            let files_here = self
                .files_here
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(id);
            let holder = self
                .holder
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
                .unwrap_or(Holder::Nobody);
            crate::server_sign::of(
                settings,
                Some(&self.link),
                &SelectedModel {
                    id,
                    name: id,
                    files_here,
                },
                ServerCredential::AccessKey,
                &holder,
                None,
            )
        }

        fn tell(&self, sign: &Option<ServerSign>) -> bool {
            self.told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(sign.clone());
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::SignBoard;
    use super::*;
    use crate::sharplight_server::ServerKind;
    use crate::speech_server::testing::{offered, SERVER_NAME};

    const TEXT: &str = "parakeet-ultra";

    fn on_server() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = "https://sharplight.example/v1".to_string();
        settings.selected_model = crate::catalog::app_model_id(TEXT)
            .expect("a model of the catalog")
            .to_string();
        settings
    }

    fn here() -> AppSettings {
        let mut settings = on_server();
        settings.selected_model = "a-model-the-server-lacks".to_string();
        settings
    }

    fn board() -> SignBoard {
        let board = SignBoard::default();
        board.link.connected(vec![offered(TEXT, false, true)]);
        board.files_here("a-model-the-server-lacks");
        board
    }

    fn cloud() -> Option<ServerSign> {
        Some(ServerSign::Server {
            name: SERVER_NAME.to_string(),
        })
    }

    #[test]
    fn server_sign_told_asks_with_the_run_it_was_last_given() {
        let board = board();
        let told = SignTold::default();
        told.begin(SignRun::Audio(&here()), true, &board);
        told.begin(SignRun::Audio(&on_server()), true, &board);
        assert_eq!(board.told(), vec![None, cloud()]);
        told.begin(SignRun::Audio(&here()), true, &board);
        assert_eq!(board.shown(), Some(None));
    }

    #[test]
    fn server_sign_told_says_nothing_for_a_run_without_audio() {
        let board = board();
        let told = SignTold::default();
        told.begin(SignRun::Audio(&on_server()), true, &board);
        told.begin(SignRun::NoAudio, true, &board);
        assert_eq!(board.told(), vec![cloud(), None]);
        // The tray's looks don't bring it back.
        told.look(&board);
        assert_eq!(board.told(), vec![cloud(), None]);
        assert_eq!(told.run_model(), None);
    }

    #[test]
    fn server_sign_told_tells_a_look_only_what_changed() {
        let board = board();
        let told = SignTold::default();
        told.begin(SignRun::Audio(&on_server()), true, &board);
        told.look(&board);
        assert_eq!(board.told(), vec![cloud()]);
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        told.look(&board);
        assert_eq!(board.told().len(), 2, "{:?}", board.told());
    }

    #[test]
    fn server_sign_told_asks_nothing_without_an_overlay() {
        let board = board();
        let told = SignTold::default();
        told.begin(SignRun::Audio(&on_server()), false, &board);
        told.look(&board);
        assert_eq!(board.told(), vec![]);
    }
}
