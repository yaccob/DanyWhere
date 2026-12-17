//! DanyWhere: the runs the overlay's signs are about, and what the overlay
//! was last told of them: the cloud for the audio
//! ([`super::ServerSign`]) and ➤ for the text
//! ([`crate::words_go::TextSign`]).
//!
//! The signs are asked about each run ([`SignRun`]): the settings its audio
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
//! [`SignTold`] keeps the runs and the signs last told, and tells the
//! overlay through a [`SignPort`] when they changed: when a run begins or
//! ends in any case, at each of the tray's looks, at a dictation's end
//! (whether it post-processes, [`SignTold::decide_text`]), once a
//! transcript is in ([`SignTold::decide_name_check`],
//! [`SignTold::redo_name_check`]), and when the profile's provider takes
//! over from the server ([`SignTold::fell_back`],
//! [`SignTold::redo_fell_back`]) only when they differ. One rule for all of
//! them:
//!
//! - **Every run has an id and a state of its own**, a dictation's and each
//!   redo's alike, and is on the board from its start to its end, however
//!   it ends. A dictation's run is its recording session's: begun at its
//!   start ([`SignTold::begin`]), begun again by the same session where its
//!   profile changes at its end or a redo for the application's profile
//!   takes its place there, held by its flow and its paste thread
//!   ([`SignTold::hold`], [`SignTold::release`]) and over once both let
//!   go, or, where neither holds it, once no dictation is under way at all
//!   ([`SignTold::dictations_over`], after a cancel before the flow, say).
//!   A redo outside a dictation's end ("Paste Last Transcript", beside a
//!   dictation that runs or with none) has a run of its own
//!   ([`SignTold::redo`]), over when its guard is dropped
//!   ([`SignTold::over`]). A run begun never takes another one off the
//!   board, and what is decided of a run changes that run alone: a redo
//!   tells its own by its id ([`RedoSign`]), a dictation's end its own by
//!   its session.
//! - **Once a run's transcript is in, its cloud is the transcript's**: who
//!   wrote it, as the transcription says ([`written_cloud`]), not who holds
//!   a model when somebody asks, and never less than what of the
//!   dictation's audio went out before; it stays, and it never hides the
//!   run's ➤: a link that breaks afterwards doesn't make the text wait in
//!   History.
//! - **Nobody is pushed aside, the runs are added up.** The overlay shows
//!   every receiver of the runs on the board whose text goes out or may go
//!   out, the newest dictation's first, then the other dictations' and the
//!   redos' in the order they began, each name once
//!   ([`crate::words_go::TextSign::others`]). Its cloud is there where the
//!   audio of any run goes to a server, the newest dictation's first;
//!   a cloud that says the recording waits in History is the waiting run's
//!   and shows only where no run's audio goes out, and it never hides
//!   another run's ➤. The profile on the overlay is the newest dictation's
//!   while one is on the board, else the newest redo's.
//!
//! And ➤ for the check of the names, once it said that the check may go,
//! stays until the transcript says whom the check asks: a server that fails
//! a run leaves this computer with the server's setup, without the word
//! lists (`TranscriptionManager`'s batch), so the check may go then too.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{SentTo, ServerSign};
use crate::app_profiles::OverlayProfile;
use crate::history_versions::{ServerPart, StepServer};
use crate::settings::AppSettings;
use crate::words_go::{SentText, TextGoes, TextSign};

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
    /// Whether it post-processes; `None`: as the run of the same dictation
    /// before it said (a dictation's profile chosen again at its end,
    /// before the end decides it), or not at all where there was none.
    pub post_process: Option<bool>,
    /// Its transcript is in already (a redo that doesn't transcribe the
    /// recording again): no check of the names runs for it, and the cloud
    /// of a dictation's audio stays as it was when that transcript came.
    pub transcribed: bool,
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
            transcribed: false,
        }
    }

    /// The speech model the run transcribes with; `None` without audio.
    pub fn model(&self) -> Option<&str> {
        self.audio
            .map(|audio| audio.settings.selected_model.as_str())
    }
}

/// The overlay's signs, as they are told (`ServerSignChanged`).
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
    /// says whether the server got it; `without_word_lists`: its transcript
    /// is or may be written without the word lists, whatever its model
    /// takes (`words_go::sign::text_of_run`).
    fn text_for(
        &self,
        settings: &AppSettings,
        post_process: bool,
        audio: Option<&ServerSign>,
        without_word_lists: bool,
    ) -> TextGoes;
    /// Tells the overlay `signs`; whether it was told.
    fn tell(&self, signs: &Signs) -> bool;
    /// Shows `profile` on the overlay: the newest dictation's on the board,
    /// else the newest redo's, each time another run's profile shows.
    fn show_profile(&self, profile: Option<&OverlayProfile>);
}

/// Which run a redo tells what became of it to (its way back to the
/// profile's provider, whom its check of the names asks): its own on the
/// board, `run`, which it began at a dictation's end ([`SignTold::begin`])
/// or outside one ([`SignTold::redo`]); `None`: it has none (the overlay
/// doesn't show), and nothing the redo tells reaches the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedoSign {
    pub run: Option<u64>,
}

/// What the overlay's ➤ knows of the check of the names of a run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum NameCheck {
    /// Its transcript isn't in: the check may ask somebody.
    #[default]
    Open,
    /// Its transcript has words the check asks somebody about.
    Asks,
    /// Nobody is asked.
    Nobody,
}

/// The runs on the board and what the overlay was last told; one per app.
#[derive(Default)]
pub struct SignTold(Mutex<Board>);

#[derive(Default)]
struct Board {
    /// Every run from its start to its end, in the order begun.
    runs: Vec<Run>,
    /// The run whose profile the overlay was shown last, by its id.
    profile_shown: Option<u64>,
    /// The signs last told; `None` before the first, and again once a run
    /// begins, which the overlay hears in any case.
    told: Option<Signs>,
    /// The id the next run gets.
    next: u64,
}

/// Whose a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The dictation of recording session `session`, held by `holds` of
    /// its flow and paste thread ([`SignTold::hold`]).
    Dictation { session: u64, holds: u32 },
    /// A redo outside a dictation's end ([`SignTold::redo`]).
    Redo,
}

