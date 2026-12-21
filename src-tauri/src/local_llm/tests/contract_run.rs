//! The contract run: the real helper `danywhere-llm-host` with a small
//! model, every step the app takes with it, every answer read by the app's
//! own code (BUILD.md, "The contract run of the local model's helper").
//! It needs the helper and the model, so it is `ignore`d; the workflow
//! `llm-host-contract.yml` runs it on macOS, Windows and Linux:
//!
//! ```text
//! DANYWHERE_LLM_HOST=<helper> DANYWHERE_CONTRACT_GGUF=<SmolLM2-135M-Instruct-Q4_0.gguf> \
//!   cargo test -p danywhere --lib local_llm::tests::contract_run::the_helper_keeps_its_contract \
//!   -- --ignored --exact --nocapture
//! ```
//!
//! Each step prints a line that starts with `contract:`, with how long it
//! took; a step a system can't do says so there, and nothing passes
//! without its line.

use super::recommend::Recommender;
use super::*;
use danywhere_core::post_process_failure::FailureReason;
use danywhere_llm::flow::{Answer, AnswerForm, AskError};
use std::io::BufRead;
use std::sync::Mutex;
use std::time::Instant;

/// The helper, as a development build of the app names it.
const HELPER_VAR: &str = "DANYWHERE_LLM_HOST";
/// The model's file; the workflow checked its size and SHA-256.
const MODEL_VAR: &str = "DANYWHERE_CONTRACT_GGUF";
/// Set by the run for the app's process it starts and ends
/// ([`the_app_s_process_of_the_contract_run`]): the folder to work in.
const CHILD_VAR: &str = "DANYWHERE_CONTRACT_CHILD";
/// What the app's process says once its helper answers.
const CHILD_LINE: &str = "contract-child: ready on port ";

/// The small model, pinned as the catalog pins a model, so that the app's
/// own `is_downloaded` finds it complete. Apache 2.0, as its original
/// (HuggingFaceTB/SmolLM2-135M-Instruct).
const MODEL: LocalModel = LocalModel {
    id: "smollm2-135m-contract",
    name: "SmolLM2 135M Instruct",
    repo: "bartowski/SmolLM2-135M-Instruct-GGUF",
    revision: "09816acd5d99df7be770d85ea30822623dab342c",
    file: "SmolLM2-135M-Instruct-Q4_0.gguf",
    size_bytes: 91_893_088,
    sha256: "bcc3af2849ad6095af57e9b5cd43775256efdc66e306acb529172f92d0c04b03",
    min_memory_bytes: 0,
};

/// How long a step may take on a slow runner before the run is red.
const STEP_LIMIT: Duration = Duration::from_secs(300);

/// The longest answer the run asks for. A model this small, at the
/// helper's temperature of 0.7, ends an answer without the schema by
/// itself only about once in four times (measured on Linux, 64 answers);
/// otherwise it writes until the limit, which takes 30 s at the app's own
/// 2048 tokens on a CPU. What the run checks is that the helper keeps to
/// the limit asked for and that the app reads both endings.
const ANSWER_LIMIT: u64 = 512;

/// How often a dictation is asked before the run takes what came.
const ATTEMPTS: usize = 5;

fn say(step: &str, took: Duration, what: impl std::fmt::Display) {
    println!("contract: {step:<22} {:>8.2} s  {what}", took.as_secs_f64());
}

fn var(name: &str) -> PathBuf {
    PathBuf::from(
        std::env::var_os(name)
            .unwrap_or_else(|| panic!("{name} names nothing; see this file's head")),
    )
}

/// The folders of one run, the model in its place in the models folder.
fn set_up(dir: &Path) -> (PathBuf, Paths) {
    let helper = var(HELPER_VAR);
    let gguf = var(MODEL_VAR);
    let paths = Paths {
        sharplight: vec![helper.clone()],
        models_dir: dir.join("models"),
        sharplight_home: sharplight_home(dir),
    };
    let file = model_path(&paths.models_dir, &MODEL);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // A link costs nothing; where the file system has none (another drive
    // on Windows), a copy.
    if std::fs::hard_link(&gguf, &file).is_err() {
        println!("contract: no hard link to the model here; it is copied");
        std::fs::copy(&gguf, &file).expect("the model copied");
    }
    assert!(
        is_downloaded(&paths.models_dir, &MODEL),
        "{} is not the pinned model: {} bytes expected",
        gguf.display(),
        MODEL.size_bytes
    );
    (helper, paths)
}

