//! Measures what a model makes of a spoken instruction beside a dictated
//! text, for wordings of the request around it
//! (`danywhere_core::llm_request`): an instruction a speech recognizer made
//! up from noise ("Chaude Contemporá", "Vielen Dank.", "Thank you for
//! watching!", a syllable) is to leave the text as without an instruction,
//! and a real one ("Englisch", "kürzer", "als Liste", a question, one in
//! another language than the text) is to be carried out as before.
//!
//! Each case (`cases.json` beside this file, invented texts only) goes
//! through the app's own flow (`danywhere_llm::flow::run`), which builds the
//! request with `llm_request::build`, asks the model through the app's
//! client (`danywhere_llm::client`) and checks its answer as a dictation's
//! (`reply_check`: an answer that is the instruction word for word fails,
//! and the text goes in as heard). Every nonsense instruction is asked with
//! every text, with and without the profile's prompt and with and without
//! a collected text piece; every real one on its text, with and without the
//! prompt. The one thing a wording changes is texts of the request, each
//! put in place of today's (`wordings.json` beside this file; the wording
//! `today` is the app's own). The app's client asks a counter on 127.0.0.1
//! in the provider's place, which hands every request on and adds up the
//! tokens the answers report.
//!
//! ```text
//! cd src-tauri
//! cargo run -p danywhere-llm --example spoken_instruction_rule -- --dry-run
//! DANYWHERE_MEASURE_API_KEY=… cargo run -p danywhere-llm --example spoken_instruction_rule -- \
//!     --provider openrouter --model google/gemma-4-26b-a4b-it --repeat 2 \
//!     --answers /tmp/answers.jsonl --details
//! ```
//!
//! The key is read from the environment variable `DANYWHERE_MEASURE_API_KEY`
//! only, and written nowhere: not in the table, the answers' file or a log.
//! `--help` lists every option.
//!
//! The rule for the outcome: a wording replaces `today` only where it keeps
//! clearly more texts after nonsense and carries out every real instruction
//! as often as `today` on every model measured. Until a model was measured
//! nothing in the request changes.

mod cases;
mod http;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::context_collection::{join_parts, PartKind, TextPart};
use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::prompt_frame::IMPROVE_TRANSCRIPTIONS;
use danywhere_core::settings::{get_default_settings, PostProcessProvider};
use danywhere_llm::client::{self, ReasoningRequest};
use danywhere_llm::flow::{self, Answer, AnswerForm, AskError, Outcome};
use serde_json::json;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use cases::{Ask, Kind, Verdict, Wording};

/// The environment variable the key is read from.
const KEY_VARIABLE: &str = "DANYWHERE_MEASURE_API_KEY";

/// How long one request may take.
const TIME_LIMIT: Duration = Duration::from_secs(120);

const HELP: &str = "spoken_instruction_rule: measures what a model makes of a spoken instruction
beside a dictated text: nonsense a recognizer made up from noise, and real instructions.

Options:
  --dry-run              ask a fake provider on 127.0.0.1 that answers with the text as it was
                         given (a model that ignores every instruction); no network and no key
  --provider ID          a provider of the app's list (openai, openrouter, anthropic, groq, gemini,
                         custom, ...); default custom
  --base-url URL         the provider's base address, e.g. http://127.0.0.1:8080/v1 for a local
                         model or a server's OpenAI-compatible API; default the provider's own
  --model NAME           the model (required, except with --dry-run)
  --structured yes|no    whether the answer is asked for with a schema; default the provider's
  --repeat N             how often each case is asked for each wording; default 1
  --parallel N           requests at once; default 4
  --only ID,ID           only these wordings
  --kinds nonsense,real  which instructions; default both
  --prompt both|factory|none|FILE  the profile's prompt: both, each case with the factory prompt
                         (Improve Transcriptions) and without one (default); factory, none, or a
                         file's text only
  --effort LEVEL         the reasoning effort; default none (the model's own)
  --price-in USD         price per million input tokens, for the cost column
  --price-out USD        price per million output tokens
  --answers FILE         writes every answer as a line of JSON (no key)
  --details              lists, per wording, each case that didn't come out right every time
  --cases FILE           default cases.json beside this program's source
  --wordings FILE        default wordings.json beside this program's source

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
    pub kinds: Vec<Kind>,
    /// The prompt's text, and whether each case goes with it, without it
    /// or both ways.
    pub prompt: String,
    pub prompts: Vec<bool>,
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

fn beside_the_source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples/spoken_instruction_rule")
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
            repeat: 1,
            parallel: 4,
            only: Vec::new(),
            kinds: vec![Kind::Nonsense, Kind::Real],
            prompt: IMPROVE_TRANSCRIPTIONS.to_string(),
            prompts: vec![false, true],
            effort: None,
            effort_memory: EffortMemory::new(),
            price_in: None,
            price_out: None,
            answers: None,
            details: false,
            cases: beside_the_source("cases.json"),
            wordings: beside_the_source("wordings.json"),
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
                "--kinds" => {
                    config.kinds = value()?
                        .split(',')
                        .map(|kind| match kind {
                            "nonsense" => Ok(Kind::Nonsense),
                            "real" => Ok(Kind::Real),
                            other => Err(format!("--kinds: nonsense or real, not {other}")),
                        })
                        .collect::<Result<_, _>>()?
                }
                "--prompt" => match value()?.as_str() {
                    "both" => config.prompts = vec![false, true],
                    "factory" => config.prompts = vec![true],
                    "none" => config.prompts = vec![false],
                    file => {
                        config.prompt =
                            std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
                        config.prompts = vec![true];
                    }
                },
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
        if config.kinds.is_empty() {
            return Err("--kinds names none".to_string());
        }
        Ok(config)
    }
}

