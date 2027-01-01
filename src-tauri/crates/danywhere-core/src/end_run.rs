//! DanyWhere: the end of a dictation as steps that run one by one, in the
//! order the workflow's exit holds them (stage W6 of the workflows): the
//! steps that take the recognized, post-processed text where it goes
//! (`workflow::Action`: insert, onto the clipboard, type a text, send a
//! key), not the steps before them, which the flow runs as it always did.
//!
//! [`plan`] reads those steps into parts ([`Part`]): each the dictation's
//! text where its step stands, then a text typed after it, then key presses.
//! Today's order (insert, the appended text, the keys, `end_steps`) is one
//! part, which the flow hands the platform as one paste with the end's
//! "Append" value, exactly as before. A freer order is several parts: a key
//! before the text (Tab, then the text) is a part of its own before the
//! text's, and a text between two keys starts a new part after the first
//! key.
//!
//! [`run`] runs the parts through [`PartPorts`] and holds the one rule for
//! failures: **once a part didn't happen, nothing after it runs.** A key
//! after an insertion that failed, was blocked or went somewhere other than
//! the application in front (the clipboard, the "Insert Last Dictation"
//! service, History only) is never sent, since an Enter into a chat without
//! the text is worse than no Enter; and the text doesn't go in after a key
//! before it that failed, since it would land in the wrong field. Where the
//! text of an insertion doesn't go into the application in front (without
//! Accessibility, pasting off), the parts without it don't run either: their
//! texts go with the text (`Plan::text_with`), their keys nowhere.
//!
//! An exit whose own step puts the text on the clipboard instead
//! ([`Goes::Clipboard`]) or that only keeps it in History types nothing into
//! the application in front either. **Its keys go out once that is done**, in
//! a part of their own after the text's, whatever the settings say of
//! pasting; wherever they stand among its steps, as no text goes in that one
//! could stand before.
//!
//! An exit without a step that inserts the text or puts it on the clipboard
//! (only History, say) has no part with the text: it stays in History
//! only, as a dictation whose settings neither paste nor copy keeps it, and
//! counts as delivered there, not as a failed paste. A waiting "Insert Last
//! Dictation" call doesn't get it either, nor does a clipboard step's text:
//! the exit said where the text goes.
//!
//! Escape after the text went in stops what would still follow it
//! ([`PartPorts::cancelled`]); while something waits for a key the person
//! holds (`own_keys::held_down`), it stops that and all after it, the text
//! too.
//!
//! The parts of one dictation run in one turn ([`DeliveryTurn`]): a second
//! dictation that ends meanwhile waits for it, ten seconds at most, and
//! however long the person holds a key the first one waits for, so its
//! steps never come between them; the deliveries go in the order their
//! texts were ready.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::append_text::{Append, AppendKey, CantSend, KeyPlatform};
use crate::workflow::orders::KeptKeys;
use crate::workflow::{Action, Step};

/// Where a part puts the dictation's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// Into the application in front (`Action::Insert`), as the settings
    /// insert it: pasted, through the input method, or, where DanyWhere
    /// doesn't paste, on the clipboard or waiting for the service.
    Insert,
    /// Onto the clipboard instead (`Action::Clipboard`).
    Clipboard,
}

/// One part of a dictation's delivery: the dictation's text where `text`
/// says (`None`: not in this part), then `typed`, then `keys`; before all of
/// it what the person typed until `lets_out`, which waits (`typed_keys`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub lets_out: Option<Instant>,
    pub text: Option<Goes>,
    pub typed: String,
    pub keys: Vec<AppendKey>,
}

impl Part {
    /// What the part types and presses after the text, as an "Append" value
    /// (`append_text`) with `platform`'s key names.
    pub fn value(&self, platform: KeyPlatform) -> String {
        crate::append_text::compose(&self.typed, &self.keys, platform)
    }

    /// What the part types and presses after the text.
    pub fn append(&self) -> Append {
        Append {
            text: self.typed.clone(),
            keys: self.keys.clone(),
        }
    }

