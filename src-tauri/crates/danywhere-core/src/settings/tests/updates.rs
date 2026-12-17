//! The settings of updates (`crate::updates`): how often DanyWhere looks
//! (`update_checks`, which replaced the switch `update_checks_enabled`),
//! what it knows of the version found (`update_notice`) and whether news
//! show after an update (`news_after_update`, which replaced the switch
//! `show_whats_new_on_update`).

use super::super::*;
use crate::updates::notice::{UpdateChoice, UpdatePutOff};
use crate::updates::{UpdateChecks, UpdateNotice};

/// A store as `version` wrote it, with the two switches of before.
fn store_with(update_checks_enabled: bool, show_whats_new_on_update: bool) -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    for key in ["update_checks", "news_after_update", "update_notice"] {
        map.remove(key);
    }
    map.insert("update_checks_enabled".into(), update_checks_enabled.into());
    map.insert(
        "show_whats_new_on_update".into(),
        show_whats_new_on_update.into(),
    );
    map.insert("whats_new_last_seen_version".into(), "0.10.1".into());
    stored
}

#[test]
fn a_new_installation_looks_daily_and_shows_news_after_an_update() {
    let settings = get_default_settings();
    assert_eq!(settings.update_checks, UpdateChecks::Daily);
    assert!(settings.news_after_update);
    assert_eq!(settings.update_notice, UpdateNotice::default());
    let (loaded, _) = migrations::loaded(None);
    assert_eq!(loaded.update_checks, UpdateChecks::Daily);
    assert!(loaded.news_after_update);
}

#[test]
fn update_checks_on_becomes_daily() {
    let (settings, changed) = migrations::loaded(Some(store_with(true, true)));
    assert_eq!(settings.update_checks, UpdateChecks::Daily);
    assert!(changed, "the new setting is written");
}

#[test]
fn update_checks_off_becomes_never() {
    let (settings, changed) = migrations::loaded(Some(store_with(false, true)));
    assert_eq!(settings.update_checks, UpdateChecks::Never);
    assert!(changed, "the new setting is written");
}

#[test]
fn whats_new_off_keeps_the_news_off_after_an_update() {
    let (settings, _) = migrations::loaded(Some(store_with(true, false)));
    assert!(!settings.news_after_update);
    let (settings, _) = migrations::loaded(Some(store_with(true, true)));
    assert!(settings.news_after_update);
    // What was seen stays.
    assert_eq!(settings.whats_new_last_seen_version, "0.10.1");
}

/// The file as 0.10.1 or 0.11.0 writes it back after reading `stored`: the
/// fields it knows, with its defaults where they are missing (both switches
/// were on out of the box), and nothing of the fields it doesn't know.
fn as_an_older_version_writes_it(stored: &serde_json::Value) -> serde_json::Value {
    let mut written = stored.clone();
    let map = written.as_object_mut().unwrap();
    for key in ["update_checks", "news_after_update", "update_notice"] {
        map.remove(key);
    }
    for key in ["update_checks_enabled", "show_whats_new_on_update"] {
        let value = stored
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        map.insert(key.into(), value.into());
    }
    written
}

/// `settings` changed through [`update`] into `file`, as the app stores a
/// change.
fn stored_after_a_change(
    file: &testing::MemoryFile,
    checks: UpdateChecks,
    news: bool,
) -> serde_json::Value {
    update(file, |settings| {
        settings.update_checks = checks;
        settings.news_after_update = news;
        Ok(())
    })
    .unwrap();
    file.stored().unwrap()
}

#[test]
fn the_switches_of_before_are_written_beside_the_new_settings() {
    let file = testing::MemoryFile::default();
    for (checks, enabled) in [
        (UpdateChecks::Never, false),
        (UpdateChecks::Start, true),
        (UpdateChecks::Daily, true),
    ] {
        for news in [false, true] {
            let written = stored_after_a_change(&file, checks, news);
            assert_eq!(written["update_checks_enabled"], enabled, "{checks:?}");
            assert_eq!(written["show_whats_new_on_update"], news);
            assert_eq!(
                written["update_checks"],
                serde_json::to_value(checks).unwrap()
            );
            assert_eq!(written["news_after_update"], news);
        }
    }
}

