//! DanyWhere: the local models as the setup and Storage show them (user,
//! 2026-12-04: several models to choose from for the same computers). Each
//! model of the catalog with its file, its download, whether it can run here
//! and what it is doing ([`LocalModelStatus`]).
//!
//! The commands (`commands::local_llm`) hand in the model manager as
//! [`ModelFiles`]; [`status_now`] and [`statuses_now`] read the rest on this
//! computer, [`status_for`] and [`statuses`] decide from what they are given.

use super::activity::{self, Shown};
use super::catalog::{self, LocalModel};
use super::fit::FitPlanner;
use super::{
    availability, engine, is_downloaded, model_path, Here, LocalModelActivity, Unavailable,
};
use serde::Serialize;
use specta::Type;
use std::path::Path;

/// Why the local model can't run here, as the frontend names it.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelUnavailable {
    NotThisPlatform,
    ProcessorTooOld,
    NoHelper,
    TooLittleMemory,
    DoesNotFit,
}

impl From<Unavailable> for LocalModelUnavailable {
    fn from(reason: Unavailable) -> Self {
        match reason {
            Unavailable::NotThisPlatform => Self::NotThisPlatform,
            Unavailable::ProcessorTooOld => Self::ProcessorTooOld,
            Unavailable::NoHelper => Self::NoHelper,
            Unavailable::TooLittleMemory => Self::TooLittleMemory,
            Unavailable::DoesNotFit => Self::DoesNotFit,
        }
    }
}

/// A local model as the setup and Storage show it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct LocalModelStatus {
    /// What the settings store as the local provider's model.
    pub model_id: String,
    pub name: String,
    pub size_bytes: u64,
    /// The model a blank stored id stands for (the catalog's first). Which
    /// model the setup suggests comes from `get_local_model_offer`.
    pub suggested: bool,
    /// The file is complete.
    pub downloaded: bool,
    /// Bytes of an interrupted download (0 when there is none).
    pub partial_bytes: u64,
    pub downloading: bool,
    /// The id its download reports progress, completion and cancel under.
    pub download_id: String,
    /// `None`: it can run here.
    pub unavailable: Option<LocalModelUnavailable>,
    /// Free space where the file goes, when known.
    pub free_disk_bytes: Option<u64>,
    /// What this model is doing now: idle unless the server prepares, loads
    /// or runs this model's file. `local-model-activity-changed` tells each
    /// change with the model it is about.
    pub activity: LocalModelActivity,
}

/// What a model's status reads about its file and its download: the model
/// manager's (`managers::model`).
pub trait ModelFiles {
    /// The models folder.
    fn folder(&self) -> &Path;
    /// Bytes of `model`'s interrupted download (0 when there is none).
    fn partial_bytes(&self, model: &LocalModel) -> u64;
    /// Whether `model`'s download runs now.
    fn downloading(&self, model: &LocalModel) -> bool;
    /// The id `model`'s download reports under.
    fn download_id(&self, model: &LocalModel) -> String;
    /// Free space where the files go, when known.
    fn free_disk_bytes(&self) -> Option<u64>;
}

/// The status of `model`, the suggested one when `suggested`: its file and
/// download in `files`, whether it can run on the computer `here` describes
/// (its file filled in here, for the plan), the free space `free_disk_bytes`,
/// and its part of what the server shows (`shown`).
pub fn status_of(
    model: &LocalModel,
    suggested: bool,
    files: &dyn ModelFiles,
    here: &Here,
    planner: &dyn FitPlanner,
    shown: &Shown,
    free_disk_bytes: Option<u64>,
) -> LocalModelStatus {
    let file = model_path(files.folder(), model);
    let downloaded = is_downloaded(files.folder(), model);
    let here = Here {
        model_file: downloaded.then(|| file.clone()),
        ..here.clone()
    };
    LocalModelStatus {
        model_id: model.id.to_string(),
        name: model.name.to_string(),
        size_bytes: model.size_bytes,
        suggested,
        downloaded,
        partial_bytes: files.partial_bytes(model),
        downloading: files.downloading(model),
        download_id: files.download_id(model),
        unavailable: availability(&here, model, planner)
            .err()
            .map(LocalModelUnavailable::from),
        free_disk_bytes,
        activity: activity::of_model(shown, &file),
    }
}

