//! DanyWhere: whether the local model fits this computer, as the Sharplight
//! helper plans it (`danywhere-llm-host --plan-fit`, Sharplight.Hosting's
//! `PlanFit`). On Windows and Linux the graphics memory decides, which the
//! memory size alone doesn't tell: a PC with 16 GB and a 4 GB graphics card
//! runs most of a 12B model on its CPU.

use super::server::{self, CONTEXT_TOKENS};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the plan says about the model on this computer.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitVerdict {
    Fits,
    /// Fits once other models are unloaded.
    FitsAfterUnloading,
    /// Runs partly on the CPU: slower, but it runs.
    NeedsOffload,
    DoesNotFit,
}

/// The helper's plan, one JSON line on its standard output.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FitPlan {
    pub verdict: FitVerdict,
    /// `metal`, `vulkan`, `cuda` or `cpu`.
    pub provider: String,
    pub device: String,
    pub required_bytes: u64,
    pub free_bytes: u64,
}

/// Plans whether a model fits; tests plan without a helper.
pub trait FitPlanner: Send + Sync {
    fn plan_fit(&self, helper: &Path, model: &Path) -> Result<FitPlan, String>;
}

/// The helper's arguments for a plan of `model`: the same context, slots
/// and KV cache it is started with (`server::arguments`).
pub fn plan_fit_arguments(model: &Path) -> Vec<String> {
    let mut args = vec!["--plan-fit".to_string()];
    for (flag, value) in [
        ("--model", model.to_string_lossy().into_owned()),
        ("--ctx", CONTEXT_TOKENS.to_string()),
        ("--slots", server::SHARPLIGHT_SLOTS.to_string()),
        ("--kv-tokens", CONTEXT_TOKENS.to_string()),
        ("--kv-type", "q8_0".to_string()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args
}

/// The plan in the helper's output `stdout`: its last JSON line.
pub fn parse_plan(stdout: &str) -> Result<FitPlan, String> {
    let line = stdout
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| line.starts_with('{'))
        .ok_or_else(|| "The helper planned nothing".to_string())?;
    serde_json::from_str(line).map_err(|error| format!("The helper's plan is unreadable: {error}"))
}

/// How often a running plan is checked for its end.
const PLAN_POLL: Duration = Duration::from_millis(50);

/// Runs the real helper, with its own storage (`SHARPLIGHT_HOME`), and ends
/// it when it takes longer than `time_limit`.
pub struct ProcessFitPlanner {
    pub sharplight_home: PathBuf,
    pub time_limit: Duration,
}

impl FitPlanner for ProcessFitPlanner {
    fn plan_fit(&self, helper: &Path, model: &Path) -> Result<FitPlan, String> {
        use std::io::Read;
        let mut command = std::process::Command::new(helper);
        command
            .args(plan_fit_arguments(model))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        // A plan reads the model's header only: without its storage it
        // still plans.
        let _ = server::apply_environment(&mut command, &self.sharplight_home);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("The helper did not start: {error}"))?;
        // The plan is one line; read both pipes on their own threads, so a
        // chatty helper never blocks on a full pipe.
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let out = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        });
        let err = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        });
        let started = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < self.time_limit => std::thread::sleep(PLAN_POLL),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "The helper did not answer within {} s",
                        self.time_limit.as_secs_f32()
                    ));
                }
                Err(error) => return Err(format!("The helper's plan failed: {error}")),
            }
        };
        let stdout = out.join().unwrap_or_default();
        let stderr = err.join().unwrap_or_default();
        if !status.success() {
            let said: String = stderr.trim().chars().take(300).collect();
            return Err(format!("The helper's plan ended with {status}: {said}"));
        }
        parse_plan(&stdout)
    }
}

/// How long a plan that doesn't fit, or that failed, stands before the
/// helper is asked again: the plan judges the fit against the memory free
/// at that moment, which changes as other programs come and go.
pub const PLAN_RETRY: Duration = Duration::from_secs(120);

/// Asks `inner` once per helper and model: a plan starts the helper and
/// looks at the graphics devices, which takes seconds, and the setup asks
/// for the status often. A plan that fits is kept for good; one that doesn't
/// fit or failed is asked again once `retry` has passed, so a moment of
/// tight memory doesn't hide the local model until the app restarts.
pub struct CachedFitPlanner<P> {
    inner: P,
    retry: Duration,
    plans: Mutex<HashMap<(PathBuf, PathBuf), MadePlan>>,
}

/// A plan or its error, with the moment it was made.
type MadePlan = (Result<FitPlan, String>, Instant);

impl<P: FitPlanner> CachedFitPlanner<P> {
    pub fn new(inner: P) -> Self {
        Self::with_retry(inner, PLAN_RETRY)
    }

