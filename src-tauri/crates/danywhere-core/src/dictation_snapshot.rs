//! DanyWhere: what the end of a dictation runs with, read once when its
//! recording ends.
//!
//! The code after a recording used to read the settings again in almost
//! every step: the stored ones through the `AppHandle`, with the values of
//! the dictation's own profile over them.
//! A change the user made while the dictation was transcribed (a setting, or
//! another profile put in use) then applied to the rest of it from whichever
//! step read next, so one dictation could end with a mix of two setups. The
//! snapshot is taken once, right after the profile was chosen again by the
//! application in front (`app_profiles::choose_at_end`), and the steps
//! after it read the snapshot. A change made meanwhile applies from the next
//! dictation on.
//!
//! [`build`] makes it from what was read and needs no app, so tests build it
//! from fixed settings; the app reads those inputs through the `AppHandle`
//! (`actions::take_dictation_snapshot`).
//!
//! Since step 1b of the backend rework the helpers the end calls get the
//! snapshot's settings passed: the transcription, the stop sound and the
//! sounds and notices on the paste thread (`app_ports::dictation_flow`
//! carries them). The paste still reads values no profile holds (e.g. the
//! paste delays) when it runs.

use std::time::Instant;

use crate::collected_context::ContextPiece;
use crate::context_collection::{CollectedPieces, SpokenPart, Tally, TextPieces};
use crate::end_keys::{EndChoice, EndKey};
use crate::end_steps::ExitSteps;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, OverlayStyle};
use crate::workflow::orders::KeptKeys;
use crate::workflow::stored::check_names::{End, MadeBy};
use crate::workflow::stored::TakenExit;
use crate::workflow::{Action, On, Origin, Step};

/// What the end of one dictation runs with.
#[derive(Debug, Clone)]
pub struct DictationSnapshot {
    /// The stored settings with the values its end's steps run with in
    /// their profile fields ([`DictationSnapshot::values`]). Never store
    /// these.
    pub settings: AppSettings,
    /// The profile the dictation ends with: its own, or the one in use.
    pub profile_id: String,
    /// The values its end's steps run with (`workflow::step_values`): that
    /// profile's, with a step's own laid over them.
    pub values: ProfileValues,
    /// The end it takes in that profile (`end_keys::resolve`): its "Append"
    /// text and whether it sends context.
    pub end: EndKey,
    /// How its recording ended, which a redo for another profile reads the
    /// same end's exit by (`profile_redo`).
    pub choice: EndChoice,
    /// Whether its recording went on to a spoken instruction, after a cut
    /// or from rest, so that its end took an exit out of the instruction's
    /// circle ([`build_followed_spoken`]).
    pub spoken: bool,
    /// The exit its recording ended through, where the coordinator named it:
    /// what does its end again, a redo and History, reads the same one
    /// (`workflow::stored::taken`).
    pub ended_through: Option<TakenExit>,
    /// Whether it post-processes ([`wants_post_processing`]): after an
    /// instruction key, or always, by the mode of the profile it ends with.
    pub post_process: bool,
    /// Whether earlier dictations go along as context: only when it
    /// post-processes, and as its post-processing step says
    /// ([`DictationSnapshot::taken`]).
    pub with_context: bool,
    /// What its end's steps run with, read through the workflow's one way
    /// (`workflow::ExitValues::of`): the values, the prompt in a spoken
    /// instruction's place, and whether earlier dictations and the
    /// collected context go along.
    pub taken: crate::workflow::ExitValues,
    /// Whether an instruction key was pressed during its recording (with or
    /// without a spoken instruction): a redo elsewhere post-processes by
    /// the same rule (`profile_redo`).
    pub instruction_key: bool,
    /// The recording is transcribed in one go with the end profile's values
    /// (`app_profiles::EndChange::transcription_differs`), or with those of
    /// its recognizing step where they differ from its profile's.
    pub transcribed_with_end_values: bool,
    /// The live overlay shows the working states: style "Live" while a
    /// stream runs, read before the stream is finalized, so every later
    /// working state targets the overlay that was shown.
    pub use_streaming_overlay: bool,
    /// The dictation's recording session (`actions::current_recording_session`);
    /// a newer one owns the overlay and the tray.
    pub session: u64,
    /// The cancel generation when the recording ended; a cancel after it
    /// cancels this dictation (`AudioRecordingManager::was_cancelled_since`).
    pub cancel_generation: u64,
    /// The collected context's pieces as they were when the recording
    /// ended, where its end lets them go along and its profile may
    /// post-process ([`collected_at_end`]); a piece added or removed later
    /// changes nothing about this dictation. What goes out:
    /// [`DictationSnapshot::pieces_to_send`].
    pub collected: Vec<ContextPiece>,
    /// DanyWhere: how many pieces the collection held when the recording
    /// ended, with how many characters, whether or not they go along: the
    /// number its pill keeps from then on (`collected_pill`). Where they
    /// were read for `collected`, the tally of those.
    pub collected_tally: Tally,
    /// DanyWhere: the ids of the pieces in `collected`, in their order:
    /// what becomes of them once a result of its post-processing went in
    /// follows the exit's context rule (`ExitValues::pieces`,
    /// `ContextCollection::context_over`).
    pub collected_ids: Vec<String>,
    /// DanyWhere: the text pieces there were when the recording ended,
    /// where the exit's text rule takes them along (`ExitValues::pieces`;
    /// the factory's always): they are put in with what was spoken
    /// ([`DictationSnapshot::text_of`]), with post-processing and without,
    /// and once a result with them is in, the same rule disables them,
    /// removes them or keeps them new (`ContextCollection::dictation_over_after`).
    pub text_pieces: TextPieces,
    /// DanyWhere: the new text pieces it left behind, where the exit's text
    /// rule doesn't take them along: its pill shows them crossed out
    /// (`collected_pill`).
    pub text_left: Tally,
    /// DanyWhere: the disabled text when the recording ended, which a
    /// spoken instruction alone works on again where no new text and
    /// nothing dictated is there (`context_collection::disabled`,
    /// `dictation_flow::text_pieces::with_disabled_for_instruction`).
    pub disabled_text_pieces: TextPieces,
    /// DanyWhere: when its recording began, in milliseconds since the Unix
    /// epoch: a text piece collected before goes before what was spoken,
    /// one collected during it after.
    pub recording_began_ms: i64,
    /// DanyWhere: the steps of the exit it ended through, where a person
    /// changed them (`workflow::stored::end_steps`): its end carries them
    /// out, whether it post-processes ([`carried_post_processes`]) and how
    /// its text goes (`end_run::plan`), not its entry's. `None`: the exit
    /// is the one the lists make, whose steps are its entry's, and the end
    /// goes by the entry as it always did.
    pub carried: Option<Vec<crate::workflow::Step>>,
    /// DanyWhere: [`DictationSnapshot::carried`] of the same entry's exit
    /// out of a circle where a spoken instruction is recorded, which a
    /// dictation that goes on to one carries out
    /// ([`DictationSnapshot::with_spoken_instruction`]).
    pub carried_after_instruction: Option<Vec<crate::workflow::Step>>,
    /// DanyWhere: the key that ended its recording, for a step that presses it
    /// (`workflow::PRESSED_KEY`); none where no key did.
    pub pressed: Option<crate::append_text::AppendKey>,
    /// DanyWhere: the keys that exits taken during its recording press, which
    /// go out with its end's own (`end_run::plan_after`). Never logged.
    pub kept: KeptKeys,
    /// DanyWhere: whether its end throws away what was typed in its recording
    /// ([`DictationSnapshot::dropped_typed`]): the exit it ended through, as the
    /// profile it ends with has that end, doesn't append it, and another there
    /// does (`workflow::Kept::drops_typed`).
    pub drops_typed: bool,
}

impl DictationSnapshot {
    /// It, ended by the key `keys` with the keys `kept`, as the coordinator
    /// names them.
    pub fn ended_by(self, keys: &str, kept: KeptKeys) -> Self {
        let pressed = crate::append_text::AppendKey::named(keys);
        let values = crate::workflow::stored::followed(&self.settings, self.values.clone());
        Self {
            end: crate::end_keys::pressed_as(&values, self.end, keys),
            pressed,
            kept,
            ..self
        }
    }

    /// What was typed in its recording and goes nowhere, if any: pressed after
    /// the first moment, and not after the second (`typed_keys`).
    pub fn dropped_typed(&self) -> Option<(Instant, Instant)> {
        self.kept.unappended().filter(|_| self.drops_typed)
    }

