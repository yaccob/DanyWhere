//! Measures what a model makes of names and words of a dictation beside
//! earlier dictations from the same place, which the request carries as
//! context and which may replace a name or a word of the new dictation
//! (the rule stays: what is implausible gives way to what is more
//! plausible, and a name that isn't an everyday one and sounds very much
//! like one of the context is written as there). The cases are the ones
//! that are hard to think of: two similar rare names, an everyday word that
//! sounds like a name, another person on purpose, an earlier dictation that
//! was itself misheard, numbers, abbreviations, names of another language
//! (`cases.json` beside this file, invented texts only; built into the
//! program, `--cases` reads another file).
//!
//! Each case goes through the app's own code: the earlier dictations
//! become the context block as the app builds it for them
//! (`dictation_context::context_from_parts`, the block `context_from`
//! builds from History), the prompts are those of the factory settings
//! after the setup of post-processing (`post_process_setup::make_usable`,
//! `prompt_library::requested`), and the app's flow
//! (`danywhere_llm::flow::run`) builds the request (`llm_request`), asks the
//! model through the app's client (`danywhere_llm::client`) and checks the
//! answer as a dictation's.
//!
//! Without the key (or with `--dry-run`) nothing leaves the computer: the
//! program shows each request as it would go out and writes it to the
//! file. Before anything is sent it names the tokens of all cases together,
//! estimated at a token per four bytes of UTF-8 of each request and its
//! expected answer.
//!
//! ```text
//! cd src-tauri
//! cargo run -p danywhere-llm --example earlier_dictations_names -- --out /tmp/names.jsonl
//! DANYWHERE_MEASURE_API_KEY=… cargo run -p danywhere-llm --example earlier_dictations_names -- \
//!     --provider openrouter --model google/gemma-4-26b-a4b-it --out /tmp/names.jsonl
//! ```
//!
//! `--variant without-numbers-rule` sends the app's request without one
//! sentence of the rule of the earlier dictations
//! (`danywhere_core::llm_request::NUMBERS_RULE`): that numbers, amounts,
//! dates and identifiers are never matched to them, while names and words
//! still are. It is the request from before the sentence, which came into
//! the app after a measurement with these cases (ten runs each): without
//! it an order number became the one of the earlier dictation in five of
//! ten, with it in none, and no clear difference showed with names.
//!
//! The key is read from the environment variable `DANYWHERE_MEASURE_API_KEY`
//! only, and written nowhere: where a provider sends it back, in an answer
//! or an error, it is replaced by `[key]` before anything is printed or
//! written. The file gets one line of JSON per case: its
//! verdict ("as expected", "different", "error", or "dry run" with the
//! request), what was expected and the answer or why there was none.

mod cases;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use danywhere_core::dictation_context::{context_from_parts, ContextBlock};
use danywhere_core::llm_request::NUMBERS_RULE;
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::post_process_setup;
use danywhere_core::prompt_library;
use danywhere_core::settings::{get_default_settings, AppSettings, PostProcessProvider};
use danywhere_llm::client::{self, ReasoningRequest};
use danywhere_llm::flow::{self, Answer, AnswerForm, AskError, Outcome};
use serde_json::{json, Value};

use cases::{Case, Verdict};

/// The environment variable the key is read from.
const KEY_VARIABLE: &str = "DANYWHERE_MEASURE_API_KEY";

/// How long one request may take.
const TIME_LIMIT: Duration = Duration::from_secs(120);

/// The request's id (`llm_request::id_of`): the app makes one at random per
/// computer; the measurement has one of its own.
const ID: &str = "measur";

/// Bytes of UTF-8 per token of the estimate.
const BYTES_PER_TOKEN: usize = 4;

/// The cases built into the program, `cases.json` beside this file.
const BUILT_IN_CASES: &str = include_str!("cases.json");

/// What stands in a printed or written text in the key's place.
const KEY_MARK: &str = "[key]";

const HELP: &str = "earlier_dictations_names: measures what a model makes of names and words of a
dictation beside earlier dictations from the same place.

