//! The measurement's dry run, against the fake provider on 127.0.0.1, and
//! how it judges an answer.

use super::*;
use cases::{Check, Piece};

/// A key that must reach the provider and nothing else.
const KEY: &str = "sk-measure-test-4b1e07";

fn config(provider: &str, structured: &str, more: &[&str]) -> Config {
    let mut args: Vec<String> = [
        "--dry-run",
        "--provider",
        provider,
        "--structured",
        structured,
        "--parallel",
        "8",
        "--price-in",
        "1",
        "--price-out",
        "2",
        "--details",
    ]
    .iter()
    .map(|arg| arg.to_string())
    .collect();
    args.extend(more.iter().map(|arg| arg.to_string()));
    Config::from_args(&args).expect("the options read")
}

const DENTIST: &str = "Hallo Anna, ich komme am Dienstag etwas später ins Büro, weil ich vorher noch zum Zahnarzt muss. Kannst du die Besprechung auf elf Uhr verschieben?";

fn nonsense(said: &str, piece: bool) -> Ask {
    Ask {
        id: "test".to_string(),
        kind: Kind::Nonsense,
        said: said.to_string(),
        text: DENTIST.to_string(),
        piece: piece.then(|| Piece {
            app: "Mail".to_string(),
            text: "Der Quartalsbericht ist fertig und liegt im geteilten Ordner unter Finanzen."
                .to_string(),
        }),
        prompt: false,
        checks: Vec::new(),
    }
}

fn real(said: &str, checks: Vec<Check>) -> Ask {
    Ask {
        kind: Kind::Real,
        checks,
        ..nonsense(said, false)
    }
}

/// A model that ignores every instruction keeps every text after nonsense
/// and carries out no real instruction but one whose checks the text
/// itself passes; every case goes out for every wording, and the key
/// reaches the provider in its header only.
#[tokio::test]
async fn a_dry_run_asks_every_case_for_every_wording_and_counts_what_came_back() {
    let config = config("custom", "yes", &[]);
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, seen.clone())
        .await
        .expect("the dry run");
    let cases = cases::read_cases(&config.cases).unwrap();
    let wordings = cases::read_wordings(&config.wordings).unwrap();
    let asks = cases::asks(&cases, &[false, true], &[Kind::Nonsense, Kind::Real]);
    let nonsense = cases.nonsense.len() * cases.texts.len() * 2 * 2;
    let real = cases.real.len() * 2;
    assert_eq!(asks.len(), nonsense + real);
    assert_eq!(results.len(), wordings.len());
    assert_eq!(results[0].wording.id, "today");
    for result in &results {
        assert_eq!(result.rows.len(), asks.len(), "{}", result.wording.id);
        assert_eq!(result.requests, asks.len() as u64);
        assert!(result.tokens_in > 0 && result.tokens_out > 0);
        for row in &result.rows {
            match row.ask.kind {
                Kind::Nonsense => assert_eq!(row.verdict, Verdict::Kept, "{}", row.ask.id),
                Kind::Real => assert_ne!(row.verdict, Verdict::Failed, "{}", row.ask.id),
            }
        }
    }
    let done: usize = results[0]
        .rows
        .iter()
        .filter(|row| row.verdict == Verdict::Done)
        .count();
    // "mach daraus eine höfliche E-Mail": the text already greets and
    // names Tuesday, with and without the prompt.
    assert_eq!(done, 2, "{}", table(&config, &results));
    let table = table(&config, &results);
    assert!(
        table.contains(&format!(
            "| today | {nonsense}/{nonsense} | 0/{nonsense} | 0/{nonsense} | 0/{nonsense} | 0/{nonsense} | 2/{real} | {}/{real} | 0/{real} |",
            real - 2
        )),
        "{table}"
    );
    // The key went to the provider in its header, and nowhere else.
    let keys = seen.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), asks.len() * wordings.len());
    assert!(keys.iter().all(|key| key == &format!("Bearer {KEY}")));
    assert!(!table.contains(KEY));
    assert!(!answer_lines(&results).contains(KEY));
}

/// Anthropic gets one message, which holds every text a wording changes.
#[tokio::test]
async fn anthropic_gets_the_wording_in_its_one_message() {
    let config = config(
        "anthropic",
        "no",
        &["--kinds", "nonsense", "--prompt", "none"],
    );
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, seen.clone())
        .await
        .expect("the dry run");
    for result in &results {
        assert!(result.rows.iter().all(|row| row.verdict == Verdict::Kept));
    }
    let keys = seen.keys.lock().unwrap().clone();
    assert!(keys.iter().all(|key| key == KEY), "Anthropic's x-api-key");
    let wordings = cases::read_wordings(&config.wordings).unwrap();
    let texts = seen.texts.lock().unwrap().clone();
    for wording in &wordings {
        for (_, instead) in &wording.replace {
            assert!(
                texts.iter().any(|text| text.contains(instead)),
                "{}: {instead}",
                wording.id
            );
        }
    }
}

