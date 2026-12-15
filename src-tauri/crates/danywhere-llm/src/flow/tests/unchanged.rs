//! Every request and every job the app builds today, as hashes: a request
//! without collected context stays what it is, byte for byte, whatever is
//! added beside it. The constants were taken before collected context
//! existed; a change that moves one of them changes what goes out.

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
        for (prompt_name, prompt) in PROMPTS {
            for earlier in [true, false] {
                for (selection_name, selection) in SELECTIONS {
                    for instruction in [Some(SAID), None] {
                        for text in ["", SPOKEN] {
                            let block = block_of(earlier, selection, prompt);
                            let request = Request {
                                text,
                                instruction,
                                instructions: prompt,
                                known_terms: &terms,
                                misheard: &[],
                                context: block.as_ref(),
                                time_limit: None,
                            };
                            let answer = if structured {
                                json(WRITTEN)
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
fn every_request_without_collected_context_is_what_it_was() {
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

const REQUESTS: [(&str, u64); 144] = [
    (
        "structured/frame/earlier/context/said/empty",
        0x75d3ab7e71d5f64b,
    ),
    (
        "structured/frame/earlier/context/said/text",
        0xdeb2e975983e9007,
    ),
    (
        "structured/frame/earlier/context/-/empty",
        0x946c18ac56f19983,
    ),
    (
        "structured/frame/earlier/context/-/text",
        0x5b5d2448b215571a,
    ),
    (
        "structured/frame/earlier/rework/said/empty",
        0xe419cc18ef41e892,
    ),
    (
        "structured/frame/earlier/rework/said/text",
        0xa396fb8566b2aa87,
    ),
    (
        "structured/frame/earlier/rework/-/empty",
        0x946c18ac56f19983,
    ),
    ("structured/frame/earlier/rework/-/text", 0x01a76c936a116667),
    (
        "structured/frame/earlier/none/said/empty",
        0xf18952fd5ebd23cf,
    ),
    (
        "structured/frame/earlier/none/said/text",
        0x513e551d7dab4ebb,
    ),
    ("structured/frame/earlier/none/-/empty", 0x946c18ac56f19983),
    ("structured/frame/earlier/none/-/text", 0x33043f23ccd986ea),
    ("structured/frame/-/context/said/empty", 0x19dd754b834e43c0),
    ("structured/frame/-/context/said/text", 0x82829fa6faa9f5c4),
    ("structured/frame/-/context/-/empty", 0x946c18ac56f19983),
    ("structured/frame/-/context/-/text", 0x4cbed41af1112ecd),
    ("structured/frame/-/rework/said/empty", 0xe419cc18ef41e892),
    ("structured/frame/-/rework/said/text", 0xa396fb8566b2aa87),
    ("structured/frame/-/rework/-/empty", 0x946c18ac56f19983),
    ("structured/frame/-/rework/-/text", 0x01a76c936a116667),
    ("structured/frame/-/none/said/empty", 0x4b1b1c1164d06b70),
    ("structured/frame/-/none/said/text", 0xa94c37129be16c08),
    ("structured/frame/-/none/-/empty", 0x946c18ac56f19983),
    ("structured/frame/-/none/-/text", 0x9037fdc3460b3f85),
    (
        "structured/output/earlier/context/said/empty",
        0x821916dd10885c01,
    ),
    (
        "structured/output/earlier/context/said/text",
        0x38f920fd515bb47e,
    ),
    (
        "structured/output/earlier/context/-/empty",
        0x946c18ac56f19983,
    ),
    (
        "structured/output/earlier/context/-/text",
        0x830847091d45090a,
    ),
    (
        "structured/output/earlier/rework/said/empty",
        0x64bc44f714351066,
    ),
    (
        "structured/output/earlier/rework/said/text",
        0x8f44a664c1d7bf21,
    ),
    (
        "structured/output/earlier/rework/-/empty",
        0x946c18ac56f19983,
    ),
    (
        "structured/output/earlier/rework/-/text",
        0x4d9ef91eb6cf62b9,
    ),
    (
        "structured/output/earlier/none/said/empty",
        0x525c1bab4cc159f1,
    ),
    (
        "structured/output/earlier/none/said/text",
        0x89484ef065469aee,
    ),
    ("structured/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/earlier/none/-/text", 0x02523e1a54c425c2),
    ("structured/output/-/context/said/empty", 0xcac1b2169101d37a),
    ("structured/output/-/context/said/text", 0x0f82113986560b45),
    ("structured/output/-/context/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/context/-/text", 0xa9e5feacd426aced),
    ("structured/output/-/rework/said/empty", 0x64bc44f714351066),
    ("structured/output/-/rework/said/text", 0x8f44a664c1d7bf21),
    ("structured/output/-/rework/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/rework/-/text", 0x4d9ef91eb6cf62b9),
    ("structured/output/-/none/said/empty", 0x911924f2397097c2),
    ("structured/output/-/none/said/text", 0x0d2d8d0a3e68202d),
    ("structured/output/-/none/-/empty", 0x946c18ac56f19983),
    ("structured/output/-/none/-/text", 0xe580c2d2ab1aed61),
    (
        "structured/none/earlier/context/said/empty",
        0x8567633921402b4c,
    ),
    (
        "structured/none/earlier/context/said/text",
        0x49a13000b80693f2,
    ),
    (
        "structured/none/earlier/context/-/empty",
        0x946c18ac56f19983,
    ),
    ("structured/none/earlier/context/-/text", 0x7a214fe0230a2a3c),
    (
        "structured/none/earlier/rework/said/empty",
        0x01aa6dc48d118861,
    ),
    (
        "structured/none/earlier/rework/said/text",
        0x358c49a531c39930,
    ),
    ("structured/none/earlier/rework/-/empty", 0x946c18ac56f19983),
    ("structured/none/earlier/rework/-/text", 0x7a214fe0230a2a3c),
    (
        "structured/none/earlier/none/said/empty",
        0xd9425efa9db11c44,
    ),
    ("structured/none/earlier/none/said/text", 0x130ec737d5bf4a52),
    ("structured/none/earlier/none/-/empty", 0x946c18ac56f19983),
    ("structured/none/earlier/none/-/text", 0x7a214fe0230a2a3c),
    ("structured/none/-/context/said/empty", 0x7e4a59def0f3d13d),
    ("structured/none/-/context/said/text", 0x2a81dda60b052d03),
    ("structured/none/-/context/-/empty", 0x946c18ac56f19983),
    ("structured/none/-/context/-/text", 0x7a214fe0230a2a3c),
    ("structured/none/-/rework/said/empty", 0x01aa6dc48d118861),
    ("structured/none/-/rework/said/text", 0x358c49a531c39930),
    ("structured/none/-/rework/-/empty", 0x946c18ac56f19983),
    ("structured/none/-/rework/-/text", 0x7a214fe0230a2a3c),
    ("structured/none/-/none/said/empty", 0xe1a03a9366957445),
    ("structured/none/-/none/said/text", 0x31623aef8f5b207f),
    ("structured/none/-/none/-/empty", 0x946c18ac56f19983),
    ("structured/none/-/none/-/text", 0x7a214fe0230a2a3c),
    (
        "single/frame/earlier/context/said/empty",
        0x1a2ae018dba97e9b,
    ),
    ("single/frame/earlier/context/said/text", 0x0b2ffd0a951cb499),
    ("single/frame/earlier/context/-/empty", 0x946c18ac56f19983),
    ("single/frame/earlier/context/-/text", 0x6c589b5630170662),
    ("single/frame/earlier/rework/said/empty", 0xf88390937b4021c8),
    ("single/frame/earlier/rework/said/text", 0x122d3e83c7440179),
    ("single/frame/earlier/rework/-/empty", 0x946c18ac56f19983),
    ("single/frame/earlier/rework/-/text", 0x1749fff8ebdc18fd),
    ("single/frame/earlier/none/said/empty", 0xf2709ed5493cb095),
    ("single/frame/earlier/none/said/text", 0xae5cb5993cca83f7),
    ("single/frame/earlier/none/-/empty", 0x946c18ac56f19983),
    ("single/frame/earlier/none/-/text", 0x4ba42f5ef1fa8d00),
    ("single/frame/-/context/said/empty", 0xad7b6672fca647ba),
    ("single/frame/-/context/said/text", 0xd284c3152b1ee398),
    ("single/frame/-/context/-/empty", 0x946c18ac56f19983),
    ("single/frame/-/context/-/text", 0xc95b11209bee5d47),
    ("single/frame/-/rework/said/empty", 0xf88390937b4021c8),
    ("single/frame/-/rework/said/text", 0x122d3e83c7440179),
    ("single/frame/-/rework/-/empty", 0x946c18ac56f19983),
    ("single/frame/-/rework/-/text", 0x1749fff8ebdc18fd),
    ("single/frame/-/none/said/empty", 0xbed5a8d65a5f799c),
    ("single/frame/-/none/said/text", 0x6c2280885c31d0aa),
    ("single/frame/-/none/-/empty", 0x946c18ac56f19983),
    ("single/frame/-/none/-/text", 0x3b66eff270b1d6b9),
    (
        "single/output/earlier/context/said/empty",
        0xfedba0c03100d4c7,
    ),
    (
        "single/output/earlier/context/said/text",
        0xf8f39b013a316860,
    ),
    ("single/output/earlier/context/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/context/-/text", 0x5a200dc2ac771720),
    (
        "single/output/earlier/rework/said/empty",
        0x665442bd7634c110,
    ),
    ("single/output/earlier/rework/said/text", 0xa55634600967ac85),
    ("single/output/earlier/rework/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/rework/-/text", 0x8b96bffad66f8031),
    ("single/output/earlier/none/said/empty", 0xd95a359d760c8f3f),
    ("single/output/earlier/none/said/text", 0x6564aed7a9f3c126),
    ("single/output/earlier/none/-/empty", 0x946c18ac56f19983),
    ("single/output/earlier/none/-/text", 0xb20e086dcd02dca2),
    ("single/output/-/context/said/empty", 0x1959a1b572c1c98e),
    ("single/output/-/context/said/text", 0xa9007ed52e8ddc99),
    ("single/output/-/context/-/empty", 0x946c18ac56f19983),
    ("single/output/-/context/-/text", 0xfa5947e6b80ccf15),
    ("single/output/-/rework/said/empty", 0x665442bd7634c110),
    ("single/output/-/rework/said/text", 0xa55634600967ac85),
    ("single/output/-/rework/-/empty", 0x946c18ac56f19983),
    ("single/output/-/rework/-/text", 0x8b96bffad66f8031),
    ("single/output/-/none/said/empty", 0xa7444886ae6e5b10),
    ("single/output/-/none/said/text", 0x9bc62fb130e304ad),
    ("single/output/-/none/-/empty", 0x946c18ac56f19983),
    ("single/output/-/none/-/text", 0xed6cbbe0441f2339),
    ("single/none/earlier/context/said/empty", 0x14088f89b97f58d4),
    ("single/none/earlier/context/said/text", 0x7b939b42c98b35d4),
    ("single/none/earlier/context/-/empty", 0x946c18ac56f19983),
    ("single/none/earlier/context/-/text", 0x7a214fe0230a2a3c),
    ("single/none/earlier/rework/said/empty", 0xe6529fd618d10837),
    ("single/none/earlier/rework/said/text", 0x555147cfe2275d5a),
    ("single/none/earlier/rework/-/empty", 0x946c18ac56f19983),
    ("single/none/earlier/rework/-/text", 0x7a214fe0230a2a3c),
    ("single/none/earlier/none/said/empty", 0x3b14d82b5c16e55a),
    ("single/none/earlier/none/said/text", 0x8a2a11ebc7c7397e),
    ("single/none/earlier/none/-/empty", 0x946c18ac56f19983),
    ("single/none/earlier/none/-/text", 0x7a214fe0230a2a3c),
    ("single/none/-/context/said/empty", 0xfad36df38b23d397),
    ("single/none/-/context/said/text", 0xfd97acea0609dce7),
    ("single/none/-/context/-/empty", 0x946c18ac56f19983),
    ("single/none/-/context/-/text", 0x7a214fe0230a2a3c),
    ("single/none/-/rework/said/empty", 0xe6529fd618d10837),
    ("single/none/-/rework/said/text", 0x555147cfe2275d5a),
    ("single/none/-/rework/-/empty", 0x946c18ac56f19983),
    ("single/none/-/rework/-/text", 0x7a214fe0230a2a3c),
    ("single/none/-/none/said/empty", 0xc53b722b07748be9),
    ("single/none/-/none/said/text", 0xd6b10ba18ec492a1),
    ("single/none/-/none/-/empty", 0x946c18ac56f19983),
    ("single/none/-/none/-/text", 0x7a214fe0230a2a3c),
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