    /// The part as History keeps it, whose window knows the named keys only.
    pub fn recorded(&self) -> Self {
        let mut part = self.clone();
        part.keys.retain(|key| !matches!(key, AppendKey::Other(_)));
        part
    }

    fn is_empty(&self) -> bool {
        self.text.is_none() && self.typed.is_empty() && self.keys.is_empty()
    }
}

/// The parts of a delivery, in their order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub parts: Vec<Part>,
}

impl Plan {
    /// The part with the dictation's text, alone, as every end of the
    /// settings has it: one paste of the text and its "Append" value.
    pub fn one_part(&self) -> Option<&Part> {
        match self.parts.as_slice() {
            [part] if part.text.is_some() => Some(part),
            _ => None,
        }
    }

    /// Whether something typed goes out between its parts.
    pub fn lets_out(&self) -> bool {
        self.parts.iter().any(|part| part.lets_out.is_some())
    }

    /// The part that puts the dictation's text somewhere, if one does.
    pub fn text_part(&self) -> Option<&Part> {
        self.parts.iter().find(|part| part.text.is_some())
    }

    /// Whether the end inserts the text, as far as its own steps say.
    pub fn inserts(&self) -> bool {
        let text = self.text_part().and_then(|part| part.text);
        text == Some(Goes::Insert)
    }

    /// `text` with every text the plan types, in their order around it:
    /// what goes where the text doesn't go into the application in front
    /// (the clipboard, the "Insert Last Dictation" service). Keys have no
    /// place there. For one part, `text` and its appended text, as before.
    pub fn text_with(&self, text: &str) -> String {
        let mut whole = String::new();
        for part in &self.parts {
            if part.text.is_some() {
                whole.push_str(text);
            }
            whole.push_str(&part.typed);
        }
        whole
    }

    /// Everything typed and pressed after the dictation's text, in order,
    /// as History keeps it (`RecordedDelivery::append_text`); a key before
    /// the text has no place there.
    pub fn after_text(&self) -> Vec<Part> {
        self.parts
            .iter()
            .skip_while(|part| part.text.is_none())
            .cloned()
            .collect()
    }
}

/// Why a plan isn't run: the workflow's checks (`workflow::checks`) refuse
/// such an exit already, and the delivery refuses it itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// An action this version doesn't know (`unknown-step`).
    UnknownStep(String),
    /// A key that doesn't read as one DanyWhere sends.
    UnknownKey(String),
    /// A text typed in an exit that puts the text nowhere
    /// (`Need::Delivered`).
    TextWithoutDelivery,
    /// The text inserted twice, or inserted and put on the clipboard
    /// (`Need::InsertOrClipboard`).
    TwoDeliveries,
}

/// For the log, which names no key.
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownStep(name) => write!(f, "unknown action '{name}'"),
            Self::UnknownKey(_) => write!(f, "a key that can't be sent here"),
            Self::TextWithoutDelivery => write!(f, "a text typed where none goes in"),
            Self::TwoDeliveries => write!(f, "the text delivered twice"),
        }
    }
}

/// The key `name` stands for, in the names of the exits' keys.
pub fn key_of(name: &str) -> Option<AppendKey> {
    sent_here(name).ok()
}

/// The key `name` stands for, or why DanyWhere can't send it on this computer.
pub fn sent_here(name: &str) -> Result<AppendKey, CantSend> {
    AppendKey::sent_as(name, KeyPlatform::current(), crate::env_vars::is_wayland())
}

/// Whether DanyWhere can't send `key` on this computer.
pub fn cant_send_here(key: AppendKey) -> bool {
    key.cant_send(KeyPlatform::current(), crate::env_vars::is_wayland())
        .is_some()
}

/// The last of `parts`; where that holds something and `anew`, a new one.
fn last_of(parts: &mut Vec<Part>, anew: bool) -> &mut Part {
    if parts.last().is_none_or(|part| anew && !part.is_empty()) {
        parts.push(Part::default());
    }
    let last = parts.len() - 1;
    &mut parts[last]
}

