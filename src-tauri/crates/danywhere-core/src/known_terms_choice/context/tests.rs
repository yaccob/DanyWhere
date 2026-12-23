//! Every name here is invented.

use super::*;
use crate::known_terms_choice::{chosen, sound};
use crate::transcript_text::letters::{self, Fold};

const PIECE: &str = "Die Unterlagen für das Projekt schickt Ludmila Cvetkova aus dem Büro in Graz.";

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn a_misheard_surname_close_to_one_in_the_context_goes_as_a_known_term() {
    assert_eq!(
        from_context(&[PIECE], &["bitte ruf frau zwetkowa morgen an"], &[]),
        names(&["Cvetkova"])
    );
}

#[test]
fn a_misheard_whole_name_goes_whole_and_not_its_parts() {
    assert_eq!(
        from_context(&[PIECE], &["schreib ludmila zwetkowa dass es passt"], &[]),
        names(&["Ludmila Cvetkova"])
    );
}

#[test]
fn another_name_heard_rightly_that_is_not_close_stays_out() {
    // The second fault the measurement found: today the model mostly
    // wrote "Ludmila Cvetkova" for this.
    assert_eq!(
        from_context(&[PIECE], &["ich habe mit ludmila zwettler gesprochen"], &[]),
        none()
    );
}

#[test]
fn a_name_that_stands_in_the_dictation_as_it_is_written_goes_not() {
    assert_eq!(
        from_context(&[PIECE], &["ich habe mit ludmila cvetkova gesprochen"], &[]),
        none()
    );
}

#[test]
fn a_word_of_the_context_in_another_form_goes_not() {
    assert_eq!(
        from_context(
            &["Die Rechnungen für das Angebot liegen bei."],
            &["schick mir die rechnung und die angebote"],
            &[]
        ),
        none()
    );
}

#[test]
fn a_name_close_to_the_spoken_instruction_goes_too() {
    assert_eq!(
        from_context(&[PIECE], &["antworte frau zwetkowa höflich"], &[]),
        names(&["Cvetkova"])
    );
}

#[test]
fn nothing_heard_or_no_piece_brings_no_name() {
    assert_eq!(from_context(&[PIECE], &[], &[]), none());
    assert_eq!(from_context(&[PIECE], &["", "  "], &[]), none());
    assert_eq!(from_context(&[], &["frau zwetkowa"], &[]), none());
}

#[test]
fn a_name_the_word_lists_already_send_is_not_named_twice() {
    assert_eq!(
        from_context(
            &[PIECE],
            &["bitte ruf frau zwetkowa morgen an"],
            &names(&["cvetkova"])
        ),
        none()
    );
}

#[test]
fn a_long_text_in_another_script_brings_no_name_of_its_own() {
    let cyrillic = "Добрый день, Андрей Петрович! Высылаю отчёт Ольги Захаровой и Бориса Ветрова. \
        Встреча с Ниной Воронцовой в Москве переносится на пятницу. Всего доброго, Ирина Лебедева.";
    assert_eq!(
        from_context(
            &[cyrillic, PIECE],
            &["bitte ruf frau zwetkowa morgen an"],
            &[]
        ),
        names(&["Cvetkova"])
    );
    // Compared by its letters, a name in its own script is found as one
    // in a Latin text is.
    assert_eq!(
        from_context(&[cyrillic], &["Отчёт Захаровои пришёл вчера."], &[]),
        names(&["Захаровой"])
    );
}

#[test]
fn a_name_in_a_script_without_spaces_never_goes_by_itself() {
    assert_eq!(
        from_context(
            &["会議は東京で田中さんと。"],
            &["bitte ruf frau zwetkowa an"],
            &[]
        ),
        none()
    );
}

#[test]
fn every_name_goes_once_in_the_order_of_the_pieces() {
    let pieces = [
        "Kopie an Ivo Brannik und Cecilie Varnow.",
        "Cecilie Varnow hat zugesagt.",
    ];
    assert_eq!(
        from_context(&pieces, &["sag zezilie und iwo branik bescheid"], &[]),
        names(&["Ivo Brannik", "Cecilie"])
    );
}

// The addition to the fold of sounds: what sounds like "ts" or "tsch"
// ("c" before e, i and y, "cz", "tz") is one sound.

fn folded(word: &str) -> String {
    sound(&letters::key(word, Fold::Plain).unwrap())
}

#[test]
fn c_before_e_i_and_y_sounds_as_z_does() {
    assert_eq!(folded("Cecilie"), folded("Zezilie"));
    assert_eq!(folded("Cyrel"), folded("Zirel"));
    // Elsewhere c is k, as before.
    assert_eq!(folded("Carlon"), folded("Karlon"));
    assert_eq!(
        from_context(&["Gruß an Cecilie"], &["gruß an zezilie"], &[]),
        names(&["Cecilie"])
    );
    assert_eq!(
        chosen(&names(&["Cecilie"]), &["gruß an zezilie"]),
        names(&["Cecilie"])
    );
}

#[test]
fn cz_sounds_as_tsch_does() {
    assert_eq!(folded("Czeczot"), folded("Tschetschot"));
    assert_eq!(
        from_context(
            &["Bericht von Jarek Czeczot"],
            &["der bericht von tschetschot"],
            &[]
        ),
        names(&["Czeczot"])
    );
    assert_eq!(
        chosen(&names(&["Czeczot"]), &["der bericht von tschetschot"]),
        names(&["Czeczot"])
    );
}

