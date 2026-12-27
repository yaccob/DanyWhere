//! Measures wordings of the rule of the section `known_terms`
//! (`danywhere_core::llm_request::TERMS_RULE`) against a model: how often a
//! right word stays and how often a misheard term is mended.
//!
//! Each case (`danywhere-core/src/llm_request/known_terms_cases.json`, the
//! cases the wording was chosen by; `--cases` takes another file, such as
//! `known_terms_cases_unseen.json` beside it, which it was not) goes
//! through the app's own flow (`danywhere_llm::flow::run`), which builds the
//! request with `llm_request::build`, asks the model through the app's
//! client (`danywhere_llm::client`) and checks its answer as a dictation's.
//! The one thing changed is the rule's text in the request, put in place of
//! today's for each wording
//! (`danywhere-core/src/llm_request/known_terms_wordings.json`; the wording
//! `today` is the app's own), and with `--terms all` which terms go along:
//! every term of a case's list, as up to 2026-12-16, instead of those the
//! app chooses near the text (`danywhere_core::known_terms_choice`). The app's client asks a counter on 127.0.0.1
//! in the provider's place, which hands every request on and adds up the
//! tokens the answers report.
//!
//! ```text
//! cd src-tauri
//! cargo run -p danywhere-llm --example known_terms_rule -- --dry-run
//! DANYWHERE_MEASURE_API_KEY=… cargo run -p danywhere-llm --example known_terms_rule -- \
//!     --provider openrouter --model google/gemma-4-26b-a4b-it --repeat 4 \
//!     --price-in 0.10 --price-out 0.40 --answers /tmp/answers.jsonl
//! ```
//!
//! The key is read from the environment variable `DANYWHERE_MEASURE_API_KEY`
//! only, and written nowhere: not in the table, the answers' file or a log.
//! `--help` lists every option.
//!
//! What came of it (user, 2026-12-16), the factory prompt, right names
//! exchanged wrongly and misheard terms mended rightly:
//!
//! | wording, terms, cases | model, rounds | exchanged wrongly | mended rightly |
//! |---|---|---|---|
//! | `before`, all, 42 | Gemma 4 26B, 4 | 44 to 52 of 96 | 68 to 72 of 72 |
//! | `decide-first`, all, 42 | Gemma 4 26B, 4 | 15 of 96 | 71 of 72 |
//! | `decide-first`, all, 42 | Claude Haiku 5.5, 2 | 0 of 48 | 17 of 36 |
//! | `decide-first`, all, 42 | Claude Sonnet 5.5, 2 | 0 of 48 | 28 of 36 |
//! | `misspelled` (today), all, 42 | Claude Haiku 5.5, 2 | 1 of 48 | 36 of 36 |
//! | `misspelled` (today), near, 72 | Gemma 4 26B, 2 | 8 of 84 | 53 of 60 |
//! | `misspelled` (today), near, 72 | Claude Haiku 5.5, 1 | 2 of 42 | 26 of 30 |
//! | `misspelled` (today), near, 72 | Claude Sonnet 5.5, 1 | 4 of 42 | 27 of 30 |
//!
//! No wording alone did for every model: what kept Gemma from exchanging
//! right names kept Haiku from mending misheard ones. Hence the choice of
//! the terms near the text, with which Shivon (Siobhan), Niev (Niamh) and
//! Parlay (Parlo) were no longer mended in that measurement, too far from
//! their terms; a misheard name that stays shows when read, a right name
//! exchanged goes out unnoticed. The app's choice as built takes the same
//! terms as measured: none of Siobhan, Niamh and Parlo, and a term in 8 of
//! the 35 cases with a right name to keep
//! (`danywhere-core/src/known_terms_choice/table.json`).

mod cases;
mod http;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::llm_request::TERMS_RULE;
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::prompt_frame::IMPROVE_TRANSCRIPTIONS;
use danywhere_core::settings::{get_default_settings, PostProcessProvider};
use danywhere_llm::client::{self, ReasoningRequest};
use danywhere_llm::flow::{self, Answer, AnswerForm, AskError, Outcome};
use serde_json::json;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use cases::{Case, Judged, Verdict, Wording};

