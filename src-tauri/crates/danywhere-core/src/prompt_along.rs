//! DanyWhere: what goes to the language model along with a profile's
//! prompts, as the prompt editor names it below its text field (one
//! sentence, each part a button that shows its words;
//! `src/components/settings/post-processing/PromptAlong.tsx`).
//!
//! **Which parts go** is read from what a dictation of the page's profile
//! runs by, never from the lists of keys by a rule of its own: every end a
//! recording can take in the workflow that runs there, one a person changed
//! in the diagram too (`workflow::make`, `workflow::ends::ends_taken`), is
//! built as a dictation's end builds it (`dictation_snapshot`), and a part
//! is named where one of those that post-process carries it: the word lists'
//! terms, earlier dictations, the collected pieces, names of the context
//! pieces as terms, the prompt a step names, a spoken instruction. An end
//! by a command from outside counts as a key's does, since a desktop's own
//! shortcuts may call the commands (Wayland); a part only a command sends
//! says so ([`AlongPart::only_by_command`]), and so does a profile whose
//! keys never post-process ([`Along::command_only`]). A kind of piece the
//! collection doesn't hold now ([`Collected`]) isn't named.
//!
//! **The words** come from the code that builds the request, never from a
//! copy: the fixed form's sections from [`llm_request::build_naming`], and
//! for a prompt with `${output}`, which brings its own form along, the
//! blocks `prompt_frame`, `dictation_context` and `collected_context` put
//! around it. They are those of the plainest end that carries the part, a
//! key's before a command's, in the form the profile's provider gets; with
//! a spoken instruction some of DanyWhere's own sentences read a little
//! differently. What depends on the dictation (the
//! dictation, earlier dictations, the pieces, the spoken instruction) is the
//! window's placeholder in the person's language ([`Placeholders`]), never a
//! real text.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app_profiles::DictationProfile;
use crate::append_text::KeyPlatform;
use crate::collected_context::{self, ContextPiece};
use crate::context_collection::{
    AfterUse, CollectedPiece, CollectedPieces, PartKind, Role, SpokenPart, TakenAtEnd, Tally,
    TextPart, TextPieces,
};
use crate::dictation_context;
use crate::dictation_snapshot::{build_followed_spoken, DictationSnapshot, SnapshotInputs};
use crate::llm_request::{self, Answering, Contents, Part};
use crate::profile_layers::Scope;
use crate::prompt_frame;
use crate::settings::{AppSettings, LLMPrompt};
use crate::workflow::ends::{ends_taken, Said};
use crate::workflow::Followed;

/// What stands in the words for what only a dictation has, in the
/// person's language.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct Placeholders {
    /// For the dictation.
    pub dictation: String,
    /// For an earlier dictation.
    pub earlier: String,
    /// For a collected piece of the context.
    pub piece: String,
    /// For a collected piece of the text.
    pub text_piece: String,
    /// For a name of a context piece that goes among the known terms.
    pub name: String,
    /// For the application a piece was taken from.
    pub app: String,
    /// For the spoken instruction.
    pub instruction: String,
}

/// Which kinds of pieces the collection holds now: a kind without a piece
/// goes along with no dictation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Collected {
    /// Text pieces the next dictation takes.
    pub text: bool,
    /// Text pieces already put in, which only a spoken instruction alone
    /// works on again (`context_collection::AFTER_USE`).
    pub disabled_text: bool,
    /// Context pieces.
    pub context: bool,
}

impl Collected {
    /// The kinds among `pieces`, the collection's.
    pub fn of(pieces: &[CollectedPiece]) -> Self {
        let holds = |which: &dyn Fn(&CollectedPiece) -> bool| pieces.iter().any(which);
        Self {
            text: holds(&|piece| piece.role == Role::Text && !piece.disabled),
            disabled_text: holds(&CollectedPiece::is_disabled_text),
            context: holds(&|piece| piece.role == Role::Context && !piece.disabled),
        }
    }
}

/// One part of what goes along.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum AlongKind {
    /// The fixed form's opening: what the model does and its general rules.
    Introduction,
    /// The word lists' terms.
    Terms,
    /// Names of the context pieces that sound like something heard, which
    /// go among the known terms (`known_terms_choice::from_context`).
    PieceNames,
    /// Earlier dictations from the same place.
    EarlierDictations,
    /// The dictation itself.
    Dictation,
    /// The collected pieces: of the text as parts of it beside the
    /// dictation, of the context in a place of their own.
    Pieces,
    /// The prompts that steps of the workflow name for their own ends.
    StepPrompts,
    /// What is said with an instruction shortcut.
    Instruction,
}