    /// What the dictation saved as History entry `entry_id` was made with,
    /// for redoing it elsewhere (`profile_redo`).
    pub fn made_with(&self, entry_id: i64) -> crate::profile_redo::MadeWith {
        crate::profile_redo::MadeWith {
            entry_id,
            profile_id: self.profile_id.clone(),
            values: self.values.clone(),
            // Where a person changed the exit it ended through, the end as
            // that exit decided it, so a redo compares what was done; else
            // its entry, with what went along by the workflow's defaults.
            end: match &self.carried {
                Some(_) => end_as_exit(self.end.clone(), &self.taken, self.post_process),
                None => end_taking_along(self.end.clone(), &self.taken),
            },
            instruction_key: self.instruction_key,
            // The flow says what its transcript had
            // (`MadeWith::with_misheard`).
            misheard: false,
            session: Some(self.session),
            // The flow says whether a pause came before its instruction
            // (`MadeWith::with_pause`).
            pause: false,
            choice: Some(self.choice.clone()),
            spoken: self.spoken,
            ended_through: self.ended_through.clone(),
            // Where the exit it ended through is one a person changed, that
            // exit decided whether it post-processed.
            post_processed: self.carried.as_ref().map(|_| self.post_process),
        }
    }

    /// Its end as its History entry keeps it: the end shortcut, the
    /// prompt its post-processing step names (`ExitValues::prompt_id`),
    /// with which History transcribes and post-processes it again, and the
    /// exit it ended through.
    pub fn recorded_end(&self) -> crate::dictation_record::RecordedEnd {
        crate::dictation_record::RecordedEnd {
            prompt_id: self.taken.prompt_id.clone().unwrap_or_default(),
            ended_through: self.ended_through.clone(),
            ..crate::dictation_record::RecordedEnd::of(&self.end)
        }
    }

    /// DanyWhere: the dictation's text: its text pieces and `spoken`, what
    /// was spoken in the parts its recording was cut into for them
    /// (`piece_cuts`), in the order of the time of collecting
    /// (`context_collection::dictation_text`); without text pieces, one
    /// part exactly.
    pub fn text_of(&self, spoken: &[SpokenPart]) -> String {
        self.text_pieces.text_with(spoken)
    }

    /// DanyWhere: the parts of [`DictationSnapshot::text_of`], each by
    /// itself, for the request to a language model; none without text
    /// pieces, where `spoken` goes as the one text it always was.
    pub fn parts_of(&self, spoken: &[SpokenPart]) -> Vec<crate::context_collection::TextPart> {
        self.text_pieces.parts_with(spoken)
    }

    /// DanyWhere: the collected pieces that go along with this dictation's
    /// post-processing: those taken when its recording ended, where it
    /// post-processes and its end lets them go along; else none.
    pub fn pieces_to_send(&self) -> Vec<ContextPiece> {
        if self.pieces_go() {
            self.collected.clone()
        } else {
            Vec::new()
        }
    }

    /// DanyWhere: whether the collected pieces go along with this
    /// dictation: it post-processes and its end sends them. Its pill shows
    /// them plain then, crossed out otherwise (`collected_pill`).
    pub fn pieces_go(&self) -> bool {
        self.post_process && self.taken.collected_context
    }

    /// DanyWhere: whether the text pieces go along with this dictation, by
    /// the exit's text rule (`workflow::PieceRule::along`): its pill shows
    /// them plain then, crossed out otherwise (`collected_pill`).
    pub fn text_goes(&self) -> bool {
        self.taken.pieces.text.along
    }

    /// What the pill keeps from the recording's end on: the context it
    /// counted and the text pieces it took, or left behind where they
    /// don't go along (`collected_pill`).
    pub fn taken_tallies(&self) -> crate::context_collection::Tallies {
        crate::context_collection::Tallies {
            text: if self.text_goes() {
                self.text_pieces.tally()
            } else {
                self.text_left
            },
            context: self.collected_tally,
        }
    }

    /// DanyWhere: the snapshot of a dictation whose recording went on to a
    /// spoken instruction (`dictation_flow::instruction`): an instruction key
    /// was pressed, so it post-processes unless its profile never does
    /// ([`wants_post_processing`]), with context as its end says (the
    /// values of the exit out of the instruction's circle where a person
    /// changed it, read by [`build_followed_spoken`]);
    /// `use_streaming_overlay` is what the overlay showed at the cut, since
    /// the live stream ended there.
    pub fn with_spoken_instruction(self, use_streaming_overlay: bool) -> Self {
        // A changed exit out of the instruction's circle says itself
        // whether the instruction goes to a language model.
        let carried = self.carried_after_instruction.clone();
        let post_process = match &carried {
            Some(steps) => carried_post_processes(steps, &self.values),
            None => wants_post_processing(&self.values, true, self.end.post_processes),
        };
        Self {
            carried,
            with_context: post_process && self.taken.earlier_dictations,
            post_process,
            instruction_key: true,
            use_streaming_overlay,
            ..self
        }
    }

    /// DanyWhere: the snapshot of a dictation whose recording was the
    /// spoken instruction from its first moment
    /// (`dictation_flow::instruction::begin_from_rest`): as
    /// [`with_spoken_instruction`](Self::with_spoken_instruction), without
    /// earlier dictations, which never go along with an instruction alone,
    /// and without the live text, which ended at its start.
    pub fn with_instruction_from_rest(self) -> Self {
        Self {
            with_context: false,
            ..self.with_spoken_instruction(false)
        }
    }

    /// DanyWhere: the snapshot of a dictation whose recording was the
    /// spoken instruction from its first moment and that ended through an
    /// exit a person changed without post-processing, whose steps are
    /// `steps` (`dictation_flow::instruction::at_the_end`): an ordinary
    /// dictation that carries out those steps and sends no text to a
    /// language model, whatever its entry or its profile's mode says.
    pub fn as_ordinary_at(self, steps: Vec<crate::workflow::Step>) -> Self {
        let check = crate::end_steps::checks_names(&steps);
        let mut snapshot = Self {
            carried: Some(steps),
            post_process: false,
            with_context: false,
            ..self
        };
        snapshot.settings.word_list_llm_check = check;
        snapshot.values.word_list_llm_check = check;
        snapshot
    }
}

/// DanyWhere: whether a dictation with `values`, those of the profile it
/// ends with, post-processes, by the profile's mode
/// (`settings::PostProcessMode`):
///
/// - "Never": never; then no text goes to a language model, and the context
///   it would send stays home too (user, 2026-11-23, option a);
/// - "On Request" (out of the box): when it asks, i.e. an instruction key
///   was pressed in it (`instruction_key`: an instruction is never lost,
///   F2 i, and one heard as nothing still asks for the profile's prompts;
///   variant b, user, 2026-11-26), or the end or hold shortcut it ends with
///   has the box "Post-process" (`end_box`; user, 2026-12-06, question 1 (a)
///   of sidecar qa 2026-12-06_0545);
/// - "Always": always.
///
/// The one rule for what a dictation expects at its start
/// (`dictation_start::plan_start`: no instruction key yet, and only a hold
/// shortcut knows its end), what it does when it ends (here) and what a
/// redo for another profile counts and does (`profile_redo`). History's own
/// actions (✨, "Post-process with") don't ask it.
pub fn wants_post_processing(values: &ProfileValues, instruction_key: bool, end_box: bool) -> bool {
    values
        .post_process_mode
        .post_processes(instruction_key || end_box)
}

/// DanyWhere: whether a dictation that ends through an exit a person
/// changed, whose steps are `steps`, post-processes: where a step says so
/// (`workflow::Action::PostProcess`, `PostProcessWithInstruction`), and
/// never in a profile whose mode is "Never", whatever the steps say, so no
/// text goes to a language model there. Without such a step nothing goes
/// to one, on any way: a provider, the local model, a server.
pub fn carried_post_processes(steps: &[crate::workflow::Step], values: &ProfileValues) -> bool {
    values.post_process_mode.allows()
        && steps.iter().any(|step| {
            matches!(
                step.action,
                crate::workflow::Action::PostProcess
                    | crate::workflow::Action::PostProcessWithInstruction
            )
        })
}

/// What a snapshot is built from, as read when the recording ends.
pub struct SnapshotInputs<'a> {
    /// The stored settings (`settings::get_settings`).
    pub stored: &'a AppSettings,
    /// The dictation's own profile (id and values) when it isn't the one in
    /// use (`app_profiles::CurrentDictation::own`), after its end chose it
    /// again (`app_profiles::choose_at_end`).
    pub own_profile: Option<crate::app_profiles::DictationProfile>,
    /// How the recording ended.
    pub end: &'a EndChoice,
    /// The start shortcut that started the recording.
    pub binding_id: &'a str,
    /// What `app_profiles::choose_at_end` said about the transcription.
    pub transcribed_with_end_values: bool,
    /// Whether a live stream runs (`TranscriptionManager::is_streaming`).
    pub streaming: bool,
    pub session: u64,
    pub cancel_generation: u64,
    /// The collected context, read now, when the recording ends.
    pub collected: &'a dyn CollectedPieces,
    /// When the recording began, in milliseconds since the Unix epoch.
    pub recording_began_ms: i64,
}

