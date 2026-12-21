//! Every value `load` and `update` read carries the file's
//! `SettingsFile::effort_memory`, so what a provider said about effort
//! holds for each of them while the program runs.

use super::super::testing::MemoryFile;
use super::super::*;
use crate::post_process_effort::{rejected_efforts, remember_effort_rejection};

#[test]
fn every_value_read_shares_the_files_effort_memory() {
    let file = MemoryFile::default();
    let custom = PostProcessProvider {
        id: "custom".to_string(),
        label: "Custom".to_string(),
        base_url: "http://127.0.0.1:9/effort-carried".to_string(),
        allow_base_url_edit: true,
        models_endpoint: None,
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    };
    remember_effort_rejection(&load(&file).effort_memory, &custom, "m", "high");
    assert_eq!(
        rejected_efforts(&load(&file).effort_memory, &custom, "m"),
        vec!["high".to_string()]
    );
    let (before, after) = update(&file, |_| Ok(())).unwrap();
    assert_eq!(before.effort_memory, load(&file).effort_memory);
    assert_eq!(after.effort_memory, load(&file).effort_memory);

    // Another file, another run: nothing remembered; nor is it stored.
    let other = MemoryFile::default();
    assert!(rejected_efforts(&load(&other).effort_memory, &custom, "m").is_empty());
    let stored = file.stored().unwrap();
    assert!(stored.get("effort_memory").is_none(), "{stored}");
}
