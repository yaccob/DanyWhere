//! The values the pages before the page "Workflow" set (the four lists of
//! keys, `post_process_mode`, `hold_threshold_ms` and the layer's values
//! that are the workflow's defaults now: sound, overlay, insertion, the
//! filler words, …) stay in the file as they were: the newest old file,
//! whose defaults and profiles hold their own of each, opened as at the
//! start, holds them unchanged in every layer, and so after a change of a
//! value no page of them shows.

use super::*;
use danywhere_core::workflow::step_values::PARAMETERS;

/// The fields of a layer the old pages set.
fn page_fields() -> Vec<&'static str> {
    let mut fields: Vec<&'static str> = KEY_LISTS.to_vec();
    fields.extend(["post_process_mode", "custom_filler_words"]);
    fields.extend(PARAMETERS.iter().map(|parameter| parameter.name));
    fields.sort_unstable();
    fields.dedup();
    fields
}

/// Those fields of every layer of `settings` (the flat values with
/// `hold_threshold_ms`, the defaults', each profile's values and whether it
/// holds its own of each), by their path.
fn page_values(settings: &Value) -> BTreeMap<String, Value> {
    let fields = page_fields();
    let mut found = BTreeMap::new();
    let take = |found: &mut BTreeMap<String, Value>, path: String, layer: &Value| {
        for field in &fields {
            found.insert(
                format!("{path}/{field}"),
                layer.get(*field).cloned().unwrap_or(Value::Null),
            );
        }
    };
    take(&mut found, String::new(), settings);
    take(
        &mut found,
        "/default_values".to_string(),
        &settings["default_values"],
    );
    for profile in settings["profiles"].as_array().into_iter().flatten() {
        let id = profile["id"].as_str().unwrap_or_default();
        take(
            &mut found,
            format!("/profiles/[{id}]/values"),
            &profile["values"],
        );
        let own: BTreeSet<&str> = profile["own"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for field in &fields {
            found.insert(
                format!("/profiles/[{id}]/own/{field}"),
                Value::Bool(own.contains(field)),
            );
        }
    }
    found.insert(
        "/hold_threshold_ms".to_string(),
        settings["hold_threshold_ms"].clone(),
    );
    found
}

fn differing(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>) -> Vec<String> {
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| a.get(*key) != b.get(*key))
        .map(|key| format!("{key}: {:?} → {:?}", a.get(key), b.get(key)))
        .collect()
}

#[test]
fn the_old_pages_values_stay_in_the_file_as_they_were() {
    in_each_session(
        "removed_pages::the_old_pages_values_stay_in_the_file_as_they_were",
        |_session| {
            let file = old_files().pop().expect("an old file");
            let version = &file.version;
            let before = page_values(&file.settings());
            // The file holds its own of each in a profile, else it proves
            // nothing.
            let own = before
                .iter()
                .filter(|(key, value)| key.contains("/own/") && **value == Value::Bool(true))
                .count();
            assert!(own >= 40, "{version}: {own} own values in profiles");

            let (_dir, path) = file.copied();
            let (disk, _) = open(&path);
            disk.finish().unwrap();
            let opened = page_values(&read_json(&path)["settings"]);
            let changed = differing(&before, &opened);
            assert!(changed.is_empty(), "{version}: opened, {changed:#?}");

            // A change of a value no old page of them showed.
            settings::update(&disk, |settings| {
                settings.autostart_enabled = !settings.autostart_enabled;
                Ok(())
            })
            .unwrap();
            disk.finish().unwrap();
            let after = read_json(&path)["settings"].clone();
            assert_ne!(
                after["autostart_enabled"],
                file.settings()["autostart_enabled"],
                "{version}: the change is stored"
            );
            let changed = differing(&before, &page_values(&after));
            assert!(
                changed.is_empty(),
                "{version}: after a change, {changed:#?}"
            );
        },
    );
}