/// A part with its number, where it has one, and its words.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct AlongPart {
    pub kind: AlongKind,
    /// The terms' number; `None` for the others.
    pub count: Option<u32>,
    /// The names of the prompts the steps name; empty for the others.
    pub names: Vec<String>,
    /// What goes out, word for word, with the placeholders in place of
    /// what only a dictation has.
    pub words: String,
    /// A command from outside sends it and no key does, while a key's end
    /// post-processes too; `false` for all where [`Along::command_only`]
    /// says it of the whole profile.
    pub only_by_command: bool,
}

/// What goes along with a prompt in a profile.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct Along {
    /// Whether a dictation in the profile can be post-processed at all;
    /// without it nothing goes.
    pub post_processes: bool,
    /// No key of the profile post-processes a dictation, only a command
    /// from outside does (`workflow::On::Command`).
    pub command_only: bool,
    /// Whether the prompt has `${output}` and brings its own form.
    pub own_form: bool,
    /// The parts, in the order they go out.
    pub parts: Vec<AlongPart>,
}

/// What goes along with `prompt` (the text in the editor, which decides
/// whether the own form of `${output}` applies) in the page's `scope`: the
/// scope's values over the stored settings, as a dictation in that profile
/// has them, never those of the profile in use; with the keys `platform`
/// registers and the pieces of `collected`.
pub fn along_in_scope(
    stored: &AppSettings,
    scope: &Scope,
    prompt: &str,
    placeholders: &Placeholders,
    collected: Collected,
    platform: KeyPlatform,
) -> Along {
    let own_form = prompt_frame::uses_output_placeholder(prompt);
    let requests = requests(stored, scope, placeholders, collected, platform);
    let parts_of = |requests: &[Request]| {
        if own_form {
            in_its_own_form(requests, prompt, placeholders)
        } else {
            in_the_fixed_form(requests, placeholders)
        }
    };
    let mut parts = parts_of(&requests);
    // The keys' come first.
    let by_key = requests.partition_point(|request| !request.by_command);
    let command_only = by_key == 0 && !requests.is_empty();
    if !command_only && by_key < requests.len() {
        let of_keys: Vec<AlongKind> = parts_of(&requests[..by_key])
            .into_iter()
            .map(|part| part.kind)
            .collect();
        for part in &mut parts {
            part.only_by_command = !of_keys.contains(&part.kind);
        }
    }
    Along {
        post_processes: !requests.is_empty(),
        command_only,
        own_form,
        parts,
    }
}

/// The collection with a placeholder for each kind of piece it holds, for a
/// dictation's end to take from.
struct Standing<'a> {
    placeholders: &'a Placeholders,
    collected: Collected,
}

impl Standing<'_> {
    fn text_pieces(&self, there: bool) -> TextPieces {
        TextPieces::of(
            there
                .then(|| CollectedPiece {
                    id: String::new(),
                    text: self.placeholders.text_piece.clone(),
                    app_name: Some(self.placeholders.app.clone()),
                    app_id: None,
                    window_title: None,
                    // Collected once the dictation began, so behind it.
                    taken_at_ms: 1,
                    role: Role::Text,
                    disabled: false,
                    other: Default::default(),
                })
                .into_iter()
                .collect(),
        )
    }
}

impl CollectedPieces for Standing<'_> {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Ok(self
            .collected
            .context
            .then(|| ContextPiece {
                text: self.placeholders.piece.clone(),
                app: Some(self.placeholders.app.clone()),
            })
            .into_iter()
            .collect())
    }

    fn tally(&self) -> Result<Tally, String> {
        Ok(Tally::default())
    }

    fn take_at_end(&self, with_context: bool) -> Result<TakenAtEnd, String> {
        Ok(TakenAtEnd {
            context: if with_context {
                self.context_pieces()?
            } else {
                Vec::new()
            },
            text: self.text_pieces(self.collected.text),
            disabled: self.text_pieces(self.collected.disabled_text),
            ..TakenAtEnd::default()
        })
    }
}

