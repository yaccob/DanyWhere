//! DanyWhere: a dictation's text delivered by the steps of the end it took
//! (`end_steps::delivery_steps`), or of the exit it ended through where a
//! person changed them (`DictationSnapshot::carried`), part after part as
//! `end_run` plans and runs them, in the deliveries' turn
//! (`end_run::DeliveryTurn`).
//!
//! The part with the text goes as it always went ([`deliver_text`]): every
//! end of the settings is that one part, with the end's "Append" value as
//! stored, so the platform gets the very calls it got before. A part
//! without the text goes through `Deliver::paste_append`, which types its
//! text and presses its keys into the place taken right before it
//! (`Deliver::key_window`); the keys of an end that inserts nothing go
//! through `Deliver::press_keys`, which no paste method keeps back.
//!
//! An exit without a part that puts the text somewhere (only History)
//! keeps it in History ([`Delivered::KeptInHistory`]), and History records
//! of a freer order only what happened after the text: a key or a text
//! before it has no place in `RecordedDelivery`.

use super::ports::{Deliver, Session};
use super::{deliver_text, Delivered, DictationInputSource};
use crate::append_text::KeyPlatform;
use crate::delivery::{Insertion, InsertionContext};
use crate::end_run::{Goes, Part, PartPorts, Plan, Stop, Went};
use crate::insertion::{InsertError, PasteOutcome};
use crate::own_keys::After;
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;

/// What a delivery by steps came to.
pub(super) struct ByStepsOutcome {
    /// How the text got where it goes, as [`deliver_text`] says; `Err`
    /// also where a step before it failed or the plan was refused.
    pub delivered: Result<Delivered, InsertError>,
    /// The application that ignores DanyWhere's input source until it
    /// restarts ([`deliver_text`]).
    pub app_to_restart: Option<String>,
    /// What was typed and pressed after the text, as History keeps it
    /// (`RecordedDelivery::append_text`): the end's value as stored where
    /// it was one part, else what happened after the text, in order (where
    /// the text went elsewhere, the texts that went with it, no key).
    pub record_append: String,
}

/// The "Append" value the part `part` goes with: `stored`, the end's value
/// as stored, where it says the same (each end of the settings), else the
/// part's written anew.
fn value_of(part: &Part, stored: &str) -> String {
    if crate::append_text::for_value(stored) == part.append() {
        stored.to_string()
    } else {
        part.value(KeyPlatform::current())
    }
}

/// Whether `settings` put a text into the application in front with keys
/// that may follow it (`delivery::insertion`).
fn into_app(settings: &AppSettings, context: InsertionContext) -> bool {
    matches!(
        crate::delivery::insertion(settings, context),
        Insertion::Paste
            | Insertion::InputMethod {
                then_keys: true,
                ..
            }
    )
}

/// Where `delivered`, the outcome of [`deliver_text`] with `settings` and
/// `context`, put the text: into the application in front only where it
/// went through the input method with keys after it, or was pasted, the
/// way after an input method that failed included.
fn went_of(
    delivered: &Result<Delivered, InsertError>,
    settings: &AppSettings,
    context: InsertionContext,
) -> Went {
    match delivered {
        Ok(Delivered::ThroughInputMethod) if into_app(settings, context) => Went::IntoApp,
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
            if crate::delivery::insertion(settings, context.without_input_method())
                == Insertion::Paste =>
        {
            Went::IntoApp
        }
        Ok(
            Delivered::ThroughInputMethod
            | Delivered::AsBefore(PasteOutcome::Pasted)
            | Delivered::OnClipboard
            | Delivered::KeptInHistory,
        ) => Went::Elsewhere,
        Ok(Delivered::AsBefore(PasteOutcome::Cancelled)) => Went::Cancelled,
        Ok(Delivered::MayHaveArrived | Delivered::AsBefore(PasteOutcome::Blocked)) | Err(_) => {
            Went::Failed
        }
    }
}

struct Adapter<'a, P: Deliver + Session> {
    ports: &'a P,
    input_source: &'a mut DictationInputSource,
    settings: &'a AppSettings,
    context: InsertionContext,
    text: String,
    values: Option<ProfileValues>,
    stored: &'a str,
    plan: &'a Plan,
    into_app: bool,
    delivered: Option<(Result<Delivered, InsertError>, Option<String>)>,
}