/// One run: what decides its signs, and what was decided of it. Whatever
/// is decided of a run changes that run alone.
#[derive(Clone)]
struct Run {
    id: u64,
    owner: Owner,
    /// The settings of its audio, and whether it is a dictation's; `None`
    /// for a run without audio of its own.
    audio: Option<(AppSettings, bool)>,
    /// The settings of its text.
    text: AppSettings,
    /// Whether it post-processes.
    post_process: bool,
    /// The profile's provider took over from the server.
    fallback: bool,
    /// What its transcript showed of the check of the names.
    name_check: NameCheck,
    /// ➤ said that its check of the names may go: it stays until the
    /// transcript says whether it asks.
    check_told: bool,
    /// The cloud of its audio once its transcript is in, which stays, as
    /// the transcript says who wrote it; `None` before.
    heard: Option<Option<ServerSign>>,
    /// The cloud of its audio as last asked.
    cloud: Option<ServerSign>,
    /// The cloud of the dictation's own transcript where this run took the
    /// place of the dictation's at its end: what of the dictation's audio
    /// went out stays said ([`transcript_in`]).
    earlier: Option<ServerSign>,
    /// The profile the overlay shows with it.
    profile: Option<OverlayProfile>,
}

impl Run {
    fn session(&self) -> Option<u64> {
        match self.owner {
            Owner::Dictation { session, .. } => Some(session),
            Owner::Redo => None,
        }
    }
}

impl Board {
    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn of_session(&mut self, session: u64) -> Option<&mut Run> {
        self.runs
            .iter_mut()
            .find(|run| run.session() == Some(session))
    }

    fn of_id(&mut self, id: u64) -> Option<&mut Run> {
        self.runs.iter_mut().find(|run| run.id == id)
    }
}

impl SignTold {
    fn lock(&self) -> std::sync::MutexGuard<'_, Board> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The dictation of recording session `session` begins its run (it
    /// starts, its profile changes at its end, a redo for the application's
    /// profile takes its place at its end), with `profile`: the run of the
    /// same session before it gives way to it, and the overlay hears the
    /// signs. Where `overlay_shows` is false, the session's run goes and no
    /// other begins. The run's id; `None` without an overlay.
    pub fn begin(
        &self,
        session: u64,
        run: SignRun<'_>,
        overlay_shows: bool,
        profile: Option<&OverlayProfile>,
        port: &dyn SignPort,
    ) -> Option<u64> {
        let mut board = self.lock();
        let before = board
            .runs
            .iter()
            .position(|run| run.session() == Some(session))
            .map(|at| board.runs.remove(at));
        if !overlay_shows {
            if before.is_some() {
                tell(&mut board, port);
            }
            return None;
        }
        let id = board.next_id();
        let holds = match before.as_ref().map(|run| run.owner) {
            Some(Owner::Dictation { holds, .. }) => holds,
            _ => 0,
        };
        let begun = begun(
            before.as_ref(),
            run,
            id,
            Owner::Dictation { session, holds },
            profile.cloned(),
        );
        board.runs.push(begun);
        board.told = None;
        tell(&mut board, port);
        Some(id)
    }

    /// Whether the dictation of `session` has a run on the board.
    pub fn has_run(&self, session: u64) -> bool {
        self.lock().of_session(session).is_some()
    }

    /// A redo begins its own run outside a dictation's end ("Paste Last
    /// Transcript", beside a dictation that runs or with none), with
    /// `profile`, which shows only while no dictation is on the board. Its
    /// id, which [`Self::over`] ends.
    pub fn redo(
        &self,
        run: SignRun<'_>,
        profile: Option<&OverlayProfile>,
        port: &dyn SignPort,
    ) -> u64 {
        let mut board = self.lock();
        let id = board.next_id();
        let begun = begun(None, run, id, Owner::Redo, profile.cloned());
        board.runs.push(begun);
        board.told = None;
        tell(&mut board, port);
        id
    }

    /// The redo's run `id` is over, however it ended.
    pub fn over(&self, id: u64, port: &dyn SignPort) {
        let mut board = self.lock();
        let before = board.runs.len();
        board.runs.retain(|run| run.id != id);
        if board.runs.len() != before {
            tell(&mut board, port);
        }
    }

    /// The flow or the paste thread of the dictation of `session` holds
    /// its run until [`Self::release`].
    pub fn hold(&self, session: u64) {
        if let Some(Run {
            owner: Owner::Dictation { holds, .. },
            ..
        }) = self.lock().of_session(session)
        {
            *holds += 1;
        }
    }

    /// The flow or the paste thread of the dictation of `session` lets go
    /// of its run: once neither holds it, the run is over.
    pub fn release(&self, session: u64, port: &dyn SignPort) {
        let mut board = self.lock();
        let Some(at) = board
            .runs
            .iter()
            .position(|run| run.session() == Some(session))
        else {
            return;
        };
        if let Owner::Dictation { holds, .. } = &mut board.runs[at].owner {
            *holds = holds.saturating_sub(1);
            if *holds == 0 {
                board.runs.remove(at);
                tell(&mut board, port);
            }
        }
    }

    /// No dictation is under way any more (the coordinator's phase went
    /// idle): every dictation's run that nobody holds is over, also one
    /// whose recording was cancelled before a flow held it. A run its flow
    /// or its paste thread still holds stays until they let go of it
    /// ([`Self::release`]): Escape while the text goes in makes the phase
    /// idle at once, but cancels no post-processing or check of the names
    /// that still runs.
    pub fn dictations_over(&self, port: &dyn SignPort) {
        let mut board = self.lock();
        let before = board.runs.len();
        board
            .runs
            .retain(|run| !matches!(run.owner, Owner::Dictation { holds: 0, .. }));
        if board.runs.len() != before {
            tell(&mut board, port);
        }
    }

    /// The end of the dictation of `session` decides whether its text is
    /// post-processed (`post_process`): its ➤ follows.
    pub fn decide_text(&self, session: u64, post_process: bool, port: &dyn SignPort) {
        self.change(
            port,
            |board| board.of_session(session),
            |run| {
                run.post_process = post_process;
            },
        );
    }

