//! The lists of common words are read at run time through the source the
//! program hands over (the user, 2026-12-19, question 554), never compiled
//! into the program. Every name and word here is invented.

use super::*;
use std::collections::HashMap;

/// A source of lists in memory: each language's text, or why it can't be
/// read.
struct Lists(HashMap<&'static str, Result<String, String>>);

impl Lists {
    fn of(lists: &[(&'static str, Result<&str, &str>)]) -> Self {
        Self(
            lists
                .iter()
                .map(|(language, list)| {
                    (*language, list.map(str::to_string).map_err(str::to_string))
                })
                .collect(),
        )
    }
}

impl CommonWordsSource for Lists {
    fn languages(&self) -> Result<Vec<String>, String> {
        let mut languages: Vec<String> = self.0.keys().map(|one| one.to_string()).collect();
        languages.sort();
        Ok(languages)
    }

    fn read(&self, language: &str) -> Result<String, String> {
        self.0
            .get(language)
            .cloned()
            .unwrap_or_else(|| Ok(String::new()))
    }
}

const PIECE: &str = "Die Freigabe kommt von Zorblatt aus dem Einkauf.";
const HEARD: &str = "bitte ruf zorblad morgen an";

fn key(word: &str) -> String {
    letters::key(word, Fold::Plain).expect("a key")
}

#[test]
fn a_word_of_the_lists_handed_over_counts_as_common() {
    let other = Lists::of(&[("en", Ok("the\nmeeting\n"))]);
    assert_eq!(
        from_context_reading(&other, &[PIECE], &[HEARD], &[]),
        names(&["Zorblatt"]),
        "where no list holds it the made-up word is a name"
    );
    let with = Lists::of(&[("de", Ok("und\nZorblatt\nder\n"))]);
    assert_eq!(
        from_context_reading(&with, &[PIECE], &[HEARD], &[]),
        none(),
        "a common word of the list handed over never goes as a name"
    );
    let (words, lines) = Words::read(&with);
    assert!(words.common(&key("Zorblatt")));
    assert!(!words.common(&key("Vertrag")), "only what the source read");
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn a_list_that_cant_be_read_leaves_its_language_without_one_and_says_so_once() {
    let source = Lists::of(&[
        ("de", Err("common-words/de.txt: No such file or directory")),
        ("en", Ok("the\nmeeting\n")),
    ]);
    let (words, lines) = Words::read(&source);
    assert_eq!(
        lines,
        vec![
            "The common words of de couldn't be read (common-words/de.txt: No such file or directory): that language has no list"
                .to_string()
        ]
    );
    assert!(words.common(&key("meeting")), "the other lists are read");
    // A word only German's list would hold is no common word now: the
    // choice goes on as for a language without a list.
    let german = Lists::of(&[("de", Ok("Vertrag\n")), ("en", Ok("the\nmeeting\n"))]);
    assert!(Words::read(&german).0.common(&key("Vertrag")));
    assert!(!words.common(&key("Vertrag")));
    assert_eq!(
        from_context_reading(&source, &[PIECE], &[HEARD], &[]),
        names(&["Zorblatt"])
    );
}

#[test]
fn without_a_source_there_is_no_list_and_one_line_says_so() {
    let (words, lines) = Words::read(&NoSource);
    assert!(!words.common(&key("Vertrag")));
    assert!(!words.common(&key("the")));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("no folder of common words was handed over"));
}

/// A source without a folder.
struct NoFolder;

impl CommonWordsSource for NoFolder {
    fn languages(&self) -> Result<Vec<String>, String> {
        Err("common-words: No such file or directory".to_string())
    }

    fn read(&self, _language: &str) -> Result<String, String> {
        panic!("a source without languages is asked for none")
    }
}

#[test]
fn a_folder_that_is_missing_gives_no_list_and_one_line_that_names_it() {
    let (words, lines) = Words::read(&NoFolder);
    assert!(!words.common(&key("Vertrag")));
    assert_eq!(
        lines,
        vec![
            "No list of common words could be read (common-words: No such file or directory): no names of the collected context go along as known terms"
                .to_string()
        ]
    );
    assert_eq!(
        from_context_reading(&NoFolder, &[PIECE], &[HEARD], &[]),
        none(),
        "without any list no name of the pieces goes"
    );
}

#[test]
fn a_folder_whose_every_list_cant_be_read_gives_none_and_one_line() {
    let source = Lists::of(&[
        ("de", Err("common-words/de.txt: Permission denied")),
        ("en", Err("common-words/en.txt: Permission denied")),
    ]);
    let (words, lines) = Words::read(&source);
    assert!(!words.any());
    assert_eq!(
        lines,
        vec![
            "No list of common words could be read (none of the 2 lists in its folder): no names of the collected context go along as known terms"
                .to_string()
        ]
    );
    assert_eq!(
        from_context_reading(&source, &[PIECE], &[HEARD], &[]),
        none()
    );
    let empty = Lists::of(&[]);
    assert!(!Words::read(&empty).0.any());
    assert_eq!(
        from_context_reading(&empty, &[PIECE], &[HEARD], &[]),
        none()
    );
}

/// A folder that a test takes away and puts back.
struct Comes(
    std::sync::atomic::AtomicBool,
    std::sync::atomic::AtomicUsize,
);

impl CommonWordsSource for Comes {
    fn languages(&self) -> Result<Vec<String>, String> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.0.load(std::sync::atomic::Ordering::Relaxed) {
            Ok(vec!["de".to_string()])
        } else {
            Err("common-words: No such file or directory".to_string())
        }
    }

    fn read(&self, _language: &str) -> Result<String, String> {
        Ok("Vertrag\n".to_string())
    }
}

#[test]
fn a_folder_that_comes_later_counts_without_a_restart_and_is_then_kept() {
    let kept = KeptWords::new();
    let folder = Comes(Default::default(), Default::default());
    assert!(!kept.get(&folder).any(), "no folder yet");
    assert!(!kept.get(&folder).any(), "still none, asked again");
    assert!(!kept.is_read());
    folder.0.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(kept.get(&folder).common(&key("Vertrag")), "the folder came");
    assert!(kept.is_read());
    let asked = folder.1.load(std::sync::atomic::Ordering::Relaxed);
    folder.0.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(kept.get(&folder).common(&key("Vertrag")), "kept once read");
    assert_eq!(
        folder.1.load(std::sync::atomic::Ordering::Relaxed),
        asked,
        "lists once read are never read again"
    );
}

#[test]
fn only_the_languages_the_source_has_are_read_and_nothing_is_said_of_the_others() {
    // German and English only, as a later word may narrow them to: the
    // other files gone, nothing else changed.
    let source = Lists::of(&[("de", Ok("Vertrag\n")), ("en", Ok("meeting\n"))]);
    let (words, lines) = Words::read(&source);
    assert!(lines.is_empty(), "{lines:?}");
    assert!(words.common(&key("Vertrag")));
    assert!(words.common(&key("meeting")));
}

#[test]
fn a_test_build_reads_the_source_tree_s_lists_for_every_language() {
    for language in COMMON_WORD_LANGUAGES {
        let list = SourceTreeWords
            .read(language)
            .expect("the source tree's list");
        assert!(list.lines().count() >= 3_000, "{language}");
    }
    let (words, lines) = Words::read(&SourceTreeWords);
    assert!(lines.is_empty(), "{lines:?}");
    assert!(words.common(&key("Vertrag")));
    assert!(words.common(&key("meeting")));
}
