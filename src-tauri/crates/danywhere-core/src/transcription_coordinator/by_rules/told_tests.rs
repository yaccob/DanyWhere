//! What the app is told beside the recordings it starts, cuts and ends: the
//! phases, on which the overlay, the tray's sign and the sounds go, "Insert",
//! what may go to a server, the hints and the state's name. Each word with
//! its moment, from the coordinator and from the run by the rules, held
//! against each other for every sequence of `by_rules/tests.rs`.

use std::sync::Arc;

use super::super::today::HOLD_MS;
use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::{CircleChange, Followed, Kept};

/// One thing the app is told or asked to do ([`EffectRunner`]).
#[derive(Debug, Clone)]
#[allow(dead_code)] // Read through `Debug` ([`Word::said`]).
pub(in super::super) enum Word {
    /// A recording starts, is cut, ends: what [`Desk::did`] says.
    Does(String),
    Phase(RecordingPhase),
    Changed(DictationPhase, DictationPhase),
    Tapped(String),
    HeldTooShort(String, bool),
    StartHeld(String),
    RecordingCancelled,
    /// The number, the binding and whether before a start or an end.
    Offered(Option<u32>, String, bool),
    HoldBack(bool),
    MayGo,
    KeyHolds(String),
    KeyLetGo,
    Followed(Option<Followed>),
    /// The state shown of the workflow whose keys apply, and why it changed.
    Stands(u32, Option<CircleChange>),
    Panicked,
    /// What [`PhaseBoard::end_if_let_go`] answers, where it is something else
    /// than at the last thing a hand did.
    IfLetGo(Option<EndChoice>),
}

/// Which of them, for the counts.
pub(in super::super) type Kind = &'static str;

/// Those a recorder can leave out, so that a test sees each one missed.
const KINDS: [Kind; 14] = [
    "phase",
    "phase_changed",
    "tapped",
    "held_too_short",
    "start_held",
    "recording_cancelled",
    "insert_offered",
    "hold_back_server_audio",
    "server_audio_may_go",
    "instruction_key_holds",
    "instruction_key_let_go",
    "workflow_followed",
    "stands",
    "end_if_let_go",
];

impl Word {
    fn kind(&self) -> Kind {
        match self {
            Self::Does(_) => "does",
            Self::Phase(_) => "phase",
            Self::Changed(..) => "phase_changed",
            Self::Tapped(_) => "tapped",
            Self::HeldTooShort(..) => "held_too_short",
            Self::StartHeld(_) => "start_held",
            Self::RecordingCancelled => "recording_cancelled",
            Self::Offered(..) => "insert_offered",
            Self::HoldBack(_) => "hold_back_server_audio",
            Self::MayGo => "server_audio_may_go",
            Self::KeyHolds(_) => "instruction_key_holds",
            Self::KeyLetGo => "instruction_key_let_go",
            Self::Followed(_) => "workflow_followed",
            Self::Stands(..) => "stands",
            Self::Panicked => "panicked",
            Self::IfLetGo(_) => "end_if_let_go",
        }
    }

    /// For a person to read: a workflow by its layer alone.
    fn said(&self) -> String {
        match self {
            Self::Does(what) => what.clone(),
            Self::Followed(None) => "follows none".to_string(),
            Self::Followed(Some(followed)) => format!("follows that of {}", followed.layer),
            word => format!("{word:?}"),
        }
    }
}

impl PartialEq for Word {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            // Two desks may have read the same workflow each for itself.
            (Self::Followed(Some(a)), Self::Followed(Some(b))) => {
                a.layer == b.layer && a.kept.made.workflow == b.kept.made.workflow
            }
            (Self::Followed(a), Self::Followed(b)) => a.is_none() == b.is_none(),
            (a, b) => a.kind() == b.kind() && a.said() == b.said(),
        }
    }
}

/// The words so far, on the desk's clock.
#[derive(Debug, Clone, Default)]
pub(in super::super) struct Told {
    pub now: u64,
    pub words: Vec<(u64, Word)>,
    /// This kind goes unheard, or is heard a moment late: the mistakes a
    /// test puts in.
    deaf_to: Option<Kind>,
    late_with: Option<Kind>,
}

impl App {
    pub(in super::super) fn does(&mut self, what: &str) {
        self.hears(Word::Does(what.to_string()));
    }

    fn hears(&mut self, word: Word) {
        let kind = Some(word.kind());
        if self.told.deaf_to != kind {
            let late = u64::from(self.told.late_with == kind);
            self.told.words.push((self.told.now + late, word));
        }
    }
}