impl<P: Deliver + Session> PartPorts for Adapter<'_, P> {
    fn goes_into_app(&self) -> bool {
        self.into_app
    }

    fn deliver(&mut self, part: &Part) -> Went {
        let (delivered, app_to_restart) = match part.text {
            Some(Goes::Clipboard) => (
                self.ports
                    .leave_on_clipboard(&self.plan.text_with(&self.text))
                    .map(|()| Delivered::OnClipboard)
                    .map_err(InsertError::from),
                None,
            ),
            _ => {
                let value = value_of(part, self.stored);
                // Where the text goes elsewhere, it goes with every text
                // the steps type around it.
                let with_append = if self.into_app {
                    crate::append_text::text_to_paste(self.text.clone(), &value)
                } else {
                    self.plan.text_with(&self.text)
                };
                deliver_text(
                    self.ports,
                    self.input_source,
                    self.settings,
                    self.context,
                    self.text.clone(),
                    self.values.clone(),
                    &value,
                    &with_append,
                )
            }
        };
        let went = match part.text {
            Some(Goes::Clipboard) => match &delivered {
                Ok(_) => Went::Elsewhere,
                Err(_) => Went::Failed,
            },
            _ => went_of(&delivered, self.settings, self.context),
        };
        self.delivered = Some((delivered, app_to_restart));
        went
    }

    fn append(&mut self, part: &Part) -> Result<(), InsertError> {
        let value = part.value(KeyPlatform::current());
        let window = crate::delivery::key_window_for(&value, || self.ports.key_window());
        if !self.plan.inserts() {
            let pressed = self
                .ports
                .press_keys(part.keys.clone(), window, After::Nothing);
            return pressed.map_err(InsertError::from);
        }
        // Once the text was delivered, it is in: else nothing after it runs.
        let after = match self.delivered {
            Some(_) => After::Text,
            None => After::Nothing,
        };
        match self
            .ports
            .paste_append(self.values.clone(), &value, window, after)?
        {
            PasteOutcome::Pasted => Ok(()),
            PasteOutcome::Blocked => Err("the window in front takes no input".into()),
            PasteOutcome::Cancelled => Err("the dictation was cancelled".into()),
        }
    }

    fn let_out(&mut self, until: std::time::Instant) {
        if let Some(typed) = self.ports.typed_keys() {
            typed.let_out(until);
        }
    }

    fn cancelled(&self) -> bool {
        self.ports.cancelled()
    }
}

/// Delivers `text`, a dictation's that ended with an end whose "Append"
/// value is `stored`, by `plan`, in the deliveries' turn. `insertion`: the
/// dictation's recording session and the limit of its insertion, told as
/// its step once the turn is its own (or its wait for it gave up), so the
/// limit doesn't run out while an earlier dictation's text still goes in
/// (`typed_keys::Keeper::on_step`); each paste then tells its wait for the
/// pastes' turn behind whatever holds it, and its own limit once it holds
/// it (`danywhere-platform`'s `paste_turn`, through the `Deliver` port).
#[allow(clippy::too_many_arguments)]
pub(super) fn deliver_by_steps<P: Deliver + Session>(
    ports: &P,
    input_source: &mut DictationInputSource,
    settings: &AppSettings,
    context: InsertionContext,
    text: String,
    values: Option<ProfileValues>,
    stored: &str,
    plan: &Plan,
    insertion: (u64, std::time::Duration),
) -> ByStepsOutcome {
    let mut adapter = Adapter {
        ports,
        input_source,
        settings,
        context,
        text,
        values,
        stored,
        plan,
        into_app: into_app(settings, context),
        delivered: None,
    };
    let turn = ports.delivery_turn();
    let mut run = || {
        ports.work_step(insertion.0, insertion.1);
        crate::end_run::run(plan, &mut adapter)
    };
    let ran = match turn {
        Some(turn) => turn.take(run),
        None => run(),
    };
    let record_append = if let Some(part) = plan.one_part() {
        value_of(&part.recorded(), stored)
    } else if matches!(ran.stopped, Some((_, Stop::TextElsewhere))) {
        // Elsewhere the texts after it went with the text, no key.
        plan.after_text()
            .iter()
            .map(|part| part.typed.as_str())
            .collect()
    } else {
        plan.parts
            .iter()
            .enumerate()
            .skip_while(|(_, part)| part.text.is_none())
            .filter(|(index, _)| ran.parts.contains(index))
            .map(|(_, part)| part.recorded().value(KeyPlatform::current()))
            .collect()
    };
    let (delivered, app_to_restart) = adapter.delivered.unwrap_or_else(|| {
        if plan.text_part().is_none() {
            log::info!(
                "No step of this dictation's end puts its text anywhere; it stays in History"
            );
            return (Ok(Delivered::KeptInHistory), None);
        }
        if matches!(ran.stopped, Some((_, Stop::Cancelled))) {
            return (Ok(Delivered::AsBefore(PasteOutcome::Cancelled)), None);
        }
        (
            Err(match &ran.stopped {
                // Whose the step's failure was stays with it.
                Some((_, Stop::BeforeTextFailed(error))) => {
                    error.clone().context("a step before the text failed")
                }
                _ => "no step put the text anywhere".into(),
            }),
            None,
        )
    });
    ByStepsOutcome {
        delivered,
        app_to_restart,
        record_append,
    }
}

#[cfg(test)]
mod tests;
