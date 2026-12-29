//! What the page "Workflow" shows of the defaults or of one profile: the
//! workflow that runs (`stored::runs`: the stored one, changed on the page
//! too, else the one today's lists make, `from_lists`), unfolded
//! for the drawing ([`diagram`]), what becomes of the pieces in the whole
//! workflow and where an exit differs, the entries of the lists left out,
//! and the hints of the checks, a press this system doesn't register among
//! them (`registration`: Wayland without a keyboard library, macOS without
//! Accessibility's library, a key Windows can't take).

use std::collections::{BTreeSet, HashSet};

use serde::Serialize;
use specta::Type;

use super::checks::{check, CheckContext, Need, Problem};
use super::diagram::{diagram, unreached, Unreached, WorkflowDiagram};
use super::from_lists::Made;
use super::model::{After, Exit, On, PieceRule, Pieces, Workflow, OTHER_KEY};
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};

/// One layer's workflow as the page shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowView {
    /// A profile follows the defaults' workflow, so a change of theirs is
    /// one of its too (it does, or has a whole one of its own, user, 518 a:
    /// `stored::holds_own`, also where that equals theirs today); always
    /// false for the defaults.
    pub follows_defaults: bool,
    /// The hold time.
    pub hold_ms: u32,
    /// What becomes of the pieces in the whole workflow.
    pub pieces: PiecesView,
    pub diagram: WorkflowDiagram,
    /// Where a transition's exit differs from [`Self::pieces`], by exit id.
    pub exit_pieces: Vec<ExitPiecesView>,
    /// The exits whose press this system doesn't register with the
    /// settings' keyboard library: they stay in the workflow, and don't work
    /// here.
    pub unregistered: Vec<String>,
    /// The states of [`Self::diagram`] nothing leads to here: no key that
    /// comes to DanyWhere on this system, and no command from outside
    /// ([`unreached`]). Drawn grey, with the lines there.
    pub unreached_states: Vec<u32>,
    /// The transitions of [`Self::diagram`] that never happen here: a press
    /// that isn't registered, and every way out of a state nothing leads
    /// to. Drawn grey.
    pub unreached_transitions: Vec<u32>,
    /// The states of [`Self::diagram`] in which a recording runs that no key
    /// ends with its text here: "Insert" on the overlay and in the tray's
    /// menu does ([`super::without_end`]).
    pub without_end: Vec<super::without_end::CircleWithoutEnd>,
    /// The boxes that don't run, each where it doesn't, with what it lacks
    /// ([`super::runnable`]).
    pub not_running: Vec<super::runnable::NotRunning>,
    /// The states of [`Self::diagram`] no key that comes to DanyWhere here
    /// leads back to rest from, also over others ([`super::dead_ends`]), each
    /// with where an exit can be added that does ([`super::mend`]).
    pub no_way_to_rest: Vec<super::mend::StateWithoutRest>,
    /// The entries of the lists left out, in the lists' order.
    pub left_out: Vec<WorkflowLeftOut>,
    /// What the checks found, beside the presses not registered here.
    pub hints: Vec<WorkflowHint>,
    /// Why no key of the workflow is heard on this computer, if so.
    pub keys_unheard: Option<WorkflowKeysUnheard>,
    /// The prompts the steps may name, by id.
    pub prompts: Vec<WorkflowPrompt>,
    /// The layer's key that cancels a recording, outside the workflow and
    /// in every circle where a recording runs (the drawing's corner); none
    /// where it has none.
    pub cancel_keys: Option<String>,
}

/// Why no key of a workflow is heard on this computer, whatever the
/// registration of one key says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowKeysUnheard {
    /// The settings' keyboard library is none: DanyWhere registers no key,
    /// and the commands from outside start and end a dictation.
    NoLibrary,
    /// Linux on Wayland with the system's shortcuts: the desktop hands the
    /// keys out (`key_test::reason`'s `Unheard::Desktop`).
    Desktop,
}

/// One kind of pieces' rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PieceRuleView {
    pub along: bool,
    /// `disabled`, `removed`, `kept`, or a name this version doesn't know.
    pub after: String,
}

