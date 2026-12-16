use std::time::{Duration, Instant};

use serde::Deserialize;

use super::*;

fn terms(list: &[&str]) -> Vec<String> {
    list.iter().map(|term| term.to_string()).collect()
}

#[test]
fn a_right_name_that_only_looks_like_an_entry_takes_no_term_along() {
    // The dictation the issue began with: both speech models heard the
    // company rightly, and the model wrote the entry in its place.
    let text = "Kannst du bitte die Zahlung bei Best Sign bestätigen, bevor die Frist abläuft?";
    assert_eq!(chosen(&terms(&["BeThLi"]), &[text]), Vec::<String>::new());
    assert_eq!(
        chosen(&terms(&["BeThLi", "DanyWhere", "Velmora"]), &[text]),
        Vec::<String>::new()
    );
}

#[test]
fn a_misheard_entry_takes_its_term_along_and_no_other() {
    let text = "Die Rechnung von Dani Where und Felmora kam heute.";
    assert_eq!(
        chosen(
            &terms(&["Velmora", "Nimbo", "DanyWhere", "BeThLi"]),
            &[text]
        ),
        terms(&["Velmora", "DanyWhere"])
    );
}

#[test]
fn a_term_that_stands_in_the_text_goes_along_in_any_case() {
    assert_eq!(
        chosen(
            &terms(&["PlanWise", "Quillo"]),
            &["wir planen das in planwise."]
        ),
        terms(&["PlanWise"])
    );
    // Not as a part of a longer word.
    assert_eq!(
        chosen(&terms(&["AX"]), &["Ein Ölfaxgerät stand da."]),
        Vec::<String>::new()
    );
}

#[test]
fn the_spoken_instruction_and_a_text_piece_are_searched_too() {
    let dictation = "Bitte schick das heute noch ab.";
    let piece = "Angebot für die Firma Lumen Ra, Stand Dezember";
    let instruction = "schreib am Ende Grüße von Jovira";
    let list = terms(&["Jovira", "Lumenra", "Kestrelio"]);
    assert_eq!(chosen(&list, &[dictation]), Vec::<String>::new());
    assert_eq!(
        chosen(&list, &[dictation, piece, instruction]),
        terms(&["Jovira", "Lumenra"])
    );
}

#[test]
fn no_text_takes_no_term_along() {
    assert_eq!(chosen(&terms(&["DanyWhere"]), &[]), Vec::<String>::new());
    assert_eq!(
        chosen(&terms(&["DanyWhere"]), &["", "  "]),
        Vec::<String>::new()
    );
    assert_eq!(chosen(&[], &["DanyWhere"]), Vec::<String>::new());
}

#[test]
fn the_fold_of_sounds_is_the_measured_one() {
    let folded = |word: &str| sound(&letters::key(word, Fold::Plain).unwrap());
    assert_eq!(folded("Schäfer"), "safer");
    assert_eq!(folded("Shivon"), "sifon");
    // bh is f before h goes.
    assert_eq!(folded("Siobhan"), "siofan");
    assert_eq!(folded("Quillo"), "kfilo");
    assert_eq!(folded("Kwillo"), "kfilo");
    assert_eq!(folded("Straße"), "strase");
    // y is i before ei is ai: Meyer and Meier sound alike.
    assert_eq!(folded("Meyer"), "maier");
    assert_eq!(folded("Meier"), "maier");
    assert_eq!(folded("Thomas Wright"), "tomasfrit");
    assert_eq!(folded("BeThLi"), "petli");
    assert_eq!(folded("Best Sign"), "pestsikn");
    assert_eq!(folded("Мюллер"), "");
}

#[test]
fn the_band_gives_the_distance_levenshtein_gives() {
    let words = [
        "", "a", "ab", "abc", "petli", "pestsikn", "kfilo", "nimpo", "nimso", "parlo", "parlai",
        "sifon", "siopan", "tesseria", "tessera", "tessaro", "lumenra",
    ];
    for a in words {
        for b in words {
            let distance = strsim::levenshtein(a, b);
            for most in 0..6 {
                assert_eq!(
                    within(a.as_bytes(), b.as_bytes(), most),
                    distance <= most,
                    "{a} {b} {most}"
                );
            }
        }
    }
}

#[test]
fn ukrainian_is_compared_by_its_letters() {
    let list = terms(&["Київстар"]);
    assert_eq!(chosen(&list, &["Подзвони завтра в Київ стар."]), list);
    assert_eq!(chosen(&list, &["Подзвони завтра в Киівстар."]), list);
    assert_eq!(
        chosen(&list, &["Подзвони завтра мамі, будь ласка."]),
        Vec::<String>::new()
    );
}

#[test]
fn greek_is_compared_by_its_letters() {
    let list = terms(&["Παπαδόπουλος"]);
    assert_eq!(chosen(&list, &["Ήρθε ο Παπαδοπούλος σήμερα."]), list);
    assert_eq!(chosen(&list, &["Ήρθε ο Παπα δόπουλος σήμερα."]), list);
    assert_eq!(
        chosen(&list, &["Ήρθε ο ταχυδρόμος σήμερα."]),
        Vec::<String>::new()
    );
}

#[test]
fn hebrew_is_compared_by_its_letters() {
    let list = terms(&["שלומית"]);
    assert_eq!(chosen(&list, &["דיברתי אתמול עם שלומיט על הפגישה"]), list);
    assert_eq!(
        chosen(&list, &["דיברתי אתמול עם המנהל על הפגישה"]),
        Vec::<String>::new()
    );
}

