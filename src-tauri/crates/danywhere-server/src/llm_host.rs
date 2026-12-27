//! DanyWhere Server: a post-processing model of the server's own, in a
//! process of the helper `danywhere-llm-host` (`danywhere_llm::helper`).
//!
//! One helper process holds one model, for as long as the server runs: it
//! is started and loaded before the server listens ([`LlmHost::load`]), and
//! it never unloads its model (`--idle-timeout 0`). A helper that has ended
//! is started once more for the job that finds it so; if that fails, the
//! job fails as unavailable, and the next job tries again.
//!
//! The server asks its helper the way the app asks its local model: as the
//! provider `settings::LOCAL_MODEL_PROVIDER_ID` at the helper's address, so
//! the fixed frame, the answer limit and the reasons of a failure are those
//! of a model the runner holds itself.
//!
//! Of the helper's own output only the lines it writes itself reach the
//! server's log ([`OWN_LINE`]): what Sharplight and its web server write is
//! dropped, since nobody has read that they never repeat a request.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_failure::classify_provider_error;
use danywhere_core::post_process_job::{Job, JobDone, JobFailure};
use danywhere_core::settings::{
    PostProcessApiFormat, PostProcessProvider, LOCAL_MODEL_PROVIDER_ID,
};
use danywhere_llm::helper::{self, Endpoint, LaunchSpec, Launcher, Process, Started};
use danywhere_llm::{client, flow};
use log::{info, warn};
use tokio::runtime::Handle;

use crate::config::Config;
use crate::job_run::{
    run_blocking, unless_cancelled, without_words, AskedProvider, CANCELLED, LONGEST_JOB,
};
use crate::post_process::{JobError, OwnModel};

/// How long a warm-up may take. The model is loaded already; it reads a
/// long prompt in about ten seconds on a slow computer.
pub const WARM_UP_LIMIT: Duration = Duration::from_secs(60);

/// What a job gets whose model's helper isn't there and couldn't be started
/// again: the model is unavailable now. Nothing of the job was asked.
pub const UNAVAILABLE: JobError = JobError::new(JobFailure::Unavailable, None);

use danywhere_llm::helper::each_line;
pub use danywhere_llm::helper::{own_line, OWN_LINE};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The helper at `endpoint` as a provider: the factory's provider of the
/// app's own model on this computer (`settings/defaults.rs`), at the
/// helper's address. So a job asks the server's model exactly as the app
/// asks its local one (`src-tauri/src/local_llm/mod.rs`, `resolve`).
pub fn as_provider(endpoint: &Endpoint) -> PostProcessProvider {
    PostProcessProvider {
        id: LOCAL_MODEL_PROVIDER_ID.to_string(),
        label: "DanyWhere (local)".to_string(),
        base_url: endpoint.base_url.clone(),
        allow_base_url_edit: false,
        models_endpoint: Some("/models".to_string()),
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    }
}

/// A model of the server's own in a helper process ([`OwnModel`]).
pub struct LlmHost {
    /// The model's id, as the offer names it and as a request names its
    /// model (the helper answers whatever model a request names).
    id: String,
    /// The helper program.
    binary: PathBuf,
    /// The model's file.
    model: PathBuf,
    launcher: Arc<dyn Launcher>,
    /// The program's runtime: a job runs on it from the queue's thread.
    runtime: Handle,
    /// How long the helper may take to load the model.
    load_limit: Duration,
    /// How long a job may take that names no limit.
    longest_job: Duration,
    /// The helper that runs; `None` before the first load and after one
    /// that failed.
    running: Mutex<Option<Started>>,
    /// What the helper refused while the server runs
    /// (`post_process_effort`).
    effort_memory: EffortMemory,
}

impl LlmHost {
    /// The model `id` in the file `model`, held by the helper `binary`,
    /// which `launcher` starts. Nothing starts yet ([`LlmHost::load`]).
    pub fn new(
        id: impl Into<String>,
        binary: PathBuf,
        model: PathBuf,
        launcher: Arc<dyn Launcher>,
        runtime: Handle,
        load_limit: Duration,
    ) -> Self {
        Self {
            id: id.into(),
            binary,
            model,
            launcher,
            runtime,
            load_limit,
            longest_job: LONGEST_JOB,
            running: Mutex::new(None),
            effort_memory: EffortMemory::new(),
        }
    }

    /// This model, with `longest` as the time of a job that names none.
    pub fn with_longest_job(mut self, longest: Duration) -> Self {
        self.longest_job = longest;
        self
    }

    /// The model's id, as the offer names it.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Starts the helper and waits until it holds the model, unless it does
    /// already: at the program's start, so that no job waits for a load.
    /// Called from a thread that may block and is none of the runtime's.
    /// `Err` names the model and why it didn't load.
    pub fn load(&self) -> Result<(), String> {
        self.endpoint().map(|_| ())
    }

    /// Where the helper answers: the one that runs, or a new one once it
    /// holds the model. A helper that has ended is started again, once.
    /// Whoever else asks meanwhile waits for the same helper.
    fn endpoint(&self) -> Result<Endpoint, String> {
        let mut running = lock(&self.running);
        if let Some(started) = running.as_mut() {
            if started.process.is_running() {
                return Ok(started.endpoint.clone());
            }
            warn!(
                "Post-processing model {}: its helper has ended; starting it again",
                self.id
            );
        }
        if let Some(mut ended) = running.take() {
            ended.process.stop();
        }
        let started = self
            .runtime
            .block_on(helper::start(
                self.launcher.as_ref(),
                &self.binary,
                &self.model,
                self.load_limit,
            ))
            .map_err(|error| {
                format!(
                    "the post-processing model {} ({}) didn't load: {error}",
                    self.id,
                    self.model.display()
                )
            })?;
        let endpoint = started.endpoint.clone();
        *running = Some(started);
        info!("Post-processing model {}: its helper holds it", self.id);
        Ok(endpoint)
    }

