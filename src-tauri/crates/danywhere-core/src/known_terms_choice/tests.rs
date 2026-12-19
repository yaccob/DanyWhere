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
    // Text without spaces between words may hold a Latin name as it was
    // heard, so the Latin terms go along too.
    assert_eq!(
        chosen(&list, &["明日の会議は十時からです。"]),
        terms(&["さくら", "DanyWhere"])
    );
    assert_eq!(
        chosen(&list, &["Nothing like any of them."]),
        terms(&["さくら"])
    );
}

#[test]
fn a_latin_term_goes_along_where_a_text_has_another_script() {
    let list = terms(&["DanyWhere", "Velmora"]);
    assert_eq!(
        chosen(&list, &["Я диктую в Дэниуэр каждый день."]),
        terms(&["DanyWhere", "Velmora"])
    );
    assert_eq!(
        chosen(&list, &["ダニーウェアで書きます"]),
        terms(&["DanyWhere", "Velmora"])
    );
    assert_eq!(
        chosen(&list, &["I dictate in Danny Wear every day."]),
        terms(&["DanyWhere"])
    );
}

#[test]
fn signs_beside_latin_letters_are_no_other_script() {
    let list = terms(&["BeThLi"]);
    for text in [
        "Die Wohnung hat 80 m² und Best Sign hat bestätigt.",
        "Der 1.º Termin mit Best Sign ist um ½ zehn, 5 µm genau.",
        "La 2.ª reunión con Best Sign fue ayer.",
    ] {
        assert_eq!(chosen(&list, &[text]), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_term_in_another_script_goes_along_where_a_text_has_a_script_it_lacks() {
    let list = terms(&["Київстар", "Δημήτρης"]);
    assert_eq!(
        chosen(&list, &["I called Kyivstar about the bill."]),
        terms(&["Київстар", "Δημήτρης"])
    );
    // A text in the term's own script alone is compared as before.
    let list = terms(&["Київстар"]);
    assert_eq!(
        chosen(&list, &["Я подзвонив оператору вчора ввечері."]),
        Vec::<String>::new()
    );
    assert_eq!(
        chosen(&list, &["Я подзвонив у Київстар вчора."]),
        terms(&["Київстар"])
    );
}

#[test]
fn a_term_in_two_scripts_is_compared_by_its_letters() {
    let list = terms(&["Яндекс Go"]);
    assert_eq!(
        chosen(&list, &["Я вызвал такси через Яндекс Го вчера."]),
        terms(&["Яндекс Go"])
    );
    assert_eq!(
        chosen(&list, &["Я вызвал такси вчера вечером."]),
        Vec::<String>::new()
    );
}

#[test]
fn the_parts_of_a_joined_word_count_alone() {
    let list = terms(&["Velmora"]);
    for text in [
        "Die Felmora-Rechnung ist da.",
        "Schick es an Felmora/Einkauf.",
        "Der Bericht von Felmora\u{2013}Nord liegt vor.",
    ] {
        assert_eq!(chosen(&list, &[text]), terms(&["Velmora"]), "{text}");
    }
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

/// What `table.json` says of one case.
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

/// A text of 430 mostly different words and 500 made-up terms.
fn a_long_text_and_500_terms() -> (String, Vec<String>) {
    // Words of two to four syllables in a fixed random order, so that
    // hardly a word comes twice.
    let parts = [
        "ge", "ster", "ha", "be", "rech", "nung", "lie", "fe", "rung", "mo", "nat", "tref", "fen",
        "pla", "nen", "zeit", "wo", "che", "ar", "beit",
    ];
    let mut seed: u64 = 0x2026_1216;
    let mut next = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let words: Vec<String> = (0..430)
        .map(|_| (0..2 + next(3)).map(|_| parts[next(parts.len())]).collect())
        .collect();
    let text = words.join(" ");
    let distinct: HashSet<&String> = words.iter().collect();
    assert!(distinct.len() > 350);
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
    (text, list)
}

/// A text of 430 words and 500 terms: the choice may cost a
/// dictation no noticeable time. Measured in a release build, as the app
/// runs it: `cargo test -p danywhere-core --release --lib
/// known_terms_choice -- --ignored --nocapture`.
#[test]
#[ignore = "a time measurement, meaningful in a release build only"]
fn a_long_text_and_500_terms_take_less_than_5_ms() {
    let (text, list) = a_long_text_and_500_terms();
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
fn the_addition_to_the_fold_takes_no_term_away_from_the_word_lists() {
    // "Ciavan", said with a k: as measured, "c" before "i" was "k", and the
    // term went; the addition makes it "s", and both readings count.
    assert_eq!(
        chosen(&terms(&["Ciavan"]), &["wir fliegen mit kievan nach rom"]),
        terms(&["Ciavan"])
    );
}