    /// The transcript of the dictation of `session` is in, written as
    /// `written` says (what the transcription says a server had to do with
    /// it; `None` without a server), and showed whether the check of the
    /// names asks somebody (`asks`): ➤ for the check goes where it asks
    /// nobody and shows where it does; the cloud is the transcript's from
    /// now on.
    pub fn decide_name_check(
        &self,
        session: u64,
        asks: bool,
        written: Option<&StepServer>,
        port: &dyn SignPort,
    ) {
        self.change(
            port,
            |board| board.of_session(session),
            |run| transcript_in(run, asks, written),
        );
    }

    /// The server didn't post-process the dictation of `session`, and the
    /// profile's provider takes it from this computer now: ➤ names that
    /// provider.
    pub fn fell_back(&self, session: u64, port: &dyn SignPort) {
        self.change(
            port,
            |board| board.of_session(session),
            |run| run.fallback = true,
        );
    }

    /// [`Self::fell_back`] for the redo's run `id`.
    pub fn redo_fell_back(&self, id: u64, port: &dyn SignPort) {
        self.change(port, |board| board.of_id(id), |run| run.fallback = true);
    }

    /// [`Self::decide_name_check`] for the redo's run `id`, which
    /// transcribed the recording again.
    pub fn redo_name_check(
        &self,
        id: u64,
        asks: bool,
        written: Option<&StepServer>,
        port: &dyn SignPort,
    ) {
        self.change(
            port,
            |board| board.of_id(id),
            |run| transcript_in(run, asks, written),
        );
    }

    /// Changes the run `find` finds with `change`, where it is still on the
    /// board, and tells what shows.
    fn change(
        &self,
        port: &dyn SignPort,
        find: impl FnOnce(&mut Board) -> Option<&mut Run>,
        change: impl FnOnce(&mut Run),
    ) {
        let mut board = self.lock();
        let Some(run) = find(&mut board) else {
            return;
        };
        change(run);
        tell(&mut board, port);
    }

    /// Something the signs follow may have changed (one of the tray's
    /// looks): the overlay hears them when they differ from what it was
    /// last told.
    pub fn look(&self, port: &dyn SignPort) {
        let mut board = self.lock();
        tell(&mut board, port);
    }

    /// The speech model of the run begun last; `None` for none or one
    /// without audio.
    pub fn run_model(&self) -> Option<String> {
        self.lock()
            .runs
            .iter()
            .max_by_key(|run| run.id)
            .and_then(|run| run.audio.as_ref())
            .map(|(settings, _)| settings.selected_model.clone())
    }
}

/// The run `run` begun as `id` for `owner` after `before` (the run of the
/// same dictation it takes the place of, if any): a run that leaves its
/// post-processing open keeps what `before` said, and one whose transcript
/// is in has its cloud as it is: the dictation's as its transcript left it,
/// none for a run without audio.
fn begun(
    before: Option<&Run>,
    run: SignRun<'_>,
    id: u64,
    owner: Owner,
    profile: Option<OverlayProfile>,
) -> Run {
    let heard = if !run.transcribed {
        None
    } else {
        match run.audio {
            None => Some(None),
            Some(audio) if audio.dictation => before.map(|before| {
                before
                    .heard
                    .clone()
                    .unwrap_or_else(|| before.cloud.clone().filter(|cloud| !waits(Some(cloud))))
            }),
            Some(_) => None,
        }
    };
    // What of the dictation's audio went out by its own transcript.
    let earlier = before.and_then(|before| {
        before
            .heard
            .clone()
            .flatten()
            .or_else(|| before.earlier.clone())
    });
    Run {
        id,
        owner,
        audio: run
            .audio
            .map(|audio| (audio.settings.clone(), audio.dictation)),
        text: run.text.clone(),
        post_process: run
            .post_process
            .or(before.map(|before| before.post_process))
            .unwrap_or(false),
        fallback: false,
        name_check: if run.transcribed {
            NameCheck::Nobody
        } else {
            NameCheck::Open
        },
        check_told: false,
        heard,
        cloud: None,
        earlier,
        profile,
    }
}

/// `run`'s transcript is in, written as `written` says, and its check of
/// the names asks somebody where `asks`. Where the run's audio is a
/// dictation's, what of it went out before stays said
/// (`server_sign`: "What went out stays said"): a transcript this computer
/// wrote leaves the dictation's cloud that says a part went out, and a
/// redo at the dictation's end that transcribes here again leaves what the
/// dictation's own transcript sent.
fn transcript_in(run: &mut Run, asks: bool, written: Option<&StepServer>) {
    run.name_check = if asks {
        NameCheck::Asks
    } else {
        NameCheck::Nobody
    };
    if run.heard.is_some() {
        return;
    }
    let (settings, dictation) = run
        .audio
        .as_ref()
        .map_or((&run.text, false), |(settings, dictation)| {
            (settings, *dictation)
        });
    let mut cloud = written_cloud(settings, written, run.cloud.as_ref());
    if dictation
        && !matches!(
            cloud,
            Some(ServerSign::DanywhereServer | ServerSign::Server { .. })
        )
    {
        let went_out = run
            .cloud
            .as_ref()
            .filter(|cloud| matches!(cloud, ServerSign::PartlySent { .. }))
            .cloned()
            .or_else(|| run.earlier.as_ref().and_then(partly_sent));
        if let Some(went_out) = went_out {
            cloud = Some(went_out);
        }
    }
    run.heard = Some(cloud);
}

/// The cloud that says a part of the audio went to the server `cloud`
/// names; `None` for one that waits.
fn partly_sent(cloud: &ServerSign) -> Option<ServerSign> {
    match cloud {
        ServerSign::DanywhereServer => Some(ServerSign::PartlySent {
            to: SentTo::DanywhereServer,
        }),
        ServerSign::Server { name } => Some(ServerSign::PartlySent {
            to: SentTo::Server { name: name.clone() },
        }),
        ServerSign::PartlySent { .. } => Some(cloud.clone()),
        ServerSign::Waiting { .. } => None,
    }
}

/// Whether `cloud` says that the recording waits in History.
fn waits(cloud: Option<&ServerSign>) -> bool {
    matches!(cloud, Some(ServerSign::Waiting { .. }))
}