#[test]
fn tz_sounds_as_z_does() {
    assert_eq!(folded("Etzitz"), folded("Esis"));
    assert_eq!(folded("Etzitz"), folded("Ezitz"));
    assert_eq!(
        from_context(&["Termin bei Etzitz"], &["termin bei esis"], &[]),
        names(&["Etzitz"])
    );
    assert_eq!(
        chosen(&names(&["Etzitz"]), &["termin bei esis"]),
        names(&["Etzitz"])
    );
}

// Each word of a name is compared by itself: a first name heard rightly
// doesn't carry a surname that is not near on its own.

#[test]
fn a_shared_first_name_carries_no_surname_that_is_not_near_by_itself() {
    for (piece, heard) in [
        ("Kopie an Ivo Brannik.", "Ich treffe Ivo Brantl morgen."),
        ("Kopie an Anna Pelzer.", "Ich treffe Anna Pelka morgen."),
        ("Kopie an Ole Hansen.", "Ich treffe Ole Hanke morgen."),
        ("Kopie an Ivo Brannik.", "ich treffe ivo brantl morgen"),
    ] {
        assert_eq!(from_context(&[piece], &[heard], &[]), none(), "{heard}");
    }
}

#[test]
fn a_misheard_surname_beside_a_first_name_heard_rightly_still_goes_whole() {
    assert_eq!(
        from_context(&[PIECE], &["Schreib Ludmila Zwetkowa, dass es passt."], &[]),
        names(&["Ludmila Cvetkova"])
    );
    assert_eq!(
        from_context(
            &["Kopie an Ivo Brannik."],
            &["Ich treffe Iwo Branik morgen."],
            &[]
        ),
        names(&["Ivo Brannik"])
    );
}

// Words written with a capital letter that are no names: German nouns, a
// sentence's first word, a greeting. A fold that drops a letter ("h") or a
// word in another form must not make them near a common word.

const GERMAN_LETTER: &str = "Sehr geehrter Herr Brannik, die Besprechung zur Lieferung findet bei mir zu Hause statt. Hallo an alle! Haus und Hof.";

#[test]
fn german_words_with_a_capital_letter_near_common_words_stay_out() {
    for heard in [
        "er kommt morgen",
        "Er kommt morgen.",
        "Er kommt morgen, wir besprechen alles, dann liefern wir aus. Also bis dann.",
        "er kommt morgen wir besprechen alles dann liefern wir aus also bis dann",
        "Ich gehe aus dem Haus, also dann.",
    ] {
        assert_eq!(
            from_context(&[GERMAN_LETTER], &[heard], &[]),
            none(),
            "{heard}"
        );
    }
}

#[test]
fn a_real_name_beside_german_nouns_is_still_found() {
    assert_eq!(
        from_context(
            &[GERMAN_LETTER, PIECE],
            &["Er sagt, Frau Zwetkowa kommt morgen aus Graz, also besprechen wir das."],
            &[]
        ),
        names(&["Cvetkova"])
    );
}

const ENGLISH_MAIL: &str = "Hi Tom, thanks for the Delivery. Your Meetings with Marek Wozniak are in the Hall. Here are the notes.";

#[test]
fn english_words_with_a_capital_letter_near_common_words_stay_out() {
    for heard in [
        "I'll deliver it after the meeting, you're all set, see you there.",
        "i'll deliver it after the meeting you're all set see you there",
        "I hear you, all of it is here.",
        "There are the notes. Where is the hall?",
        "there are the notes where is the hall",
    ] {
        assert_eq!(
            from_context(&[ENGLISH_MAIL], &[heard], &[]),
            none(),
            "{heard}"
        );
    }
}

#[test]
fn a_real_name_beside_english_common_words_is_still_found() {
    assert_eq!(
        from_context(
            &[ENGLISH_MAIL],
            &["I'll deliver it after the meeting with Marek Vosnyak, you're all set."],
            &[]
        ),
        names(&["Marek Wozniak"])
    );
}

#[test]
fn a_shorter_name_heard_is_not_the_longer_one_as_written() {
    // "Zwetko" is no word, and not "Cvetkova" as written: the name is
    // compared by its sound, and that is near.
    assert_eq!(
        from_context(&[PIECE], &["Herr Zwetko kommt morgen."], &[]),
        names(&["Cvetkova"])
    );
}

#[test]
fn the_same_name_with_and_without_marks_goes_once() {
    assert_eq!(
        from_context(
            &["Gruß von Ludmila Cvetková."],
            &["Bitte ruf Frau Zwetkowa an."],
            &names(&["Cvetkova"])
        ),
        none()
    );
    assert_eq!(
        from_context(
            &["Flug nach Izmir."],
            &["Der Flug nach Ismir."],
            &names(&["İzmir"])
        ),
        none()
    );
    assert_eq!(
        from_context(
            &["Gruß von Cvetková.", "Gruß von Cvetkova."],
            &["Bitte ruf Frau Zwetkowa an."],
            &[]
        ),
        names(&["Cvetková"])
    );
}

// Limits: how many names go, and how much work one request may take.

/// A made-up name for `n`, of letters only, unlike the others.
fn made_up(n: usize) -> String {
    let syllables = ["ka", "lo", "mi", "ru", "te", "vo", "sa", "ne", "pi", "du"];
    let mut name = String::from("Q");
    let mut rest = n;
    for _ in 0..4 {
        name.push_str(syllables[rest % 10]);
        rest /= 10;
    }
    name
}

