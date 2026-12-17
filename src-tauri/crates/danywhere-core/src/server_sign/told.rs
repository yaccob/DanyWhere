//! DanyWhere: which run the overlay's signs are about, and what the overlay
//! was last told of them: the cloud for the run's audio
//! ([`super::ServerSign`]) and ➤ for its text
//! ([`crate::words_go::TextSign`]).
//!
//! The signs are asked about one run ([`SignRun`]): the settings its audio
//! is transcribed with, if it has audio of its own ([`RunAudio`]: a
//! dictation's profile values over the stored ones, or the values of the
//! profile a redo transcribes the recording again for), and the settings
//! its text is post-processed or checked with, with whether it
//! post-processes as the end it is expected to take says. Whoever starts
//! the run hands the signs the very settings it runs with, so they never
//! ask about another profile's model or provider than the one that gets the
//! audio or the text. Every place that names a dictation's profile on the
//! overlay has to say which run it is (`Surface::set_dictation_profile`,
//! `dictation_start::StartReport::profile`).
//!
//! [`SignTold`] keeps that run and the signs last told, and tells the
//! overlay through a [`SignPort`] when they changed: at a run's start in any
//! case, at each of the tray's looks, at the dictation's end (whether it
//! post-processes, [`SignTold::decide_text`]), once its transcript showed
//! whether the check of the names asks anybody
//! ([`SignTold::decide_name_check`]), and when the profile's
//! provider takes over from the server ([`SignTold::fell_back`]) only when
//! they differ. A redo that sends audio of its own while a dictation runs
//! ("Paste Last Transcript" during a recording) shows its cloud while it
//! runs ([`SignTold::aside`]) and gives the dictation's signs back after it
//! ([`SignTold::back`]).

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::ServerSign;
use crate::settings::AppSettings;
use crate::words_go::{TextGoes, TextSign};

/// The audio of a run, which the cloud is about.
#[derive(Debug, Clone, Copy)]
pub struct RunAudio<'a> {
    /// The settings it is transcribed with.
    pub settings: &'a AppSettings,
    /// It is a dictation's, whose audio that went out so far counts
    /// (`AudioSent`); a redo's outside a dictation counts only its own.
    pub dictation: bool,
}

/// The run the overlay's signs are about.
#[derive(Debug, Clone, Copy)]
pub struct SignRun<'a> {
    /// Its audio; `None`: no audio goes anywhere for it (a redo that only
    /// post-processes, or inserts the transcript): no cloud.
    pub audio: Option<RunAudio<'a>>,
    /// The settings its text is post-processed or checked with.
    pub text: &'a AppSettings,
    /// Whether it post-processes; `None`: as the run before it said (a
    /// dictation's profile chosen again at its end, before the end decides
    /// it), or not at all where there was none.
    pub post_process: Option<bool>,
}

impl<'a> SignRun<'a> {
    /// A dictation's run with `settings`, post-processing as
    /// `post_process` says.
    pub fn dictation(settings: &'a AppSettings, post_process: Option<bool>) -> Self {
        Self {
            audio: Some(RunAudio {
                settings,
                dictation: true,
            }),
            text: settings,
            post_process,
        }
    }

    /// The speech model the run transcribes with; `None` without audio.
    pub fn model(&self) -> Option<&str> {
        self.audio
            .map(|audio| audio.settings.selected_model.as_str())
    }
}

/// The overlay's signs of a run, as they are told
/// (`ServerSignChanged`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Signs {
    /// The cloud: where the audio goes; `None` while this computer
    /// transcribes it.
    pub server: Option<ServerSign>,
    /// ➤ and what the other signs say of the text's receiver.
    pub text: TextSign,
}

/// What the overlay's signs are asked with, and where they are told.
pub trait SignPort {
    /// The sign of a run whose audio is transcribed with `settings`, as the
    /// link, the model's files and the transcription say now
    /// ([`super::of`]); `dictation`: the run is a dictation's, whose audio
    /// that went out so far counts.
    fn sign_for(&self, settings: &AppSettings, dictation: bool) -> Option<ServerSign>;
    /// Where the text of a run with `settings` goes (`words_go::text_goes`
    /// with `Asked::Running`), as the server offers now; `post_process`:
    /// whether it post-processes; `audio`: the cloud of its audio, which
    /// says whether the server got it.
    fn text_for(
        &self,
        settings: &AppSettings,
        post_process: bool,
        audio: Option<&ServerSign>,
    ) -> TextGoes;
    /// Tells the overlay `signs`; whether it was told.
    fn tell(&self, signs: &Signs) -> bool;
}

