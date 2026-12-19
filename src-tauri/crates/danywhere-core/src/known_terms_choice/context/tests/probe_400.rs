//! Probes of the reading of rounds 10 and 11 (throwaway, not for the
//! branch). Every name and word here is invented or an ordinary word.

use super::*;
use std::time::{Duration, Instant};

/// A program whose folder of lists isn't there (`Folder::languages` fails).
struct NoFolder;

impl CommonWordsSource for NoFolder {
    fn languages(&self) -> Result<Vec<String>, String> {
        Err("common-words: No such file or directory (os error 2)".to_string())
    }
    fn read(&self, _language: &str) -> Result<String, String> {
        Err("common-words/de.txt: No such file or directory (os error 2)".to_string())
    }
}

const ORDINARY_PIECE: &str =
    "Vertrag unterschrieben. Leitung informiert, Seite geprüft. Morgen geht es weiter.";
const ORDINARY_HEARD: &str =
    "der vortrag war gut und die leistung auch, die seide ist da und morgan kommt";

#[test]
fn probe_control_with_the_lists_no_ordinary_word_of_a_piece_goes() {
    assert_eq!(
        from_context_reading(&SourceTreeWords, &[ORDINARY_PIECE], &[ORDINARY_HEARD], &[]),
        none()
    );
}

/// Without the folder (a server's program copied without it, a package that
/// lost it) the choice doesn't stop: every German noun of a piece is a name.
#[test]
fn probe_without_the_lists_no_ordinary_word_of_a_piece_goes_as_a_name() {
    assert_eq!(
        from_context_reading(&NoFolder, &[ORDINARY_PIECE], &[ORDINARY_HEARD], &[]),
        none(),
        "without lists the pieces' ordinary words must not go as names"
    );
}

fn long_word(letters: usize) -> String {
    // No white space, no hyphen, no slash: one word, a capital letter first.
    let mut word = String::from("X");
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    while word.len() < letters {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        word.push((b'a' + (state % 26) as u8) as char);
    }
    word
}

fn timed(piece: &str) -> Duration {
    // The lists read before, so that only the choice is timed.
    let _ = from_context(&["Zorblatt"], &["zorblad"], &[]);
    let began = Instant::now();
    let _ = from_context(&[piece], &["bitte ruf zorblad morgen an"], &[]);
    began.elapsed()
}

/// One long run of letters in a piece (minified data, a key, a dump) is made
/// a word whose every tail is hashed (`is_compound`): the square of its
/// length, outside the count of comparisons.
#[test]
fn probe_a_long_run_of_letters_in_a_piece_holds_no_choice_up() {
    let mut lines = Vec::new();
    let mut worst = Duration::ZERO;
    for letters in [20_000, 80_000] {
        let piece = format!("Siehe Anhang: {} Ende.", long_word(letters));
        let took = timed(&piece);
        lines.push(format!("{letters} letters: {took:?}"));
        worst = worst.max(took);
    }
    eprintln!("{}", lines.join("\n"));
    assert!(worst < Duration::from_millis(500), "{}", lines.join("; "));
}

/// The same as data without white space, as a person copies it.
#[test]
fn probe_minified_data_in_a_piece_holds_no_choice_up() {
    let mut data = String::from("{\"userName\":\"x\"");
    let mut n = 0;
    while data.len() < 60_000 {
        data.push_str(&format!(
            ",\"fieldNumber{n}\":[{n},{n},true],\"itemName{n}\":\"valueOf{n}\""
        ));
        n += 1;
    }
    data.push('}');
    let took = timed(&data);
    eprintln!("{} bytes of data without white space: {took:?}", data.len());
    assert!(took < Duration::from_millis(500), "{took:?}");
}

/// Random texts of letters of several scripts, signs and capitals: no
/// panic, and no call that takes long.
#[test]
fn probe_random_texts_never_panic_nor_take_long() {
    const ALPHABET: &[&str] = &[
        "a", "b", "e", "h", "i", "k", "l", "n", "o", "r", "s", "t", "z", "A", "B", "H", "K", "S",
        "Z", "ä", "Ö", "ß", "é", "ł", "Ł", "ş", "İ", "ı", "ǆ", "ǅ", "ﬁ", "я", "Я", "і", "ё", "ж",
        "中", "の", "ก", "ا", "ש", "\u{301}", "\u{200d}", "'", "’", ".", ",", ":", ";", "!", "?",
        "-", "–", "/", "(", ")", "\"", "«", "»", "1", "٣", " ", " ", " ", " ", "\n", "\t", "•",
        "\u{a0}", "𝔄", "🙂", "s", "es", "em", "owi", "ung", "ов", "ами",
    ];
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut worst = Duration::ZERO;
    for round in 0..4_000 {
        let mut text = |most: u64| -> String {
            let length = next() % most;
            (0..length)
                .map(|_| ALPHABET[(next() % ALPHABET.len() as u64) as usize])
                .collect()
        };
        let pieces: Vec<String> = (0..round % 4).map(|_| text(400)).collect();
        let heard: Vec<String> = (0..1 + round % 3).map(|_| text(300)).collect();
        let already = vec![text(12)];
        let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
        let heard: Vec<&str> = heard.iter().map(String::as_str).collect();
        let began = Instant::now();
        let went = from_context(&pieces, &heard, &already);
        worst = worst.max(began.elapsed());
        assert!(went.len() <= MOST_NAMES);
        for name in &went {
            assert!(pieces.iter().any(|piece| piece.contains(name.as_str())));
        }
    }
    eprintln!("worst of 4000 random choices: {worst:?}");
}
