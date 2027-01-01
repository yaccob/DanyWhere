//! The workflow's types and their file form.
//!
//! Every struct keeps the fields it doesn't know in `extra` and writes them
//! back, and an action, event or piece rule it doesn't know keeps its name
//! (`Unknown`), so a workflow a newer app wrote reads, and writes again,
//! as it was.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_conversion::{JsonConversion, Serde};

/// The version of the file form.
pub const FORMAT: u32 = 1;
/// Rest: no recording runs. Every workflow has it; the other circles are
/// the numbers its exits name.
pub const REST: u32 = 0;
/// The key of a press exit that takes any key no other press exit of its
/// circle names (the press that interrupts a secret recording).
pub const OTHER_KEY: &str = "other";
/// The key of a [`Action::SendKey`] that stands for the one of its exit: an exit
/// moved to another key presses that one then.
pub const PRESSED_KEY: &str = "pressed";
/// The command `--toggle-transcription` (and SIGUSR2). It ends a recording
/// as `start_keys::remote_toggle` says, which differs from DanyWhere's
/// "end dictation" services (`start_keys::service_end`): those stay outside
/// the workflow for now.
pub const TOGGLE: &str = "toggle";
/// The command `--toggle-post-process` (and SIGUSR1 on macOS).
pub const TOGGLE_POST_PROCESS: &str = "toggle_post_process";

/// Fields a struct doesn't know, kept as they were read.
pub type Extra = BTreeMap<String, Value>;

/// One workflow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, specta::Type)]
pub struct Workflow {
    pub format: u32,
    /// The hold time: how long a key is down before "time passed".
    pub hold_ms: u64,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub exits: Vec<Exit>,
    /// The names a person gave circles, by their numbers; read through
    /// [`Workflow::circle_name`]. Left out of the file where there is none,
    /// so a workflow without one reads and writes as before there were
    /// names; an older app keeps the field as one it doesn't know.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub circle_names: BTreeMap<u32, String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The values every step works with unless it says otherwise; the
/// profile's values (`ProfileValues`) are the rest of them.
///
/// They are a view of the layer's values, never a copy
/// ([`super::step_values`]): only the two values that had no profile value
/// before are here.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, specta::Type)]
pub struct Defaults {
    /// Whether a post-processing gets earlier dictations as context; out of
    /// the box no (`end_keys::EndKey::default`).
    #[serde(default)]
    pub earlier_dictations: bool,
    /// What becomes of the collected pieces, as the file has it: a value
    /// left out is the factory's ([`Pieces::factory`]), and stays left out
    /// when the workflow is written again.
    #[serde(default)]
    pub pieces: PiecesOverride,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Defaults {
    /// The factory's: no earlier dictations, the pieces' rules of
    /// [`Pieces::factory`], every value written. Every workflow the lists
    /// make has them; a person changes them on the page.
    pub fn factory() -> Self {
        Self {
            earlier_dictations: false,
            pieces: PiecesOverride::factory(),
            extra: Extra::new(),
        }
    }
}

/// What becomes of the collected pieces, the text pieces and the context
/// apart, as a dictation follows it: the factory's rules with the
/// workflow's defaults and an exit's own changes laid over them
/// ([`Workflow::pieces_of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces {
    pub text: PieceRule,
    pub context: PieceRule,
}

impl Pieces {
    /// As delivered: the text pieces go along and are disabled afterwards
    /// (`context_collection::AFTER_USE`, which `AfterUse::of` reads
    /// `After::Disabled` as); the context goes along where a
    /// dictation post-processes and stays as it is.
    pub fn factory() -> Self {
        Self {
            text: PieceRule {
                along: true,
                after: After::Disabled,
            },
            context: PieceRule {
                along: true,
                after: After::Kept,
            },
        }
    }