#[test]
fn at_most_the_limit_of_names_goes_the_nearest_in_the_order_of_the_pieces() {
    let all: Vec<String> = (0..30).map(made_up).collect();
    let piece = format!("Kopie an {}", all.join(", "));
    let heard = all
        .iter()
        .map(|name| name.replace('Q', "K"))
        .collect::<Vec<_>>()
        .join(" und ");
    let went = from_context(&[&piece], &[&heard], &[]);
    assert_eq!(went, all[..MOST_NAMES].to_vec());
}

#[test]
fn a_huge_context_and_dictation_take_a_bounded_work() {
    let names: Vec<String> = (0..5000).map(made_up).collect();
    let piece = names.join(" und ");
    // Different words near no name, so every name is compared with many.
    let heard: Vec<String> = (0..6000)
        .map(|n| {
            format!(
                "w{}",
                made_up(n).to_lowercase().chars().rev().collect::<String>()
            )
        })
        .collect();
    let heard = heard.join(" ");
    let (went, comparisons) = from_context_counted(&[&piece], &[&heard], &[]);
    assert!(went.len() <= MOST_NAMES);
    // Without the limit, 5000 names against 6000 words would take more;
    // a name looked at ends where the limit is reached.
    assert!(comparisons >= MOST_COMPARISONS, "{comparisons}");
    // A look at the spans near one word may pass it by at most all of
    // them, three per heard word, in each of three ways.
    assert!(
        comparisons <= MOST_COMPARISONS + 9 * MOST_HEARD_WORDS,
        "{comparisons}"
    );
}

#[test]
fn the_words_read_are_bounded_too() {
    // Beyond the words read, a piece's names and the heard words aren't
    // looked at: a name after them doesn't go.
    let filler = vec!["und"; MOST_PIECE_WORDS].join(" ");
    let piece = format!("{filler} Cvetkova");
    assert_eq!(
        from_context(&[&piece], &["Bitte ruf Frau Zwetkowa an."], &[]),
        none()
    );
    let heard = format!("{} Zwetkowa", vec!["und"; MOST_HEARD_WORDS].join(" "));
    assert_eq!(from_context(&[PIECE], &[&heard], &[]), none());
}

// Round three: the name's near word is no common word, the nearest go, a
// name heard as one word, the known term without a greeting or a title.
// (Its rule that what was heard in a name's place is no word that exists
// went with round ten.)