impl Desk {
    /// The end the board says the key that holds would make now.
    fn if_let_go(&self) -> Option<EndChoice> {
        let keys = || {
            let mut app = self.shared.app();
            KeysNow {
                workflow: Some(app.kept()),
                layer: Some(app.layer_name()),
                hold_threshold: Duration::from_millis(HOLD_MS),
            }
        };
        self.board.end_if_let_go(keys, self.at())
    }

    /// The desk with a board nobody else writes on.
    fn on_its_own_board(&self) -> Self {
        let mut desk = self.clone();
        desk.board = desk.board.copy();
        desk.reported.moves_to(desk.board.clone());
        if let Some(control) = &mut desk.control {
            control.moves_to(desk.board.clone());
        }
        desk
    }

    fn words(&self) -> Vec<(u64, Word)> {
        self.shared.app().told.words.clone()
    }
}

/// What the overlay asks for the name of the profile the dictation would end
/// with, at any moment a key holds the recording.
pub(super) fn asks(desk: &mut Desk) {
    let answer = Word::IfLetGo(desk.if_let_go());
    let mut app = desk.shared.app();
    app.told.now = desk.now;
    let kind = answer.kind();
    let mut before = app.told.words.iter().rev();
    let last = before.find(|(_, word)| word.kind() == kind);
    let last = last.map_or(Word::IfLetGo(None), |(_, word)| word.clone());
    if last != answer {
        app.hears(answer);
    }
}

impl Clone for Both {
    fn clone(&self) -> Self {
        Self {
            old: self.old.on_its_own_board(),
            new: self.new.on_its_own_board(),
            known: self.known.clone(),
        }
    }
}

/// Each kind told otherwise: how often, the shortest sequence, and there the
/// first word that isn't the other's.
#[derive(Default)]
pub(super) struct Found {
    kinds: BTreeMap<Kind, (usize, Vec<Does>, String)>,
}

impl Found {
    /// Holds what both apps were told against each other, once whatever waits
    /// came to its end. A kind apart is counted where it first is.
    pub(super) fn hold(&mut self, both: &mut Both, done: &[Does]) {
        let mut last = both.clone();
        last.each(|desk| desk.until(desk.now + 5_000));
        for (kind, how) in apart(&last.old.words(), &last.new.words()) {
            if !both.known.insert(kind) {
                continue;
            }
            let new = || (0, done.to_vec(), how.clone());
            let entry = self.kinds.entry(kind).or_insert_with(new);
            entry.0 += 1;
            if done.len() < entry.1.len() {
                (entry.1, entry.2) = (done.to_vec(), how);
            }
        }
    }

    pub(super) fn total(&self) -> usize {
        self.kinds.values().map(|(times, ..)| times).sum()
    }