    /// These rules with `changes` laid over them.
    pub fn with(&self, changes: Option<&PiecesOverride>) -> Pieces {
        let Some(changes) = changes else {
            return self.clone();
        };
        Pieces {
            text: self.text.with(changes.text.as_ref()),
            context: self.context.with(changes.context.as_ref()),
        }
    }
}

/// Whether one kind of pieces goes along with a dictation, and what
/// becomes of those that went once the dictation's text went in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceRule {
    pub along: bool,
    pub after: After,
}

impl PieceRule {
    /// This rule with `change` laid over it.
    pub fn with(&self, change: Option<&RuleOverride>) -> PieceRule {
        let Some(change) = change else {
            return self.clone();
        };
        PieceRule {
            along: change.along.unwrap_or(self.along),
            after: change.after.clone().unwrap_or_else(|| self.after.clone()),
        }
    }
}

/// What becomes of the pieces that went along ("deaktiviert", "gelöscht",
/// "aktiv gelassen").
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(from = "String", into = "String")]
pub enum After {
    /// They stay, disabled: a dictation leaves them out.
    Disabled,
    /// They are removed. Only a person sets it.
    Removed,
    /// They stay as they are.
    Kept,
    Unknown(String),
}

/// Where an exit differs from the workflow's [`Pieces`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, specta::Type)]
pub struct PiecesOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<RuleOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RuleOverride>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl PiecesOverride {
    /// The factory's rules, every value written ([`Pieces::factory`]).
    pub fn factory() -> Self {
        let whole = |rule: PieceRule| RuleOverride {
            along: Some(rule.along),
            after: Some(rule.after),
            extra: Extra::new(),
        };
        let factory = Pieces::factory();
        Self {
            text: Some(whole(factory.text)),
            context: Some(whole(factory.context)),
            extra: Extra::new(),
        }
    }

    /// Whether every value is written, for the text pieces and the context.
    pub fn is_whole(&self) -> bool {
        [&self.text, &self.context].into_iter().all(|rule| {
            rule.as_ref()
                .is_some_and(|rule| rule.along.is_some() && rule.after.is_some())
        })
    }
}

/// Where an exit differs from one [`PieceRule`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, specta::Type)]
pub struct RuleOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<After>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The kind of an exit's event.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, specta::Type,
)]
#[serde(from = "String", into = "String")]
pub enum On {
    /// `keys` went down ([`OTHER_KEY`]: any key no other press names).
    Press,
    /// `keys` went up.
    Release,
    /// `keys` have been down for the hold time (`ms` of the exit's own,
    /// else the workflow's), counted from their press, whatever circles
    /// came between.
    Time,
    /// The command `keys` came from outside ([`TOGGLE`],
    /// [`TOGGLE_POST_PROCESS`]).
    Command,
    Unknown(String),
}

/// One exit of a circle.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, specta::Type)]
pub struct Exit {
    pub id: String,
    pub from: u32,
    pub on: On,
    /// Read through [`Exit::triggers`] alone; only the tests read it here.
    #[cfg(not(any(test, feature = "test-support")))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keys: Option<String>,
    #[cfg(any(test, feature = "test-support"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<String>,
    /// Further keys, any one of which does the same as `keys`. In a field of
    /// their own an older version reads the first and keeps the others.
    #[cfg(not(any(test, feature = "test-support")))]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more_keys: Vec<String>,
    #[cfg(any(test, feature = "test-support"))]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_keys: Vec<String>,
    /// A hold time of the exit's own ([`On::Time`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    pub to: u32,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<PiecesOverride>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// One key an exit names, with the exit: what whoever looks for a key reads.
/// An exit is one entry with one id, and each of its keys leads to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trigger<'w> {
    pub exit: &'w Exit,
    /// The combination, [`OTHER_KEY`] or a command's name.
    pub keys: Option<&'w str>,
    /// It isn't the exit's first.
    pub further: bool,
}