    /// [`Self::endpoint`] for a job or a warm-up: without a helper it fails
    /// as [`UNAVAILABLE`], and the log says what the helper's start said.
    /// The time this takes is none of the job's limit: the flow's clock
    /// starts once the helper is ready (`llm_timeouts::within_limit_once_ready`
    /// counts from where it is called, and it is called after this).
    fn endpoint_for_a_job(&self) -> Result<Endpoint, JobError> {
        self.endpoint().map_err(|error| {
            warn!("A job fails as unavailable: {error}");
            UNAVAILABLE
        })
    }
}

impl OwnModel for LlmHost {
    fn run(&self, job: &Job, cancelled: &AtomicBool) -> Result<JobDone, JobError> {
        let endpoint = self.endpoint_for_a_job()?;
        let provider = as_provider(&endpoint);
        let asked = AskedProvider {
            provider: &provider,
            model: &self.id,
            api_key: &endpoint.api_key,
            effort: job.effort.as_deref(),
            answer_bytes: flow::answer_bytes(job),
            structured: provider.supports_structured_output,
            // As the app asks its local model: only an effort a job names.
            disable_reasoning: false,
            // A model of the server's own is no request to OpenRouter,
            // whatever way a job says.
            openrouter_way: None,
            effort_memory: &self.effort_memory,
        };
        run_blocking(&self.runtime, job, &asked, self.longest_job, cancelled)
    }

    fn warm(&self, job: &Job, cancelled: &AtomicBool) -> Result<(), JobError> {
        // Nothing of this job is fixed before its dictation: nothing to
        // read, and nobody is asked.
        let Some(system) = flow::warm_up_system(job) else {
            return Ok(());
        };
        let endpoint = self.endpoint_for_a_job()?;
        let provider = as_provider(&endpoint);
        // The request after the recording asks with the schema, and the
        // helper writes it into what it reads: without it the start read
        // now would not be the start of that request.
        let schema = danywhere_core::llm_request::usual_answer_schema();
        // Whatever the helper answers stays out of the log, as everywhere
        // (`danywhere_core::log_without_words`).
        let sending = client::send_warmup_with_schema(
            &provider,
            &endpoint.api_key,
            &self.id,
            Some(&system),
            Some(&schema),
            WARM_UP_LIMIT,
        );
        match self.runtime.block_on(unless_cancelled(cancelled, sending)) {
            None => Err(CANCELLED),
            Some(Ok(())) => Ok(()),
            // Its error repeats the start of the helper's answer, which may
            // repeat the prompt: only the reason in it goes on.
            Some(Err(error)) => Err(JobFailure::of(&without_words(classify_provider_error(
                LOCAL_MODEL_PROVIDER_ID,
                &error,
                true,
            )))
            .into()),
        }
    }
}

/// The post-processing models `config` names, each in a helper process of
/// its own. Nothing is started or loaded yet ([`LlmHost::load`]); `Err`
/// names what is missing on disk (the helper, a model's file).
pub fn llm_hosts(
    config: &Config,
    runtime: &Handle,
    load_limit: Duration,
) -> Result<Vec<Arc<LlmHost>>, String> {
    llm_hosts_on(config, runtime, load_limit, |id, sharplight_home| {
        Arc::new(HostLauncher {
            id: id.to_string(),
            sharplight_home: sharplight_home.cloned(),
        })
    })
}

/// [`llm_hosts`] with `launcher` giving what starts the helper of a model,
/// by the model's id and the storage the configuration names: a test hands
/// in a stand-in.
pub(crate) fn llm_hosts_on(
    config: &Config,
    runtime: &Handle,
    load_limit: Duration,
    launcher: impl Fn(&str, Option<&PathBuf>) -> Arc<dyn Launcher>,
) -> Result<Vec<Arc<LlmHost>>, String> {
    if config.llm.is_empty() {
        return Ok(Vec::new());
    }
    // The configuration's check asks for it; said again for a
    // configuration built past it.
    let Some(helper) = &config.llm_helper else {
        return Err("an [[llm]] entry needs the helper that holds its model: [llm_helper]".into());
    };
    if !helper.program.is_file() {
        return Err(format!(
            "the helper program of the post-processing models isn't there: {}",
            helper.program.display()
        ));
    }
    let mut hosts = Vec::new();
    for llm in &config.llm {
        let file = llm.path(&config.models.dir)?;
        if !file.is_file() {
            return Err(format!(
                "the file of the post-processing model {} isn't there: {}",
                llm.model,
                file.display()
            ));
        }
        hosts.push(Arc::new(LlmHost::new(
            llm.model.clone(),
            helper.program.clone(),
            file,
            launcher(&llm.model, helper.sharplight_home.as_ref()),
            runtime.clone(),
            load_limit,
        )));
    }
    Ok(hosts)
}