/// The run the overlay's signs are about and what the overlay was last
/// told; one per app.
#[derive(Default)]
pub struct SignTold(Mutex<State>);

#[derive(Default, Clone)]
struct State {
    /// The settings of the audio of the run last begun, and whether it is a
    /// dictation's; `None` for a run without audio or before the first.
    audio: Option<(AppSettings, bool)>,
    /// The settings of its text; `None` before the first run.
    text: Option<AppSettings>,
    /// Whether it post-processes.
    post_process: bool,
    /// The profile's provider took over from the server.
    fallback: bool,
    /// The check of the names may still ask somebody; `false` once the
    /// transcript showed that it asks nobody ([`SignTold::decide_name_check`]).
    name_check: bool,
    /// The signs last told; `None` before the first of this run.
    told: Option<Signs>,
    /// The run last begun has an overlay that shows the signs; the tray's
    /// looks ask nothing for it otherwise.
    shown: bool,
    /// The dictation's run, while a redo's run is shown aside of it
    /// ([`SignTold::aside`]).
    before: Option<Box<State>>,
}

impl SignTold {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A run begins (a dictation starts, its profile changes at its end, a
    /// redo for another profile starts): where `overlay_shows`, the overlay
    /// hears its signs, whatever it heard before; otherwise nothing asks for
    /// them until a run with an overlay begins.
    pub fn begin(&self, run: SignRun<'_>, overlay_shows: bool, port: &dyn SignPort) {
        let mut state = self.lock();
        if !overlay_shows {
            *state = State::default();
            return;
        }
        *state = begun(&state, run);
        tell(&mut state, port);
    }

    /// A redo with audio of its own runs while a dictation does: its run's
    /// signs show until [`Self::back`], and the dictation's run is kept
    /// meanwhile. Nothing where the dictation's overlay doesn't show.
    pub fn aside(&self, run: SignRun<'_>, port: &dyn SignPort) {
        let mut state = self.lock();
        if !state.shown {
            return;
        }
        let kept = std::mem::take(&mut *state);
        let mut aside = begun(&kept, run);
        aside.before = Some(Box::new(kept));
        *state = aside;
        tell(&mut state, port);
    }

    /// The redo [`Self::aside`] showed is over: the dictation's run is
    /// back, with what was decided of it meanwhile, and its signs are told
    /// where they differ from the redo's.
    pub fn back(&self, port: &dyn SignPort) {
        let mut state = self.lock();
        let Some(before) = state.before.take() else {
            return;
        };
        let told = state.told.take();
        *state = *before;
        state.told = told;
        tell(&mut state, port);
    }

    /// The dictation's end decides whether its text is post-processed
    /// (`post_process`); the overlay hears ➤ where it changed.
    pub fn decide_text(&self, post_process: bool, port: &dyn SignPort) {
        let mut state = self.lock();
        let run = match state.before.as_deref_mut() {
            Some(dictation) => dictation,
            None => &mut *state,
        };
        run.post_process = post_process;
        if state.before.is_none() && state.shown {
            tell(&mut state, port);
        }
    }

    /// The dictation's transcript showed whether the check of the names
    /// asks somebody (`asks`): where it asks nobody, ➤ for the check goes.
    pub fn decide_name_check(&self, asks: bool, port: &dyn SignPort) {
        let mut state = self.lock();
        let run = match state.before.as_deref_mut() {
            Some(dictation) => dictation,
            None => &mut *state,
        };
        run.name_check = asks;
        if state.before.is_none() && state.shown {
            tell(&mut state, port);
        }
    }

    /// The server didn't post-process the dictation, and the profile's
    /// provider takes it from this computer now: ➤ names that provider.
    pub fn fell_back(&self, port: &dyn SignPort) {
        let mut state = self.lock();
        let run = match state.before.as_deref_mut() {
            Some(dictation) => dictation,
            None => &mut *state,
        };
        run.fallback = true;
        if state.before.is_none() && state.shown {
            tell(&mut state, port);
        }
    }

    /// Something the signs follow may have changed (one of the tray's
    /// looks): the overlay hears them when they differ from what it was
    /// last told.
    pub fn look(&self, port: &dyn SignPort) {
        let mut state = self.lock();
        if !state.shown {
            return;
        }
        tell(&mut state, port);
    }

    /// The speech model of the run the signs are about now; `None` for none
    /// or one without audio.
    pub fn run_model(&self) -> Option<String> {
        self.lock()
            .audio
            .as_ref()
            .map(|(settings, _)| settings.selected_model.clone())
    }
}

/// The state of `run` begun after `before`: a run that leaves its
/// post-processing open keeps what `before` said.
fn begun(before: &State, run: SignRun<'_>) -> State {
    State {
        audio: run
            .audio
            .map(|audio| (audio.settings.clone(), audio.dictation)),
        text: Some(run.text.clone()),
        post_process: run.post_process.unwrap_or(before.post_process),
        fallback: false,
        name_check: true,
        told: None,
        shown: true,
        before: None,
    }
}

/// The signs of the run `state` holds, as the port says now.
fn signs_of(state: &State, port: &dyn SignPort) -> Signs {
    let server = state
        .audio
        .as_ref()
        .and_then(|(settings, dictation)| port.sign_for(settings, *dictation));
    let text = state
        .text
        .as_ref()
        .map_or_else(TextSign::default, |settings| {
            let mut goes = if state.fallback {
                crate::words_go::fallen_back(settings)
            } else {
                port.text_for(settings, state.post_process, server.as_ref())
            };
            if !state.name_check {
                goes.name_check = None;
            }
            crate::words_go::text_sign(&goes, server.as_ref(), state.fallback)
        });
    Signs { server, text }
}

/// Asks the signs now and tells the overlay if they changed. Under the
/// lock, so the last one told is always the newest asked.
fn tell(state: &mut State, port: &dyn SignPort) {
    let signs = signs_of(state, port);
    if state.told.as_ref() == Some(&signs) {
        return;
    }
    if port.tell(&signs) {
        state.told = Some(signs);
    }
}

/// A [`SignPort`] for tests: the sign of [`super::of`] with a fake link and
/// a holder that are set, the text's way by `words_go::text_goes` with an
/// offer that is set, and every sign told kept in order.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::collections::HashSet;
    use std::sync::{Mutex, PoisonError};

