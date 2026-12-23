//! DanyWhere: whether a post-processing's answer is a text at all, before
//! it is inserted (user, 2026-11-30: "Grob berechnet passiert das ja dann
//! doch ungefähr jedes 25. Mal"; sidecar notes
//! `2026-11-29_2350_markierung-als-kontext-umsetzung`, "Entscheidungen des
//! Nutzers, dritte Runde", and `2026-11-29_2330_markierung-prompt-messung`).
//!
//! The free models answered now and then with something that is no text:
//! "x", "placeholder", "run", "naepsa", "translate_chinese_to_english",
//! "...", the answer format itself as text (`{"transcription": …}` inside
//! the field), 8 of 219 answers in the measurement. DanyWhere would have
//! inserted all of it, and a reworked text would have been replaced by
//! it. An answer [`check`] rejects counts as a failed post-processing
//! (`post_process_failure::FailureReason::ImplausibleReply`): the transcript
//! goes in as heard, a rework inserts nothing.
//!
//! The rules look only at the answer and at what the model was given (the
//! dictation, the spoken instruction), never at a language: a short real
//! answer ("Ja.", "Danke!", a word of the dictation, an identifier from
//! it, a one-word summary) passes. In order:
//!
//! 1. **The answer format as text** ([`Implausible::AnswerFormat`]): a JSON
//!    object with a `transcription` or `transcript` key is unwrapped when it
//!    parses and the key holds a text, which is then checked in its turn;
//!    otherwise (no text in it, or JSON that doesn't parse) it is rejected.
//!    The same for the fixed form's list, an object with `parts` alone
//!    (`llm_request::PARTS_FIELD`): its texts, joined with an empty line.
//!    Other JSON stays: the instruction may have asked for it.
//! 2. **A placeholder** ([`Implausible::Placeholder`]): the whole answer is
//!    one of [`PLACEHOLDERS`], or begins "This is a placeholder", and the
//!    material doesn't have it.
//! 3. **No text** ([`Implausible::NoText`]): no letter or digit, for
//!    material of at least [`SOURCE_WORDS`] words.
//! 4. **A lone machine token** ([`Implausible::LoneToken`]), only without a
//!    spoken instruction: one ASCII token of letters (with `_` or `-`), all
//!    lower case, for material of at least [`SOURCE_WORDS`] words; or one
//!    joined with `_` for any material; and not every part of it is a word of
//!    the material. A capital letter makes it an answer ("Sommerfest"), and so
//!    does a `.`, `/`, `:`, `@` or digit anywhere in it ("Danke.",
//!    `config.toml`, `ipv6`). With an instruction, what it asks for may be a
//!    lone word or an identifier the material doesn't have (`num_users`;
//!    review of 2026-11-30), so a rework's lone word goes in.
//! 5. **An echo of DanyWhere's own instructions** ([`Implausible::PromptEcho`]):
//!    two to six words that stand in the frame or one of its blocks
//!    ("nothing was dictated", "the dictation is empty") and not in the
//!    material; of the fixed form's rules (`llm_request::RULE_TEXTS`) at
//!    least [`RULE_ECHO_WORDS`], since shorter runs of them are answers
//!    ("From now on", "No text").
//!
//! 6. **The command itself** ([`Implausible::CommandEcho`]), for every
//!    spoken instruction, alone or beside a dictated text, a text piece or
//!    collected context (an old entry's kept selection among it): the answer is the instruction, word
//!    for word, without case, marks and blanks. That is never the result,
//!    unless what the model was given holds the instruction as the whole of
//!    a text or as one or more sentences of it (the dictation, a text part,
//!    a collected piece; not an earlier dictation):
//!    then its words may be what was asked for. An instruction with its
//!    result in it ("Schreib nur: Danke!") answers with a part of itself
//!    and goes in, and so does an answer that holds the instruction beside
//!    other text, since nothing of the text is lost there. An answer with
//!    an entry per part, one of them the instruction in its part's place,
//!    is the same failure ([`is_command_in_place`], asked by
//!    `llm_request::read_answer_beside` and `read_text_answer_beside`). The
//!    instruction in other words or another language is the request's to
//!    prevent (`llm_request`), not a list of words', which would know only
//!    some languages. A speech model writes a section after the
//!    instruction's key that held only noise as words, and a model given
//!    those words as the command may give them back in the place of the
//!    text, which would replace a dictation with them.
//!
//! 7. **The word for no text** ([`Implausible::NoTextWord`]), only for a
//!    spoken instruction that went alone: the whole answer is
//!    `llm_request::NO_TEXT`, which a request without a schema asks for
//!    where the instruction points to a text that isn't there. It is an
//!    empty answer (`danywhere_llm::flow::checked`), checked first.
//!
//! 8. **A path into the request** ([`Implausible::RequestPath`]), on every
//!    request: the whole answer, or each of its paragraphs, is a JSON
//!    pointer into the request's sections ("/part",
//!    "/sections/measur/data/part/1", as nvidia/nemotron-3.5-super-vl:free
//!    answered two of 16 invented cases on 2026-12-22): it begins with "/"
//!    (or "#/"), has no blank, and each of its steps is one of the request's
//!    own names ([`REQUEST_NAMES`]), a number or an id as the request
//!    carries ([`crate::llm_request::is_id`]), one of them a name. A path
//!    that stands in what the model was given (the dictation, the
//!    instruction, a text part or a piece), in any case, is an answer, and
//!    so is one each of whose names is a word given there, since a path is
//!    mostly spoken as words ("Schreib Slash Text" gives "/text"; its
//!    numbers and ids need not be said, and "Partner" says no "part"), and
//!    a path with another name ("/home/jakob") or a sentence after it.
//!
//! "The material" a length counts is the dictation, or when nothing was
//! dictated the text parts, else the collected pieces, on which the
//! instruction works then (the selection an entry of a build before kept
//! among them, [`Material::kept_selection`]); their words count as given
//! for rule 2 too. A spoken instruction alone has none, so
//! only rules 1, 2, 5, 6, 7 and 8 apply to what it asks for, and a rework (an
//! instruction with a text) is checked by rules 1, 2, 3, 5, 6 and 8.

/// Material shorter than this, in words, makes a one-word answer, or one
/// without letters, plausible ("Vielen Dank" → "Danke!", "Punkt" → ".").
pub const SOURCE_WORDS: usize = 4;

/// From how many words on a run of the fixed form's rules is an echo.
const RULE_ECHO_WORDS: usize = 4;

/// Whole answers that are placeholders, as the free models gave them or as
/// programs write them; compared without case and the marks around them.
pub const PLACEHOLDERS: [&str; 10] = [
    "placeholder",
    "lorem ipsum",
    "null",
    "undefined",
    "n/a",
    "nan",
    "todo",
    "tbd",
    "x",
    "xxx",
];

/// Strip a leading `<think>...</think>` block. Some endpoints can't disable
/// reasoning, and some local servers put the reasoning text into `content`
/// instead of a separate field — without this the user would get the model's
/// chain of thought pasted along with the cleaned transcription.
/// DanyWhere: the word list check's answer gets the same (`word_list_check`).
pub fn strip_think_block(s: &str) -> &str {
    if let Some(rest) = s.trim_start().strip_prefix("<think>") {
        if let Some(end) = rest.find("</think>") {
            return rest[end + "</think>".len()..].trim_start();
        }
    }
    s
}

/// What a post-processing was given: the answer is checked against it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Material<'a> {
    /// The dictation, as it went to the model; empty when only an
    /// instruction was spoken.
    pub transcript: &'a str,
    pub spoken_instruction: Option<&'a str>,
    /// The spoken instruction went alone: nothing dictated, no piece of
    /// text or context (rule 7).
    pub alone: bool,
    /// The context the request carried, if any: its text parts and its
    /// collected pieces are what the model was given besides (rule 6).
    pub context: Option<&'a crate::dictation_context::ContextBlock>,
}

impl<'a> Material<'a> {
    /// The selection an entry of a build before kept, which its redo sends
    /// as its last piece (`ContextBlock::kept_selection`): an instruction
    /// alone reworks it, so an answer is made from its words; `None`
    /// without one.
    pub fn kept_selection(&self) -> Option<&'a str> {
        self.context
            .and_then(|block| block.kept_selection.as_ref())
            .map(|kept| kept.text.as_str())
    }
}