fn local_server(dir: &Path, paths: &Paths) -> server::LocalServer {
    let log_dir = dir.join("logs");
    server::LocalServer::new(
        Box::new(server::ProcessLauncher {
            log_dir: log_dir.clone(),
            sharplight_home: paths.sharplight_home.clone(),
        }),
        server::HEALTH_TIMEOUT,
    )
    .with_preparer(Box::new(prepare::ProcessPreparer {
        log_dir,
        sharplight_home: paths.sharplight_home.clone(),
    }))
}

/// The local model's server started as a dictation starts it.
async fn started(
    server: &server::LocalServer,
    paths: &Paths,
    dir: &Path,
) -> (PostProcessProvider, String) {
    let local = PostProcessProvider {
        id: PROVIDER_ID.to_string(),
        label: PROVIDER_ID.to_string(),
        base_url: BASE_URL.to_string(),
        allow_base_url_edit: false,
        models_endpoint: None,
        supports_structured_output: true,
        api_format: danywhere_core::settings::PostProcessApiFormat::OpenAi,
    };
    match resolve_with(
        Some(server),
        Some(paths),
        true,
        &[MODEL],
        &local,
        "",
        MODEL.id,
        Asker::Request,
    )
    .await
    {
        Ok(resolved) => resolved,
        Err(error) => panic!(
            "the server did not start: {error}\n{}",
            std::fs::read_to_string(dir.join("logs").join("danywhere-llm-host.log"))
                .unwrap_or_default()
        ),
    }
}

fn port_of(base_url: &str) -> u16 {
    base_url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/v1")
        .parse()
        .unwrap_or_else(|_| panic!("no port in {base_url}"))
}

/// Whether anything listens on `port` of this computer.
fn listens(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_secs(1),
    )
    .is_ok()
}

/// What the app's client made of one answer: its content, or why it gave
/// none, as the app names the reason for the local model.
type Kept = (AnswerForm, Result<Option<String>, FailureReason>);

/// The local model as the flow asks it, through the app's client with the
/// address and key the start resolved (as `llm_client` sends after
/// `local_llm::resolve`); every answer is kept as the client read it.
struct Asked {
    endpoint: PostProcessProvider,
    key: String,
    structured: bool,
    answers: Mutex<Vec<Kept>>,
}

impl Asked {
    fn new(endpoint: &PostProcessProvider, key: &str, structured: bool) -> Self {
        Self {
            endpoint: endpoint.clone(),
            key: key.to_string(),
            structured,
            answers: Mutex::new(Vec::new()),
        }
    }

    /// The request's fields beside the messages, as the app's model sends
    /// them for the local model, with the answer's limit the flow names at
    /// most [`ANSWER_LIMIT`].
    fn reasoning(answer_limit: Option<u64>) -> crate::llm_client::ReasoningRequest {
        crate::llm_client::ReasoningRequest {
            answer_limit: Some(answer_limit.map_or(ANSWER_LIMIT, |limit| limit.min(ANSWER_LIMIT))),
            ..Default::default()
        }
    }

    /// The answer kept, and handed to the flow as the app's model hands it
    /// (`actions::ProfileModel`).
    fn kept(
        &self,
        form: AnswerForm,
        answer: Result<crate::llm_client::Completion, String>,
    ) -> Result<Answer, AskError> {
        match answer {
            Ok(completion) => {
                self.answers
                    .lock()
                    .unwrap()
                    .push((form, Ok(completion.content.clone())));
                Ok(Answer {
                    content: completion.content,
                    effort_ignored: completion.effort_ignored,
                    form,
                })
            }
            Err(error) => {
                let reason = danywhere_core::post_process_failure::classify_provider_error(
                    PROVIDER_ID,
                    &error,
                    true,
                );
                self.answers
                    .lock()
                    .unwrap()
                    .push((form, Err(reason.clone())));
                Err(AskError::Failed(reason))
            }
        }
    }
}

