use super::*;
use serde_json::json;

fn request(system: &str, ids: &[i64]) -> Value {
    json!({ "system": system, "user": "the dictation", "context_entry_ids": ids })
}

fn earlier(texts: &[&str]) -> String {
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| format!("<earlier number=\"{}\">\n{}\n</earlier>", i + 1, t))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_deleted_entry_s_text_leaves_the_requests_that_sent_it_along() {
    let stored = json!([{ "text": "new", "steps": [{ "request": request(
        &format!("Rules.\n{}\nMore rules.", earlier(&["Meet Berger at nine", "ok"])),
        &[7, 8],
    )}]}]);
    let deleted: HashMap<i64, Vec<String>> = [
        (7, vec!["Meet Berger at nine".to_string()]),
        (8, vec!["ok".to_string()]),
    ]
    .into_iter()
    .collect();
    let scrubbed = scrub_deleted_context(&stored.to_string(), &deleted).unwrap();
    assert!(!scrubbed.contains("Berger"), "{scrubbed}");
    assert!(!scrubbed.contains("\\nok\\n"), "{scrubbed}");
    assert!(
        scrubbed.contains(
            &earlier(&[DELETED_MARK, DELETED_MARK])
                .replace('\n', "\\n")
                .replace('"', "\\\"")
        ),
        "{scrubbed}"
    );
    // The request's own words stay.
    assert!(scrubbed.contains("More rules."), "{scrubbed}");
}

#[test]
fn a_request_that_didn_t_send_the_entry_along_keeps_its_words() {
    let stored = json!([{ "request": request(&earlier(&["Meet Berger at nine"]), &[3]) }]);
    let deleted: HashMap<i64, Vec<String>> = [(7, vec!["Meet Berger at nine".to_string()])]
        .into_iter()
        .collect();
    assert_eq!(scrub_deleted_context(&stored.to_string(), &deleted), None);
}

#[test]
fn a_short_text_is_replaced_only_where_it_stands_as_an_earlier_dictation() {
    let stored = json!([{ "request": request(
        &format!("Say ok to it.\n{}", earlier(&["ok"])),
        &[8],
    )}]);
    let deleted: HashMap<i64, Vec<String>> = [(8, vec!["ok".to_string()])].into_iter().collect();
    let scrubbed: Value =
        serde_json::from_str(&scrub_deleted_context(&stored.to_string(), &deleted).unwrap())
            .unwrap();
    let system = scrubbed[0]["request"]["system"].as_str().unwrap();
    assert!(system.starts_with("Say ok to it."), "{system}");
    assert!(
        system.ends_with(&format!("\n{DELETED_MARK}\n</earlier>")),
        "{system}"
    );
}

#[test]
fn a_defused_text_and_one_in_another_form_go_too() {
    let text = "Use <b>bold</b> for the heading";
    let cleaned = crate::llm_request::clean(text);
    let stored = json!([{ "request": request(
        &format!("{}\nAnd once more: {text}", earlier(&[&cleaned])),
        &[4],
    )}]);
    let deleted: HashMap<i64, Vec<String>> = [(4, vec![text.to_string()])].into_iter().collect();
    let scrubbed = scrub_deleted_context(&stored.to_string(), &deleted).unwrap();
    assert!(!scrubbed.contains("heading"), "{scrubbed}");
}

#[test]
fn a_failed_job_s_earlier_dictations_go_by_their_text() {
    let stored = json!({ "failure": "timeout", "job": { "text": "now", "earlier": ["Meet Berger at nine", "keep me"] } });
    let deleted: HashMap<i64, Vec<String>> = [(7, vec!["Meet Berger at nine".to_string()])]
        .into_iter()
        .collect();
    let scrubbed: Value =
        serde_json::from_str(&scrub_deleted_context(&stored.to_string(), &deleted).unwrap())
            .unwrap();
    assert_eq!(scrubbed["job"]["earlier"], json!([DELETED_MARK, "keep me"]));
    assert_eq!(scrubbed["job"]["text"], json!("now"));
}

#[test]
fn every_text_an_entry_ever_had_counts_longest_first() {
    let mut entry = crate::history_versions::test_entry(vec![
        crate::history_versions::test_version(
            "first",
            crate::history_versions::VersionAuthor::Transcription,
        ),
        crate::history_versions::test_version(
            "first, improved",
            crate::history_versions::VersionAuthor::Ai,
        ),
    ]);
    entry.transcription_text = "first".into();
    entry.post_processed_text = Some(String::new());
    assert_eq!(
        texts_of(&entry),
        vec!["first, improved".to_string(), "first".to_string()]
    );
}

#[test]
fn a_column_that_isn_t_json_stays_as_it_is() {
    assert_eq!(
        scrub_deleted_context("not json", &[(1, vec!["x".into()])].into_iter().collect()),
        None
    );
    assert_eq!(scrub_deleted_context("[]", &HashMap::new()), None);
}
