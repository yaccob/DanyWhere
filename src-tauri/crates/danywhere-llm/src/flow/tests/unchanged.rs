//! Every request of a prompt with `${output}` and every job the app builds
//! today, as hashes: such a prompt brings its own form along, and its
//! request stays what it was before the fixed form (`llm_request`) and
//! before collected context, byte for byte, whatever is added beside it;
//! so does a job without collected context and without the computer's id.
//! The constants were taken before collected context existed, and those of
//! the requests again when the known terms got their new rule and only the
//! terms near the text went along (`known_terms_choice`, 2026-12-16), and
//! those with earlier dictations when their block got the sentence on
//! numbers (2026-12-22); a change that moves one of them changes what goes
//! out. A spoken
//! instruction alone has nothing to put in the placeholder's place and
//! goes in the fixed form (2026-12-17), which the last test holds. No
//! request carries the text selected at a dictation's start any more
//! (2026-12-17): the combinations with one went, and every one without
//! keeps its constant.

use super::*;

/// FNV-1a over `bytes`, 64 bits: a hash that is the same on every build.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

const PROMPTS: [(&str, &str); 3] = [
    ("frame", "Correct the punctuation."),
    ("output", "Fix the punctuation of this text: ${output}"),
    ("none", ""),
];
const EARLIER: &str = "Wir treffen uns am Montag im Büro.";
const SAID: &str = "mach daraus eine höfliche Antwort";

/// The block of the earlier dictations (with one word list replacement),
/// as the app builds it for `instructions`.
fn block_of(earlier: bool, instructions: &str) -> Option<ContextBlock> {
    let texts: Vec<String> = if earlier {
        vec![EARLIER.to_string()]
    } else {
        Vec::new()
    };
    let replacements = if earlier {
        vec![danywhere_core::dictation_context::WordReplacement {
            original: "Bühro".to_string(),
            replacement: "Büro".to_string(),
        }]
    } else {
        Vec::new()
    };
    context_from_parts(&texts, &replacements, instructions)
}

/// Every combination: its name and what the model was asked, as text.
fn every_request() -> Vec<(String, String)> {
    let terms = vec!["Marek".to_string()];
    let mut all = Vec::new();
    for structured in [true, false] {
        for (prompt_name, prompt) in PROMPTS
            .into_iter()
            .filter(|(_, prompt)| prompt.contains("${output}"))
        {
            let prompts = vec![prompt.to_string()];
            for earlier in [true, false] {
                for instruction in [Some(SAID), None] {
                    for text in ["", SPOKEN] {
                        // An instruction alone goes in the fixed form
                        // (`an_instruction_alone_under_the_placeholder_goes_in_the_fixed_form`).
                        if instruction.is_some() && text.is_empty() {
                            continue;
                        }
                        let block = block_of(earlier, prompt);
                        let request = Request {
                            text,
                            instruction,
                            instructions: prompt,
                            prompts: &prompts,
                            id: ID,
                            known_terms: &terms,
                            context: block.as_ref(),
                            time_limit: None,
                        };
                        let answer = if structured {
                            json_field(WRITTEN)
                        } else {
                            text_answer()
                        };
                        let model = Scripted::new("openai", structured, vec![answer]);
                        let outcome = block_on(ask(&request, &model));
                        let name = format!(
                            "{}/{prompt_name}/{}/none/{}/{}",
                            if structured { "structured" } else { "single" },
                            if earlier { "earlier" } else { "-" },
                            if instruction.is_some() { "said" } else { "-" },
                            if text.is_empty() { "empty" } else { "text" },
                        );
                        all.push((name, format!("{:?} {:?}", outcome.is_ok(), model.asked())));
                    }
                }
            }
        }
    }
    all
}

fn text_answer() -> Result<Answer, AskError> {
    text(WRITTEN)
}

/// Every combination of a job's parts: its name and its JSON.
fn every_job() -> Vec<(String, String)> {
    let mut all = Vec::new();
    for (prompt_name, prompt) in PROMPTS {
        for earlier in [true, false] {
            for instruction in [Some(SAID), None] {
                for text in ["", SPOKEN] {
                    let block = block_of(earlier, prompt);
                    let job = Job {
                        text: text.to_string(),
                        instruction: instruction.map(str::to_string),
                        prompts: if prompt.is_empty() {
                            Vec::new()
                        } else {
                            vec![JobPrompt {
                                name: "Clean".to_string(),
                                text: prompt.to_string(),
                            }]
                        },
                        known_terms: vec!["Marek".to_string()],
                        context: block.as_ref().and_then(JobContext::of),
                        time_limit_ms: 60_000,
                        ..Job::default()
                    };
                    let name = format!(
                        "{prompt_name}/{}/none/{}/{}",
                        if earlier { "earlier" } else { "-" },
                        if instruction.is_some() { "said" } else { "-" },
                        if text.is_empty() { "empty" } else { "text" },
                    );
                    all.push((name, serde_json::to_string(&job).expect("its JSON")));
                }
            }
        }
    }
    all
}

fn hashes(all: &[(String, String)]) -> Vec<(String, u64)> {
    all.iter()
        .map(|(name, text)| (name.clone(), fnv(text.as_bytes())))
        .collect()
}