/// The cloud of a transcript with `settings` that is in, by what the
/// transcription says a server had to do with it (`written`): the server
/// where it wrote it, the server some of the audio went to where this
/// computer wrote it, none where none went out. Without a word from the
/// transcription (no audio to run, no server set), the cloud `last` asked,
/// except one that waits: a recording with a transcript waits for nothing.
/// The server's name where the transcription didn't know it is `last`'s.
pub fn written_cloud(
    settings: &AppSettings,
    written: Option<&StepServer>,
    last: Option<&ServerSign>,
) -> Option<ServerSign> {
    let last = last.filter(|cloud| !waits(Some(cloud)));
    let Some(written) = written else {
        return last.cloned();
    };
    let own = crate::dictation_place::own_service(settings);
    let name = || {
        written.name.clone().unwrap_or_else(|| match last {
            Some(ServerSign::Server { name })
            | Some(ServerSign::PartlySent {
                to: SentTo::Server { name },
            }) => name.clone(),
            _ => String::new(),
        })
    };
    if written.part == ServerPart::Ran {
        Some(if own {
            ServerSign::DanywhereServer
        } else {
            ServerSign::Server { name: name() }
        })
    } else if written.sent {
        Some(ServerSign::PartlySent {
            to: if own {
                SentTo::DanywhereServer
            } else {
                SentTo::Server { name: name() }
            },
        })
    } else {
        None
    }
}

/// What a run says now: the cloud of its own audio, the cloud its text is
/// asked with, and where its text goes.
struct RunSays {
    cloud: Option<ServerSign>,
    text_audio: Option<ServerSign>,
    goes: TextGoes,
}

/// What `run` says, as the port says now. A cloud of a run whose
/// transcript is in never hides its ➤.
fn says(run: &mut Run, port: &dyn SignPort) -> RunSays {
    let cloud = match &run.heard {
        Some(cloud) => cloud.clone(),
        None => {
            let now = run
                .audio
                .as_ref()
                .and_then(|(settings, dictation)| port.sign_for(settings, *dictation));
            run.cloud = now.clone();
            now
        }
    };
    let text_audio = if run.heard.is_some() {
        cloud.clone().filter(|cloud| !waits(Some(cloud)))
    } else {
        cloud.clone()
    };
    let without_word_lists = match run.name_check {
        NameCheck::Asks => true,
        NameCheck::Open => run.check_told,
        NameCheck::Nobody => false,
    };
    let mut goes = if run.fallback {
        crate::words_go::fallen_back(&run.text)
    } else {
        port.text_for(
            &run.text,
            run.post_process,
            text_audio.as_ref(),
            without_word_lists,
        )
    };
    if run.name_check == NameCheck::Nobody {
        goes.name_check = None;
    }
    RunSays {
        cloud,
        text_audio,
        goes,
    }
}

/// The order the runs' signs go in: the dictations', newest session first,
/// then the redos' in the order begun.
fn in_order(runs: &[Run]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by_key(|&at| match runs[at].session() {
        Some(session) => (0, u64::MAX - session),
        None => (1, runs[at].id),
    });
    order
}

