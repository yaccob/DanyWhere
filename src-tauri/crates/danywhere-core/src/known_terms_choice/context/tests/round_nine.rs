//! Round nine: the probes of the reading of rounds seven and eight, each
//! as it came, then what the round asked beside them.

use super::*;

/// (in the context, heard): two different names that people have, the
/// heard one heard rightly. Round six left each alone, round seven sent
/// the context's name for it, round nine left each alone again, and round
/// ten sends it.
const DIFFERENT_NAMES_SPELLED_ALIKE: &[(&str, &str)] = &[
    // tz = z
    ("Lentz", "Lenz"),
    ("Kuntz", "Kunz"),
    ("Scholtz", "Scholz"),
    ("Mertz", "Merz"),
    ("Hintz", "Hinz"),
    ("Lorentz", "Lorenz"),
    // ck = k, c = k
    ("Frederick", "Frederik"),
    ("Erika", "Erica"),
    ("Konrad", "Conrad"),
    ("Karsten", "Carsten"),
    // v = w
    ("Nowak", "Novak"),
    ("Novák", "Nowak"),
    ("Kowalski", "Kovalski"),
    ("Pavel", "Pawel"),
    // y = i
    ("Mayr", "Mair"),
    ("Krystyna", "Kristina"),
    ("Martyna", "Martina"),
    ("Sylvia", "Silvia"),
    ("Rybak", "Ribak"),
    // ei = ai = ey = ay
    ("Aichinger", "Eichinger"),
    ("Haider", "Heider"),
    ("Staiger", "Steiger"),
    ("Waibel", "Weibel"),
    ("Baier", "Beyer"),
    ("Aileen", "Eileen"),
    // ue = u, ae = e, oe = o
    ("Knaur", "Knauer"),
    ("Laur", "Lauer"),
    ("Rafel", "Rafael"),
    ("Gothe", "Goethe"),
    // ä = e
    ("Krämer", "Kremer"),
    ("Kästner", "Kestner"),
    ("Schärer", "Scherer"),
    ("Fässler", "Fessler"),
    ("Pätzold", "Petzold"),
    ("Häfner", "Hefner"),
];

#[test]
fn two_names_spelled_alike_are_near_again() {
    // Round nine kept them apart; since round ten nothing protects a name
    // heard, so the context's name goes for each of the 35 (the price the
    // user chose, 2026-12-19).
    let cases: Vec<(String, String, Vec<&str>)> = DIFFERENT_NAMES_SPELLED_ALIKE
        .iter()
        .map(|(context, heard)| {
            (
                format!("Kopie an Herrn {context} im Einkauf."),
                format!("Ruf Herrn {heard} morgen an."),
                vec![*context],
            )
        })
        .collect();
    assert_eq!(cases.len(), 35);
    let cases: Vec<(&str, &str, &[&str])> = cases
        .iter()
        .map(|(piece, said, went)| (piece.as_str(), said.as_str(), went.as_slice()))
        .collect();
    hold(&cases);
}

#[test]
fn probe_a_word_of_the_context_with_an_umlaut_is_no_name_for_a_name_or_word_heard_rightly() {
    hold(&[
        // A month, a trade and three nouns of the context; a surname and
        // two words of the German list heard as they are written.
        (
            "Im März kommt die Lieferung.",
            "Ruf Herrn Merz morgen an.",
            &[],
        ),
        (
            "Der Bäcker liefert um sieben.",
            "Ruf Herrn Becker morgen an.",
            &[],
        ),
        ("Der Sänger kommt morgen.", "Herr Senger kommt morgen.", &[]),
        ("Die Bänder sind da.", "Herr Bender ist da.", &[]),
        (
            "Die Lärche steht im Garten.",
            "Die Lerche singt im Garten.",
            &[],
        ),
        ("Im Lager stehen die Wälle.", "Die Welle ist kaputt.", &[]),
    ]);
}