Without the key in DANYWHERE_MEASURE_API_KEY, or with --dry-run, nothing is sent: the requests
are shown and written to the file, with the estimated tokens of all cases.

Options:
  --dry-run              send nothing, show the requests
  --provider ID          a provider of the app's list (openai, openrouter, anthropic, groq, gemini,
                         custom, ...); default custom
  --base-url URL         the provider's base address; default the provider's own
  --model NAME           the model (required unless dry)
  --structured yes|no    whether the answer is asked for with a schema; default the provider's
  --only ID,ID           only these cases
  --out FILE             one line of JSON per case; default earlier_dictations_names.jsonl
  --cases FILE           default the cases built into the program (cases.json beside its source)
  --variant app|without-numbers-rule
                         app: the app's request, byte for byte (default); without-numbers-rule: the
                         same without the sentence in the rule of the earlier dictations that
                         numbers, amounts, dates and identifiers are never matched to them
  --quiet                don't print the requests of a dry run, only the table";

/// Which request a run sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// The app's request, byte for byte.
    App,
    /// The app's request without [`NUMBERS_RULE`] in the rule of the
    /// earlier dictations.
    WithoutNumbersRule,
}

impl Variant {
    pub fn word(self) -> &'static str {
        match self {
            Variant::App => "app",
            Variant::WithoutNumbersRule => "without-numbers-rule",
        }
    }

    fn of(word: &str) -> Result<Self, String> {
        match word {
            "app" => Ok(Variant::App),
            "without-numbers-rule" => Ok(Variant::WithoutNumbersRule),
            other => Err(format!(
                "--variant: app or without-numbers-rule, not {other}"
            )),
        }
    }
}

/// `text`, a request's system part or its one message, as `variant` sends
/// it.
pub fn with_variant(text: String, variant: Variant) -> String {
    match variant {
        Variant::App => text,
        Variant::WithoutNumbersRule => text.replacen(&format!(" {NUMBERS_RULE}"), "", 1),
    }
}

/// What a run is asked to do.
#[derive(Debug, Clone)]
pub struct Config {
    pub dry_run: bool,
    pub provider: PostProcessProvider,
    pub model: String,
    pub only: Vec<String>,
    pub out: PathBuf,
    /// `None`: the cases built into the program.
    pub cases: Option<PathBuf>,
    pub quiet: bool,
    pub variant: Variant,
}

fn provider(id: &str) -> Result<PostProcessProvider, String> {
    get_default_settings()
        .post_process_providers
        .into_iter()
        .find(|provider| provider.id == id)
        .ok_or_else(|| format!("no provider {id} in the app's list"))
}

impl Config {
    /// What `args` ask for, after the program's name.
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let mut config = Config {
            dry_run: false,
            provider: provider("custom")?,
            model: String::new(),
            only: Vec::new(),
            out: PathBuf::from("earlier_dictations_names.jsonl"),
            cases: None,
            quiet: false,
            variant: Variant::App,
        };
        let mut base_url = None;
        let mut structured = None;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{arg} needs a value"))
            };
            match arg.as_str() {
                "--dry-run" => config.dry_run = true,
                "--quiet" => config.quiet = true,
                "--provider" => config.provider = provider(&value()?)?,
                "--base-url" => base_url = Some(value()?),
                "--model" => config.model = value()?,
                "--structured" => {
                    structured = Some(match value()?.as_str() {
                        "yes" => true,
                        "no" => false,
                        other => return Err(format!("--structured: yes or no, not {other}")),
                    })
                }
                "--only" => config.only = value()?.split(',').map(str::to_string).collect(),
                "--out" => config.out = PathBuf::from(value()?),
                "--cases" => config.cases = Some(PathBuf::from(value()?)),
                "--variant" => config.variant = Variant::of(&value()?)?,
                other => return Err(format!("unknown option {other}; --help lists them")),
            }
        }
        if let Some(base_url) = base_url {
            config.provider.base_url = base_url;
        }
        if let Some(structured) = structured {
            config.provider.supports_structured_output = structured;
        }
        Ok(config)
    }

    /// The cases of `--cases`, else those built into the program.
    pub fn read_cases(&self) -> Result<Vec<Case>, String> {
        match &self.cases {
            Some(path) => cases::read(path),
            None => cases::parse(BUILT_IN_CASES).map_err(|e| format!("built-in cases: {e}")),
        }
    }
}