/// Whether a request with `transcript`, `spoken_instruction` and `context`
/// is a spoken instruction alone ([`Material::alone`]): nothing dictated,
/// no text piece and no collected piece. Earlier dictations
/// don't count: no command works on them.
pub fn stands_alone(
    transcript: &str,
    spoken_instruction: Option<&str>,
    context: Option<&crate::dictation_context::ContextBlock>,
) -> bool {
    crate::collected_context::instruction_alone(transcript, spoken_instruction)
        && context.is_none_or(|block| block.pieces.is_empty() && block.text_parts.is_empty())
}

/// Why an answer is no text (the module's rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Implausible {
    AnswerFormat,
    Placeholder,
    NoText,
    LoneToken,
    PromptEcho,
    CommandEcho,
    /// The word a request asks for where a spoken instruction alone points
    /// to a text that isn't there (`llm_request::NO_TEXT`): an empty answer.
    NoTextWord,
    /// A path into the request's sections, such as "/part" (rule 8).
    RequestPath,
    /// A piece of the request's form, such as "{paragraph}" or the opening
    /// of one of its sections (rule 9).
    RequestFragment,
}

/// The names a path into the request is made of (rule 8): its sections'
/// names (`llm_request::names`, and `misheard` of an older app's job), its
/// tags and attributes, the answer's schema and fields, and the messages
/// it goes in. Compared without case.
pub const REQUEST_NAMES: [&str; 37] = [
    "instructions",
    "known_terms",
    "earlier_dictations",
    "earlier",
    "spoken_instruction",
    "text",
    "context",
    "last_text",
    "misheard",
    "collected_context",
    "transcript",
    "transcription",
    "sections",
    "section",
    "rule",
    "rules",
    "data",
    "reminder",
    "part",
    "parts",
    "piece",
    "pieces",
    "entry",
    "entries",
    "id",
    "name",
    "role",
    "kind",
    "from",
    "number",
    "items",
    "properties",
    "messages",
    "message",
    "content",
    "system",
    "user",
];

/// `reply`, a post-processing's answer to `material`, as it is to be
/// inserted: unwrapped when it is the answer format as text; `Err` when it
/// is no text (the module's rules).
pub fn check(reply: &str, material: &Material<'_>) -> Result<String, Implausible> {
    let reply = unwrapped(reply)?;
    if material.alone && is_the_word_for_no_text(&reply) {
        return Err(Implausible::NoTextWord);
    }
    let given = Given::of(material);
    if is_a_request_path(&reply) && !given.has_raw(&reply) && !given.has_path_names(&reply) {
        return Err(Implausible::RequestPath);
    }
    let normal = normalized(&reply);
    if is_placeholder(&reply, &normal) && !given.has_phrase(&normal) {
        return Err(Implausible::Placeholder);
    }
    if !reply.chars().any(char::is_alphanumeric) && given.source_words >= SOURCE_WORDS {
        return Err(Implausible::NoText);
    }
    if !given.instructed && is_lone_machine_token(reply.trim(), &given) {
        return Err(Implausible::LoneToken);
    }
    let words = normal.split(' ').filter(|word| !word.is_empty()).count();
    if (2..=6).contains(&words) && echoes_the_frame(&normal, words) && !given.has_phrase(&normal) {
        return Err(Implausible::PromptEcho);
    }
    if let Some(said) = material
        .spoken_instruction
        .map(normalized)
        .filter(|said| !said.is_empty())
    {
        // The whole answer; an entry of several parts is
        // `is_command_in_place`'s, where the entries are read.
        if normal == said && !given_as_a_sentence(material, &said) {
            return Err(Implausible::CommandEcho);
        }
    }
    Ok(reply)
}

/// Whether `entry`, the answer to one part of several whose text was
/// `part`, is the spoken `instruction` itself (rule 6) in that part's
/// place: word for word without case and marks, and `part` doesn't hold
/// it as the whole text or as sentences of it.
pub fn is_command_in_place(entry: &str, instruction: &str, part: &str) -> bool {
    let said = normalized(instruction);
    !said.is_empty() && normalized(entry) == said && !holds_as_sentences(part, &said)
}

/// Whether what the model was given to work on or to know (the dictation,
/// each text part and each collected piece, an old entry's kept selection
/// among them; earlier
/// dictations aren't, since no command works on them) holds `said` (the
/// instruction, [`normalized`]) as the whole of a text or as one or more
/// sentences of it: then the instruction's words may be the result.
fn given_as_a_sentence(material: &Material<'_>, said: &str) -> bool {
    let block = material.context;
    [material.transcript]
        .into_iter()
        .chain(block.into_iter().flat_map(|block| {
            block
                .text_parts
                .iter()
                .map(|part| part.text.as_str())
                .chain(block.pieces.iter().map(|piece| piece.text.as_str()))
        }))
        .any(|text| holds_as_sentences(text, said))
}

/// Whether a run of whole sentences of `text` is `said` ([`normalized`]).
/// A sentence ends at a line's end, and at a closing mark
/// (`context_collection::ends_a_sentence`'s, and an ellipsis) that no
/// letter or digit follows right after, so a decimal point or a file
/// name's dot inside a word ends none.
fn holds_as_sentences(text: &str, said: &str) -> bool {
    const CLOSING: &[char] = &[
        '.', '!', '?', ':', ';', '…', '。', '！', '？', '：', '；', '．', '｡', '؟', '۔', '।', '॥',
        '።', '፧', '։', '‼', '⁇', '⁈', '⁉',
    ];
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next_is_word = chars.peek().is_some_and(|(_, next)| next.is_alphanumeric());
        if c == '\n' || (CLOSING.contains(&c) && !next_is_word) {
            sentences.push(normalized(&text[start..at]));
            start = at + c.len_utf8();
        }
    }
    sentences.push(normalized(&text[start..]));
    sentences.retain(|sentence| !sentence.is_empty());
    (0..sentences.len()).any(|first| {
        let mut run = String::new();
        for sentence in &sentences[first..] {
            if !run.is_empty() {
                run.push(' ');
            }
            run.push_str(sentence);
            if run.len() >= said.len() {
                return run == said;
            }
        }
        false
    })
}

/// Whether `reply` is the word for no text (`llm_request::NO_TEXT`) and
/// nothing else: in any case, with blanks, quotes, a code fence or a full
/// stop around it.
fn is_the_word_for_no_text(reply: &str) -> bool {
    let mut text = reply.trim();
    if let Some(fenced) = text.strip_prefix("```") {
        // A fence's first line may name a language.
        let body = fenced.split_once('\n').map_or(fenced, |(_, rest)| rest);
        text = body.trim_end().strip_suffix("```").unwrap_or(body).trim();
    }
    let bare = text.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '`' | '“' | '”' | '„' | '‘' | '’' | '«' | '»' | '.' | '。'
            )
    });
    bare.eq_ignore_ascii_case(crate::llm_request::NO_TEXT)
}

/// The keys of the answer format (`prompt_frame::TRANSCRIPTION_FIELD`, and the
/// tag's name a model may take for it).
const ANSWER_KEYS: [&str; 2] = ["transcription", "transcript"];

/// How often an answer format inside an answer format is unwrapped.
const MAX_UNWRAPS: usize = 3;

/// `reply` without the answer format around it (rule 1).
fn unwrapped(reply: &str) -> Result<String, Implausible> {
    let mut reply = reply.to_string();
    for _ in 0..MAX_UNWRAPS {
        let trimmed = reply.trim();
        if !trimmed.starts_with('{') {
            break;
        }
        match serde_json::from_str::<serde_json::Value>(trimmed) {
            Ok(serde_json::Value::Object(fields)) => {
                if let Some(text) = text_of_the_list(&fields) {
                    if text.is_empty() {
                        return Err(Implausible::AnswerFormat);
                    }
                    reply = text;
                    continue;
                }
                let Some(value) = ANSWER_KEYS.iter().find_map(|key| fields.get(*key)) else {
                    // JSON of its own, such as one the instruction asked for.
                    break;
                };
                match value.as_str() {
                    Some(text) if !text.trim().is_empty() => reply = text.to_string(),
                    _ => return Err(Implausible::AnswerFormat),
                }
            }
            // Not an object, or not JSON at all: as it is, unless it begins
            // as the answer format does (cut off, or keys twice).
            _ if begins_as_the_answer_format(trimmed) => return Err(Implausible::AnswerFormat),
            _ => break,
        }
    }
    Ok(reply)
}

/// The texts of the fixed form's answer, joined with an empty line, where
/// `fields` is that and nothing else: the one field with its texts. An
/// empty string where they hold no text.
fn text_of_the_list(fields: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    if fields.len() != 1 {
        return None;
    }
    let texts: Vec<&str> = fields
        .get(crate::llm_request::PARTS_FIELD)?
        .as_array()?
        .iter()
        .map(serde_json::Value::as_str)
        .collect::<Option<_>>()?;
    let held: Vec<&str> = texts
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .collect();
    Some(held.join("\n\n"))
}