/// The status of the model stored as `id` among `models`: the suggested one
/// (the first) for `None` or an id none of them has; the status names the
/// model it describes ([`catalog::chosen`]).
pub fn status_for(
    models: &[LocalModel],
    id: Option<&str>,
    files: &dyn ModelFiles,
    here: &Here,
    planner: &dyn FitPlanner,
    shown: &Shown,
) -> LocalModelStatus {
    let model = catalog::chosen(models, id);
    let suggested = model.id == catalog::suggested_in(models).id;
    status_of(
        model,
        suggested,
        files,
        here,
        planner,
        shown,
        files.free_disk_bytes(),
    )
}

/// The status of every model among `models`, in their order.
pub fn statuses(
    models: &[LocalModel],
    files: &dyn ModelFiles,
    here: &Here,
    planner: &dyn FitPlanner,
    shown: &Shown,
) -> Vec<LocalModelStatus> {
    let suggested = catalog::suggested_in(models).id;
    let free_disk_bytes = files.free_disk_bytes();
    models
        .iter()
        .map(|model| {
            status_of(
                model,
                model.id == suggested,
                files,
                here,
                planner,
                shown,
                free_disk_bytes,
            )
        })
        .collect()
}

/// This computer as [`availability`] looks at it, before a model's file is
/// known.
fn here_now() -> Here<'static> {
    Here {
        os: std::env::consts::OS,
        offered: engine::offered_here(),
        processor_runs_helper: engine::processor_runs_helper_here(),
        helper: super::helper(),
        memory_bytes: danywhere_platform::system_memory::system_memory_bytes(),
        model_file: None,
    }
}

/// [`status_for`] among the models DanyWhere offers, on this computer now.
/// On Windows and Linux it may ask the Sharplight helper whether a model
/// fits, which takes seconds once: call it off the main thread.
pub fn status_now(files: &dyn ModelFiles, id: Option<&str>) -> LocalModelStatus {
    status_for(
        catalog::models(),
        id,
        files,
        &here_now(),
        &super::AppPlanner,
        &super::activity_now(),
    )
}