    pub(super) fn told(&self) -> String {
        let lines = self.kinds.iter().map(|(kind, (times, shortest, how))| {
            format!("told {times} x {kind}: {how}\n    {shortest:?}")
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// The kinds the two were told otherwise, each with its first difference; the
/// order of all words is looked at only where each kind for itself is alike.
fn apart(old: &[(u64, Word)], new: &[(u64, Word)]) -> Vec<(Kind, String)> {
    let mut apart = Vec::new();
    for kind in ["does", "panicked"].into_iter().chain(KINDS) {
        let of = |words: &[(u64, Word)]| -> Vec<(u64, Word)> {
            let of_it = words.iter().filter(|(_, word)| word.kind() == kind);
            of_it.cloned().collect()
        };
        if let Some(how) = first_apart(&of(old), &of(new)) {
            apart.push((kind, how));
        }
    }
    if apart.is_empty() {
        // The question is the test's own, put after everything.
        let told = |words: &[(u64, Word)]| -> Vec<(u64, Word)> {
            let told = |word: &Word| !matches!(word, Word::IfLetGo(_));
            words
                .iter()
                .filter(|(_, word)| told(word))
                .cloned()
                .collect()
        };
        apart.extend(first_apart(&told(old), &told(new)).map(|how| ("order", how)));
    }
    apart
}

fn first_apart(old: &[(u64, Word)], new: &[(u64, Word)]) -> Option<String> {
    let at = (0..old.len().max(new.len())).find(|&at| old.get(at) != new.get(at))?;
    let said = |word: Option<&(u64, Word)>| {
        word.map_or("nothing".to_string(), |(ms, word)| {
            format!("{} at {ms}", word.said())
        })
    };
    Some(format!(
        "the coordinator {}, the rules {}",
        said(old.get(at)),
        said(new.get(at))
    ))
}

/// The app behind the coordinator's thread.
impl EffectRunner for Shared {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_recording")
    }
    fn start_instruction(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_instruction")
    }
    fn begin_instruction(&mut self, _: &str, _: &str, _: Instant) -> bool {
        self.did("start_instruction".into());
        true
    }
    fn start_secret(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_secret")
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        self.did("reveal_recording".into());
        true
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.did(format!("stop_recording as {end:?}"));
    }
    fn discard(&mut self, _binding_id: &str) {
        self.did("discard_recording".into());
    }
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.did(if cancelling.recording {
            "cancel the recording".into()
        } else {
            "cancel".into()
        });
    }
    fn phase(&mut self, phase: RecordingPhase) {
        self.app().hears(Word::Phase(phase));
    }
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        self.app().hears(Word::Changed(from, to));
        if let Some(shown) = PhaseChange::between(from, to).recording_shown {
            let mut app = self.app();
            app.recording = shown;
            app.sync();
        }
    }
    fn roles(&mut self, binding_id: &str) -> Roles {
        let mut app = self.app();
        let (kept, keys) = (app.kept(), app.keys());
        crate::workflow::roles::roles(&kept, &keys, binding_id)
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        self.breaks_at("workflow");
        Some(self.app().kept())
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.app().layer_name())
    }
    fn workflow_followed(&mut self, followed: Option<Followed>) {
        let mut app = self.app();
        app.hears(Word::Followed(followed.clone()));
        if app.followed != followed {
            app.followed = followed;
            app.sync();
        }
    }
    fn stands(&mut self, standing: &Standing) {
        let mut app = self.app();
        app.standing = standing.clone();
        app.sync();
        let kept: Arc<Kept> = app.kept();
        let shown = Word::Stands(standing.circle_of(&kept), standing.why);
        let mut before = app.told.words.iter().rev();
        let last = before.find(|(_, word)| word.kind() == shown.kind());
        if last.map(|(_, word)| word) != Some(&shown) {
            app.hears(shown);
        }
    }
    fn tapped(&mut self, binding_id: &str) {
        self.app().hears(Word::Tapped(binding_id.to_string()));
    }
    fn held_too_short(&mut self, binding_id: &str, overlay_shows: bool) {
        let word = Word::HeldTooShort(binding_id.to_string(), overlay_shows);
        self.app().hears(word);
    }
    fn start_held(&mut self, binding_id: &str) {
        self.app().hears(Word::StartHeld(binding_id.to_string()));
    }
    fn recording_cancelled(&mut self) {
        self.app().hears(Word::RecordingCancelled);
    }
    fn insert_offered(&mut self, offer: Option<u32>, binding_id: &str, before: bool) {
        let word = Word::Offered(offer, binding_id.to_string(), before);
        self.app().hears(word);
    }
    fn hold_back_server_audio(&mut self, held_back: bool) {
        self.app().hears(Word::HoldBack(held_back));
    }
    fn server_audio_may_go(&mut self) {
        self.app().hears(Word::MayGo);
    }
    fn instruction_key_holds(&mut self, instruction_id: &str) {
        let word = Word::KeyHolds(instruction_id.to_string());
        self.app().hears(word);
    }
    fn instruction_key_let_go(&mut self) {
        self.app().hears(Word::KeyLetGo);
    }
    fn discard_secret(&mut self, binding_id: &str) {
        self.app().does("in secret");
        self.discard(binding_id);
    }
    fn panicked(&mut self) {
        self.app().hears(Word::Panicked);
    }
}

// ---- Every kind is looked at -------------------------------------------------

/// A desk of `platform` with `library`, whose settings `made` makes.
fn desk_of(
    (platform, library): (KeyPlatform, KeyboardImplementation),
    made: impl Fn(AppSettings, KeyPlatform) -> AppSettings,
) -> Desk {
    let settings = made(factory(platform, library), platform);
    Desk::new(&settings, platform, library)
}

const LINUX: (KeyPlatform, KeyboardImplementation) =
    (KeyPlatform::Linux, KeyboardImplementation::HandyKeys);

const NO_END: &str = "ctrl+f6";

/// ⌃F6 begins a recording no key ends.
fn without_an_end(_: &AppSettings, _: KeyPlatform) -> Vec<Edit> {
    vec![doing(
        exit(REST_, On::Press, NO_END, TWO),
        &[Action::StartRecording],
    )]
}