/// The text pieces' and the context's rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PiecesView {
    pub text: PieceRuleView,
    pub context: PieceRuleView,
}

/// An exit whose pieces differ from the workflow's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ExitPiecesView {
    pub exit: String,
    pub pieces: PiecesView,
}

/// An entry of the lists the workflow leaves out, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowLeftOut {
    /// `keys` don't read as a combination.
    Unreadable { list: String, keys: String },
    /// `keys` stand twice in `list`; the first counts.
    Twice { list: String, keys: String },
    /// One press fires `first` and `keys`; `first` was registered first.
    Overlap { first: String, keys: String },
    /// A reason this version can't say better.
    Other { reason: String },
}

/// The hint's code of an end whose key could never end a recording on Linux
/// (`registration::ends_never_heard`); the refusal of one is named alike
/// (`page::edit`).
pub const END_NOT_ON_LINUX: &str = "end-not-on-linux";

/// A hint of the checks, with the exit and its key where it names one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct WorkflowHint {
    /// [`Problem::code`].
    pub code: String,
    pub error: bool,
    pub exit: Option<String>,
    /// The keys of the exit it names, where they are keys.
    pub keys: Option<String>,
    /// The command from outside of the exit it names ([`On::Command`]),
    /// which the diagram doesn't draw.
    pub command: Option<String>,
}

/// A prompt by its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct WorkflowPrompt {
    pub id: String,
    pub name: String,
}

impl PieceRuleView {
    fn of(rule: &PieceRule) -> Self {
        Self {
            along: rule.along,
            after: match &rule.after {
                After::Unknown(name) => name.clone(),
                known => known.name().to_string(),
            },
        }
    }
}

impl PiecesView {
    pub(super) fn of(pieces: &Pieces) -> Self {
        Self {
            text: PieceRuleView::of(&pieces.text),
            context: PieceRuleView::of(&pieces.context),
        }
    }
}

impl WorkflowLeftOut {
    /// The entry of `from_lists`' reason (`end-key-shortcut-twice:<keys>`,
    /// `end-key-unreadable:<keys>`, `keys-overlap:<first>:<keys>`).
    pub fn of(reason: &str) -> Self {
        let other = || Self::Other {
            reason: reason.to_string(),
        };
        if let Some(rest) = reason.strip_prefix("keys-overlap:") {
            return match rest.split_once(':') {
                Some((first, keys)) => Self::Overlap {
                    first: first.to_string(),
                    keys: keys.to_string(),
                },
                None => other(),
            };
        }
        let Some((kind, keys)) = reason.split_once(':') else {
            return other();
        };
        if let Some(list) = kind.strip_suffix("-key-shortcut-twice") {
            return Self::Twice {
                list: list.to_string(),
                keys: keys.to_string(),
            };
        }
        if let Some(list) = kind.strip_suffix("-key-unreadable") {
            return Self::Unreadable {
                list: list.to_string(),
                keys: keys.to_string(),
            };
        }
        other()
    }
}

/// The values of `scope`'s layer, if it is there.
fn values_of(settings: &AppSettings, scope: &Scope) -> Option<ProfileValues> {
    let defaults = || {
        settings
            .default_values
            .clone()
            .unwrap_or_else(|| ProfileValues::from_settings(settings))
    };
    match scope {
        Scope::Defaults => Some(defaults()),
        Scope::Profile { id } => settings
            .profiles
            .iter()
            .find(|profile| &profile.id == id)
            .map(|profile| profile.values.clone()),
    }
}