    use super::{SignPort, Signs};
    use crate::dictation_place::SelectedModel;
    use crate::post_process_place::ServerOffer;
    use crate::server_dictation::ServerCredential;
    use crate::server_sign::{AudioSent, Holder, ServerSign};
    use crate::settings::AppSettings;
    use crate::speech_server::testing::FakeLink;
    use crate::words_go::{TextGoes, TextSign};

    /// The overlay and what the signs are asked with: the server behind
    /// `link`, the models whose files are here, who holds a model, the
    /// audio of the dictation that went out, what the server offers for
    /// post-processing.
    #[derive(Default)]
    pub struct SignBoard {
        pub link: FakeLink,
        files_here: Mutex<HashSet<String>>,
        holder: Mutex<Option<Holder>>,
        sent: Mutex<Option<AudioSent>>,
        offer: Mutex<Option<ServerOffer>>,
        takes_vocabulary: Mutex<bool>,
        told: Mutex<Vec<Signs>>,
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

        /// Audio of the last dictation went out, as the transcription says
        /// (`TranscriptionManager::audio_sent`), whichever run asks.
        pub fn audio_sent(&self, sent: Option<AudioSent>) {
            *self.sent.lock().unwrap_or_else(PoisonError::into_inner) = sent;
        }

        /// The server offers `offer` for post-processing now (nothing at
        /// first).
        pub fn offers(&self, offer: Option<ServerOffer>) {
            *self.offer.lock().unwrap_or_else(PoisonError::into_inner) = offer;
        }

        /// The dictation's speech model takes the word lists when it decodes
        /// on this computer (Whisper; none at first).
        pub fn model_takes_vocabulary(&self, takes: bool) {
            *self
                .takes_vocabulary
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = takes;
        }

