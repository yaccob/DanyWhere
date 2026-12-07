//! DanyWhere: which program holds the speech models in a process of its own.
//!
//! Two programs speak the same protocol
//! (`danywhere_transcription::speech_host`): the helper `danywhere-live-host`
//! on Sharplight's .NET packages (`src-live-host/`), and the worker
//! `danywhere-speech-worker` on Sharplight's C API (`src-speech-worker/`), a
//! trial. The application's setting `speech_worker_in_rust` asks for the
//! worker; it is off as it comes, and then nothing here changes anything:
//! the helper is the program, with the folder it always had.
//!
//! [`choose`] is the whole rule, from values to values. The app finds the two
//! programs and starts what the rule names (`speech_helper` in the app's
//! `app_managers.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

/// The worker's program, and the name of its folder among the app's
/// resources (as `live_preview::LIVE_HOST` is the helper's).
pub const SPEECH_WORKER: &str = "danywhere-speech-worker";

/// The environment variable that names a worker to try in Dev, before the
/// one inside the app.
pub const SPEECH_WORKER_ENV: &str = "DANYWHERE_SPEECH_WORKER";

/// The helper's Sharplight folder in the app's data: where its Sharplight
/// keeps what it compiled.
pub const HELPER_HOME: &str = "sharplight-speech";

/// The worker's Sharplight folder in the app's data. A folder of its own:
/// the two programs carry different Sharplight states.
pub const WORKER_HOME: &str = "sharplight-speech-worker";

/// One of the two programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechProgram {
    /// `danywhere-live-host`.
    Helper,
    /// `danywhere-speech-worker`.
    Worker,
}

/// Why the worker isn't the program although its setting asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerUnavailable {
    /// This build has no worker: no package holds one yet.
    NotInThisBuild,
}

/// What [`choose`] names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    /// Which of the two programs it is.
    pub kind: SpeechProgram,
    /// The program to start; `None` when this build has none of that kind.
    pub program: Option<PathBuf>,
    /// Its Sharplight folder; `None` without a data folder.
    pub home: Option<PathBuf>,
    /// Why the helper is the program although the worker was asked for.
    pub worker_unavailable: Option<WorkerUnavailable>,
}

/// The program that holds the speech models: the worker when
/// `worker_wanted` (the setting `speech_worker_in_rust`) and this build has
/// one, the helper otherwise. `helper` and `worker` are the programs as
/// found on this computer, `data` the app's data folder.
pub fn choose(
    worker_wanted: bool,
    helper: Option<PathBuf>,
    worker: Option<PathBuf>,
    data: Option<&Path>,
) -> Chosen {
    match (worker_wanted, worker) {
        (true, Some(worker)) => Chosen {
            kind: SpeechProgram::Worker,
            program: Some(worker),
            home: data.map(|data| data.join(WORKER_HOME)),
            worker_unavailable: None,
        },
        // Not asked for, or asked for in a build without one: the helper,
        // exactly as before there was a worker.
        (wanted, _) => Chosen {
            kind: SpeechProgram::Helper,
            program: helper,
            home: data.map(|data| data.join(HELPER_HOME)),
            worker_unavailable: wanted.then_some(WorkerUnavailable::NotInThisBuild),
        },
    }
}

/// What the row of the setting `speech_worker_in_rust` says. The setting
/// applies from the app's next start, so the row tells what is set from what
/// runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WorkerRow {
    /// Nothing beyond its description: the helper holds the speech models,
    /// the setting is off, and a worker is there to switch to.
    Nothing,
    /// This computer runs neither program. The switch can't go on.
    NotThisComputer,
    /// This build has no worker. The switch can't go on.
    NotInThisBuild,
    /// The worker holds the speech models.
    Worker,
    /// The setting is on and the helper still holds them: the worker does
    /// from the app's next start.
    WorkerAtNextStart,
    /// The setting is off and the worker still holds them: the helper does
    /// from the app's next start.
    HelperAtNextStart,
}