    /// Like [`Self::new`], but a plan that doesn't fit or failed is asked
    /// again once `retry` has passed.
    pub fn with_retry(inner: P, retry: Duration) -> Self {
        Self {
            inner,
            retry,
            plans: Mutex::new(HashMap::new()),
        }
    }
}

/// Whether a plan holds for as long as the app runs: only one that fits
/// (on the device, after unloading, or with offload).
fn holds(plan: &Result<FitPlan, String>) -> bool {
    matches!(plan, Ok(plan) if plan.verdict != FitVerdict::DoesNotFit)
}

impl<P: FitPlanner> FitPlanner for CachedFitPlanner<P> {
    fn plan_fit(&self, helper: &Path, model: &Path) -> Result<FitPlan, String> {
        let key = (helper.to_path_buf(), model.to_path_buf());
        if let Some((plan, made)) = self
            .plans
            .lock()
            .ok()
            .and_then(|plans| plans.get(&key).cloned())
        {
            if holds(&plan) || made.elapsed() < self.retry {
                return plan;
            }
        }
        let plan = self.inner.plan_fit(helper, model);
        if plan.is_err() {
            log::warn!("The Sharplight helper could not plan the local model: {plan:?}");
        }
        if let Ok(mut plans) = self.plans.lock() {
            plans.insert(key, (plan.clone(), Instant::now()));
        }
        plan
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Answers every plan with `verdict` (or fails) and counts the plans.
    pub(crate) struct FakePlanner {
        pub(crate) answer: Result<FitVerdict, String>,
        pub(crate) plans: Arc<AtomicUsize>,
    }

    impl FakePlanner {
        pub(crate) fn new(answer: Result<FitVerdict, String>) -> Self {
            Self {
                answer,
                plans: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl FitPlanner for FakePlanner {
        fn plan_fit(&self, _helper: &Path, _model: &Path) -> Result<FitPlan, String> {
            self.plans.fetch_add(1, Ordering::SeqCst);
            self.answer.clone().map(|verdict| FitPlan {
                verdict,
                provider: "vulkan".to_string(),
                device: "Test GPU".to_string(),
                required_bytes: 8,
                free_bytes: 16,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakePlanner;
    use super::*;
    use std::sync::atomic::Ordering;

    fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
            .map(String::as_str)
    }

    #[test]
    fn the_plan_asks_for_the_memory_the_server_will_use() {
        let args = plan_fit_arguments(Path::new("/m/models/llm/a.gguf"));
        assert_eq!(args.first().map(String::as_str), Some("--plan-fit"));
        assert_eq!(value_after(&args, "--model"), Some("/m/models/llm/a.gguf"));
        assert_eq!(value_after(&args, "--ctx"), Some("8192"));
        assert_eq!(value_after(&args, "--slots"), Some("2"));
        assert_eq!(value_after(&args, "--kv-tokens"), Some("8192"));
        assert_eq!(value_after(&args, "--kv-type"), Some("q8_0"));
    }

    #[test]
    fn the_plan_is_read_from_the_helper_s_json_line() {
        let plan = parse_plan(
            "info: probing devices\n\
             {\"verdict\":\"NeedsOffload\",\"provider\":\"vulkan\",\"device\":\"Radeon 780M\",\"required_bytes\":9000,\"free_bytes\":4000}\n",
        )
        .unwrap();
        assert_eq!(plan.verdict, FitVerdict::NeedsOffload);
        assert_eq!(plan.provider, "vulkan");
        assert_eq!(plan.device, "Radeon 780M");
        assert_eq!(plan.required_bytes, 9000);
        assert_eq!(plan.free_bytes, 4000);
        for verdict in ["Fits", "FitsAfterUnloading", "DoesNotFit"] {
            let line = format!(
                "{{\"verdict\":\"{verdict}\",\"provider\":\"cpu\",\"device\":\"CPU\",\"required_bytes\":1,\"free_bytes\":2}}"
            );
            assert!(parse_plan(&line).is_ok(), "{verdict}");
        }
        assert!(parse_plan("").is_err());
        assert!(parse_plan("{\"verdict\":\"Maybe\"}").is_err());
    }

    #[test]
    fn a_plan_is_made_once_per_helper_and_model() {
        let fake = FakePlanner::new(Ok(FitVerdict::Fits));
        let plans = fake.plans.clone();
        let cached = CachedFitPlanner::new(fake);
        let helper = Path::new("/h/danywhere-llm-host");
        for _ in 0..3 {
            let plan = cached.plan_fit(helper, Path::new("/m/a.gguf")).unwrap();
            assert_eq!(plan.verdict, FitVerdict::Fits);
        }
        assert_eq!(plans.load(Ordering::SeqCst), 1);
        cached.plan_fit(helper, Path::new("/m/b.gguf")).unwrap();
        assert_eq!(plans.load(Ordering::SeqCst), 2);
    }

    // Found with Sharplight main (sidecar note
    // qa/2026-12-02_1715_auftrag-sharplight-neuerungen-nutzen.md): the plan
    // judges the fit against the memory free right now, so a DoesNotFit at a
    // moment of tight memory hid the local model until the app restarted.
    #[test]
    fn a_plan_that_does_not_fit_is_asked_again_after_a_while() {
        let fake = FakePlanner::new(Ok(FitVerdict::DoesNotFit));
        let plans = fake.plans.clone();
        let cached = CachedFitPlanner::with_retry(fake, Duration::from_millis(100));
        let helper = Path::new("/h/danywhere-llm-host");
        let model = Path::new("/m/a.gguf");
        cached.plan_fit(helper, model).unwrap();
        cached.plan_fit(helper, model).unwrap();
        assert_eq!(plans.load(Ordering::SeqCst), 1, "not again at once");
        std::thread::sleep(Duration::from_millis(150));
        cached.plan_fit(helper, model).unwrap();
        assert_eq!(plans.load(Ordering::SeqCst), 2, "again after a while");
    }

    #[test]
    fn a_failed_plan_is_asked_again_after_a_while() {
        let fake = FakePlanner::new(Err("no answer".to_string()));
        let plans = fake.plans.clone();
        let cached = CachedFitPlanner::with_retry(fake, Duration::from_millis(100));
        let helper = Path::new("/h/danywhere-llm-host");
        let model = Path::new("/m/a.gguf");
        assert!(cached.plan_fit(helper, model).is_err());
        assert!(cached.plan_fit(helper, model).is_err());
        assert_eq!(plans.load(Ordering::SeqCst), 1);
        std::thread::sleep(Duration::from_millis(150));
        assert!(cached.plan_fit(helper, model).is_err());
        assert_eq!(plans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_plan_that_fits_is_kept_for_good() {
        for verdict in [
            FitVerdict::Fits,
            FitVerdict::FitsAfterUnloading,
            FitVerdict::NeedsOffload,
        ] {
            let fake = FakePlanner::new(Ok(verdict));
            let plans = fake.plans.clone();
            let cached = CachedFitPlanner::with_retry(fake, Duration::from_millis(10));
            let helper = Path::new("/h/danywhere-llm-host");
            cached.plan_fit(helper, Path::new("/m/a.gguf")).unwrap();
            std::thread::sleep(Duration::from_millis(30));
            cached.plan_fit(helper, Path::new("/m/a.gguf")).unwrap();
            assert_eq!(plans.load(Ordering::SeqCst), 1, "{verdict:?}");
        }
    }

    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("danywhere-llm-host");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn the_helper_plans_with_its_own_storage() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("sharplight");
        let helper = script(
            dir.path(),
            "[ \"$1\" = --plan-fit ] || exit 3\n\
             [ -n \"$SHARPLIGHT_HOME\" ] || exit 4\n\
             echo \"$SHARPLIGHT_HOME\" > \"$SHARPLIGHT_HOME/../seen\"\n\
             echo '{\"verdict\":\"DoesNotFit\",\"provider\":\"cpu\",\"device\":\"CPU\",\"required_bytes\":12,\"free_bytes\":3}'",
        );
        let planner = ProcessFitPlanner {
            sharplight_home: home.clone(),
            time_limit: Duration::from_secs(10),
        };
        let plan = planner
            .plan_fit(&helper, Path::new("/m/a.gguf"))
            .expect("a plan");
        assert_eq!(plan.verdict, FitVerdict::DoesNotFit);
        let seen = std::fs::read_to_string(dir.path().join("seen")).unwrap();
        assert_eq!(seen.trim(), home.to_string_lossy());
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_hangs_or_fails_gives_no_plan() {
        let dir = tempfile::tempdir().unwrap();
        let planner = ProcessFitPlanner {
            sharplight_home: dir.path().join("sharplight"),
            time_limit: Duration::from_millis(500),
        };
        let hangs = script(dir.path(), "exec sleep 30");
        let started = std::time::Instant::now();
        let error = planner
            .plan_fit(&hangs, Path::new("/m/a.gguf"))
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "it was ended");
        assert!(error.contains("did not answer"), "{error}");

        let fails = script(dir.path(), "echo broken >&2\nexit 2");
        let error = planner
            .plan_fit(&fails, Path::new("/m/a.gguf"))
            .unwrap_err();
        assert!(error.contains("broken"), "{error}");
    }
}