impl<'w> Trigger<'w> {
    /// What tells it from every other key of the workflow: its exit's id, for a
    /// further key with that key after it.
    pub fn name(&self) -> Cow<'w, str> {
        match self.keys.filter(|_| self.further) {
            Some(keys) => Cow::Owned(format!("{} {keys}", self.exit.id)),
            None => Cow::Borrowed(&self.exit.id),
        }
    }

    /// Whether it stands for any key no other press of its circle names.
    pub fn is_other(&self) -> bool {
        self.keys.map(str::trim) == Some(OTHER_KEY)
    }

    /// Whether its press comes to DanyWhere, where `heard` has the names of the
    /// keys that do (`registration::heard`); any other key does.
    pub fn is_heard(&self, heard: &HashSet<String>) -> bool {
        self.is_other() || heard.contains(&*self.name())
    }

    /// Whether its press does here what it says, for the picture: one that does
    /// nothing has no need to be heard.
    pub fn works(&self, heard: &HashSet<String>) -> bool {
        super::rules::rules().ignores(self.exit) || self.is_heard(heard)
    }

    /// The key `step` names; the one that moved where it names one of the exit's
    /// own, any of which does what this one does.
    pub fn key_of<'s>(&'s self, step: &'s Step) -> Option<&'s str> {
        let named = step.key.as_deref();
        let mut own = self.exit.triggers();
        match own.any(|key| key.keys == named) {
            true => self.keys,
            false => named,
        }
    }

    /// Its key, where its exit has others that do the same.
    pub fn one_of_several(&self) -> Option<String> {
        let keys = self.keys.filter(|_| self.exit.has_several_keys());
        keys.map(str::to_string)
    }
}

impl std::ops::Deref for Trigger<'_> {
    type Target = Exit;

    fn deref(&self) -> &Exit {
        self.exit
    }
}

impl Exit {
    /// An exit that only leads on.
    pub fn new(id: String, from: u32, on: On, keys: Option<String>, to: u32) -> Self {
        Self {
            id,
            from,
            on,
            keys,
            more_keys: Vec::new(),
            ms: None,
            to,
            steps: Vec::new(),
            pieces: None,
            extra: Extra::new(),
        }
    }

    /// Its keys, each with it: the one place that reads them.
    pub fn triggers(&self) -> impl Iterator<Item = Trigger<'_>> + Clone {
        let of = |keys, further| Trigger {
            exit: self,
            keys,
            further,
        };
        // Its first may be left out ([`Self::keep_keys`]).
        let first = Some(of(self.keys.as_deref(), false));
        let first = first.filter(|first| first.keys.is_some() || self.more_keys.is_empty());
        let more = self.more_keys.iter();
        first
            .into_iter()
            .chain(more.map(move |keys| of(Some(keys), true)))
    }

    /// Whether any one of several keys does what it does.
    pub fn has_several_keys(&self) -> bool {
        self.triggers().nth(1).is_some()
    }

    /// Its keys, each as `written` writes it and none in an order that says
    /// something: what tells whether two exits name the same.
    pub fn keys_as(&self, written: impl Fn(&str) -> String) -> Vec<String> {
        let keys = self.triggers().map(|key| key.keys.unwrap_or_default());
        let mut keys: Vec<String> = keys.map(written).collect();
        keys.sort_unstable();
        keys
    }

    /// Names `keys` in the place of those it named.
    pub fn set_keys(&mut self, keys: impl IntoIterator<Item = String>) {
        let mut keys = keys.into_iter();
        self.keys = keys.next();
        self.more_keys = keys.collect();
    }

    /// Names another key in the place of each for which `to` has one; whether it
    /// has for any.
    pub fn rename_keys(&mut self, to: impl Fn(&str) -> Option<String>) -> bool {
        let mut any = false;
        for keys in self.keys.iter_mut().chain(&mut self.more_keys) {
            if let Some(to) = to(keys) {
                *keys = to;
                any = true;
            }
        }
        any
    }

    /// Leaves it the keys `stays` says; false where that is none. Each of them
    /// has the name it had.
    pub fn keep_keys(&mut self, stays: impl Fn(Trigger) -> bool) -> bool {
        let stay: Vec<bool> = self.triggers().map(stays).collect();
        let any = stay.contains(&true);
        if any {
            let mut more = stay.iter().skip(usize::from(self.keys.is_some()));
            self.more_keys.retain(|_| more.next() == Some(&true));
            self.keys.take_if(|_| !stay[0]);
        }
        any
    }

    /// Whether it appends what was typed so far ([`Action::AppendTyped`]).
    pub fn appends_typed(&self) -> bool {
        let mut steps = self.steps.iter();
        steps.any(|step| step.action == Action::AppendTyped)
    }
}