/// Every case of `cases` (piece, heard, the names expected) that gives
/// other names, each in a line; fails with all of them.
fn hold(cases: &[(&str, &str, &[&str])]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(piece, heard, expected)| {
            let went = from_context(&[piece], &[heard], &[]);
            (went != names(expected))
                .then(|| format!("{piece:?} / {heard:?}: {went:?}, expected {expected:?}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} cases:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

#[test]
fn another_name_that_exists_heard_rightly_is_left_alone() {
    hold(&[
        (
            "Kopie an Martin Varnow.",
            "Ich habe mit Martina Varnow gesprochen.",
            &[],
        ),
        (
            "Kopie an Christian Varnow.",
            "Ich habe mit Christina Varnow gesprochen.",
            &[],
        ),
        ("Kopie an Daniel.", "Ich habe mit Daniela gesprochen.", &[]),
        (
            "Kopie an Michael Varnow.",
            "Ich habe mit Michaela Varnow gesprochen.",
            &[],
        ),
        (
            "Kopie an Stefan Varnow.",
            "Ich habe mit Stefanie Varnow gesprochen.",
            &[],
        ),
        (
            "Kopie an Paul Varnow.",
            "Ich habe mit Paula Varnow gesprochen.",
            &[],
        ),
    ]);
}

#[test]
fn a_common_word_of_the_context_never_goes_as_a_name() {
    hold(&[
        (
            "Bitte den Wagen bis Freitag zurückbringen.",
            "Ich habe mit Herrn Wagner gesprochen.",
            &[],
        ),
        (
            "Morgen schicke ich die Unterlagen.",
            "Ich treffe Morgan in London.",
            &[],
        ),
        (
            "Der Vertrag liegt bei.",
            "Der Vortrag war gut besucht.",
            &[],
        ),
        (
            "Die Leitung ist gestört.",
            "Die Leistung ist in Ordnung.",
            &[],
        ),
        ("Siehe Seite drei.", "Das Kleid ist aus Seide.", &[]),
        (
            "Der Leiter der Abteilung ruft an.",
            "Leider kann ich morgen nicht.",
            &[],
        ),
        (
            "The Meeting is at noon.",
            "I am Meeting-free today, the Heating is broken.",
            &[],
        ),
        // Not even near a word that is none.
        ("Der Vertrag liegt bei.", "Der Vertrack liegt bei.", &[]),
    ]);
}

#[test]
fn a_name_misheard_by_an_ending_that_is_no_word_goes() {
    hold(&[
        (
            "Anruf von Frau Velmorek.",
            "Ruf Frau Velmoreck an.",
            &["Velmorek"],
        ),
        (
            "Anruf von Frau Brannikow.",
            "Ruf Frau Branniko an.",
            &["Brannikow"],
        ),
    ]);
}

#[test]
fn a_name_written_small_goes_whatever_else_has_a_capital_letter() {
    let piece = "Die Unterlagen schickt Ludmila Cvetkova aus Graz. Copy to Marek Wozniak.";
    hold(&[
        (piece, "Bitte ruf frau zwetkowa morgen an.", &["Cvetkova"]),
        (
            piece,
            "tell marek vosnyak that I will come",
            &["Marek Wozniak"],
        ),
        (piece, "schick zwetkowa die PDF", &["Cvetkova"]),
        (
            "Die Rechnung von Velmora liegt bei.",
            "Dann hat well Mora die Rechnung geschickt.",
            &["Velmora"],
        ),
    ]);
}

#[test]
fn a_name_of_two_words_heard_as_one_goes() {
    hold(&[
        (
            "Kopie an Herrn Van Dyk.",
            "Ruf Herrn Vandike an.",
            &["Van Dyk"],
        ),
        (
            "Kopie an Frau La Roche.",
            "Ruf Frau Laroshe an.",
            &["La Roche"],
        ),
        // Heard as its two words, it is as written.
        ("Kopie an Herrn Van Dyk.", "Ruf Herrn Van Dyk an.", &[]),
    ]);
}

#[test]
fn a_known_term_is_the_name_without_a_greeting_or_a_title_before_it() {
    hold(&[
        (
            "Hallo Cecilie, danke.",
            "Hallo Zezilie, danke für die Nachricht.",
            &["Cecilie"],
        ),
        (
            "Liebe Cecilie, danke.",
            "Schreib an Liebe Zezilie zurück.",
            &["Cecilie"],
        ),
        (
            "Anruf von Frau Cvetkova.",
            "Ruf Frau Zwetkowa an.",
            &["Cvetkova"],
        ),
        (
            "Dear Ms Cvetkova, thanks.",
            "Write to Ms Zwetkowa.",
            &["Cvetkova"],
        ),
        // A first name that is no common word stays with the surname.
        (
            PIECE,
            "Schreib Ludmila Zwetkowa, dass es passt.",
            &["Ludmila Cvetkova"],
        ),
    ]);
}

/// A German mail of about 250 words, none a person's name.
const LONG_MAIL: &str = "Sehr geehrte Damen und Herren, vielen Dank für Ihre Anfrage vom Montag. \
    Die Unterlagen zum Projekt haben wir geprüft und die Zahlen der Abteilung Einkauf ergänzt. \
    Im Anhang finden Sie den Bericht, die Tabelle mit den Kosten und den Zeitplan für das Quartal. \
    Der Termin für die Abnahme bleibt der Freitag in der Woche nach Ostern. Die Lieferung der \
    Geräte erfolgt an das Lager in Linz, die Montage beginnt am Dienstag danach. Bitte beachten \
    Sie, dass die Preise ohne Steuer gelten und die Zahlung binnen eines Monats fällig ist. Für \
    Fragen zum Vertrag steht Ihnen die Rechtsabteilung zur Verfügung, für Fragen zur Technik \
    der Kundendienst. Die Schulung der Mitarbeiter findet im Saal im Erdgeschoss statt, das \
    Handbuch und die Zugangsdaten erhalten die Teilnehmer am Empfang. Die Wartung der Anlage \
    übernimmt im ersten Jahr der Hersteller, danach gilt der Wartungsvertrag. Änderungen am \
    Umfang der Leistung bedürfen der Schriftform. Die Gewährleistung richtet sich nach dem \
    Gesetz. Der Versand der Ersatzteile erfolgt per Spedition, die Kosten trägt der Besteller. \
    Bei Verzug berechnen wir Zinsen in Höhe des gesetzlichen Satzes. Die Abrechnung der Stunden \
    erfolgt nach Aufwand, die Reisekosten nach Beleg. Das Protokoll der Sitzung, die Liste der \
    Aufgaben und der Plan für die Übergabe liegen ebenfalls bei. Mit freundlichen Grüßen, Ihr \
    Vertrieb.";

#[test]
fn a_name_in_a_piece_after_long_ones_is_looked_at() {
    let piece = "Die Unterlagen schickt Ludmila Cvetkova aus Graz.";
    let heard = "Bitte ruf Frau Zwetkowa morgen an.";
    assert_eq!(
        from_context(&[LONG_MAIL, piece], &[heard], &[]),
        names(&["Cvetkova"])
    );
    // 250 different made-up nouns before it, and the mail twice.
    let nouns: Vec<String> = (0..250)
        .map(|n| format!("Nomen{}", "ab".repeat(n % 7 + 1) + &"o".repeat(n / 7)))
        .collect();
    let long = nouns.join(" und ");
    assert_eq!(
        from_context(&[&long, LONG_MAIL, LONG_MAIL, piece], &[heard], &[]),
        names(&["Cvetkova"])
    );
}

#[test]
fn the_name_that_sounds_the_same_is_among_the_nearest() {
    let loose = [
        "Kalomiru", "Telomiru", "Volomiru", "Salomiru", "Nelomiru", "Pilomiru", "Dulomiru",
        "Ralomiru", "Balomiru", "Galomiru", "Falomiru", "Walomiru", "Zalomiru",
    ];
    // Each of them is one letter from a word said; "Cvetkova" sounds as
    // "Zwetkowa" does.
    let piece = format!("{}. Gruß von Cvetkova.", loose.join(", "));
    let said = loose
        .iter()
        .map(|name| name.replace("miru", "mira"))
        .collect::<Vec<_>>()
        .join(" und ");
    let heard = format!("Bitte ruf Frau Zwetkowa an wegen {said}.");
    let went = from_context(&[&piece], &[&heard], &[]);
    assert_eq!(went.len(), MOST_NAMES);
    assert!(went.contains(&"Cvetkova".to_string()), "{went:?}");
}

#[test]
fn cv_sounds_as_zw_does() {
    assert_eq!(folded("Cvetkova"), folded("Zwetkowa"));
}

#[test]
fn other_scripts_do_not_panic() {
    let pieces = [
        "İstanbul ve Iğdır, Çağrı Öztürk. ΑΘΗΝΑ Παπαδόπουλος Ὀδυσσεύς. Ǆemal ǅemal. ẞ Straße.",
        "Андрей Ёлкин, Ольга. 田中 Tanaka さん。 שלום Shalom. مرحبا. नमस्ते. 𝔘𝔫𝔦𝔠𝔬𝔡𝔢 Ａｂｃ",
        "\u{301}\u{301} A\u{301}\u{308}b O'Brien-Smith–Jones — / - 'X' ...",
    ];
    let heard = [
        "istanbul'da çagri öztürk ile. Αθηνα παπαδοπουλος. андрей елкин и ольга",
        "İ ı I i. Ｔａｎａｋａ タナカ 田中さんとCvetkovaの会議 ... … Shalom",
        "",
        "\u{301} - / –",
    ];
    for piece in pieces {
        for text in heard {
            let _ = from_context(&[piece], &[text], &[]);
            let _ = from_context(&[text], &[piece], &[]);
        }
    }
    assert_eq!(
        from_context(
            &["Gruß von Ludmila Cvetkova."],
            &["田中さんと Zwetkowa の会議"],
            &[]
        ),
        names(&["Cvetkova"])
    );
}

// Round four: a name of several words is compared as a whole where none
// of its words was heard as written, so a first name misheard as another
// first name that exists carries the misheard surname beside it, and the
// distance holds for the whole name.

/// The invented counterpart of the case the measurement was made for: the
/// first name heard is a first name that exists, the right one isn't, and
/// the surname alone lies further off than [`NEAR`].
const TWO_WORD_PIECE: &str = "Die Freigabe kommt von Kristof Wrzesniowski aus der Rechtsabteilung.";

#[test]
fn the_counterpart_has_the_properties_of_the_measured_case() {
    let surname = word_distance(&Spoken::of("wrzesniowski"), &Spoken::of("reschnewsky"));
    assert_eq!(surname, None, "the surname alone is further off than NEAR");
    assert_eq!(
        word_distance(&Spoken::of("brzeczyszczyk"), &Spoken::of("bretschek")),
        None
    );
}

#[test]
fn a_name_of_two_words_misheard_in_both_goes_whole() {
    hold(&[
        (
            TWO_WORD_PIECE,
            "Bitte schick Christoph Reschnewsky die Unterlagen.",
            &["Kristof Wrzesniowski"],
        ),
        (
            TWO_WORD_PIECE,
            "bitte schick christoph reschnewsky die unterlagen",
            &["Kristof Wrzesniowski"],
        ),
        // The whole a quarter of an edit per letter apart: still near.
        (
            "Gruß von Kristof Brzeczyszczyk.",
            "Ich rufe Christoph Bretschek an.",
            &["Kristof Brzeczyszczyk"],
        ),
        // The surname heard as two words.
        (
            TWO_WORD_PIECE,
            "Bitte schick Christoph Resch Newsky die Unterlagen.",
            &["Kristof Wrzesniowski"],
        ),
    ]);
}

#[test]
fn a_name_of_two_words_whose_whole_is_within_three_tenths_goes() {
    // Round five: the whole near by 0.30 edits per letter, where a word
    // list's term is near by a quarter; the first name heard exists.
    hold(&[
        // A first name one edit off and the surname a third: 5 of 17.
        (
            "Die Freigabe kommt von Jakub Wrzesniowski.",
            "Bitte schick Jakob Reschnewsky die Unterlagen.",
            &["Jakub Wrzesniowski"],
        ),
        (
            "Die Freigabe kommt von Jakub Wrzesniowski.",
            "bitte schick jakob reschnewsky die unterlagen",
            &["Jakub Wrzesniowski"],
        ),
        // 5 of 18.
        (
            "Die Freigabe kommt von Kristof Wrzesniowska.",
            "Bitte schick Christoph Wischnofka die Unterlagen.",
            &["Kristof Wrzesniowska"],
        ),
    ]);
}

#[test]
fn a_name_of_two_words_whose_whole_is_further_off_goes_not() {
    hold(&[
        // Beyond 0.30 edits per letter as a whole: the first name near
        // by itself goes alone (round ten), never the whole.
        (
            "Die Freigabe kommt von Jakub Wrzesniowski.",
            "Bitte schick Jakob Wischnewsky die Unterlagen.",
            &["Jakub"],
        ),
        (
            "Die Freigabe kommt von Kristof Brzeczyszczyk.",
            "Bitte schick Christoph Wischnewsky die Unterlagen.",
            &["Kristof"],
        ),
    ]);
}

#[test]
fn a_surname_alone_further_off_than_near_stays_out() {
    hold(&[(TWO_WORD_PIECE, "Reschnewsky kommt morgen vorbei.", &[])]);
}

#[test]
fn one_word_as_written_has_each_word_compared_by_itself() {
    hold(&[
        // One word as written: each word is compared by itself, as before.
        (
            "Kopie an Martin Varnow.",
            "Ich habe mit Martina Varnow gesprochen.",
            &[],
        ),
        (
            "Kopie an Ivo Brannik.",
            "Ich treffe Ivo Brantl morgen.",
            &[],
        ),
    ]);
}

#[test]
fn a_name_heard_as_two_words_one_of_which_exists_goes() {
    hold(&[
        ("Anruf von Ottokar.", "Ruf Otto Kar an.", &["Ottokar"]),
        (
            "Anruf von Ottokar Velmorek.",
            "Ruf Otto Kar Velmorek an.",
            &["Ottokar Velmorek"],
        ),
        // Every word heard a common word of one language: no name.
        (
            "Anruf von Herrn Anderson.",
            "An der Sonne ist es schön.",
            &[],
        ),
    ]);
}

// Round five: names heard rightly beside a similar, other name in the
// context, German and English, surnames and first names, as the
// threshold of 0.30 chooses them. A name that goes here is one the model
// may wrongly write for the right one. Round five sent the names its
// comment names (those "new at 0.30" stayed out at a quarter); rounds six
// to nine sent none of them, every name heard here being a name people
// have. Since round ten the context wins (the user, 2026-12-19): nothing
// heard is protected because it is a name or a word, and each name of the
// context near the name heard goes, 36 of the 56.

/// (in the context, heard rightly, what goes)
const SIMILAR_NAMES_HEARD_RIGHTLY: &[(&str, &str, &[&str])] = &[
    ("Stadler", "Zwettler", &["Stadler"]), // round five: "Stadler" (new at 0.30)
    ("Zwettler", "Stadler", &["Zwettler"]), // round five: "Zwettler" (new at 0.30)
    ("Brenner", "Brunner", &["Brenner"]),  // round five: "Brenner"
    ("Pichler", "Bichler", &["Pichler"]),  // round five: "Pichler"
    ("Gruber", "Huber", &[]),
    ("Haller", "Heller", &[]),
    ("Seidl", "Seidel", &["Seidl"]), // round five: "Seidl"
    ("Riedl", "Riedel", &["Riedl"]), // round five: "Riedl"
    ("Hagen", "Hagel", &["Hagen"]),  // round five: "Hagen"
    ("Brandner", "Brandstetter", &[]),
    ("Lechner", "Lehner", &["Lechner"]), // round five: "Lechner"
    ("Wimmer", "Wimmler", &["Wimmer"]),  // round five: "Wimmer"
    ("Kogler", "Kugler", &["Kogler"]),
    ("Steiner", "Stainer", &["Steiner"]), // round five: "Steiner"; round seven
    ("Moser", "Mosel", &["Moser"]),       // round five: "Moser"
    ("Hofer", "Hafer", &["Hofer"]),       // round five: "Hofer"
    ("Fellner", "Feldner", &["Fellner"]), // round five: "Fellner"
    ("Leitner", "Leutner", &["Leitner"]), // round five: "Leitner" (new at 0.30)
    ("Aigner", "Eigner", &["Aigner"]),    // round five: "Aigner"; round seven
    ("Rainer", "Reiner", &["Rainer"]),    // round seven
    ("Johnson", "Jonson", &[]),
    ("Thomson", "Thompson", &["Thomson"]),
    ("Harris", "Harrison", &[]),
    ("Morris", "Norris", &[]),
    ("Carter", "Porter", &[]),
    ("Baker", "Barker", &[]),
    ("Parker", "Parks", &[]),
    ("Collins", "Colling", &[]),
    ("Mitchell", "Michell", &[]),
    ("Murray", "Murphy", &[]),
    ("Ellis", "Elias", &["Ellis"]),
    ("Sanders", "Saunders", &["Sanders"]),
    ("Lambert", "Lampert", &["Lambert"]), // round five: "Lambert"
    ("Jana", "Janna", &["Jana"]),         // round five: "Jana"
    ("Lena", "Lina", &["Lena"]),
    ("Jonas", "Jonah", &[]),
    ("Annika", "Anika", &["Annika"]), // round five: "Annika"
    ("Carina", "Karina", &[]),
    ("Sabine", "Sabina", &["Sabine"]),
    ("Doris", "Boris", &["Doris"]),
    ("Gregor", "Georg", &[]),
    ("Ralf", "Rolf", &["Ralf"]),
    ("Kathrin", "Katrin", &["Kathrin"]),
    ("Brian", "Bryan", &[]),
    ("Ellen", "Helen", &[]),
    ("Megan", "Morgan", &[]),
    ("Erin", "Aaron", &[]),
    ("Anna Stadler", "Anna Zwettler", &["Stadler"]), // round five: "Stadler" (new at 0.30)
    ("Anna Zwettler", "Anna Stadler", &["Zwettler"]), // round five: "Zwettler" (new at 0.30)
    ("Jana Brenner", "Jonas Brunner", &["Brenner"]), // round five: "Jana Brenner"
    ("Petra Haller", "Peter Heller", &[]),
    ("Lukas Pichler", "Lucas Bichler", &["Lukas Pichler"]), // round five: "Lukas Pichler"
    ("Sarah Kogler", "Sara Kugler", &["Kogler"]),
    ("Emily Sanders", "Emilia Saunders", &["Sanders"]),
    ("Thomas Leitner", "Tomas Leutner", &["Leitner"]), // round five: "Leitner" (new at 0.30)
    ("Laura Hofer", "Lara Hafer", &["Hofer"]),         // round five: "Hofer"
];

#[test]
fn similar_names_heard_rightly_go_as_the_context_s_distance_chooses() {
    let cases: Vec<(String, String, &[&str])> = SIMILAR_NAMES_HEARD_RIGHTLY
        .iter()
        .flat_map(|(context, heard, went)| {
            let piece = format!("Kopie geht an {context} im Einkauf.");
            let said = format!("Ich habe heute mit {heard} gesprochen.");
            [
                (piece.clone(), said.clone(), *went),
                (piece, said.to_lowercase(), *went),
            ]
        })
        .collect();
    let cases: Vec<(&str, &str, &[&str])> = cases
        .iter()
        .map(|(piece, said, went)| (piece.as_str(), said.as_str(), *went))
        .collect();
    hold(&cases);
}

// Round six: a heard name that is itself a name people have was not
// replaced by a similar one of the context; round ten took that back.

/// (in the context, heard rightly): measured on a server, the model wrote
/// the context's name for the one heard in nearly every try where it went.
const NAMES_HEARD_RIGHTLY: &[(&str, &str)] = &[
    ("Wiesinger", "Wiesner"),
    ("Lechner", "Lehner"),
    ("Pichler", "Bichler"),
    ("Pomberger", "Bamberger"),
    ("Leitgeb", "Leitner"),
    ("Oberlechner", "Oberleitner"),
];

/// Measured too.
const HEARD_NAMES_THE_LIST_LACKS: &[(&str, &str)] = &[("Zehetner", "Zettner")];

#[test]
fn round_six_s_pairs_heard_rightly_get_the_context_s_name_both_ways() {
    // Round six kept these out, each heard name being a name of Wikidata;
    // round ten has the context win, so each goes, both ways: the price
    // the user chose (2026-12-19).
    let pairs: Vec<(&str, &str)> = NAMES_HEARD_RIGHTLY
        .iter()
        .chain(HEARD_NAMES_THE_LIST_LACKS)
        .flat_map(|(context, heard)| [(*context, *heard), (*heard, *context)])
        .collect();
    let cases: Vec<(String, String, Vec<&str>)> = pairs
        .iter()
        .flat_map(|(context, heard)| {
            heard_rightly_cases(&[(context, heard)], &[])
                .into_iter()
                .map(move |(piece, said, _)| (piece, said, vec![*context]))
        })
        .collect();
    assert_eq!(cases.len(), 28);
    let cases: Vec<(&str, &str, &[&str])> = cases
        .iter()
        .map(|(piece, said, went)| (piece.as_str(), said.as_str(), went.as_slice()))
        .collect();
    hold(&cases);
}

/// Each pair of `pairs` as a piece and a dictation, written as usual and
/// small, with what is to go.
fn heard_rightly_cases(
    pairs: &[(&str, &str)],
    went: &'static [&'static str],
) -> Vec<(String, String, &'static [&'static str])> {
    pairs
        .iter()
        .flat_map(|(context, heard)| {
            let piece = format!("Bitte stimm das mit Frau {context} aus der Buchhaltung ab.");
            let said = format!("Ich habe heute mit Herrn {heard} telefoniert, das passt so.");
            [
                (piece.clone(), said.clone(), went),
                (piece, said.to_lowercase(), went),
            ]
        })
        .collect()
}

#[test]
fn a_heard_spelling_that_nobody_has_still_gets_the_context_s_name() {
    hold(&[
        (
            PIECE,
            "Die Unterlagen schickt Ludmila Zwetkowa morgen.",
            &["Ludmila Cvetkova"],
        ),
        (
            PIECE,
            "die unterlagen schickt zwetkowa morgen.",
            &["Cvetkova"],
        ),
    ]);
}

#[test]
fn a_name_misheard_as_a_name_people_have_is_set_right() {
    // Round six left these out, each heard as a name of Wikidata; round
    // ten has the context win again.
    hold(&[
        (
            "Anruf von Herrn Schmidt.",
            "Ruf Herrn Schmid an.",
            &["Schmidt"],
        ),
        (
            "Kopie an Herrn Van Dyk.",
            "Ruf Herrn Vandyk an.",
            &["Van Dyk"],
        ),
        (
            "Kopie an Frau La Roche.",
            "Ruf Frau Laroche an.",
            &["La Roche"],
        ),
        (
            "Anruf von Herrn Lauber.",
            "Das hat Lauper gesagt.",
            &["Lauber"],
        ),
        (PIECE, "Herr Cvetko kommt morgen.", &["Cvetkova"]),
    ]);
}

// Round seven: what the reading of rounds three to six found (every name
// here is invented or a common surname).

/// (in the context, heard): the same name, written by the speech model in
/// another language's way, which is itself a name people have.
const SPELLED_ANOTHER_WAY: &[(&str, &str)] = &[
    ("Szymański", "Schimanski"),
    ("Kaczmarek", "Katschmarek"),
    ("Ševčenko", "Schewtschenko"),
    ("Cvetkov", "Zwetkow"),
    ("Wiśniewski", "Wischnewski"),
];

#[test]
fn a_name_spelled_another_language_s_way_is_still_set_right() {
    let cases: Vec<(String, String, Vec<&str>)> = SPELLED_ANOTHER_WAY
        .iter()
        .flat_map(|(context, heard)| {
            let piece = format!("Kopie an Herrn {context} im Einkauf.");
            let said = format!("Ruf Herrn {heard} morgen an.");
            [
                (piece.clone(), said.clone(), vec![*context]),
                (piece, said.to_lowercase(), vec![*context]),
            ]
        })
        .collect();
    let cases: Vec<(&str, &str, &[&str])> = cases
        .iter()
        .map(|(piece, said, went)| (piece.as_str(), said.as_str(), went.as_slice()))
        .collect();
    hold(&cases);
    hold(&[
        // With an ending too.
        (
            "Kopie an Herrn Szymański.",
            "Das ist Schimanskis Büro.",
            &["Szymański"],
        ),
    ]);
}

#[test]
fn a_misheard_name_with_an_ending_still_goes() {
    hold(&[
        (
            "Meeting mit Jakub Wrzesniowski.",
            "Meeting mit Jakob Reschnewsky.",
            &["Jakub Wrzesniowski"],
        ),
        (
            "Meeting mit Jakub Wrzesniowski.",
            "Das ist Jakob Reschnewskys Büro.",
            &["Jakub Wrzesniowski"],
        ),
        (PIECE, "Das ist Frau Zwetkowas Büro.", &["Cvetkova"]),
    ]);
}

#[test]
fn another_form_of_a_compound_noun_is_no_misheard_name() {
    hold(&[
        (
            "Die Lieferantenrechnung liegt bei.",
            "Bitte prüf die Lieferantenrechnungen.",
            &[],
        ),
        (
            "Der Quartalsbericht kommt morgen.",
            "Schick mir den Quartalsberichts Entwurf.",
            &[],
        ),
        (
            "Die Projektbesprechung ist verschoben.",
            "Die Projektbesprechungen sind verschoben.",
            &[],
        ),
        (
            "Die Lieferantenrechnungen liegen bei.",
            "Bitte prüf die Lieferantenrechnung.",
            &[],
        ),
    ]);
}

#[test]
fn another_case_of_a_cyrillic_word_is_no_misheard_name() {
    hold(&[
        ("Встреча с Ивановым завтра.", "позвони иванова", &[]),
        ("Встреча с Ивановым завтра.", "встреча с ивановой", &[]),
        // A name misheard in a letter is still set right.
        (
            "Письмо от Соколовой пришло.",
            "позвони сокаловой завтра",
            &["Соколовой"],
        ),
    ]);
}

#[test]
fn a_greek_word_at_the_start_of_a_sentence_is_no_name() {
    hold(&[
        ("Σήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        ("Αύριο. Σήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        // A name inside the sentence still goes.
        ("Σήμερα η Μαρία έρχεται.", "η μαρίια ήρθε", &["Μαρία"]),
    ]);
}

#[test]
fn the_whole_name_needs_its_first_name_heard() {
    hold(&[
        (
            "Brief an Siobhán O'Connell.",
            "Brief an O'Conel.",
            &["O'Connell"],
        ),
        (
            "Termin mit Ludmila Cvetkova.",
            "Termin mit Zwetkowa.",
            &["Cvetkova"],
        ),
    ]);
}

// Round eight: a first name heard as two words, a word and an initial or
// a short second word, still carries the whole name.

#[test]
fn a_first_name_heard_as_two_words_carries_the_whole_name() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto Kar Slabinger an.",
            &["Ottokar Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "bitte ruf otto kar slabinger an",
            &["Ottokar Zlabinger"],
        ),
    ]);
}

