//! What the app is told beside the recordings it starts, cuts and ends: the
//! phases, on which the overlay, the tray's sign and the sounds go, "Insert",
//! what may go to a server, the hints and the state's name. Each word with
//! its moment, from the coordinator and from the run by the rules, held
//! against each other for every sequence of `by_rules/tests.rs`.

use std::sync::Arc;

use super::super::side_by_side::today::Told as Key;
use super::super::today::HOLD_MS;
use super::super::workflow_states::app::worked_out;
use super::*;
use crate::key_reports::GRACE_MS;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::testing;
use crate::workflow::complete::whole;
use crate::workflow::edit::Target;
use crate::workflow::{CircleChange, Followed, Kept, Workflow};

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
const KINDS: [Kind; 12] = [
    "phase",
    "phase_changed",
    "tapped",
    "held_too_short",
    "start_held",
    "recording_cancelled",
    "insert_offered",
    "hold_back_server_audio",
    "server_audio_may_go",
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
            Self::Followed(_) => "workflow_followed",
            Self::Stands(..) => "stands",
            Self::Panicked => "panicked",
            Self::IfLetGo(_) => "end_if_let_go",
        }
    }

    /// Told where a key went up and nothing was carried out for it.
    fn tells_of_a_release(&self) -> bool {
        match self {
            Self::Phase(phase) => *phase == RecordingPhase::Locked,
            Self::Changed(from, to) => !from.locked() && to.locked(),
            Self::Offered(_, _, before) => !before,
            Self::Tapped(_) | Self::Stands(..) => true,
            _ => false,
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

/// `workflow` without what completing it for the rules made, as the
/// coordinator reads the same file.
fn as_drawn(workflow: &Workflow) -> Workflow {
    worked_out(false, || whole(workflow))
}

impl PartialEq for Word {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            // Two desks may have read the same workflow each for itself, and
            // the coordinator's has no states that only wait for a release.
            (Self::Followed(Some(a)), Self::Followed(Some(b))) => {
                let (one, other) = (&a.kept.made.workflow, &b.kept.made.workflow);
                a.layer == b.layer && (one == other || as_drawn(one) == as_drawn(other))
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
}

impl App {
    pub(in super::super) fn does(&mut self, what: &str) {
        self.hears(Word::Does(what.to_string()));
    }

    fn hears(&mut self, word: Word) {
        self.told.words.push((self.told.now, word));
    }
}

/// The key that holds a recording keeps the keys it began with, where it means
/// nothing in the profile in front (`app_ports::held_key`).
impl App {
    fn key(&self, says: fn(String, Arc<ProfileValues>, String) -> Key, of: &str) -> Key {
        let values = Arc::new(ProfileValues::from_settings(&self.keys()));
        says(of.to_string(), values, self.layer_name())
    }

    fn hears_of(&mut self, key: Key) {
        if self.holds.hears(key) {
            self.follow_keys();
        }
    }

    fn lets_go(&mut self) {
        if self.holds.let_go() {
            self.follow_keys();
        }
    }

    /// One pass of the shortcuts, for the keys that apply now.
    pub(in super::super) fn follow_keys(&mut self) {
        let mut profiles = self.settings.profiles.iter();
        let own = self.front.as_ref();
        let own = own.and_then(|id| profiles.find(|one| one.id == *id));
        let applies = crate::app_profiles::with_values(&self.settings, own.map(|one| &one.values));
        let default = || DEFAULT_PROFILE_ID.to_string();
        let front = self.front.clone().unwrap_or_else(default);
        let key = &self.holds.key;
        let layer = worked_out(self.by_rules, || key.keys_layer(&applies, front));
        self.layer = (layer != DEFAULT_PROFILE_ID).then_some(layer);
        self.sync();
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
        let end = self.board.end_if_let_go(keys, self.at());
        end.map(|(end, _)| end)
    }

    /// The desk with a board nobody else writes on.
    pub(super) fn on_its_own_board(&self) -> Self {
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

    /// Whether what was heard last dropped a secret recording and began another.
    pub(super) fn begins_over_a_tap(&self) -> bool {
        let words = self.words();
        let mut did = words.iter().rev().filter_map(|(at, word)| match word {
            Word::Does(what) if *at == self.now => Some(what),
            _ => None,
        });
        did.next().is_some_and(|did| did.starts_with("start_"))
            && did.next().is_some_and(|did| did == "discard_recording")
    }
}

/// The coordinator's `words` without its rest between a secret recording and the one
/// the next key begins, which is no time at all: it hears that the first key was a
/// tap before it hears the press that made it one. By the rules that press counts
/// first (`shortcut::handy_keys::made_it_a_tap`), so one recording follows the other
/// in the workflow they share. Nothing in the app waits for that rest: a secret
/// recording shows nothing, holds up no update's news and drops its own key's hold.
fn without_the_rest_between(mut words: Vec<(u64, Word)>) -> Vec<(u64, Word)> {
    let mut from = 0;
    while let Some(found) = words[from..].iter().position(|(_, word)| {
        matches!(
            word,
            Word::Changed(
                DictationPhase::Recording { shown: false, .. },
                DictationPhase::Idle
            )
        )
    }) {
        let rests = from + found;
        from = rests + 1;
        let now = words[rests].0;
        let next = |of: fn(&Word) -> bool, after: usize| {
            let mut words = words.iter().enumerate().skip(after);
            let next = words.find(|(_, (_, word))| of(word));
            next.filter(|(_, (at, _))| *at == now).map(|(at, _)| at)
        };
        let Some(goes_on) = next(|word| matches!(word, Word::Changed(..)), from) else {
            continue;
        };
        let follows = |word: &Word| matches!(word, Word::Followed(_));
        let none = next(follows, from).filter(|none| *none < goes_on);
        let again = none.and_then(|none| next(follows, none + 1));
        let before = words[..rests].iter().rev().find(|(_, word)| follows(word));
        let same = again.is_some_and(|again| before.is_some_and(|one| one.1 == words[again].1));
        let (Word::Changed(secret, _), Word::Changed(_, to)) = (&words[rests].1, &words[goes_on].1)
        else {
            continue;
        };
        let (secret, to) = (*secret, *to);
        words[goes_on].1 = Word::Changed(secret, to);
        let mut gone = vec![rests];
        gone.extend((secret == to).then_some(goes_on));
        gone.extend([none, again].into_iter().flatten().filter(|_| same));
        gone.sort_unstable();
        for at in gone.into_iter().rev() {
            words.remove(at);
        }
        from = rests;
    }
    words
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
            stayed: self.stayed.as_ref().map(Desk::on_its_own_board),
            unpressed: self.unpressed.as_ref().map(Desk::on_its_own_board),
            ..*self
        }
    }
}

impl Both {
    /// Where a recording shows and the other profile is in front: whether the last press
    /// does what the keys of that profile say, and nothing else. After a change of the
    /// application in front during a recording the keys of the profile that applies now
    /// count (decided on 2026-11-19); to the coordinator a key that holds the recording
    /// keeps those of the profile it began in.
    ///
    /// What they say is what the same press does to a recording begun in that profile.
    /// Where that is nothing, the app is told, until every key is up and all is done,
    /// what it is told without the press: so a key that ends nothing here leaves neither
    /// a recording that runs on nor sound held back.
    pub(super) fn goes_by_the_keys_in_front(&self, down: &[String]) -> Option<bool> {
        let unpressed = self.unpressed.as_ref()?;
        let (pressed, held) = down.split_last()?;
        if !unpressed.phase().records_shown() {
            return None;
        }
        let later = |desk: &Desk, up: &[String]| {
            let mut desk = desk.on_its_own_board();
            desk.until(self.new.now);
            up.iter().for_each(|keys| desk.release(keys));
            desk.until(desk.now + 5_000);
            desk
        };
        let mut there = self.old.on_its_own_board();
        there.command(Command::Cancel);
        let mut there = later(&there, down);
        there.commanded(TOGGLE);
        there.until(there.now + 400);
        there.did();
        there.press(pressed);
        let does = later(&there, &[]).did();
        if !does.is_empty() {
            let mut did = later(unpressed, &[]).did();
            did.extend(does);
            return Some(later(&self.new, &[]).did() == did);
        }
        let told = |desk: Desk| {
            let mut words = desk.words();
            // The test's own question, which the desk without the press isn't asked.
            words.retain(|(_, word)| !matches!(word, Word::IfLetGo(_)));
            words
        };
        Some(told(later(&self.new, down)) == told(later(unpressed, held)))
    }
}

/// Each kind told otherwise: how often, the shortest sequence, and there the
/// first word that isn't the other's.
#[derive(Default)]
pub(super) struct Found {
    kinds: BTreeMap<Kind, (usize, Vec<Does>, String)>,
    /// The mistakes a test looks for: a word left out, or late; each goes
    /// from here once it is found.
    missed: BTreeSet<(Kind, Mistake)>,
    /// How often [`meant`] says so.
    meant: BTreeMap<Kind, usize>,
    /// In how many sequences what was held back went to a server.
    went: usize,
}

/// How long a release that ends nothing waits by the rules
/// (`keys.bounce.release_waits_ms`).
const BOUNCE_MS: u64 = 15;

/// What is told otherwise and is meant to be.
///
/// Which workflow a recording keeps where the settings change meanwhile is
/// told for each recording a key or a command of the workflow began. The
/// coordinator tells none where that start had waited, since its run is out of
/// step then, and one for the button of a field where the key that ended the
/// last recording is still down. Nothing that shows or sounds goes by it.
///
/// What was held back from a server goes there once letting go of the key
/// drops nothing any more: also as soon as the recording is cut to its
/// instruction, where the coordinator waits for the hold time all the same. Beside
/// the cuts both let it go in the same moments.
/// And where the hold time of a key passed before its recording could begin,
/// nothing is held back at all: the coordinator holds it back and lets it go
/// in the same moment.
///
/// "Insert" is offered as soon as the release counts after which no key ends
/// the recording: one that ends nothing itself waits for a bounce by the rules
/// ([`BOUNCE_MS`]), and as long as every other one for the coordinator.
///
/// A recording goes on in the workflow in front at once by the rules, a held one too,
/// which the coordinator leaves where its key was pressed: after a change of the
/// application in front the keys of the profile that applies now count (decided on
/// 2026-11-19), whether one key or two are down as it changes. So that one is followed
/// from then on, which is all that is told beside, and "Insert" isn't offered where a
/// key of it ends the recording.
///
/// What letting go would end as is said as it is read, so by the rules in the ids
/// of the other profile once that is in front, and by the coordinator in those of
/// the one the recording began in. What becomes of the text is the same: the table
/// of every end (`workflow_all_ends_tests.rs`) has it.
fn meant(kind: Kind, both: &Both, done: &[Does]) -> bool {
    let field = || done.iter().filter(|does| **does == Does::Field).count() > 1;
    let cut = || {
        let (mut records, mut cuts) = (false, Vec::new());
        for (at, word) in both.new.words() {
            let Word::Does(what) = word else { continue };
            // One that begins with the instruction is no cut.
            if what == "start_instruction" && records {
                cuts.push(at);
            }
            let ends = ["stop", "discard", "cancel the recording"];
            let ends = ends.iter().any(|ends| what.starts_with(ends));
            records = !ends && (records || what.starts_with("start"));
        }
        let beside_the_cuts = |desk: &Desk, later: u64| -> Vec<u64> {
            let words = desk.words().into_iter();
            let went = words.filter(|(_, word)| *word == Word::MayGo);
            let of_a_cut = |at: &u64| cuts.iter().any(|cut| (*cut..=cut + later).contains(at));
            went.map(|(at, _)| at).filter(|at| !of_a_cut(at)).collect()
        };
        beside_the_cuts(&both.old, HOLD_MS + GRACE_MS) == beside_the_cuts(&both.new, 0)
    };
    let at_once = || {
        let words = both.old.words();
        let mut held = words.iter();
        held.any(|(at, word)| *word == Word::HoldBack(true) && words.contains(&(*at, Word::MayGo)))
    };
    let a_little_earlier = || {
        let offers = |desk: &Desk| -> Vec<(u64, Word)> {
            let mut words = desk.words();
            words.retain(|(_, word)| matches!(word, Word::Offered(..)));
            words
        };
        let (old, new) = (offers(&both.old), offers(&both.new));
        let most = RELEASE_GRACE.as_millis() as u64 - BOUNCE_MS;
        old.len() == new.len()
            && old
                .iter()
                .zip(&new)
                .all(|(old, new)| old.1 == new.1 && (new.0..=new.0 + most).contains(&old.0))
    };
    let in_front = || {
        let followed = |mut words: Vec<(u64, Word)>| {
            words.retain(|(_, word)| matches!(word, Word::Followed(_)));
            words
        };
        let old = followed(without_the_rest_between(both.old.words()));
        let new = followed(both.new.words());
        let goes_over = |two: &[(u64, Word)]| match (&two[0].1, &two[1].1) {
            (Word::Followed(Some(from)), Word::Followed(Some(to))) => from.layer != to.layer,
            _ => false,
        };
        let told = |word: &(u64, Word)| old.contains(word);
        done.contains(&Does::Switch)
            && old.iter().all(|word| new.contains(word))
            && new.first().is_none_or(told)
            && new.windows(2).all(|two| told(&two[1]) || goes_over(two))
    };
    let ends_in_front = || {
        let mut words = both.new.words().into_iter();
        let offered = words.any(|(_, word)| word.kind() == kind);
        let ends = |key: &String| {
            let mut desk = both.new.on_its_own_board();
            let recorded = desk.phase().records_shown();
            desk.press(key);
            desk.release(key);
            desk.until(desk.now + 2 * HOLD_MS);
            recorded && !desk.phase().records_shown()
        };
        done.contains(&Does::Switch) && !offered && keys_of(&both.new).iter().any(ends)
    };
    match kind {
        "insert_offered" => a_little_earlier() || ends_in_front(),
        "end_if_let_go" => done.contains(&Does::Switch),
        "hold_back_server_audio" => both.waited && at_once(),
        "server_audio_may_go" if both.waited && at_once() => true,
        "workflow_followed" => both.waited || field() || in_front(),
        "server_audio_may_go" => cut(),
        _ => false,
    }
}

impl Found {
    /// What was held back from a server went there by the rules: from then on
    /// nothing drops the recording but a person who cancels it.
    pub(super) fn what_went_is_kept(&mut self, new: &Desk, done: &[Does]) {
        let mut last = new.on_its_own_board();
        last.until(last.now + 5_000);
        self.is_kept(&last.words(), done);
    }

    fn is_kept(&mut self, words: &[(u64, Word)], done: &[Does]) {
        let mut went = false;
        let mut ever = false;
        for (ms, word) in words {
            match word {
                Word::MayGo => (went, ever) = (true, true),
                // Every start says anew whether it holds anything back.
                Word::HoldBack(_) | Word::Panicked => went = false,
                Word::Does(what) if what == "discard_recording" && went => {
                    let how = format!("dropped at {ms}, after it went to a server");
                    let new = || (0, done.to_vec(), how);
                    self.kinds
                        .entry("server_audio_may_go")
                        .or_insert_with(new)
                        .0 += 1;
                    went = false;
                }
                _ => {}
            }
        }
        self.went += usize::from(ever);
    }

    /// Holds what both apps were told against each other, once whatever waits
    /// came to its end. A kind apart is counted where it first is.
    pub(super) fn hold(&mut self, both: &mut Both, done: &[Does]) {
        let mut last = both.clone();
        last.each(|desk| desk.until(desk.now + 5_000));
        let (told, new) = (last.old.words(), last.new.words());
        let old = without_the_rest_between(told.clone());
        if old.len() < told.len() && both.known.insert("rest_between") {
            *self.meant.entry("rest_between").or_default() += 1;
        }
        self.is_kept(&new, done);
        self.missed.retain(|(kind, mistake)| {
            let words = mistake.of(kind, &new);
            !apart(&old, &words).iter().any(|(found, _)| found == kind)
        });
        for (kind, how) in apart(&old, &new) {
            if !both.known.insert(kind) {
                continue;
            }
            if meant(kind, &last, done) {
                *self.meant.entry(kind).or_default() += 1;
                continue;
            }
            if std::env::var_os("DANYWHERE_TOLD_WORDS").is_some() {
                println!("{kind} after {done:?}");
                last.each(|desk| {
                    for (ms, word) in desk.words() {
                        println!("  {} {ms} {}", desk.control.is_some(), word.said());
                    }
                });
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
        let meant = self.meant.iter();
        let meant = meant.map(|(kind, times)| format!("told as meant {times} x {kind}"));
        let went = format!("it went to a server in {} sequences", self.went);
        let went = (self.went > 0).then_some(went);
        lines
            .chain(meant)
            .chain(went)
            .collect::<Vec<_>>()
            .join("\n")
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
        let (old, new) = (of(old), of(new));
        if at_a_release(&old, &new) {
            continue;
        }
        if let Some(how) = first_apart(&old, &new) {
            apart.push((kind, how));
        }
    }
    if apart.is_empty() {
        // The question is the test's own, put after everything; the state's
        // name may have its own moment, and the moments were looked at.
        let told = |words: &[(u64, Word)]| -> Vec<(u64, Word)> {
            let told = |word: &Word| !matches!(word, Word::IfLetGo(_) | Word::Stands(..));
            let words = words.iter().filter(|(_, word)| told(word));
            words.map(|(_, word)| (0, word.clone())).collect()
        };
        apart.extend(first_apart(&told(old), &told(new)).map(|how| ("order", how)));
    }
    apart
}

/// The same, but for the time a release waits for a bounce of its key: by the
/// rules one that ends nothing waits another time than today, so that what
/// only tells of it comes up to a grace earlier or later.
fn at_a_release(old: &[(u64, Word)], new: &[(u64, Word)]) -> bool {
    let mut both = old.iter().zip(new);
    old.len() == new.len()
        && both.all(|((a, old), (b, new))| {
            old == new && (a == b || old.tells_of_a_release() && a.abs_diff(*b) <= GRACE_MS)
        })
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

impl Shared {
    /// A start, on `keys`: whether the microphone opens.
    fn begins(&self, what: &str, keys: &str) -> bool {
        let opens = self.opens(what);
        if opens {
            let mut app = self.app();
            let key = app.key(Key::Holds, keys);
            app.hears_of(key);
        }
        opens
    }
}

/// The app behind the coordinator's thread.
impl EffectRunner for Shared {
    fn start(&mut self, _binding_id: &str, hotkey: &str) -> bool {
        self.begins("start_recording", hotkey)
    }
    fn start_instruction(&mut self, _binding_id: &str, hotkey: &str) -> bool {
        self.begins("start_instruction", hotkey)
    }
    fn begin_instruction(&mut self, _: &str, _: &str, _: Instant) -> bool {
        self.did("start_instruction".into());
        true
    }
    fn start_secret(&mut self, _binding_id: &str, hotkey: &str) -> bool {
        self.begins("start_secret", hotkey)
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        self.did("reveal_recording".into());
        true
    }
    fn stop(&mut self, _binding_id: &str, hotkey: &str, end: &EndChoice) {
        self.app().lets_go();
        {
            let mut app = self.app();
            app.ended_with.push(hotkey.to_string());
            let (through, followed) = (app.through.take(), app.followed.clone());
            app.ended.push((end.clone(), through, followed));
        }
        self.did(format!("stop_recording as {end:?}"));
    }
    fn ended_through(&mut self, followed: Followed, exit: String) {
        self.app().through = Some((followed, exit));
    }
    fn keep_keys(&mut self, kept: crate::workflow::orders::KeptKeys) {
        self.app().kept.push(kept.clone());
        let keys: Vec<String> = kept.keys.into_iter().filter_map(|(key, _)| key).collect();
        if !keys.is_empty() {
            self.did(format!("keys with the text {keys:?}"));
        }
    }
    fn press_keys(&mut self, keys: Vec<String>) {
        self.did(format!("keys now {keys:?}"));
    }
    fn discard(&mut self, _binding_id: &str) {
        self.app().lets_go();
        self.did("discard_recording".into());
    }
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.app().lets_go();
        self.did(if cancelling.recording {
            "cancel the recording".into()
        } else {
            "cancel".into()
        });
    }
    fn records(&mut self) -> Option<bool> {
        self.app().microphone
    }
    fn phase(&mut self, phase: RecordingPhase) {
        self.app().hears(Word::Phase(phase));
        if phase == RecordingPhase::StartFailed {
            self.app().lets_go();
        }
    }
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        self.app().hears(Word::Changed(from, to));
        let change = PhaseChange::between(from, to);
        if change.locked == Some(true) {
            self.app().hears_of(Key::Locked);
        }
        if let Some(shown) = change.recording_shown {
            let mut app = self.app();
            app.recording = shown;
            app.sync();
        }
        if change.went_idle {
            self.app().lets_go();
        }
    }
    fn roles(&mut self, binding_id: &str) -> Roles {
        let mut app = self.app();
        let (kept, keys) = (app.kept(), app.keys());
        let starts = crate::start_keys::start_id_of(binding_id).is_some();
        Roles {
            way_out: starts && app.way_out,
            ..crate::workflow::roles::roles(&kept, &keys, binding_id)
        }
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        self.breaks_at("workflow");
        Some(self.app().kept())
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.app().layer_name())
    }
    fn is_followed(&mut self, before: &Kept) -> bool {
        self.app().is_followed(before)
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
        let last = last.map_or(Word::Stands(REST, None), |(_, word)| word.clone());
        if last != shown {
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
        let mut app = self.app();
        let key = app.key(Key::Instruction, instruction_id);
        app.hears_of(key);
    }
    fn instruction_key_let_go(&mut self) {
        self.app().hears_of(Key::InstructionLetGo);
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
/// Where a recording has keys of its own, and a key is held back.
const MACOS: (KeyPlatform, KeyboardImplementation) =
    (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);

/// ⌃X alone holds, and its box that ends the recording is gone: held long
/// enough, no key ends it any more.
fn without_an_end(settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    const KEY: &str = "ctrl+x";
    let mut settings = AppSettings {
        hold_keys: vec![super::super::workflow_taken_down::end("x", KEY)],
        start_keys: Vec::new(),
        end_keys: Vec::new(),
        instruction_keys: Vec::new(),
        default_values: None,
        profiles: Vec::new(),
        ..settings
    };
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    let ends = |exit: &Exit| {
        exit.on == On::Release
            && exit.keys.as_deref() == Some(KEY)
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::StopRecording)
    };
    let gone = exits(&settings, platform).into_iter().filter(ends);
    let gone = gone.map(|exit| Edit::RemoveExit { exit: exit.id });
    edited(&settings, DEFAULT_PROFILE_ID, gone.collect(), platform)
}

/// What a run could do wrong with a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mistake {
    LeavesOut,
    IsLate,
}

impl Mistake {
    /// `words` with every one of `kind` told so.
    fn of(self, kind: Kind, words: &[(u64, Word)]) -> Vec<(u64, Word)> {
        let of_it = |word: &Word| word.kind() == kind;
        let mut words = words.to_vec();
        match self {
            Self::LeavesOut => words.retain(|(_, word)| !of_it(word)),
            Self::IsLate => {
                let late = words.iter_mut().filter(|(_, word)| of_it(word));
                late.for_each(|(ms, _)| *ms += GRACE_MS + 1);
            }
        }
        words
    }
}

/// Every word a run left out, or said a moment late, is found.
#[test]
fn a_word_left_out_or_late_is_found_whichever_it_is() {
    type Made = Box<dyn Fn(AppSettings, KeyPlatform) -> AppSettings>;
    type Machine = (KeyPlatform, KeyboardImplementation);
    let installs = With {
        installs: true,
        ..KEYS_ALONE
    };
    let by_command = With {
        command: true,
        ..KEYS_ALONE
    };
    // The page of Linux edits no other system's workflow.
    let setups: Vec<(Machine, Made, With)> = vec![
        (MACOS, Box::new(|settings, _| settings), KEYS_ALONE),
        (LINUX, Box::new(|settings, _| settings), installs),
        (LINUX, Box::new(on_the_defaults(the_example)), KEYS_ALONE),
        // Only what a command began has no key to end it.
        (LINUX, Box::new(without_an_end), by_command),
    ];
    let of = |kind| [Mistake::LeavesOut, Mistake::IsLate].map(|mistake| (kind, mistake));
    let mut missed: BTreeSet<_> = KINDS.into_iter().flat_map(of).collect();
    for (machine, made, with) in setups {
        let desk = desk_of(machine, made);
        let mut found = Compared::default();
        found.told.missed = missed;
        every(&desk, &keys_of(&desk), 3, with, &mut found);
        missed = found.told.missed;
    }
    assert!(missed.is_empty(), "never found: {missed:?}");
}

/// [`compare`] by what is told alone: what is done otherwise is held by the
/// tests of `by_rules/tests.rs`.
fn told_apart(
    longest: usize,
    with: With,
    made: impl Fn(AppSettings, KeyPlatform) -> AppSettings,
) -> usize {
    on_each(
        &format!("told, up to {longest} long"),
        made,
        |desk, found| {
            every(desk, &keys_of(desk), longest, with, found);
            let done: usize = std::mem::take(&mut found.differ)
                .values()
                .map(|(times, _)| times)
                .sum();
            println!("{done} sequences are done otherwise, not held here");
        },
    )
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

/// A key is let go of within its hold time while another profile is in front: that
/// drops the recording, and nothing of it went to a server. Held on, it goes there
/// once the hold time has passed, though the profile in front knows no such key.
#[test]
fn what_a_key_of_another_profile_may_drop_goes_to_no_server() {
    let with = With {
        switch: true,
        ..KEYS_ALONE
    };
    let key = "ctrl+return";
    let tauri = (KeyPlatform::Linux, KeyboardImplementation::Tauri);
    for on in [LINUX, tauri] {
        let desk = desk_of(on, the_user_s_and_the_factory_s);
        let told = |done: &[Does]| {
            let mut both = Both::at(&desk, with);
            done.iter().for_each(|does| both.does(does));
            let words = both.new.words();
            let is = |word: &Word| words.iter().any(|(_, told)| told == word);
            let dropped = is(&Word::Does("discard_recording".into()));
            (dropped, is(&Word::MayGo))
        };
        let released = |ms| told(&[down(key), Does::Switch, Does::Gap(ms), up(key), Does::Wait]);
        assert_eq!(released(0), (true, false), "{on:?}");
        for ms in (50..400).step_by(50) {
            assert_ne!(released(ms), (true, true), "{on:?}, {ms} ms");
        }
        assert_eq!(released(400), (false, true), "{on:?}");
        let held = told(&[down(key), Does::Switch, Does::Wait]);
        assert_eq!(held, (false, true), "{on:?}");
    }
}

/// While an update is installed a start key says so at once, and nothing
/// starts; afterwards the same key dictates.
#[test]
fn a_start_an_update_holds_off_is_told_at_once() {
    for (name, desk) in desks(|settings, _| settings) {
        let key = &start_key(&desk);
        let words = alike(&desk, &[Does::Installs, down(key)]);
        assert_eq!(
            words.iter().filter(|word| is_held_off(word)).count(),
            1,
            "{name}"
        );
        let failed = Word::Phase(RecordingPhase::StartFailed);
        assert!(words.contains(&failed), "{name}");
        let again = [
            Does::Installs,
            down(key),
            up(key),
            Does::Installs,
            down(key),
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

/// The key that starts a dictation which runs on once it is tapped.
fn start_key(desk: &Desk) -> String {
    let app = desk.shared.app();
    known(&app.settings, app.platform).key
}

/// The step at a key panics in the middle of a recording: the microphone is
/// closed, the person is told, Escape is let go of, and the next one begins.
/// So it is where the text of the last one is still being put in.
#[test]
fn a_crash_in_a_recording_is_told_and_the_next_dictation_begins() {
    for (name, desk) in desks(|settings, _| settings) {
        let key = &start_key(&desk);
        let tap = [down(key), up(key)];
        let alone = [
            &tap[..],
            &[Does::Breaks],
            &tap[..],
            &tap[..],
            &tap[..],
            &[Does::Worked],
        ]
        .concat();
        let after_another = [
            &tap[..],
            &tap[..],
            &[Does::PostProcesses, Does::HandsOver],
            &tap[..],
            &[Does::Breaks],
            &tap[..],
            &[Does::PutIn],
            &tap[..],
            &tap[..],
            &[Does::PostProcesses, Does::Worked],
        ]
        .concat();
        let held = [&[down(key), Does::Wait, Does::Breaks, up(key)], &tap[..]].concat();
        for done in [alone, after_another, held] {
            let words = alike(&desk, &done);
            let told = words.iter().position(|word| *word == Word::Panicked);
            let told = told.expect("the person is told");
            let (before, after) = words.split_at(told);
            let closed = Word::Does("discard_recording".into());
            assert!(before.contains(&closed), "{name}: {words:?}");
            let lets_go = |word: &Word| {
                let Word::Changed(from, to) = word else {
                    return false;
                };
                PhaseChange::between(*from, *to).recording_shown == Some(false)
            };
            assert!(after.iter().any(lets_go), "{name}: {words:?}");
            let starts = Word::Does("start_recording".into());
            assert!(after.contains(&starts), "{name}: {words:?}");
        }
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
    for (name, desk) in desks(|settings, _| settings) {
        let key = &start_key(&desk);
        let tap = [down(key), up(key)];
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
    assert_eq!(told_apart(3, with, the_user_s), 0);
}

// ---- The state's name --------------------------------------------------------

/// A state made to complete a workflow only waits for the keys an end left down:
/// it has no name to show, by either flow, however long the key is down.
#[test]
fn a_state_that_only_waits_for_a_release_is_rest_for_a_person() {
    let with = With {
        command: true,
        ..KEYS_ALONE
    };
    testing::switched_on(|| {
        for (name, desk) in desks(|settings, _| settings) {
            let key = &testing::switched_off(|| start_key(&desk));
            let ends = [
                vec![down(key), up(key), down(key), Does::Wait, up(key)],
                vec![down(key), Does::Command(TOGGLE), Does::Wait, up(key)],
            ];
            for done in ends {
                let words = alike(&desk, &done);
                let named = |word: &&Word| matches!(word, Word::Stands(state, _) if *state != REST);
                let named: Vec<&Word> = words.iter().filter(named).collect();
                assert!(named.is_empty(), "{name}, {done:?}: {named:?}");
            }
        }
        for (name, desk) in desks(the_user_s) {
            let mut found = Compared::default();
            every(&desk, &keys_of(&desk), 3, with, &mut found);
            println!("{name}: {}", found.told.told());
            assert_eq!(found.told.total(), 0, "{name}");
        }
    });
}

const KEPT: &str = "ctrl+f9";

/// ⌃F9 leads to a state that lasts while it is down; there ⌃F8 dictates.
fn while_held(settings: &AppSettings, platform: KeyPlatform) -> Vec<Edit> {
    let known = known(settings, platform);
    vec![
        exit(REST_, On::Press, KEPT, TWO),
        exit(TWO, On::Release, KEPT, REST_),
        doing(
            exit(TWO, On::Press, "ctrl+f8", Target::Circle(known.free)),
            &[Action::StartRecording],
        ),
    ]
}

/// That key let go of and pressed again while the recording runs holds the
/// state again.
#[test]
fn a_key_pressed_again_in_the_recording_holds_its_state_again() {
    let pressed_again = [down(KEPT), down("ctrl+f8"), up(KEPT), down(KEPT)];
    for (name, desk) in desks(on_the_defaults(while_held)) {
        let mut both = Both::at(&desk, KEYS_ALONE);
        for does in &pressed_again {
            both.does(does);
        }
        both.each(|desk| desk.until(desk.now + 100));
        let circles = (both.old.circle(), both.new.circle());
        assert_ne!(circles.0, REST, "{name}: today it is there again");
        assert_eq!(circles.0, circles.1, "{name}");
    }
}