/// What the post-processing after one of the profile's ends sends.
struct Request {
    terms: Vec<String>,
    /// One placeholder where earlier dictations go along.
    earlier: Vec<String>,
    /// The parts of the text: the dictation, and a text piece.
    text: Vec<TextPart>,
    pieces: Vec<ContextPiece>,
    /// The prompt its step names, where the library holds it.
    prompt: Option<LLMPrompt>,
    /// Whether a spoken instruction goes along.
    said: Option<Said>,
    /// What goes in the spoken instruction's place: that prompt, then what
    /// was said.
    command: Option<String>,
    answering: Answering,
    id: String,
    /// Whether a command from outside ends it, no key.
    by_command: bool,
}

/// The requests of the ends of `scope`'s workflow that post-process, the
/// keys' before those of commands from outside, and among each the plainest
/// first (without a spoken instruction, without a prompt of the step's).
fn requests(
    stored: &AppSettings,
    scope: &Scope,
    placeholders: &Placeholders,
    collected: Collected,
    platform: KeyPlatform,
) -> Vec<Request> {
    let mut stored = stored.clone();
    // What a new installation's end does until post-processing is set up
    // (`not_set_up_notice`) says nothing about what goes along then.
    stored.not_set_up_told = false;
    stored.onboarding_completed = true;
    let layer = match scope {
        Scope::Defaults => crate::profiles::DEFAULT_PROFILE_ID.to_string(),
        Scope::Profile { id } => id.clone(),
    };
    let values = crate::workflow::stored::followed(
        &stored,
        crate::dictation_key_inserts::values_of_scope(&stored, Some(scope)),
    );
    let library = stored.keyboard_implementation;
    let kept = Arc::new(crate::workflow::make(
        &values,
        stored.hold_threshold_ms,
        platform,
        library,
    ));
    let followed = Followed {
        layer: layer.clone(),
        kept: Arc::clone(&kept),
        ended: None,
    };
    let standing = Standing {
        placeholders,
        collected,
    };
    // Exits of one end run with the same (`workflow::edit::carried_out`).
    let mut seen = Vec::new();
    let mut requests: Vec<Request> = Vec::new();
    let heard = crate::workflow::registration::heard(&kept.values, &kept.made, platform, library);
    for end in ends_taken(&kept.made, &heard) {
        let same = (end.choice, end.said, end.by_command());
        if seen.contains(&same) {
            continue;
        }
        seen.push(same);
        let snapshot = build_followed_spoken(
            SnapshotInputs {
                stored: &stored,
                own_profile: Some(DictationProfile {
                    id: layer.clone(),
                    values: values.clone(),
                }),
                end: end.choice,
                binding_id: "",
                transcribed_with_end_values: false,
                streaming: false,
                session: 0,
                cancel_generation: 0,
                collected: &standing,
                recording_began_ms: 0,
            },
            Some(&followed),
            end.said.is_some(),
        );
        let snapshot = match end.said {
            None => snapshot,
            Some(Said::AfterDictation) => snapshot.with_spoken_instruction(false),
            Some(Said::Alone) => snapshot.with_instruction_from_rest(),
        };
        if !snapshot.post_process {
            continue;
        }
        requests.extend(
            Request::of(snapshot, end.said, placeholders)
                .into_iter()
                .map(|request| Request {
                    by_command: end.by_command(),
                    ..request
                }),
        );
    }
    requests.sort_by_key(|request| {
        let said = match request.said {
            None => 0,
            Some(Said::AfterDictation) => 1,
            Some(Said::Alone) => 2,
        };
        (request.by_command, said, request.prompt.is_some())
    });
    requests
}

impl Request {
    /// The requests of a dictation that ended with `snapshot`: one, and
    /// after a spoken instruction also the one of an instruction with
    /// nothing said before it, where that works on text already put in.
    fn of(
        snapshot: DictationSnapshot,
        said: Option<Said>,
        placeholders: &Placeholders,
    ) -> Vec<Self> {
        let dictated = |there: bool| -> Vec<SpokenPart> {
            there
                .then(|| SpokenPart {
                    text: placeholders.dictation.clone(),
                    from_ms: 0,
                })
                .into_iter()
                .collect()
        };
        let mut requests = vec![Self::with_text(
            &snapshot,
            said,
            &snapshot.text_pieces,
            &dictated(said != Some(Said::Alone)),
            placeholders,
        )];
        let last_text = !snapshot.disabled_text_pieces.is_empty()
            && AfterUse::of(&snapshot.taken.pieces.text.after).instruction_takes_disabled(
                said.is_some(),
                false,
                !snapshot.text_pieces.is_empty(),
            );
        if last_text {
            requests.push(Self::with_text(
                &snapshot,
                Some(Said::Alone),
                &snapshot.disabled_text_pieces.clone().as_last_text(),
                &[],
                placeholders,
            ));
        }
        requests
    }