/// What follows in `parts` comes after what was typed until `until`. With
/// nothing to follow it, it comes out once the dictation is over, as ever.
fn let_out(parts: &mut Vec<Part>, until: Option<Instant>) {
    if until.is_some() {
        last_of(parts, true).lets_out = until;
    }
}

/// `parts` with the keys `kept` during the recording, each after what was
/// typed before it, and what an exit appended before what follows it.
fn press_kept(parts: &mut Vec<Part>, kept: &KeptKeys) -> Result<(), Refused> {
    for (name, typed) in &kept.keys {
        let_out(parts, *typed);
        let Some(name) = name else { continue };
        let key = AppendKey::named(name).ok_or_else(|| Refused::UnknownKey(name.clone()))?;
        last_of(parts, false).keys.push(key);
    }
    Ok(())
}

/// The parts of `steps`, an exit's steps; the steps that don't deliver
/// (stop, recognize, post-process, History, …) are left to the flow.
pub fn plan(steps: &[Step]) -> Result<Plan, Refused> {
    plan_after(steps, None, &KeptKeys::default())
}

/// [`plan`] of a recording the key `pressed` ended, which a step may press
/// ([`Step::presses_its_key`]). Where none did (a command, a service, the
/// overlay's button), the text goes in all the same and no key follows. The
/// keys `kept` during the recording follow the text it inserts, before what
/// the end itself types and presses; else they come before its own keys. A key
/// pressed that can't be sent here stays the last one: none goes out in its
/// place or after it, and that is told once (`own_keys`).
pub fn plan_after(
    steps: &[Step],
    pressed: Option<AppendKey>,
    kept: &KeptKeys,
) -> Result<Plan, Refused> {
    let inserts = steps.iter().any(|step| step.action == Action::Insert);
    let clipboard = steps.iter().any(|step| step.action == Action::Clipboard);
    let mut parts = Vec::new();
    // The keys of an end that inserts nothing.
    let mut after = Vec::new();
    let mut delivered = false;
    if !inserts {
        press_kept(&mut after, kept)?;
    }
    for step in steps {
        match &step.action {
            Action::Insert | Action::Clipboard => {
                if delivered {
                    return Err(Refused::TwoDeliveries);
                }
                delivered = true;
                last_of(&mut parts, true).text = Some(if step.action == Action::Insert {
                    Goes::Insert
                } else {
                    Goes::Clipboard
                });
                if inserts {
                    press_kept(&mut parts, kept)?;
                }
            }
            Action::TypeText => {
                if !inserts && !clipboard {
                    return Err(Refused::TextWithoutDelivery);
                }
                let anew = !last_of(&mut parts, false).keys.is_empty();
                last_of(&mut parts, anew)
                    .typed
                    .push_str(step.text.as_deref().unwrap_or_default());
            }
            Action::AppendTyped => {
                let_out(if inserts { &mut parts } else { &mut after }, kept.until);
            }
            Action::SendKey => {
                let parts = if inserts { &mut parts } else { &mut after };
                let keys = &mut last_of(parts, false).keys;
                if step.presses_its_key() {
                    keys.extend(pressed);
                    continue;
                }
                let name = step.key.as_deref().unwrap_or_default();
                keys.push(key_of(name).ok_or_else(|| Refused::UnknownKey(name.to_string()))?);
            }
            Action::Unknown(name) => return Err(Refused::UnknownStep(name.clone())),
            _ => {}
        }
    }
    parts.extend(after);
    let mut stopped = false;
    for part in &mut parts {
        part.keys.retain(|key| {
            let goes = !stopped;
            stopped |= cant_send_here(*key);
            goes
        });
    }
    parts.retain(|part| !part.is_empty());
    Ok(Plan { parts })
}

/// Where a part with the dictation's text put it ([`PartPorts::deliver`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Went {
    /// Into the application in front: what follows may go there too.
    IntoApp,
    /// Somewhere else, as the settings or the step say: the clipboard, the
    /// service, History only. Nothing more is typed, nor pressed where the
    /// step inserts.
    Elsewhere,
    /// It failed, was blocked or may only have arrived: nothing after it.
    Failed,
    /// Nowhere: the dictation was cancelled while it waited.
    Cancelled,
}

