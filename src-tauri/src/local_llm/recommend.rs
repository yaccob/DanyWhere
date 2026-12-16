//! DanyWhere: which local models fit this computer, as Sharplight judges it
//! (`danywhere-llm-host --recommend`, Sharplight.Hosting's
//! `MachineProfile.Describe` and `ModelRecommender`; sidecar notes
//! `qa/2026-12-04_1715_sharplight-modellempfehlung.md`, option A, and
//! `qa/2026-12-04_1800_plan-modellangebot-rechner-und-sprache.md`, 2.5).
//!
//! DanyWhere hands the helper its candidates (id, family, download and
//! memory size) and the folder the models go to; the helper describes the
//! computer (graphics, unified memory, free memory, free disk space there)
//! and says for every candidate whether it fits, on the graphics or the
//! processor, and why not (memory or disk). Nothing is loaded or downloaded.
//! Which model DanyWhere suggests among those that fit is DanyWhere's choice,
//! not Sharplight's family ranking. Any failure gives no recommendation, and
//! the caller keeps today's rule (`catalog::LocalModel::min_memory_bytes`).

use super::{helper_process, Paths, MODELS_SUBDIR};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the helper may take to describe the computer: it lists the
/// devices and asks their drivers for free memory, which takes a second or
/// two.
pub const RECOMMEND_TIME_LIMIT: Duration = Duration::from_secs(30);

/// A model the helper is asked about: metadata only, no file.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// What the settings store as the model of the local provider.
    pub id: String,
    /// The model family, e.g. `gemma`.
    pub family: String,
    /// The bytes to download.
    pub download_bytes: u64,
    /// The memory the model needs on its device; 0 counts the download.
    pub memory_bytes: u64,
    /// `memory_bytes` already holds the context (KV cache); otherwise
    /// Sharplight adds room for it (12 %, at least 256 MiB).
    pub memory_includes_context: bool,
}

/// The graphics device models would run on.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    /// `metal:0`, `vulkan:0`, …
    pub id: String,
    pub name: String,
    pub total_bytes: u64,
    /// What a model could occupy once DanyWhere's own models are unloaded.
    pub usable_bytes: u64,
    /// What a load may place there now, as Sharplight plans a load (on
    /// unified memory the stable working set, Sharplight #1263).
    pub free_bytes: u64,
    /// What the driver or system reports free this moment (on unified
    /// memory bounded by the host's free pages), when it says.
    pub free_now_bytes: Option<u64>,
    /// It shares the system's memory (Apple silicon, integrated graphics).
    pub unified: bool,
}

/// This computer as the helper describes it.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub gpu: Option<Gpu>,
    pub gpu_count: u32,
    /// System memory the helper may use (a container's limit included).
    pub system_memory_bytes: u64,
    pub system_free_bytes: Option<u64>,
    /// Free space where the models go, when it could be read.
    pub disk_free_bytes: Option<u64>,
    /// Space that stays free after a download.
    pub disk_reserve_bytes: u64,
    /// The most memory a model may need: a share of the graphics memory,
    /// or of the system memory when that is more (then `cpu_only`).
    pub memory_budget_bytes: u64,
    pub cpu_only: bool,
}

/// Where a candidate would run.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    Gpu,
    Cpu,
    /// It doesn't fit.
    None,
}

/// Why a candidate doesn't fit.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Misfit {
    /// More memory than the budget.
    Memory,
    /// Its download doesn't fit the free disk space (less the reserve).
    Disk,
}

/// What the helper says about one candidate.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CandidateFit {
    pub id: String,
    pub fits: bool,
    pub device: Placement,
    pub reason: Option<Misfit>,
    /// The memory Sharplight counts for it, room for the context included.
    pub need_bytes: u64,
    pub download_bytes: u64,
    /// Sharplight's English sentence, for the log only.
    #[serde(default)]
    pub message: String,
}

/// The helper's answer, one JSON line on its standard output.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Recommendation {
    /// Sharplight's version in the helper.
    #[serde(default)]
    pub sharplight: String,
    pub machine: Machine,
    pub candidates: Vec<CandidateFit>,
}