#[test]
fn japanese_has_no_words_to_compare_and_goes_along_as_before() {
    let list = terms(&["さくら", "DanyWhere"]);
    assert_eq!(
        chosen(&list, &["明日の会議は十時からです。"]),
        terms(&["さくら"])
    );
    assert_eq!(
        chosen(&list, &["Nothing like any of them."]),
        terms(&["さくら"])
    );
}

/// A case of `llm_request/known_terms_cases.json` or
/// `llm_request/known_terms_cases_unseen.json`, as far as the choice reads
/// it.
#[derive(Deserialize)]
struct Case {
    id: String,
    text: String,
    terms: Vec<String>,
}

#[derive(Deserialize)]
struct Cases {
    cases: Vec<Case>,
}

/// What `known_terms_choice_table.json` says of one case.
#[derive(Deserialize)]
struct Row {
    id: String,
    goes_along: Vec<String>,
}

#[derive(Deserialize)]
struct Table {
    rows: Vec<Row>,
}

#[test]
fn the_measured_cases_take_the_terms_the_table_names() {
    let mut cases = Vec::new();
    for file in [
        include_str!("../llm_request/known_terms_cases.json"),
        include_str!("../llm_request/known_terms_cases_unseen.json"),
    ] {
        let read: Cases = serde_json::from_str(file).expect("cases to read");
        cases.extend(read.cases);
    }
    let table: Table = serde_json::from_str(include_str!("table.json")).expect("the table to read");
    assert_eq!(cases.len(), 72);
    assert_eq!(table.rows.len(), cases.len());
    let mut wrong = Vec::new();
    for (case, row) in cases.iter().zip(&table.rows) {
        assert_eq!(case.id, row.id, "the table's rows in the cases' order");
        let got = chosen(&case.terms, &[case.text.as_str()]);
        if got != row.goes_along {
            wrong.push(format!(
                "{}: {got:?}, the table: {:?}",
                case.id, row.goes_along
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A text of about 400 words and 500 terms: the choice may cost a
/// dictation no noticeable time. Measured in a release build, as the app
/// runs it: `cargo test -p danywhere-core --release --lib
/// known_terms_choice -- --ignored --nocapture`.
#[test]
#[ignore = "a time measurement, meaningful in a release build only"]
fn a_long_text_and_500_terms_take_less_than_5_ms() {
    let sentence = "Gestern habe ich mit Annika Brenner über die Rechnung von Best Sign \
        gesprochen, und wir planen das Treffen in Bad Tölz für den nächsten Monat, \
        sofern die Lieferung aus Oxford rechtzeitig ankommt und niemand krank wird. ";
    let text = sentence.repeat(12);
    assert!(text.split_whitespace().count() > 350);
    let syllables = [
        "ka", "lo", "ve", "mi", "tra", "su", "nor", "bel", "ix", "an",
    ];
    let list: Vec<String> = (0..500)
        .map(|n| {
            let word = format!(
                "{}{}{}",
                syllables[n % 10],
                syllables[(n / 10) % 10],
                syllables[(n / 100 + 3) % 10]
            );
            let mut word: Vec<char> = word.chars().collect();
            word[0] = word[0].to_ascii_uppercase();
            let word: String = word.into_iter().collect();
            if n % 7 == 0 {
                format!("{word} Systems")
            } else {
                word
            }
        })
        .collect();
    let mut fastest = Duration::MAX;
    for _ in 0..20 {
        let began = Instant::now();
        let got = chosen(&list, &[text.as_str()]);
        fastest = fastest.min(began.elapsed());
        assert!(got.len() < list.len());
    }
    println!("fastest of 20: {fastest:?}");
    assert!(fastest < Duration::from_millis(5), "{fastest:?}");
}

#[test]
fn the_soundex_code_is_the_one_the_search_compares() {
    let words = [
        "robert", "rupert", "rubin", "ashcraft", "tymczak", "pfister", "honeyman", "petli",
        "bestsign", "shivon", "siobhan", "a", "ab", "lee", "pf", "hw",
    ];
    for a in words {
        for b in words {
            assert_eq!(
                soundex_code(a) == soundex_code(b),
                natural::phonetics::soundex(a, b),
                "{a} {b}"
            );
        }
    }
    assert_eq!(soundex_code("müller"), None);
    assert_eq!(soundex_code(""), None);
}

#[test]
fn the_search_finds_with_the_possible_terms_what_it_finds_with_all() {
    let mut cases = Vec::new();
    for file in [
        include_str!("../llm_request/known_terms_cases.json"),
        include_str!("../llm_request/known_terms_cases_unseen.json"),
    ] {
        let read: Cases = serde_json::from_str(file).expect("cases to read");
        cases.extend(read.cases);
    }
    let every_term: Vec<String> = cases.iter().flat_map(|case| case.terms.clone()).collect();
    for case in &cases {
        for list in [&case.terms, &every_term] {
            let all: HashSet<String> = word_list_candidates(&case.text, list, CANDIDATE_THRESHOLD)
                .into_iter()
                .map(|found| found.term)
                .collect();
            assert_eq!(found_by_the_search(list, &[&case.text]), all, "{}", case.id);
        }
    }
}