/// The steps of the exit that stands for `end` in `layer`'s workflow,
/// where a person changed them (`workflow::stored::end_steps`): a profile
/// that follows the defaults reads theirs (`workflow::stored::followed`).
/// A redo for another profile reads that profile's by it too
/// (`profile_redo`). `taken`: the exit the recording ended through, where it
/// is known, which says it where that workflow has it with the same actions.
pub(crate) fn changed_exit(
    stored: &AppSettings,
    layer: &ProfileValues,
    end: &EndChoice,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> Option<crate::end_steps::ExitSteps> {
    let values = crate::workflow::stored::followed(stored, layer.clone());
    crate::workflow::stored::end_steps_through(&values, end, spoken, taken, &MadeBy::of(stored))
}

/// What the steps of the exit `end` stands for in `layer`'s workflow say of
/// the check of the names, where a person changed that workflow
/// (`workflow::stored::check_names::at_end`); [`changed_exit`] reads the
/// same workflow.
pub(crate) fn names_step(
    stored: &AppSettings,
    layer: &ProfileValues,
    end: End<'_>,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> Option<bool> {
    let values = crate::workflow::stored::followed(stored, layer.clone());
    crate::workflow::stored::check_names::at_end(&values, end, spoken, taken, &MadeBy::of(stored))
}

/// `end` as an exit a person changed decides it, with `taken`, the values
/// that exit runs with: the prompt its post-processing step names, whether
/// earlier dictations and the collected context go along, and the box
/// "Post-process" as whether its steps post-process (`post_processes`,
/// [`carried_post_processes`]), so the prompt counts
/// (`end_steps::key_prompt`). Its id, append text and keys stay the
/// entry's. A redo compares and sends with it (`profile_redo`).
pub(crate) fn end_as_exit(
    end: EndKey,
    taken: &crate::workflow::ExitValues,
    post_processes: bool,
) -> EndKey {
    EndKey {
        prompt_id: taken.prompt_id.clone().unwrap_or_default(),
        post_processes,
        ..end_taking_along(end, taken)
    }
}

/// `end` with what goes along as `taken` says, the values its exit runs
/// with: its boxes as the workflow's own defaults leave them where the exit
/// says nothing itself. In a workflow the lists make they are its own.
pub(crate) fn end_taking_along(end: EndKey, taken: &crate::workflow::ExitValues) -> EndKey {
    EndKey {
        send_context: taken.earlier_dictations,
        send_collected_context: taken.collected_context,
        ..end
    }
}

/// The snapshot `inputs` give. No app, no global state.
pub fn build(inputs: SnapshotInputs<'_>) -> DictationSnapshot {
    build_with(inputs, None)
}

/// [`build`] with `exit`, the steps its end takes, read for their values;
/// `None`: those its end makes (`end_steps::ExitSteps::of_end`), as every
/// dictation does until workflows are stored.
pub fn build_with(
    inputs: SnapshotInputs<'_>,
    exit: Option<crate::end_steps::ExitSteps>,
) -> DictationSnapshot {
    build_from(inputs, exit, None, false, None)
}

/// [`build`] for a recording that followed `followed` until its end (the
/// coordinator's word, `workflow::Followed`): where that is the workflow of
/// the dictation's own profile, its end reads the steps of the exit there,
/// not of a workflow the settings hold since, which a change during the
/// recording stored and which runs from the next rest on.
pub fn build_followed(
    inputs: SnapshotInputs<'_>,
    followed: Option<&crate::workflow::Followed>,
) -> DictationSnapshot {
    build_from(inputs, None, followed, false, None)
}

/// [`build_followed`] for a recording that went on to a spoken instruction
/// where `spoken` (after a cut, or one started at rest): its end takes an
/// exit out of the instruction's circle, so it runs with that exit's own
/// values, the prompt and what goes along its post-processing step names
/// and its rule for the pieces, where a person changed it
/// ([`DictationSnapshot::with_spoken_instruction`],
/// [`DictationSnapshot::as_ordinary_at`]); else, and for a workflow the
/// lists make, as [`build_followed`]. Of two exits of one end the one it
/// `ended` through counts, where that is told
/// (`transcription_coordinator::EffectRunner::ended_through`).
pub fn build_followed_spoken(
    inputs: SnapshotInputs<'_>,
    followed: Option<&crate::workflow::Followed>,
    spoken: bool,
    ended: Option<&str>,
) -> DictationSnapshot {
    build_from(inputs, None, followed, spoken, ended)
}

/// [`build_followed_spoken`] as a recording's stop asks for it: `ended` is the
/// exit it ended through, in the workflow that has it; one that ended through
/// none `still` follows the workflow the coordinator names while its stop runs.
pub fn build_at_end(
    inputs: SnapshotInputs<'_>,
    ended: Option<(crate::workflow::Followed, String)>,
    still: Option<crate::workflow::Followed>,
    spoken: bool,
) -> DictationSnapshot {
    let (followed, exit) = ended.unzip();
    let followed = followed.or(still);
    build_followed_spoken(inputs, followed.as_ref(), spoken, exit.as_deref())
}

/// The end the exit `ended` of `kept` stands for, in the ids of `kept`, where a
/// key took it. None for a command from outside, whose end the app read in the
/// profile in front.
fn end_of_exit<'a>(kept: &'a crate::workflow::Kept, ended: &str) -> Option<&'a EndChoice> {
    let mut exits = kept.made.workflow.exits.iter();
    let exit = exits.find(|exit| exit.id == ended)?;
    match kept.made.origins.get(ended) {
        Some(Origin::Ends(end)) if exit.on != On::Command => Some(end),
        _ => None,
    }
}

