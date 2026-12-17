//! Every request of a prompt with `${output}` and every job the app builds
//! today, as hashes: such a prompt brings its own form along, and its
//! request stays what it was before the fixed form (`llm_request`) and
//! before collected context, byte for byte, whatever is added beside it;
//! so does a job without collected context and without the computer's id.
//! The constants were taken before collected context existed, and those of
//! the requests again when the known terms got their new rule and only the
//! terms near the text went along (`known_terms_choice`, 2026-12-16); a
//! change that moves one of them changes what goes out. A spoken
//! instruction alone has nothing to put in the placeholder's place and
//! goes in the fixed form (2026-12-17), which the last test holds.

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
const SELECTIONS: [(&str, Option<SelectionUse>); 3] = [
    ("context", Some(SelectionUse::Context)),
    ("rework", Some(SelectionUse::Rework)),
    ("none", None),
];
const SELECTED: &str = "Kannst du mir bis Freitag Bescheid geben, Marek?";
const EARLIER: &str = "Wir treffen uns am Montag im Büro.";
const SAID: &str = "mach daraus eine höfliche Antwort";

/// The block of the earlier dictations (with one word list replacement)
/// and the selection, as the app builds it for `instructions`.
fn block_of(
    earlier: bool,
    selection: Option<SelectionUse>,
    instructions: &str,
) -> Option<ContextBlock> {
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
    let selection = selection.map(|used| PromptSelection {
        text: SELECTED.to_string(),
        used,
        truncated: false,
    });
    context_from_parts(&texts, &replacements, selection.as_ref(), instructions)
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
                for (selection_name, selection) in SELECTIONS {
                    for instruction in [Some(SAID), None] {
                        for text in ["", SPOKEN] {
                            // An instruction alone goes in the fixed form
                            // (`an_instruction_alone_under_the_placeholder_goes_in_the_fixed_form`).
                            if selection.is_none() && instruction.is_some() && text.is_empty() {
                                continue;
                            }
                            let block = block_of(earlier, selection, prompt);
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
                                "{}/{prompt_name}/{}/{selection_name}/{}/{}",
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
            for (selection_name, selection) in SELECTIONS {
                for instruction in [Some(SAID), None] {
                    for text in ["", SPOKEN] {
                        let block = block_of(earlier, selection, prompt);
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
                            "{prompt_name}/{}/{selection_name}/{}/{}",
                            if earlier { "earlier" } else { "-" },
                            if instruction.is_some() { "said" } else { "-" },
                            if text.is_empty() { "empty" } else { "text" },
                        );
                        all.push((name, serde_json::to_string(&job).expect("its JSON")));
                    }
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

const REQUESTS: [(&str, u64); 44] = [
    (
        "structured/output/earlier/context/said/empty",
        0x42c4482562dd3f63,
    ),
    (
        "structured/output/earlier/context/said/text",
        0x12fc3834a6f86f9c,
    ),
    (
        "structured/output/earlier/context/-/empty",
        0x946c18ac56f19983,
    ),
    (
        "structured/output/earlier/context/-/text",
        0x32b3aa6e1f722d7c,
    ),
    (
        "structured/output/earlier/rework/said/empty",
        0x6f329dd8f2760859,
    ),
    (
        "structured/output/earlier/rework/said/text",
        0xbc605d2e39598716,
    ),
    (
        "structured/output/earlier/rework/-/empty",
        0x946c18ac56f19983,
    ),
    (
        "structured/output/earlier/rework/-/text",
        0x9495e25b6c8ae5c2,
    ),
    (
        "structured/output/earlier/none/said/text",
        0x1bcd9de96eb30718,
    ),
    ("structured/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/earlier/none/-/text", 0xcdb5105df0d78378),
    ("structured/output/-/context/said/empty", 0xe4601b2289ab1ea4),
    ("structured/output/-/context/said/text", 0x5ee57993d027b80b),
    ("structured/output/-/context/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/context/-/text", 0x98e4269588ec3a67),
    ("structured/output/-/rework/said/empty", 0x6f329dd8f2760859),
    ("structured/output/-/rework/said/text", 0xbc605d2e39598716),
    ("structured/output/-/rework/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/rework/-/text", 0x9495e25b6c8ae5c2),
    ("structured/output/-/none/said/text", 0xd109072baefd4245),
    ("structured/output/-/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/none/-/text", 0x073c6819d91cc8d9),
    (
        "single/output/earlier/context/said/empty",
        0x89d71212096fd6d7,
    ),
    (
        "single/output/earlier/context/said/text",
        0x4bd3e270c762e932,
    ),
    ("single/output/earlier/context/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/context/-/text", 0xc195e6543c75cdae),
    (
        "single/output/earlier/rework/said/empty",
        0x95c6ee32f7ace3ef,
    ),
    ("single/output/earlier/rework/said/text", 0x31ce9ccd84c1af48),
    ("single/output/earlier/rework/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/rework/-/text", 0xf160173c8e6ff928),
    ("single/output/earlier/none/said/text", 0x57d0b503971c46a0),
    ("single/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/none/-/text", 0xeddcc840d099ede0),
    ("single/output/-/context/said/empty", 0x7cc0d427a2730e9e),
    ("single/output/-/context/said/text", 0xc52e43cc1b77ead3),
    ("single/output/-/context/-/empty", 0x946c18ac56f19983),
    ("single/output/-/context/-/text", 0x2b7c763ac5c2593b),
    ("single/output/-/rework/said/empty", 0x95c6ee32f7ace3ef),
    ("single/output/-/rework/said/text", 0x31ce9ccd84c1af48),
    ("single/output/-/rework/-/empty", 0x946c18ac56f19983),
    ("single/output/-/rework/-/text", 0xf160173c8e6ff928),
    ("single/output/-/none/said/text", 0x678e9ec6d5cc16df),
    ("single/output/-/none/-/empty", 0x946c18ac56f19983),
    ("single/output/-/none/-/text", 0xc39bf0592cb0a817),
];
const JOBS: [(&str, u64); 72] = [
    ("frame/earlier/context/said/empty", 0x0e09eea30bffb677),
    ("frame/earlier/context/said/text", 0x6fa70ad80403662e),
    ("frame/earlier/context/-/empty", 0xfdec5d56ca4a384a),
    ("frame/earlier/context/-/text", 0x37f7955ef2ef3c05),
    ("frame/earlier/rework/said/empty", 0x1efaf9ee66cd6937),
    ("frame/earlier/rework/said/text", 0x93484a70e47f0b74),
    ("frame/earlier/rework/-/empty", 0x25bc80ccf4c89fc8),
    ("frame/earlier/rework/-/text", 0xbeaea308f5b30cb1),
    ("frame/earlier/none/said/empty", 0x2b88757a54d212fd),
    ("frame/earlier/none/said/text", 0xcb7f8c5173029cca),
    ("frame/earlier/none/-/empty", 0xd568b09db9f7c2e6),
    ("frame/earlier/none/-/text", 0x9d5d2198052c2073),
    ("frame/-/context/said/empty", 0x57c17819d15d7b08),
    ("frame/-/context/said/text", 0x056689654bac8475),
    ("frame/-/context/-/empty", 0x048b223860828e51),
    ("frame/-/context/-/text", 0xa53d22c4cd5a0196),
    ("frame/-/rework/said/empty", 0x1efaf9ee66cd6937),
    ("frame/-/rework/said/text", 0x93484a70e47f0b74),
    ("frame/-/rework/-/empty", 0x25bc80ccf4c89fc8),
    ("frame/-/rework/-/text", 0xbeaea308f5b30cb1),
    ("frame/-/none/said/empty", 0x70a3b7130518b1e3),
    ("frame/-/none/said/text", 0x0ac851720d278850),
    ("frame/-/none/-/empty", 0x01fd15068cbd952c),
    ("frame/-/none/-/text", 0xd908bbfa9872871d),
    ("output/earlier/context/said/empty", 0xcc8937f65556c531),
    ("output/earlier/context/said/text", 0x48de53468f8d4316),
    ("output/earlier/context/-/empty", 0x6ddec791447de3ba),
    ("output/earlier/context/-/text", 0xd61708f6a454ea07),
    ("output/earlier/rework/said/empty", 0x442a1dad71c0a3f5),
    ("output/earlier/rework/said/text", 0x685c4a37357da86c),
    ("output/earlier/rework/-/empty", 0x426fd26d52809f18),
    ("output/earlier/rework/-/text", 0xd9ebcc3561b9c327),
    ("output/earlier/none/said/empty", 0xfd1105826605049f),
    ("output/earlier/none/said/text", 0x101f4552944e4272),
    ("output/earlier/none/-/empty", 0x431a06ad787c8796),
    ("output/earlier/none/-/text", 0x8a6cec7dfc094a0d),
    ("output/-/context/said/empty", 0xc3b63e326831ac72),
    ("output/-/context/said/text", 0x7da702da2b2e49ed),
    ("output/-/context/-/empty", 0x3ddc6464e1b8d541),
    ("output/-/context/-/text", 0xb59778c37e908d58),
    ("output/-/rework/said/empty", 0x442a1dad71c0a3f5),
    ("output/-/rework/said/text", 0x685c4a37357da86c),
    ("output/-/rework/-/empty", 0x426fd26d52809f18),
    ("output/-/rework/-/text", 0xd9ebcc3561b9c327),
    ("output/-/none/said/empty", 0x0d41273bd1e4ed29),
    ("output/-/none/said/text", 0x0833a8058d248d48),
    ("output/-/none/-/empty", 0xafe9558bab3c085c),
    ("output/-/none/-/text", 0x5e71d0f83cdc4873),
    ("none/earlier/context/said/empty", 0x2af359b10f36b598),
    ("none/earlier/context/said/text", 0x9de710590f0de3f3),
    ("none/earlier/context/-/empty", 0x7cd54aa59912c78f),
    ("none/earlier/context/-/text", 0x3f2a5c7b652afc56),
    ("none/earlier/rework/said/empty", 0x420e14c93bc95a32),
    ("none/earlier/rework/said/text", 0x7a26ebc1ace6330b),
    ("none/earlier/rework/-/empty", 0x572cb4a903e75cdf),
    ("none/earlier/rework/-/text", 0xb39afc6d494b722c),
    ("none/earlier/none/said/empty", 0xc47d993465ec3e64),
    ("none/earlier/none/said/text", 0xdd45b59ae91ed299),
    ("none/earlier/none/-/empty", 0x760c0746a3169415),
    ("none/earlier/none/-/text", 0x609ef45caf954eb2),
    ("none/-/context/said/empty", 0xc3fc18a6538f6ff7),
    ("none/-/context/said/text", 0xe4dfe0eba25ae4a4),
    ("none/-/context/-/empty", 0x7ae53dd3935a1830),
    ("none/-/context/-/text", 0xee3136bfb025f3ad),
    ("none/-/rework/said/empty", 0x420e14c93bc95a32),
    ("none/-/rework/said/text", 0x7a26ebc1ace6330b),
    ("none/-/rework/-/empty", 0x572cb4a903e75cdf),
    ("none/-/rework/-/text", 0xb39afc6d494b722c),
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
                let block = block_of(earlier, None, prompt);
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
