//! DanyWhere: what the steps of an imported profile's workflow, one a
//! person changed in the diagram, may do here. The file may come from
//! anybody, so whatever a step does beyond recording, recognizing and
//! inserting as the profile itself does is asked for, each as the dialog
//! shows it ([`StepConsent`]), and only what the person allowed is taken.
//! Without it the box does what the profile does here, and the rest of the
//! workflow stays:
//!
//! | step | what is asked for | without consent |
//! |---|---|---|
//! | start, secret start, reveal, discard, stop, recognize, instruction, History, clipboard, insert | nothing | - |
//! | hand a key on | nothing: only a key the workflow waits for (`workflow::stored::from_file`), and the app hands on none but the one pressed | - |
//! | insert with a program | the program | the profile's way of inserting |
//! | post-process with another model of the profile's provider | the model | the profile's |
//! | recognize with another model | the model, which may be a server's | the profile's model |
//! | post-process with another provider | the provider and its model | the profile's |
//! | hold a model for a provider another step of the exit sends to | the model | the profile's |
//! | post-process with earlier dictations | that they go along, unless a shortcut of the defaults here sends them to the same provider and model already (the factory's on macOS) | they don't |
//! | check names where the profile sends no text | the provider | the step goes |
//! | append a text, press a key | the text, unless it is spaces alone (the factory's on macOS), the key | the step goes |
//! | delete the collected pieces afterwards | that | the rule of the workflow's defaults, or they stay |
//! | anything this version doesn't know | - | the workflow isn't taken, or the field goes (`workflow::stored::from_file`) |
//!
//! The same is asked of the shortcuts' lists, which make the workflow of a
//! profile nobody changed in the diagram: what a shortcut appends, the
//! earlier dictations it sends along, and the names' check of a profile
//! that sends no text otherwise. And what would send only once the defaults
//! change is asked for as well, since it is the profile's own from then on:
//! the earlier dictations of a shortcut the file names as its own
//! ([`HeldOwn`]), also where the defaults here send them there today, and
//! the profile's own provider and model where it sends nothing yet because
//! the defaults don't ([`sends_later`]; without consent they are the
//! defaults').
//!
//! Every exit is looked at, whichever circle it leaves and whatever it
//! waits for. The values a step may hold otherwise (microphone, sounds,
//! overlay, languages, words, prompts, limits) name nothing outside this
//! computer's settings. A provider unknown here is never taken, nor an
//! address or a key: a step can't hold one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::end_keys::EndKey;
use crate::profile_import_trust::shows_as_written;
use crate::profile_layers::HeldOwn;
use crate::profiles::{Profile, ProfileValues};
use crate::settings::{PasteMethod, PostProcessMode};
use crate::workflow::{Action, After, PiecesOverride, Step, Stored};

const METHOD: &str = "paste_method";
const PATH: &str = "external_script_path";
const PROVIDER: &str = "post_process_provider_id";
const MODELS: &str = "post_process_models";
const EFFORTS: &str = "post_process_efforts";
const SPEECH_MODEL: &str = "selected_model";

/// Something a step does that an import takes only with the person's
/// consent, as the value the dialog showed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepConsent {
    /// Runs this program to insert the text.
    Program { path: String },
    /// Recognizes speech with this model.
    SpeechModel { model: String },
    /// Sends the text to this provider, to this model of it.
    SendsTo { provider_id: String, model: String },
    /// Sends earlier dictations along.
    EarlierDictations,
    /// Appends this text.
    TypeText { text: String },
    /// Presses this key.
    SendKey { key: String },
    /// Deletes the text pieces that went along.
    RemoveText,
    /// Deletes the context that went along.
    RemoveContext,
}

/// What the steps of `values`' workflow ask for, given the defaults `here`,
/// what the file says is the profile's own, `held`, and the program the
/// profile itself asks for, `asked_path`; and how many
/// things of them can't be shown as they are written and so are never
/// taken.
pub fn needed(
    values: &ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
    asked_path: Option<&str>,
) -> (Vec<StepConsent>, u32) {
    let mut needed: Vec<StepConsent> = Vec::new();
    let mut looking = values.clone();
    let (hidden, _) = settle_steps(&mut looking, here, held, asked_path, &mut |step| {
        if !needed.contains(&step) {
            needed.push(step);
        }
        true
    });
    (needed, hidden)
}