/// The variables of a helper that is given no storage of its own: what
/// every start gets (`helper::environment`), without the storage.
pub fn variables_without_storage() -> Vec<(&'static str, OsString)> {
    helper::environment(Path::new(""))
        .into_iter()
        .filter(|(name, _)| *name != helper::SHARPLIGHT_HOME_VAR)
        .collect()
}

/// Starts the real helper for the server: with the arguments of the app's
/// helper, but never unloading its model, and with nothing of its output in
/// a file. It ends when its input closes, so with the server.
pub struct HostLauncher {
    /// The model's id, for the log.
    pub id: String,
    /// Where its Sharplight keeps what it compiled; without it Sharplight
    /// chooses.
    pub sharplight_home: Option<PathBuf>,
}

impl Launcher for HostLauncher {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
        let mut command = Command::new(&spec.binary);
        // It keeps its model for as long as it runs, with the server's slots.
        command.args(helper::server_arguments(spec));
        match &self.sharplight_home {
            Some(home) => helper::apply_environment(&mut command, home)?,
            None => {
                for (name, value) in variables_without_storage() {
                    command.env(name, value);
                }
            }
        }
        spawn(&self.id, command, &spec.api_key)
    }
}

/// A helper process the server started.
struct HeldProcess {
    child: Child,
    /// The port it named (`helper::hand_over`).
    port: helper::NamedPort,
}

impl Process for HeldProcess {
    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn ended_with(&mut self) -> Option<String> {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| status.to_string())
    }

    fn stop(&mut self) {
        if self.is_running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }

    fn port(&mut self) -> Option<u16> {
        self.port.get()
    }
}

impl Drop for HeldProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads the helper's output to its end, so that the helper never waits for
/// a full pipe, and hands its own lines to the log.
fn relay(id: &str, output: impl BufRead) {
    each_line(output, |line| {
        if let Some(said) = own_line(line) {
            info!("Post-processing model {id}: its helper: {said}");
        }
        true
    });
}

