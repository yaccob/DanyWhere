//! Rule 9 of [`super::check`]: an answer that is a fragment of the request
//! in the place of a text, a tag of its form or a lone name for a stretch
//! of text. What counts as one, and what somebody may have dictated, says
//! the rule in the parent's list.

use super::{is_a_path_of, is_request_name, normalized, path_lines, Given, SOURCE_WORDS};
use crate::llm_request::names;

/// The names a model gives a stretch of the text, the request's own and
/// others (rule 9). None names what a text may hold (a name, a number, an
/// id), since a prompt may put a placeholder in its place.
const STRETCH_NAMES: [&str; 13] = [
    "text",
    "transcript",
    "transcription",
    "section",
    "sections",
    "part",
    "parts",
    "piece",
    "pieces",
    "paragraph",
    "paragraphs",
    "segment",
    "segments",
];

/// The names of the request's sections (`llm_request::names`).
const SECTION_NAMES: [&str; 7] = [
    names::INSTRUCTIONS,
    names::KNOWN_TERMS,
    names::EARLIER_DICTATIONS,
    names::SPOKEN_INSTRUCTION,
    names::TEXT,
    names::CONTEXT,
    names::LAST_TEXT,
];

/// The roles a section of the request has (`llm_request`).
const SECTION_ROLES: [&str; 4] = ["instruction", "command", "reference", "text"];

/// The kinds a part of the request's text has (`llm_request::PartKind`).
const PART_KINDS: [&str; 2] = ["spoken", "selected"];

/// What the slash, the colon and the braces are called when somebody
/// dictates them, or what the word holds whatever its ending, in lower case
/// (rule 9), in the app's languages. A language or a word that is
/// missing here costs little: a dictated placeholder still goes in wherever
/// its name was heard as it is written.
const SIGN_WORDS: [&[&str]; 27] = [
    &["slash", "colon", "brace", "bracket"],
    &["schrägstrich", "doppelpunkt", "klammer"],
    &[
        "barre oblique",
        "deux points",
        "deux-points",
        "accolade",
        "crochet",
    ],
    &["barra", "dos puntos", "llave", "corchete"],
    &["due punti", "graffa", "graffe"],
    &["dois pontos", "chave", "colchete"],
    &["dos punts", "claudàtor"],
    &["schuine streep", "dubbele punt", "haakje"],
    &["skråstreg", "kolon", "klamme"],
    &["snedstreck", "måsvinge"],
    &["ukośnik", "dwukropek", "nawias", "klamr"],
    &["lomítk", "dvojtečk", "závork"],
    &["poševnic", "dvopičj", "oklepaj"],
    &["perjel", "kettőspont", "zárójel"],
    &["eğik çizgi", "iki nokta", "parantez"],
    &["garis miring", "titik dua", "kurung"],
    &["gạch chéo", "hai chấm", "ngoặc"],
    &["слэш", "слеш", "косая черта", "двоеточи", "скобк"],
    &["коса риска", "двокрапк", "дужк"],
    &["наклонена черта", "скоба", "скоби"],
    &["スラッシュ", "コロン", "括弧", "かっこ"],
    &["슬래시", "콜론", "괄호"],
    &["斜杠", "斜线", "冒号", "括号"],
    &["斜線", "冒號", "括號"],
    &["स्लैश", "स्ल्यास", "कोलन", "कोष्ठक"],
    &["شرطة مائلة", "نقطتان", "نقطتين", "قوس"],
    &["לוכסן", "סלאש", "נקודתיים", "סוגר"],
];

/// Whether `reply` is a fragment of the request (rule 9).
pub(super) fn is_a_fragment(reply: &str, given: &Given) -> bool {
    holds_a_tag_of_the_request(reply, given) || is_a_lone_stretch_name(reply, given)
}

/// Whether `name` is one of [`STRETCH_NAMES`], in any case.
fn is_stretch_name(name: &str) -> bool {
    STRETCH_NAMES
        .iter()
        .any(|stretch| stretch.eq_ignore_ascii_case(name))
}