/// Leaves in the steps of `values`' workflow what `allowed` allows, `path`
/// being the program the person allowed the profile itself. Called while
/// `values` are as the file has them. What the profile isn't to send to
/// later is taken from `held` too: it follows the defaults there.
pub fn settle(
    values: &mut ProfileValues,
    here: &ProfileValues,
    held: &mut HeldOwn,
    path: Option<&str>,
    allowed: &[StepConsent],
) {
    let (_, refused) = settle_steps(values, here, held, path, &mut |step| {
        allowed.contains(&step)
    });
    if let Some(provider) = refused {
        held.forget_value(PROVIDER);
        held.forget_entry(MODELS, &provider);
        held.forget_entry(MODELS, &here.post_process_provider_id);
    }
}

/// How many things can't be shown, and the provider the profile isn't to
/// send to later ([`sends_later`]).
fn settle_steps(
    values: &mut ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
    path: Option<&str>,
    allows: &mut dyn FnMut(StepConsent) -> bool,
) -> (u32, Option<String>) {
    let later = sends_later(values, here, held);
    let mut refused = None;
    let mut hidden = settle_now(values, here, held, path, allows);
    if let Some((provider_id, model)) = later {
        let shows = shows_as_written(&model);
        hidden += u32::from(!shows);
        let id = provider_id.clone();
        if !shows || !allows(StepConsent::SendsTo { provider_id, model }) {
            let ours = &here.post_process_provider_id;
            // Its model too, for when the defaults come to that provider.
            for id in [&id, ours] {
                match here.post_process_models.get(id) {
                    Some(model) => values.post_process_models.insert(id.clone(), model.clone()),
                    None => values.post_process_models.remove(id),
                };
            }
            values.post_process_provider_id = ours.clone();
            refused = Some(id);
        }
    }
    (hidden, refused)
}

/// Where a profile that sends nothing as its file has it comes to send once
/// the defaults post-process or check the names: its provider and model,
/// where one of them is its own and it follows the defaults in whether it
/// sends.
fn sends_later(
    values: &ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
) -> Option<(String, String)> {
    let mode_follows = values.post_process_mode == here.post_process_mode
        && !held.names_value("post_process_mode");
    let check_follows = values.word_list_llm_check == here.word_list_llm_check
        && !held.names_value("word_list_llm_check");
    if values.post_process_mode != PostProcessMode::Never || !(mode_follows || check_follows) {
        return None;
    }
    let of_file = &values.post_process_provider_id;
    let mut known = here.post_process_providers.iter();
    let id = match known.any(|provider| provider.id == *of_file) {
        true => of_file,
        false => &here.post_process_provider_id,
    };
    let own_provider =
        *id != here.post_process_provider_id || (id == of_file && held.names_value(PROVIDER));
    let model = values.post_process_models.get(id);
    let own_model = model != here.post_process_models.get(id) || held.names_entry(MODELS, id);
    (own_provider || own_model).then(|| (id.clone(), model.cloned().unwrap_or_default()))
}

fn settle_now(
    values: &mut ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
    path: Option<&str>,
    allows: &mut dyn FnMut(StepConsent) -> bool,
) -> u32 {
    let mut hidden = 0;
    settle_lists(values, here, held, path, allows, &mut hidden);
    let changed = |stored: &Value| !crate::workflow::stored::lossless(stored);
    let Some(stored) = values.workflow.take_if(|stored| changed(stored)) else {
        return hidden;
    };
    let Stored::Known(mut workflow) = Stored::read(&stored) else {
        // Never taken (`workflow::stored::from_file`): nothing to ask.
        values.workflow = Some(stored);
        return hidden;
    };
    let mut asks = Asks {
        values,
        here,
        path,
        allows,
        hidden: &mut hidden,
    };
    // As the file has them: what is refused changes nothing about what the
    // dialog asked.
    let mut steps = workflow.exits.iter().flat_map(|exit| &exit.steps);
    let elsewhere = steps.any(|step| asks.elsewhere(step));
    for exit in &mut workflow.exits {
        exit.pieces
            .iter_mut()
            .for_each(|pieces| asks.pieces(pieces));
        asks.steps(&mut exit.steps);
    }
    asks.pieces(&mut workflow.defaults.pieces);
    if workflow.defaults.earlier_dictations {
        workflow.defaults.earlier_dictations = asks.earlier_dictations(elsewhere);
    }
    values.workflow = Some(workflow.to_json());
    hidden
}