/// What an action does; table 1a of the plan of the workflows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, specta::Type)]
#[serde(from = "String", into = "String")]
pub enum Action {
    /// A1: microphone, overlay, start sound.
    StartRecording,
    /// A2: only the microphone, nothing shows yet (a hold shortcut whose
    /// short press reaches the app in front).
    StartSecret,
    /// A3: the secret recording shows.
    RevealRecording,
    /// A4: the recording goes, nothing recognized, nothing in History.
    DiscardRecording,
    /// A5: a key goes to the app in front as if DanyWhere weren't there
    /// (`key`: the combination, or [`OTHER_KEY`] for the one that moved).
    PassKey,
    /// A6: the microphone closes.
    StopRecording,
    /// A7: speech becomes text.
    Recognize,
    /// A8: the text so far is recognized, the recording goes on as the
    /// spoken instruction.
    StartInstruction,
    /// A9: the text goes to the language model (`prompt_id`,
    /// `earlier_dictations`).
    PostProcess,
    /// A10: the same with the spoken instruction.
    PostProcessWithInstruction,
    /// A11: an entry in History.
    History,
    /// A12: the text goes into the app in front.
    Insert,
    /// A13: the text goes onto the clipboard instead.
    Clipboard,
    /// A14: `text` is appended.
    TypeText,
    /// A15: `key` is pressed in the app in front, in the names of the exits'
    /// keys or those "Append" writes (`Shift+Enter`); [`PRESSED_KEY`] for
    /// the one of its exit.
    SendKey,
    /// A16: the names of the word lists are checked by a language model in
    /// a dictation that isn't post-processed (`word_list_check`): right
    /// after the recognition, never beside a post-processing step, which
    /// gets the word lists' terms itself. Whether it runs is one rule,
    /// `word_list_check::names_checked`.
    CheckNames,
    /// A17: everything typed since the recording began, or since the last
    /// such step, that is no key of the workflow goes into the app in front
    /// after the text (`crate::typed_keys`). A dictation that ends without
    /// it throws that away.
    AppendTyped,
    Unknown(String),
}

/// One step: an action and the parameters in which it differs from the
/// defaults, or that it needs.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, specta::Type)]
pub struct Step {
    #[serde(rename = "do")]
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier_dictations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Its own values of the workflow's defaults, by the names of
    /// `ProfileValues`' fields ([`super::step_values::PARAMETERS`]): only
    /// where it differs. Kept as read, so the checks name a value this
    /// version doesn't know or that doesn't read
    /// ([`super::Problem::StepValue`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Step {
    /// The action without parameters.
    pub fn of(action: Action) -> Self {
        Self {
            action,
            prompt_id: None,
            earlier_dictations: None,
            text: None,
            key: None,
            values: BTreeMap::new(),
            extra: Extra::new(),
        }
    }

    /// [`Action::TypeText`] of `text`.
    pub fn type_text(text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            ..Self::of(Action::TypeText)
        }
    }

    /// [`Action::SendKey`] or [`Action::PassKey`] of `key`.
    pub fn with_key(action: Action, key: &str) -> Self {
        Self {
            key: Some(key.to_string()),
            ..Self::of(action)
        }
    }

    /// Whether it presses the key of its exit ([`PRESSED_KEY`]).
    pub fn presses_its_key(&self) -> bool {
        self.action == Action::SendKey && self.key.as_deref().map(str::trim) == Some(PRESSED_KEY)
    }
}