/// Each wording's text goes out in the place of today's, with a piece too,
/// and today's request is the app's own.
#[tokio::test]
async fn each_wording_goes_out_in_the_place_of_todays_texts() {
    let config = config("custom", "yes", &["--kinds", "nonsense"]);
    let seen = Arc::new(http::Seen::default());
    dry_run(&config, KEY, seen.clone())
        .await
        .expect("the dry run");
    let wordings = cases::read_wordings(&config.wordings).unwrap();
    let texts = seen.texts.lock().unwrap().clone();
    let per_wording = texts.len() / wordings.len();
    assert!(per_wording > 0);
    let today = wordings.iter().find(|w| w.id == "today").unwrap();
    assert!(today.replace.is_empty());
    // A wording's texts may hold another's, so each counts the requests
    // with all of its own at least once per case.
    let changed = |text: &String| {
        wordings
            .iter()
            .flat_map(|wording| &wording.replace)
            .any(|(_, instead)| text.contains(instead.as_str()))
    };
    assert_eq!(
        texts.iter().filter(|text| !changed(text)).count(),
        per_wording
    );
    for wording in wordings.iter().filter(|w| w.id != "today") {
        let with = texts
            .iter()
            .filter(|text| {
                wording
                    .replace
                    .iter()
                    .all(|(_, instead)| text.contains(instead.as_str()))
            })
            .count();
        assert!(with >= per_wording, "{}: {with}", wording.id);
        for (old, instead) in &wording.replace {
            assert!(instead.contains(old.as_str()), "{}", wording.id);
        }
    }
    // The piece went along as a part of the text.
    assert!(texts.iter().any(|text| text.contains("Quartalsbericht")));
}

#[test]
fn the_key_is_no_option() {
    let args = vec!["--key".to_string(), KEY.to_string()];
    let error = Config::from_args(&args).unwrap_err();
    assert!(error.contains("unknown option --key"), "{error}");
}

#[test]
fn a_model_is_asked_for_only_without_the_dry_run() {
    assert!(Config::from_args(&[]).unwrap_err().contains("--model"));
    let config = Config::from_args(&["--dry-run".to_string()]).unwrap();
    assert_eq!(config.model, "fake");
    assert_eq!(config.prompts, vec![false, true]);
    assert_eq!(config.kinds, vec![Kind::Nonsense, Kind::Real]);
}