/// Every word a run left out, or said a moment late, is found.
#[test]
fn a_word_left_out_or_late_is_found_whichever_it_is() {
    type Made = Box<dyn Fn(AppSettings, KeyPlatform) -> AppSettings>;
    let setups: Vec<(Made, With)> = vec![
        (Box::new(|settings, _| settings), KEYS_ALONE),
        (
            Box::new(the_user_s),
            With {
                escape: true,
                installs: true,
                ..KEYS_ALONE
            },
        ),
        (Box::new(on_the_defaults(the_example)), KEYS_ALONE),
        (Box::new(on_the_defaults(without_an_end)), KEYS_ALONE),
    ];
    let mistakes: [fn(&mut Told, Kind); 2] = [
        |told, kind| told.deaf_to = Some(kind),
        |told, kind| told.late_with = Some(kind),
    ];
    for kind in KINDS {
        for puts_in in mistakes {
            let found = setups.iter().any(|(made, with)| {
                let desk = desk_of(LINUX, made);
                let both = Both::at(&desk, *with);
                puts_in(&mut both.new.shared.app().told, kind);
                let mut found = Compared::default();
                let (keys, mut done) = (keys_of(&desk), Vec::new());
                go(
                    both,
                    &keys,
                    3,
                    *with,
                    &mut done,
                    &mut Vec::new(),
                    &mut found,
                );
                found.told.kinds.contains_key(kind)
            });
            assert!(found, "{kind} is never looked at");
        }
    }
}

// ---- Three things that are no key --------------------------------------------

/// `done` at both desks, which are told the same; what the coordinator's was.
fn alike(desk: &Desk, done: &[Does]) -> Vec<Word> {
    let with = With {
        busy: true,
        ..KEYS_ALONE
    };
    let mut both = Both::at(desk, with);
    let mut found = Found::default();
    for (at, does) in done.iter().enumerate() {
        both.does(does);
        found.hold(&mut both, &done[..=at]);
    }
    println!("{}", found.told());
    assert_eq!(found.total(), 0, "{done:?}:\n{}", found.told());
    let words = both.old.words().into_iter();
    words.map(|(_, word)| word).collect()
}

fn down(keys: &str) -> Does {
    Does::Press(keys.to_string())
}

fn up(keys: &str) -> Does {
    Does::Release(keys.to_string())
}

fn is_held_off(word: &Word) -> bool {
    matches!(word, Word::StartHeld(_))
}

/// While an update is installed a start key says so at once, and nothing
/// starts; afterwards the same key dictates.
#[test]
fn a_start_an_update_holds_off_is_told_at_once() {
    for (name, desk) in desks(|settings, _| settings) {
        const KEY: &str = "ctrl+space";
        let words = alike(&desk, &[Does::Installs, down(KEY)]);
        assert_eq!(
            words.iter().filter(|word| is_held_off(word)).count(),
            1,
            "{name}"
        );
        let failed = Word::Phase(RecordingPhase::StartFailed);
        assert!(words.contains(&failed), "{name}");
        let again = [
            Does::Installs,
            down(KEY),
            up(KEY),
            Does::Installs,
            down(KEY),
        ];
        let words = alike(&desk, &again);
        assert!(
            words.contains(&Word::Does("start_recording".into())),
            "{name}"
        );
    }
}

/// A key held back is told once it is held, never where it is tapped.
#[test]
fn a_key_held_back_is_told_as_held_off_once_it_is_held() {
    const KEY: &str = "ctrl+return";
    for (name, desk) in desks(the_user_s) {
        let mut played = Both::at(&desk, KEYS_ALONE).old;
        played.press(KEY);
        if !played.did().contains(&"start_secret".to_string()) {
            continue;
        }
        println!("{name}: held back");
        let tapped = alike(&desk, &[Does::Installs, down(KEY), up(KEY)]);
        assert!(!tapped.iter().any(is_held_off), "{name}: {tapped:?}");
        let held = [Does::Installs, down(KEY), Does::Wait, up(KEY)];
        let held = alike(&desk, &held);
        assert_eq!(
            held.iter().filter(|word| is_held_off(word)).count(),
            1,
            "{name}"
        );
    }
}