/// A workflow as it was read.
#[derive(Debug, Clone, PartialEq)]
pub enum Stored {
    /// Of a form this version knows: it can run.
    Known(Workflow),
    /// Of a newer form ([`Workflow::format`] past [`FORMAT`]): kept as it
    /// was read and written back so, but never run, since its meaning may
    /// have changed.
    Newer(Value),
    /// Of no form this version can read (no format, or a field of the
    /// wrong kind): kept as it was read and written back so, never run, so
    /// that nothing of it is lost; `reason` says why.
    Unreadable { value: Value, reason: String },
}

impl Stored {
    /// The stored workflow of file form `value`.
    pub fn read(value: &Value) -> Self {
        Self::read_through(Serde, value)
    }

    /// [`Self::read`] with the workflow converted through `json`.
    pub(crate) fn read_through(json: impl JsonConversion, value: &Value) -> Self {
        let format = value.get("format").and_then(Value::as_u64);
        match format {
            Some(newer) if newer > u64::from(FORMAT) => Self::Newer(value.clone()),
            Some(_) => match Workflow::from_json_through(json, value) {
                Ok(workflow) => Self::Known(workflow),
                Err(reason) => Self::Unreadable {
                    value: value.clone(),
                    reason,
                },
            },
            None => Self::Unreadable {
                value: value.clone(),
                reason: "workflow-unreadable:no format".to_string(),
            },
        }
    }

    /// Its file form: what was read, for one that can't run.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Known(workflow) => workflow.to_json(),
            Self::Newer(value) | Self::Unreadable { value, .. } => value.clone(),
        }
    }

    /// The workflow, where it can run.
    pub fn runs(&self) -> Option<&Workflow> {
        match self {
            Self::Known(workflow) => Some(workflow),
            _ => None,
        }
    }
}

impl Workflow {
    /// An empty workflow: rest alone, the factory defaults.
    pub fn new(hold_ms: u64) -> Self {
        Self {
            format: FORMAT,
            hold_ms,
            defaults: Defaults::factory(),
            exits: Vec::new(),
            circle_names: BTreeMap::new(),
            extra: Extra::new(),
        }
    }

    /// The name a person gave circle `nr`; an empty one, or one of blanks,
    /// is none.
    pub fn circle_name(&self, nr: u32) -> Option<&str> {
        self.circle_names
            .get(&nr)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
    }

    /// The workflow in its file form.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The workflow of file form `value`, which this version can run; one
    /// of a newer form is refused (`workflow-newer:<format>`, see
    /// [`Stored::read`]).
    pub fn from_json(value: &Value) -> Result<Self, String> {
        Self::from_json_through(Serde, value)
    }

    /// [`Self::from_json`] converted through `json`.
    pub(crate) fn from_json_through(
        json: impl JsonConversion,
        value: &Value,
    ) -> Result<Self, String> {
        let workflow: Workflow = json
            .read(value.clone())
            .map_err(|error| format!("workflow-unreadable:{error}"))?;
        if workflow.format > FORMAT {
            return Err(format!("workflow-newer:{}", workflow.format));
        }
        Ok(workflow)
    }

    /// The numbers no circle has, and no name is kept for, the next one
    /// first: after the highest those left out below it.
    pub fn free_circles(&self) -> impl Iterator<Item = u32> {
        let mut taken: BTreeSet<u32> = self.circle_numbers().into_iter().collect();
        taken.extend(self.circle_names.keys());
        let highest = taken.last().copied().unwrap_or(REST);
        (highest..=u32::MAX)
            .chain(REST..highest)
            .filter(move |circle| !taken.contains(circle))
    }

    /// Rest and every circle an exit leaves or reaches, rest first, the
    /// others in the order the exits name them.
    pub fn circle_numbers(&self) -> Vec<u32> {
        let mut numbers = vec![REST];
        for exit in &self.exits {
            for nr in [exit.from, exit.to] {
                if !numbers.contains(&nr) {
                    numbers.push(nr);
                }
            }
        }
        numbers
    }