impl Recommendation {
    /// What the helper says about the candidate `id`.
    pub fn fit_of(&self, id: &str) -> Option<&CandidateFit> {
        self.candidates.iter().find(|fit| fit.id == id)
    }
}

/// The helper's arguments to judge `candidates` for the models folder
/// `models_dir`.
pub fn recommend_arguments(models_dir: &Path, candidates: &[Candidate]) -> Vec<String> {
    // A list of plain records always serializes.
    let candidates = serde_json::to_string(candidates).unwrap_or_else(|_| "[]".to_string());
    vec![
        "--recommend".to_string(),
        "--models-dir".to_string(),
        models_dir.to_string_lossy().into_owned(),
        "--candidates".to_string(),
        candidates,
    ]
}

/// The recommendation in the helper's output `stdout`: its last JSON line.
pub fn parse_recommendation(stdout: &str) -> Result<Recommendation, String> {
    let line = stdout
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| line.starts_with('{'))
        .ok_or_else(|| "The helper recommended nothing".to_string())?;
    let recommendation: Recommendation = serde_json::from_str(line)
        .map_err(|error| format!("The helper's recommendation is unreadable: {error}"))?;
    for fit in &recommendation.candidates {
        // A model that fits runs somewhere; one that doesn't runs nowhere
        // and has a reason.
        let consistent = matches!(
            (fit.fits, fit.device, fit.reason),
            (true, Placement::Gpu | Placement::Cpu, None) | (false, Placement::None, Some(_))
        );
        if !consistent {
            return Err(format!(
                "The helper's recommendation contradicts itself for '{}': fits {}, device {:?}, reason {:?}",
                fit.id, fit.fits, fit.device, fit.reason
            ));
        }
    }
    Ok(recommendation)
}

/// `answer` if it speaks of exactly the candidates `asked`, each once.
pub fn checked(asked: &[Candidate], answer: Recommendation) -> Result<Recommendation, String> {
    let mut answered = std::collections::HashSet::new();
    for fit in &answer.candidates {
        if !answered.insert(fit.id.as_str()) {
            return Err(format!("The helper judged '{}' twice", fit.id));
        }
        if !asked.iter().any(|candidate| candidate.id == fit.id) {
            return Err(format!(
                "The helper judged '{}', which it wasn't asked about",
                fit.id
            ));
        }
    }
    if let Some(missing) = asked
        .iter()
        .find(|candidate| !answered.contains(candidate.id.as_str()))
    {
        return Err(format!("The helper said nothing about '{}'", missing.id));
    }
    Ok(answer)
}

/// Asks whether candidates fit; tests ask without a helper.
pub trait Recommender: Send + Sync {
    fn recommend(
        &self,
        helper: &Path,
        models_dir: &Path,
        candidates: &[Candidate],
    ) -> Result<Recommendation, String>;
}

/// Runs the real helper, with its own storage (`SHARPLIGHT_HOME`), and ends
/// it when it takes longer than `time_limit`.
pub struct ProcessRecommender {
    pub sharplight_home: PathBuf,
    pub time_limit: Duration,
}

impl ProcessRecommender {
    /// The helper of `paths`, with [`RECOMMEND_TIME_LIMIT`].
    pub fn for_paths(paths: &Paths) -> Self {
        Self {
            sharplight_home: paths.sharplight_home.clone(),
            time_limit: RECOMMEND_TIME_LIMIT,
        }
    }
}

impl Recommender for ProcessRecommender {
    fn recommend(
        &self,
        helper: &Path,
        models_dir: &Path,
        candidates: &[Candidate],
    ) -> Result<Recommendation, String> {
        let stdout = helper_process::run(
            helper,
            &recommend_arguments(models_dir, candidates),
            &self.sharplight_home,
            self.time_limit,
            "recommendation",
        )?;
        parse_recommendation(&stdout)
    }
}