        /// Every cloud told, in order.
        pub fn told(&self) -> Vec<Option<ServerSign>> {
            self.signs().into_iter().map(|signs| signs.server).collect()
        }

        /// Every pair of signs told, in order.
        pub fn signs(&self) -> Vec<Signs> {
            self.told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        /// The cloud told last; `None` before the first.
        pub fn shown(&self) -> Option<Option<ServerSign>> {
            self.told().last().cloned()
        }

        /// The text's sign told last; `None` before the first.
        pub fn text_shown(&self) -> Option<TextSign> {
            self.signs().last().map(|signs| signs.text.clone())
        }
    }

    impl SignPort for SignBoard {
        fn sign_for(&self, settings: &AppSettings, dictation: bool) -> Option<ServerSign> {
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
            // As the app's port does: only a dictation's run counts the audio
            // that went out.
            let sent = crate::server_sign::sent_for_run(dictation, || {
                self.sent
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            });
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
                sent.as_ref(),
            )
        }

        fn text_for(
            &self,
            settings: &AppSettings,
            post_process: bool,
            audio: Option<&ServerSign>,
        ) -> TextGoes {
            crate::words_go::sign::text_of_run(
                settings,
                self.offer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone(),
                false,
                post_process,
                audio,
                *self
                    .takes_vocabulary
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
                false,
            )
        }

        fn tell(&self, signs: &Signs) -> bool {
            self.told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(signs.clone());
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
        told.begin(SignRun::dictation(&here(), Some(false)), true, &board);
        told.begin(SignRun::dictation(&on_server(), Some(false)), true, &board);
        assert_eq!(board.told(), vec![None, cloud()]);
        told.begin(SignRun::dictation(&here(), Some(false)), true, &board);
        assert_eq!(board.shown(), Some(None));
    }

    #[test]
    fn server_sign_told_says_nothing_for_a_run_without_audio() {
        let board = board();
        let told = SignTold::default();
        told.begin(SignRun::dictation(&on_server(), Some(false)), true, &board);
        let settings = on_server();
        told.begin(
            SignRun {
                audio: None,
                text: &settings,
                post_process: Some(false),
            },
            true,
            &board,
        );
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
        told.begin(SignRun::dictation(&on_server(), Some(false)), true, &board);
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
        told.begin(SignRun::dictation(&on_server(), Some(false)), false, &board);
        told.look(&board);
        assert_eq!(board.told(), vec![]);
    }

    /// Settings whose dictations get the check of the names from OpenAI,
    /// asked from this computer, and are not post-processed.
    fn checked_by_openai() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.post_process_provider_id = "openai".to_string();
        settings
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        settings
            .post_process_api_keys
            .insert("openai".to_string(), "sk-test".to_string());
        settings.word_list_llm_check = true;
        settings.custom_words = vec!["Kubernetes".to_string()];
        settings
    }

    fn checks(board: &SignBoard) -> bool {
        board
            .text_shown()
            .and_then(|text| text.sent)
            .map(|sent| sent.purpose)
            == Some(crate::words_go::Purpose::NameCheck)
    }

    #[test]
    fn server_sign_told_takes_the_names_check_away_once_it_asks_nobody() {
        let board = SignBoard::default();
        let told = SignTold::default();
        told.begin(
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            &board,
        );
        assert!(checks(&board), "{:?}", board.signs());
        told.decide_name_check(false, &board);
        assert_eq!(
            board.text_shown(),
            Some(crate::words_go::TextSign::default())
        );
        // The tray's looks don't bring it back.
        told.look(&board);
        assert_eq!(
            board.text_shown(),
            Some(crate::words_go::TextSign::default())
        );
        // The next run may check again.
        told.begin(
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            &board,
        );
        assert!(checks(&board), "{:?}", board.signs());
    }

    #[test]
    fn server_sign_told_keeps_the_names_check_where_it_asks() {
        let board = SignBoard::default();
        let told = SignTold::default();
        told.begin(
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            &board,
        );
        told.decide_name_check(true, &board);
        assert!(checks(&board), "{:?}", board.signs());
        assert_eq!(board.signs().len(), 1);
    }
}