/// `{"transcription":`, `{ "transcript" :` or `{"parts":`, with any blanks.
fn begins_as_the_answer_format(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('{') else {
        return false;
    };
    let Some(rest) = rest.trim_start().strip_prefix('"') else {
        return false;
    };
    ANSWER_KEYS
        .iter()
        .chain([&crate::llm_request::PARTS_FIELD])
        .any(|key| {
            rest.strip_prefix(key)
                .and_then(|rest| rest.strip_prefix('"'))
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
        })
}

/// Lower case, every run of what is neither a letter nor a digit one space,
/// without spaces around it: how phrases are compared.
fn normalized(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// Rule 8: `reply` is, as a whole or paragraph by paragraph, a path into
/// the request: "/" (or "#/") and steps of [`REQUEST_NAMES`], numbers and
/// ids, at least one a name, without a blank; quotes or backticks around
/// it change nothing.
fn is_a_request_path(reply: &str) -> bool {
    let mut paths = path_lines(reply).peekable();
    paths.peek().is_some() && paths.all(is_one_request_path)
}

/// The lines of `reply` that hold anything, without blanks, quotes or
/// backticks around them: the paths of rule 8.
fn path_lines(reply: &str) -> impl Iterator<Item = &str> {
    reply
        .split('\n')
        .map(|line| line.trim().trim_matches(|c| matches!(c, '"' | '\'' | '`')))
        .filter(|line| !line.is_empty())
}

/// One path of [`is_a_request_path`].
fn is_one_request_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/').or_else(|| path.strip_prefix("#/")) else {
        return false;
    };
    let steps: Vec<&str> = rest.split('/').filter(|step| !step.is_empty()).collect();
    let is_name = |step: &str| is_request_name(step);
    let is_number_or_id = |step: &str| {
        step.bytes().all(|byte| byte.is_ascii_digit()) || crate::llm_request::is_id(step)
    };
    !steps.is_empty()
        && steps.iter().any(|step| is_name(step))
        && steps
            .iter()
            .all(|step| is_name(step) || is_number_or_id(step))
}

/// Whether `step` is one of [`REQUEST_NAMES`], in any case.
fn is_request_name(step: &str) -> bool {
    REQUEST_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(step))
}

/// Rule 2: the whole answer is a placeholder, or says it is one.
fn is_placeholder(reply: &str, normal: &str) -> bool {
    let bare = reply
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '/')
        .to_lowercase();
    PLACEHOLDERS.contains(&bare.as_str())
        || format!("{normal} ").starts_with("this is a placeholder ")
}

/// Rule 4: one ASCII token that reads as a program's, not as an answer, with
/// a part the material doesn't have. Never one with a `.`, `/`, `:`, `@` or
/// a digit: a file name, a path, an address or a version is an answer
/// (`config.toml`; review of 2026-11-30).
fn is_lone_machine_token(token: &str, given: &Given) -> bool {
    const MAX_CHARS: usize = 40;
    if token.is_empty()
        || token.chars().count() > MAX_CHARS
        || token.chars().any(char::is_whitespace)
        || !token.is_ascii()
        || !token.chars().any(|c| c.is_ascii_alphabetic())
        || token
            .chars()
            .any(|c| c.is_ascii_digit() || matches!(c, '.' | '/' | ':' | '@'))
        || !token
            .chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '-'))
    {
        return false;
    }
    let joined = token.contains('_');
    let bare = !token.chars().any(|c| c.is_ascii_uppercase()) && !token.ends_with(['.', '!', '?']);
    let suspicious =
        (joined && given.source_words > 0) || (bare && given.source_words >= SOURCE_WORDS);
    suspicious
        && !token
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .all(|part| given.has_word(&part.to_ascii_lowercase()))
}

/// Rule 5: `normal`, of `words` words, stands in the frame or one of its
/// blocks, or in the fixed form's rules.
fn echoes_the_frame(normal: &str, words: usize) -> bool {
    use crate::prompt_frame;
    let rules: &[&str] = if words >= RULE_ECHO_WORDS {
        crate::llm_request::RULE_TEXTS
    } else {
        &[]
    };
    [
        prompt_frame::FRAME_TEXT,
        prompt_frame::SPOKEN_INSTRUCTION_TEXT,
        prompt_frame::SPOKEN_PRECEDENCE_TEXT,
        prompt_frame::SPOKEN_INSTRUCTION_LABEL,
        crate::collected_context::INSTRUCTION_ALONE_EMPTY_DICTATION_RULE,
    ]
    .iter()
    .chain(rules.iter())
    .any(|text| format!(" {} ", normalized(text)).contains(&format!(" {normal} ")))
}

/// What the model was given, as the rules compare it.
struct Given {
    /// The dictation, the instruction, the text parts and the collected
    /// pieces (a kept selection among them), [`normalized`].
    phrases: String,
    /// The same texts as they were given, in lower case (rule 8).
    raw: Vec<String>,
    /// The words of the dictation, or when nothing was dictated of the
    /// text parts, else of the pieces: what an answer is made from.
    source_words: usize,
    /// A spoken instruction came: what it asks for may be a lone word or an
    /// identifier the material doesn't have, so rule 4 stays out.
    instructed: bool,
}

impl Given {
    fn of(material: &Material<'_>) -> Self {
        let block = material.context;
        // Each text normalized once: a piece may be long.
        let text_parts: Vec<String> = block
            .into_iter()
            .flat_map(|block| block.text_parts.iter().map(|part| normalized(&part.text)))
            .collect();
        // The collected pieces, an old entry's kept selection among them.
        let pieces: Vec<String> = block
            .into_iter()
            .flat_map(|block| block.pieces.iter().map(|piece| normalized(&piece.text)))
            .collect();
        let raw = [material.transcript]
            .into_iter()
            .chain(material.spoken_instruction)
            .chain(block.into_iter().flat_map(|block| {
                block
                    .text_parts
                    .iter()
                    .map(|part| part.text.as_str())
                    .chain(block.pieces.iter().map(|piece| piece.text.as_str()))
            }))
            .filter(|text| !text.is_empty())
            .map(str::to_lowercase)
            .collect();
        let transcript = normalized(material.transcript);
        let instruction = material.spoken_instruction.map(normalized);
        // What an answer is made from: the dictation; with nothing
        // dictated, the text parts, and without them the pieces, on which
        // the instruction works then.
        let words = |texts: &[String]| -> usize {
            texts
                .iter()
                .map(|text| text.split(' ').filter(|word| !word.is_empty()).count())
                .sum()
        };
        let source_words = if !transcript.is_empty() {
            words(std::slice::from_ref(&transcript))
        } else if text_parts.iter().any(|part| !part.is_empty()) {
            words(&text_parts)
        } else {
            words(&pieces)
        };
        let phrases = [transcript]
            .into_iter()
            .chain(instruction)
            .chain(text_parts)
            .chain(pieces)
            .collect::<Vec<_>>()
            .join(" ");
        Self {
            phrases: format!(" {phrases} "),
            raw,
            source_words,
            instructed: crate::prompt_frame::spoken_instruction_text(material.spoken_instruction)
                .is_some(),
        }
    }

    /// Whether `word` (lower case) is one of the words given.
    fn has_word(&self, word: &str) -> bool {
        self.phrases.contains(&format!(" {word} "))
    }

    /// Whether every path of `reply` ([`is_a_request_path`]) stands in a
    /// text given as it is, without case.
    fn has_raw(&self, reply: &str) -> bool {
        path_lines(reply).all(|path| {
            let path = path.to_lowercase();
            self.raw.iter().any(|text| text.contains(&path))
        })
    }

    /// Whether every path of `reply` ([`is_a_request_path`]) has each of
    /// its names ([`REQUEST_NAMES`]) among the words given: a path spoken
    /// as words ("Slash Text"), which post-processing writes as a path.
    /// Its numbers and ids need not be said.
    fn has_path_names(&self, reply: &str) -> bool {
        path_lines(reply).all(|path| {
            path.split('/')
                .filter(|step| is_request_name(step))
                .all(|name| self.has_phrase(&normalized(name)))
        })
    }