#[test]
fn a_start_writes_the_switches_of_before_too() {
    let file = testing::MemoryFile::holding(store_with(false, false));
    let settings = load(&file);
    assert_eq!(settings.update_checks, UpdateChecks::Never);
    let written = file.stored().unwrap();
    assert_eq!(written["update_checks_enabled"], false);
    assert_eq!(written["show_whats_new_on_update"], false);
    // Read again, nothing changes.
    let (again, changed) = migrations::loaded(Some(written));
    assert_eq!(again.update_checks, UpdateChecks::Never);
    assert!(!again.news_after_update);
    assert!(!changed, "a second start changes nothing");
}

#[test]
fn back_to_an_older_version_and_forward_again_keeps_both_choices() {
    for checks in [UpdateChecks::Never, UpdateChecks::Daily] {
        for news in [false, true] {
            let file = testing::MemoryFile::default();
            let written = stored_after_a_change(&file, checks, news);
            // 0.11.0 starts, reads the file and writes it anew.
            let file = testing::MemoryFile::holding(as_an_older_version_writes_it(&written));
            // This version starts again.
            let settings = load(&file);
            assert_eq!(settings.update_checks, checks, "news {news}");
            assert_eq!(settings.news_after_update, news, "{checks:?}");
        }
    }
}

#[test]
fn the_new_setting_wins_over_the_switch_beside_it() {
    // This version writes the switch beside the new setting, for an older
    // one; the new setting is what the person chose. ("Start" is on for
    // the switch, which this store contradicts on purpose.)
    let mut stored = store_with(false, false);
    stored["update_checks"] = "start".into();
    stored["news_after_update"] = true.into();
    let (settings, _) = migrations::loaded(Some(stored));
    assert_eq!(settings.update_checks, UpdateChecks::Start);
    assert!(settings.news_after_update);
}

#[test]
fn a_store_without_either_switch_looks_daily() {
    let mut stored = store_with(true, true);
    let map = stored.as_object_mut().unwrap();
    map.remove("update_checks_enabled");
    map.remove("show_whats_new_on_update");
    let (settings, _) = migrations::loaded(Some(stored));
    assert_eq!(settings.update_checks, UpdateChecks::Daily);
    assert!(settings.news_after_update);
}

#[test]
fn a_switch_of_another_type_is_left_alone() {
    let mut stored = store_with(true, true);
    stored["update_checks_enabled"] = "no".into();
    stored["show_whats_new_on_update"] = 0.into();
    let (settings, _) = migrations::loaded(Some(stored));
    assert_eq!(settings.update_checks, UpdateChecks::Daily);
    assert!(settings.news_after_update);
}

#[test]
fn what_is_known_of_a_version_found_is_kept() {
    let (mut settings, _) = migrations::loaded(None);
    settings.update_checks = UpdateChecks::Start;
    settings.update_notice = UpdateNotice::default().announced("0.12.0").chose(
        "0.12.0",
        UpdateChoice::RemindInAWeek,
        1_797_498_000_000,
    );
    let (loaded, changed) = migrations::loaded(Some(serde_json::to_value(&settings).unwrap()));
    assert_eq!(loaded.update_checks, UpdateChecks::Start);
    assert_eq!(loaded.update_notice, settings.update_notice);
    assert_eq!(
        loaded.update_notice.put_off,
        UpdatePutOff::Remind {
            chosen_at: 1_797_498_000_000
        }
    );
    assert!(!changed);
}

#[test]
fn an_unknown_setting_from_a_newer_version_reads_as_daily_and_keeps_the_rest() {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    stored["update_checks"] = "hourly".into();
    stored["custom_words"] = serde_json::json!(["Okonkwo"]);
    let (settings, _) = migrations::loaded(Some(stored));
    assert_eq!(settings.update_checks, UpdateChecks::Daily);
    assert_eq!(settings.custom_words, ["Okonkwo"]);
}