    fn with_text(
        snapshot: &DictationSnapshot,
        said: Option<Said>,
        text_pieces: &TextPieces,
        spoken: &[SpokenPart],
        placeholders: &Placeholders,
    ) -> Self {
        let settings = &snapshot.settings;
        let library = &settings.post_process_prompts;
        let step_prompt = snapshot.taken.prompt_id.as_deref();
        let dictation = spoken.first().map_or("", |part| part.text.as_str());
        let of_the_step = |text: &str, said: Option<&str>| {
            crate::end_steps::step_request_instruction(step_prompt, library, text, said)
        };
        // The one place that says whether the library still holds it.
        let prompt = of_the_step(&placeholders.dictation, None).and_then(|_| {
            library
                .iter()
                .find(|prompt| Some(prompt.id.as_str()) == step_prompt)
                .cloned()
        });
        Self {
            terms: crate::word_lists::merged_vocabulary(settings)
                .into_iter()
                .filter(|term| !term.trim().is_empty())
                .collect(),
            earlier: snapshot
                .with_context
                .then(|| placeholders.earlier.clone())
                .into_iter()
                .collect(),
            text: if text_pieces.is_empty() {
                crate::context_collection::dictation_parts(&[], spoken)
            } else {
                text_pieces.parts_with(spoken)
            },
            pieces: snapshot.pieces_to_send(),
            prompt,
            said,
            command: of_the_step(dictation, said.map(|_| placeholders.instruction.as_str())),
            answering: answering(settings),
            id: llm_request::id_of(settings).to_string(),
            by_command: false,
        }
    }

    /// The system part and the message of this request in the fixed form
    /// with the known `terms`, of its text the parts `text`.
    fn built(&self, terms: &[String], text: &[&TextPart]) -> (String, String) {
        let of = |last: bool| -> Vec<Part<'_>> {
            text.iter()
                .filter(|part| part.is_last_text() == last)
                .map(|part| part.for_request())
                .collect()
        };
        let contents = Contents {
            id: &self.id,
            prompts: &[],
            terms,
            replaced: &[],
            earlier: &self.earlier,
            parts: &of(false),
            last_text: &of(true),
            pieces: &self.pieces,
            instruction: self.command.as_deref(),
        };
        llm_request::build_naming(&contents, self.answering, !self.pieces.is_empty())
    }

    /// [`Self::built`] with everything in it, the known terms with `name`
    /// where names of the context pieces can go among them.
    fn whole(&self, name: &str) -> (String, String) {
        let mut terms = self.terms.clone();
        if !self.pieces.is_empty() {
            terms.push(name.to_string());
        }
        self.built(&terms, &self.text.iter().collect::<Vec<_>>())
    }

    /// Whether the dictation itself is in it.
    fn dictation(&self) -> Option<&TextPart> {
        self.text.iter().find(|part| part.kind == PartKind::Spoken)
    }

    /// Whether a text piece is in it.
    fn has_text_piece(&self) -> bool {
        self.text.iter().any(|part| part.kind != PartKind::Spoken)
    }
}

/// How the model of `settings`' profile answers, which decides the form it
/// is asked in: one of the server's own as this computer's does, else as
/// its provider takes it (`danywhere-llm`'s flow asks the same).
fn answering(settings: &AppSettings) -> Answering {
    use crate::words_go::{server_post_processing, ServerTextTo};
    let of_the_server = server_post_processing(settings)
        .is_some_and(|hands| matches!(hands.to, ServerTextTo::OwnModel));
    let Some(provider) = settings
        .active_post_process_provider()
        .filter(|_| !of_the_server)
    else {
        return Answering::Entries;
    };
    let model = settings
        .post_process_models
        .get(&provider.id)
        .map_or("", String::as_str);
    if crate::claude_at_openrouter::takes_schema(provider, model)
        && llm_request::takes_schema(&provider.id)
        && llm_request::answers_in_entries(&provider.id)
    {
        Answering::Entries
    } else {
        Answering::Text
    }
}