/// Makes what the import took out of the file's `values` the imported
/// `profile`'s own, also where the defaults here say the same today: the
/// names' check, and the earlier dictations of a shortcut. Following the
/// defaults, the profile would get it back by their next change, or by one
/// undone, and send it to its own provider though nobody allowed that.
pub fn keep_out(profile: &mut Profile, values: &ProfileValues) {
    let now = &profile.values;
    if values.word_list_llm_check && !now.word_list_llm_check {
        profile.own.insert("word_list_llm_check".to_string());
    }
    for (list, were, are) in [
        ("end_keys", &values.end_keys, &now.end_keys),
        ("hold_keys", &values.hold_keys, &now.hold_keys),
        (
            "instruction_keys",
            &values.instruction_keys,
            &now.instruction_keys,
        ),
    ] {
        let sent = |id: &String| were.iter().any(|end| end.id == *id && end.send_context);
        let kept_back = are.iter().filter(|end| !end.send_context);
        let ids: Vec<String> = kept_back.map(|end| end.id.clone()).filter(sent).collect();
        if !ids.is_empty() {
            let entries = profile.own_entries.entry(list.to_string());
            entries.or_default().own.extend(ids);
        }
    }
}

/// The same for the shortcuts' lists and the switch of the names' check.
fn settle_lists(
    values: &mut ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
    path: Option<&str>,
    allows: &mut dyn FnMut(StepConsent) -> bool,
    hidden: &mut u32,
) {
    let mut lists = [
        std::mem::take(&mut values.end_keys),
        std::mem::take(&mut values.hold_keys),
        std::mem::take(&mut values.instruction_keys),
    ];
    let mut asks = Asks {
        values,
        here,
        path,
        allows,
        hidden,
    };
    for (name, list) in ["end_keys", "hold_keys", "instruction_keys"]
        .into_iter()
        .zip(&mut lists)
    {
        for end in list {
            let own = held.names_entry(name, &end.id);
            asks.end(end, own);
        }
    }
    let mut check = Step::of(Action::CheckNames);
    let checks = asks.values.word_list_llm_check && asks.step(&mut check, false);
    values.word_list_llm_check = checks;
    [values.end_keys, values.hold_keys, values.instruction_keys] = lists;
}

struct Asks<'a> {
    values: &'a ProfileValues,
    here: &'a ProfileValues,
    path: Option<&'a str>,
    allows: &'a mut dyn FnMut(StepConsent) -> bool,
    hidden: &'a mut u32,
}