/// [`statuses`] of the models DanyWhere offers, on this computer now; off
/// the main thread, as [`status_now`].
pub fn statuses_now(files: &dyn ModelFiles) -> Vec<LocalModelStatus> {
    statuses(
        catalog::models(),
        files,
        &here_now(),
        &super::AppPlanner,
        &super::activity_now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_llm::catalog::testing::{MODEL_A, MODEL_B, TWO};
    use crate::local_llm::fit::testing::FakePlanner;
    use crate::local_llm::fit::FitVerdict;
    use std::collections::HashMap;
    use std::path::PathBuf;

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A models folder with downloads as the test sets them.
    struct FakeFiles {
        folder: tempfile::TempDir,
        partials: HashMap<&'static str, u64>,
        downloading: Vec<&'static str>,
    }

    impl FakeFiles {
        fn new() -> Self {
            Self {
                folder: tempfile::tempdir().unwrap(),
                partials: HashMap::new(),
                downloading: Vec::new(),
            }
        }

        /// `model`'s file, complete.
        fn download(&self, model: &LocalModel) {
            let path = model_path(self.folder.path(), model);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(&path)
                .unwrap()
                .set_len(model.size_bytes)
                .unwrap();
        }
    }

    impl ModelFiles for FakeFiles {
        fn folder(&self) -> &Path {
            self.folder.path()
        }
        fn partial_bytes(&self, model: &LocalModel) -> u64 {
            self.partials.get(model.id).copied().unwrap_or(0)
        }
        fn downloading(&self, model: &LocalModel) -> bool {
            self.downloading.contains(&model.id)
        }
        fn download_id(&self, model: &LocalModel) -> String {
            format!("local-llm:{}", model.id)
        }
        fn free_disk_bytes(&self) -> Option<u64> {
            Some(42 * GIB)
        }
    }

    /// A Mac with Apple silicon and 16 GB, the helper there.
    fn mac() -> Here<'static> {
        Here {
            os: "macos",
            offered: true,
            processor_runs_helper: true,
            helper: Some(PathBuf::from("/h/danywhere-llm-host")),
            memory_bytes: 16 * GIB,
            model_file: None,
        }
    }

    fn planner() -> FakePlanner {
        FakePlanner::new(Ok(FitVerdict::Fits))
    }

    #[test]
    fn every_model_is_listed_in_catalog_order_with_its_own_file_and_download() {
        let mut files = FakeFiles::new();
        files.download(&MODEL_A);
        files.partials.insert("test-b", 3);
        files.downloading.push("test-b");
        let list = statuses(TWO, &files, &mac(), &planner(), &Shown::idle());
        assert_eq!(
            list,
            vec![
                LocalModelStatus {
                    model_id: "test-a".to_string(),
                    name: "Test A".to_string(),
                    size_bytes: 5,
                    suggested: true,
                    downloaded: true,
                    partial_bytes: 0,
                    downloading: false,
                    download_id: "local-llm:test-a".to_string(),
                    unavailable: None,
                    free_disk_bytes: Some(42 * GIB),
                    activity: LocalModelActivity::Idle,
                },
                LocalModelStatus {
                    model_id: "test-b".to_string(),
                    name: "Test B".to_string(),
                    size_bytes: 7,
                    suggested: false,
                    downloaded: false,
                    partial_bytes: 3,
                    downloading: true,
                    download_id: "local-llm:test-b".to_string(),
                    // B needs 24 GB.
                    unavailable: Some(LocalModelUnavailable::TooLittleMemory),
                    free_disk_bytes: Some(42 * GIB),
                    activity: LocalModelActivity::Idle,
                },
            ]
        );
    }

    #[test]
    fn each_model_shows_only_its_own_activity() {
        let files = FakeFiles::new();
        let loading_b = Shown {
            activity: LocalModelActivity::Loading,
            request_waits: true,
            model: Some(model_path(files.folder(), &MODEL_B)),
        };
        let list = statuses(TWO, &files, &mac(), &planner(), &loading_b);
        let activities: Vec<_> = list
            .iter()
            .map(|status| (status.model_id.as_str(), status.activity.clone()))
            .collect();
        assert_eq!(
            activities,
            vec![
                ("test-a", LocalModelActivity::Idle),
                ("test-b", LocalModelActivity::Loading),
            ]
        );
        let b = status_for(TWO, Some("test-b"), &files, &mac(), &planner(), &loading_b);
        assert_eq!(b.activity, LocalModelActivity::Loading);
        let a = status_for(TWO, Some("test-a"), &files, &mac(), &planner(), &loading_b);
        assert_eq!(a.activity, LocalModelActivity::Idle);
    }

    #[test]
    fn a_status_describes_the_model_asked_for_or_the_suggested_one() {
        let files = FakeFiles::new();
        let status = |id| status_for(TWO, id, &files, &mac(), &planner(), &Shown::idle());
        let b = status(Some("test-b"));
        assert_eq!((b.model_id.as_str(), b.suggested), ("test-b", false));
        assert_eq!(
            b.unavailable,
            Some(LocalModelUnavailable::TooLittleMemory),
            "B's own needs"
        );
        let a = status(None);
        assert_eq!((a.model_id.as_str(), a.suggested), ("test-a", true));
        let unknown = status(Some("llama-9"));
        assert_eq!(
            (unknown.model_id.as_str(), unknown.suggested),
            ("test-a", true),
            "the status names the model it fell back to"
        );
    }

    // On Windows and Linux the helper plans each downloaded model's own file.
    #[test]
    fn each_downloaded_model_is_planned_with_its_own_file() {
        struct Recording(std::sync::Mutex<Vec<PathBuf>>);
        impl FitPlanner for Recording {
            fn plan_fit(
                &self,
                _helper: &Path,
                model: &Path,
            ) -> Result<crate::local_llm::fit::FitPlan, String> {
                self.0.lock().unwrap().push(model.to_path_buf());
                Err("no plan".to_string())
            }
        }
        let files = FakeFiles::new();
        files.download(&MODEL_A);
        files.download(&MODEL_B);
        let linux = Here {
            os: "linux",
            memory_bytes: 32 * GIB,
            ..mac()
        };
        let planner = Recording(std::sync::Mutex::new(Vec::new()));
        statuses(TWO, &files, &linux, &planner, &Shown::idle());
        assert_eq!(
            *planner.0.lock().unwrap(),
            vec![
                model_path(files.folder(), &MODEL_A),
                model_path(files.folder(), &MODEL_B)
            ]
        );
    }
}