/// What the helper says about `candidates` for the models folder
/// `models_dir`, or `None` when there is no helper or no usable answer (the
/// reason is logged): the caller then keeps today's rule.
pub fn recommend(
    recommender: &dyn Recommender,
    helper: Option<&Path>,
    models_dir: &Path,
    candidates: &[Candidate],
) -> Option<Recommendation> {
    let Some(helper) = helper else {
        log::info!("No helper to judge the local models; today's rule decides");
        return None;
    };
    match recommender
        .recommend(helper, models_dir, candidates)
        .and_then(|answer| checked(candidates, answer))
    {
        Ok(answer) => {
            for fit in &answer.candidates {
                log::info!(
                    "Local model {}: fits {} on {:?} ({:?}), needs {} bytes of {} ({})",
                    fit.id,
                    fit.fits,
                    fit.device,
                    fit.reason,
                    fit.need_bytes,
                    answer.machine.memory_budget_bytes,
                    fit.message
                );
            }
            Some(answer)
        }
        Err(error) => {
            log::warn!("The helper did not judge the local models, today's rule decides: {error}");
            None
        }
    }
}

/// [`recommend`] with the helper and the local models' folder of `paths`.
pub fn recommend_here(
    recommender: &dyn Recommender,
    paths: &Paths,
    candidates: &[Candidate],
) -> Option<Recommendation> {
    recommend(
        recommender,
        paths.helper().as_deref(),
        &paths.models_dir.join(MODELS_SUBDIR),
        candidates,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
            .map(String::as_str)
    }

    fn gemma_12b() -> Candidate {
        Candidate {
            id: "gemma-4-12b".to_string(),
            family: "gemma".to_string(),
            download_bytes: 6_975_879_296,
            memory_bytes: 8_424_914_374,
            memory_includes_context: false,
        }
    }

    fn too_large() -> Candidate {
        Candidate {
            id: "schein-zu-viel-speicher".to_string(),
            family: "test".to_string(),
            download_bytes: 20_000_000_000,
            memory_bytes: 64_000_000_000,
            memory_includes_context: true,
        }
    }

    /// What the helper printed on this M1 Pro on 2026-12-04 (sidecar
    /// `qa/out/2026-12-04_1800_plan-modellangebot-rechner-und-sprache/ergebnisse/recommend-helfer-gruen.log`),
    /// with two of its four candidates (12B on the graphics, the made-up
    /// candidate too large for the memory) and the models folder shortened.
    const ANSWER: &str = r#"{"sharplight":"0.6.639-alpha\u002B053ca2a42c","models_dir":"/m/llm","machine":{"gpu":{"id":"metal:0","name":"Apple M1 Pro","total_bytes":12713115648,"usable_bytes":12713115648,"free_bytes":12713050112,"free_now_bytes":4290166784,"unified":true},"gpu_count":1,"system_memory_bytes":17179869184,"system_free_bytes":4290166784,"disk_free_bytes":30783209472,"disk_reserve_bytes":2147483648,"memory_budget_bytes":11441745100,"cpu_only":false},"candidates":[{"id":"gemma-4-12b","fits":true,"device":"gpu","reason":null,"need_bytes":9435904098,"download_bytes":6975879296,"message":"Fits in 11.8 GB free of 11.8 GB GPU memory, shared with the system (needs about 8.8 GB), with room for a 4096-token context."},{"id":"schein-zu-viel-speicher","fits":false,"device":"none","reason":"memory","need_bytes":64000000000,"download_bytes":20000000000,"message":"None of the models fits this machine\u0027s memory (about 10.7 GB available for a model)."}]}"#;

    /// The helper's own tests (`src-llm-host-tests/ContractTests.cs`) check
    /// that it accepts exactly these arguments and reads both candidates,
    /// from the same file.
    #[test]
    fn the_recommendation_s_arguments_are_the_contract() {
        let contract: Vec<&str> =
            include_str!("../../../src-llm-host-tests/Contract/recommend.args.txt")
                .lines()
                .collect();
        assert_eq!(
            recommend_arguments(Path::new("/m/llm"), &[gemma_12b(), too_large()]),
            contract
        );
    }

    #[test]
    fn the_arguments_name_the_models_folder_and_every_candidate() {
        let args = recommend_arguments(Path::new("/m/llm"), &[gemma_12b(), too_large()]);
        assert_eq!(args.first().map(String::as_str), Some("--recommend"));
        assert_eq!(value_after(&args, "--models-dir"), Some("/m/llm"));
        let json: serde_json::Value =
            serde_json::from_str(value_after(&args, "--candidates").expect("candidates"))
                .expect("JSON");
        let list = json.as_array().expect("a list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], "gemma-4-12b");
        assert_eq!(list[0]["family"], "gemma");
        assert_eq!(list[0]["download_bytes"], 6_975_879_296u64);
        assert_eq!(list[0]["memory_bytes"], 8_424_914_374u64);
        assert_eq!(list[0]["memory_includes_context"], false);
        assert_eq!(list[1]["memory_includes_context"], true);
    }

    #[test]
    fn a_recommendation_is_read_from_the_helper_s_json_line() {
        let answer = parse_recommendation(&format!("metal: probing devices\n{ANSWER}\n"))
            .expect("a recommendation");
        assert_eq!(answer.sharplight, "0.6.639-alpha+053ca2a42c");
        let gpu = answer.machine.gpu.as_ref().expect("a GPU");
        assert_eq!(gpu.id, "metal:0");
        assert_eq!(gpu.name, "Apple M1 Pro");
        assert!(gpu.unified);
        assert_eq!(gpu.free_bytes, 12_713_050_112);
        assert_eq!(gpu.free_now_bytes, Some(4_290_166_784));
        assert_eq!(answer.machine.disk_free_bytes, Some(30_783_209_472));
        assert_eq!(answer.machine.memory_budget_bytes, 11_441_745_100);
        assert!(!answer.machine.cpu_only);
        let fits = answer.fit_of("gemma-4-12b").expect("12B");
        assert!(fits.fits);
        assert_eq!(fits.device, Placement::Gpu);
        assert_eq!(fits.reason, None);
        assert_eq!(fits.need_bytes, 9_435_904_098);
        assert!(answer.fit_of("gemma-4-e4b").is_none());
    }

    #[test]
    fn a_candidate_that_does_not_fit_says_why() {
        let answer = parse_recommendation(ANSWER).expect("a recommendation");
        let memory = answer
            .fit_of("schein-zu-viel-speicher")
            .expect("the large one");
        assert!(!memory.fits);
        assert_eq!(memory.device, Placement::None);
        assert_eq!(memory.reason, Some(Misfit::Memory));

        let disk = parse_recommendation(
            r#"{"machine":{"gpu":null,"gpu_count":0,"system_memory_bytes":8,"system_free_bytes":null,"disk_free_bytes":null,"disk_reserve_bytes":2,"memory_budget_bytes":3,"cpu_only":true},"candidates":[{"id":"a","fits":false,"device":"none","reason":"disk","need_bytes":1,"download_bytes":9},{"id":"b","fits":true,"device":"cpu","reason":null,"need_bytes":1,"download_bytes":1}]}"#,
        )
        .expect("a recommendation without a GPU");
        assert_eq!(disk.machine.gpu, None);
        assert!(disk.machine.cpu_only);
        assert_eq!(disk.fit_of("a").unwrap().reason, Some(Misfit::Disk));
        assert_eq!(disk.fit_of("b").unwrap().device, Placement::Cpu);
        assert_eq!(disk.fit_of("a").unwrap().message, "", "no sentence");
    }

    #[test]
    fn a_broken_answer_is_no_recommendation() {
        assert!(parse_recommendation("").is_err(), "nothing");
        assert!(parse_recommendation("Usage: danywhere-llm-host …").is_err());
        assert!(parse_recommendation("{\"machine\":").is_err(), "cut off");
        assert!(
            parse_recommendation(&ANSWER.replace("\"device\":\"gpu\"", "\"device\":\"npu\""))
                .is_err(),
            "an unknown device"
        );
        assert!(
            parse_recommendation(&ANSWER.replace("\"need_bytes\":9435904098", "\"need_bytes\":-1"))
                .is_err(),
            "a negative size"
        );
        // Answers that contradict themselves.
        assert!(
            parse_recommendation(&ANSWER.replace("\"device\":\"gpu\"", "\"device\":\"none\""))
                .is_err(),
            "fits nowhere"
        );
        assert!(
            parse_recommendation(&ANSWER.replace("\"reason\":\"memory\"", "\"reason\":null"))
                .is_err(),
            "doesn't fit for no reason"
        );
        assert!(
            parse_recommendation(&ANSWER.replace(
                "\"fits\":false,\"device\":\"none\"",
                "\"fits\":false,\"device\":\"gpu\""
            ))
            .is_err(),
            "doesn't fit, but runs"
        );
    }

    #[test]
    fn the_answer_must_speak_of_exactly_the_candidates_asked() {
        let answer = parse_recommendation(ANSWER).expect("a recommendation");
        assert!(checked(&[gemma_12b(), too_large()], answer.clone()).is_ok());
        let missing = Candidate {
            id: "gemma-4-e4b".to_string(),
            ..gemma_12b()
        };
        let error = checked(&[gemma_12b(), too_large(), missing], answer.clone()).unwrap_err();
        assert!(error.contains("gemma-4-e4b"), "{error}");
        let error = checked(&[gemma_12b()], answer.clone()).unwrap_err();
        assert!(error.contains("schein-zu-viel-speicher"), "{error}");
        let twice = Recommendation {
            candidates: vec![answer.candidates[0].clone(), answer.candidates[0].clone()],
            ..answer
        };
        assert!(checked(&[gemma_12b()], twice).is_err(), "twice");
    }

    /// Answers with `answer` and keeps what it was asked.
    struct FakeRecommender {
        answer: Result<Recommendation, String>,
        asked: Mutex<Vec<(PathBuf, PathBuf, Vec<String>)>>,
    }

    impl FakeRecommender {
        fn new(answer: Result<Recommendation, String>) -> Self {
            Self {
                answer,
                asked: Mutex::new(Vec::new()),
            }
        }
    }

    impl Recommender for FakeRecommender {
        fn recommend(
            &self,
            helper: &Path,
            models_dir: &Path,
            candidates: &[Candidate],
        ) -> Result<Recommendation, String> {
            self.asked.lock().unwrap().push((
                helper.to_path_buf(),
                models_dir.to_path_buf(),
                candidates.iter().map(|c| c.id.clone()).collect(),
            ));
            self.answer.clone()
        }
    }

    #[test]
    fn without_a_helper_or_a_usable_answer_the_caller_keeps_today_s_rule() {
        let answer = parse_recommendation(ANSWER).expect("a recommendation");
        let asked = [gemma_12b(), too_large()];
        let helper = Path::new("/h/danywhere-llm-host");
        let models = Path::new("/m/llm");

        let fake = FakeRecommender::new(Ok(answer.clone()));
        assert_eq!(recommend(&fake, None, models, &asked), None, "no helper");
        assert!(fake.asked.lock().unwrap().is_empty(), "not asked");

        let fake = FakeRecommender::new(Err("did not answer".to_string()));
        assert_eq!(recommend(&fake, Some(helper), models, &asked), None);

        let fake = FakeRecommender::new(Ok(answer.clone()));
        assert_eq!(
            recommend(&fake, Some(helper), models, &asked[..1]),
            None,
            "an answer about other candidates"
        );

        let fake = FakeRecommender::new(Ok(answer.clone()));
        assert_eq!(recommend(&fake, Some(helper), models, &asked), Some(answer));
        assert_eq!(
            fake.asked.lock().unwrap().as_slice(),
            [(
                helper.to_path_buf(),
                models.to_path_buf(),
                vec![
                    "gemma-4-12b".to_string(),
                    "schein-zu-viel-speicher".to_string()
                ]
            )]
        );
    }

    #[test]
    fn the_helper_is_asked_about_the_local_models_folder() {
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("danywhere-llm-host");
        std::fs::write(&helper, "").unwrap();
        let paths = Paths {
            sharplight: vec![dir.path().join("missing"), helper.clone()],
            models_dir: dir.path().join("models"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let answer = parse_recommendation(ANSWER).expect("a recommendation");
        let fake = FakeRecommender::new(Ok(answer.clone()));
        let got = recommend_here(&fake, &paths, &[gemma_12b(), too_large()]);
        assert_eq!(got, Some(answer));
        let asked = fake.asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, helper);
        assert_eq!(
            asked[0].1,
            super::super::model_path(
                &paths.models_dir,
                crate::local_llm::catalog::testing::gemma_4_12b()
            )
            .parent()
            .unwrap()
        );

        let without = Paths {
            sharplight: vec![dir.path().join("missing")],
            ..paths
        };
        let fake = FakeRecommender::new(parse_recommendation(ANSWER));
        assert_eq!(recommend_here(&fake, &without, &[gemma_12b()]), None);
        assert!(fake.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn the_app_asks_its_own_helper_with_its_storage_and_a_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            sharplight: vec![dir.path().join("danywhere-llm-host")],
            models_dir: dir.path().join("models"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let recommender = ProcessRecommender::for_paths(&paths);
        assert_eq!(recommender.sharplight_home, paths.sharplight_home);
        assert_eq!(recommender.time_limit, RECOMMEND_TIME_LIMIT);
        // It lists devices and reads memory figures: well under a second on
        // the M1 Pro; the limit only ends a helper that hangs.
        assert!(RECOMMEND_TIME_LIMIT <= Duration::from_secs(30));
    }

    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        danywhere_core::test_program::write(&path, &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn the_helper_recommends_with_its_own_storage() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("sharplight");
        let reply = dir.path().join("answer.json");
        std::fs::write(&reply, ANSWER).unwrap();
        let helper = script(
            dir.path(),
            "danywhere-llm-host",
            &format!(
                "[ \"$1\" = --recommend ] || exit 3\n\
                 [ \"$2\" = --models-dir ] && [ \"$3\" = /m/llm ] || exit 4\n\
                 [ \"$4\" = --candidates ] || exit 5\n\
                 case \"$5\" in *gemma-4-12b*schein-zu-viel-speicher*) ;; *) exit 6 ;; esac\n\
                 [ -n \"$SHARPLIGHT_HOME\" ] || exit 7\n\
                 echo \"$SHARPLIGHT_HOME\" > \"$SHARPLIGHT_HOME/../seen\"\n\
                 echo 'metal: probing' >&2\n\
                 cat '{}'",
                reply.display()
            ),
        );
        let recommender = ProcessRecommender {
            sharplight_home: home.clone(),
            time_limit: Duration::from_secs(10),
        };
        let answer = recommender
            .recommend(&helper, Path::new("/m/llm"), &[gemma_12b(), too_large()])
            .expect("a recommendation");
        assert_eq!(answer.fit_of("gemma-4-12b").unwrap().device, Placement::Gpu);
        let seen = std::fs::read_to_string(dir.path().join("seen")).unwrap();
        assert_eq!(seen.trim(), home.to_string_lossy());
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_hangs_fails_or_talks_nonsense_gives_no_recommendation() {
        let dir = tempfile::tempdir().unwrap();
        let recommender = ProcessRecommender {
            sharplight_home: dir.path().join("sharplight"),
            time_limit: Duration::from_millis(500),
        };
        let models = Path::new("/m/llm");
        let asked = [gemma_12b()];

        let hangs = script(dir.path(), "hangs", "exec sleep 30");
        let started = std::time::Instant::now();
        let error = recommender.recommend(&hangs, models, &asked).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "it was ended");
        assert!(error.contains("did not answer"), "{error}");

        // An older helper doesn't know the mode.
        let old = script(
            dir.path(),
            "old",
            "echo \"danywhere-llm-host: unknown option '$1'\" >&2\nexit 2",
        );
        let error = recommender.recommend(&old, models, &asked).unwrap_err();
        assert!(error.contains("unknown option '--recommend'"), "{error}");

        let nonsense = script(dir.path(), "nonsense", "echo hello");
        assert!(recommender.recommend(&nonsense, models, &asked).is_err());

        assert_eq!(
            recommend(&recommender, Some(&hangs), models, &asked),
            None,
            "the caller keeps today's rule"
        );
    }
}