/// The exit a problem names, if any.
fn exit_of(problem: &Problem) -> Option<&str> {
    match problem {
        Problem::ReleaseWithoutPress { exit }
        | Problem::TimeWhereNoneRuns { exit }
        | Problem::TimeNotAlways { exit }
        | Problem::StepNeeds { exit, .. }
        | Problem::RecordingLeftRunning { exit }
        | Problem::ExitTwice { exit }
        | Problem::MissingKey { exit }
        | Problem::UnreadableKey { exit }
        | Problem::UnknownCommand { exit }
        | Problem::UnknownEvent { exit }
        | Problem::UnknownStep { exit, .. }
        | Problem::StepValue { exit, .. }
        | Problem::UnknownPrompt { exit, .. }
        | Problem::NotOnThisSystem { exit }
        | Problem::InsertBeforePostProcess { exit, .. }
        | Problem::InstructionAsDictation { exit }
        | Problem::CheckNamesPlace { exit, .. }
        | Problem::CheckNamesBesidePostProcess { exit, .. } => Some(exit),
        Problem::UnknownPieceRule { exit } => exit.as_deref(),
        Problem::KeyTwice { exits, .. } => Some(&exits[0]),
        Problem::NoWayToRest { .. }
        | Problem::Unreachable { .. }
        | Problem::PhaseConflict { .. }
        | Problem::PiecesInPart => None,
    }
}

/// Whether `problem` is that an exit can't hand a key on here
/// ([`Need::PassingKeys`]) that isn't the exit's own: another key pressed
/// while a hold shortcut is down hands that one on too. The hold shortcut's
/// own release says it, once.
fn hands_on_for_another_key(workflow: &Workflow, problem: &Problem) -> bool {
    let Problem::StepNeeds {
        exit,
        step,
        need: Need::PassingKeys,
    } = problem
    else {
        return false;
    };
    let exit = workflow.exits.iter().find(|one| one.id == *exit);
    exit.is_some_and(|exit| {
        let handed_on = exit.steps.get(*step).and_then(|step| step.key.as_deref());
        exit.keys.as_deref() == Some(OTHER_KEY) || handed_on != exit.keys.as_deref()
    })
}

/// The keys of the workflows a person changed, the defaults' and each
/// profile's own, whose press came to DanyWhere on `platform` with the
/// keyboard library `before` and doesn't with the one of `settings`: what a
/// switch of the library took from them, since they neither go back to the
/// factory's keys nor to the lists' (`stored::runs`). Each once; none where
/// no library is in use now, which hears no key at all.
pub fn keys_lost(
    settings: &AppSettings,
    before: KeyboardImplementation,
    platform: KeyPlatform,
) -> Vec<String> {
    let library = settings.keyboard_implementation;
    if library == KeyboardImplementation::None {
        return Vec::new();
    }
    let profiles = settings.profiles.iter().map(|profile| Scope::Profile {
        id: profile.id.clone(),
    });
    let mut lost: Vec<String> = Vec::new();
    for scope in std::iter::once(Scope::Defaults).chain(profiles) {
        let Some(values) = values_of(settings, &scope) else {
            continue;
        };
        let is_changed = |stored: &serde_json::Value| !super::stored::lossless(stored);
        if !values.workflow.as_ref().is_some_and(is_changed) {
            continue;
        }
        let runs =
            |library| super::stored::runs(&values, settings.hold_threshold_ms, platform, library).0;
        let (was, is) = (runs(before), runs(library));
        let heard =
            |made: &Made, library| super::registration::heard(&values, made, platform, library);
        let (heard_before, heard_now) = (heard(&was, before), heard(&is, library));
        for exit in &is.workflow.exits {
            let Some(keys) = exit.keys.as_deref() else {
                continue;
            };
            let known = |other: &String| crate::key_sides::identical_press(other, keys);
            if heard_before.contains(&exit.id)
                && !heard_now.contains(&exit.id)
                && !lost.iter().any(known)
            {
                lost.push(keys.to_string());
            }
        }
    }
    lost
}

/// Why no key at all is heard on `platform` with `library` (`wayland`: a
/// Linux session on Wayland), if so.
pub fn keys_unheard(
    library: KeyboardImplementation,
    platform: KeyPlatform,
    wayland: bool,
) -> Option<WorkflowKeysUnheard> {
    let desktop =
        platform == KeyPlatform::Linux && wayland && library == KeyboardImplementation::Tauri;
    match library {
        KeyboardImplementation::None => Some(WorkflowKeysUnheard::NoLibrary),
        _ => desktop.then_some(WorkflowKeysUnheard::Desktop),
    }
}