/// Rule 9: `reply` is, as a whole or paragraph by paragraph, a lone name
/// for a stretch of text as a placeholder, a symbol or a path, and nothing
/// says that somebody dictated or asked for one.
fn is_a_lone_stretch_name(reply: &str, given: &Given) -> bool {
    if given.instructed || given.source_words < SOURCE_WORDS {
        return false;
    }
    let names: Option<Vec<Vec<&str>>> = path_lines(reply).map(lone_stretch_names).collect();
    names.is_some_and(|names| {
        let said = |name: &&str| given.has_phrase(&normalized(name));
        !names.iter().flatten().all(said) && !says_a_sign(given)
    })
}

/// The names in `line` where it is "{name}", ":name" or a path with such a
/// name ([`STRETCH_NAMES`]) and nothing else: one, or each of the path's.
fn lone_stretch_names(line: &str) -> Option<Vec<&str>> {
    let in_braces = line
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .map(str::trim);
    if let Some(name) = in_braces.or_else(|| line.strip_prefix(':')) {
        return is_stretch_name(name).then(|| vec![name]);
    }
    let is_name = |step: &str| is_request_name(step) || is_stretch_name(step);
    if !is_a_path_of(line, is_name) {
        return None;
    }
    let names: Vec<&str> = line.split('/').filter(|step| is_name(step)).collect();
    names
        .iter()
        .any(|name| is_stretch_name(name))
        .then_some(names)
}

/// Rule 9: `reply` holds a tag of the request's form, with the attributes
/// and values the request gives it, and not each of them is a word of what
/// the model was given (the id and the number aside).
fn holds_a_tag_of_the_request(reply: &str, given: &Given) -> bool {
    let said = |words: &[&str]| words.iter().all(|word| given.has_phrase(&normalized(word)));
    let reply = reply.to_lowercase();
    let section = |tag: &Attributes<'_>| {
        let (Some(id), Some(name), Some(role)) = (tag.get("id"), tag.get("name"), tag.get("role"))
        else {
            return false;
        };
        crate::llm_request::is_id(id)
            && SECTION_NAMES.contains(name)
            && SECTION_ROLES.contains(role)
            && !said(&["section", "id", "name", name, "role", role])
    };
    let part = |tag: &Attributes<'_>| {
        let (Some(number), Some(kind)) = (tag.get("number"), tag.get("kind")) else {
            return false;
        };
        number.parse::<usize>().is_ok()
            && PART_KINDS.contains(kind)
            && !said(&["part", "number", "kind", kind])
    };
    tags(&reply, "section").any(|tag| section(&tag)) || tags(&reply, "part").any(|tag| part(&tag))
}

/// A tag's attributes by their names.
type Attributes<'a> = std::collections::HashMap<&'a str, &'a str>;

/// Every place in `text` where the word `name` stands before attributes,
/// whatever is in front of it, since a tag may have lost its "<".
fn tags<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = Attributes<'a>> {
    text.match_indices(name).filter_map(move |(at, _)| {
        let in_a_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
        let rest = &text[at + name.len()..];
        let whole = !text[..at].ends_with(in_a_word) && rest.starts_with(char::is_whitespace);
        whole.then(|| attributes(rest))
    })
}

/// The attributes `text` begins with, up to what is none: a name, "=" and
/// a value, in quotes or up to a blank or a ">".
fn attributes(text: &str) -> Attributes<'_> {
    let mut found = Attributes::new();
    let mut rest = text.trim_start();
    loop {
        let end = rest
            .find(|c: char| !c.is_ascii_lowercase())
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        let Some(after) = after.trim_start().strip_prefix('=').map(str::trim_start) else {
            return found;
        };
        let quoted = ['"', '\'']
            .iter()
            .find_map(|quote| after.strip_prefix(*quote)?.split_once(*quote));
        let (value, after) = quoted.unwrap_or_else(|| {
            let end = after
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(after.len());
            after.split_at(end)
        });
        found.insert(name, value);
        rest = after.trim_start();
    }
}

/// Whether what was given says a slash, a colon or a brace
/// ([`SIGN_WORDS`]), or has one at a word's beginning ("/abschnitt"; not
/// "und/oder" or an address).
fn says_a_sign(given: &Given) -> bool {
    given.raw.iter().any(|text| {
        SIGN_WORDS
            .iter()
            .copied()
            .flatten()
            .any(|sign| text.contains(sign))
            || text.match_indices(['/', ':', '{']).any(|(at, _)| {
                text[at + 1..].starts_with(char::is_alphabetic)
                    && !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '/')
            })
    })
}

#[cfg(test)]
mod tests;