impl danywhere_llm::flow::Model for Asked {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    fn structured(&self) -> bool {
        self.structured
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        let answer = danywhere_llm::client::send_chat_completion_with_schema(
            &self.endpoint,
            self.key.clone(),
            MODEL.id,
            user,
            Some(system),
            Some(schema),
            &Self::reasoning(answer_limit),
        )
        .await;
        self.kept(AnswerForm::Json, answer)
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        let answer = danywhere_llm::client::send_chat_completion(
            &self.endpoint,
            self.key.clone(),
            MODEL.id,
            message,
            &Self::reasoning(answer_limit),
        )
        .await;
        self.kept(AnswerForm::Text, answer)
    }
}

static PROMPTS: std::sync::LazyLock<Vec<String>> =
    std::sync::LazyLock::new(|| vec!["Correct the punctuation.".to_string()]);

/// A dictation as the app post-processes it with the local model.
fn dictation() -> danywhere_llm::flow::Request<'static> {
    danywhere_llm::flow::Request {
        text: "hello world how are you today",
        instruction: None,
        instructions: "Correct the punctuation.",
        prompts: &PROMPTS,
        id: "",
        known_terms: &[],
        context: None,
        time_limit: Some(STEP_LIMIT),
    }
}

/// The one part of [`dictation`], as the flow reads its answer by it.
fn dictation_parts() -> [danywhere_core::llm_request::Part<'static>; 1] {
    [danywhere_core::llm_request::Part {
        kind: danywhere_core::llm_request::PartKind::Spoken,
        text: dictation().text,
    }]
}

/// One post-processing through the app's flow, with the schema or as one
/// message: what came of it, and the first answer with content as the
/// app's client read it. An answer that runs to [`ANSWER_LIMIT`] is read
/// by the client as cut (`TooLongForLocalModel`), and the dictation is
/// asked again, up to [`ATTEMPTS`] times; `None` when every answer was cut.
async fn post_processed(
    endpoint: &PostProcessProvider,
    key: &str,
    structured: bool,
) -> (String, AnswerForm, Option<String>) {
    let mut form = AnswerForm::Text;
    for attempt in 1..=ATTEMPTS {
        let asked = Asked::new(endpoint, key, structured);
        let outcome =
            tokio::time::timeout(STEP_LIMIT, danywhere_llm::flow::run(&dictation(), &asked))
                .await
                .expect("an answer within the step's limit");
        let answers = asked.answers.lock().unwrap().clone();
        assert_eq!(answers.len(), 1, "asked once: {answers:?}");
        let (asked_as, read) = answers[0].clone();
        form = asked_as;
        let said = match outcome {
            danywhere_llm::flow::Outcome::Done(done) => {
                format!("text of {} chars", done.text.chars().count())
            }
            // A model of 135 million parameters writes poor texts: the
            // checks of what it says may refuse one. Its form is checked
            // by the caller.
            other => format!("{other:?}"),
        };
        match read {
            Ok(Some(content)) => {
                return (format!("{said}, attempt {attempt}"), form, Some(content));
            }
            Ok(None) => panic!("an answer without content"),
            Err(FailureReason::TooLongForLocalModel) => {
                println!(
                    "contract:   attempt {attempt}: the model wrote until the limit of {ANSWER_LIMIT} tokens, read as cut"
                );
            }
            Err(other) => panic!("the helper's answer was read as a failure: {other:?}"),
        }
    }
    (format!("every one of {ATTEMPTS} answers cut"), form, None)
}

/// The helper's counters, which Sharplight serves at `/metrics`, in its
/// text format; `None` where the helper serves none.
async fn counters(port: u16, key: &str) -> Option<String> {
    let answer = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/metrics"))
        .bearer_auth(key)
        .send()
        .await
        .ok()?;
    if !answer.status().is_success() {
        return None;
    }
    answer.text().await.ok()
}

/// The value of the counter `name` whose labels hold `label`.
fn counter(counters: &str, name: &str, label: &str) -> Option<f64> {
    counters.lines().find_map(|line| {
        let rest = line.strip_prefix(name)?;
        let (labels, value) = match rest.strip_prefix('{') {
            Some(labelled) => labelled.split_once('}')?,
            None => ("", rest),
        };
        labels.contains(label).then(|| value.trim().parse().ok())?
    })
}

const ACTIVE: &str = "sharplight_active_sequences";
const WRITTEN: &str = "sharplight_completion_tokens_total";
const FINISHED: &str = "sharplight_requests_finished_total";
const CANCELLED: &str = "reason=\"cancelled\"";

