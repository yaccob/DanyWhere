//! DanyWhere: what reaches the ports after a dictation's text is
//! recognized, for every combination of an end's fields as the settings
//! hold them: post-processing mode (never, on request, always), the box
//! "Post-process", a prompt of its own, what it appends (nothing, text, one
//! key, two keys, text and keys) and pasting switched off, each with
//! Accessibility, without it on the clipboard, without it waiting for the
//! service, and through DanyWhere's input method. The calls, in their order,
//! and what History keeps of where the text went, are held to
//! `end_steps_flow.golden.txt`, written against the delivery of 0.11.0,
//! before the end of a dictation ran as a sequence of steps. The pauses
//! between a paste and its keys lie inside the platform's `paste` and
//! `paste_append`, which these calls reach unchanged.
//!
//! `DANYWHERE_WRITE_GOLDEN=1` writes the file anew instead of comparing.

use super::super::fakes::{Event, FakePorts, Script};
use super::{finish, post_process_settings, snapshot_of, Access};
use danywhere_core::end_keys::EndChoice;
use danywhere_core::insertion::testing::inserted;
use danywhere_core::llm_test_server::{llm_server, POLISHED};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::settings::{AppSettings, LLMPrompt, PasteMethod, PostProcessMode};

const GOLDEN: &str = "src/dictation_tests/flow/end_steps_flow.golden.txt";
const END_ID: &str = "plain";
const PROMPT_ID: &str = "prompt_1797000000001";

/// How the text gets where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Access(Access),
    InputMethod,
}

const WAYS: [Way; 4] = [
    Way::Access(Access::With),
    Way::Access(Access::WithoutOnClipboard),
    Way::Access(Access::WithoutForService),
    Way::InputMethod,
];

const MODES: [PostProcessMode; 3] = [
    PostProcessMode::Never,
    PostProcessMode::WithInstructionKey,
    PostProcessMode::Always,
];

const APPENDS: [&str; 6] = [
    "",
    r"\s",
    "{Enter}",
    "{Tab}{Enter}",
    r" ok\n{Enter}",
    "{Shift+Enter} (sent)",
];

/// What post-processing does where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Polished,
    Failed,
}

fn settings_for(
    url: &str,
    mode: PostProcessMode,
    post_processes: bool,
    prompt: bool,
    append: &str,
    paste_method: PasteMethod,
) -> AppSettings {
    let mut settings = post_process_settings(url);
    settings.post_process_mode = mode;
    settings.paste_method = paste_method;
    settings.post_process_prompts.push(LLMPrompt {
        id: PROMPT_ID.to_string(),
        name: "Auf Englisch".to_string(),
        prompt: "Translate into English.".to_string(),
    });
    let end = settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == END_ID)
        .expect("the plain end");
    end.append_text = append.to_string();
    end.post_processes = post_processes;
    end.prompt_id = if prompt { PROMPT_ID } else { "" }.to_string();
    end.send_context = false;
    settings
}

/// The calls that deliver the text, in order, as one line each.
fn delivery_lines(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Paste {
                text, append_text, ..
            } => Some(format!("paste {text:?} + {append_text:?}")),
            Event::LeftOnClipboard(text) => Some(format!("left on clipboard {text:?}")),
            Event::PutOnClipboard(text) => Some(format!("put on clipboard {text:?}")),
            Event::ServiceInserted(text) => Some(format!("service {text:?}")),
            Event::InputMethod(call) => Some(format!("input method {call:?}")),
            Event::KeyWindow => Some("key window".to_string()),
            Event::PressKeys(keys) => Some(format!("press keys {keys:?}")),
            Event::Raise(notice) => Some(format!("notice {:?}", notice.code)),
            Event::Complete(outcome, _) => Some(format!("complete {outcome:?}")),
            _ => None,
        })
        .collect()
}

fn run_one(
    way: Way,
    mode: PostProcessMode,
    post_processes: bool,
    prompt: bool,
    append: &str,
    paste_method: PasteMethod,
    outcome: Outcome,
) -> Vec<String> {
    let post_process = mode.post_processes(post_processes);
    let url = if post_process && outcome == Outcome::Polished {
        llm_server(vec![("200 OK", POLISHED)]).0
    } else {
        danywhere_core::llm_test_server::no_server()
    };
    let mut settings = settings_for(&url, mode, post_processes, prompt, append, paste_method);
    let access = match way {
        Way::Access(access) => access,
        Way::InputMethod => Access::With,
    };
    settings = access.settings(settings);
    let mut script = access.script(Script::default());
    if way == Way::InputMethod {
        script.input_method_added = true;
        script.input_method_insert = inserted();
        script.service_available = true;
    }
    if post_process && outcome == Outcome::Failed {
        script.post_process_fails =
            Some(PostProcessFailure::new(&settings, FailureReason::Timeout));
    }
    let ports = FakePorts::new(script);
    let choice = EndChoice::Key(END_ID.to_string());
    finish(&ports, snapshot_of(settings, None, choice));
    let mut lines = delivery_lines(&ports.take_events());
    let delivered = ports
        .entries()
        .first()
        .and_then(|entry| entry.dictation.as_ref())
        .and_then(|record| record.delivered.clone());
    lines.push(match delivered {
        Some(delivered) => format!(
            "history {:?} {:?} + {:?} {:?}",
            delivered.way, delivered.text, delivered.append_text, delivered.paste_method
        ),
        None => "history nothing".to_string(),
    });
    lines
}

/// Every combination, one block each.
fn every_combination() -> String {
    let mut out = String::new();
    for way in WAYS {
        for mode in MODES {
            for post_processes in [false, true] {
                for prompt in [false, true] {
                    for append in APPENDS {
                        for paste_method in [PasteMethod::CtrlV, PasteMethod::None] {
                            let outcomes: &[Outcome] = if mode.post_processes(post_processes) {
                                &[Outcome::Polished, Outcome::Failed]
                            } else {
                                &[Outcome::Polished]
                            };
                            for &outcome in outcomes {
                                out.push_str(&format!(
                                    "## {way:?} {mode:?} box={post_processes} prompt={prompt} append={append:?} paste={paste_method:?} {outcome:?}\n"
                                ));
                                for line in run_one(
                                    way,
                                    mode,
                                    post_processes,
                                    prompt,
                                    append,
                                    paste_method,
                                    outcome,
                                ) {
                                    out.push_str(&line);
                                    out.push('\n');
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn every_end_of_the_settings_reaches_the_ports_as_in_0_11_0() {
    let got = every_combination();
    if std::env::var_os("DANYWHERE_WRITE_GOLDEN").is_some() {
        std::fs::write(GOLDEN, &got).expect("write the golden file");
        return;
    }
    let want = std::fs::read_to_string(GOLDEN).expect("the golden file");
    if got != want {
        let first = got
            .lines()
            .zip(want.lines())
            .position(|(got, want)| got != want)
            .unwrap_or(got.lines().count().min(want.lines().count()));
        let context = |text: &str| {
            text.lines()
                .skip(first.saturating_sub(6))
                .take(10)
                .collect::<Vec<_>>()
                .join("\n")
        };
        panic!(
            "differs from {GOLDEN} at line {}:\n--- got\n{}\n--- want\n{}",
            first + 1,
            context(&got),
            context(&want)
        );
    }
}