/// Spawns `command`, a start of the helper, hands it `key` and relays its
/// output.
fn spawn(id: &str, mut command: Command, key: &str) -> io::Result<Box<dyn Process>> {
    command
        // The key is the input's first line; then the helper ends when its
        // input closes: the pipe stays open as long as the child is held,
        // and closes with the server.
        .stdin(Stdio::piped())
        // It names the port it took there (`helper::PORT_LINE`).
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window for a helper (CREATE_NO_WINDOW).
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    let port = match helper::hand_over(&mut child, key) {
        Ok(port) => port,
        Err(error) => {
            warn!("Post-processing model: no thread for its helper's port ({error})");
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    if let Some(output) = child.stderr.take() {
        let id = id.to_string();
        let relaying = thread::Builder::new()
            .name("llm-helper-output".to_string())
            .spawn(move || relay(&id, BufReader::new(output)));
        if let Err(error) = relaying {
            // Without a reader the helper would wait for a full pipe one day.
            warn!("Post-processing model: no thread for its helper's output ({error})");
            let mut held = HeldProcess { child, port };
            held.stop();
            return Err(error);
        }
    }
    Ok(Box::new(HeldProcess { child, port }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use danywhere_core::post_process_job::JobPrompt;
    use danywhere_core::settings::{default_post_process_providers_for, SystemFacts};
    use danywhere_llm::flow;
    use danywhere_llm::helper::testing::{Behaviour, FakeLauncher};
    use danywhere_llm::http_stub::Reply;

    const GEMMA: &str = "gemma-4-12b";
    const HOST: &str = "/opt/danywhere/danywhere-llm-host";
    const FILE: &str = "/models/llm/gemma-4-12b-it-qat-q4_0.gguf";
    const CLEAN: &str = "Correct the punctuation.";
    const SPOKEN: &str = "heute ist ein schöner tag";
    const WRITTEN: &str = "Heute ist ein schöner Tag.";
    /// How long a test waits before it calls something stuck.
    const WAIT: Duration = Duration::from_secs(10);

    /// A model on a stand-in for its helper, and the runtime its jobs run
    /// on. The runtime is dropped last, on the test's thread.
    struct Rig {
        host: LlmHost,
        launcher: Arc<FakeLauncher>,
        _runtime: tokio::runtime::Runtime,
    }

    fn rig(behaviour: Behaviour) -> Rig {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a runtime");
        let launcher = Arc::new(FakeLauncher::new(behaviour));
        let host = LlmHost::new(
            GEMMA,
            PathBuf::from(HOST),
            PathBuf::from(FILE),
            Arc::clone(&launcher) as Arc<dyn Launcher>,
            runtime.handle().clone(),
            Duration::from_secs(10),
        );
        Rig {
            host,
            launcher,
            _runtime: runtime,
        }
    }

    /// A dictation with one prompt, and half a minute for it.
    fn job() -> Job {
        Job {
            text: SPOKEN.to_string(),
            prompts: vec![JobPrompt {
                name: "Clean Up".to_string(),
                text: CLEAN.to_string(),
            }],
            time_limit_ms: 30_000,
            ..Job::default()
        }
    }

    fn not_cancelled() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn the_helper_is_asked_as_the_app_asks_its_local_model() {
        let endpoint = Endpoint {
            base_url: "http://127.0.0.1:54321/v1".to_string(),
            api_key: "k3y".to_string(),
        };
        // The factory's provider of a computer that has a local model, at
        // the helper's address in place of the stored one.
        let facts = SystemFacts {
            local_model: Some(GEMMA.to_string()),
            ..SystemFacts::default()
        };
        let mut factory = default_post_process_providers_for(&facts)
            .into_iter()
            .find(|provider| provider.id == LOCAL_MODEL_PROVIDER_ID)
            .expect("the factory's local provider");
        factory.base_url = endpoint.base_url.clone();
        assert_eq!(as_provider(&endpoint), factory);
        assert!(factory.supports_structured_output);
    }

    #[test]
    fn a_job_becomes_its_text_and_the_request_that_gave_it() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
        let done = rig
            .host
            .run(&job(), &not_cancelled())
            .expect("the job runs");
        assert_eq!(done.text, WRITTEN);
        assert_eq!(done.prompt, CLEAN);
        let system = done.request.system.clone().expect("a system message");
        assert!(
            system.starts_with("You process a text that is inserted into another program."),
            "{system}"
        );
        assert!(system.contains(CLEAN), "{system}");
        assert!(done.request.user.contains(SPOKEN), "{}", done.request.user);

        // One helper was started, and asked once: with the key of its
        // start, the model by its id, and exactly what the job says it sent.
        assert_eq!(rig.launcher.launches(), 1);
        let spec = rig.launcher.specs()[0].clone();
        assert_eq!(spec.binary, PathBuf::from(HOST));
        assert_eq!(spec.model, PathBuf::from(FILE));
        let asked = rig.launcher.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].method, "POST");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {}", spec.api_key).as_str())
        );
        let body = asked[0].json();
        assert_eq!(body["model"], GEMMA);
        assert_eq!(asked[0].message("system"), Some(system));
        assert_eq!(asked[0].message("user"), Some(done.request.user.clone()));
        // With the schema of the answer, and the answer limit of a model
        // the runner holds itself.
        assert_eq!(
            body["response_format"]["json_schema"]["schema"],
            danywhere_core::llm_request::usual_answer_schema()
        );
        assert!(body["max_tokens"].as_u64().is_some_and(|limit| limit > 0));
    }

    #[test]
    fn an_error_status_becomes_the_reason_of_a_model_held_here() {
        // What Sharplight answers to a request its context can't hold: for
        // a model held here that is a dictation too long for it, and the
        // same request as one message would meet it again.
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.launcher.exchange().reply(Reply::status(
            400,
            r#"{"error":{"code":"context_length_exceeded","message":"too long"}}"#,
        ));
        assert_eq!(
            rig.host.run(&job(), &not_cancelled()),
            Err(JobError::new(JobFailure::TooLongForLocalModel, None))
        );
        assert_eq!(rig.launcher.exchange().asked().len(), 1);

        // A status that says nothing more goes back as the status.
        let rig = self::rig(Behaviour::LoadsAfter(0));
        rig.launcher.exchange().reply(Reply::status(503, "{}"));
        assert_eq!(
            rig.host.run(&job(), &not_cancelled()),
            Err(JobError::new(JobFailure::Status, Some(503)))
        );
        assert_eq!(rig.launcher.exchange().asked().len(), 1);
    }

    // As the app's local model (`danywhere_llm::flow`): a helper that
    // can't run the model is asked once, and only a request it refused may
    // have failed for its schema. Its words stay here (`without_words`).
    #[test]
    fn a_model_held_here_that_can_t_run_is_asked_once() {
        for (reply, failure) in [
            (
                Reply::status(
                    500,
                    r#"{"error":{"message":"The model's tensor 'a' can't be read","type":"server_error","param":null,"code":null}}"#,
                ),
                (JobFailure::Other, None),
            ),
            (Reply::status(500, ""), (JobFailure::Status, Some(500))),
            (Reply::status(503, "{}"), (JobFailure::Status, Some(503))),
        ] {
            let rig = rig(Behaviour::LoadsAfter(0));
            let status = reply.status;
            rig.launcher.exchange().reply(reply);
            rig.launcher.exchange().reply(Reply::completion(WRITTEN));
            assert_eq!(
                rig.host.run(&job(), &not_cancelled()),
                Err(JobError::from(failure)),
                "{status}"
            );
            let asked = rig.launcher.exchange().asked();
            assert_eq!(asked.len(), 1, "{status}: {asked:?}");
            assert_eq!(rig.launcher.launches(), 1, "{status}");
        }
        for status in [400, 422] {
            let rig = rig(Behaviour::LoadsAfter(0));
            rig.launcher.exchange().reply(Reply::status(
                status,
                r#"{"error":{"message":"response_format is not supported","type":"invalid_request_error","param":null,"code":null}}"#,
            ));
            rig.launcher.exchange().reply(Reply::completion(WRITTEN));
            let done = rig
                .host
                .run(&job(), &not_cancelled())
                .expect("the one message answers");
            assert_eq!(done.text, WRITTEN, "{status}");
            let asked = rig.launcher.exchange().asked();
            assert_eq!(asked.len(), 2, "{status}: {asked:?}");
            assert!(asked[0].message("system").is_some());
            assert_eq!(asked[1].message("system"), None);
        }
    }

    /// What the helper answers when another program holds the graphics
    /// memory.
    const NO_MEMORY: &str = r#"{"error":{"message":"Insufficient Memory","type":"server_error","param":null,"code":null}}"#;

    // The model held here without memory is asked once more after the
    // pause (`danywhere_llm::flow::MEMORY_PAUSE`), as the app's is; a
    // second failure says so by its code.
    #[test]
    fn a_model_held_here_without_memory_is_asked_once_more() {
        for freed in [true, false] {
            let rig = rig(Behaviour::LoadsAfter(0));
            rig.launcher.exchange().reply(Reply::status(500, NO_MEMORY));
            if freed {
                rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
            } else {
                rig.launcher.exchange().reply(Reply::status(500, NO_MEMORY));
            }
            let began = Instant::now();
            let ran = rig.host.run(&job(), &not_cancelled());
            assert!(
                began.elapsed() >= danywhere_llm::flow::MEMORY_PAUSE,
                "{:?}",
                began.elapsed()
            );
            if freed {
                assert_eq!(ran.expect("asked once more").text, WRITTEN);
            } else {
                assert_eq!(ran, Err(JobError::new(JobFailure::TooLittleMemory, None)));
            }
            assert_eq!(rig.launcher.exchange().asked().len(), 2, "freed: {freed}");
            assert_eq!(rig.launcher.launches(), 1, "freed: {freed}");
        }
    }

    #[test]
    fn the_job_s_time_limit_ends_a_request_that_takes_longer() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.host.load().expect("the model loads");
        rig.launcher
            .exchange()
            .reply(Reply::transcription(WRITTEN).after(Duration::from_secs(120)));
        let job = Job {
            time_limit_ms: 150,
            ..job()
        };
        let began = Instant::now();
        assert_eq!(
            rig.host.run(&job, &not_cancelled()),
            Err(JobError::new(JobFailure::Timeout, None))
        );
        assert!(began.elapsed() < WAIT, "it waited {:?}", began.elapsed());
        assert_eq!(rig.launcher.exchange().asked().len(), 1);
    }

    #[test]
    fn a_job_that_names_no_limit_gets_the_runner_s() {
        let Rig {
            host,
            launcher,
            _runtime,
        } = rig(Behaviour::LoadsAfter(0));
        let host = host.with_longest_job(Duration::from_millis(150));
        host.load().expect("the model loads");
        launcher
            .exchange()
            .reply(Reply::transcription(WRITTEN).after(Duration::from_secs(120)));
        let job = Job {
            time_limit_ms: 0,
            ..job()
        };
        let began = Instant::now();
        assert_eq!(
            host.run(&job, &not_cancelled()),
            Err(JobError::new(JobFailure::Timeout, None))
        );
        assert!(began.elapsed() < WAIT, "it waited {:?}", began.elapsed());
    }

    #[test]
    fn a_cancelled_job_stops_waiting_and_lets_its_request_go() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.host.load().expect("the model loads");
        rig.launcher
            .exchange()
            .reply(Reply::transcription(WRITTEN).after(Duration::from_secs(120)));
        let cancelled = Arc::new(AtomicBool::new(false));
        let canceller = {
            let (cancelled, launcher) = (Arc::clone(&cancelled), Arc::clone(&rig.launcher));
            thread::spawn(move || {
                // Once the request is with the helper.
                let began = Instant::now();
                while launcher.exchange().asked().is_empty() && began.elapsed() < WAIT {
                    thread::sleep(Duration::from_millis(2));
                }
                cancelled.store(true, Ordering::SeqCst);
            })
        };
        let began = Instant::now();
        let given = rig.host.run(&job(), &cancelled);
        canceller.join().expect("the canceller ended");
        assert!(cancelled.load(Ordering::SeqCst));
        assert!(given.is_err(), "{given:?}");
        assert!(began.elapsed() < WAIT, "it waited {:?}", began.elapsed());
        // The helper sees its asker go: nobody waits for that answer.
        let began = Instant::now();
        while rig.launcher.exchange().abandoned() == 0 {
            assert!(began.elapsed() < WAIT, "the request was not let go");
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(rig.launcher.exchange().asked().len(), 1);
    }

    #[test]
    fn the_model_is_loaded_before_the_first_job_and_stays_in_the_one_helper() {
        let rig = rig(Behaviour::LoadsAfter(2));
        rig.host.load().expect("the model loads");
        assert_eq!(rig.launcher.launches(), 1);
        assert_eq!(rig.launcher.health_paths().len(), 3);
        // Loading again starts nothing, and neither do the jobs.
        rig.host.load().expect("it is loaded");
        for _ in 0..2 {
            rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
            rig.host
                .run(&job(), &not_cancelled())
                .expect("the job runs");
        }
        assert_eq!(rig.launcher.launches(), 1);
        assert_eq!(rig.launcher.exchange().asked().len(), 2);
    }

    #[test]
    fn a_model_that_does_not_load_says_which_and_why() {
        let rig = rig(Behaviour::Exits);
        let failed = rig.host.load().expect_err("its helper ends at once");
        assert!(failed.contains(GEMMA), "{failed}");
        assert!(failed.contains(FILE), "{failed}");
        assert!(failed.contains("ended"), "{failed}");
        assert_eq!(rig.launcher.launches(), 1);
    }

    #[test]
    fn a_helper_that_has_ended_is_started_once_more_for_the_next_job() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.host.load().expect("the model loads");
        rig.launcher.crash(0);
        rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
        let done = rig
            .host
            .run(&job(), &not_cancelled())
            .expect("the job runs in the new helper");
        assert_eq!(done.text, WRITTEN);
        assert_eq!(rig.launcher.launches(), 2);
        // The new helper has a key of its own, and the job was asked with it.
        let specs = rig.launcher.specs();
        assert_ne!(specs[0].api_key, specs[1].api_key);
        let asked = rig.launcher.exchange().asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {}", specs[1].api_key).as_str())
        );
        // And it stays: the next job starts nothing.
        rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
        rig.host
            .run(&job(), &not_cancelled())
            .expect("the job runs");
        assert_eq!(rig.launcher.launches(), 2);
    }

    #[test]
    fn a_helper_that_does_not_come_back_fails_its_job_as_unavailable() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.host.load().expect("the model loads");
        rig.launcher.crash(0);
        rig.launcher.behave(Behaviour::Exits);
        assert_eq!(rig.host.run(&job(), &not_cancelled()), Err(UNAVAILABLE));
        // Started once for this job, not again and again, and nothing was
        // asked of anyone.
        assert_eq!(rig.launcher.launches(), 2);
        assert!(rig.launcher.exchange().asked().is_empty());
        // The next job tries once more, and finds a helper that loads.
        rig.launcher.behave(Behaviour::LoadsAfter(0));
        rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
        rig.host
            .run(&job(), &not_cancelled())
            .expect("the job runs");
        assert_eq!(rig.launcher.launches(), 3);
    }

    #[test]
    fn the_warm_up_sends_the_start_the_job_will_begin_with() {
        let rig = rig(Behaviour::LoadsAfter(0));
        let with_terms = Job {
            known_terms: vec!["DanyWhere".to_string()],
            ..job()
        };
        // The recording still runs: the warm-up's job has no text yet.
        let ahead = Job {
            text: String::new(),
            ..with_terms.clone()
        };
        let start = flow::warm_up_system(&ahead).expect("a start to read");
        rig.launcher.exchange().reply(Reply::completion("."));
        assert_eq!(rig.host.warm(&ahead, &not_cancelled()), Ok(()));
        let asked = rig.launcher.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        assert_eq!(asked[0].message("system").as_deref(), Some(start.as_str()));
        let body = asked[0].json();
        assert_eq!(body["model"], GEMMA);
        // One token back, and the schema the job will ask with: the helper
        // writes it into what it reads.
        assert_eq!(body["max_tokens"], 1);
        assert_eq!(
            body["response_format"]["json_schema"]["schema"],
            danywhere_core::llm_request::usual_answer_schema()
        );

        // The job after the recording begins with what was read.
        rig.launcher.exchange().reply(Reply::transcription(WRITTEN));
        let done = rig
            .host
            .run(&with_terms, &not_cancelled())
            .expect("the job runs");
        let system = done.request.system.expect("a system message");
        assert!(system.starts_with(&start), "{system}");
        assert_eq!(rig.launcher.launches(), 1);
    }

    #[test]
    fn a_warm_up_with_nothing_to_read_ahead_asks_nobody() {
        let rig = rig(Behaviour::LoadsAfter(0));
        let without_a_prompt = Job {
            prompts: Vec::new(),
            ..job()
        };
        assert_eq!(rig.host.warm(&without_a_prompt, &not_cancelled()), Ok(()));
        assert!(rig.launcher.exchange().asked().is_empty());
    }

    #[test]
    fn a_warm_up_the_helper_refuses_fails_without_its_words() {
        let rig = rig(Behaviour::LoadsAfter(0));
        rig.launcher
            .exchange()
            .reply(Reply::status(500, "the prompt was: Schwalbenschwanz"));
        let failed = rig
            .host
            .warm(&job(), &not_cancelled())
            .expect_err("the helper refused it");
        assert_eq!(failed, JobError::new(JobFailure::Other, None));
    }

    #[test]
    fn a_job_with_nothing_to_do_is_answered_without_asking_the_model() {
        let rig = rig(Behaviour::LoadsAfter(0));
        let empty = Job {
            text: "  ".to_string(),
            ..job()
        };
        assert_eq!(
            rig.host.run(&empty, &not_cancelled()),
            Err(JobError::new(JobFailure::EmptyReply, None))
        );
        assert!(rig.launcher.exchange().asked().is_empty());
    }

    #[test]
    fn only_the_helper_s_own_lines_reach_the_log() {
        assert_eq!(
            own_line("danywhere-llm-host: serving 'gemma' on http://127.0.0.1:5000"),
            Some("serving 'gemma' on http://127.0.0.1:5000")
        );
        assert_eq!(
            own_line("danywhere-llm-host: cannot serve /m/a.gguf: out of memory"),
            Some("cannot serve /m/a.gguf: out of memory")
        );
        // Whatever a library writes may hold anything.
        for line in [
            "warn: Microsoft.AspNetCore.Server.Kestrel[0] request body: Schwalbenschwanz",
            "load: 512 rows per pass",
            "  danywhere-llm-host: not at the line's start",
            "",
        ] {
            assert_eq!(own_line(line), None, "{line}");
        }
    }

    /// .NET writes standard error in the console's code page on Windows: a
    /// line that isn't UTF-8 doesn't end the relay, and the helper's lines
    /// after it still reach the log.
    #[test]
    fn a_line_that_isn_t_utf8_keeps_the_helper_s_lines_after_it() {
        use crate::log_capture::{capture_the_log, lines};
        capture_the_log();
        let output: &[u8] =
            b"danywhere-llm-host: models in C:\\Users\\M\x81ller\\Kapuzinerkresse\r\n\
              danywhere-llm-host: cannot serve Kapuzinerkresse.gguf: out of memory\r\n";
        relay("kresse", output);
        let relayed: Vec<String> = lines()
            .into_iter()
            .filter(|line| line.contains("Kapuzinerkresse"))
            .collect();
        assert_eq!(
            relayed,
            [
                "Post-processing model kresse: its helper: models in C:\\Users\\M\u{fffd}ller\\Kapuzinerkresse",
                "Post-processing model kresse: its helper: cannot serve Kapuzinerkresse.gguf: out of memory",
            ]
        );
    }

    #[test]
    fn a_helper_without_a_storage_named_still_gets_its_other_variables() {
        let variables = variables_without_storage();
        assert!(
            !variables
                .iter()
                .any(|(name, _)| *name == helper::SHARPLIGHT_HOME_VAR),
            "{variables:?}"
        );
        let wanted = helper::environment(Path::new("/s")).len() - 1;
        assert_eq!(variables.len(), wanted);
    }

    /// A stand-in helper that writes its arguments and its storage beside
    /// itself, and the first line of its input, says two lines, names a
    /// port, and then reads its input until it closes.
    #[cfg(unix)]
    fn reading_helper(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("danywhere-llm-host");
        danywhere_core::test_program::write(
            &path,
            "#!/bin/sh\n\
             IFS= read -r key\n\
             printf '%s' \"$key\" > \"$0.key\"\n\
             printf '%s\\n' \"home=$SHARPLIGHT_HOME\" \"$@\" > \"$0.seen\"\n\
             echo 'danywhere-llm-host port 45678'\n\
             echo 'danywhere-llm-host: serving' >&2\n\
             echo 'a library says anything' >&2\n\
             cat > /dev/null\n",
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("it may run");
        path
    }

    #[cfg(unix)]
    #[test]
    fn the_real_helper_keeps_its_model_and_runs_while_its_input_is_open() {
        let dir = tempfile::tempdir().expect("a folder");
        let binary = reading_helper(dir.path());
        let seen = dir.path().join("danywhere-llm-host.seen");
        let spec = LaunchSpec {
            binary,
            model: PathBuf::from(FILE),
            api_key: "k3y".to_string(),
        };
        let home = dir.path().join("sharplight");
        let launcher = HostLauncher {
            id: GEMMA.to_string(),
            sharplight_home: Some(home.clone()),
        };
        let mut process = launcher.launch(&spec).expect("the stand-in starts");
        let began = Instant::now();
        while !seen.exists() {
            assert!(began.elapsed() < WAIT, "the helper never ran");
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
        assert!(process.is_running(), "its input is still open");
        let lines = std::fs::read_to_string(&seen).expect("what it saw");
        let lines: Vec<&str> = lines.lines().collect();
        // The key came over its input, and in no argument.
        let key = std::fs::read_to_string(dir.path().join("danywhere-llm-host.key"));
        assert_eq!(key.expect("the key").as_str(), "k3y");
        assert!(!lines.iter().any(|line| line.contains("k3y")), "{lines:?}");
        assert_eq!(process.port(), Some(45678), "the port it named");
        assert_eq!(lines[0], format!("home={}", home.display()));
        assert!(home.is_dir(), "its storage is there");
        // The server's arguments: two slots, and it never unloads.
        let wanted = helper::server_arguments(&spec);
        assert_eq!(lines[1..], wanted[..]);
        let slots = lines.iter().position(|line| *line == "--slots");
        assert_eq!(slots.and_then(|at| lines.get(at + 1)), Some(&"2"));
        let at = lines.iter().position(|line| *line == "--idle-timeout");
        assert_eq!(at.and_then(|at| lines.get(at + 1)), Some(&"0"));
        process.stop();
        assert!(!process.is_running());
        // Nothing of it is in a file beside what the stand-in wrote itself.
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .expect("the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left.len(), 4, "{left:?}");
    }

    // ---- the models of a configuration -----------------------------------

    /// A configuration with the helper at `program` and the models in
    /// `dir`: one model by the catalog's file, one by a file of its own.
    /// The paths as literal strings: a Windows path's backslashes would be
    /// escapes in a basic one.
    fn config(program: &Path, dir: &Path) -> Config {
        Config::parse(&format!(
            r#"
            [helper]
            program = '/opt/danywhere/danywhere-live-host'

            [llm_helper]
            program = '{}'
            sharplight_home = '/var/lib/danywhere-server/sharplight-llm'

            [models]
            dir = '{}'

            [[speech]]
            model = "parakeet-ultra"

            [[llm]]
            model = "gemma-4-12b"

            [[llm]]
            model = "my-own-model"
            file = "mine.gguf"
            "#,
            program.display(),
            dir.display()
        ))
        .expect("a valid configuration")
    }

    /// A file that exists, to stand for the helper program.
    fn some_program() -> PathBuf {
        std::env::current_exe().expect("this test's own program")
    }

    /// The file of the app's model `id`, where the app keeps it in `dir`.
    fn catalog_file(dir: &Path, id: &str) -> PathBuf {
        let catalog = danywhere_core::local_models::bundled();
        let entry = catalog.model(id).expect("a model of the app");
        dir.join("llm").join(&entry.file)
    }

    #[test]
    fn the_models_of_a_configuration_are_there_and_nothing_starts() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::create_dir(dir.path().join("llm")).expect("a folder");
        std::fs::write(catalog_file(dir.path(), GEMMA), b"").expect("a file");
        std::fs::write(dir.path().join("mine.gguf"), b"").expect("a file");
        let launcher = Arc::new(FakeLauncher::new(Behaviour::LoadsAfter(0)));
        let asked_for = Mutex::new(Vec::new());
        let hosts = llm_hosts_on(
            &config(&some_program(), dir.path()),
            runtime.handle(),
            Duration::from_secs(10),
            |id, home| {
                lock(&asked_for).push((id.to_string(), home.cloned()));
                Arc::clone(&launcher) as Arc<dyn Launcher>
            },
        )
        .expect("everything is there");
        let ids: Vec<&str> = hosts.iter().map(|host| host.id()).collect();
        assert_eq!(ids, vec![GEMMA, "my-own-model"]);
        // Each model's helper gets the storage the configuration names.
        let home = Some(PathBuf::from("/var/lib/danywhere-server/sharplight-llm"));
        assert_eq!(
            *lock(&asked_for),
            vec![
                (GEMMA.to_string(), home.clone()),
                ("my-own-model".to_string(), home)
            ]
        );
        assert_eq!(launcher.launches(), 0, "nothing starts before a load");
        // Loaded, each is the configuration's helper with its own file.
        for host in &hosts {
            host.load().expect("the model loads");
        }
        let specs = launcher.specs();
        assert_eq!(specs.len(), 2);
        assert!(specs.iter().all(|spec| spec.binary == some_program()));
        assert_eq!(specs[0].model, catalog_file(dir.path(), GEMMA));
        assert_eq!(specs[1].model, dir.path().join("mine.gguf"));
    }

    #[test]
    fn a_server_without_a_post_processing_model_needs_no_helper_for_one() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let config = Config::parse(
            "[helper]\nprogram = '/h'\n[models]\ndir = '/m'\n[[speech]]\nmodel = \"parakeet-ultra\"\n",
        )
        .expect("a valid configuration");
        let hosts = llm_hosts(&config, runtime.handle(), Duration::from_secs(10))
            .expect("nothing is asked for");
        assert!(hosts.is_empty());
    }

    #[test]
    fn what_is_missing_on_disk_of_a_post_processing_model_is_named() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let hosts = |config: &Config| {
            llm_hosts(config, runtime.handle(), Duration::from_secs(10)).map(|hosts| hosts.len())
        };
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::create_dir(dir.path().join("llm")).expect("a folder");
        std::fs::write(catalog_file(dir.path(), GEMMA), b"").expect("a file");
        // The second model's file isn't there.
        let failed = hosts(&config(&some_program(), dir.path())).expect_err("a file is missing");
        assert!(failed.contains("my-own-model"), "{failed}");
        assert!(failed.contains("mine.gguf"), "{failed}");

        std::fs::write(dir.path().join("mine.gguf"), b"").expect("a file");
        assert_eq!(hosts(&config(&some_program(), dir.path())), Ok(2));
        let nowhere = dir.path().join("danywhere-llm-host");
        let failed = hosts(&config(&nowhere, dir.path())).expect_err("the helper is missing");
        assert!(failed.contains("danywhere-llm-host"), "{failed}");
        assert!(failed.contains("helper"), "{failed}");
    }

    // The server keeps nothing: what a job carries and what the helper says
    // of it reach no line of the server's log, and neither does the key of
    // the helper's start.
    #[test]
    fn no_line_of_the_log_holds_what_a_job_carried_or_what_the_helper_said_of_it() {
        use crate::log_capture::{
            capture_the_log, echo_of_a_marked_job, lines_of_the_program, marked_job,
            no_line_of_the_program_holds, sent_of_a_job, IN_A_JOB, MARKED_ID,
        };
        capture_the_log();
        let rig = rig(Behaviour::LoadsAfter(0));
        let job = marked_job();
        let echo = echo_of_a_marked_job();
        let exchange = rig.launcher.exchange();
        // The helper refuses the request with its effort, in words that
        // repeat all of it, and answers the plain one: once it answers well.
        exchange.reply(Reply::status(400, echo.clone()));
        exchange.reply(Reply::transcription("Die Ringelblume blüht."));
        let done = rig
            .host
            .run(&job, &not_cancelled())
            .expect("the plain request is answered");
        assert!(done.effort_refused);
        // Then it fails for good, repeating everything again: a model held
        // here is asked once, and its message stays here.
        exchange.reply(Reply::status(500, echo.clone()));
        assert_eq!(
            rig.host.run(&job, &not_cancelled()),
            Err(JobError::new(JobFailure::Other, None))
        );
        // And a warm-up it refuses in the same words.
        exchange.reply(Reply::status(500, echo));
        assert_eq!(
            rig.host.warm(&job, &not_cancelled()),
            Err(JobError::new(JobFailure::Other, None))
        );

        // The helper did get all of it …
        let asked = exchange.asked();
        assert_eq!(asked.len(), 4, "{asked:?}");
        for word in sent_of_a_job() {
            assert!(asked[0].body.contains(word), "{word} was not sent");
        }
        // … and the log did say what happened …
        let lines = lines_of_the_program();
        assert!(
            lines
                .iter()
                .any(|line| line.contains("rejected the request's reasoning fields")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("its helper holds it")),
            "{lines:?}"
        );
        // … but no line of it holds any of it, nor the key of the start.
        no_line_of_the_program_holds(&IN_A_JOB);
        no_line_of_the_program_holds(&[MARKED_ID]);
        let keys: Vec<String> = rig
            .launcher
            .specs()
            .into_iter()
            .map(|spec| spec.api_key)
            .collect();
        assert_eq!(keys.len(), 1);
        no_line_of_the_program_holds(&[keys[0].as_str()]);
    }
}