/// What the setting's row says: `wanted` is the setting now, `holding` the
/// program chosen when the app started, `worker_here` whether this build has
/// a worker and `runs_here` whether this computer runs the programs at all.
pub fn row(wanted: bool, holding: SpeechProgram, worker_here: bool, runs_here: bool) -> WorkerRow {
    if !runs_here {
        return WorkerRow::NotThisComputer;
    }
    match (holding, wanted) {
        (SpeechProgram::Worker, true) => WorkerRow::Worker,
        (SpeechProgram::Worker, false) => WorkerRow::HelperAtNextStart,
        (SpeechProgram::Helper, _) if !worker_here => WorkerRow::NotInThisBuild,
        (SpeechProgram::Helper, true) => WorkerRow::WorkerAtNextStart,
        (SpeechProgram::Helper, false) => WorkerRow::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = "/data/com.yaccob.danywhere";

    fn helper() -> Option<PathBuf> {
        Some(PathBuf::from(
            "/app/Resources/danywhere-live-host/danywhere-live-host",
        ))
    }

    fn worker() -> Option<PathBuf> {
        Some(PathBuf::from(
            "/app/Resources/danywhere-speech-worker/danywhere-speech-worker",
        ))
    }

    fn data() -> Option<&'static Path> {
        Some(Path::new(DATA))
    }

    #[test]
    fn with_the_setting_off_the_helper_is_the_program_whatever_else_is_there() {
        // Every build there can be: with and without each program.
        for helper in [helper(), None] {
            for worker in [worker(), None] {
                assert_eq!(
                    choose(false, helper.clone(), worker.clone(), data()),
                    Chosen {
                        kind: SpeechProgram::Helper,
                        program: helper.clone(),
                        home: Some(PathBuf::from(DATA).join("sharplight-speech")),
                        worker_unavailable: None,
                    },
                    "helper {helper:?}, worker {worker:?}"
                );
            }
        }
    }

    #[test]
    fn the_helpers_folder_keeps_the_name_it_always_had() {
        assert_eq!(HELPER_HOME, "sharplight-speech");
        assert_ne!(WORKER_HOME, HELPER_HOME);
    }

    #[test]
    fn with_the_setting_on_the_worker_is_the_program_with_a_folder_of_its_own() {
        assert_eq!(
            choose(true, helper(), worker(), data()),
            Chosen {
                kind: SpeechProgram::Worker,
                program: worker(),
                home: Some(PathBuf::from(DATA).join("sharplight-speech-worker")),
                worker_unavailable: None,
            }
        );
    }

    #[test]
    fn the_worker_runs_in_a_build_that_has_no_helper() {
        let chosen = choose(true, None, worker(), data());
        assert_eq!(chosen.kind, SpeechProgram::Worker);
        assert_eq!(chosen.program, worker());
        assert_eq!(chosen.worker_unavailable, None);
    }

    #[test]
    fn asked_for_in_a_build_without_one_the_helper_stays_and_the_reason_is_told() {
        assert_eq!(
            choose(true, helper(), None, data()),
            Chosen {
                kind: SpeechProgram::Helper,
                program: helper(),
                home: Some(PathBuf::from(DATA).join("sharplight-speech")),
                worker_unavailable: Some(WorkerUnavailable::NotInThisBuild),
            }
        );
        // A build with neither starts nothing, as before, and says why the
        // worker isn't there.
        let neither = choose(true, None, None, data());
        assert_eq!(neither.kind, SpeechProgram::Helper);
        assert_eq!(neither.program, None);
        assert_eq!(
            neither.worker_unavailable,
            Some(WorkerUnavailable::NotInThisBuild)
        );
    }

    #[test]
    fn without_a_data_folder_neither_program_has_a_folder() {
        assert_eq!(choose(false, helper(), worker(), None).home, None);
        let chosen = choose(true, helper(), worker(), None);
        assert_eq!(chosen.kind, SpeechProgram::Worker);
        assert_eq!(chosen.home, None);
    }

    // The setting's row.

    #[test]
    fn off_with_the_helper_and_a_worker_to_switch_to_the_row_says_nothing() {
        assert_eq!(
            row(false, SpeechProgram::Helper, true, true),
            WorkerRow::Nothing
        );
    }

    #[test]
    fn a_computer_that_runs_neither_program_says_so_whatever_else_holds() {
        for wanted in [false, true] {
            for holding in [SpeechProgram::Helper, SpeechProgram::Worker] {
                for worker_here in [false, true] {
                    assert_eq!(
                        row(wanted, holding, worker_here, false),
                        WorkerRow::NotThisComputer,
                        "wanted {wanted}, holding {holding:?}, worker here {worker_here}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_build_without_a_worker_says_so_with_the_setting_on_or_off() {
        for wanted in [false, true] {
            assert_eq!(
                row(wanted, SpeechProgram::Helper, false, true),
                WorkerRow::NotInThisBuild,
                "wanted {wanted}"
            );
        }
    }

    #[test]
    fn on_since_the_app_started_the_row_says_the_worker_holds_the_models() {
        assert_eq!(
            row(true, SpeechProgram::Worker, true, true),
            WorkerRow::Worker
        );
    }

    #[test]
    fn switched_on_while_the_helper_holds_them_the_worker_comes_at_the_next_start() {
        assert_eq!(
            row(true, SpeechProgram::Helper, true, true),
            WorkerRow::WorkerAtNextStart
        );
    }

    #[test]
    fn switched_off_while_the_worker_holds_them_the_helper_comes_at_the_next_start() {
        assert_eq!(
            row(false, SpeechProgram::Worker, true, true),
            WorkerRow::HelperAtNextStart
        );
    }

    #[test]
    fn the_frontend_gets_the_rows_by_their_names_in_snake_case() {
        let names: Vec<serde_json::Value> = [
            WorkerRow::Nothing,
            WorkerRow::NotThisComputer,
            WorkerRow::NotInThisBuild,
            WorkerRow::Worker,
            WorkerRow::WorkerAtNextStart,
            WorkerRow::HelperAtNextStart,
        ]
        .iter()
        .map(|row| serde_json::to_value(row).unwrap())
        .collect();
        assert_eq!(
            names,
            [
                "nothing",
                "not_this_computer",
                "not_in_this_build",
                "worker",
                "worker_at_next_start",
                "helper_at_next_start",
            ]
        );
    }
}