/// Asks every run's signs now, adds them up and tells the overlay if they
/// changed; where another run's profile shows than before, shows it.
/// Under the lock, so the last one told is always the newest asked.
fn tell(board: &mut Board, port: &dyn SignPort) {
    let order = in_order(&board.runs);
    let Some(&first) = order.first() else {
        // Every run is over: no sign stays.
        if board
            .told
            .as_ref()
            .is_some_and(|told| *told != Signs::default())
            && port.tell(&Signs::default())
        {
            board.told = Some(Signs::default());
        }
        return;
    };
    // The newest dictation's profile, else the newest redo's.
    let profile_run = if board.runs[first].session().is_some() {
        first
    } else {
        *order.last().unwrap_or(&first)
    };
    let said: Vec<(usize, RunSays)> = order
        .iter()
        .map(|&at| (at, says(&mut board.runs[at], port)))
        .collect();
    // The cloud: the first run's whose audio goes out, else the first that
    // waits.
    let cloud_of = said
        .iter()
        .find(|(_, says)| says.cloud.is_some() && !waits(says.cloud.as_ref()))
        .or_else(|| said.iter().find(|(_, says)| says.cloud.is_some()))
        .map(|(at, _)| *at);
    let server = cloud_of.and_then(|at| {
        said.iter()
            .find(|(of, _)| *of == at)
            .and_then(|(_, says)| says.cloud.clone())
    });
    let mut sent: Vec<(usize, SentText)> = Vec::new();
    let mut with_audio = None;
    let mut along = None;
    for (at, says) in &said {
        let fallback = board.runs[*at].fallback;
        let mut sign = crate::words_go::text_sign(&says.goes, says.text_audio.as_ref(), fallback);
        if sign.with_audio.is_some() {
            if cloud_of == Some(*at) {
                with_audio = sign.with_audio;
            } else {
                // Its text goes to the server its audio went to, but the
                // cloud shows another run's: ➤ names that server.
                sign = crate::words_go::text_sign(&says.goes, None, fallback);
            }
        }
        if *at == profile_run {
            along = sign.along.clone();
        }
        if let Some(text) = sign.sent {
            sent.push((*at, text));
        }
    }
    let mut named: Vec<SentText> = Vec::new();
    for (_, text) in &sent {
        if !named
            .iter()
            .any(|shown| shown.receiver.to == text.receiver.to)
        {
            named.push(text.clone());
        }
    }
    let mut named = named.into_iter();
    let signs = Signs {
        server,
        text: TextSign {
            sent: named.next(),
            with_audio,
            along,
            others: named.collect(),
        },
    };
    let profile_id = board.runs[profile_run].id;
    if board.profile_shown != Some(profile_id) {
        port.show_profile(board.runs[profile_run].profile.as_ref());
        board.profile_shown = Some(profile_id);
    }
    if board.told.as_ref() == Some(&signs) {
        return;
    }
    if port.tell(&signs) {
        for (at, text) in &sent {
            if text.purpose == crate::words_go::Purpose::NameCheck {
                board.runs[*at].check_told = true;
            }
        }
        board.told = Some(signs);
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
    use crate::app_profiles::OverlayProfile;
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
        profiles: Mutex<Vec<Option<OverlayProfile>>>,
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

        /// Every profile shown with a change of the run that shows, in
        /// order.
        pub fn profiles(&self) -> Vec<Option<OverlayProfile>> {
            self.profiles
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
                    files_idle: false,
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
            without_word_lists: bool,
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
                    .unwrap_or_else(PoisonError::into_inner)
                    && !without_word_lists,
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

        fn show_profile(&self, profile: Option<&OverlayProfile>) {
            self.profiles
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(profile.cloned());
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
        told.begin(
            1,
            SignRun::dictation(&here(), Some(false)),
            true,
            None,
            &board,
        );
        told.begin(
            1,
            SignRun::dictation(&on_server(), Some(false)),
            true,
            None,
            &board,
        );
        assert_eq!(board.told(), vec![None, cloud()]);
        told.begin(
            1,
            SignRun::dictation(&here(), Some(false)),
            true,
            None,
            &board,
        );
        assert_eq!(board.shown(), Some(None));
    }

    #[test]
    fn server_sign_told_says_nothing_for_a_run_without_audio() {
        let board = board();
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&on_server(), Some(false)),
            true,
            None,
            &board,
        );
        let settings = on_server();
        told.begin(
            1,
            SignRun {
                audio: None,
                text: &settings,
                post_process: Some(false),
                transcribed: false,
            },
            true,
            None,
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
        told.begin(
            1,
            SignRun::dictation(&on_server(), Some(false)),
            true,
            None,
            &board,
        );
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
        told.begin(
            1,
            SignRun::dictation(&on_server(), Some(false)),
            false,
            None,
            &board,
        );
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
            1,
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            None,
            &board,
        );
        assert!(checks(&board), "{:?}", board.signs());
        told.decide_name_check(1, false, None, &board);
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
            1,
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            None,
            &board,
        );
        assert!(checks(&board), "{:?}", board.signs());
    }

    #[test]
    fn server_sign_told_keeps_the_names_check_where_it_asks() {
        let board = SignBoard::default();
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&checked_by_openai(), Some(false)),
            true,
            None,
            &board,
        );
        told.decide_name_check(1, true, None, &board);
        assert!(checks(&board), "{:?}", board.signs());
        assert_eq!(board.signs().len(), 1);
    }

    /// Whisper, whose files are here, on a DanyWhere server of one's own:
    /// the server gives it no word lists, so ➤ says the check may go out.
    fn whisper_on_a_danywhere_server() -> (AppSettings, SignBoard) {
        let whisper = crate::catalog::app_model_id("whisper-small")
            .expect("a model of the catalog")
            .to_string();
        let mut settings = checked_by_openai();
        settings.server_kind = ServerKind::Danywhere;
        settings.server_address = "wss://studio.example:8443".to_string();
        settings.server_enabled = true;
        settings.selected_model = whisper.clone();
        let board = SignBoard::default();
        board
            .link
            .connected(vec![offered("whisper-small", false, true)]);
        board.files_here(&whisper);
        board.model_takes_vocabulary(true);
        board.held_by(crate::server_sign::Holder::Server {
            model_id: whisper,
            name: Some(SERVER_NAME.to_string()),
            runs_here: true,
        });
        (settings, board)
    }

    /// The server fails the run: this computer goes on with the server's
    /// setup, without the word lists (`TranscriptionManager`'s batch), and
    /// the check asks the provider. ➤ for the check stays, and the
    /// transcript's word that the check asks keeps it.
    #[test]
    fn server_sign_told_keeps_the_names_check_when_the_server_fails_the_run() {
        let (settings, board) = whisper_on_a_danywhere_server();
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&settings, Some(false)),
            true,
            None,
            &board,
        );
        assert!(checks(&board), "{:?}", board.signs());
        // This computer takes the model back; the audio went out.
        board.held_by(crate::server_sign::Holder::Here {
            model_id: settings.selected_model.clone(),
        });
        board.audio_sent(Some(crate::server_sign::AudioSent {
            name: Some(SERVER_NAME.to_string()),
        }));
        told.look(&board);
        assert!(checks(&board), "after the failed run: {:?}", board.signs());
        told.decide_name_check(1, true, Some(&written(ServerPart::Failed)), &board);
        assert!(checks(&board), "after the transcript: {:?}", board.signs());
    }

    /// Where ➤ for the check doesn't show while the dictation runs (a
    /// model that takes the word lists here, after audio went out), the
    /// transcript's word that the check asks somebody brings it.
    #[test]
    fn server_sign_told_shows_the_names_check_once_the_transcript_says_it_asks() {
        let (settings, board) = whisper_on_a_danywhere_server();
        board.held_by(crate::server_sign::Holder::Here {
            model_id: settings.selected_model.clone(),
        });
        board.audio_sent(Some(crate::server_sign::AudioSent {
            name: Some(SERVER_NAME.to_string()),
        }));
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&settings, Some(false)),
            true,
            None,
            &board,
        );
        assert!(!checks(&board), "{:?}", board.signs());
        told.decide_name_check(1, true, Some(&written(ServerPart::Failed)), &board);
        assert!(checks(&board), "{:?}", board.signs());
    }

    /// The model lies only on the server, which post-processes too; the
    /// connection breaks once the transcript is in, and the profile's
    /// provider takes the text over from this computer: ➤ names it, and the
    /// cloud doesn't say that the recording waits in History.
    #[test]
    fn server_sign_told_names_the_way_back_after_the_link_broke_behind_the_transcript() {
        let mut settings = on_server();
        settings.post_process_providers =
            crate::settings::get_default_settings().post_process_providers;
        settings.post_process_provider_id = "openai".to_string();
        settings
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        settings
            .post_process_api_keys
            .insert("openai".to_string(), "sk-test".to_string());
        settings.server_post_processing = crate::post_process_place::ServerPostProcessing::Model {
            id: "gemma-4-26b".to_string(),
        };
        settings.server_post_processing_fallback =
            crate::post_process_place::ServerFallback::ProfileProvider;
        let board = board();
        board.held_by(crate::server_sign::Holder::Server {
            model_id: settings.selected_model.clone(),
            name: Some(SERVER_NAME.to_string()),
            runs_here: false,
        });
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&settings, Some(true)),
            true,
            None,
            &board,
        );
        assert_eq!(board.shown(), Some(cloud()));
        board.audio_sent(Some(crate::server_sign::AudioSent {
            name: Some(SERVER_NAME.to_string()),
        }));
        // The transcript is in; then the link breaks.
        told.decide_name_check(1, false, Some(&written(ServerPart::Ran)), &board);
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        told.look(&board);
        told.fell_back(1, &board);
        let signs = board.signs().last().cloned().expect("told");
        assert!(
            !matches!(signs.server, Some(ServerSign::Waiting { .. })),
            "{signs:?}"
        );
        let Some(sent) = signs.text.sent else {
            panic!("no ➤: {signs:?}");
        };
        assert!(sent.fallback, "{sent:?}");
        assert!(
            matches!(&sent.receiver.to, crate::words_go::Recipient::Provider { id, .. } if id == "openai"),
            "{sent:?}"
        );
    }

    /// Settings that post-process with OpenAI from this computer.
    fn to_openai(mut settings: AppSettings) -> AppSettings {
        settings.post_process_providers =
            crate::settings::get_default_settings().post_process_providers;
        settings.post_process_provider_id = "openai".to_string();
        settings
            .post_process_models
            .insert("openai".to_string(), "gpt-5-mini".to_string());
        settings
            .post_process_api_keys
            .insert("openai".to_string(), "sk-test".to_string());
        settings
    }

    fn names_openai(board: &SignBoard) -> bool {
        board
            .text_shown()
            .and_then(|text| text.sent)
            .is_some_and(|sent| {
                matches!(&sent.receiver.to, crate::words_go::Recipient::Provider { id, .. } if id == "openai")
            })
    }

    /// "Unload Model: Immediately": nobody holds the model any more when
    /// the transcript is in. The server refused the piece, and this
    /// computer wrote the text, so the check asks OpenAI: the cloud says
    /// what the transcript says, and ➤ names OpenAI.
    #[test]
    fn server_sign_told_takes_the_cloud_from_whoever_wrote_the_transcript() {
        let (settings, board) = whisper_on_a_danywhere_server();
        board.offers(Some(crate::word_list_check::testing::service_offer(true)));
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&settings, Some(false)),
            true,
            None,
            &board,
        );
        board.audio_sent(Some(crate::server_sign::AudioSent {
            name: Some(SERVER_NAME.to_string()),
        }));
        board.held_by(crate::server_sign::Holder::Nobody);
        told.decide_name_check(1, true, Some(&written(ServerPart::Failed)), &board);
        assert!(
            matches!(board.shown(), Some(Some(ServerSign::PartlySent { .. }))),
            "{:?}",
            board.signs()
        );
        assert!(checks(&board), "{:?}", board.signs());
        assert!(names_openai(&board), "{:?}", board.signs());
    }

    /// The server wrote the transcript; the link breaks before the check is
    /// decided, and the tray looks meanwhile: the recording doesn't wait in
    /// History, and its text goes to OpenAI.
    #[test]
    fn server_sign_told_keeps_the_written_cloud_when_the_link_broke_before_the_check() {
        let settings = to_openai(on_server());
        let board = board();
        board.held_by(crate::server_sign::Holder::Server {
            model_id: settings.selected_model.clone(),
            name: Some(SERVER_NAME.to_string()),
            runs_here: false,
        });
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&settings, Some(true)),
            true,
            None,
            &board,
        );
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        told.look(&board);
        told.decide_name_check(1, false, Some(&written(ServerPart::Ran)), &board);
        assert_eq!(board.shown(), Some(cloud()), "{:?}", board.signs());
        assert!(names_openai(&board), "{:?}", board.signs());
    }

    fn profile(name: &str) -> OverlayProfile {
        OverlayProfile {
            name: name.to_string(),
            mode: crate::app_profiles::ProfileMode::Auto,
        }
    }

    /// Settings that post-process with Anthropic from this computer.
    fn to_anthropic(settings: AppSettings) -> AppSettings {
        let mut settings = to_openai(settings);
        settings.post_process_provider_id = "anthropic".to_string();
        settings
            .post_process_api_keys
            .insert("anthropic".to_string(), "sk-test".to_string());
        settings
            .post_process_models
            .insert("anthropic".to_string(), "claude-haiku-5-5".to_string());
        settings
    }

    /// A redo's run that only post-processes again with `settings`.
    fn post_processes(settings: &AppSettings) -> SignRun<'_> {
        SignRun {
            audio: None,
            text: settings,
            post_process: Some(true),
            transcribed: true,
        }
    }

    /// The providers ➤ names, first and then the others, by their ids.
    fn named(board: &SignBoard) -> Vec<String> {
        let Some(text) = board.text_shown() else {
            return Vec::new();
        };
        text.sent
            .iter()
            .chain(text.others.iter())
            .map(|sent| match &sent.receiver.to {
                crate::words_go::Recipient::Provider { id, .. } => id.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// A dictation whose text goes to Anthropic and a redo beside it whose
    /// text goes to OpenAI: ➤ names both, the dictation's first, and the
    /// profile stays the dictation's; once the redo is over, the
    /// dictation's alone.
    #[test]
    fn server_sign_told_adds_up_a_dictation_and_a_redo_beside_it() {
        let board = board();
        let told = SignTold::default();
        let dictation = to_anthropic(here());
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(true)),
            true,
            Some(&profile("Default")),
            &board,
        );
        assert_eq!(named(&board), ["anthropic"]);
        let redo_settings = to_openai(here());
        let redo = told.redo(
            post_processes(&redo_settings),
            Some(&profile("Mail")),
            &board,
        );
        assert_eq!(
            named(&board),
            ["anthropic", "openai"],
            "{:?}",
            board.signs()
        );
        assert_eq!(board.profiles(), vec![Some(profile("Default"))]);
        told.over(redo, &board);
        assert_eq!(named(&board), ["anthropic"], "{:?}", board.signs());
        assert_eq!(board.profiles(), vec![Some(profile("Default"))]);
    }

    /// Two runs whose text goes to the same provider: its name once.
    #[test]
    fn server_sign_told_names_each_receiver_once() {
        let board = board();
        let told = SignTold::default();
        let settings = to_openai(here());
        told.begin(
            1,
            SignRun::dictation(&settings, Some(true)),
            true,
            None,
            &board,
        );
        told.redo(post_processes(&settings), None, &board);
        told.redo(post_processes(&settings), None, &board);
        assert_eq!(named(&board), ["openai"], "{:?}", board.signs());
    }

    /// The dictation's end decided that its text stays here (also right as
    /// a tapped recording begins); a redo beside it sends its text to
    /// OpenAI: ➤ names OpenAI, the profile stays the dictation's.
    #[test]
    fn server_sign_told_names_a_redo_beside_a_dictation_whose_text_stays_here() {
        let board = board();
        let told = SignTold::default();
        let dictation = here();
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(false)),
            true,
            Some(&profile("Default")),
            &board,
        );
        told.decide_text(1, false, &board);
        assert_eq!(named(&board), Vec::<String>::new());
        let redo_settings = to_openai(here());
        told.redo(
            post_processes(&redo_settings),
            Some(&profile("Mail")),
            &board,
        );
        assert_eq!(named(&board), ["openai"], "{:?}", board.signs());
        assert_eq!(board.profiles(), vec![Some(profile("Default"))]);
    }

    /// A redo outside a dictation runs; a dictation begins meanwhile, and
    /// another redo after it: none of them takes another off the board, and
    /// the profile is the dictation's while it is there.
    #[test]
    fn server_sign_told_keeps_every_redo_when_a_dictation_begins() {
        let board = board();
        let told = SignTold::default();
        let mail = to_openai(here());
        let first = told.redo(post_processes(&mail), Some(&profile("Mail")), &board);
        assert_eq!(board.profiles(), vec![Some(profile("Mail"))]);
        let dictation = to_anthropic(here());
        told.begin(
            2,
            SignRun::dictation(&dictation, Some(true)),
            true,
            Some(&profile("Default")),
            &board,
        );
        assert_eq!(
            named(&board),
            ["anthropic", "openai"],
            "{:?}",
            board.signs()
        );
        assert_eq!(
            board.profiles(),
            vec![Some(profile("Mail")), Some(profile("Default"))]
        );
        let notes = here();
        let second = told.redo(post_processes(&notes), Some(&profile("Notes")), &board);
        assert_eq!(
            named(&board),
            ["anthropic", "openai"],
            "{:?}",
            board.signs()
        );
        told.over(first, &board);
        assert_eq!(named(&board), ["anthropic"], "{:?}", board.signs());
        told.over(second, &board);
        assert_eq!(
            board.profiles(),
            vec![Some(profile("Mail")), Some(profile("Default"))]
        );
    }

    /// A dictation is over (its flow and its paste thread let go) while a
    /// redo still sends: ➤ names the redo's provider alone, with its
    /// profile; once the redo is over too, no sign stays.
    #[test]
    fn server_sign_told_shows_nothing_once_every_run_is_over() {
        let board = board();
        let told = SignTold::default();
        let dictation = to_anthropic(here());
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(true)),
            true,
            Some(&profile("Default")),
            &board,
        );
        told.hold(1);
        told.hold(1);
        let mail = to_openai(here());
        let redo = told.redo(post_processes(&mail), Some(&profile("Mail")), &board);
        told.release(1, &board);
        assert_eq!(named(&board), ["anthropic", "openai"], "one still holds it");
        told.release(1, &board);
        assert_eq!(named(&board), ["openai"], "{:?}", board.signs());
        assert_eq!(
            board.profiles(),
            vec![Some(profile("Default")), Some(profile("Mail"))]
        );
        told.over(redo, &board);
        assert_eq!(board.signs().last(), Some(&Signs::default()));
        // The tray's looks bring nothing back.
        let count = board.signs().len();
        told.look(&board);
        assert_eq!(board.signs().len(), count);
    }

    /// A recording cancelled before its flow held it: once no dictation is
    /// under way, its run is over; a redo's stays.
    #[test]
    fn server_sign_told_ends_every_dictation_once_none_is_under_way() {
        let board = board();
        let told = SignTold::default();
        let dictation = to_anthropic(here());
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(true)),
            true,
            None,
            &board,
        );
        let mail = to_openai(here());
        told.redo(post_processes(&mail), None, &board);
        told.dictations_over(&board);
        assert_eq!(named(&board), ["openai"], "{:?}", board.signs());
        assert!(!told.has_run(1));
    }

    /// Escape while the text goes in: the coordinator's phase goes idle at
    /// once, but the paste thread still holds the dictation's run, and a
    /// post-processing or a check of the names it runs isn't cancelled:
    /// ➤ stays until the run is let go of.
    #[test]
    fn server_sign_told_keeps_a_held_dictation_when_none_is_under_way() {
        let board = board();
        let told = SignTold::default();
        let dictation = to_anthropic(here());
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(true)),
            true,
            None,
            &board,
        );
        told.hold(1);
        told.dictations_over(&board);
        assert_eq!(named(&board), ["anthropic"], "{:?}", board.signs());
        assert!(told.has_run(1));
        told.release(1, &board);
        assert_eq!(board.signs().last(), Some(&Signs::default()));
        assert!(!told.has_run(1));
    }

    /// The dictation's recording waits in History (its model only on the
    /// server, which can't be reached); a redo beside it sends its text to
    /// OpenAI: the crossed-out cloud is the dictation's, and ➤ names
    /// OpenAI. A redo whose own audio goes to the server brings the cloud.
    #[test]
    fn server_sign_told_lets_a_waiting_cloud_hide_no_other_run() {
        let board = board();
        board.held_by(crate::server_sign::Holder::Server {
            model_id: on_server().selected_model,
            name: Some(SERVER_NAME.to_string()),
            runs_here: false,
        });
        let told = SignTold::default();
        let dictation = to_openai(on_server());
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(false)),
            true,
            None,
            &board,
        );
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        told.look(&board);
        assert!(
            matches!(board.shown(), Some(Some(ServerSign::Waiting { .. }))),
            "{:?}",
            board.signs()
        );
        let mail = to_openai(here());
        told.redo(post_processes(&mail), None, &board);
        assert!(
            matches!(board.shown(), Some(Some(ServerSign::Waiting { .. }))),
            "{:?}",
            board.signs()
        );
        assert_eq!(named(&board), ["openai"], "{:?}", board.signs());
        // The link is back; a redo transcribes on the server.
        board.link.connected(vec![offered(TEXT, false, true)]);
        let notes = on_server();
        told.redo(
            SignRun {
                audio: Some(RunAudio {
                    settings: &notes,
                    dictation: false,
                }),
                text: &notes,
                post_process: Some(false),
                transcribed: false,
            },
            None,
            &board,
        );
        assert_eq!(board.shown(), Some(cloud()), "{:?}", board.signs());
    }

    /// A dictation transcribed here; a redo beside it transcribes on the
    /// server: the cloud is there.
    #[test]
    fn server_sign_told_shows_the_cloud_of_any_run() {
        let board = board();
        let told = SignTold::default();
        told.begin(
            1,
            SignRun::dictation(&here(), Some(false)),
            true,
            None,
            &board,
        );
        assert_eq!(board.shown(), Some(None));
        let notes = on_server();
        let redo = told.redo(
            SignRun {
                audio: Some(RunAudio {
                    settings: &notes,
                    dictation: false,
                }),
                text: &notes,
                post_process: Some(false),
                transcribed: false,
            },
            None,
            &board,
        );
        assert_eq!(board.shown(), Some(cloud()), "{:?}", board.signs());
        told.over(redo, &board);
        assert_eq!(board.shown(), Some(None));
    }

    /// What is decided of a run changes it alone: the way back of an older
    /// dictation, still on the board beside a newer one, and of one of two
    /// redos.
    #[test]
    fn server_sign_told_changes_only_the_run_it_is_told_of() {
        let mut settings = to_openai(on_server());
        settings.server_post_processing = crate::post_process_place::ServerPostProcessing::Model {
            id: "gemma-4-26b".to_string(),
        };
        settings.server_post_processing_fallback =
            crate::post_process_place::ServerFallback::ProfileProvider;
        let board = board();
        let told = SignTold::default();
        let first = told.redo(post_processes(&settings), None, &board);
        let second = told.redo(post_processes(&settings), None, &board);
        let fell_back = |board: &SignBoard| {
            board
                .text_shown()
                .map(|text| {
                    text.sent
                        .iter()
                        .chain(text.others.iter())
                        .filter(|sent| sent.fallback)
                        .count()
                })
                .unwrap_or(0)
        };
        assert_eq!(fell_back(&board), 0, "{:?}", board.signs());
        told.redo_fell_back(first, &board);
        assert_eq!(fell_back(&board), 1, "{:?}", board.signs());
        told.over(first, &board);
        assert_eq!(fell_back(&board), 0, "{:?}", board.signs());
        told.over(second, &board);
        told.begin(
            1,
            SignRun::dictation(&settings, Some(true)),
            true,
            None,
            &board,
        );
        told.begin(
            2,
            SignRun::dictation(&settings, Some(true)),
            true,
            None,
            &board,
        );
        told.fell_back(1, &board);
        assert_eq!(fell_back(&board), 1, "{:?}", board.signs());
        told.release(1, &board);
        told.dictations_over(&board);
        assert_eq!(board.signs().last(), Some(&Signs::default()));
    }

    /// The dictation's transcript came from the server; a redo at its end
    /// transcribes it again on this computer: what of the dictation's
    /// audio went out stays said, as a part sent.
    #[test]
    fn server_sign_told_keeps_what_went_out_when_a_redo_at_the_end_transcribes_here() {
        let board = board();
        board.held_by(crate::server_sign::Holder::Server {
            model_id: on_server().selected_model,
            name: Some(SERVER_NAME.to_string()),
            runs_here: false,
        });
        let told = SignTold::default();
        let dictation = on_server();
        told.begin(
            1,
            SignRun::dictation(&dictation, Some(false)),
            true,
            None,
            &board,
        );
        told.decide_name_check(1, false, Some(&written(ServerPart::Ran)), &board);
        assert_eq!(board.shown(), Some(cloud()));
        let mail = here();
        let run = told
            .begin(
                1,
                SignRun {
                    audio: Some(RunAudio {
                        settings: &mail,
                        dictation: true,
                    }),
                    text: &mail,
                    post_process: Some(false),
                    transcribed: false,
                },
                true,
                None,
                &board,
            )
            .expect("shown");
        board.held_by(crate::server_sign::Holder::Here {
            model_id: mail.selected_model.clone(),
        });
        let here_written = StepServer {
            name: None,
            part: ServerPart::NotOffered,
            sent: false,
            with_key: false,
            unsure: false,
        };
        told.redo_name_check(run, false, Some(&here_written), &board);
        assert!(
            matches!(board.shown(), Some(Some(ServerSign::PartlySent { .. }))),
            "{:?}",
            board.signs()
        );
    }

    /// A redo's run whose transcript is in keeps the cloud its transcript
    /// says: a link that breaks after it doesn't make its text wait, and ➤
    /// names whom it goes to.
    #[test]
    fn server_sign_told_keeps_a_redos_cloud_once_its_transcript_is_in() {
        let settings = to_openai(on_server());
        let board = board();
        let told = SignTold::default();
        let run = told.redo(
            SignRun {
                audio: Some(RunAudio {
                    settings: &settings,
                    dictation: false,
                }),
                text: &settings,
                post_process: Some(true),
                transcribed: false,
            },
            None,
            &board,
        );
        told.redo_name_check(run, false, Some(&written(ServerPart::Ran)), &board);
        board
            .link
            .down_for(crate::speech_server::ServerDown::Unreachable);
        told.look(&board);
        assert_eq!(board.shown(), Some(cloud()), "{:?}", board.signs());
        assert!(names_openai(&board), "{:?}", board.signs());
        // A run that is no longer there hears nothing.
        told.over(run, &board);
        let before = board.signs();
        told.redo_fell_back(run, &board);
        assert_eq!(board.signs(), before);
    }

    /// What the transcription says of a transcript the server had `part`
    /// in, whose audio reached it.
    fn written(part: ServerPart) -> StepServer {
        StepServer {
            name: Some(SERVER_NAME.to_string()),
            part,
            sent: true,
            with_key: false,
            unsure: false,
        }
    }
}