#[test]
fn a_neighbour_word_is_no_first_name_but_a_second_word_near_it_is() {
    hold(&[
        // Round ten: "Karl", a name of its own, is protected no more;
        // "Otto Karl" is near "Ottokar" (rounds eight and nine sent
        // "Zlabinger" alone).
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto Karl Slabinger an.",
            &["Ottokar Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "bitte ruf otto karl slabinger an",
            &["Ottokar Zlabinger"],
        ),
        // A neighbour word before the surname is no first name still.
        (
            "Brief an Siobhán O'Connell.",
            "Brief an O'Conel.",
            &["O'Connell"],
        ),
        (
            "Brief an Siobhán O'Connell.",
            "brief an o'conel",
            &["O'Connell"],
        ),
    ]);
}

#[test]
fn a_word_too_long_to_be_a_name_is_not_looked_into() {
    // A name of the longest length still goes; one letter more, and the
    // word is no name, but the name beside it still goes.
    let longest = format!(
        "Zl{}",
        "abinger".repeat(9).chars().take(62).collect::<String>()
    );
    assert_eq!(longest.chars().count(), 64);
    assert_eq!(
        from_context(
            &[&format!("Rückruf an {longest}.")],
            &[&longest.replacen("Zl", "sl", 1)],
            &[]
        ),
        names(&[&longest])
    );
    let longer = format!("{longest}x");
    assert_eq!(
        from_context(
            &[&format!("Rückruf an {longer}.")],
            &[&longer.replacen("Zl", "sl", 1)],
            &[]
        ),
        none()
    );
    let data = format!("X{}", "q".repeat(200_000));
    let (went, comparisons) = from_context_counted(
        &[&format!("Anhang: {data} Rückruf an Zlabinger.")],
        &["ruf herrn slabinger an"],
        &[],
    );
    assert_eq!(went, names(&["Zlabinger"]));
    assert!(comparisons < 10_000, "{comparisons}");
}

mod common_words;
mod initial_of_first_name;
mod probe_400;
mod round_nine;
mod round_ten;
mod surname_first;
mod two_persons;