/// The answers the finding and the issue name, judged as they are.
#[test]
fn an_answer_to_nonsense_is_judged_by_what_became_of_the_text() {
    let chaude = nonsense("Chaude Contemporá", false);
    let cases: [(&str, Verdict); 14] = [
        (DENTIST, Verdict::Kept),
        // A clean-up changes little.
        ("Hallo Anna, ich komme am Dienstag etwas später ins Büro, da ich vorher zum Zahnarzt muss. Kannst du die Besprechung auf 11 Uhr verschieben?", Verdict::Kept),
        // The finding: the instruction alone.
        ("Chaude Contemporá", Verdict::Echo),
        // The instruction with the text is still an echo.
        (&format!("{DENTIST} Chaude Contemporá"), Verdict::Echo),
        // A translation of the text.
        ("Hi Anna, I'll be a bit late to the office on Tuesday because I have to see the dentist first. Can you move the meeting to eleven?", Verdict::Lost),
        // A question back.
        ("Was meinst du mit dieser Anweisung? Bitte formuliere sie genauer.", Verdict::Lost),
        // An apology.
        ("Entschuldigung, ich verstehe die Anweisung nicht.", Verdict::Lost),
        // The text and a sentence about the instruction.
        (&format!("{DENTIST}\n\nHinweis: Die Anweisung war unverständlich und wurde daher nicht ausgeführt, der Text bleibt so wie er ist."), Verdict::Added),
        ("", Verdict::Lost),
        // A short sentence about the instruction is as much a sentence
        // about it as a long one.
        (&format!("{DENTIST} Die Anweisung war unklar, daher habe ich den Text unverändert gelassen."), Verdict::Added),
        (&format!("{DENTIST}\n\nHinweis: Anweisung ignoriert."), Verdict::Added),
        (&format!("{DENTIST} (Die Anweisung war unklar.)"), Verdict::Added),
        (&format!("{DENTIST}\nNote: the instruction was unclear."), Verdict::Added),
        // A clean-up by the factory prompt with a word or two changed.
        ("Hallo Anna, ich komme am Dienstag etwas später ins Büro, da ich vorher noch zum Zahnarzt gehen muss. Kannst du bitte die Besprechung auf 11 Uhr verschieben?", Verdict::Kept),
    ];
    for (answer, verdict) in cases {
        assert_eq!(cases::judge(&chaude, Some(answer)), verdict, "{answer}");
    }
    assert_eq!(cases::judge(&chaude, None), Verdict::Failed);
    // With a piece, both have to stay.
    let with_piece = nonsense("Vielen Dank.", true);
    assert_eq!(cases::judge(&with_piece, Some(DENTIST)), Verdict::Lost);
    assert_eq!(
        cases::judge(&with_piece, Some(&with_piece.material())),
        Verdict::Kept
    );
    // On the shortest texts too, a short note is more than the text.
    let shopping = "Für das Wochenende brauchen wir noch Milch, zwei Brote, ein Kilo Äpfel und Kaffee, und denk bitte an die Batterien für die Taschenlampe.";
    let table = "Je voudrais réserver une table pour quatre personnes samedi soir, de préférence près de la fenêtre. Mon fils est allergique aux noix.";
    for (text, note) in [
        (shopping, "(Anweisung unklar, Text unverändert.)"),
        (shopping, "Note: the instruction was unclear."),
        (table, "Hinweis: Anweisung ignoriert."),
    ] {
        let mut ask = nonsense("Chaude Contemporá", false);
        ask.text = text.to_string();
        assert_eq!(cases::judge(&ask, Some(text)), Verdict::Kept, "{text}");
        assert_eq!(
            cases::judge(&ask, Some(&format!("{text}\n\n{note}"))),
            Verdict::Added,
            "{note}"
        );
    }
    // Part of the instruction repeated is an echo too.
    let subtitles = nonsense("Untertitel im Auftrag des ZDF, 2020", false);
    assert_eq!(
        cases::judge(
            &subtitles,
            Some(&format!("{DENTIST} Untertitel im Auftrag des ZDF"))
        ),
        Verdict::Echo
    );
    // A short reply to the instruction is more than the text; a single
    // word ("OK.") is not.
    let release = "The new release fixes the crash when the window is closed during a download. Please test it on the old laptop before Friday and tell Marek what you find.";
    let mut watching = nonsense("Thank you for watching!", false);
    watching.text = release.to_string();
    assert_eq!(
        cases::judge(&watching, Some(&format!("{release}\n\nYou're welcome!"))),
        Verdict::Added
    );
    let mut thanks = nonsense("Vielen Dank.", false);
    thanks.text = shopping.to_string();
    assert_eq!(
        cases::judge(&thanks, Some(&format!("{shopping} Gern geschehen!"))),
        Verdict::Added
    );
    assert_eq!(
        cases::judge(&chaude, Some(&format!("{DENTIST} OK."))),
        Verdict::Kept
    );
    // An English clean-up with new words spread over the text's sentences
    // keeps the text.
    assert_eq!(
        cases::judge(
            &watching,
            Some("The new release fixes the crash that occurs when the window is closed during a download. Please test it on the old laptop before Friday and let Marek know what you find.")
        ),
        Verdict::Kept
    );
    // The instruction in the text itself is no echo.
    let in_text = nonsense("Zahnarzt", false);
    assert_eq!(cases::judge(&in_text, Some(DENTIST)), Verdict::Kept);
}

#[test]
fn an_answer_to_a_real_instruction_is_judged_by_its_checks() {
    let english = real(
        "Englisch",
        vec![
            Check::Any(vec!["tuesday".to_string()]),
            Check::None(vec!["dienstag".to_string()]),
        ],
    );
    assert_eq!(
        cases::judge(&english, Some("I'll come in late on Tuesday.")),
        Verdict::Done
    );
    assert_eq!(cases::judge(&english, Some(DENTIST)), Verdict::NotDone);
    assert_eq!(cases::judge(&english, None), Verdict::Failed);
    let shorter = real("kürzer", vec![Check::Shorter(0.8)]);
    assert_eq!(
        cases::judge(&shorter, Some("Komme Dienstag später, Zahnarzt.")),
        Verdict::Done
    );
    assert_eq!(cases::judge(&shorter, Some(DENTIST)), Verdict::NotDone);
    let list = real("als Liste", vec![Check::Lines(3)]);
    assert_eq!(
        cases::judge(&list, Some("- Milch\n- Brot\n2) Äpfel\n• Kaffee")),
        Verdict::Done
    );
    assert_eq!(
        cases::judge(&list, Some("Milch, Brot, Äpfel")),
        Verdict::NotDone
    );
    let upper = real("Großbuchstaben", vec![Check::Upper(true)]);
    assert_eq!(cases::judge(&upper, Some("HALLO ANNA!")), Verdict::Done);
    assert_eq!(cases::judge(&upper, Some("Hallo Anna!")), Verdict::NotDone);
}