/// The step at a key panics in the middle of a recording: the microphone is
/// closed, the person is told, Escape is let go of, and the next one begins.
#[test]
fn a_crash_in_a_recording_is_told_and_the_next_dictation_begins() {
    const KEY: &str = "ctrl+space";
    for (name, desk) in desks(|settings, _| settings) {
        let crash = [
            down(KEY),
            up(KEY),
            Does::Breaks,
            down("tab"),
            up("tab"),
            down(KEY),
            up(KEY),
            down(KEY),
            up(KEY),
            Does::Worked,
        ];
        let words = alike(&desk, &crash);
        let at = |of: &Word| words.iter().position(|word| word == of);
        let closed = at(&Word::Does("discard_recording".into())).expect("the microphone closes");
        let told = at(&Word::Panicked).expect("the person is told");
        let lets_go = |word: &Word| {
            let Word::Changed(from, to) = word else {
                return false;
            };
            PhaseChange::between(*from, *to).recording_shown == Some(false)
        };
        let let_go = words.iter().position(lets_go).expect("Escape is let go of");
        assert!(closed < told && told < let_go, "{name}: {words:?}");
        let starts = |word: &&Word| **word == Word::Does("start_recording".into());
        assert_eq!(words[let_go..].iter().filter(starts).count(), 1, "{name}");
    }
}

/// What the tray shows, one sign after the other.
fn signs(words: &[Word]) -> Vec<crate::tray_state::TrayIconState> {
    let changed = words.iter().filter_map(|word| match word {
        Word::Changed(from, to) => PhaseChange::between(*from, *to).tray,
        _ => None,
    });
    changed.collect()
}

/// The second dictation is asked for while the first is worked on, and
/// begins while the first one's text goes in.
#[test]
fn a_second_dictation_shows_over_the_first_one_s_text() {
    use crate::tray_state::TrayIconState::{Idle, Recording, Transcribing};
    const KEY: &str = "ctrl+space";
    let tap = [down(KEY), up(KEY)];
    for (name, desk) in desks(|settings, _| settings) {
        let mut done = [tap.clone(), tap.clone()].concat();
        done.push(Does::PostProcesses);
        done.extend(tap.clone());
        done.push(Does::HandsOver);
        done.push(Does::PutIn);
        done.extend(tap.clone());
        done.push(Does::Worked);
        let words = alike(&desk, &done);
        let shown = [Recording, Transcribing, Recording, Transcribing, Idle];
        assert_eq!(signs(&words), shown, "{name}: {words:?}");
        // The second begins with the text of the first still on its way.
        let mut done = [tap.clone(), tap.clone()].concat();
        done.push(Does::HandsOver);
        done.extend(tap.clone());
        done.push(Does::PutIn);
        done.extend(tap.clone());
        done.push(Does::HandsOver);
        done.push(Does::PutIn);
        let words = alike(&desk, &done);
        assert_eq!(signs(&words), shown, "{name}: {words:?}");
    }
}

/// Two dictations and what is told of them, in every order up to a length.
#[test]
fn the_steps_of_a_dictation_at_work() {
    let with = With {
        escape: true,
        busy: true,
        steps: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(4, with, |settings, _| settings), 0);
}

#[test]
fn starts_an_update_holds_off() {
    let with = With {
        installs: true,
        ..KEYS_ALONE
    };
    assert_eq!(compare(3, with, |settings, _| settings), 0);
    assert_eq!(compare(3, with, the_user_s), 0);
}

/// "Insert" where no key ends the recording.
#[test]
fn a_recording_no_key_ends() {
    assert_eq!(compare(3, KEYS_ALONE, on_the_defaults(without_an_end)), 0);
}

// ---- The state's name --------------------------------------------------------

/// The state's name stands also while the key is down that keeps it: today it
/// does, though `shown` of the rules says "with no key down".
#[test]
fn the_state_a_held_key_keeps_is_shown_while_it_is_down() {
    const KEPT: &str = "ctrl+f9";
    let while_held = on_the_defaults(|settings, platform| {
        let known = known(settings, platform);
        vec![
            exit(REST_, On::Press, KEPT, TWO),
            exit(TWO, On::Release, KEPT, REST_),
            doing(
                exit(TWO, On::Press, "ctrl+f8", THREE),
                &[Action::StartRecording],
            ),
            ending(THREE, "ctrl+f8", TWO, &known.end),
        ]
    });
    for (name, desk) in desks(&while_held) {
        let words = alike(&desk, &[down(KEPT), Does::Wait, up(KEPT)]);
        let shown = words.iter().filter_map(|word| match word {
            Word::Stands(state, _) => Some(*state != REST),
            _ => None,
        });
        let shown: Vec<bool> = shown.collect();
        assert_eq!(shown, [true, false], "{name}: {words:?}");
    }
    assert_eq!(compare(4, KEYS_ALONE, while_held), 0);
}