/// `text` with every `key` in it replaced by `[key]`.
fn without_key(text: &str, key: &str) -> String {
    if key.is_empty() {
        text.to_string()
    } else {
        text.replace(key, KEY_MARK)
    }
}

/// The values the app hands the flow for one case's post-processing.
pub struct Values {
    pub instructions: String,
    pub prompts: Vec<String>,
    pub context: Option<ContextBlock>,
}

/// The factory settings once post-processing was set up
/// (`post_process_setup::make_usable`, as the setup's end does): the
/// factory prompt switched on.
pub fn set_up_settings() -> AppSettings {
    let mut settings = get_default_settings();
    post_process_setup::make_usable(&mut settings).expect("the factory settings take a setup");
    settings
}

/// The values of `case` as the app has them with its factory settings
/// after a setup: the factory profile's prompts, and the case's earlier
/// dictations as the context block of earlier dictations.
pub fn values_of(case: &Case) -> Values {
    let settings = set_up_settings();
    let prompts = prompt_library::requested(&settings);
    let instructions = prompt_library::request_instructions(&prompts);
    let prompt_texts = prompts.iter().map(|prompt| prompt.prompt.clone()).collect();
    let context = context_from_parts(&case.earlier, &[], &instructions);
    Values {
        instructions,
        prompts: prompt_texts,
        context,
    }
}

/// The flow's request for `case` with `values`, as `actions.rs` builds it.
pub fn request_of<'a>(case: &'a Case, values: &'a Values) -> flow::Request<'a> {
    flow::Request {
        text: &case.heard,
        instruction: None,
        instructions: &values.instructions,
        prompts: &values.prompts,
        id: ID,
        known_terms: &case.terms,
        context: values.context.as_ref(),
        time_limit: Some(TIME_LIMIT),
    }
}

/// One request as it would go out.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    /// The system part; `None` for one message.
    pub system: Option<String>,
    pub user: String,
    pub schema: Option<Value>,
}

impl Sent {
    fn bytes(&self) -> usize {
        self.system.as_ref().map_or(0, String::len)
            + self.user.len()
            + self
                .schema
                .as_ref()
                .map_or(0, |schema| schema.to_string().len())
    }
}

/// A model that answers nobody: it keeps what it was asked and ends the
/// flow without asking again, so the request is the one that would go out
/// first.
pub struct Capture {
    provider: PostProcessProvider,
    pub seen: Mutex<Vec<Sent>>,
}