/// What the counters say now: answers being written, tokens written,
/// answers cancelled.
async fn writing(port: u16, key: &str) -> Option<(f64, f64, f64)> {
    let now = counters(port, key).await?;
    Some((
        counter(&now, ACTIVE, "")?,
        counter(&now, WRITTEN, "")?,
        counter(&now, FINISHED, CANCELLED)?,
    ))
}

/// A long answer, asked through the app's client and dropped once the
/// model writes it, as a dictation's time limit or Escape drop it: the
/// helper stops writing it. Where the helper's counters don't say that,
/// half a second in, and the run says so.
async fn cancel_in_the_middle(endpoint: &PostProcessProvider, key: &str) -> String {
    let port = port_of(&endpoint.base_url);
    let counted = writing(port, key).await.is_some();
    if !counted {
        println!(
            "contract: cancel: the helper's /metrics names no {ACTIVE}, {WRITTEN} or cancelled {FINISHED}; \
             the cancel is half a second in, and only the next dictation tells"
        );
    }
    for attempt in 1..=ATTEMPTS {
        let before = writing(port, key).await;
        let to = endpoint.clone();
        let key_now = key.to_string();
        let long = tokio::spawn(async move {
            danywhere_llm::client::send_chat_completion(
                &to,
                key_now,
                MODEL.id,
                "Write a very long story about a dragon and a knight, with ten chapters."
                    .to_string(),
                &Asked::reasoning(Some(2048)),
            )
            .await
        });
        let asked = Instant::now();
        let mut in_the_middle = false;
        match before {
            Some((_, written_before, _)) => {
                while asked.elapsed() < STEP_LIMIT && !long.is_finished() {
                    if let Some((active, written, _)) = writing(port, key).await {
                        if active >= 1.0 && written >= written_before + 16.0 {
                            in_the_middle = true;
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            None => {
                tokio::time::sleep(Duration::from_millis(500)).await;
                in_the_middle = true;
            }
        }
        if !in_the_middle || long.is_finished() {
            println!(
                "contract:   attempt {attempt}: the answer ended before it could be cancelled"
            );
            continue;
        }
        long.abort();
        let _ = long.await;
        let dropped = Instant::now();
        let Some((_, _, cancelled_before)) = before else {
            return format!("dropped after {:.2} s", (dropped - asked).as_secs_f64());
        };
        while dropped.elapsed() < Duration::from_secs(10) {
            if let Some((active, _, cancelled)) = writing(port, key).await {
                if active == 0.0 && cancelled > cancelled_before {
                    return format!(
                        "dropped {:.2} s in, the helper stopped writing {:.2} s later",
                        (dropped - asked).as_secs_f64(),
                        dropped.elapsed().as_secs_f64()
                    );
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the helper still writes an answer nobody waits for, 10 s after it was dropped");
    }
    panic!("{ATTEMPTS} long answers ended before they could be cancelled");
}

/// Everything the app does with the helper, in the order a person meets
/// it: the plan and the recommendation before a download, the preparation
/// after it, the server for a dictation, a request with the answer's
/// schema and one without, a cancel, the end of the app.
#[ignore = "needs the helper and the small model: DANYWHERE_LLM_HOST, DANYWHERE_CONTRACT_GGUF"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_helper_keeps_its_contract() {
    let run = Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let (helper, paths) = set_up(dir.path());
    let file = model_path(&paths.models_dir, &MODEL);
    println!(
        "contract: helper {}, on {} {}",
        helper.display(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    // --plan-fit, as the app asks before it offers the model.
    let started = Instant::now();
    let plan = fit::ProcessFitPlanner {
        sharplight_home: paths.sharplight_home.clone(),
        time_limit: PLAN_FIT_TIME_LIMIT,
    }
    .plan_fit(&helper, &file)
    .expect("a plan the app reads");
    say(
        "--plan-fit",
        started.elapsed(),
        format!(
            "{:?} on {} ({}), {} of {} bytes",
            plan.verdict, plan.provider, plan.device, plan.required_bytes, plan.free_bytes
        ),
    );
    assert_ne!(plan.verdict, FitVerdict::DoesNotFit, "{plan:?}");

    // --recommend, as the Models page asks: the catalog's models and ours.
    let started = Instant::now();
    let mut candidates = offer::candidates(danywhere_core::local_models::bundled(), |_| 1);
    candidates.push(recommend::Candidate {
        id: MODEL.id.to_string(),
        family: "smollm".to_string(),
        download_bytes: 1,
        memory_bytes: 0,
        memory_includes_context: false,
    });
    let recommendation = recommend::ProcessRecommender::for_paths(&paths)
        .recommend(&helper, &paths.models_dir.join(MODELS_SUBDIR), &candidates)
        .and_then(|answer| recommend::checked(&candidates, answer))
        .expect("a recommendation the app reads");
    let ours = recommendation.fit_of(MODEL.id).expect("ours judged");
    say(
        "--recommend",
        started.elapsed(),
        format!(
            "{} candidates; ours fits {} on {:?}, needs {} bytes",
            recommendation.candidates.len(),
            ours.fits,
            ours.device,
            ours.need_bytes
        ),
    );
    assert!(ours.fits, "{ours:?}");

    // --prepare, as after a download, through the server's place.
    let server = local_server(dir.path(), &paths);
    let started = Instant::now();
    let spec = prepare::PrepareSpec {
        binary: helper.clone(),
        model: file.clone(),
    };
    let ran = tokio::time::timeout(STEP_LIMIT, server.prepare(&spec, Duration::from_secs(5)))
        .await
        .expect("the preparation within the step's limit");
    let server::PrepareRun::Ran(prepare::RunEnd::Ended(ended)) = ran else {
        panic!("the preparation didn't run to its end: {ran:?}");
    };
    let outcome = prepare::parse_outcome(&ended);
    say("--prepare", started.elapsed(), format!("{outcome:?}"));
    assert!(
        matches!(outcome, prepare::Outcome::Prepared { .. }),
        "{outcome:?}\n{}",
        std::fs::read_to_string(
            dir.path()
                .join("logs")
                .join("danywhere-llm-host-prepare.log")
        )
        .unwrap_or_default()
    );

    // The server, as a dictation starts it: the key on its input, the port
    // it names, the question with the key.
    let started = Instant::now();
    let (endpoint, key) = started_server(&server, &paths, dir.path()).await;
    let port = port_of(&endpoint.base_url);
    say("start", started.elapsed(), format!("port {port}"));
    assert!(server.is_running().await);
    let refused = crate::llm_client::send_warmup(
        None,
        &endpoint,
        "not-the-key",
        MODEL.id,
        None,
        Duration::from_secs(30),
    )
    .await;
    assert!(refused.is_err(), "another key is refused: {refused:?}");

    // A dictation with the answer's schema.
    let started = Instant::now();
    let (said, form, content) = post_processed(&endpoint, &key, true).await;
    say("with the schema", started.elapsed(), &said);
    assert!(matches!(form, AnswerForm::Json), "asked with the schema");
    // The schema's grammar ends the answer: one that is cut every time is
    // a finding.
    let content = content.expect("an answer by the schema that ends");
    let read = danywhere_core::llm_request::read_answer_beside(
        &content,
        &dictation_parts(),
        None,
        danywhere_core::llm_request::Counts::InSchema,
    );
    println!("contract:   read by the schema: {read:?}");
    assert!(
        !matches!(
            read,
            Err(danywhere_core::llm_request::Malformed::NoList
                | danywhere_core::llm_request::Malformed::WrongCount { .. })
        ),
        "the answer isn't of the schema's form: {content}"
    );

    // The same dictation as one message, for a model without a schema.
    let started = Instant::now();
    let (said, form, content) = post_processed(&endpoint, &key, false).await;
    say("without the schema", started.elapsed(), &said);
    assert!(matches!(form, AnswerForm::Text), "asked as one message");
    match content {
        Some(content) => {
            let read =
                danywhere_core::llm_request::read_text_answer(&content, &dictation_parts(), false)
                    .expect("the text read");
            assert!(!read.trim().is_empty(), "a text came back");
        }
        None => println!(
            "contract:   without the schema the model never ended by itself in {ATTEMPTS} answers: \
             the app read each as cut at the limit, and no text of it was read on this run"
        ),
    }

    // A cancel in the middle of an answer, and the next dictation after it.
    let started = Instant::now();
    let how = cancel_in_the_middle(&endpoint, &key).await;
    say("cancel", started.elapsed(), &how);
    let started = Instant::now();
    let (said, _, _) = post_processed(&endpoint, &key, true).await;
    say("after the cancel", started.elapsed(), &said);
    assert!(server.is_running().await);

    // The app quits: the server goes, and its port with it.
    let started = Instant::now();
    server.stop().await;
    assert!(!server.is_running().await);
    assert!(!listens(port), "port {port} still answers after the stop");
    say("stop", started.elapsed(), "the port is closed");

    // The app's process ends without a word: its helper ends too.
    let started = Instant::now();
    let how = the_app_ends(dir.path());
    say("end of the app", started.elapsed(), &how);

    say("whole run", run.elapsed(), "green");
}

/// [`started`] under the step's limit.
async fn started_server(
    server: &server::LocalServer,
    paths: &Paths,
    dir: &Path,
) -> (PostProcessProvider, String) {
    tokio::time::timeout(STEP_LIMIT, started(server, paths, dir))
        .await
        .expect("the server within the step's limit")
}

/// Starts an app's process (this test program with
/// [`the_app_s_process_of_the_contract_run`]) that starts the helper, ends
/// it hard once the helper answers, and waits for the helper to end, as
/// it does when its input closes.
fn the_app_ends(dir: &Path) -> String {
    let work = dir.join("app");
    std::fs::create_dir_all(&work).unwrap();
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "local_llm::tests::contract_run::the_app_s_process_of_the_contract_run",
            "--ignored",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_VAR, &work)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the app's process");
    let (port_sent, port_read) = std::sync::mpsc::channel();
    let output = app.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(output).lines() {
            let Ok(line) = line else { return };
            if let Some(port) = line.split(CHILD_LINE).nth(1) {
                let _ = port_sent.send(port.trim().parse::<u16>().ok());
            }
        }
    });
    let port = match port_read.recv_timeout(STEP_LIMIT) {
        Ok(Some(port)) => port,
        other => {
            let _ = app.kill();
            panic!("the app's process started no helper: {other:?}");
        }
    };
    let pid: Option<u32> =
        std::fs::read_to_string(work.join("logs").join("danywhere-llm-host.pid"))
            .ok()
            .and_then(|pid| pid.trim().parse().ok());
    assert!(listens(port), "the helper listens on {port}");
    app.kill().expect("the app's process ended");
    let _ = app.wait();
    let ended = Instant::now();
    while ended.elapsed() < Duration::from_secs(20) {
        if !listens(port) && !helper_runs(pid) {
            return format!(
                "the helper ended {:.2} s after the app",
                ended.elapsed().as_secs_f64()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the helper (process {pid:?}, port {port}) still runs 20 s after the app ended");
}

/// Whether the helper's process still runs; where that can't be asked, its
/// port alone tells, and the run says so.
#[cfg(unix)]
fn helper_runs(pid: Option<u32>) -> bool {
    let Some(pid) = pid else {
        println!("contract: end of the app: no process id was noted; only the port tells");
        return false;
    };
    // SAFETY: signal 0 sends nothing; it asks whether the process exists.
    // A zombie counts as ended: its parent, the app, is gone, and init
    // reaps it.
    let exists = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
    exists && !is_zombie(pid)
}

#[cfg(target_os = "linux")]
fn is_zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|stat| {
            stat.rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        })
        .unwrap_or(true)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn is_zombie(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .map(|out| {
            let stat = String::from_utf8_lossy(&out.stdout);
            stat.trim().is_empty() || stat.trim_start().starts_with('Z')
        })
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn helper_runs(pid: Option<u32>) -> bool {
    let Some(pid) = pid else {
        println!("contract: end of the app: no process id was noted; only the port tells");
        return false;
    };
    // The list of processes, as Windows itself gives it.
    let listed = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output();
    match listed {
        Ok(out) => String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\"")),
        Err(error) => {
            println!(
                "contract: end of the app: tasklist didn't run ({error}); only the port tells"
            );
            false
        }
    }
}

/// The app's process for [`the_app_ends`]: starts the helper as a
/// dictation does, says its port, and waits to be ended. Started by the
/// contract run alone; without it, it does nothing.
#[ignore = "the app's process of the contract run, which starts it"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_s_process_of_the_contract_run() {
    let Some(work) = std::env::var_os(CHILD_VAR).map(PathBuf::from) else {
        println!("contract: only the contract run starts this");
        return;
    };
    let (_helper, paths) = set_up(&work);
    let server = local_server(&work, &paths);
    let (endpoint, _key) = started_server(&server, &paths, &work).await;
    println!("{CHILD_LINE}{}", port_of(&endpoint.base_url));
    tokio::time::sleep(STEP_LIMIT).await;
}