fn build_from(
    inputs: SnapshotInputs<'_>,
    exit: Option<crate::end_steps::ExitSteps>,
    followed: Option<&crate::workflow::Followed>,
    spoken: bool,
    ended: Option<&str>,
) -> DictationSnapshot {
    let ended_through = followed
        .zip(ended)
        .and_then(|(followed, exit)| TakenExit::in_workflow(&followed.kept.made.workflow, exit));
    let own_values = inputs.own_profile.as_ref().map(|profile| &profile.values);
    // The end shortcut it ended with, in the profile it ends with: its
    // append text and whether earlier dictations go along. That profile's
    // mode decides with the instruction key whether to post-process
    // ([`wants_post_processing`]).
    let (profile_id, layer) = match &inputs.own_profile {
        Some(profile) => (profile.id.clone(), profile.values.clone()),
        None => (
            inputs.stored.active_profile_id.clone(),
            ProfileValues::from_settings(inputs.stored),
        ),
    };
    // A recording that kept its profile's workflow takes the end's entry
    // (its post-processing, its "Append" text and keys) from the values
    // that workflow was made from, as it takes its steps from it; any other
    // from its profile's, with the workflow that profile follows, which says
    // the key of a box's own end.
    let kept_here = followed.filter(|followed| followed.layer == profile_id);
    // The end in the ids of the values it is looked up in: the exit it took in
    // that very workflow says it, whatever ids it was told in on the way.
    let choice = kept_here
        .zip(ended)
        .and_then(|(followed, exit)| end_of_exit(&followed.kept, exit))
        .unwrap_or(inputs.end);
    let with_its_workflow;
    let entry_from = match kept_here {
        Some(followed) => &followed.kept.values,
        None => {
            with_its_workflow = crate::workflow::stored::followed(inputs.stored, layer.clone());
            &with_its_workflow
        }
    };
    let end = crate::end_keys::resolve(entry_from, choice, inputs.binding_id);
    let through = ended_through.as_ref();
    // The exit a person changed that stands for `choice`, in the workflow
    // the recording kept, else in its profile's: the one it took where that
    // has it.
    let changed_for = |choice: &EndChoice, spoken: bool| match kept_here {
        Some(followed) => {
            crate::workflow::stored::end_steps_in(&followed.kept, choice, spoken, through)
        }
        None => changed_exit(inputs.stored, &layer, choice, spoken, through),
    };
    // An exit handed in is read for its values only.
    let given = exit.is_some();
    let changed = (!given).then(|| changed_for(choice, false)).flatten();
    // The steps its end carries out where a person changed them, and
    // those of the same entry's exit after a spoken instruction.
    let carried = changed.as_ref().map(|changed| changed.steps.clone());
    let changed_after = if given {
        None
    } else {
        changed_for(choice, true)
    };
    let carried_after_instruction = changed_after.as_ref().map(|changed| changed.steps.clone());
    // What its end's steps run with: the profile's values, a step's own
    // over them (`workflow::step_values`), those of the exit it took: out
    // of the instruction's circle where the recording went on to a spoken
    // instruction.
    let read = if spoken { changed_after } else { changed };
    // What was typed goes as the same steps say; an end no exit made (a service,
    // the overlay's button) throws nothing away.
    let drops_typed = ended.is_some_and(|ended| match kept_here {
        Some(followed) => followed.kept.drops_typed(ended),
        None => {
            let by = MadeBy::of(inputs.stored);
            let here = || crate::workflow::make(entry_from, by.hold_ms, by.platform, by.library);
            let appends = |step: &Step| step.action == Action::AppendTyped;
            let lacks = |exit: &ExitSteps| !exit.steps.iter().any(appends);
            read.as_ref().is_some_and(lacks) && here().holds_typed()
        }
    });
    let exit = exit.unwrap_or_else(|| {
        let listed = crate::end_steps::ExitSteps::of_end(&end, layer.post_process_mode);
        match read {
            Some(changed) => changed.over(listed),
            None => listed,
        }
    });
    // Where the exit says nothing itself, the defaults of the workflow this
    // dictation runs with count: the one its recording kept, else its
    // profile's.
    let defaults = match kept_here {
        Some(followed) => crate::workflow::stored::defaults_in(&followed.kept),
        None => crate::workflow::stored::defaults_for(inputs.stored, &layer),
    };
    let taken = exit.values_in(&layer, &defaults);
    let mut settings = if taken.own {
        crate::app_profiles::with_values(inputs.stored, Some(&taken.values))
    } else {
        crate::app_profiles::with_values(inputs.stored, own_values)
    };
    let mut values = taken.values.clone();
    // Whether its end checks the names of the word lists: the steps of its
    // exit in a changed workflow say it, else the layer's switch (the one rule,
    // `word_list_check::names_checked`); every later reading of the
    // dictation's settings (`word_list_check::whom`) reads the answer.
    let step = match kept_here {
        _ if given => None,
        Some(followed) => {
            crate::workflow::stored::check_names::at_end_in(&followed.kept, choice, spoken, through)
        }
        None => names_step(inputs.stored, &layer, End::Choice(choice), spoken, through),
    };
    let check = crate::word_list_check::names_checked(step, values.word_list_llm_check);
    settings.word_list_llm_check = check;
    values.word_list_llm_check = check;
    let recognized_otherwise = taken.own
        && crate::profile_redo::transcription_differs(inputs.stored, &layer, &taken.values);
    let instruction_key = choice.after_instruction_key();
    // A new installation's end asks for post-processing (`end_keys`): once
    // the notice said that it isn't set up, such a dictation goes in as
    // dictated without asking anybody (`not_set_up_notice`).
    // A changed exit's steps say it; else the entry, as always.
    let asks = match &carried {
        Some(steps) => carried_post_processes(steps, &values),
        None => wants_post_processing(&values, instruction_key, end.post_processes),
    };
    let post_process =
        asks && !crate::not_set_up_notice::stays_quiet(&settings, instruction_key, &end.id);
    let AtEnd {
        collected,
        collected_ids,
        collected_tally,
        text_pieces,
        disabled_text_pieces,
        text_left,
    } = collected_at_end(
        inputs.collected,
        inputs.recording_began_ms,
        &values,
        taken.collected_context,
        taken.pieces.text.along,
    );
    DictationSnapshot {
        use_streaming_overlay: should_use_streaming_overlay(
            settings.overlay_style,
            inputs.streaming,
        ),
        settings,
        profile_id,
        values,
        with_context: post_process && taken.earlier_dictations,
        taken,
        instruction_key,
        post_process,
        end,
        choice: choice.clone(),
        spoken,
        ended_through,
        // A recognizing step with values of its own (another model, other
        // languages) transcribes the recording again with them, as an end
        // in another profile does.
        transcribed_with_end_values: inputs.transcribed_with_end_values || recognized_otherwise,
        session: inputs.session,
        cancel_generation: inputs.cancel_generation,
        collected,
        collected_ids,
        collected_tally,
        text_pieces,
        text_left,
        disabled_text_pieces,
        recording_began_ms: inputs.recording_began_ms,
        carried,
        carried_after_instruction,
        pressed: None,
        kept: KeptKeys::default(),
        drops_typed,
    }
}

/// What a dictation takes of the collection when its recording ends
/// ([`collected_at_end`]).
struct AtEnd {
    collected: Vec<ContextPiece>,
    collected_ids: Vec<String>,
    collected_tally: Tally,
    text_pieces: TextPieces,
    disabled_text_pieces: TextPieces,
    text_left: Tally,
}

/// DanyWhere: the pieces of `collection` a dictation with `values` keeps
/// for its post-processing: none where its end's steps don't let them go
/// along (`along`) or the profile never post-processes, so no
/// text is read out then. Beside them, how many context pieces there
/// were, for the pill, and the text pieces, which go in whatever the end
/// and the profile say where the exit's text rule takes them along
/// (`text_along`) and which the dictation reserves; all of it read
/// under one lock (`ContextCollection::take_at_end_since` the recording's
/// beginning, `began_ms`). A collection that
/// can't be read gives nothing, and the log says why, without a text.
fn collected_at_end(
    collection: &dyn CollectedPieces,
    began_ms: i64,
    values: &ProfileValues,
    along: bool,
    text_along: bool,
) -> AtEnd {
    let with_context = along && values.post_process_mode.allows();
    match collection.take_at_end_since(began_ms, with_context, text_along) {
        Ok(taken) => {
            let tally = if with_context {
                crate::collected_pill::tally_of(&taken.context)
            } else {
                taken.tally
            };
            AtEnd {
                collected: taken.context,
                collected_ids: taken.context_ids,
                collected_tally: tally,
                text_pieces: taken.text,
                disabled_text_pieces: taken.disabled,
                text_left: taken.text_left,
            }
        }
        Err(reason) => {
            log::warn!(
                "The collected context can't be read; the dictation goes on without it: {reason}"
            );
            AtEnd {
                collected: Vec::new(),
                collected_ids: Vec::new(),
                collected_tally: Tally::default(),
                text_pieces: TextPieces::default(),
                disabled_text_pieces: TextPieces::default(),
                text_left: Tally::default(),
            }
        }
    }
}

/// Whether the overlay of `style` shows a stream's working states.
pub fn should_use_streaming_overlay(style: OverlayStyle, is_streaming: bool) -> bool {
    style == OverlayStyle::Live && is_streaming
}

#[cfg(test)]
mod step_values_tests;