/// Every term of the `requests`' word lists, each once.
fn terms_of(requests: &[Request]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in requests.iter().flat_map(|request| &request.terms) {
        if !terms.contains(term) {
            terms.push(term.clone());
        }
    }
    terms
}

/// The prompts the steps of `requests` name, each once, with the first
/// request that carries it.
fn step_prompts(requests: &[Request]) -> Vec<(&LLMPrompt, &Request)> {
    let mut prompts: Vec<(&LLMPrompt, &Request)> = Vec::new();
    for request in requests {
        if let Some(prompt) = &request.prompt {
            if !prompts.iter().any(|(other, _)| other.id == prompt.id) {
                prompts.push((prompt, request));
            }
        }
    }
    prompts
}

/// The request of `requests` that carries the most kinds of pieces, the
/// first of them; `None` where none carries one.
fn with_most_pieces(requests: &[Request]) -> Option<&Request> {
    let kinds = |request: &Request| {
        usize::from(request.has_text_piece()) + usize::from(!request.pieces.is_empty())
    };
    // `max_by_key` gives the last of equals.
    requests
        .iter()
        .rev()
        .max_by_key(|request| kinds(request))
        .filter(|request| kinds(request) > 0)
}

/// The sections named `name` in `text`, a request [`llm_request::build`]
/// made, joined by an empty line.
fn sections_named(text: &str, name: &str) -> String {
    let opening = format!(" name=\"{name}\" role=");
    text.split("\n\n<section ")
        .enumerate()
        .filter_map(|(index, chunk)| {
            let chunk = if index == 0 {
                chunk.strip_prefix("<section ")?
            } else {
                chunk
            };
            // The section's own head, never a text in it.
            chunk
                .lines()
                .next()
                .is_some_and(|head| head.contains(&opening))
                .then(|| format!("<section {chunk}"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The opening of a system part [`llm_request::build`] made: everything
/// before its first section.
fn opening(system: &str) -> String {
    system
        .split("\n\n<section ")
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `words` that say something, joined by an empty line.
fn joined(words: impl IntoIterator<Item = String>) -> String {
    words
        .into_iter()
        .filter(|words| !words.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The parts in the order they go out, those without words left out.
struct Parts(Vec<AlongPart>);

impl Parts {
    fn add(&mut self, kind: AlongKind, words: String) {
        if !words.trim().is_empty() {
            self.0.push(AlongPart {
                kind,
                count: None,
                names: Vec::new(),
                words,
                only_by_command: false,
            });
        }
    }

    fn add_terms(&mut self, terms: &[String], words: String) {
        self.add(AlongKind::Terms, words);
        if let Some(part) = self.0.last_mut() {
            if part.kind == AlongKind::Terms {
                part.count = Some(u32::try_from(terms.len()).unwrap_or(u32::MAX));
            }
        }
    }

    /// The prompts the steps of `requests` name, with `command`, the words
    /// one goes with.
    fn add_step_prompts(&mut self, requests: &[Request], command: impl Fn(&Request) -> String) {
        let prompts = step_prompts(requests);
        self.add(
            AlongKind::StepPrompts,
            joined(prompts.iter().map(|(_, request)| command(request))),
        );
        if let Some(part) = self.0.last_mut() {
            if part.kind == AlongKind::StepPrompts {
                part.names = prompts
                    .iter()
                    .map(|(prompt, _)| prompt.name.clone())
                    .collect();
            }
        }
    }
}

/// The parts of `requests` in the fixed form (`llm_request`).
fn in_the_fixed_form(requests: &[Request], placeholders: &Placeholders) -> Vec<AlongPart> {
    use llm_request::names;
    let mut parts = Parts(Vec::new());
    let Some(plainest) = requests.first() else {
        return parts.0;
    };
    let name = placeholders.name.as_str();
    parts.add(AlongKind::Introduction, opening(&plainest.whole(name).0));
    let terms = terms_of(requests);
    parts.add_terms(
        &terms,
        sections_named(&plainest.built(&terms, &[]).0, names::KNOWN_TERMS),
    );
    if let Some(request) = requests.iter().find(|request| !request.pieces.is_empty()) {
        parts.add(
            AlongKind::PieceNames,
            sections_named(
                &request.built(&[name.to_string()], &[]).0,
                names::KNOWN_TERMS,
            ),
        );
    }
    if let Some(request) = requests.iter().find(|request| !request.earlier.is_empty()) {
        parts.add(
            AlongKind::EarlierDictations,
            sections_named(&request.whole(name).0, names::EARLIER_DICTATIONS),
        );
    }
    if let Some((request, dictation)) = requests
        .iter()
        .find_map(|request| Some((request, request.dictation()?)))
    {
        parts.add(
            AlongKind::Dictation,
            sections_named(&request.built(&[], &[dictation]).1, names::TEXT),
        );
    }
    if let Some(request) = with_most_pieces(requests) {
        let (_, message) = request.whole(name);
        let of_the_text = [names::TEXT, names::LAST_TEXT]
            .into_iter()
            .filter(|_| request.has_text_piece())
            .map(|name| sections_named(&message, name));
        parts.add(
            AlongKind::Pieces,
            joined(of_the_text.chain([sections_named(&message, names::CONTEXT)])),
        );
    }
    let command = |request: &Request| {
        let (system, message) = request.whole(name);
        joined([system, message].map(|part| sections_named(&part, names::SPOKEN_INSTRUCTION)))
    };
    parts.add_step_prompts(requests, command);
    if let Some(request) = requests.iter().find(|request| request.said.is_some()) {
        parts.add(AlongKind::Instruction, command(request));
    }
    parts.0
}

/// The parts of `requests` around `prompt`, one with `${output}`, which
/// brings its own form along (`danywhere-llm`'s flow builds it of the same
/// blocks): it gets no introduction.
fn in_its_own_form(
    requests: &[Request],
    prompt: &str,
    placeholders: &Placeholders,
) -> Vec<AlongPart> {
    let mut parts = Parts(Vec::new());
    let terms_block = |terms: &[String]| {
        prompt_frame::append_known_terms("", terms)
            .trim_start()
            .to_string()
    };
    let terms = terms_of(requests);
    parts.add_terms(&terms, terms_block(&terms));
    if requests.iter().any(|request| !request.pieces.is_empty()) {
        parts.add(
            AlongKind::PieceNames,
            terms_block(std::slice::from_ref(&placeholders.name)),
        );
    }
    if let Some(request) = requests.iter().find(|request| !request.earlier.is_empty()) {
        let (block, _) = dictation_context::blocks_for_prompt(&request.earlier, &[], prompt);
        parts.add(
            AlongKind::EarlierDictations,
            if request.pieces.is_empty() {
                block
            } else {
                dictation_context::known_terms_first(&block)
            },
        );
    }
    if let Some(dictation) = requests.iter().find_map(Request::dictation) {
        parts.add(
            AlongKind::Dictation,
            prompt_frame::defuse_material(&dictation.text),
        );
    }
    if let Some(request) = with_most_pieces(requests) {
        let text = if request.text.iter().any(TextPart::is_last_text) {
            llm_request::last_text_in_own_form(
                &request
                    .text
                    .iter()
                    .map(TextPart::for_request)
                    .collect::<Vec<_>>(),
            )
        } else if request.has_text_piece() {
            crate::context_collection::join_parts(&request.text)
        } else {
            String::new()
        };
        let mut words = vec![prompt_frame::defuse_material(&text)];
        if !request.pieces.is_empty() {
            words.extend(
                collected_context::context_with_explanation(None, &request.pieces)
                    .map(std::borrow::Cow::into_owned),
            );
            words.push(collected_context::tagged_pieces(&request.pieces));
        }
        parts.add(AlongKind::Pieces, joined(words));
    }
    let command = |request: &Request| {
        prompt_frame::with_spoken_instruction_carrying(
            "",
            request.command.as_deref(),
            !request.pieces.is_empty(),
        )
    };
    parts.add_step_prompts(requests, command);
    if let Some(request) = requests.iter().find(|request| request.said.is_some()) {
        parts.add(AlongKind::Instruction, command(request));
    }
    parts.0
}

#[cfg(test)]
mod tests;