    /// The exits of circle `nr`, in their order.
    pub fn exits_from(&self, nr: u32) -> impl Iterator<Item = &Exit> {
        self.exits.iter().filter(move |exit| exit.from == nr)
    }

    /// Every key of every exit, in their order ([`Exit::triggers`]).
    pub fn triggers(&self) -> impl Iterator<Item = Trigger<'_>> + Clone {
        self.exits.iter().flat_map(Exit::triggers)
    }

    /// [`Self::triggers`] of the exits of circle `nr`.
    pub fn triggers_from(&self, nr: u32) -> impl Iterator<Item = Trigger<'_>> + Clone {
        self.triggers().filter(move |exit| exit.from == nr)
    }

    /// The key of that name ([`Trigger::name`]); for an exit's id its first.
    pub fn trigger(&self, name: &str) -> Option<Trigger<'_>> {
        self.triggers()
            .find(|key| key.id == name || key.name() == name)
    }

    /// The hold time of `exit`: its own, else the workflow's.
    pub fn hold_ms_of(&self, exit: &Exit) -> u64 {
        exit.ms.unwrap_or(self.hold_ms)
    }

    /// What becomes of the pieces where an exit says nothing of them: the
    /// factory's rules with the workflow's defaults laid over them.
    pub fn default_pieces(&self) -> Pieces {
        Pieces::factory().with(Some(&self.defaults.pieces))
    }

    /// What becomes of the pieces when `exit` is taken: the workflow's
    /// defaults with the exit's own changes laid over them.
    pub fn pieces_of(&self, exit: &Exit) -> Pieces {
        self.default_pieces().with(exit.pieces.as_ref())
    }
}

/// The names in the file of an enum read through [`String`].
macro_rules! named {
    ($type:ident { $($variant:ident => $name:literal),* $(,)? }) => {
        impl $type {
            /// Its name in the file.
            pub fn name(&self) -> &str {
                match self {
                    $(Self::$variant => $name,)*
                    Self::Unknown(name) => name,
                }
            }
        }

        impl From<String> for $type {
            fn from(name: String) -> Self {
                match name.as_str() {
                    $($name => Self::$variant,)*
                    _ => Self::Unknown(name),
                }
            }
        }

        impl From<$type> for String {
            fn from(value: $type) -> Self {
                value.name().to_string()
            }
        }
    };
}

named!(After {
    Disabled => "disabled",
    Removed => "removed",
    Kept => "kept",
});

named!(On {
    Press => "press",
    Release => "release",
    Time => "time",
    Command => "command",
});

named!(Action {
    StartRecording => "start_recording",
    StartSecret => "start_secret",
    RevealRecording => "reveal_recording",
    DiscardRecording => "discard_recording",
    PassKey => "pass_key",
    StopRecording => "stop_recording",
    Recognize => "recognize",
    StartInstruction => "start_instruction",
    PostProcess => "post_process",
    PostProcessWithInstruction => "post_process_with_instruction",
    History => "history",
    Insert => "insert",
    Clipboard => "clipboard",
    TypeText => "type_text",
    SendKey => "send_key",
    CheckNames => "check_names",
    AppendTyped => "append_typed",
});

/// The settings' fields that `AppSettings` leaves out of the bindings
/// (`#[specta(skip)]`) and the type each holds as JSON, by their name in
/// the file. The window never sees them, so `bindings.ts` doesn't change,
/// but the test of the old settings files describes them in its model, so
/// a change of their form is noticed all the same
/// (`danywhere-storage`'s `settings-files/README.md`). Every such field
/// belongs here.
pub fn skipped_fields(
    collection: &mut specta::TypeCollection,
) -> Vec<(&'static str, specta::datatype::DataType)> {
    use specta::Type;
    vec![(
        "workflow",
        Option::<Workflow>::inline(collection, specta::Generics::Definition),
    )]
}