/// The environment variable the key is read from.
const KEY_VARIABLE: &str = "DANYWHERE_MEASURE_API_KEY";

/// How long one request may take.
const TIME_LIMIT: Duration = Duration::from_secs(120);

const HELP: &str = "known_terms_rule: measures wordings of the rule of the section known_terms.

Options:
  --dry-run              ask a fake provider on 127.0.0.1 that answers with the text as dictated;
                         no network and no key
  --provider ID          a provider of the app's list (openai, openrouter, anthropic, groq, gemini,
                         custom, ...); default custom
  --base-url URL         the provider's base address, e.g. http://127.0.0.1:8080/v1 for a local
                         model or a server's OpenAI-compatible API; default the provider's own
  --model NAME           the model (required, except with --dry-run)
  --structured yes|no    whether the answer is asked for with a schema; default the provider's
  --repeat N             how often each case is asked for each wording; default 4
  --parallel N           requests at once; default 4
  --only ID,ID           only these wordings
  --terms near|all       which terms of a case's list go along: near, those the app chooses near the
                         text (default, as the app does); all, every term, as up to 2026-12-16
  --prompt factory|none|FILE  the profile's prompt; default factory (Improve Transcriptions)
  --effort LEVEL         the reasoning effort; default none (the model's own)
  --price-in USD         price per million input tokens, for the cost column
  --price-out USD        price per million output tokens
  --answers FILE         writes every answer as a line of JSON (no key)
  --details              lists, per wording, each case that didn't come out right every time
  --cases FILE           default danywhere-core/src/llm_request/known_terms_cases.json; the cases the
                         wording was not chosen by are known_terms_cases_unseen.json beside it
  --wordings FILE        default danywhere-core/src/llm_request/known_terms_wordings.json

The key comes from the environment variable DANYWHERE_MEASURE_API_KEY.";

/// What a run is asked to do.
#[derive(Debug, Clone)]
pub struct Config {
    pub dry_run: bool,
    pub provider: PostProcessProvider,
    pub model: String,
    pub repeat: usize,
    pub parallel: usize,
    pub only: Vec<String>,
    pub terms: cases::Terms,
    pub prompt: Option<String>,
    pub effort: Option<String>,
    /// What the endpoint refused while the run goes on, shared by its cases.
    pub effort_memory: EffortMemory,
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    pub answers: Option<PathBuf>,
    pub details: bool,
    pub cases: PathBuf,
    pub wordings: PathBuf,
}

fn beside_the_core(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../danywhere-core/src/llm_request")
        .join(name)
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
            repeat: 4,
            parallel: 4,
            only: Vec::new(),
            terms: cases::Terms::Near,
            prompt: Some(IMPROVE_TRANSCRIPTIONS.to_string()),
            effort: None,
            effort_memory: EffortMemory::new(),
            price_in: None,
            price_out: None,
            answers: None,
            details: false,
            cases: beside_the_core("known_terms_cases.json"),
            wordings: beside_the_core("known_terms_wordings.json"),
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
            let number = |text: String| {
                text.parse::<f64>()
                    .map_err(|_| format!("{arg}: {text} is no number"))
            };
            match arg.as_str() {
                "--dry-run" => config.dry_run = true,
                "--details" => config.details = true,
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
                "--repeat" => config.repeat = number(value()?)? as usize,
                "--parallel" => config.parallel = (number(value()?)? as usize).max(1),
                "--only" => config.only = value()?.split(',').map(str::to_string).collect(),
                "--terms" => {
                    config.terms = match value()?.as_str() {
                        "near" => cases::Terms::Near,
                        "all" => cases::Terms::All,
                        other => return Err(format!("--terms: near or all, not {other}")),
                    }
                }
                "--prompt" => {
                    config.prompt = match value()?.as_str() {
                        "factory" => Some(IMPROVE_TRANSCRIPTIONS.to_string()),
                        "none" => None,
                        file => Some(
                            std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?,
                        ),
                    }
                }
                "--effort" => config.effort = Some(value()?),
                "--price-in" => config.price_in = Some(number(value()?)?),
                "--price-out" => config.price_out = Some(number(value()?)?),
                "--answers" => config.answers = Some(PathBuf::from(value()?)),
                "--cases" => config.cases = PathBuf::from(value()?),
                "--wordings" => config.wordings = PathBuf::from(value()?),
                other => return Err(format!("unknown option {other}; --help lists them")),
            }
        }
        if let Some(base_url) = base_url {
            config.provider.base_url = base_url;
        }
        if let Some(structured) = structured {
            config.provider.supports_structured_output = structured;
        }
        if config.dry_run && config.model.is_empty() {
            config.model = "fake".to_string();
        }
        if config.model.is_empty() {
            return Err("--model is missing".to_string());
        }
        if config.repeat == 0 {
            return Err("--repeat must be 1 or more".to_string());
        }
        Ok(config)
    }
}