impl Capture {
    pub fn new(provider: &PostProcessProvider) -> Self {
        Self {
            provider: provider.clone(),
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl flow::Model for Capture {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    fn structured(&self) -> bool {
        self.provider.supports_structured_output
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: Value,
        _answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.seen.lock().unwrap().push(Sent {
            system: Some(system),
            user,
            schema: Some(schema),
        });
        Err(AskError::Final(FailureReason::NoProvider))
    }

    async fn ask(&self, message: String, _answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.seen.lock().unwrap().push(Sent {
            system: None,
            user: message,
            schema: None,
        });
        Err(AskError::Final(FailureReason::NoProvider))
    }
}

/// The request `case` would send to `provider`, built by the app's flow.
pub async fn request_for(
    case: &Case,
    provider: &PostProcessProvider,
    variant: Variant,
) -> Result<Sent, String> {
    let values = values_of(case);
    let capture = Capture::new(provider);
    let _ = flow::run(&request_of(case, &values), &capture).await;
    let seen = capture.seen.into_inner().unwrap();
    let mut sent = seen
        .into_iter()
        .next()
        .ok_or_else(|| format!("{}: the flow asked nobody", case.id))?;
    let text = sent.system.as_mut().unwrap_or(&mut sent.user);
    let changed = with_variant(text.clone(), variant);
    if variant == Variant::WithoutNumbersRule && changed == *text {
        return Err(format!(
            "{}: the request has no sentence on numbers to take out",
            case.id
        ));
    }
    *text = changed;
    Ok(sent)
}

/// The provider asked for real, through the app's client.
struct Provider {
    provider: PostProcessProvider,
    key: String,
    model: String,
    effort_memory: EffortMemory,
    variant: Variant,
}

impl Provider {
    fn reasoning(&self, answer_limit: Option<u64>) -> ReasoningRequest {
        ReasoningRequest {
            disable_by_default: false,
            effort: None,
            extra_fields: Default::default(),
            answer_limit,
            answer_bytes: 0,
            effort_memory: self.effort_memory.clone(),
        }
    }

    fn reason(&self, error: &str) -> FailureReason {
        classify_provider_error(&self.provider.id, error, !self.key.is_empty())
    }
}

impl flow::Model for Provider {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    fn structured(&self) -> bool {
        self.provider.supports_structured_output
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        client::send_chat_completion_with_schema(
            &self.provider,
            self.key.clone(),
            &self.model,
            user,
            Some(with_variant(system, self.variant)),
            Some(schema),
            &self.reasoning(answer_limit),
        )
        .await
        .map(|completion| Answer {
            content: completion.content,
            effort_ignored: completion.effort_ignored,
            form: AnswerForm::Json,
        })
        .map_err(|error| AskError::Failed(self.reason(&error)))
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        client::send_chat_completion(
            &self.provider,
            self.key.clone(),
            &self.model,
            with_variant(message, self.variant),
            &self.reasoning(answer_limit),
        )
        .await
        .map(|completion| Answer {
            content: completion.content,
            effort_ignored: completion.effort_ignored,
            form: AnswerForm::Text,
        })
        .map_err(|error| AskError::Failed(self.reason(&error)))
    }
}

/// What one case came to.
#[derive(Debug, Clone)]
pub struct Row {
    pub case: Case,
    pub verdict: Verdict,
    /// The answer, or why there was none; `None` in a dry run.
    pub answer: Option<Result<String, String>>,
    /// The request, in a dry run.
    pub request: Option<Sent>,
}

/// The estimated tokens of all `cases` together: what their requests to
/// `provider` carry, and what their expected answers would.
pub async fn estimate(
    cases: &[Case],
    provider: &PostProcessProvider,
    variant: Variant,
) -> Result<(usize, usize, Vec<Sent>), String> {
    let mut sent = Vec::new();
    let mut tokens_in = 0;
    let mut tokens_out = 0;
    for case in cases {
        let request = request_for(case, provider, variant).await?;
        tokens_in += request.bytes().div_ceil(BYTES_PER_TOKEN);
        // The answer's text in its JSON, `{"parts":["…"]}`.
        tokens_out += (case.expected.len() + 14).div_ceil(BYTES_PER_TOKEN);
        sent.push(request);
    }
    Ok((tokens_in, tokens_out, sent))
}

/// Asks the model for every case, one after the other, with `key`.
pub async fn measure(config: &Config, cases: &[Case], key: &str) -> Vec<Row> {
    let model = Provider {
        provider: config.provider.clone(),
        key: key.to_string(),
        model: config.model.clone(),
        effort_memory: EffortMemory::new(),
        variant: config.variant,
    };
    let mut rows = Vec::new();
    for case in cases {
        let values = values_of(case);
        let answer = match flow::run(&request_of(case, &values), &model).await {
            Outcome::Done(done) => Ok(without_key(&done.text, key)),
            Outcome::Failed(reason) => Err(without_key(&format!("failed: {reason:?}"), key)),
            Outcome::TimedOut(limit) => Err(format!("timed out after {limit:?}")),
            Outcome::Skipped => Err("skipped".to_string()),
        };
        let verdict = match &answer {
            Ok(text) => cases::judge(case, text),
            Err(_) => Verdict::Error,
        };
        rows.push(Row {
            case: case.clone(),
            verdict,
            answer: Some(answer),
            request: None,
        });
    }
    rows
}

/// Every row as a line of JSON.
pub fn lines(rows: &[Row], variant: Variant) -> String {
    let mut out = String::new();
    for row in rows {
        let (answer, failure) = match &row.answer {
            Some(Ok(answer)) => (Some(answer.as_str()), None),
            Some(Err(why)) => (None, Some(why.as_str())),
            None => (None, None),
        };
        let request = row
            .request
            .as_ref()
            .map(|sent| json!({ "system": sent.system, "user": sent.user, "schema": sent.schema }));
        let line = json!({
            "case": row.case.id,
            "variant": variant.word(),
            "obvious": row.case.obvious,
            "verdict": row.verdict.word(),
            "heard": row.case.heard,
            "expected": row.case.expected,
            "answer": answer,
            "failure": failure,
            "request": request,
        });
        out.push_str(&line.to_string());
        out.push('\n');
    }
    out
}

/// One line per case, and the counts.
pub fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    for row in rows {
        out.push_str(&format!("{:<14} {}\n", row.verdict.word(), row.case.id));
    }
    for verdict in [
        Verdict::AsExpected,
        Verdict::Different,
        Verdict::Error,
        Verdict::DryRun,
    ] {
        let count = rows.iter().filter(|row| row.verdict == verdict).count();
        if count > 0 {
            out.push_str(&format!("{}: {count} of {}\n", verdict.word(), rows.len()));
        }
    }
    out
}

/// The run `config` asks for, with `key` (empty: dry); what it prints.
pub async fn run(config: &Config, key: &str) -> Result<String, String> {
    let cases: Vec<Case> = config
        .read_cases()?
        .into_iter()
        .filter(|case| config.only.is_empty() || config.only.contains(&case.id))
        .collect();
    if cases.is_empty() {
        return Err("no case to measure".to_string());
    }
    let dry = config.dry_run || key.is_empty();
    if !dry && config.model.is_empty() {
        return Err("--model is missing".to_string());
    }
    let (tokens_in, tokens_out, sent) = estimate(&cases, &config.provider, config.variant).await?;
    let mut out = format!(
        "request: {}\n{} cases, about {} tokens together: {tokens_in} in, {tokens_out} out \
         (a token per {BYTES_PER_TOKEN} bytes of UTF-8; the provider's tokenizer counts otherwise)\n",
        config.variant.word(),
        cases.len(),
        tokens_in + tokens_out,
    );
    let rows: Vec<Row> = if dry {
        out.push_str("dry run: nothing is sent\n");
        cases
            .into_iter()
            .zip(sent)
            .map(|(case, request)| Row {
                case,
                verdict: Verdict::DryRun,
                answer: None,
                request: Some(request),
            })
            .collect()
    } else {
        // The count goes out before the first request.
        print!("{out}");
        out.clear();
        measure(config, &cases, key).await
    };
    if dry && !config.quiet {
        for row in &rows {
            let Some(sent) = &row.request else { continue };
            out.push_str(&format!("\n===== {} =====\n", row.case.id));
            if let Some(system) = &sent.system {
                out.push_str(&format!("--- system ---\n{system}\n"));
            }
            out.push_str(&format!("--- user ---\n{}\n", sent.user));
        }
        out.push('\n');
    }
    std::fs::write(&config.out, lines(&rows, config.variant))
        .map_err(|e| format!("{}: {e}", config.out.display()))?;
    out.push_str(&table(&rows));
    out.push_str(&format!("written to {}\n", config.out.display()));
    Ok(without_key(&out, key))
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{HELP}");
        return;
    }
    let outcome = match Config::from_args(&args) {
        Ok(config) => {
            let key = std::env::var(KEY_VARIABLE).unwrap_or_default();
            run(&config, key.trim()).await
        }
        Err(why) => Err(why),
    };
    match outcome {
        Ok(out) => print!("{out}"),
        Err(why) => {
            eprintln!("earlier_dictations_names: {why}");
            std::process::exit(2);
        }
    }
}