#[test]
fn probe_a_name_spelled_the_english_way_is_set_right_as_the_german_way_is() {
    // The German way goes ("Schewtschenko", "Schimanski"); the English way
    // of the same names, each a name people have, doesn't.
    hold(&[
        (
            "Kopie an Herrn Ševčenko.",
            "Call Mr. Shevchenko tomorrow.",
            &["Ševčenko"],
        ),
        (
            "Kopie an Herrn Szymański.",
            "Call Mr. Shimanski tomorrow.",
            &["Szymański"],
        ),
        (
            "Kopie an Herrn Babić.",
            "Call Mr. Babich tomorrow.",
            &["Babić"],
        ),
        (
            "Kopie an Herrn Petrovič.",
            "Call Mr. Petrovich tomorrow.",
            &["Petrovič"],
        ),
        (
            "Kopie an Herrn Žukov.",
            "Call Mr. Zhukov tomorrow.",
            &["Žukov"],
        ),
        (
            "Kopie an Herrn Kovač.",
            "Call Mr. Kovach tomorrow.",
            &["Kovač"],
        ),
        (
            "Kopie an Herrn Kowalczuk.",
            "Call Mr. Kovalchuk tomorrow.",
            &["Kowalczuk"],
        ),
    ]);
}

#[test]
fn probe_y_with_a_mark_is_y() {
    // "y" is "i" in a spelling, but "ý" is folded to "y" only after that.
    // Round nine: "v" and "w", "y" and "i" alone are German variants of
    // one name, so "Novotny" and "Nowotni" are two names; "ý" is Czech's.
    hold(&[
        (
            "Kopie an Herrn Novotný.",
            "Ruf Herrn Nowotny an.",
            &["Novotný"],
        ),
        (
            "Kopie an Herrn Veselý.",
            "Ruf Herrn Wesely an.",
            &["Veselý"],
        ),
    ]);
}

#[test]
fn probe_a_middle_initial_is_no_part_of_the_first_name() {
    hold(&[
        // "Mark U.", "Wolf G." and "Anna B." are a first name and a middle
        // initial: round seven sent the surname alone.
        (
            "Rückruf an Markus Wozniak.",
            "Bitte ruf Mark U. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Rückruf an Wolfgang Wozniak.",
            "Bitte ruf Wolf G. Vosnyak an.",
            &["Wozniak"],
        ),
        (
            "Rückruf an Annabel Wozniak.",
            "Bitte ruf Anna B. Vosnyak an.",
            &["Wozniak"],
        ),
        // The initial begins the next sentence.
        (
            "Rückruf an Ottokar Zlabinger.",
            "Gruß an Otto. K. Slabinger ruft morgen an.",
            &["Zlabinger"],
        ),
    ]);
}

#[test]
fn probe_a_first_name_heard_as_its_two_names_carries_the_whole_name() {
    // "Otto K." and "Otto Kar" carry "Ottokar"; the split a speech model
    // really writes, two first names that exist, doesn't.
    hold(&[
        (
            "Rückruf an Hansjörg Zlabinger.",
            "Bitte ruf Hans Jörg Slabinger an.",
            &["Hansjörg Zlabinger"],
        ),
        (
            "Rückruf an Karlheinz Zlabinger.",
            "Bitte ruf Karl Heinz Slabinger an.",
            &["Karlheinz Zlabinger"],
        ),
        (
            "Rückruf an Annemarie Zlabinger.",
            "Bitte ruf Anne Marie Slabinger an.",
            &["Annemarie Zlabinger"],
        ),
        (
            "Rückruf an Maryann Zlabinger.",
            "Please call Mary Ann Slabinger.",
            &["Maryann Zlabinger"],
        ),
    ]);
}

#[test]
fn probe_a_word_of_one_letter_is_a_word() {
    // No list has a word of one letter ("a", "i", "y"), so a word and such
    // a word after it count as a name heard in two.
    hold(&[
        (
            "Meeting with Jana tomorrow.",
            "Please send Jan a copy.",
            &[],
        ),
        ("Meeting with Adda tomorrow.", "Please add a line.", &[]),
        ("Spotkanie z Tomi jutro.", "Tom i Anna przyjdą jutro.", &[]),
        ("Möte med Kari imorgon.", "Han bor kvar i Stockholm.", &[]),
        // Two people become one.
        (
            "Spotkanie z Emilia Wozniak.",
            "Emil i Vosnyak przyjdą jutro.",
            &["Wozniak"],
        ),
        (
            "Reunión con Anaïs Wozniak.",
            "Ana y Vosnyak vienen mañana.",
            &["Wozniak"],
        ),
    ]);
}