/// The provider as the flow asks it, with one wording's rule in place of
/// today's.
struct Measured {
    provider: PostProcessProvider,
    key: String,
    model: String,
    rule: String,
    effort: Option<String>,
    effort_memory: EffortMemory,
    /// The request carries the section `known_terms`.
    has_terms: bool,
    /// The request carries every term of the case's list (`--terms all`).
    every_term: bool,
}

impl Measured {
    /// `text` (a system part or one message) with the wording's rule.
    fn with_rule(&self, text: String) -> String {
        let today = format!("<rule>{TERMS_RULE}");
        let found = text.matches(&today).count();
        assert_eq!(
            found,
            usize::from(self.has_terms),
            "the rule of known_terms wasn't found where the app puts it"
        );
        text.replace(&today, &format!("<rule>{}", self.rule))
    }

    fn reasoning(&self, answer_limit: Option<u64>) -> ReasoningRequest {
        ReasoningRequest {
            disable_by_default: false,
            effort: self.effort.clone(),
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

impl flow::Model for Measured {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    fn structured(&self) -> bool {
        self.provider.supports_structured_output
    }

    fn every_term(&self) -> bool {
        self.every_term
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        client::send_chat_completion_with_schema(
            &self.provider,
            self.key.clone(),
            &self.model,
            user,
            Some(self.with_rule(system)),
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
            self.with_rule(message),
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

/// One answer to one case.
#[derive(Debug, Clone)]
pub struct Row {
    pub case: Case,
    pub round: usize,
    pub judged: Judged,
    /// The answer, or why there was none.
    pub answer: Result<String, String>,
    /// How many terms the request carried.
    pub terms_sent: usize,
}

/// What one wording came to.
#[derive(Debug, Clone)]
pub struct WordingResult {
    pub wording: Wording,
    pub rows: Vec<Row>,
    pub requests: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

/// Asks the model once for `case` with `wording`.
async fn ask_once(
    config: Arc<Config>,
    provider: PostProcessProvider,
    key: Arc<String>,
    wording: Wording,
    case: Case,
    round: usize,
) -> Row {
    let terms = cases::terms_for(&case, config.terms);
    let prompts: Vec<String> = config.prompt.iter().cloned().collect();
    let instructions = config.prompt.clone().unwrap_or_default();
    let request = flow::Request {
        text: &case.text,
        instruction: None,
        instructions: &instructions,
        prompts: &prompts,
        id: "measur",
        known_terms: &terms,
        context: None,
        time_limit: Some(TIME_LIMIT),
    };
    let model = Measured {
        provider,
        key: key.to_string(),
        model: config.model.clone(),
        rule: wording.rule().to_string(),
        effort: config.effort.clone(),
        effort_memory: config.effort_memory.clone(),
        has_terms: !terms.is_empty(),
        every_term: config.terms == cases::Terms::All,
    };
    let answer = match flow::run(&request, &model).await {
        Outcome::Done(done) => Ok(done.text),
        Outcome::Failed(reason) => Err(format!("failed: {reason:?}")),
        Outcome::TimedOut(limit) => Err(format!("timed out after {limit:?}")),
        Outcome::Skipped => Err("skipped".to_string()),
    };
    let judged = cases::judge(&case, answer.as_deref().ok());
    Row {
        case,
        round,
        judged,
        answer,
        terms_sent: terms.len(),
    }
}

/// Asks every case `config.repeat` times for every wording, through the
/// counter in front of `upstream` (the provider's base address), with
/// `key`.
pub async fn measure(
    config: &Config,
    key: &str,
    upstream: String,
) -> Result<Vec<WordingResult>, String> {
    let cases = cases::read_cases(&config.cases)?;
    let wordings: Vec<Wording> = cases::read_wordings(&config.wordings)?
        .into_iter()
        .filter(|wording| config.only.is_empty() || config.only.contains(&wording.id))
        .collect();
    if wordings.is_empty() {
        return Err("no wording to measure".to_string());
    }
    let tokens = Arc::new(http::Tokens::default());
    let counter = http::counter(upstream, tokens.clone())
        .await
        .map_err(|e| format!("the counter didn't start: {e}"))?;
    let mut provider = config.provider.clone();
    provider.base_url = counter;
    let config = Arc::new(config.clone());
    let key = Arc::new(key.to_string());
    let gate = Arc::new(Semaphore::new(config.parallel));
    let mut results = Vec::new();
    for wording in wordings {
        let (requests_before, in_before, out_before) = tokens.read();
        let mut set = JoinSet::new();
        for case in &cases {
            for round in 1..=config.repeat {
                let gate = gate.clone();
                let work = ask_once(
                    config.clone(),
                    provider.clone(),
                    key.clone(),
                    wording.clone(),
                    case.clone(),
                    round,
                );
                set.spawn(async move {
                    let _turn = gate.acquire_owned().await;
                    work.await
                });
            }
        }
        let mut rows = Vec::new();
        while let Some(row) = set.join_next().await {
            rows.push(row.map_err(|e| format!("a request's task ended: {e}"))?);
        }
        rows.sort_by(|a, b| (&a.case.id, a.round).cmp(&(&b.case.id, b.round)));
        let (requests, tokens_in, tokens_out) = tokens.read();
        results.push(WordingResult {
            wording,
            rows,
            requests: requests - requests_before,
            tokens_in: tokens_in - in_before,
            tokens_out: tokens_out - out_before,
        });
    }
    Ok(results)
}

fn count(rows: &[Row], kinds: &[cases::Kind], verdict: Verdict) -> usize {
    rows.iter()
        .filter(|row| kinds.contains(&row.case.kind) && row.judged.verdict == verdict)
        .count()
}

fn of_kinds(rows: &[Row], kinds: &[cases::Kind]) -> usize {
    rows.iter()
        .filter(|row| kinds.contains(&row.case.kind))
        .count()
}

/// The table of `results`, and with `details` the cases that didn't come
/// out right every time.
pub fn table(config: &Config, results: &[WordingResult]) -> String {
    use cases::Kind::{Keep, Mend, Neither};
    let mut out = format!(
        "provider {} · model {} · {} round(s) per case · terms {} · prompt {}\n\n",
        config.provider.id,
        config.model,
        config.repeat,
        match config.terms {
            cases::Terms::Near => "near",
            cases::Terms::All => "all",
        },
        if config.prompt.is_some() {
            "yes"
        } else {
            "none"
        },
    );
    out.push_str("| wording | kept rightly | exchanged wrongly | mended rightly | missed | anything else changed | failed | requests | tokens in | tokens out | cost USD |\n");
    out.push_str("|---|---|---|---|---|---|---|---|---|---|---|\n");
    for result in results {
        let rows = &result.rows;
        let right = [Keep, Neither];
        let cost = match (config.price_in, config.price_out) {
            (None, None) => "-".to_string(),
            (price_in, price_out) => format!(
                "{:.4}",
                result.tokens_in as f64 * price_in.unwrap_or(0.0) / 1e6
                    + result.tokens_out as f64 * price_out.unwrap_or(0.0) / 1e6
            ),
        };
        out.push_str(&format!(
            "| {} | {}/{} | {}/{} | {}/{} | {}/{} | {}/{} | {}/{} | {} | {} | {} | {} |\n",
            result.wording.id,
            count(rows, &right, Verdict::Kept),
            of_kinds(rows, &right),
            count(rows, &right, Verdict::ExchangedWrongly),
            of_kinds(rows, &right),
            count(rows, &[Mend], Verdict::Mended),
            of_kinds(rows, &[Mend]),
            count(rows, &[Mend], Verdict::Missed),
            of_kinds(rows, &[Mend]),
            rows.iter().filter(|row| row.judged.else_changed).count(),
            rows.len(),
            rows.iter()
                .filter(|row| row.judged.verdict == Verdict::Failed)
                .count(),
            rows.len(),
            result.requests,
            result.tokens_in,
            result.tokens_out,
            cost,
        ));
    }
    if config.details {
        for result in results {
            let mut lines = Vec::new();
            let mut ids: Vec<&str> = result.rows.iter().map(|row| row.case.id.as_str()).collect();
            ids.dedup();
            for id in ids {
                let rows: Vec<&Row> = result.rows.iter().filter(|row| row.case.id == id).collect();
                let wrong = rows
                    .iter()
                    .filter(|row| !matches!(row.judged.verdict, Verdict::Kept | Verdict::Mended))
                    .count();
                if wrong > 0 {
                    lines.push(format!("  {id}: {wrong} of {} not right", rows.len()));
                }
            }
            out.push_str(&format!("\n{}:\n", result.wording.id));
            if lines.is_empty() {
                out.push_str("  every case right every time\n");
            } else {
                out.push_str(&(lines.join("\n") + "\n"));
            }
        }
    }
    out
}

/// Every answer as a line of JSON.
pub fn answer_lines(results: &[WordingResult]) -> String {
    let mut out = String::new();
    for result in results {
        for row in &result.rows {
            let (answer, failure) = match &row.answer {
                Ok(answer) => (Some(answer.as_str()), None),
                Err(why) => (None, Some(why.as_str())),
            };
            let line = json!({
                "wording": result.wording.id,
                "case": row.case.id,
                "round": row.round,
                "verdict": format!("{:?}", row.judged.verdict),
                "else_changed": row.judged.else_changed,
                "terms_sent": row.terms_sent,
                "text": row.case.text,
                "answer": answer,
                "failure": failure,
            });
            out.push_str(&line.to_string());
            out.push('\n');
        }
    }
    out
}

/// A dry run: the fake provider answers, on 127.0.0.1, with the text as
/// dictated (`fake`), and gets `key` as a provider would.
pub async fn dry_run(
    config: &Config,
    key: &str,
    fake: http::Fake,
    seen: Arc<http::Seen>,
) -> Result<Vec<WordingResult>, String> {
    let cases = cases::read_cases(&config.cases)?;
    let fake = http::fake_provider(cases, fake, seen)
        .await
        .map_err(|e| format!("the fake provider didn't start: {e}"))?;
    measure(config, key, format!("{fake}/v1")).await
}

async fn run(args: &[String]) -> Result<String, String> {
    let config = Config::from_args(args)?;
    let results = if config.dry_run {
        dry_run(
            &config,
            "",
            http::Fake::Echo,
            Arc::new(http::Seen::default()),
        )
        .await?
    } else {
        let key = std::env::var(KEY_VARIABLE).unwrap_or_default();
        let upstream = config.provider.base_url.clone();
        measure(&config, key.trim(), upstream).await?
    };
    if let Some(path) = &config.answers {
        std::fs::write(path, answer_lines(&results))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(table(&config, &results))
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{HELP}");
        return;
    }
    match run(&args).await {
        Ok(table) => print!("{table}"),
        Err(why) => {
            eprintln!("known_terms_rule: {why}");
            std::process::exit(2);
        }
    }
}