/// What [`run`] needs of a dictation's delivery.
pub trait PartPorts {
    /// Whether a text goes into the application in front, by a paste or
    /// through the input method with key presses after it; else the parts
    /// without the dictation's text don't run.
    fn goes_into_app(&self) -> bool;
    /// Puts the dictation's text where `part.text` says, with what `part`
    /// types and presses after it.
    fn deliver(&mut self, part: &Part) -> Went;
    /// Types and presses what `part` holds, without the dictation's text,
    /// into the application in front.
    fn append(&mut self, part: &Part) -> Result<(), crate::insertion::InsertError>;
    /// Lets out what the person typed until `until`, behind what went in so
    /// far, and returns once that is in.
    fn let_out(&mut self, until: Instant);
    /// Escape came for this dictation: once its text is in, nothing more
    /// is typed or pressed. Before the text it changes nothing, as Escape
    /// while a paste runs never did, unless a part waited for a key the
    /// person held and gave up for it.
    fn cancelled(&self) -> bool {
        false
    }
}

/// How far a [`run`] came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The parts that happened, in order, by their index in the plan: the
    /// part with the text where the text went somewhere ([`Went::IntoApp`]
    /// or [`Went::Elsewhere`]), a part without it where its text and keys
    /// went out. A part that was tried and failed isn't among them.
    pub parts: Vec<usize>,
    /// The part after which nothing ran, and why; `None`: the plan ran
    /// to its end.
    pub stopped: Option<(usize, Stop)>,
}

/// Why a [`run`] stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The text of an insertion went elsewhere than into the application in
    /// front.
    TextElsewhere,
    /// The text didn't go in.
    TextFailed,
    /// A part before the text failed; the text didn't go in.
    BeforeTextFailed(crate::insertion::InsertError),
    /// A part after the text failed.
    AfterTextFailed(crate::insertion::InsertError),
    /// Escape came after the text went in, or while this part waited for a
    /// key the person held.
    Cancelled,
}

/// Runs `plan`'s parts through `ports`, one after the other, as long as
/// each happened (the module's rule).
pub fn run(plan: &Plan, ports: &mut dyn PartPorts) -> Ran {
    // Where the exit inserts nothing, the texts typed around its text go with
    // it, and only its keys go into the application.
    let inserts = plan.inserts();
    let into_app = inserts && ports.goes_into_app();
    let mut ran = Ran {
        parts: Vec::new(),
        stopped: None,
    };
    let mut text_went = !inserts;
    for (index, part) in plan.parts.iter().enumerate() {
        let is_text = part.text.is_some();
        if !is_text && !into_app && (inserts || part.keys.is_empty()) {
            continue;
        }
        if !is_text && text_went && ports.cancelled() {
            ran.stopped = Some((index, Stop::Cancelled));
            break;
        }
        if let Some(until) = part.lets_out {
            ports.let_out(until);
        }
        if is_text {
            text_went = true;
            match ports.deliver(part) {
                Went::Elsewhere if inserts => {
                    ran.parts.push(index);
                    ran.stopped = Some((index, Stop::TextElsewhere));
                    break;
                }
                Went::IntoApp | Went::Elsewhere => ran.parts.push(index),
                Went::Failed => {
                    ran.stopped = Some((index, Stop::TextFailed));
                    break;
                }
                Went::Cancelled => {
                    ran.stopped = Some((index, Stop::Cancelled));
                    break;
                }
            }
        } else {
            if let Err(error) = ports.append(part) {
                if ports.cancelled() {
                    ran.stopped = Some((index, Stop::Cancelled));
                    break;
                }
                log::warn!(
                    "A step of the dictation's end failed ({error}); the steps after it don't run"
                );
                ran.stopped = Some((
                    index,
                    if text_went {
                        Stop::AfterTextFailed(error)
                    } else {
                        Stop::BeforeTextFailed(error)
                    },
                ));
                break;
            }
            ran.parts.push(index);
        }
    }
    ran
}