/// `scope`'s workflow that runs on `platform`, with its layer's values: the
/// stored one, a changed one too, where it runs here; else the lists'. None
/// for a profile that isn't there.
pub(super) fn that_runs(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Option<(ProfileValues, Made)> {
    let library = super::stored::library_stored_for(settings, platform);
    let values = super::stored::followed(settings, values_of(settings, scope)?);
    let made = super::stored::runs(&values, settings.hold_threshold_ms, platform, library).0;
    Some((values, made))
}

/// A layer's workflow drawn for one system, with what of it happens there.
pub(super) struct Drawing {
    pub values: ProfileValues,
    pub made: Made,
    /// The library the workflow is drawn with ([`super::stored::library_stored_for`]).
    pub drawn_with: KeyboardImplementation,
    pub keys_unheard: Option<WorkflowKeysUnheard>,
    /// Whether the run by the rules decides, which says which keys are heard.
    pub by_rules: bool,
    /// The exits whose press comes to DanyWhere (`registration::heard`, or
    /// `registration::by_state::heard` where the run by the rules decides).
    pub heard: HashSet<String>,
    pub diagram: WorkflowDiagram,
    pub unreached: Unreached,
}

impl Drawing {
    /// `scope`'s, as [`view_by`] shows it; none for a profile that isn't there.
    pub(super) fn of(
        settings: &AppSettings,
        scope: &Scope,
        platform: KeyPlatform,
        wayland: bool,
        by_rules: bool,
    ) -> Option<Self> {
        let keys_unheard = keys_unheard(settings.keyboard_implementation, platform, wayland);
        let drawn_with = super::stored::library_stored_for(settings, platform);
        let (values, made) = that_runs(settings, scope, platform)?;
        let heard = match keys_unheard {
            Some(_) => HashSet::new(),
            None if by_rules => {
                super::registration::by_state::heard(&values, &made, platform, drawn_with)
            }
            None => super::registration::heard(&values, &made, platform, drawn_with),
        };
        let diagram = diagram(&made.workflow);
        let unreached = unreached(&made.workflow, &diagram, &heard);
        Some(Self {
            values,
            made,
            drawn_with,
            keys_unheard,
            by_rules,
            heard,
            diagram,
            unreached,
        })
    }

    /// The states of [`Self::diagram`] in which a recording runs that no key
    /// ends with its text here ([`super::without_end`]).
    pub(super) fn without_end(&self) -> Vec<super::without_end::CircleWithoutEnd> {
        let keys_heard = self.keys_unheard.is_none();
        let unreached = &self.unreached.states;
        super::without_end::warned(
            &self.made,
            &self.diagram,
            &self.heard,
            keys_heard,
            unreached,
        )
    }
}

/// What the page shows of `scope`'s workflow on `platform` (`wayland`: a
/// Linux session on Wayland) with the settings' keyboard library and hold
/// time; none for a profile that isn't there. Where no key is heard here,
/// the workflow is the one the page changes ([`super::stored::library_stored_for`]),
/// every press of it not registered, so the picture still shows the person's keys.
pub fn view(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
    wayland: bool,
) -> Option<WorkflowView> {
    view_by(settings, scope, platform, wayland, false)
}

/// [`view`], where the run by the rules decides or not (`by_rules`), which
/// says which keys are heard.
pub fn view_by(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
    wayland: bool,
    by_rules: bool,
) -> Option<WorkflowView> {
    let drawing = Drawing::of(settings, scope, platform, wayland, by_rules)?;
    let no_way_to_rest = super::mend::without_rest(settings, scope, platform, wayland, &drawing);
    let without_end = drawing.without_end();
    let not_running = super::stored::runnable(&drawing.made.workflow);
    let Drawing {
        values,
        made,
        drawn_with,
        keys_unheard,
        by_rules: _,
        heard,
        diagram,
        unreached:
            Unreached {
                states: unreached_states,
                transitions: unreached_transitions,
            },
    } = drawing;
    let ends_never_heard: Vec<(String, String)> = match keys_unheard {
        // No key is heard: that is said of all of them.
        Some(_) => Vec::new(),
        None => super::registration::ends_never_heard(&made, platform, drawn_with)
            .into_iter()
            .map(|(exit, keys)| (exit.to_string(), keys.to_string()))
            .collect(),
    };
    let Made {
        workflow, left_out, ..
    } = made;
    let follows_defaults = match scope {
        Scope::Defaults => false,
        Scope::Profile { id } => !super::stored::holds_own(settings, id),
    };
    let context = CheckContext {
        prompts: Some(
            settings
                .post_process_prompts
                .iter()
                .map(|prompt| prompt.id.clone())
                .collect(),
        ),
        heard: Some(heard.clone()),
        ..CheckContext::new(platform, drawn_with)
    };
    let problems = check(&workflow, &context);
    let unregistered: BTreeSet<String> = match keys_unheard {
        Some(_) => workflow
            .exits
            .iter()
            .filter(|exit| exit.on == On::Press && exit.keys.as_deref() != Some(OTHER_KEY))
            .map(|exit| exit.id.clone())
            .collect(),
        None => problems
            .iter()
            .filter_map(|problem| match problem {
                Problem::NotOnThisSystem { exit } => Some(exit.clone()),
                _ => None,
            })
            .collect(),
    };
    // A command's exit names its command in `keys`; it is no key, and the
    // diagram doesn't draw it.
    let named_by = |id: &str| -> (Option<String>, Option<String>) {
        match workflow.exits.iter().find(|exit| exit.id == id) {
            Some(exit) if exit.on == On::Command => (None, exit.keys.clone()),
            Some(exit) => (exit.keys.clone(), None),
            None => (None, None),
        }
    };
    // The same problem at the same keys or command, in several circles, is
    // one sentence: it stands once, with the first exit that has it.
    let mut hints: Vec<WorkflowHint> = Vec::new();
    for problem in &problems {
        // A hold time that runs only where its key is down still: the
        // picture shows where.
        let shown_otherwise = matches!(
            problem,
            Problem::NotOnThisSystem { .. } | Problem::TimeNotAlways { .. }
        );
        if shown_otherwise || hands_on_for_another_key(&workflow, problem) {
            continue;
        }
        let exit = exit_of(problem).map(str::to_string);
        let (keys, command) = exit.as_deref().map(named_by).unwrap_or_default();
        let hint = WorkflowHint {
            code: problem.code().to_string(),
            error: problem.is_error(),
            exit,
            keys,
            command,
        };
        let said = hints.iter().any(|before| {
            before.code == hint.code
                && before.error == hint.error
                && before.keys == hint.keys
                && before.command == hint.command
        });
        if !said {
            hints.push(hint);
        }
    }
    // Each box says it, also where several circles end by the same key.
    hints.extend(
        ends_never_heard
            .into_iter()
            .map(|(exit, keys)| WorkflowHint {
                code: END_NOT_ON_LINUX.to_string(),
                error: false,
                exit: Some(exit),
                keys: Some(keys),
                command: None,
            }),
    );
    let defaults = workflow.default_pieces();
    let exit_pieces = workflow
        .exits
        .iter()
        .filter_map(|exit: &Exit| {
            let pieces = workflow.pieces_of(exit);
            (pieces != defaults).then(|| ExitPiecesView {
                exit: exit.id.clone(),
                pieces: PiecesView::of(&pieces),
            })
        })
        .collect();
    Some(WorkflowView {
        follows_defaults,
        hold_ms: u32::try_from(workflow.hold_ms).unwrap_or(u32::MAX),
        pieces: PiecesView::of(&defaults),
        diagram,
        exit_pieces,
        unregistered: unregistered.into_iter().collect(),
        unreached_states,
        unreached_transitions,
        without_end,
        not_running: not_running.not_running().to_vec(),
        no_way_to_rest,
        left_out: left_out
            .iter()
            .map(|problem| WorkflowLeftOut::of(&problem.reason))
            .collect(),
        hints,
        keys_unheard,
        cancel_keys: values
            .bindings
            .get("cancel")
            .map(|binding| binding.current_binding.trim().to_string())
            .filter(|keys| !keys.is_empty()),
        prompts: settings
            .post_process_prompts
            .iter()
            .map(|prompt| WorkflowPrompt {
                id: prompt.id.clone(),
                name: prompt.name.clone(),
            })
            .collect(),
    })
}