#[cfg(test)]
mod check_names_tests;
#[cfg(test)]
mod command_end_tests;
#[cfg(test)]
mod instruction_exit_tests;
#[cfg(test)]
mod no_end_key_tests;
#[cfg(test)]
mod no_exit_tests;
#[cfg(test)]
mod taken_exit_tests;
#[cfg(test)]
mod workflow_defaults_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start_keys::FACTORY_START_ID;

    /// The factory start shortcut as registered (`start_keys`).
    const START: &str = "start_key:start";
    use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};

    fn end_key(id: &str, append_text: &str, send_context: bool) -> EndKey {
        EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: format!("ctrl+option+{}", &id[..1]),
            append_text: append_text.to_string(),
            send_context,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }

    /// The defaults in use (Parakeet, never post-processing, the small
    /// overlay, the two built-in ends of `end_keys::with_builtin_ends`) and
    /// "mail" (Whisper, post-processing with an instruction key, the live
    /// overlay) with two ends of its own: "send" appends a line break,
    /// "quote" a quote mark; both send context.
    fn with_mail_profile() -> AppSettings {
        let mut settings = AppSettings {
            selected_model: "parakeet".to_string(),
            post_process_mode: crate::settings::PostProcessMode::Never,
            overlay_style: OverlayStyle::Minimal,
            ..crate::end_keys::with_builtin_ends(AppSettings::default())
        };
        ensure_profiles(&mut settings);
        let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |values| {
            values.selected_model = "whisper".to_string();
            values.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
            values.overlay_style = OverlayStyle::Live;
            values.end_keys.push(end_key("send", "\n", true));
            values.end_keys.push(end_key("quote", " (quoted)", true));
        });
        mail.apps = vec!["com.apple.mail".to_string()];
        settings.profiles.push(mail);
        settings
    }

    fn mail_values(settings: &AppSettings) -> ProfileValues {
        crate::profiles::values_of(settings, "mail").expect("mail")
    }

    /// A dictation started with the first start shortcut, ending as `end`,
    /// with `own` as its profile of its own (`None`: the one in use).
    fn snapshot(
        stored: &AppSettings,
        own: Option<ProfileValues>,
        end: EndChoice,
    ) -> DictationSnapshot {
        build(SnapshotInputs {
            stored,
            own_profile: own.map(|values| crate::app_profiles::DictationProfile {
                id: "mail".to_string(),
                values,
            }),
            end: &end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        })
    }

    #[test]
    fn the_snapshot_holds_the_dictation_profiles_values_not_those_in_use() {
        let stored = with_mail_profile();
        let mail = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Start(FACTORY_START_ID.to_string()),
        );
        assert_eq!(mail.profile_id, "mail");
        assert_eq!(mail.values.selected_model, "whisper");
        assert_eq!(mail.settings.selected_model, "whisper");
        assert_eq!(mail.settings.overlay_style, OverlayStyle::Live);
        // The profile in use and the stored profiles stay as they were.
        assert_eq!(mail.settings.active_profile_id, DEFAULT_PROFILE_ID);
        assert_eq!(mail.settings.profiles.len(), stored.profiles.len());

        let in_use = snapshot(
            &stored,
            None,
            EndChoice::Start(FACTORY_START_ID.to_string()),
        );
        assert_eq!(in_use.profile_id, DEFAULT_PROFILE_ID);
        assert_eq!(in_use.values.selected_model, "parakeet");
        assert_eq!(in_use.settings.selected_model, "parakeet");
    }

    #[test]
    fn the_end_shortcut_brings_its_append_text_and_context() {
        let stored = with_mail_profile();
        let sent = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Key("send".to_string()).with_instruction_key(),
        );
        assert_eq!(sent.end.id, "send");
        assert_eq!(sent.end.append_text, "\n");
        assert!(sent.post_process);
        assert!(sent.with_context);
    }

    #[test]
    fn a_profile_of_its_own_with_post_processing_off_does_not_post_process() {
        let stored = with_mail_profile();
        let mut mail = mail_values(&stored);
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
        let sent = snapshot(
            &stored,
            Some(mail),
            EndChoice::Key("send".to_string()).with_instruction_key(),
        );
        assert_eq!(sent.end.id, "send");
        assert!(!sent.post_process);
        assert!(!sent.with_context);
    }

    #[test]
    fn the_dictation_and_its_redo_agree_whether_it_was_post_processed() {
        // Every mode, with an instruction key or without, and the profile in
        // use or one of its own: the redo for another profile counts the
        // entry as post-processed exactly when the dictation post-processed
        // it. So it redoes the post-processing for a target that
        // post-processes only when the dictation didn't, and for one that
        // doesn't only when it did.
        use crate::profile_redo::{redo_from_with_instruction, RedoFrom};
        use crate::settings::PostProcessMode::*;
        for mode in [Never, WithInstructionKey, Always] {
            for instruction_key in [true, false] {
                for own in [false, true] {
                    let mut stored = with_mail_profile();
                    stored.post_process_mode = mode;
                    let mut mail = mail_values(&stored);
                    mail.post_process_mode = mode;
                    let start = EndChoice::Start(FACTORY_START_ID.to_string());
                    let end = if instruction_key {
                        start.with_instruction_key()
                    } else {
                        start
                    };
                    let made = snapshot(&stored, own.then_some(mail), end);
                    let case =
                        format!("{mode:?}, instruction key {instruction_key}, own profile {own}");
                    assert_eq!(
                        made.post_process,
                        mode.post_processes(instruction_key),
                        "{case}"
                    );
                    assert_eq!(made.instruction_key, instruction_key, "{case}");

                    // A target like the dictation's profile that always
                    // post-processes, and one that never does.
                    let mut posting = made.values.clone();
                    posting.post_process_mode = Always;
                    let mut plain = made.values.clone();
                    plain.post_process_mode = Never;
                    let redo_into = |target: &ProfileValues| {
                        redo_from_with_instruction(
                            &stored,
                            &made.values,
                            target,
                            &made.end,
                            &made.end,
                            made.instruction_key,
                        )
                    };
                    let expected = |redone: bool| {
                        if redone {
                            RedoFrom::PostProcessing
                        } else {
                            RedoFrom::Nothing
                        }
                    };
                    assert_eq!(
                        redo_into(&posting),
                        expected(!made.post_process),
                        "{case}: into a profile that post-processes"
                    );
                    assert_eq!(
                        redo_into(&plain),
                        expected(made.post_process),
                        "{case}: into a profile that doesn't"
                    );
                }
            }
        }
    }

    #[test]
    fn context_goes_along_only_with_post_processing() {
        let stored = with_mail_profile();
        let quoted = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Key("quote".to_string()),
        );
        assert_eq!(quoted.end.id, "quote");
        assert!(quoted.end.send_context);
        assert!(!quoted.post_process);
        assert!(!quoted.with_context);
    }

    #[test]
    fn what_was_read_when_the_recording_ended_is_kept() {
        let stored = with_mail_profile();
        let end = EndChoice::Start(FACTORY_START_ID.to_string());
        let read = |own: Option<ProfileValues>, streaming: bool| {
            build(SnapshotInputs {
                recording_began_ms: 0,
                stored: &stored,
                own_profile: own.map(|values| crate::app_profiles::DictationProfile {
                    id: "mail".to_string(),
                    values,
                }),
                end: &end,
                binding_id: START,
                transcribed_with_end_values: true,
                streaming,
                session: 7,
                cancel_generation: 3,
                collected: &crate::context_collection::NoCollection,
            })
        };
        let live = read(Some(mail_values(&stored)), true);
        assert!(live.transcribed_with_end_values);
        assert_eq!(live.session, 7);
        assert_eq!(live.cancel_generation, 3);
        // The dictation profile's live overlay while a stream runs.
        assert!(live.use_streaming_overlay);
        assert!(!read(Some(mail_values(&stored)), false).use_streaming_overlay);
        // The small overlay of the profile in use shows no stream.
        assert!(!read(None, true).use_streaming_overlay);
    }

    #[test]
    fn a_saved_dictation_remembers_its_profile_and_end() {
        let stored = with_mail_profile();
        let sent = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Key("send".to_string()),
        );
        let made = sent.made_with(42);
        assert_eq!(made.entry_id, 42);
        assert_eq!(made.profile_id, "mail");
        assert_eq!(made.values, mail_values(&stored));
        assert_eq!(made.end.id, "send");
    }

    // DanyWhere: a dictation with a spoken instruction post-processes unless
    // its profile never does (strand Z1; F2 i; variant b).

    #[test]
    fn the_instruction_key_post_processes_unless_never() {
        use crate::settings::PostProcessMode::*;
        let values = |mode| ProfileValues {
            post_process_mode: mode,
            ..ProfileValues::default()
        };
        assert!(wants_post_processing(
            &values(WithInstructionKey),
            true,
            false
        ));
        assert!(!wants_post_processing(
            &values(WithInstructionKey),
            false,
            false
        ));
        assert!(wants_post_processing(&values(Always), false, false));
        assert!(!wants_post_processing(&values(Never), true, false));
    }

    #[test]
    fn with_a_spoken_instruction_an_end_without_post_processing_post_processes() {
        let stored = with_mail_profile();
        // "quote" doesn't post-process but asks for context.
        let quoted = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Key("quote".to_string()),
        );
        assert!(!quoted.post_process);
        assert!(!quoted.with_context);
        let instructed = quoted.with_spoken_instruction(true);
        assert!(instructed.post_process);
        assert!(
            instructed.with_context,
            "as the end says, now that it post-processes"
        );
        assert!(
            instructed.use_streaming_overlay,
            "the live overlay as at the cut"
        );
        assert_eq!(instructed.end.id, "quote");
        assert_eq!(instructed.end.append_text, " (quoted)");
    }

    #[test]
    fn with_a_spoken_instruction_an_end_without_context_sends_none() {
        let stored = with_mail_profile();
        let plain = snapshot(
            &stored,
            Some(mail_values(&stored)),
            EndChoice::Start(FACTORY_START_ID.to_string()),
        )
        .with_spoken_instruction(false);
        assert!(plain.post_process, "whatever its end says");
        assert!(!plain.with_context);
        assert!(!plain.use_streaming_overlay);
    }

    // ---- Variant b (user, 2026-11-26): the profile's mode decides --------

    /// The defaults in use with `mode`, an instruction key ⇥ and the two
    /// built-in ends ("plain" without context, "post_process" with it).
    fn in_mode(mode: crate::settings::PostProcessMode) -> AppSettings {
        let mut settings = crate::end_keys::with_builtin_ends(AppSettings::default());
        settings.post_process_mode = mode;
        settings.instruction_keys = vec![EndKey {
            id: "tab".to_string(),
            shortcut: "tab".to_string(),
            append_text: " ".to_string(),
            send_context: true,
            ..Default::default()
        }];
        for end in &mut settings.end_keys {
            end.send_context = end.id == crate::end_keys::POST_PROCESS_ID;
        }
        settings
    }

    fn ended(settings: &AppSettings, end: EndChoice) -> DictationSnapshot {
        snapshot(settings, None, end)
    }

    fn after_instruction_key(id: &str) -> EndChoice {
        EndChoice::AfterInstructionKey(Box::new(EndChoice::Key(id.to_string())))
    }

    /// The way out while another app holds the keys (`key_lock`): nothing
    /// after the text, and post-processing as the profile says.
    #[test]
    fn the_end_that_only_inserts_appends_nothing_whatever_the_ends_do() {
        use crate::settings::PostProcessMode::{Always, WithInstructionKey};
        for (mode, post_processes) in [(WithInstructionKey, false), (Always, true)] {
            let only = ended(&in_mode(mode), EndChoice::InsertOnly);
            assert_eq!(only.end.id, crate::end_keys::INSERT_ONLY_ID);
            assert_eq!(only.end.append_text, "");
            assert_eq!(only.post_process, post_processes);
        }
    }

    #[test]
    fn with_the_instruction_key_mode_only_an_instruction_key_post_processes() {
        use crate::end_keys::{PLAIN_ID, POST_PROCESS_ID};
        let settings = in_mode(crate::settings::PostProcessMode::WithInstructionKey);
        for id in [PLAIN_ID, POST_PROCESS_ID] {
            let direct = ended(&settings, EndChoice::Key(id.to_string()));
            assert!(!direct.post_process, "{id}");
            assert!(!direct.with_context, "{id}");
            assert!(!direct.instruction_key, "{id}");
        }
        let after = ended(&settings, after_instruction_key(POST_PROCESS_ID));
        assert!(after.post_process);
        assert!(after.with_context, "as its end says");
        assert!(after.instruction_key);
        assert_eq!(after.end.id, POST_PROCESS_ID);
        let plain = ended(&settings, after_instruction_key(PLAIN_ID));
        assert!(plain.post_process);
        assert!(!plain.with_context, "as its end says");
    }

    #[test]
    fn a_held_instruction_key_ends_post_processed_with_its_own_values() {
        let settings = in_mode(crate::settings::PostProcessMode::WithInstructionKey);
        let held = ended(&settings, EndChoice::Instruction("tab".to_string()));
        assert!(held.post_process);
        assert!(held.with_context);
        assert_eq!(held.end.id, "instruction:tab");
        assert_eq!(held.end.append_text, " ");
    }

    #[test]
    fn always_post_processes_every_dictation() {
        let settings = in_mode(crate::settings::PostProcessMode::Always);
        let direct = ended(
            &settings,
            EndChoice::Key(crate::end_keys::POST_PROCESS_ID.to_string()),
        );
        assert!(direct.post_process);
        assert!(direct.with_context);
        assert!(!direct.instruction_key);
    }

    #[test]
    fn never_post_processes_nothing_not_even_after_an_instruction_key() {
        let settings = in_mode(crate::settings::PostProcessMode::Never);
        for end in [
            after_instruction_key(crate::end_keys::POST_PROCESS_ID),
            EndChoice::Instruction("tab".to_string()),
        ] {
            let snapshot = ended(&settings, end.clone());
            assert!(!snapshot.post_process, "{end:?}");
            assert!(!snapshot.with_context, "{end:?}");
        }
        let instructed = ended(
            &settings,
            EndChoice::Key(crate::end_keys::POST_PROCESS_ID.to_string()),
        )
        .with_spoken_instruction(false);
        assert!(!instructed.post_process, "no text goes to a provider");
        assert!(!instructed.with_context);
    }

    #[test]
    fn a_spoken_instruction_counts_as_an_instruction_key() {
        let settings = in_mode(crate::settings::PostProcessMode::WithInstructionKey);
        let instructed = ended(
            &settings,
            EndChoice::Key(crate::end_keys::PLAIN_ID.to_string()),
        )
        .with_spoken_instruction(false);
        assert!(instructed.post_process);
        assert!(instructed.instruction_key);
        assert!(instructed.made_with(7).instruction_key, "a redo knows it");
    }

    /// The entry a dictation saved knows its recording session, which a
    /// redo of it counts its audio for (`profile_redo::MadeWith::session`).
    #[test]
    fn what_a_dictation_was_made_with_names_its_session() {
        let settings = in_mode(crate::settings::PostProcessMode::WithInstructionKey);
        let snapshot = ended(
            &settings,
            EndChoice::Key(crate::end_keys::PLAIN_ID.to_string()),
        );
        assert_eq!(snapshot.made_with(7).session, Some(snapshot.session));
    }

    // ---- The box "Post-process" of an end or hold shortcut (user,
    // 2026-12-06, question 1 (a) of sidecar qa 2026-12-06_0545) ----------

    /// [`in_mode`] with a third end "polish" (⌥↩, a paragraph, context)
    /// whose box is set, and the box set on the first hold shortcut.
    fn with_polish(mode: crate::settings::PostProcessMode) -> AppSettings {
        let mut settings = in_mode(mode);
        settings.end_keys.push(EndKey {
            id: "polish".to_string(),
            shortcut: "option+return".to_string(),
            append_text: r"\n\n".to_string(),
            send_context: true,
            post_processes: true,
            ..Default::default()
        });
        settings.hold_keys[0].post_processes = true;
        settings.hold_keys[0].send_context = true;
        settings
    }

    #[test]
    fn on_request_an_end_with_the_box_post_processes_without_an_instruction_key() {
        let settings = with_polish(crate::settings::PostProcessMode::WithInstructionKey);
        let polished = ended(&settings, EndChoice::Key("polish".to_string()));
        assert!(polished.post_process);
        assert!(polished.with_context, "as its end says");
        assert!(!polished.instruction_key, "no instruction key was pressed");
        assert_eq!(polished.end.id, "polish");
        for id in [crate::end_keys::PLAIN_ID, crate::end_keys::POST_PROCESS_ID] {
            let direct = ended(&settings, EndChoice::Key(id.to_string()));
            assert!(!direct.post_process, "{id} has no box");
        }
    }

    #[test]
    fn on_request_a_released_hold_shortcut_with_the_box_post_processes() {
        let settings = with_polish(crate::settings::PostProcessMode::WithInstructionKey);
        let boxed = settings.hold_keys[0].id.clone();
        let plain = settings.hold_keys[1].id.clone();
        let held = ended(&settings, EndChoice::Held(boxed));
        assert!(held.post_process);
        assert!(held.with_context);
        assert!(!ended(&settings, EndChoice::Held(plain)).post_process);
    }

    /// A hold shortcut held while the last dictation was worked on, and another
    /// profile in front as its recording began: the run names the end by the id of
    /// the profile it was pressed in, which this one doesn't have.
    #[test]
    fn a_hold_shortcut_named_by_another_profile_post_processes_as_its_key_does_here() {
        let on_request = crate::settings::PostProcessMode::WithInstructionKey;
        let of_the_other = EndChoice::Held("hold_of_the_other".to_string());
        let settings = with_polish(on_request);
        let here = EndChoice::Held(settings.hold_keys[0].id.clone());
        let asked = [here, of_the_other].map(|end| ended(&settings, end));
        let does = asked.map(|one| (one.post_process, one.with_context, one.end.id));
        assert_eq!(does[1], does[0]);
    }

    #[test]
    fn never_and_always_decide_without_the_box() {
        use crate::settings::PostProcessMode::*;
        let never = with_polish(Never);
        let polished = ended(&never, EndChoice::Key("polish".to_string()));
        assert!(!polished.post_process, "no text goes to a provider");
        assert!(!polished.with_context);
        let always = with_polish(Always);
        assert!(
            ended(
                &always,
                EndChoice::Key(crate::end_keys::PLAIN_ID.to_string())
            )
            .post_process
        );
    }

    #[test]
    fn the_box_asks_as_an_instruction_key_does() {
        use crate::settings::PostProcessMode::*;
        let values = |mode| ProfileValues {
            post_process_mode: mode,
            ..ProfileValues::default()
        };
        assert!(wants_post_processing(
            &values(WithInstructionKey),
            false,
            true
        ));
        assert!(wants_post_processing(
            &values(WithInstructionKey),
            true,
            true
        ));
        assert!(!wants_post_processing(&values(Never), false, true));
        assert!(wants_post_processing(&values(Always), false, false));
    }

    // ---- The collected context ------------------------------------------

    /// A collection that holds `pieces`, or fails to be read with `fails`,
    /// and counts how often it was read.
    struct Collection {
        pieces: Vec<ContextPiece>,
        fails: Option<&'static str>,
        reads: std::sync::atomic::AtomicUsize,
    }

    impl Collection {
        fn holding(pieces: Vec<ContextPiece>) -> Self {
            Self {
                pieces,
                fails: None,
                reads: Default::default(),
            }
        }

        fn reads(&self) -> usize {
            self.reads.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl CollectedPieces for Collection {
        fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match self.fails {
                Some(reason) => Err(reason.to_string()),
                None => Ok(self.pieces.clone()),
            }
        }

        fn tally(&self) -> Result<Tally, String> {
            match self.fails {
                Some(reason) => Err(reason.to_string()),
                None => Ok(crate::collected_pill::tally_of(&self.pieces)),
            }
        }
    }

    fn two_pieces() -> Vec<ContextPiece> {
        vec![
            ContextPiece {
                text: "Treffen am Hafen um acht, Gruß Wiebke".to_string(),
                app: Some("Postfach".to_string()),
            },
            ContextPiece {
                text: "Liste: Seile, Laterne".to_string(),
                app: None,
            },
        ]
    }

    /// The dictation of [`snapshot`] in "mail", whose end "send" has the
    /// two boxes as given, taking its pieces from `collection`.
    fn ended_in_mail(
        send_context: bool,
        send_collected: bool,
        end: EndChoice,
        collection: &dyn CollectedPieces,
    ) -> DictationSnapshot {
        let stored = with_mail_profile();
        let mut mail = mail_values(&stored);
        for end in &mut mail.end_keys {
            end.send_context = send_context;
            end.send_collected_context = send_collected;
        }
        build(SnapshotInputs {
            recording_began_ms: 0,
            stored: &stored,
            own_profile: Some(crate::app_profiles::DictationProfile {
                id: "mail".to_string(),
                values: mail,
            }),
            end: &end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: collection,
        })
    }

    #[test]
    fn the_end_says_whether_the_collected_context_goes_along_beside_send_context() {
        for send_context in [false, true] {
            for send_collected in [false, true] {
                let collection = Collection::holding(two_pieces());
                let snapshot = ended_in_mail(
                    send_context,
                    send_collected,
                    EndChoice::Key("send".to_string()).with_instruction_key(),
                    &collection,
                );
                let case = format!("context {send_context}, collected {send_collected}");
                assert!(snapshot.post_process, "{case}");
                assert_eq!(snapshot.with_context, send_context, "{case}");
                let expected = if send_collected {
                    two_pieces()
                } else {
                    Vec::new()
                };
                assert_eq!(snapshot.pieces_to_send(), expected, "{case}");
                // Read only where they may go along.
                assert_eq!(collection.reads(), usize::from(send_collected), "{case}");
            }
        }
    }

    #[test]
    fn a_dictation_that_does_not_post_process_takes_no_pieces() {
        // Ended without asking, in a profile that post-processes on request.
        let collection = Collection::holding(two_pieces());
        let asked_nothing =
            ended_in_mail(true, true, EndChoice::Key("send".to_string()), &collection);
        assert!(!asked_nothing.post_process);
        assert!(asked_nothing.pieces_to_send().is_empty());
        // A profile that never post-processes doesn't even read them.
        let stored = with_mail_profile();
        let mut mail = mail_values(&stored);
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
        let never = Collection::holding(two_pieces());
        let snapshot = build(SnapshotInputs {
            recording_began_ms: 0,
            stored: &stored,
            own_profile: Some(crate::app_profiles::DictationProfile {
                id: "mail".to_string(),
                values: mail,
            }),
            end: &EndChoice::Key("send".to_string()).with_instruction_key(),
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &never,
        });
        assert!(!snapshot.post_process);
        assert!(snapshot.pieces_to_send().is_empty());
        assert!(snapshot.collected.is_empty());
        assert_eq!(never.reads(), 0);
    }

    /// The collection's file in memory, for a real collection.
    #[derive(Default)]
    struct MemoryFile(std::sync::Mutex<Option<Vec<u8>>>);

    impl crate::context_collection::CollectionFile for MemoryFile {
        fn read(&self) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, bytes: &[u8]) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(bytes.to_vec());
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
        fn set_aside(&self) -> Result<String, String> {
            Err("not in this test".to_string())
        }
        fn remove_set_aside(&self) -> Result<usize, String> {
            Ok(0)
        }
        fn count_set_aside(&self) -> Result<usize, String> {
            Ok(0)
        }
    }

    /// A real collection holding `pieces` in their roles.
    fn collection_of(
        pieces: &[(&ContextPiece, crate::context_collection::Role)],
    ) -> crate::context_collection::ContextCollection {
        let (collection, _) =
            crate::context_collection::ContextCollection::load(Box::<MemoryFile>::default());
        for (index, (piece, role)) in pieces.iter().enumerate() {
            collection
                .add_as(
                    crate::context_collection::NewPiece {
                        text: piece.text.clone(),
                        app_name: piece.app.clone(),
                        ..Default::default()
                    },
                    *role,
                    1_797_000_000_000 + index as i64,
                )
                .unwrap();
        }
        collection
    }

    #[test]
    fn only_context_pieces_go_along_and_text_pieces_leave_the_request_as_it_was() {
        use crate::context_collection::Role;
        let [first, second] = two_pieces().try_into().unwrap();
        let text = ContextPiece {
            text: "Ein Absatz zum Einfügen".to_string(),
            app: Some("Notizen".to_string()),
        };
        let end = || EndChoice::Key("send".to_string()).with_instruction_key();
        // Context and text pieces mixed: the context alone goes along,
        // and the pill counts it alone.
        let mixed = collection_of(&[
            (&first, Role::Context),
            (&text, Role::Text),
            (&second, Role::Context),
        ]);
        let context_only = collection_of(&[(&first, Role::Context), (&second, Role::Context)]);
        let with_text = ended_in_mail(true, true, end(), &mixed);
        let without = ended_in_mail(true, true, end(), &context_only);
        assert_eq!(with_text.pieces_to_send(), two_pieces());
        assert_eq!(with_text.pieces_to_send(), without.pieces_to_send());
        assert_eq!(with_text.collected_tally, without.collected_tally);
        // Text pieces alone: what goes out is what goes out without a
        // collection, for every provider, since every request takes its
        // pieces from here.
        let text_only = collection_of(&[(&text, Role::Text)]);
        let only_text = ended_in_mail(true, true, end(), &text_only);
        let none = ended_in_mail(true, true, end(), &crate::context_collection::NoCollection);
        assert!(only_text.pieces_to_send().is_empty());
        assert_eq!(only_text.pieces_to_send(), none.pieces_to_send());
        assert_eq!(only_text.collected, none.collected);
        assert_eq!(only_text.collected_tally, none.collected_tally);
        assert_eq!(only_text.pieces_go(), none.pieces_go());
    }

    #[test]
    fn removed_pieces_go_nowhere_and_come_back_from_the_next_recording_on() {
        use crate::context_collection::{BroughtBack, Role};
        let [first, second] = two_pieces().try_into().unwrap();
        let end = || EndChoice::Key("send".to_string()).with_instruction_key();
        // These recordings began at 0; the pieces come back so many
        // milliseconds later.
        for (after_ms, goes) in [(1, false), (0, true)] {
            let collection = collection_of(&[(&first, Role::Context), (&second, Role::Text)]);
            let removal = collection.clear().unwrap().removal.unwrap();
            let gone = ended_in_mail(true, true, end(), &collection);
            assert!(gone.pieces_to_send().is_empty() && gone.text_pieces.is_empty());
            assert!(gone.disabled_text_pieces.is_empty());
            assert!(matches!(
                collection.bring_back(removal, after_ms),
                Ok(BroughtBack::Pieces { pieces: 2, .. })
            ));
            let back = ended_in_mail(true, true, end(), &collection);
            assert_eq!(!back.pieces_to_send().is_empty(), goes);
            assert_eq!(!back.text_pieces.is_empty(), goes);
        }
    }

    #[test]
    fn a_spoken_instruction_takes_the_pieces_of_the_end_of_its_recording() {
        // Not asking at the end of the text, then an instruction spoken: it
        // post-processes, with the pieces as the recording's end had them.
        let collection = Collection::holding(two_pieces());
        let snapshot = ended_in_mail(false, true, EndChoice::Key("send".to_string()), &collection);
        assert!(snapshot.pieces_to_send().is_empty());
        let instructed = snapshot.with_spoken_instruction(false);
        assert!(instructed.post_process);
        assert_eq!(instructed.pieces_to_send(), two_pieces());
    }

    #[test]
    fn a_collection_that_cannot_be_read_leaves_the_dictation_without_pieces() {
        let broken = Collection {
            pieces: two_pieces(),
            fails: Some("the collection's lock is gone"),
            reads: Default::default(),
        };
        let snapshot = ended_in_mail(
            true,
            true,
            EndChoice::Key("send".to_string()).with_instruction_key(),
            &broken,
        );
        assert!(snapshot.post_process);
        assert!(snapshot.with_context);
        assert!(snapshot.pieces_to_send().is_empty());
        assert_eq!(broken.reads(), 1);
    }

    // DanyWhere: the pill keeps what the dictation took (`collected_pill`).
    #[test]
    fn the_pill_gets_the_pieces_at_the_end_for_each_combination_of_the_two_boxes() {
        // "Treffen am Hafen um acht, Gruß Wiebke" and "Liste: Seile, Laterne".
        let taken = Tally {
            pieces: 2,
            chars: 37 + 21,
        };
        for send_context in [false, true] {
            for send_collected in [false, true] {
                for asks in [false, true] {
                    let collection = Collection::holding(two_pieces());
                    let end = if asks {
                        EndChoice::Key("send".to_string()).with_instruction_key()
                    } else {
                        EndChoice::Key("send".to_string())
                    };
                    let snapshot = ended_in_mail(send_context, send_collected, end, &collection);
                    let case = format!(
                        "context {send_context}, collected {send_collected}, post-processes {asks}"
                    );
                    assert_eq!(snapshot.post_process, asks, "{case}");
                    // Plain exactly where the pieces go along.
                    assert_eq!(snapshot.pieces_go(), send_collected && asks, "{case}");
                    assert_eq!(
                        snapshot.pieces_go(),
                        !snapshot.pieces_to_send().is_empty(),
                        "{case}"
                    );
                    // Counted either way, crossed out or plain.
                    assert_eq!(snapshot.collected_tally, taken, "{case}");
                    // No text read out where they can't go along.
                    assert_eq!(collection.reads(), usize::from(send_collected), "{case}");
                }
            }
        }
    }

    #[test]
    fn a_held_shortcut_whose_release_ends_the_dictation_decides_with_its_own_boxes() {
        let taken = crate::collected_pill::tally_of(&two_pieces());
        for post_processes in [false, true] {
            for send_collected in [false, true] {
                let stored = with_mail_profile();
                let mut mail = mail_values(&stored);
                mail.hold_keys = vec![EndKey {
                    post_processes,
                    send_collected_context: send_collected,
                    ..end_key("hold", "", false)
                }];
                // The end shortcuts would send them: the hold's own box counts.
                for end in &mut mail.end_keys {
                    end.send_collected_context = true;
                }
                let collection = Collection::holding(two_pieces());
                let snapshot = build(SnapshotInputs {
                    recording_began_ms: 0,
                    stored: &stored,
                    own_profile: Some(crate::app_profiles::DictationProfile {
                        id: "mail".to_string(),
                        values: mail,
                    }),
                    end: &EndChoice::Held("hold".to_string()),
                    binding_id: "hold_key:hold",
                    transcribed_with_end_values: false,
                    streaming: false,
                    session: 1,
                    cancel_generation: 0,
                    collected: &collection,
                });
                let case = format!("post-processes {post_processes}, collected {send_collected}");
                assert_eq!(snapshot.post_process, post_processes, "{case}");
                assert_eq!(
                    snapshot.pieces_go(),
                    post_processes && send_collected,
                    "{case}"
                );
                assert_eq!(snapshot.collected_tally, taken, "{case}");
            }
        }
    }

    #[test]
    fn the_pill_counts_the_pieces_a_never_post_processing_profile_leaves_behind() {
        let stored = with_mail_profile();
        let mut mail = mail_values(&stored);
        mail.post_process_mode = crate::settings::PostProcessMode::Never;
        let never = Collection::holding(two_pieces());
        let snapshot = build(SnapshotInputs {
            recording_began_ms: 0,
            stored: &stored,
            own_profile: Some(crate::app_profiles::DictationProfile {
                id: "mail".to_string(),
                values: mail,
            }),
            end: &EndChoice::Key("send".to_string()).with_instruction_key(),
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &never,
        });
        assert!(!snapshot.pieces_go());
        assert_eq!(snapshot.collected_tally.pieces, 2);
        assert_eq!(never.reads(), 0);
    }

    #[test]
    fn a_spoken_instruction_turns_the_pieces_plain() {
        let collection = Collection::holding(two_pieces());
        let snapshot = ended_in_mail(false, true, EndChoice::Key("send".to_string()), &collection);
        assert!(!snapshot.pieces_go());
        let instructed = snapshot.with_spoken_instruction(false);
        assert!(instructed.pieces_go());
        assert_eq!(instructed.collected_tally.pieces, 2);
    }

    #[test]
    fn a_collection_that_cannot_be_counted_leaves_the_pill_empty() {
        for send_collected in [false, true] {
            let broken = Collection {
                pieces: two_pieces(),
                fails: Some("the collection's lock is gone"),
                reads: Default::default(),
            };
            let snapshot = ended_in_mail(
                true,
                send_collected,
                EndChoice::Key("send".to_string()).with_instruction_key(),
                &broken,
            );
            assert_eq!(snapshot.collected_tally, Tally::default());
            assert!(snapshot.post_process);
        }
    }

    // ---- Where context can go along (the settings' `contextReach`) ------

    /// One line of `context_reach_cases.json`, the table the settings page's
    /// `contextReach` (`src/lib/endKeys.ts`) is tested against too.
    #[derive(serde::Deserialize)]
    struct ReachCase {
        mode: crate::settings::PostProcessMode,
        kind: String,
        post_processes: bool,
        instruction_shortcut: String,
        expected: String,
    }

    #[derive(serde::Deserialize)]
    struct ReachTable {
        cases: Vec<ReachCase>,
    }

    /// The level of `case`: its mode, an end "e" and a hold shortcut "h"
    /// with its box, the instruction shortcuts it names, each shortcut with
    /// both kinds of context ticked.
    fn reach_level(case: &ReachCase) -> AppSettings {
        let entry = |id: &str, shortcut: &str| EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            send_context: true,
            send_collected_context: true,
            post_processes: case.post_processes,
            ..Default::default()
        };
        let mut settings = AppSettings {
            post_process_mode: case.mode,
            ..crate::end_keys::with_builtin_ends(AppSettings::default())
        };
        settings.end_keys = vec![entry("e", "ctrl+e")];
        settings.hold_keys = vec![entry("h", "ctrl+h")];
        settings.instruction_keys = match case.instruction_shortcut.as_str() {
            "none" => Vec::new(),
            "without_keys" => vec![entry("silent", "")],
            "with_keys" => vec![entry("tab", "tab")],
            other => panic!("instruction_shortcut {other}"),
        };
        ensure_profiles(&mut settings);
        settings
    }

    /// Whether both kinds of context go along with the dictation `end`
    /// gives in `stored`, in the defaults (`own` none) or in a profile of
    /// its own with the same values; they always agree here, since both
    /// boxes are ticked.
    fn context_goes(stored: &AppSettings, own: bool, end: &EndChoice, case: &str) -> bool {
        let collection = Collection::holding(two_pieces());
        let own_profile = own.then(|| crate::app_profiles::DictationProfile {
            id: "mail".to_string(),
            values: ProfileValues::from_settings(stored),
        });
        let snapshot = build(SnapshotInputs {
            recording_began_ms: 0,
            stored,
            own_profile,
            end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &collection,
        });
        assert!(
            ["e", "hold:h", "instruction:tab"].contains(&snapshot.end.id.as_str()),
            "{case}: ended as {}",
            snapshot.end.id
        );
        let pieces = !snapshot.pieces_to_send().is_empty();
        assert_eq!(snapshot.with_context, pieces, "{case}");
        pieces
    }

    #[test]
    fn context_goes_along_as_the_settings_page_says() {
        let table: ReachTable =
            serde_json::from_str(include_str!("context_reach_cases.json")).expect("the table");
        assert!(table.cases.len() > 30, "too few cases");
        for case in &table.cases {
            let stored = reach_level(case);
            let direct = match case.kind.as_str() {
                "end" => EndChoice::Key("e".to_string()),
                "hold" => EndChoice::Held("h".to_string()),
                "instruction" => EndChoice::Instruction("tab".to_string()),
                other => panic!("kind {other}"),
            };
            let after = direct.clone().with_instruction_key();
            let instruction_pressable = stored
                .instruction_keys
                .iter()
                .any(|key| !key.shortcut.trim().is_empty());
            for own in [false, true] {
                let name = format!(
                    "{:?} {} box {} instruction {} own profile {own}",
                    case.mode, case.kind, case.post_processes, case.instruction_shortcut
                );
                let answer = if context_goes(&stored, own, &direct, &name) {
                    "yes"
                } else if instruction_pressable && context_goes(&stored, own, &after, &name) {
                    "after_instruction"
                } else {
                    "never"
                };
                assert_eq!(answer, case.expected, "{name}");
            }
        }
    }

    #[test]
    fn live_overlay_uses_streaming_states_only_for_streaming_models() {
        assert!(should_use_streaming_overlay(OverlayStyle::Live, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::Live, false));
        assert!(!should_use_streaming_overlay(OverlayStyle::Minimal, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::None, true));
    }
}