/// How long a dictation's delivery waits for an earlier one's to end.
pub const TURN_WAIT: Duration = Duration::from_secs(10);

/// The turn deliveries take, one per app (`dictation_state::DictationState`,
/// handed over by `Deliver::delivery_turn`): no domain data, only the order
/// of the paste threads, which take it in the order they began to wait for
/// it. That is the order their texts were ready, not the order of the
/// recordings: a later dictation whose work was quicker (a short
/// post-processing beside a long one, or none) goes in before an earlier
/// one, which nobody waits for. The keys typed meanwhile wait for every
/// text that is on its way either way (`typed_keys::Keeper`).
///
/// A delivery that waited [`TURN_WAIT`] in vain runs beside the one that
/// holds the turn, without taking it; once that one is done the next in
/// line takes the turn and may run beside the one that ran out, a third
/// delivery beside it: past that wait no order is kept, so that a delivery
/// that hangs never holds every later one. A delivery that waits for a key
/// the person holds doesn't hang: that time isn't counted
/// ([`DeliveryTurn::while_a_key_is_held`]).
#[derive(Debug, Default)]
pub struct DeliveryTurn {
    state: Mutex<TurnState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct TurnState {
    held: bool,
    /// The tickets of the deliveries that wait, the first one's turn next.
    waiting: VecDeque<u64>,
    next_ticket: u64,
    /// How many of those under way wait for a key the person holds.
    held_up: usize,
}

/// A wait for the person's key, over when dropped.
struct HeldUp<'a>(&'a DeliveryTurn);

impl Drop for HeldUp<'_> {
    fn drop(&mut self) {
        self.0.state().held_up -= 1;
        self.0.changed.notify_all();
    }
}

/// The turn, given back when dropped, however the delivery ends.
struct HeldTurn<'a>(&'a DeliveryTurn);

impl Drop for HeldTurn<'_> {
    fn drop(&mut self) {
        self.0.state().held = false;
        self.0.changed.notify_all();
    }
}

impl DeliveryTurn {
    fn state(&self) -> MutexGuard<'_, TurnState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `deliver` in this turn, so the steps of two dictations never
    /// mix; after [`TURN_WAIT`] without it, it runs all the same, beside
    /// the holder and holding no turn itself, and the log says so (a
    /// delivery that hangs mustn't hold every later one).
    pub fn take<R>(&self, deliver: impl FnOnce() -> R) -> R {
        self.take_within(TURN_WAIT, deliver)
    }

    /// How many deliveries wait for the turn now, for a test that starts
    /// the next one only once the one before it is known to wait.
    #[cfg(test)]
    fn waiting(&self) -> usize {
        self.state().waiting.len()
    }

    /// Runs `wait`, which waits until the person lets go of a key, however
    /// long: no delivery gives up on its turn meanwhile, and each has its
    /// whole wait again after it.
    pub fn while_a_key_is_held<R>(&self, wait: impl FnOnce() -> R) -> R {
        self.state().held_up += 1;
        let _held_up = HeldUp(self);
        wait()
    }

    fn take_within<R>(&self, wait: Duration, deliver: impl FnOnce() -> R) -> R {
        let mut until = Instant::now() + wait;
        let mut state = self.state();
        let ticket = state.next_ticket;
        state.next_ticket = state.next_ticket.wrapping_add(1);
        state.waiting.push_back(ticket);
        loop {
            if !state.held && state.waiting.front() == Some(&ticket) {
                state.waiting.pop_front();
                state.held = true;
                drop(state);
                let _turn = HeldTurn(self);
                return deliver();
            }
            if state.held_up > 0 {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
                until = Instant::now() + wait;
                continue;
            }
            let now = Instant::now();
            if now >= until {
                state.waiting.retain(|waiting| *waiting != ticket);
                drop(state);
                // The next one in line may take the turn now.
                self.changed.notify_all();
                log::warn!(
                    "An earlier dictation's delivery still runs after {} ms; this one's steps go now and may come between its steps",
                    wait.as_millis()
                );
                return deliver();
            }
            state = self
                .changed
                .wait_timeout(state, until - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod typed_order_tests;