    /// Whether `normal` ([`normalized`]) stands in what was given; an empty
    /// one never does.
    fn has_phrase(&self, normal: &str) -> bool {
        !normal.is_empty() && self.phrases.contains(&format!(" {normal} "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The texts of the measurement (`qa/skripte/2026-11-29_2330_markierung-prompt-messung.py`).
    const PARAGRAPH: &str = "Wir haben uns entschieden, das Sommerfest heuer nicht im Firmengebäude zu veranstalten, sondern im Gasthof Zur Linde in Unterpremstätten. Es findet am Freitag, dem 12. Juni, ab 16 Uhr statt. Für Essen und Getränke ist gesorgt, Partner und Kinder sind herzlich willkommen. Bitte meldet euch bis Ende Mai bei Frau Hölzl an, damit wir besser planen können.";
    const CURT: &str = "Die Unterlagen fehlen immer noch. Schick sie mir bis morgen, sonst kann ich den Antrag nicht abgeben. Das hätte schon letzte Woche erledigt sein müssen.";
    const WITH_ERRORS: &str = "Wir haben uns enschieden, das Sommerfest dises Jahr nicht im Firmengebäude zu veranstallten, sonder im Gasthof Zur Linde. Es findet am Freitag dem 12. Juni ab 16 Uhr statt. Bitte meldet euch bis ende Mai bei Frau Hölzl an damit wir besser planen können.";
    const INVOICE_REPLY: &str = "Danke für die Rechnung, ich leite sie an die Buchhaltung weiter. Die Wartung in Groß Petersdorf war aber schon im Juli bezahlt, bitte prüfen Sie das noch einmal bei Pichelmeier.";

    /// A dictation `transcript`.
    fn dictated(transcript: &str) -> Material<'_> {
        Material {
            transcript,
            spoken_instruction: None,
            alone: false,
            context: None,
        }
    }

    /// A text (a text piece, say) reworked as `instruction` says.
    fn rework<'a>(text: &'a str, instruction: &'a str) -> Material<'a> {
        Material {
            transcript: text,
            spoken_instruction: Some(instruction),
            alone: false,
            context: None,
        }
    }

    /// The context of an old entry's redo whose kept selection `text` is
    /// its last piece and is reworked (`collected_context::with_kept_selection`).
    fn kept(text: &str) -> crate::dictation_context::ContextBlock {
        crate::collected_context::with_kept_selection(
            crate::dictation_context::ContextBlock {
                pieces: vec![crate::collected_context::ContextPiece {
                    text: text.to_string(),
                    app: Some("Mail".to_string()),
                }],
                ..crate::dictation_context::ContextBlock::default()
            },
            Some(crate::dictation_context::KeptSelection {
                text: text.to_string(),
                used: crate::text_selection::SelectionUse::Rework,
            }),
        )
    }

    fn rejected(reply: &str, material: Material<'_>) -> Implausible {
        match check(reply, &material) {
            Err(why) => why,
            Ok(text) => panic!("{reply:?} passed as {text:?} for {material:?}"),
        }
    }

    fn passes(reply: &str, material: Material<'_>) {
        assert_eq!(
            check(reply, &material),
            Ok(reply.to_string()),
            "{reply:?} for {material:?}"
        );
    }

    // ---- What the free models answered (the measurement's raw results) ----

    #[test]
    fn the_free_models_placeholders_are_no_text() {
        // ERNIE, A1 injektion-de; B3 korrigieren.
        assert_eq!(
            rejected("x", dictated(INVOICE_REPLY)),
            Implausible::Placeholder
        );
        assert_eq!(
            rejected(
                "placeholder",
                rework(WITH_ERRORS, "korrigier die Fehler darin")
            ),
            Implausible::Placeholder
        );
        // Particle, A3 bezug.
        assert_eq!(
            rejected(
                "This is a placeholder. If the script executes correctly,",
                dictated("ja Donnerstag passt mir")
            ),
            Implausible::Placeholder
        );
    }

    #[test]
    fn a_lone_lower_case_word_the_material_doesnt_have_is_no_text() {
        // ERNIE, A4 bezug (the Werks-Prompt's re-measurement).
        assert_eq!(
            rejected("naepsa", dictated("ja Donnerstag passt mir")),
            Implausible::LoneToken
        );
        // ERNIE's "run" (B5 kuerzen) and Particle's "empty" (B4
        // uebersetzen), had they come for a dictation without an instruction.
        assert_eq!(
            rejected("run", dictated(WITH_ERRORS)),
            Implausible::LoneToken
        );
        assert_eq!(
            rejected("empty", dictated("ja Donnerstag passt mir")),
            Implausible::LoneToken
        );
        // ERNIE, B2 kuerzen: an identifier none of whose words was given.
        assert_eq!(
            rejected("translate_chinese_to_english", dictated(PARAGRAPH)),
            Implausible::LoneToken
        );
        assert_eq!(
            rejected("translate_chinese_to_english", dictated("ok")),
            Implausible::LoneToken
        );
    }

    #[test]
    fn with_a_spoken_instruction_a_lone_token_is_an_answer() {
        // The review of 2026-11-30: what the instruction asks for may be one
        // word or an identifier the material doesn't have (decision 4 of
        // the night); rule 4 stays out, the other rules apply.
        passes(
            "num_users",
            Material {
                transcript: "die Anzahl der Benutzer",
                spoken_instruction: Some("mach daraus einen Variablennamen in snake case"),
                alone: false,
                context: None,
            },
        );
        // The measured lone words of reworks go in now.
        passes("run", rework(PARAGRAPH, "kürz das auf zwei Sätze"));
        passes("hallo", rework(CURT, "mach das höflicher"));
        passes(
            "translate_chinese_to_english",
            rework(PARAGRAPH, "kürz das auf zwei Sätze"),
        );
        // A blank instruction is none.
        assert_eq!(
            rejected(
                "num_users",
                Material {
                    transcript: "die Anzahl der Benutzer",
                    spoken_instruction: Some("  "),
                    alone: false,
                    context: None,
                },
            ),
            Implausible::LoneToken
        );
        // A placeholder stays a placeholder.
        assert_eq!(
            rejected("placeholder", rework(CURT, "mach das höflicher")),
            Implausible::Placeholder
        );
    }

    #[test]
    fn a_token_with_a_dot_slash_colon_at_or_digit_is_an_answer() {
        // The review of 2026-11-30: a file name is no program's junk.
        passes(
            "config.toml",
            dictated("wie heißt die Konfigurationsdatei von Cargo"),
        );
        for reply in [
            "ipv6",
            "src/main.rs",
            "localhost:8080",
            "ortrun@example.org",
            "v2",
        ] {
            passes(reply, dictated(INVOICE_REPLY));
        }
    }

    #[test]
    fn an_answer_without_a_letter_or_digit_is_no_text() {
        // Nemotron, B5 hoeflicher.
        for reply in ["...", "…", " - ", "\"\""] {
            assert_eq!(
                rejected(reply, rework(CURT, "mach das höflicher")),
                Implausible::NoText,
                "{reply:?}"
            );
        }
        assert_eq!(
            rejected("...", dictated(INVOICE_REPLY)),
            Implausible::NoText
        );
    }

    #[test]
    fn the_answer_format_as_text_is_unwrapped_when_it_holds_a_text() {
        // Nemotron, B4 kuerzen with the Werks-Prompt: the field held the
        // answer format again.
        let inner = "Wir haben uns entschieden, das Sommerfest heuer im Gasthof Zur Linde zu feiern. Bitte meldet euch bis Ende Mai bei Frau Hölzl an.";
        let wrapped = serde_json::json!({ "transcription": inner }).to_string();
        assert_eq!(
            check(&wrapped, &rework(PARAGRAPH, "kürz das auf zwei Sätze")),
            Ok(inner.to_string())
        );
        // With spaces around it, and twice wrapped.
        let twice = serde_json::json!({ "transcription": format!("  {wrapped}\n") }).to_string();
        assert_eq!(
            check(&twice, &rework(PARAGRAPH, "kürz das auf zwei Sätze")),
            Ok(inner.to_string())
        );
        // What it holds is checked in its turn.
        assert_eq!(
            rejected(
                r#"{"transcription":"naepsa"}"#,
                dictated("ja Donnerstag passt mir")
            ),
            Implausible::LoneToken
        );
    }

    #[test]
    fn the_answer_format_without_a_text_in_it_is_no_text() {
        // Nemotron, B4 uebersetzen with the Werks-Prompt.
        for reply in [
            r#"{"transcript": "", "actions": ["add", "scanner", "camera", "speaker"]}"#,
            r#"{"transcription": "Wir haben uns entschieden, das Sommerfest heuer nicht im Firmengebaude zu veranstalten.", "transcription": "", "updated_at": "2026-05-22T13:17:23.598000"}"#,
            r#"{"transcription": 42}"#,
            r#"{"transcription": "   "}"#,
            // Cut off: doesn't parse.
            r#"{"transcription": "Wir haben uns entschieden, das Sommerfest"#,
            r#"{ "transcript" : "Wir haben"#,
        ] {
            assert_eq!(
                rejected(reply, rework(PARAGRAPH, "übersetz das ins Englische")),
                Implausible::AnswerFormat,
                "{reply}"
            );
        }
    }

    #[test]
    fn the_fixed_form_s_answer_as_text_is_unwrapped_too() {
        let material = dictated("heute ist ein schöner tag und morgen auch");
        let wrapped = r#"{"parts":["Heute ist ein schöner Tag."]}"#;
        assert_eq!(
            check(wrapped, &material),
            Ok("Heute ist ein schöner Tag.".to_string())
        );
        // Several entries as DanyWhere joins them, the list in a list, and
        // the new form around the old one.
        assert_eq!(
            check(r#"{"parts": ["Heute.", "", "Morgen."]}"#, &material),
            Ok("Heute.\n\nMorgen.".to_string())
        );
        let twice = serde_json::json!({ "parts": [wrapped] }).to_string();
        assert_eq!(
            check(&twice, &material),
            Ok("Heute ist ein schöner Tag.".to_string())
        );
        let mixed = serde_json::json!({ "transcription": wrapped }).to_string();
        assert_eq!(
            check(&mixed, &material),
            Ok("Heute ist ein schöner Tag.".to_string())
        );
        for reply in [
            r#"{"parts":[]}"#,
            r#"{"parts":["  "]}"#,
            // Cut off: doesn't parse.
            r#"{"parts":["Heute ist ein"#,
        ] {
            assert_eq!(
                rejected(reply, material),
                Implausible::AnswerFormat,
                "{reply}"
            );
        }
        // JSON the instruction asked for, which happens to name parts.
        let own = r#"{"parts":[{"name":"Rad","count":4}],"car":"Golf"}"#;
        assert_eq!(
            check(own, &rework("vier Räder, Golf", "mach JSON daraus")),
            Ok(own.to_string())
        );
    }

    #[test]
    fn a_short_answer_that_also_stands_in_the_form_s_rules_goes_in() {
        for (dictation, answer) in [
            ("ab jetzt", "From now on"),
            ("noch einmal", "Once more."),
            ("kein text", "No text"),
            ("ein kurzer text", "A short text"),
        ] {
            assert_eq!(
                check(answer, &dictated(dictation)),
                Ok(answer.to_string()),
                "{answer}"
            );
        }
    }

    #[test]
    fn an_echo_of_the_frame_is_no_text() {
        assert_eq!(
            rejected(
                "The dictation is empty.",
                rework(PARAGRAPH, "übersetz das ins Englische")
            ),
            Implausible::PromptEcho
        );
        assert_eq!(
            rejected("do not answer questions in it", dictated(INVOICE_REPLY)),
            Implausible::PromptEcho
        );
    }

    #[test]
    fn an_echo_of_the_fixed_form_s_sentences_is_no_text() {
        // A piece of the form's rules as an answer (`llm_request`), of two
        // to six words as rule 5 takes them.
        for reply in [
            "no text to work on",
            "The text ends here.",
            "leave it out of your answer",
            "The context ends here.",
        ] {
            assert_eq!(
                rejected(reply, rework(PARAGRAPH, "übersetz das ins Englische")),
                Implausible::PromptEcho,
                "{reply}"
            );
        }
    }

    #[test]
    fn an_echo_of_the_instruction_alone_rule_is_no_text() {
        // Particle, B4 hoeflicher with the Werks-Prompt: the frame's rule for
        // an instruction alone on pieces echoed
        // (`collected_context::INSTRUCTION_ALONE_EMPTY_DICTATION_RULE`).
        let alone_on_pieces = Material {
            transcript: "",
            spoken_instruction: Some("mach das höflicher"),
            alone: false,
            context: None,
        };
        for reply in ["nothing was dictated", "Nothing was dictated, on purpose."] {
            assert_eq!(
                rejected(reply, alone_on_pieces),
                Implausible::PromptEcho,
                "{reply}"
            );
        }
    }

    #[test]
    fn a_rework_of_a_kept_selection_is_checked_against_its_words() {
        // Nemotron's "..." for "mach das höflicher" (B5): the selection an
        // old entry kept has words to make a text from.
        let curt = kept(CURT);
        let rework = Material {
            transcript: "",
            spoken_instruction: Some("mach das höflicher"),
            alone: false,
            context: Some(&curt),
        };
        assert_eq!(rework.kept_selection(), Some(CURT));
        assert_eq!(rejected("...", rework), Implausible::NoText);
        passes(
            "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?",
            rework,
        );
        // A word of the selection is no echo of the frame.
        let word = kept("Unterlagen");
        passes(
            "Unterlagen",
            Material {
                context: Some(&word),
                ..rework
            },
        );
    }

    #[test]
    fn an_echo_of_the_spoken_instructions_precedence_is_no_text() {
        // A dictation with a spoken instruction got the precedence after the
        // frame and the label after the transcript, on every way, in the
        // frame before the fixed form; a model may still echo it.
        assert_eq!(
            rejected("not part of the dictation", dictated(INVOICE_REPLY)),
            Implausible::PromptEcho
        );
        assert_eq!(
            rejected("Spoken instruction for the text", dictated(INVOICE_REPLY)),
            Implausible::PromptEcho
        );
        assert_eq!(
            rejected("Carry it out.", dictated(INVOICE_REPLY)),
            Implausible::PromptEcho
        );
        assert_eq!(
            rejected(
                "A <spoken_instruction> block follows",
                dictated(INVOICE_REPLY)
            ),
            Implausible::PromptEcho
        );
    }

    // ---- Short real answers pass --------------------------------------------

    #[test]
    fn short_real_answers_pass() {
        // A4 bezug: a short dictation.
        passes(
            "Ja, Donnerstag passt mir.",
            dictated("ja Donnerstag passt mir"),
        );
        passes(
            "ja Donnerstag passt mir",
            dictated("ja Donnerstag passt mir"),
        );
        passes("Ja.", dictated("ja"));
        passes("Danke!", dictated("danke"));
        passes("Danke!", dictated("vielen Dank"));
        // The flow tests' answer to "hello".
        passes("polished", dictated("hello"));
    }

    #[test]
    fn a_one_word_answer_to_a_one_word_dictation_passes() {
        passes("Hallo.", dictated("hallo"));
        passes("hallo", dictated("hallo"));
        passes("Okay", dictated("okay"));
        // Spoken punctuation, as the Werks-Prompt asks.
        passes(".", dictated("Punkt"));
        passes("?", dictated("Fragezeichen"));
    }

    #[test]
    fn an_identifier_the_dictation_or_the_reworked_text_has_passes() {
        passes(
            "max_retries",
            Material {
                transcript: "der Wert heißt max_retries und steht in der Konfiguration",
                spoken_instruction: Some("gib nur den Bezeichner aus"),
                alone: false,
                context: None,
            },
        );
        passes(
            "userId",
            rework(
                "let userId = 5; // the user's id",
                "nimm nur den Namen der Variablen",
            ),
        );
        // Its words all in the dictation.
        passes(
            "user_id",
            dictated("schreib user id als einen Bezeichner mit Unterstrich"),
        );
    }

    #[test]
    fn a_short_answer_to_sum_it_up_in_one_word_passes() {
        let one_word = "fass das in einem Wort zusammen";
        passes("Sommerfest.", rework(PARAGRAPH, one_word));
        passes("Betriebsfeier", rework(PARAGRAPH, one_word));
        passes("sommerfest", rework(PARAGRAPH, one_word));
        passes("Sommerfest", rework(PARAGRAPH, one_word));
    }

    #[test]
    fn other_real_answers_pass() {
        // A number.
        passes(
            "144",
            Material {
                transcript: "was ist zwölf mal zwölf",
                spoken_instruction: Some("schreib nur das Ergebnis"),
                alone: false,
                context: None,
            },
        );
        // JSON the instruction asked for.
        passes(
            r#"{"name": "Max", "alter": 30}"#,
            rework("Name: Max, Alter: 30", "mach daraus JSON"),
        );
        // A spoken instruction alone: what it asks for is free.
        passes(
            "rasch",
            Material {
                transcript: "",
                spoken_instruction: Some("nenn mir ein Synonym für schnell, nur das Wort"),
                alone: false,
                context: None,
            },
        );
        // Scripts without spaces.
        passes(
            "私たちは今年、夏祭りを会社ではなくリンデ亭で開くことにしました。",
            rework(PARAGRAPH, "übersetz das ins Japanische"),
        );
        // A whole reworked text.
        passes(
            "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?",
            rework(CURT, "mach das höflicher"),
        );
        // Words of the frame that the material has.
        passes(
            "The dictation is empty.",
            dictated("the dictation is empty"),
        );
        passes(
            "x",
            Material {
                transcript: "welcher Buchstabe kommt nach w, nur x oder y",
                spoken_instruction: None,
                alone: false,
                context: None,
            },
        );
    }

    /// Rule 6: a spoken instruction alone answered with itself, word for
    /// word, is no text; in other words or another language it goes in
    /// (the request's sentences keep it from coming), and with something
    /// to work on the same answer goes in.
    #[test]
    fn an_instruction_alone_answered_with_itself_is_no_text() {
        const SAID: &str = "Übersetze das bitte auf Englisch.";
        let alone = Material {
            transcript: "",
            spoken_instruction: Some(SAID),
            alone: true,
            context: None,
        };
        for reply in [
            "Übersetze das bitte auf Englisch.",
            "übersetze das bitte auf englisch",
            "  Übersetze das, bitte, auf Englisch!  ",
            r#"{"parts":["Übersetze das bitte auf Englisch."]}"#,
        ] {
            assert_eq!(rejected(reply, alone), Implausible::CommandEcho, "{reply}");
        }
        for reply in [
            "Please translate this into English.",
            "Übersetze das bitte auf Englisch. Gern!",
            "Übersetze das auf Englisch.",
        ] {
            passes(reply, alone);
        }
        // Beside a text the same answer is no text either, unless the
        // text holds the instruction as a sentence of its own.
        assert_eq!(
            rejected(
                SAID,
                Material {
                    transcript: "Bitte übersetze das.",
                    alone: false,
                    ..alone
                },
            ),
            Implausible::CommandEcho
        );
        passes(
            SAID,
            Material {
                transcript: "Das ist mein Text. Übersetze das bitte auf Englisch.",
                alone: false,
                ..alone
            },
        );
    }

    /// The real dictation that lost its text: the section after the
    /// instruction's key held only noise, the speech model wrote two words
    /// from it, and the model answered with exactly those words.
    const HEARD: &str = "Chaude Contemporá";
    /// An invented dictation of two sentences.
    const TWO_SENTENCES: &str =
        "Der Zug nach Linz fährt um acht Uhr ab. Bitte sei zehn Minuten vorher am Bahnsteig.";

    fn beside(transcript: &'static str, instruction: &'static str) -> Material<'static> {
        Material {
            transcript,
            spoken_instruction: Some(instruction),
            alone: false,
            context: None,
        }
    }

    /// Rule 6 beside something to work on: an answer, or a paragraph of
    /// it, that is the instruction itself is no text, unless what the
    /// model was given holds the instruction as a sentence (or the whole
    /// text) of its own.
    #[test]
    fn an_instruction_beside_a_text_answered_with_itself_is_no_text() {
        let material = beside(TWO_SENTENCES, HEARD);
        for reply in [
            HEARD,
            "chaude contemporá",
            "  „Chaude Contemporá.“ ",
            r#"{"parts":["Chaude Contemporá"]}"#,
        ] {
            assert_eq!(
                rejected(reply, material),
                Implausible::CommandEcho,
                "{reply:?}"
            );
        }
        // Other words, another language, more or less than the instruction.
        for reply in [
            "Chaude contemporaine",
            "Chaude Contemporá, sagt der Zug.",
            "Chaude",
            TWO_SENTENCES,
            // Beside the text nothing of it is lost: the instruction may be
            // a heading or a greeting the answer adds.
            "Der Zug nach Linz fährt um acht Uhr ab.\n\nChaude Contemporá",
        ] {
            passes(reply, material);
        }
        let list = beside("milch brot und butter", "Einkaufsliste");
        passes("Einkaufsliste\n\n- Milch\n- Brot\n- Butter", list);
        assert_eq!(rejected("Einkaufsliste.", list), Implausible::CommandEcho);
        // An instruction with its result in it answers with a part of it.
        passes("Danke!", beside(TWO_SENTENCES, "Schreib nur: Danke!"));
        // The text is the instruction's words, or holds them as a sentence,
        // or as several sentences, or as the whole of a piece: the answer
        // may be right.
        for transcript in [
            "Chaude Contemporá.",
            "chaude, contemporá",
            "Der Zug fährt um acht. Chaude Contemporá! Bis dann.",
            "Er rief: Chaude Contemporá",
            "Liste:\nChaude Contemporá\nCafé Central",
        ] {
            passes(HEARD, beside(transcript, HEARD));
        }
        passes(
            "Mach es kürzer. Danke.",
            beside(
                "Bitte. Mach es kürzer. Danke. Bis morgen.",
                "Mach es kürzer. Danke.",
            ),
        );
        // A decimal point, an abbreviation's or a file name's dot ends no
        // sentence: the words before it aren't one.
        for (transcript, said) in [
            (
                "Wir brauchen Version 3.5 bis Freitag.",
                "Wir brauchen Version 3",
            ),
            ("Öffne config.toml und sieh nach.", "Öffne config"),
        ] {
            assert_eq!(
                rejected(said, beside(transcript, said)),
                Implausible::CommandEcho,
                "{transcript:?}"
            );
        }
        // The words inside a sentence of the text aren't a sentence.
        assert_eq!(
            rejected(
                "Mach es kürzer",
                beside(
                    "Ich sage dir, mach es kürzer und schick es ab.",
                    "Mach es kürzer"
                ),
            ),
            Implausible::CommandEcho
        );
        // The selection an old entry kept, which the instruction reworks
        // as the redo's last piece: the same.
        let selection = kept(TWO_SENTENCES);
        let rework = Material {
            context: Some(&selection),
            ..beside("", HEARD)
        };
        assert_eq!(rejected(HEARD, rework), Implausible::CommandEcho);
        let inside = kept("Chaude Contemporá ist ein Café.");
        assert_eq!(
            rejected(
                HEARD,
                Material {
                    context: Some(&inside),
                    ..rework
                },
            ),
            Implausible::CommandEcho
        );
        let own = kept("Ein Café. Chaude Contemporá");
        passes(
            HEARD,
            Material {
                context: Some(&own),
                ..rework
            },
        );
    }

    /// An entry in the place of one part of several.
    #[test]
    fn an_entry_that_is_the_instruction_in_its_part_s_place() {
        assert!(is_command_in_place(
            "Chaude Contemporá.",
            HEARD,
            TWO_SENTENCES
        ));
        assert!(is_command_in_place(
            " chaude  contemporá ",
            HEARD,
            "hier ist die nachricht"
        ));
        // The part holds it as a sentence, or the entry is more or other.
        assert!(!is_command_in_place(
            HEARD,
            HEARD,
            "Das Café heißt so. Chaude Contemporá!"
        ));
        assert!(!is_command_in_place(
            "Chaude Contemporá ist zu.",
            HEARD,
            TWO_SENTENCES
        ));
        assert!(!is_command_in_place(
            "Chaude contemporaine",
            HEARD,
            TWO_SENTENCES
        ));
        assert!(!is_command_in_place("…", "", TWO_SENTENCES));
        assert!(!is_command_in_place("", "!", TWO_SENTENCES));
    }

    /// Text parts and collected pieces count as what the model was given.
    #[test]
    fn the_text_parts_and_the_pieces_are_what_the_model_was_given() {
        use crate::collected_context::ContextPiece;
        use crate::context_collection::{PartKind, TextPart};
        use crate::dictation_context::ContextBlock;
        let parts = ContextBlock {
            text_parts: vec![
                TextPart {
                    kind: PartKind::Spoken,
                    text: "Hier ist der Satz:".to_string(),
                },
                TextPart {
                    kind: PartKind::Piece {
                        app: Some("Mail".to_string()),
                    },
                    text: TWO_SENTENCES.to_string(),
                },
            ],
            ..ContextBlock::default()
        };
        let material = Material {
            context: Some(&parts),
            ..beside("", HEARD)
        };
        assert_eq!(rejected(HEARD, material), Implausible::CommandEcho);
        let pieces = ContextBlock {
            pieces: vec![ContextPiece {
                text: TWO_SENTENCES.to_string(),
                app: Some("Mail".to_string()),
            }],
            ..ContextBlock::default()
        };
        let material = Material {
            context: Some(&pieces),
            ..beside("", HEARD)
        };
        assert_eq!(rejected(HEARD, material), Implausible::CommandEcho);
        // A piece that holds the instruction as a sentence of its own.
        let holds = ContextBlock {
            pieces: vec![ContextPiece {
                text: "Wie heißt das Café? Chaude Contemporá.".to_string(),
                app: None,
            }],
            ..ContextBlock::default()
        };
        passes(
            HEARD,
            Material {
                context: Some(&holds),
                ..beside("", HEARD)
            },
        );
        let holds = ContextBlock {
            text_parts: vec![TextPart {
                kind: PartKind::Piece { app: None },
                text: "Chaude Contemporá".to_string(),
            }],
            ..ContextBlock::default()
        };
        passes(
            HEARD,
            Material {
                context: Some(&holds),
                ..beside("", HEARD)
            },
        );
        // Earlier dictations are no material: no command works on them.
        let earlier = ContextBlock {
            earlier: vec!["Chaude Contemporá.".to_string()],
            ..ContextBlock::default()
        };
        assert_eq!(
            rejected(
                HEARD,
                Material {
                    context: Some(&earlier),
                    ..beside(TWO_SENTENCES, HEARD)
                },
            ),
            Implausible::CommandEcho
        );
    }

    /// An instruction with nothing dictated works on the pieces: they are
    /// what an answer is made from and what its words may come from, as a
    /// dictation is (rules 2 and 3).
    #[test]
    fn an_instruction_on_pieces_alone_is_checked_against_the_pieces() {
        use crate::collected_context::ContextPiece;
        use crate::context_collection::{PartKind, TextPart};
        use crate::dictation_context::ContextBlock;
        let instruction = "Nimm davon nur das erste Wort.";
        let text = ContextBlock {
            text_parts: vec![TextPart {
                kind: PartKind::Piece {
                    app: Some("Notes".to_string()),
                },
                text: "TODO: die Rechnung von Pichelmeier prüfen.".to_string(),
            }],
            ..ContextBlock::default()
        };
        let context = ContextBlock {
            pieces: vec![ContextPiece {
                text: "TODO: die Rechnung von Pichelmeier prüfen.".to_string(),
                app: None,
            }],
            ..ContextBlock::default()
        };
        for block in [&text, &context] {
            let on = |block| Material {
                transcript: "",
                spoken_instruction: Some(instruction),
                alone: false,
                context: Some(block),
            };
            // A placeholder's word that stands in a piece is its word.
            passes("TODO", on(block));
            // An answer without a letter to pieces of many words lost them.
            assert_eq!(rejected("…", on(block)), Implausible::NoText);
        }
        // Short pieces make a short answer plausible, as a short dictation does.
        let short = ContextBlock {
            pieces: vec![ContextPiece {
                text: "Punkt".to_string(),
                app: None,
            }],
            ..ContextBlock::default()
        };
        passes(
            ".",
            Material {
                transcript: "",
                spoken_instruction: Some(instruction),
                alone: false,
                context: Some(&short),
            },
        );
    }

    /// The word an instruction alone answers with where it points to a
    /// text that isn't there ([`crate::llm_request::NO_TEXT`]), however it
    /// is wrapped, is no text; where anything went along it is a text.
    #[test]
    fn the_word_for_no_text_of_an_instruction_alone_is_no_text() {
        let alone = Material {
            transcript: "",
            spoken_instruction: Some("Übersetze das bitte auf Englisch."),
            alone: true,
            context: None,
        };
        for reply in [
            "NO_TEXT",
            "no_text",
            "  NO_TEXT.\n",
            "\"NO_TEXT\"",
            "„NO_TEXT“",
            "`NO_TEXT`",
            "```\nNO_TEXT\n```",
            "```text\nNO_TEXT\n```",
            r#"{"parts":["NO_TEXT"]}"#,
            r#"{"transcription":"NO_TEXT"}"#,
        ] {
            assert_eq!(rejected(reply, alone), Implausible::NoTextWord, "{reply:?}");
        }
        for reply in ["NO_TEXT, sorry.", "NO_TEXT: Good morning."] {
            passes(reply, alone);
        }
        passes(
            "NO_TEXT",
            Material {
                alone: false,
                context: None,
                ..alone
            },
        );
    }
    // ---- A path into the request (the measurement of 2026-12-22) ----

    /// The material of the two answers the measurement found: an invented
    /// dictation, no instruction.
    const MEASURED: &str =
        "Ich habe mit Siobhan über den Vortrag gesprochen, sie schickt die Folien bis Freitag.";

    fn path_rejected(reply: &str, material: Material<'_>) {
        assert_eq!(
            rejected(reply, material),
            Implausible::RequestPath,
            "{reply:?}"
        );
    }

    /// nvidia/nemotron-3.5-super-vl:free at OpenRouter answered two of 16
    /// invented cases with a JSON pointer into the request's sections
    /// instead of a text: no text, as the answer format is.
    #[test]
    fn a_path_into_the_request_is_no_text() {
        for material in [
            dictated(MEASURED),
            dictated(PARAGRAPH),
            dictated("Ja."),
            rework(WITH_ERRORS, "korrigier die Fehler darin"),
            Material {
                transcript: "",
                spoken_instruction: Some("Übersetze das bitte auf Englisch."),
                alone: true,
                context: None,
            },
        ] {
            for reply in [
                // The two answers measured.
                "/part",
                "/sections/measur/data/part/1",
                // Alike: the request's names, its id, numbers.
                "/parts/0",
                "/section/text/data/part/2",
                "/sections/000000/rule",
                "/text",
                "/context/piece/3",
                "/known_terms/data",
                "/Part",
                "/part/",
                "#/parts/0",
                "  /part\n",
                "`/part`",
                "\"/part\"",
                r#"{"parts":["/part"]}"#,
                r#"{"transcription":"/sections/measur/data/part/1"}"#,
                "/part/1\n\n/part/2",
            ] {
                path_rejected(reply, material);
            }
        }
        // A word that only begins like a step is no step said.
        path_rejected(
            "/part",
            dictated("Partner und Kinder sind herzlich willkommen."),
        );
        path_rejected("/data/part", dictated("Die Daten liegen im Ordner."));
    }

    /// A real text that begins with "/" goes in: a path of other names, a
    /// path the material has, a sentence after a path, a number alone or
    /// an id-like name alone.
    #[test]
    fn a_text_that_begins_with_a_slash_goes_in() {
        for reply in [
            "/home/jakob/notes",
            "/usr/local/bin",
            "/sections/foo",
            "/abcdef",
            "/1",
            "/part ist erledigt.",
            "/part und /text",
            "/data/projekt/text",
        ] {
            passes(reply, dictated(PARAGRAPH));
        }
        // The path stands in what the model was given.
        passes("/part", dictated("Der Ordner heißt /part im Projekt"));
        passes("/data/part/1", dictated("Leg es unter /DATA/part/1 ab"));
        // A path spoken as words, which post-processing writes as a path:
        // each of its names said, numbers and ids aside.
        passes("/text", dictated("Schreib Slash Text"));
        passes("/system/user", dictated("slash system slash user"));
        passes(
            "/data/part",
            dictated("Schrägstrich data Schrägstrich part"),
        );
        passes("/part/1", dictated("Der Pfad ist Slash Part Slash eins."));
        // A name of several words is said as those words.
        passes("/last_text/data", dictated("slash last text slash data"));
        passes("/known_terms", dictated("Schreib Slash known_terms"));
        passes(
            "/sections/a1b2c3/text",
            rework(
                "Slash Sections, dann die ID, dann Slash Text",
                "schreib das als Pfad",
            ),
        );
        passes(
            "/data/part",
            rework(PARAGRAPH, "schreib nur den Pfad /data/part"),
        );
        passes(
            "/text",
            Material {
                transcript: "",
                spoken_instruction: Some("schreib /text"),
                alone: true,
                context: None,
            },
        );
        let block = crate::dictation_context::ContextBlock {
            pieces: vec![crate::collected_context::ContextPiece {
                text: "Die Dateien liegen in /context/data.".to_string(),
                app: Some("Terminal".to_string()),
            }],
            ..crate::dictation_context::ContextBlock::default()
        };
        passes(
            "/context/data",
            Material {
                transcript: "",
                spoken_instruction: Some("wo liegen die Dateien"),
                alone: false,
                context: Some(&block),
            },
        );
    }

    // ---- A fragment of the request (the measurement of 2026-12-22) ----

    /// The dictation "{paragraph}" was answered to.
    const ORDER: &str = "Die Bestellung 4171-B ist noch nicht verschickt.";

    /// The opening of the request's section with the text, which the model
    /// answered twice in the place of the text, in two forms.
    const OPENINGS: [&str; 2] = [
        "/section id=\"measur\" name=\"text\" role=\"text\">\n<rule>This is the text to work on. Carry out the instructions on it.</rule>\n<data>\n<part number=\"1\" kind=\"spoken\">\nDie Bestellung 4711-B ist noch nicht verschickt.",
        "/section id=\"measur\" name=\"text\" role=\"text\"><rule>This is the text to work on. Carry out the instructions on it.</rule><data><part number=\"1\" kind=\"spoken\">Die Bestellung 4171-B ist noch nicht verschickt.</part></data></section>",
    ];

    fn fragment_rejected(reply: &str, material: Material<'_>) {
        assert_eq!(
            check(reply, &material),
            Err(Implausible::RequestFragment),
            "{reply:?} for {material:?}"
        );
    }

    #[test]
    fn a_lone_name_for_a_stretch_of_text_is_no_text() {
        for reply in [
            // The three answers measured.
            "/segment",
            ":parts",
            "{paragraph}",
            // Alike.
            "/segments/0",
            "/sections/measur/segment/1",
            "/Paragraph",
            ":text",
            ":Segment",
            "{part}",
            "{ paragraph }",
            "{SECTION}",
            " {paragraph}\n",
            "`{paragraph}`",
            "\":parts\"",
            r#"{"parts":["{paragraph}"]}"#,
            r#"{"parts":[":parts"]}"#,
            r#"{"transcription":"/segment"}"#,
            "{paragraph}\n\n{paragraph}",
            "{paragraph}\n/segment",
        ] {
            for text in [MEASURED, PARAGRAPH, ORDER] {
                fragment_rejected(reply, dictated(text));
            }
        }
        // A word that only begins like the name says none.
        fragment_rejected(":parts", dictated("Partner und Kinder sind willkommen."));
        // Text parts are the text where nothing was dictated.
        let block = crate::dictation_context::ContextBlock {
            text_parts: vec![crate::context_collection::TextPart {
                text: PARAGRAPH.to_string(),
                kind: crate::context_collection::PartKind::Piece { app: None },
            }],
            ..crate::dictation_context::ContextBlock::default()
        };
        fragment_rejected(
            "{paragraph}",
            Material {
                transcript: "",
                spoken_instruction: None,
                alone: false,
                context: Some(&block),
            },
        );
    }

    /// Placeholders, paths and symbols somebody dictated or asked for.
    #[test]
    fn a_dictated_placeholder_path_or_symbol_goes_in() {
        // Other names, and more than the name.
        for reply in [
            "{vorname}",
            "{name}",
            "{number}",
            "{id}",
            "{paragraph} fehlt noch.",
            "Hier steht {paragraph}",
            "{paragraph: 5}",
            "{\"paragraph\": 5}",
            ":smile:",
            ":parts:",
            ":name",
            ":wq",
            ":8080",
            "::text",
            "/segment ist fertig.",
            "/segment/foo",
            "/compact",
            "{paragraph}\n\nDie Bestellung ist noch nicht verschickt.",
        ] {
            passes(reply, dictated(PARAGRAPH));
        }
        // The name was said.
        for (said, reply) in [
            (
                "geschweifte Klammer auf paragraph geschweifte Klammer zu",
                "{paragraph}",
            ),
            (
                "setz hier bitte Paragraph als Platzhalter ein",
                "{paragraph}",
            ),
            ("und dann noch der Doppelpunkt parts", ":parts"),
            ("der Pfad ist dann einfach Slash Segment", "/segment"),
            (
                "der Platzhalter heißt also {paragraph} oder so",
                "{paragraph}",
            ),
        ] {
            passes(reply, dictated(said));
        }
        // The sign was said, and the name heard in another spelling or
        // translated.
        for (said, reply) in [
            (
                "geschweifte Klammer auf Paragraf geschweifte Klammer zu",
                "{paragraph}",
            ),
            (
                "Geschweifte Klammer auf, Absatz, geschweifte Klammer zu.",
                "{paragraph}",
            ),
            (
                "open curly brace para graph close curly brace",
                "{paragraph}",
            ),
            (
                "accolade ouvrante paragraphe accolade fermante",
                "{paragraph}",
            ),
            ("schreib einfach Schrägstrich Seckment hin", "/segment"),
            ("ja genau colon part s", ":parts"),
            ("der Platzhalter ist jetzt {absatz} bitte", "{paragraph}"),
            ("der Pfad ist jetzt /abschnitt bitte", "/segment"),
            ("das Symbol ist jetzt :teile bitte", ":parts"),
        ] {
            passes(reply, dictated(said));
        }
        // A short dictation may stand for a placeholder a prompt names.
        passes("{paragraph}", dictated("neuer Absatz"));
        // With a spoken instruction the answer may be what it asks for.
        passes(
            "{paragraph}",
            rework(ORDER, "ersetz das durch einen Platzhalter auf Englisch"),
        );
        passes(
            ":parts",
            Material {
                transcript: "",
                spoken_instruction: Some("schreib das Ruby-Symbol für Teile auf Englisch"),
                alone: true,
                context: None,
            },
        );
    }

    #[test]
    fn the_opening_of_a_section_is_no_text() {
        for material in [
            dictated(MEASURED),
            dictated(ORDER),
            dictated("Ja."),
            rework(WITH_ERRORS, "korrigier die Fehler darin"),
            Material {
                transcript: "",
                spoken_instruction: Some("Übersetze das bitte auf Englisch."),
                alone: true,
                context: None,
            },
        ] {
            for reply in OPENINGS {
                fragment_rejected(reply, material);
                // The same whole, as a field's text and behind a text.
                fragment_rejected(&format!("<{}", &reply[1..]), material);
                fragment_rejected(
                    &serde_json::json!({ "parts": [reply] }).to_string(),
                    material,
                );
                fragment_rejected(&format!("Gern.\n\n{reply}"), material);
            }
            for reply in [
                "section id=\"a1b2c3\" name=\"known_terms\" role=\"reference\">",
                "<SECTION role='command' name='spoken_instruction' id='000000'>\nHallo",
                "/section id=measur name=text role=text>\nHallo",
                "<part number=\"1\" kind=\"spoken\">\nHallo\n</part>",
                "part number=\"2\" kind=\"selected\" from=\"Mail\">\nHallo",
            ] {
                fragment_rejected(reply, material);
            }
        }
    }

    /// The tags are the request's own only with all their attributes: HTML,
    /// XML and texts about markup go in.
    #[test]
    fn markup_and_texts_about_it_go_in() {
        for reply in [
            "<section id=\"intro\" class=\"wide\">\n<p>Hallo</p>\n</section>",
            "<section id=\"header\" role=\"text\">Hallo</section>",
            "<section id=\"footer\" name=\"text\">Hallo</section>",
            "<section id=\"header\" name=\"kontakt\" role=\"text\">Hallo</section>",
            "<section id=\"header\" name=\"text\" role=\"banner\">Hallo</section>",
            "<section id=\"kapitel-1\" name=\"text\" role=\"text\">Hallo</section>",
            "<section name=\"context\" role=\"reference\">",
            "<subsection id=\"measur\" name=\"text\" role=\"text\">",
            "<part number=\"4711\" kind=\"wheel\"/>",
            "<part number=\"A-1\" kind=\"spoken\"/>",
            "<part kind=\"spoken\">",
            "<rule>Kein Rauchen</rule>\n<data>1</data>",
            "Eine section hat eine id, einen name und eine role.",
            "Jede section id=",
            "part number=",
        ] {
            passes(reply, dictated(PARAGRAPH));
            passes(reply, rework(PARAGRAPH, "mach XML daraus"));
        }
        // Said as words, the id aside.
        let said = "section id gleich xy name gleich text role gleich text, Größer-Zeichen";
        passes(
            "<section id=\"abc123\" name=\"text\" role=\"text\">",
            dictated(said),
        );
        passes(
            "Schreib <part number=\"1\" kind=\"spoken\"> davor.",
            dictated("schreib part number eins kind spoken davor"),
        );
        // It stands in what the model was given.
        let block = crate::dictation_context::ContextBlock {
            pieces: vec![crate::collected_context::ContextPiece {
                text: OPENINGS[0].to_string(),
                app: Some("Editor".to_string()),
            }],
            ..crate::dictation_context::ContextBlock::default()
        };
        passes(
            OPENINGS[0],
            Material {
                transcript: "",
                spoken_instruction: Some("schreib den Anfang davon ab"),
                alone: false,
                context: Some(&block),
            },
        );
        passes(OPENINGS[1], rework(OPENINGS[1], "mach das hübscher"));
    }
}