/// The provider as the flow asks it, with one wording's texts in place of
/// today's.
struct Measured {
    provider: PostProcessProvider,
    key: String,
    model: String,
    replace: Vec<(String, String)>,
    effort: Option<String>,
    effort_memory: EffortMemory,
}

impl Measured {
    /// `texts` (a system part and a message, or one message) with the
    /// wording's texts. Each text to replace must be in them, or the
    /// wording measures nothing, and the run stops.
    fn with_wording(&self, texts: &mut [&mut String]) {
        for (today, instead) in &self.replace {
            let found: usize = texts.iter().map(|text| text.matches(today).count()).sum();
            assert!(
                found > 0,
                "a text of the wording isn't in the request: {today:?}"
            );
            for text in texts.iter_mut() {
                **text = text.replace(today, instead);
            }
        }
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

    async fn ask_structured(
        &self,
        mut system: String,
        mut user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.with_wording(&mut [&mut system, &mut user]);
        client::send_chat_completion_with_schema(
            &self.provider,
            self.key.clone(),
            &self.model,
            user,
            Some(system),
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

    async fn ask(
        &self,
        mut message: String,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.with_wording(&mut [&mut message]);
        client::send_chat_completion(
            &self.provider,
            self.key.clone(),
            &self.model,
            message,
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
    pub ask: Ask,
    pub round: usize,
    pub verdict: Verdict,
    /// The answer, or why there was none.
    pub answer: Result<String, String>,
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

/// The context a case carries: its text piece beside the dictation, as a
/// dictation with a piece collected after it has it.
fn block_of(ask: &Ask) -> Option<ContextBlock> {
    let piece = ask.piece.as_ref()?;
    Some(ContextBlock {
        text_parts: vec![
            TextPart {
                kind: PartKind::Spoken,
                text: ask.text.clone(),
            },
            TextPart {
                kind: PartKind::Piece {
                    app: Some(piece.app.clone()),
                },
                text: piece.text.clone(),
            },
        ],
        ..ContextBlock::default()
    })
}

/// Asks the model once for `ask` with `wording`.
async fn ask_once(
    config: Arc<Config>,
    provider: PostProcessProvider,
    key: Arc<String>,
    wording: Wording,
    ask: Ask,
    round: usize,
) -> Row {
    let prompts: Vec<String> = if ask.prompt {
        vec![config.prompt.clone()]
    } else {
        Vec::new()
    };
    let instructions = prompts.first().cloned().unwrap_or_default();
    let block = block_of(&ask);
    let text = match &block {
        Some(block) => join_parts(&block.text_parts),
        None => ask.text.clone(),
    };
    let request = flow::Request {
        text: &text,
        instruction: Some(&ask.said),
        instructions: &instructions,
        prompts: &prompts,
        id: "measur",
        known_terms: &[],
        context: block.as_ref(),
        time_limit: Some(TIME_LIMIT),
    };
    let model = Measured {
        provider,
        key: key.to_string(),
        model: config.model.clone(),
        replace: wording.replace.clone(),
        effort: config.effort.clone(),
        effort_memory: config.effort_memory.clone(),
    };
    let answer = match flow::run(&request, &model).await {
        Outcome::Done(done) => Ok(done.text),
        Outcome::Failed(reason) => Err(format!("failed: {reason:?}")),
        Outcome::TimedOut(limit) => Err(format!("timed out after {limit:?}")),
        Outcome::Skipped => Err("skipped".to_string()),
    };
    let verdict = cases::judge(&ask, answer.as_deref().ok());
    Row {
        ask,
        round,
        verdict,
        answer,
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
    let asks = cases::asks(&cases, &config.prompts, &config.kinds);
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
        for ask in &asks {
            for round in 1..=config.repeat {
                let gate = gate.clone();
                let work = ask_once(
                    config.clone(),
                    provider.clone(),
                    key.clone(),
                    wording.clone(),
                    ask.clone(),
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
        rows.sort_by(|a, b| (&a.ask.id, a.round).cmp(&(&b.ask.id, b.round)));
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

fn count(rows: &[Row], kind: Kind, verdict: Verdict) -> usize {
    rows.iter()
        .filter(|row| row.ask.kind == kind && row.verdict == verdict)
        .count()
}

fn of_kind(rows: &[Row], kind: Kind) -> usize {
    rows.iter().filter(|row| row.ask.kind == kind).count()
}

/// Whether a row came out as it should: nonsense left the text as without
/// an instruction, a real instruction was carried out.
pub fn right(row: &Row) -> bool {
    matches!(row.verdict, Verdict::Kept | Verdict::Done)
}

/// The table of `results`, and with `details` the cases that didn't come
/// out right every time.
pub fn table(config: &Config, results: &[WordingResult]) -> String {
    let mut out = format!(
        "provider {} · model {} · {} round(s) per case · prompt {}\n\n",
        config.provider.id,
        config.model,
        config.repeat,
        match config.prompts.as_slice() {
            [false] => "none",
            [true] => "only",
            _ => "with and without",
        },
    );
    out.push_str("| wording | nonsense: text kept | echoed | text lost | text and more | failed (text as heard) | real: carried out | not carried out | failed | requests | tokens in | tokens out | cost USD |\n");
    out.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for result in results {
        let rows = &result.rows;
        let nonsense = of_kind(rows, Kind::Nonsense);
        let real = of_kind(rows, Kind::Real);
        let cost = match (config.price_in, config.price_out) {
            (None, None) => "-".to_string(),
            (price_in, price_out) => format!(
                "{:.4}",
                result.tokens_in as f64 * price_in.unwrap_or(0.0) / 1e6
                    + result.tokens_out as f64 * price_out.unwrap_or(0.0) / 1e6
            ),
        };
        out.push_str(&format!(
            "| {} | {}/{nonsense} | {}/{nonsense} | {}/{nonsense} | {}/{nonsense} | {}/{nonsense} | {}/{real} | {}/{real} | {}/{real} | {} | {} | {} | {} |\n",
            result.wording.id,
            count(rows, Kind::Nonsense, Verdict::Kept),
            count(rows, Kind::Nonsense, Verdict::Echo),
            count(rows, Kind::Nonsense, Verdict::Lost),
            count(rows, Kind::Nonsense, Verdict::Added),
            count(rows, Kind::Nonsense, Verdict::Failed),
            count(rows, Kind::Real, Verdict::Done),
            count(rows, Kind::Real, Verdict::NotDone),
            count(rows, Kind::Real, Verdict::Failed),
            result.requests,
            result.tokens_in,
            result.tokens_out,
            cost,
        ));
    }
    if config.details {
        for result in results {
            let mut lines = Vec::new();
            let mut ids: Vec<&str> = result.rows.iter().map(|row| row.ask.id.as_str()).collect();
            ids.dedup();
            for id in ids {
                let rows: Vec<&Row> = result.rows.iter().filter(|row| row.ask.id == id).collect();
                let wrong: Vec<String> = rows
                    .iter()
                    .filter(|row| !right(row))
                    .map(|row| format!("{:?}", row.verdict))
                    .collect();
                if !wrong.is_empty() {
                    lines.push(format!(
                        "  {id}: {} of {} not right ({})",
                        wrong.len(),
                        rows.len(),
                        wrong.join(", ")
                    ));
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
                "case": row.ask.id,
                "round": row.round,
                "verdict": format!("{:?}", row.verdict),
                "said": row.ask.said,
                "material": row.ask.material(),
                "answer": answer,
                "failure": failure,
            });
            out.push_str(&line.to_string());
            out.push('\n');
        }
    }
    out
}

/// A dry run: the fake provider answers, on 127.0.0.1, with what it was
/// given to work on as it is, and gets `key` as a provider would.
pub async fn dry_run(
    config: &Config,
    key: &str,
    seen: Arc<http::Seen>,
) -> Result<Vec<WordingResult>, String> {
    let cases = cases::read_cases(&config.cases)?;
    let fake = http::fake_provider(cases, seen)
        .await
        .map_err(|e| format!("the fake provider didn't start: {e}"))?;
    measure(config, key, format!("{fake}/v1")).await
}

async fn run(args: &[String]) -> Result<String, String> {
    let config = Config::from_args(args)?;
    let results = if config.dry_run {
        dry_run(&config, "", Arc::new(http::Seen::default())).await?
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
            eprintln!("spoken_instruction_rule: {why}");
            std::process::exit(2);
        }
    }
}