#[test]
fn probe_a_surname_heard_alone_brings_no_first_name() {
    // As "Brief an O'Conel." brings only "O'Connell": with a short first
    // name the whole name is within 0.30 of the surname alone.
    hold(&[
        (
            "Kopie an Jens Zlabinger.",
            "Slabinger kommt nicht.",
            &["Zlabinger"],
        ),
        (
            "Besprechung mit Ina Zlabinger morgen.",
            "I am in a meeting with Slabinger.",
            &["Zlabinger"],
        ),
    ]);
}

#[test]
fn probe_a_word_in_another_script_s_sentence_start_is_no_name_after_a_line_or_a_greeting() {
    hold(&[
        // Greek after a line without a full stop, a greeting, a bullet.
        ("Καλημέρα\nΣήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        ("Γεια σου Μαρία,\nΣήμερα έρχομαι.", "σήμερον", &[]),
        ("- Σήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        // Armenian ends a sentence with "։".
        ("Barev. Այսօր Մարիան գալիս է։ Վաղը Աննան կգա։", "վաղն", &[]),
    ]);
}

#[test]
fn probe_another_case_of_a_word_is_no_misheard_name_in_a_language_with_a_short_list_or_none() {
    // Each heard rightly, in another case than the piece has it.
    hold(&[
        ("Faktura została wysłana.", "wyślij fakturę jutro", &[]),
        (
            "Kokouksessa sovittiin asiasta.",
            "tulin juuri kokouksesta",
            &[],
        ),
        ("Contractul este semnat.", "trimite contractele mâine", &[]),
    ]);
}

#[test]
fn probe_a_piece_full_of_names_takes_a_bounded_time() {
    // The limit of comparisons doesn't count what is made of every name
    // before the first comparison.
    let name = |n: usize| -> String {
        let (cons, vow) = (b"bdfgklmnprstvz", b"aeiou");
        let mut x = n.wrapping_mul(2_654_435_761) | 1;
        let mut made = String::new();
        for at in 0..(3 + n % 3) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let c = cons[x % cons.len()] as char;
            made.push(if at == 0 { c.to_ascii_uppercase() } else { c });
            made.push(vow[(x / 31) % vow.len()] as char);
        }
        made
    };
    let piece = (0..MOST_PIECE_WORDS / 4)
        .map(|i| {
            format!(
                "{} {} {} {}.",
                name(4 * i),
                name(4 * i + 1),
                name(4 * i + 2),
                name(4 * i + 3)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    // As many words in pieces of prose, a name in every ninth word.
    let prose: Vec<String> = (0..50)
        .map(|piece| {
            (0..MOST_PIECE_WORDS / 50)
                .map(|word| {
                    if word % 9 == 0 {
                        name(piece * 1000 + word)
                    } else {
                        "und".to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let prose: Vec<&str> = prose.iter().map(String::as_str).collect();
    let heard = "Bitte ruf Frau Zwetkowa morgen an.";
    let fastest = |pieces: &[&str]| {
        (0..3)
            .map(|_| {
                let begun = std::time::Instant::now();
                let _ = from_context(pieces, &[heard], &[]);
                begun.elapsed()
            })
            .min()
            .unwrap_or_default()
    };
    // Optimised (CARGO_PROFILE_TEST_OPT_LEVEL=3) the piece of names took
    // 1.1 s on the machine of the reading with 300 words heard; round nine
    // counts the making of every name and word, so it ends where the
    // limit of comparisons does. The times depend on the machine and what
    // else runs on it, so this test holds the work and only prints them;
    // [`measure_the_choice_s_times`] measures them optimised.
    let (_, work) = from_context_with_work(&[&piece], &[heard], &[], &words);
    assert!(
        work.comparisons <= MOST_COMPARISONS + 9 * MOST_HEARD_WORDS,
        "{}",
        work.comparisons
    );
    let (_, of_prose) = from_context_with_work(&prose, &[heard], &[], &words);
    assert!(
        of_prose.comparisons <= MOST_COMPARISONS + 9 * MOST_HEARD_WORDS,
        "{}",
        of_prose.comparisons
    );
    println!(
        "names {:?}, prose {:?}",
        fastest(&[&piece]),
        fastest(&prose)
    );
}

#[test]
fn a_name_spelled_the_english_way_at_its_start_is_set_right_too() {
    // "w" for "v" at a word's start, where an English or Czech spelling
    // writes "v" for a Polish "w".
    hold(&[
        (
            "Copy to Marek Wozniak.",
            "tell marek vozniak that I will come",
            &["Marek Wozniak"],
        ),
        (
            "Kopie an Anna Wozniak.",
            "Ruf Herrn Vozniak an.",
            &["Wozniak"],
        ),
    ]);
}

#[test]
fn an_initial_and_other_second_words_are_no_part_of_a_first_name() {
    hold(&[
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto K. Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto B. Slabinger an.",
            &["Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Sag Otto und Slabinger Bescheid.",
            &["Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "Schreib Otto an Slabinger weiter.",
            &["Zlabinger"],
        ),
        // Never across the end of a sentence.
        (
            "Rückruf an Hansjörg Zlabinger.",
            "Gruß an Hans. Jörg Slabinger ruft an.",
            &["Zlabinger"],
        ),
        // The two words are a first name of the list only together near
        // the piece's first name: "Hans Jörg" is no "Hansjakob", though the
        // whole would be near.
        (
            "Rückruf an Hansjakob Zlabinger.",
            "Bitte ruf Hans Jörg Slabinger an.",
            &["Zlabinger"],
        ),
        // An initial written without its dot is an initial too.
        (
            "Rückruf an Ottokar Zlabinger.",
            "Bitte ruf Otto K Slabinger an.",
            &["Zlabinger"],
        ),
        // A surname has to be left after the first name for the whole;
        // the first name alone goes (round ten: "Hans Jörg" is no longer
        // kept for two names people have).
        (
            "Termin mit Hansjörg Li.",
            "Termin mit Hans Jörg.",
            &["Hansjörg"],
        ),
        // Also where neither heard word is a name or a word by itself: the
        // first name heard in two is the first name alone.
        (
            "Termin mit Norviel Zlabinger.",
            "Termin mit Norv Iel.",
            &["Norviel"],
        ),
        (
            "Termin mit Norviel Li.",
            "Termin mit Norv Iel.",
            &["Norviel"],
        ),
    ]);
}

#[test]
fn a_two_word_first_name_with_its_misheard_surname_goes_small_too() {
    hold(&[
        (
            "Rückruf an Hansjörg Zlabinger.",
            "bitte ruf hans jörg slabinger an",
            &["Hansjörg Zlabinger"],
        ),
        (
            "Rückruf an Ottokar Zlabinger.",
            "bitte ruf otto kar slabinger an",
            &["Ottokar Zlabinger"],
        ),
    ]);
}

#[test]
fn a_misheard_name_is_no_name_by_a_stem_and_an_ending() {
    hold(&[
        (
            "Gruß von Jean Mathieu.",
            "Ruf Herrn Mathiu an.",
            &["Mathieu"],
        ),
        (
            "Gruß von Frau Nakamura.",
            "Ruf Frau Nakamuren an.",
            &["Nakamura"],
        ),
        // A name heard rightly still keeps its own.
        ("Gruß von Jens.", "Ruf Herrn Jensen an.", &[]),
        ("Gruß von Hans.", "Ruf Herrn Hansen an.", &[]),
    ]);
}

#[test]
fn a_word_of_another_language_at_a_sentence_s_start_is_no_name() {
    hold(&[
        ("Astăzi plecăm la Cluj.", "astazii plecam", &[]),
        ("Huomenna on kokous.", "huomena on kokous", &[]),
        ("• Σήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        ("1. Σήμερα η Μαρία έρχεται.", "σήμερον", &[]),
        // A name of the list at a sentence's start still goes.
        (
            "Cvetkova schickt die Unterlagen.",
            "Bitte ruf Frau Zwetkowa an.",
            &["Cvetkova"],
        ),
    ]);
}

#[test]
fn the_ending_of_a_word_heard_in_another_form_counts_as_written() {
    // "Quartalsberichts" is "Quartalsbericht" with an ending, though no
    // other rule takes it for another form of the word.
    assert!(heard_in_another_form("zlabinger", "zlabingers", false));
    hold(&[("Kopie an Herrn Zlabinger.", "Das ist Zlabingers Büro.", &[])]);
}

#[test]
fn without_a_name_in_the_pieces_the_lists_are_never_asked() {
    for pieces in [&[][..], &["kein name hier, alles klein."][..]] {
        let before = lists_asked();
        assert_eq!(from_context(pieces, &["frau zwetkowa kommt"], &[]), none());
        assert_eq!(lists_asked(), before, "{pieces:?}");
    }
    let before = lists_asked();
    from_context(&[PIECE], &["frau zwetkowa kommt"], &[]);
    assert!(lists_asked() > before);
}

/// A made-up word for `n`, small, as a probe of the reading made them.
fn made_word(n: usize) -> String {
    let (cons, vow) = (b"bdfgklmnprstvz", b"aeiou");
    let mut x = n.wrapping_mul(2_654_435_761) | 1;
    let mut made = String::new();
    for _ in 0..(3 + n % 3) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        made.push(cons[x % cons.len()] as char);
        made.push(vow[(x / 31) % vow.len()] as char);
    }
    made
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// The times of the choice in the cases of the reading of rounds seven and
/// eight, the fastest of five each; run optimised:
/// `CARGO_PROFILE_TEST_OPT_LEVEL=3 cargo test -p danywhere-core --lib
/// measure_the_choice -- --ignored --nocapture`.
#[test]
#[ignore]
fn measure_the_choice_s_times() {
    let first = std::time::Instant::now();
    from_context(&[PIECE], &["frau zwetkowa kommt"], &[]);
    println!("first call: {:?}", first.elapsed());
    let prose = |pieces: usize, words: usize, ending: &str| -> Vec<String> {
        (0..pieces)
            .map(|piece| {
                (0..words)
                    .map(|word| {
                        let made = made_word(piece * 100_000 + word);
                        if word % 9 == 4 {
                            capital(&made)
                        } else {
                            format!("{made}{ending}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    };
    let small = |pieces: usize, words: usize| -> Vec<String> {
        (0..pieces)
            .map(|piece| {
                (0..words)
                    .map(|word| made_word(piece * 100_000 + word))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    };
    let heard = |words: usize, ending: &str| -> String {
        (0..words)
            .map(|word| format!("{}{ending}", made_word(7_000_000 + word)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let contacts = |pairs: usize| -> String {
        (0..pairs)
            .map(|pair| {
                format!(
                    "{} {},",
                    capital(&made_word(2 * pair)),
                    capital(&made_word(2 * pair + 1))
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let runs = |runs: usize| -> String {
        (0..runs)
            .map(|run| {
                (0..4)
                    .map(|at| capital(&made_word(4 * run + at)))
                    .collect::<Vec<_>>()
                    .join(" ")
                    + "."
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let cases: Vec<(&str, Vec<String>, String)> = vec![
        (
            "no names, 10 x 2000, 2000 heard",
            small(10, 2000),
            heard(2000, ""),
        ),
        ("1 x 300, 300 heard", prose(1, 300, ""), heard(300, "")),
        (
            "10 x 2000, 2000 heard",
            prose(10, 2000, ""),
            heard(2000, ""),
        ),
        (
            "30 x 1600, 3000 heard",
            prose(30, 1600, ""),
            heard(3000, ""),
        ),
        (
            "50 x 1000, 10000 heard",
            prose(50, 1000, ""),
            heard(10_000, ""),
        ),
        (
            "50 x 1000, 10000 heard in -en",
            prose(50, 1000, "en"),
            heard(10_000, "en"),
        ),
        (
            "contacts 500, 300 heard",
            vec![contacts(500)],
            heard(300, ""),
        ),
        (
            "contacts 2000, 300 heard",
            vec![contacts(2000)],
            heard(300, ""),
        ),
        (
            "contacts 5000, 300 heard",
            vec![contacts(5000)],
            heard(300, ""),
        ),
        (
            "contacts 25000, 300 heard",
            vec![contacts(25_000)],
            heard(300, ""),
        ),
        (
            "12500 runs of four, 300 heard",
            vec![runs(12_500)],
            heard(300, ""),
        ),
        (
            "12500 runs of four, 10000 heard",
            vec![runs(12_500)],
            heard(10_000, ""),
        ),
    ];
    for (case, pieces, heard) in &cases {
        let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
        let mut work = 0;
        let fastest = (0..5)
            .map(|_| {
                let begun = std::time::Instant::now();
                work = from_context_with_work(&pieces, &[heard], &[], &words)
                    .1
                    .comparisons;
                begun.elapsed()
            })
            .min()
            .unwrap_or_default();
        println!("{case}: {fastest:?} ({work} comparisons)");
    }
}