/// Prints the constants below anew: `cargo test -p danywhere-llm
/// print_the_hashes -- --ignored --nocapture`.
#[test]
#[ignore = "prints the constants, for a change that is meant to change a request"]
fn print_the_hashes() {
    for (name, hash) in hashes(&every_request()) {
        println!("    (\"{name}\", {hash:#018x}),");
    }
    println!();
    for (name, hash) in hashes(&every_job()) {
        println!("    (\"{name}\", {hash:#018x}),");
    }
}

#[test]
fn every_request_of_a_prompt_with_the_placeholder_is_what_it_was() {
    let found = hashes(&every_request());
    assert_eq!(found.len(), REQUESTS.len());
    for ((name, hash), (expected_name, expected)) in found.iter().zip(REQUESTS) {
        assert_eq!(name, expected_name);
        assert_eq!(*hash, expected, "the request {name} changed");
    }
}

#[test]
fn every_job_without_collected_context_is_what_it_was() {
    let found = hashes(&every_job());
    assert_eq!(found.len(), JOBS.len());
    for ((name, hash), (expected_name, expected)) in found.iter().zip(JOBS) {
        assert_eq!(name, expected_name);
        assert_eq!(*hash, expected, "the job {name} changed");
    }
}

const REQUESTS: [(&str, u64); 12] = [
    (
        "structured/output/earlier/none/said/text",
        0x8a870514db9887b8,
    ),
    ("structured/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/earlier/none/-/text", 0x20f3ac47a9b46c98),
    ("structured/output/-/none/said/text", 0xd109072baefd4245),
    ("structured/output/-/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/none/-/text", 0x073c6819d91cc8d9),
    ("single/output/earlier/none/said/text", 0xe4cb2da0fd150c98),
    ("single/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/none/-/text", 0xb7d009c4b3be0678),
    ("single/output/-/none/said/text", 0x678e9ec6d5cc16df),
    ("single/output/-/none/-/empty", 0x946c18ac56f19983),
    ("single/output/-/none/-/text", 0xc39bf0592cb0a817),
];
const JOBS: [(&str, u64); 24] = [
    ("frame/earlier/none/said/empty", 0x2b88757a54d212fd),
    ("frame/earlier/none/said/text", 0xcb7f8c5173029cca),
    ("frame/earlier/none/-/empty", 0xd568b09db9f7c2e6),
    ("frame/earlier/none/-/text", 0x9d5d2198052c2073),
    ("frame/-/none/said/empty", 0x70a3b7130518b1e3),
    ("frame/-/none/said/text", 0x0ac851720d278850),
    ("frame/-/none/-/empty", 0x01fd15068cbd952c),
    ("frame/-/none/-/text", 0xd908bbfa9872871d),
    ("output/earlier/none/said/empty", 0xfd1105826605049f),
    ("output/earlier/none/said/text", 0x101f4552944e4272),
    ("output/earlier/none/-/empty", 0x431a06ad787c8796),
    ("output/earlier/none/-/text", 0x8a6cec7dfc094a0d),
    ("output/-/none/said/empty", 0x0d41273bd1e4ed29),
    ("output/-/none/said/text", 0x0833a8058d248d48),
    ("output/-/none/-/empty", 0xafe9558bab3c085c),
    ("output/-/none/-/text", 0x5e71d0f83cdc4873),
    ("none/earlier/none/said/empty", 0xc47d993465ec3e64),
    ("none/earlier/none/said/text", 0xdd45b59ae91ed299),
    ("none/earlier/none/-/empty", 0x760c0746a3169415),
    ("none/earlier/none/-/text", 0x609ef45caf954eb2),
    ("none/-/none/said/empty", 0xa4e46f792994e096),
    ("none/-/none/said/text", 0x78b6467b7e6a585f),
    ("none/-/none/-/empty", 0x2c94172dc5850eeb),
    ("none/-/none/-/text", 0x13908aa72bbc1a88),
];

/// A spoken instruction alone, nothing dictated and nothing selected, under
/// a prompt with `${output}`: the request of the fixed form with the prompt
/// without the placeholder, with the earlier dictations or without, with
/// the schema and as one message.
#[test]
fn an_instruction_alone_under_the_placeholder_goes_in_the_fixed_form() {
    let terms = vec!["Marek".to_string()];
    let (_, prompt) = PROMPTS[1];
    let without = prompt.replace("${output}", "").trim().to_string();
    for structured in [true, false] {
        for earlier in [true, false] {
            let asked = |instructions: &str| {
                let prompts = vec![instructions.to_string()];
                let block = block_of(earlier, prompt);
                let request = Request {
                    text: "",
                    instruction: Some(SAID),
                    instructions,
                    prompts: &prompts,
                    id: ID,
                    known_terms: &terms,
                    context: block.as_ref(),
                    time_limit: None,
                };
                let answer = if structured {
                    json(WRITTEN)
                } else {
                    text_answer()
                };
                let model = Scripted::new("openai", structured, vec![answer]);
                let _ = block_on(ask(&request, &model));
                (model.asked(), model.schemas())
            };
            let (under_the_placeholder, schemas) = asked(prompt);
            assert_eq!(
                (under_the_placeholder, schemas),
                asked(&without),
                "structured {structured}, earlier {earlier}"
            );
        }
    }
}