impl Asks<'_> {
    /// Whether `step`, which shows `text`, is allowed.
    fn shown(&mut self, text: &str, step: StepConsent) -> bool {
        if !shows_as_written(text) {
            *self.hidden += 1;
            return false;
        }
        (self.allows)(step)
    }

    /// Whether earlier dictations may go along, `elsewhere` than to the
    /// profile's own provider and model or there: unasked where the
    /// defaults here send them there already.
    fn earlier_dictations(&mut self, elsewhere: bool) -> bool {
        (!elsewhere && self.sent_there_already()) || (self.allows)(StepConsent::EarlierDictations)
    }

    /// Whether a shortcut of the defaults here sends earlier dictations to
    /// the provider, address and model the profile uses.
    fn sent_there_already(&self) -> bool {
        let to = |values: &ProfileValues| {
            let id = &values.post_process_provider_id;
            let mut providers = values.post_process_providers.iter();
            let address = providers.find(|provider| &provider.id == id);
            (
                id.clone(),
                address.map(|provider| provider.base_url.clone()),
                values.post_process_models.get(id).cloned(),
            )
        };
        let here = self.here;
        let mut ends = [&here.end_keys, &here.hold_keys, &here.instruction_keys]
            .into_iter()
            .flatten();
        here.post_process_mode.allows()
            && to(here) == to(self.values)
            && ends.any(|end| end.send_context)
    }

    /// Whether provider `id` is set up here.
    fn known(&self, id: &str) -> bool {
        let mut providers = self.here.post_process_providers.iter();
        providers.any(|here| here.id == id)
    }

    /// The provider the imported profile sends to: the file's, or the
    /// defaults' here where the file's isn't set up here
    /// (`profile_import_trust::settle`).
    fn provider(&self) -> &str {
        let of_file = &self.values.post_process_provider_id;
        match self.known(of_file) {
            true => of_file,
            false => &self.here.post_process_provider_id,
        }
    }

    /// Whether `step` names another provider or model than the profile's.
    fn elsewhere(&self, step: &Step) -> bool {
        let provider = self.provider();
        let own = step.values.get(PROVIDER).and_then(Value::as_str);
        own.is_some_and(|own| own != provider) || self.another_model(provider, step)
    }

    /// Leaves in `steps`, an exit's, what is allowed. The values of one
    /// step count for the whole exit (`ExitValues::of`), so a model it
    /// holds for the provider another step sends to is asked for too, and
    /// earlier dictations go where any of them sends.
    fn steps(&mut self, steps: &mut Vec<Step>) {
        let elsewhere = steps.iter().any(|step| self.elsewhere(step));
        let named = steps
            .iter()
            .filter_map(|step| step.values.get(PROVIDER)?.as_str());
        let sent_to: Vec<String> = named.chain([self.provider()]).map(str::to_string).collect();
        steps.retain_mut(|step| {
            self.other_models(step, &sent_to);
            self.step(step, elsewhere)
        });
    }

    /// Leaves in `step`, of the models it holds for other providers than
    /// its own, the profile's and those allowed; one for a provider the
    /// exit doesn't send to (`sent_to`) does nothing and goes.
    fn other_models(&mut self, step: &mut Step, sent_to: &[String]) {
        let own = match step.values.get(PROVIDER).and_then(Value::as_str) {
            Some(own) => own.to_string(),
            None => self.provider().to_string(),
        };
        let Some(models) = step.values.get(MODELS).and_then(Value::as_object) else {
            return;
        };
        let others: Vec<String> = models.keys().filter(|id| **id != own).cloned().collect();
        for id in others {
            if !self.another_model(&id, step) {
                continue;
            }
            let sends = sent_to.contains(&id) && self.known(&id);
            if sends && self.sends(&id, step) {
                continue;
            }
            if let Some(Value::Object(models)) = step.values.get_mut(MODELS) {
                models.remove(&id);
                if models.is_empty() {
                    step.values.remove(MODELS);
                }
            }
        }
    }

    /// Leaves in the shortcut `end` what is allowed: all it appends or
    /// nothing of it. One the file names as the profile's own goes on
    /// sending earlier dictations when the defaults don't any more, so it
    /// is asked about also where they send them there today.
    fn end(&mut self, end: &mut EndKey, own: bool) {
        if end.send_context && !self.earlier_dictations(own) {
            end.send_context = false;
        }
        let platform = crate::settings::system_platform();
        let mut allowed = true;
        for mut step in crate::end_steps::delivery_steps(end, platform) {
            // Each is asked for, also behind one refused.
            allowed &= self.step(&mut step, false);
        }
        if !allowed {
            end.append_text.clear();
        }
    }

    fn pieces(&mut self, pieces: &mut PiecesOverride) {
        for (rule, removes) in [
            (&mut pieces.text, StepConsent::RemoveText),
            (&mut pieces.context, StepConsent::RemoveContext),
        ] {
            if let Some(rule) = rule {
                if rule.after == Some(After::Removed) && !(self.allows)(removes) {
                    rule.after = None;
                }
            }
        }
    }

    /// Leaves in `step` what is allowed; whether it stays. `elsewhere`:
    /// whether its exit sends elsewhere than the profile.
    fn step(&mut self, step: &mut Step, elsewhere: bool) -> bool {
        self.program(step);
        let text_of = |step: &Step, name: &str| {
            let value = step.values.get(name)?.as_str()?;
            Some(value.to_string())
        };
        if let Some(model) = text_of(step, SPEECH_MODEL) {
            let known = model == self.values.selected_model;
            if !known && !self.shown(&model.clone(), StepConsent::SpeechModel { model }) {
                step.values.remove(SPEECH_MODEL);
            }
        }
        if let Some(provider) = text_of(step, PROVIDER) {
            if !self.known(&provider)
                || (provider != self.provider() && !self.sends(&provider, step))
            {
                for name in [PROVIDER, MODELS, EFFORTS] {
                    step.values.remove(name);
                }
            }
        }
        let provider = self.provider().to_string();
        if text_of(step, PROVIDER).is_none_or(|own| own == provider)
            && self.another_model(&provider, step)
            && !self.sends(&provider, step)
        {
            step.values.remove(MODELS);
        }
        if step.earlier_dictations == Some(true) && !self.earlier_dictations(elsewhere) {
            step.earlier_dictations = Some(false);
        }
        match step.action {
            Action::CheckNames => {
                // Where the profile post-processes, the dialog names the
                // provider already.
                self.values.post_process_mode.allows() || self.sends(&provider, step)
            }
            Action::TypeText => {
                let text = step.text.clone().unwrap_or_default();
                if text.chars().all(|c| c == ' ') {
                    return true;
                }
                // A line break and a tab the dialog shows by a sign.
                let shown = text.replace(['\n', '\t'], "");
                self.shown(&shown, StepConsent::TypeText { text })
            }
            Action::SendKey => {
                let key = step.key.clone().unwrap_or_default();
                self.shown(&key.clone(), StepConsent::SendKey { key })
            }
            _ => true,
        }
    }

    /// Whether `step` names a model of `provider` that isn't the profile's.
    fn another_model(&self, provider: &str, step: &Step) -> bool {
        let own = step.values.get(MODELS).and_then(|own| own.get(provider));
        let models = &self.values.post_process_models;
        own.is_some_and(|own| own.as_str() != models.get(provider).map(String::as_str))
    }

    fn sends(&mut self, provider: &str, step: &Step) -> bool {
        let own = step
            .values
            .get(MODELS)
            .and_then(|models| models.get(provider));
        let model = match own.and_then(Value::as_str) {
            Some(own) => own.to_string(),
            None => {
                let models = &self.values.post_process_models;
                models.get(provider).cloned().unwrap_or_default()
            }
        };
        let step = StepConsent::SendsTo {
            provider_id: provider.to_string(),
            model: model.clone(),
        };
        self.shown(&model, step)
    }

    /// The program `step` inserts with: allowed where it is the one set up
    /// here, the one the profile was allowed or one asked for. A path the
    /// step doesn't run is never kept.
    fn program(&mut self, step: &mut Step) {
        if !step.values.contains_key(METHOD) && !step.values.contains_key(PATH) {
            return;
        }
        let external = match step.values.get(METHOD) {
            Some(own) => own == &serde_json::json!(PasteMethod::ExternalScript),
            None => self.values.paste_method == PasteMethod::ExternalScript,
        };
        if !external {
            step.values.remove(PATH);
            return;
        }
        let path = match step.values.get(PATH) {
            Some(own) => own.as_str().map(str::to_string),
            None => self.values.external_script_path.clone(),
        }
        .filter(|path| !path.is_empty());
        let set_up_here = (self.here.paste_method == PasteMethod::ExternalScript)
            .then_some(self.here.external_script_path.as_deref())
            .flatten();
        let allowed = path.as_deref().is_some_and(|path| {
            [set_up_here, self.path].contains(&Some(path))
                || self.shown(
                    path,
                    StepConsent::Program {
                        path: path.to_string(),
                    },
                )
        });
        match path.filter(|_| allowed) {
            // Held by the step itself: the profile's own may be settled.
            Some(path) => {
                step.values.insert(PATH.to_string(), Value::String(path));
            }
            None => {
                step.values.remove(PATH);
                step.values.remove(METHOD);
            }
        }
    }
}

#[cfg(test)]
mod tests;
