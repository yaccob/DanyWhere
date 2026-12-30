//! DanyWhere: what the prompt editor says goes along with a prompt
//! (`danywhere_core::prompt_along`) against what the dictations of the
//! same profile send, over many made-up installations: keys, modes, a
//! workflow changed in the diagram, templates, providers with and without
//! an answer's schema, a server, collected pieces, word lists and earlier
//! dictations, on each system's keys. Every end is found by playing the
//! workflow's keys and commands (`workflow::run::step`), and every end's
//! dictation runs as a whole against a server on this computer that keeps
//! the request. Every text and name is invented.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::Mutex;

use super::pause_before_instruction_flow::section_with_voice;
use super::*;
use danywhere_core::app_profiles::DictationProfile;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::dictation_flow::instruction::{at_the_end, begin_from_rest, FromRest};
use danywhere_core::dictation_snapshot::build_followed_spoken;
use danywhere_core::llm_test_server::{http_server_answering, Reply};
use danywhere_core::post_process_job::{Job, JobDone};
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::ServerPostProcessing;
use danywhere_core::profile_layers::Scope;
use danywhere_core::prompt_along::{along_in_scope, Along, AlongKind, Collected, Placeholders};
use danywhere_core::prompt_library::PromptOrderEntry;
use danywhere_core::server_protocol::{OfferedLlm, PostProcessOffer};
use danywhere_core::settings::{
    get_default_settings_for, KeyboardImplementation, LLMPrompt, PostProcessMode, SystemFacts,
};
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::ends::{ends_taken, Said};
use danywhere_core::workflow::registration::registered_in;
use danywhere_core::workflow::run::{next_due, step, Event as Played, Position};
use danywhere_core::workflow::templates::Template;
use danywhere_core::workflow::{
    make, page, stored, Action, Followed, Made, Origin, PiecesOverride, RuleOverride, Step,
    OTHER_KEY, REST, TOGGLE, TOGGLE_POST_PROCESS,
};
use danywhere_llm::flow::{Answer, AnswerForm, AskError, Model};

/// Near the term "Zlabinger" and near the name "Vozniak" of [`PIECE`].
const DICTATED: &str = "Frau Slabinger trifft Herrn Wosniak.";
const SAID_THEN: &str = "mach es kürzer für Frau Slabinger und Herrn Wosniak";
const EARLIER: &str = "Das Treffen ist im Mai";
const PIECE: &str = "Mit freundlichen Grüßen, Bartosz Vozniak";
const TEXT_PIECE: &str = "Der Zug fährt um sieben";
const TERM: &str = "Zlabinger";
const NAME: &str = "Vozniak";
const EDITED: &str = "Verbessere die Grammatik.";
const EDITED_OWN_FORM: &str = "Verbessere die Grammatik hierin:\n${output}";
const BESIDE: &str = "Schreib kurze Absätze.";
const OF_A_STEP: &str = "Übersetze es ins Finnische.";
const OF_ANOTHER_STEP: &str = "Fasse es in einem Satz zusammen.";
const KEY: &str = "sk-geheim-4711";
const WORK: &str = "profile_1795300000001";

fn placeholders() -> Placeholders {
    Placeholders {
        dictation: DICTATED.to_string(),
        earlier: EARLIER.to_string(),
        piece: PIECE.to_string(),
        text_piece: TEXT_PIECE.to_string(),
        name: NAME.to_string(),
        app: "Mail".to_string(),
        instruction: SAID_THEN.to_string(),
    }
}

/// Choices that come out the same in every run.
struct Pick(u64);

impl Pick {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn of<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

/// One made-up installation, the page's scope and the prompt in its editor.
struct Case {
    stored: AppSettings,
    scope: Scope,
    platform: KeyPlatform,
    prompt: &'static str,
    text: bool,
    disabled: bool,
    context: bool,
    server: bool,
    /// What it has, for a failure's message.
    says: Vec<String>,
}

fn is_post_processing(step: &Step) -> bool {
    matches!(
        step.action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

fn case(pick: &mut Pick, url: &str) -> Case {
    let mut says = Vec::new();
    let platform = pick.of(&[KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux]);
    says.push(format!("{platform:?}"));
    let mut settings = get_default_settings_for(&SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    });
    settings.keyboard_implementation = if pick.one_in(5) {
        KeyboardImplementation::Tauri
    } else {
        KeyboardImplementation::HandyKeys
    };
    // The keys: a new installation's, or several with boxes of their own.
    if pick.one_in(2) {
        let key = |id: &str, shortcut: &str, pick: &mut Pick| EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            send_context: pick.one_in(2),
            send_collected_context: pick.one_in(2),
            post_processes: pick.one_in(2),
            ..EndKey::default()
        };
        settings.end_keys = vec![
            key("one", "ctrl+alt+e", pick),
            key("two", "ctrl+alt+o", pick),
        ];
        settings.hold_keys = vec![key("hold", "ctrl+alt+h", pick)];
        settings.instruction_keys = if pick.one_in(3) {
            Vec::new()
        } else {
            vec![key("tab", "ctrl+alt+i", pick)]
        };
        says.push("own keys".to_string());
    }
    settings.post_process_mode = pick.of(&[
        PostProcessMode::Always,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Never,
    ]);
    says.push(format!("{:?}", settings.post_process_mode));

    // Who is asked.
    let provider = pick.of(&["openai", "openai", "anthropic", "openrouter"]);
    settings.post_process_provider_id = provider.to_string();
    for one in settings.post_process_providers.iter_mut() {
        one.base_url = url.to_string();
        if provider == "openai" && one.id == provider {
            one.supports_structured_output = pick.one_in(2);
            says.push(format!("schema {}", one.supports_structured_output));
        }
    }
    let model = if provider == "openrouter" {
        "anthropic/claude-made-up"
    } else {
        "model"
    };
    settings
        .post_process_models
        .insert(provider.to_string(), model.to_string());
    settings
        .post_process_api_keys
        .insert(provider.to_string(), KEY.to_string());
    settings.post_process_setup.finished = true;
    let server = pick.one_in(4);
    if server {
        settings.server_address = "wss://server.example:8443".to_string();
        settings.server_post_processing = if provider == "openai" && pick.one_in(2) {
            ServerPostProcessing::Forward
        } else {
            ServerPostProcessing::Model {
                id: SERVER_MODEL.to_string(),
            }
        };
        says.push(format!("{:?}", settings.server_post_processing));
    }
    says.push(provider.to_string());

    // The prompts: the edited one, active, and sometimes one beside it.
    let prompt = if pick.one_in(3) {
        EDITED_OWN_FORM
    } else {
        EDITED
    };
    let prompt_of = |id: &str, name: &str, text: &str| LLMPrompt {
        id: id.to_string(),
        name: name.to_string(),
        prompt: text.to_string(),
    };
    settings.post_process_prompts = vec![
        prompt_of("edited", "Grammatik", prompt),
        prompt_of("beside", "Absätze", BESIDE),
        prompt_of("step", "Finnisch", OF_A_STEP),
        prompt_of("another", "Kurz", OF_ANOTHER_STEP),
    ];
    settings.post_process_prompt_order = vec![
        PromptOrderEntry::new("edited", true),
        PromptOrderEntry::new("beside", pick.one_in(2)),
        PromptOrderEntry::new("step", false),
        PromptOrderEntry::new("another", false),
    ];
    if prompt == EDITED_OWN_FORM {
        says.push("own form".to_string());
    }
    settings.custom_words = if pick.one_in(2) {
        vec![TERM.to_string(), "Quitzow".to_string()]
    } else {
        Vec::new()
    };
    settings.post_process_request_id = "abc123".to_string();
    settings.app_language = "de".to_string();

    // Their place: the defaults, or a profile that follows them or not.
    ensure_profiles(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    let scope = if pick.one_in(3) {
        let values = settings.default_values.clone().unwrap();
        settings
            .profiles
            .push(danywhere_core::profiles::Profile::new(WORK, "Work", values));
        says.push("a profile".to_string());
        Scope::Profile {
            id: WORK.to_string(),
        }
    } else {
        Scope::Defaults
    };
    stored::settle(&mut settings, platform, None);
    for _ in 0..pick.below(4) {
        if let Some(change) = changed(pick, &mut settings, &scope, platform) {
            says.push(change);
        }
    }
    let text = pick.one_in(3);
    let case = Case {
        stored: settings,
        scope,
        platform,
        prompt,
        text,
        disabled: !text && pick.one_in(3),
        context: pick.one_in(2),
        server,
        says,
    };
    Case {
        says: [
            case.says,
            vec![format!(
                "text {} disabled {} context {}",
                case.text, case.disabled, case.context
            )],
        ]
        .concat(),
        ..case
    }
}

/// One change of the workflow as the page "Workflows" makes it; `None`
/// where the page refuses it or there is nothing to change.
fn changed(
    pick: &mut Pick,
    settings: &mut AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Option<String> {
    let which = pick.below(9);
    if which == 1 {
        no_end_post_processes(settings, scope, platform)?;
        return Some("no end post-processes".to_string());
    }
    if which == 0 {
        let template = pick.of(&Template::ALL);
        page::apply_template(settings, scope, template, platform).ok()?;
        stored::settle(settings, platform, None);
        return Some(format!("{template:?}"));
    }
    let ends = ends_of(settings, scope, platform)?;
    let end = &pick.of(&ends);
    let set = |change: &dyn Fn(&mut Step)| {
        let mut steps = steps_of(end);
        for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
            change(step);
        }
        Edit::SetStepsOfEnd {
            exit: end.id.clone(),
            steps,
        }
    };
    let flag = pick.one_in(2);
    let rule = PiecesOverride {
        text: Some(RuleOverride {
            along: Some(flag),
            ..RuleOverride::default()
        }),
        context: Some(RuleOverride {
            along: Some(pick.one_in(2)),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    };
    let (edit, says) = match which {
        2 => (without(end), format!("{} doesn't post-process", end.id)),
        3 => {
            let id = pick.of(&["step", "another"]);
            (
                set(&|step| step.prompt_id = Some(id.to_string())),
                format!("{} names {id}", end.id),
            )
        }
        4 => (
            set(&|step| step.earlier_dictations = Some(flag)),
            format!("{} earlier {flag}", end.id),
        ),
        5 => {
            let mut steps = steps_of(end);
            // After a spoken instruction the box is stored and doesn't run.
            if steps.iter().any(is_post_processing) {
                return None;
            }
            let at = steps
                .iter()
                .position(|step| step.action == Action::Recognize)?;
            steps.retain(|step| step.action != Action::CheckNames);
            steps.insert(at + 1, Step::of(Action::PostProcess));
            (
                Edit::SetStepsOfEnd {
                    exit: end.id.clone(),
                    steps,
                },
                format!("{} post-processes", end.id),
            )
        }
        6 => (
            Edit::SetPiecesOfEnd {
                exit: end.id.clone(),
                pieces: Some(rule.clone()),
            },
            format!("{} pieces {rule:?}", end.id),
        ),
        7 => (
            Edit::SetEarlierDictations { value: flag },
            format!("earlier {flag} everywhere"),
        ),
        _ => (
            Edit::SetDefaultPieces {
                pieces: rule.clone(),
            },
            format!("pieces {rule:?} everywhere"),
        ),
    };
    edited(settings, scope, platform, edit)?;
    Some(says)
}

/// The ends of `scope`'s workflow, one exit of a key each, as the page shows
/// them: what a command from outside does it can't change.
fn ends_of(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Option<Vec<page::EditableExit>> {
    let mut seen = HashSet::new();
    Some(
        page::editing(settings, scope, platform)?
            .exits
            .into_iter()
            .filter(|exit| {
                let mut end = exit.end.iter().filter(|_| exit.on != "command");
                end.any(|end| seen.insert(end.clone()))
            })
            .collect(),
    )
}

fn steps_of(exit: &page::EditableExit) -> Vec<Step> {
    serde_json::from_value(exit.steps.clone()).unwrap()
}

/// The change that takes post-processing off `exit`.
fn without(exit: &page::EditableExit) -> Edit {
    Edit::SetStepsOfEnd {
        exit: exit.id.clone(),
        steps: steps_of(exit)
            .into_iter()
            .filter(|step| !is_post_processing(step))
            .collect(),
    }
}

/// Takes post-processing off every end in the diagram.
fn no_end_post_processes(
    settings: &mut AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Option<()> {
    let exits = page::editing(settings, scope, platform)?.exits;
    let ends = exits.iter().filter(|exit| exit.end.is_some());
    let edits = ends.map(without).collect();
    edited(settings, scope, platform, Edit::Several { edits })
}

/// Takes every box of an end shortcut out of the diagram of `case`; `None`
/// where the page refuses it: a template's recording of a spoken instruction
/// from rest, which no command ends, would have no way to rest then.
fn no_end_shortcut_has_a_box(case: &mut Case) -> Option<()> {
    let edits = page::editing(&case.stored, &case.scope, case.platform)?
        .exits
        .into_iter()
        .filter(|exit| exit.on == "press" && exit.end.is_some())
        .map(|exit| Edit::RemoveExit { exit: exit.id })
        .collect();
    case.says.push("no end shortcut's box".to_string());
    edited(
        &mut case.stored,
        &case.scope,
        case.platform,
        Edit::Several { edits },
    )
}

/// Makes `edit` as the page does; `None` where the page refuses it.
fn edited(
    settings: &mut AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
    edit: Edit,
) -> Option<()> {
    let edit = serde_json::to_value(edit).unwrap();
    page::edit(settings, scope, &edit, platform).ok()?;
    stored::settle(settings, platform, None);
    Some(())
}

/// One way a recording ends: as what, whether a spoken instruction was
/// recorded, and whether a command from outside ended it.
#[derive(Debug, Clone, PartialEq)]
struct Ended {
    choice: EndChoice,
    said: Option<Said>,
    by_command: bool,
}

/// Every end the keys and commands of `made`'s workflow come to, played
/// from rest: each registered combination pressed and let go of, before and
/// after its hold time, and both commands.
fn ends_played(made: &Made, platform: KeyPlatform, library: KeyboardImplementation) -> Vec<Ended> {
    #[derive(Clone)]
    struct At {
        position: Position,
        now: u64,
        records: bool,
        said: Option<Said>,
    }
    let workflow = &made.workflow;
    let mut ends: Vec<Ended> = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([At {
        position: Position::rest(),
        now: 0,
        records: false,
        said: None,
    }]);
    let at_rest: Vec<String> = registered_in(workflow, REST, platform, library)
        .into_iter()
        .map(|registered| registered.combo)
        .collect();
    while let Some(at) = queue.pop_front() {
        let mut held: Vec<(String, bool)> = at
            .position
            .held
            .iter()
            .map(|held| (held.keys.clone(), held.passed))
            .collect();
        held.sort();
        if !seen.insert((at.position.circle, held, at.records, at.said)) {
            continue;
        }
        let here: Vec<String> = registered_in(workflow, at.position.circle, platform, library)
            .into_iter()
            .map(|registered| registered.combo)
            .collect();
        let presses: BTreeSet<&String> = at_rest
            .iter()
            .chain(&here)
            .filter(|keys| *keys != OTHER_KEY)
            .collect();
        let due = next_due(workflow, &at.position);
        let mut events: Vec<(Played, u64)> = Vec::new();
        if at.position.held.len() < 3 {
            events.extend(presses.iter().map(|keys| (Played::Press(keys), at.now)));
        }
        let down: Vec<String> = at
            .position
            .held
            .iter()
            .map(|held| held.keys.clone())
            .collect();
        events.extend(down.iter().map(|keys| (Played::Release(keys), at.now)));
        events.extend(due.map(|due| (Played::Tick, due)));
        events.push((Played::Command(TOGGLE), at.now));
        events.push((Played::Command(TOGGLE_POST_PROCESS), at.now));
        for (event, now) in events {
            let ran = step(workflow, &at.position, event, now);
            let mut next = At {
                position: ran.position,
                now,
                ..at.clone()
            };
            for exit in ran.taken {
                let has = |action: Action| exit.steps.iter().any(|step| step.action == action);
                if has(Action::DiscardRecording) {
                    next.records = false;
                    next.said = None;
                } else if has(Action::StopRecording) && !has(Action::StartInstruction) {
                    let Some(Origin::Ends(choice)) = made.origins.get(&exit.id) else {
                        panic!("{exit:?} ends as nothing");
                    };
                    let ended = Ended {
                        choice: choice.clone(),
                        said: next.said,
                        by_command: matches!(event, Played::Command(_)),
                    };
                    if !ends.contains(&ended) {
                        ends.push(ended);
                    }
                    next.records = false;
                    next.said = None;
                }
                if has(Action::StartInstruction) {
                    next.said = Some(if next.records {
                        Said::AfterDictation
                    } else {
                        Said::Alone
                    });
                    next.records = true;
                } else if has(Action::StartRecording) || has(Action::StartSecret) {
                    next.records = true;
                }
                if exit.to == REST {
                    next.records = false;
                    next.said = None;
                }
            }
            queue.push_back(next);
        }
    }
    ends
}

/// A model that keeps what it is asked, for a job a server got.
struct Keeping {
    structured: bool,
    asked: Mutex<Vec<String>>,
}

impl Keeping {
    fn keep(&self, asked: String) -> Result<Answer, AskError> {
        self.asked.lock().unwrap().push(asked);
        Ok(Answer {
            content: Some("polished".to_string()),
            effort_ignored: false,
            form: AnswerForm::Text,
        })
    }
}

impl Model for Keeping {
    fn provider_id(&self) -> &str {
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID
    }

    fn structured(&self) -> bool {
        self.structured
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        _schema: serde_json::Value,
        _answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.keep(format!("{system}\n\n{user}"))
    }

    async fn ask(&self, message: String, _answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.keep(message)
    }
}

/// What a server asks its model for `job`.
fn asked_by_the_server(job: &Job, structured: bool) -> String {
    let model = Keeping {
        structured,
        asked: Mutex::default(),
    };
    danywhere_core::runtime::block_on(danywhere_llm::flow::run_job(job, &model));
    let asked = model.asked.into_inner().unwrap();
    asked.into_iter().next().expect("the server asks its model")
}

/// The words of a request's messages, without their roles.
fn words_of(request: &serde_json::Value) -> String {
    let content = |message: &serde_json::Value| match &message["content"] {
        serde_json::Value::String(text) => text.clone(),
        other => other
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let system = request["system"].as_str().map(str::to_string);
    system
        .into_iter()
        .chain(
            request["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(content),
        )
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The provider's requests so far, whole.
type Requests = Arc<Mutex<Vec<serde_json::Value>>>;

/// The snapshot a dictation of `case` ends with as `ended`, as the app
/// takes it, with what it takes from `collection`.
fn snapshot_at(
    case: &Case,
    ended: &Ended,
    collection: &dyn danywhere_core::context_collection::CollectedPieces,
) -> DictationSnapshot {
    // The profile in use has no values of its own (`CurrentDictation::own`),
    // and its recording followed its workflow.
    let values = stored::followed(
        &case.stored,
        danywhere_core::dictation_key_inserts::values_of_scope(&case.stored, Some(&case.scope)),
    );
    let layer = match &case.scope {
        Scope::Defaults => DEFAULT_PROFILE_ID.to_string(),
        Scope::Profile { id } => id.clone(),
    };
    let followed = Followed {
        layer: layer.clone(),
        kept: Arc::new(make(
            &values,
            case.stored.hold_threshold_ms,
            case.platform,
            case.stored.keyboard_implementation,
        )),
        ended: None,
    };
    build_followed_spoken(
        SnapshotInputs {
            recording_began_ms: BEGAN,
            stored: &case.stored,
            own_profile: (layer != DEFAULT_PROFILE_ID).then(|| DictationProfile {
                id: layer.clone(),
                values: values.clone(),
            }),
            end: &ended.choice,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: collection,
        },
        Some(&followed),
        ended.said.is_some(),
    )
}

/// Runs the dictation of `case` that ends as `ended`, with nothing said
/// before the instruction where `silent`; what the model was asked, `None`
/// where nobody was.
fn sent(case: &Case, ended: &Ended, silent: bool, requests: &Requests) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let mut pieces = Vec::new();
    if case.text || case.disabled {
        pieces.push((TEXT_PIECE, Role::Text, BEGAN + 1));
    }
    if case.context {
        pieces.push((PIECE, Role::Context, BEGAN - 4_000));
    }
    let collection = collection_with(dir.path(), &pieces);
    if case.disabled {
        let ids: Vec<String> = collection
            .pieces()
            .into_iter()
            .filter(|piece| piece.role == Role::Text)
            .map(|piece| piece.id)
            .collect();
        collection.disable_after_use(&ids).unwrap();
    }

    // An earlier dictation in the same window.
    let ports = FakePorts::new(Script {
        transcription: Ok(EARLIER.to_string()),
        window: Some(notes_window().into()),
        ..Script::default()
    });
    let mut before = post_process_settings("");
    before.post_process_mode = PostProcessMode::Never;
    finish(&ports, snapshot_with(before));
    ports.take_events();

    let server = case.server.then(|| {
        let server = FakeServer::default();
        server.connected(
            "server",
            PostProcessOffer {
                models: vec![OfferedLlm {
                    id: SERVER_MODEL.to_string(),
                }],
                forwards: vec!["openai".to_string()],
                knows: PostProcessOffer::known_requirements(),
                ..Default::default()
            },
        );
        server.answers(Ok(JobDone {
            text: "polished".to_string(),
            ..Default::default()
        }));
        server
    });
    ports.set_script(Script {
        split: Some(tone(if silent { 0 } else { 8_000 })),
        recording: Some(match ended.said {
            Some(Said::Alone) => section_with_voice(48_000, 120),
            _ => tone(8_000),
        }),
        transcription: Ok(DICTATED.to_string()),
        instruction: Ok(SAID_THEN.to_string()),
        window: Some(notes_window().into()),
        own_sound_ms: Some(590),
        server_session: server.clone(),
        ..Script::default()
    });
    let ports = ports.with_collection(collection.clone());

    let snapshot = snapshot_at(case, ended, collection.as_ref());
    let slot = slot();
    match ended.said {
        None => {}
        Some(Said::AfterDictation) => assert!(begin(
            &ports,
            slot,
            Cut {
                session: 1,
                binding_id: START,
                key_id: "instruction_1795300000001",
                pressed_at: Instant::now(),
                settings: case.stored.clone(),
                use_streaming_overlay: false,
                sends_context: false,
                sends_collected: false,
            },
        )),
        Some(Said::Alone) => assert!(begin_from_rest(
            &ports,
            slot,
            FromRest {
                session: 1,
                binding_id: START,
                goes: danywhere_core::collected_pill::Goes {
                    text: true,
                    context: true,
                },
            },
        )),
    }
    let (snapshot, pending) = at_the_end(snapshot, slot.take(1, START));
    requests.lock().unwrap().clear();
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: pending.map(|pending| pending.into_part()),
        },
        ports.clone(),
    ));
    if let Some((_, job, _)) = server.and_then(|server| server.ran().into_iter().next()) {
        let own = matches!(
            case.stored.server_post_processing,
            ServerPostProcessing::Model { .. }
        );
        let schema = case
            .stored
            .post_process_providers
            .iter()
            .find(|provider| provider.id == case.stored.post_process_provider_id)
            .is_some_and(|provider| provider.supports_structured_output);
        return Some(asked_by_the_server(&job, own || schema));
    }
    let requests = requests.lock().unwrap();
    requests.first().map(words_of)
}

/// The parts that stand in `request`, told by what each holds.
fn kinds_in(request: &str) -> Vec<AlongKind> {
    let line = |text: &str| request.lines().any(|line| line.trim() == text);
    let has = |text: &str| request.contains(text);
    [
        (AlongKind::Introduction, has("<section id=")),
        (AlongKind::Terms, line(TERM)),
        (AlongKind::PieceNames, line(NAME)),
        (AlongKind::EarlierDictations, has(EARLIER)),
        (AlongKind::Dictation, has(DICTATED)),
        (AlongKind::Pieces, has(PIECE) || has(TEXT_PIECE)),
        (
            AlongKind::StepPrompts,
            has(OF_A_STEP) || has(OF_ANOTHER_STEP),
        ),
        (AlongKind::Instruction, has(SAID_THEN)),
    ]
    .into_iter()
    .filter_map(|(kind, there)| there.then_some(kind))
    .collect()
}

/// Whether `line` holds something of the person's own or of the texts a
/// dictation takes, rather than only DanyWhere's words around them, which
/// read a little differently after a spoken instruction
/// (`danywhere_core::prompt_along`).
fn is_the_persons(line: &str) -> bool {
    [
        DICTATED,
        SAID_THEN,
        EARLIER,
        PIECE,
        TEXT_PIECE,
        TERM,
        NAME,
        EDITED,
        BESIDE,
        OF_A_STEP,
        OF_ANOTHER_STEP,
        "Quitzow",
        "Mail",
        "Grammatik",
        "Absätze",
        "Finnisch",
        "Kurz",
    ]
    .iter()
    .any(|text| line.contains(text))
}

/// The lines of `words` that say something, a part's number and the like
/// left open.
fn lines_of(words: &str) -> Vec<String> {
    words
        .lines()
        .map(|line| {
            let mut out = String::new();
            for char in line.trim().chars() {
                if !char.is_ascii_digit() {
                    out.push(char);
                } else if !out.ends_with('#') {
                    out.push('#');
                }
            }
            out
        })
        .filter(|line| !line.is_empty())
        .collect()
}

/// `request` without the sections of the profile's own prompts.
fn without_prompts(request: &str) -> String {
    request
        .split("\n\n<section ")
        .filter(|section| {
            !section
                .lines()
                .next()
                .unwrap_or("")
                .contains("name=\"instructions\"")
        })
        .collect::<Vec<_>>()
        .join("\n\n<section ")
}

#[derive(Default)]
struct Found {
    cases: usize,
    changed: usize,
    ends: usize,
    requests: usize,
    /// What the page doesn't name but a dictation sends, and the like, by
    /// what it is.
    wrong: std::collections::BTreeMap<&'static str, Vec<String>>,
}

impl Found {
    fn wrong(&mut self, what: &'static str, says: String) {
        self.wrong.entry(what).or_default().push(says);
    }
}

fn compare(case: &Case, requests: &Requests, found: &mut Found) {
    let along: Along = along_in_scope(
        &case.stored,
        &case.scope,
        case.prompt,
        &placeholders(),
        Collected {
            text: case.text,
            disabled_text: case.disabled,
            context: case.context,
        },
        case.platform,
    );
    let named: Vec<AlongKind> = along.parts.iter().map(|part| part.kind).collect();
    let words: HashSet<String> = along
        .parts
        .iter()
        .flat_map(|part| lines_of(&part.words))
        .chain(lines_of(case.prompt))
        .collect();
    let values = stored::followed(
        &case.stored,
        danywhere_core::dictation_key_inserts::values_of_scope(&case.stored, Some(&case.scope)),
    );
    let library = case.stored.keyboard_implementation;
    let kept = make(
        &values,
        case.stored.hold_threshold_ms,
        case.platform,
        library,
    );
    let ends = ends_played(&kept.made, case.platform, library);
    let says = |what: String| format!("{what}\n    {}", case.says.join(", "));

    // The ends the page goes by are those the keys come to.
    let heard = danywhere_core::workflow::registration::heard(
        &kept.values,
        &kept.made,
        case.platform,
        library,
    );
    let taken: Vec<Ended> = ends_taken(&kept.made, &heard)
        .into_iter()
        .map(|end| Ended {
            choice: end.choice.clone(),
            said: end.said,
            by_command: end.by_command(),
        })
        .collect();
    for end in ends.iter().filter(|end| !taken.contains(end)) {
        found.wrong("an end the page misses", says(format!("{end:?}")));
    }
    for end in taken.iter().filter(|end| !ends.contains(end)) {
        found.wrong("an end no key comes to", says(format!("{end:?}")));
    }

    let mut ever: Vec<AlongKind> = Vec::new();
    let mut by_key: Vec<AlongKind> = Vec::new();
    let mut lines_sent: HashSet<String> = HashSet::new();
    let mut ran: Vec<(EndChoice, Option<Said>, bool)> = Vec::new();
    let mut ends = ends;
    ends.sort_by_key(|end| end.by_command);
    for end in &ends {
        if ran.contains(&(end.choice.clone(), end.said, false)) {
            continue;
        }
        ran.push((end.choice.clone(), end.said, false));
        found.ends += 1;
        for silent in [false, true] {
            if silent && end.said != Some(Said::AfterDictation) {
                continue;
            }
            let Some(request) = sent(case, end, silent, requests) else {
                continue;
            };
            found.requests += 1;
            let what = |what: String| says(format!("{what}, sent by {end:?}, silent {silent}"));
            for secret in [KEY, "127.0.0.1", "server.example", "Notes.txt", "TextEdit"] {
                if request.contains(secret) {
                    found.wrong("a request with a secret", what(secret.to_string()));
                }
            }
            let kinds = kinds_in(&request);
            if !along.post_processes {
                found.wrong("nothing is said to go", what(format!("{kinds:?}")));
                continue;
            }
            if !end.by_command {
                by_key.extend(kinds.iter().copied());
            }
            // An instruction with nothing to work on has nothing to put in
            // `${output}`'s place and goes in the fixed form
            // (`reply_check::stands_alone`).
            let alone = along.own_form
                && !kinds.contains(&AlongKind::Dictation)
                && !kinds.contains(&AlongKind::Pieces);
            for kind in &kinds {
                if !named.contains(kind) {
                    if alone && *kind == AlongKind::Introduction {
                        continue;
                    }
                    found.wrong(
                        "a part isn't named",
                        what(format!("{kind:?}, named {named:?}")),
                    );
                }
            }
            for line in lines_of(&without_prompts(&request)) {
                if !alone && is_the_persons(&line) && !words.contains(&line) {
                    found.wrong(
                        "a line isn't shown",
                        what(line.chars().take(160).collect::<String>()),
                    );
                }
                lines_sent.insert(line);
            }
            ever.extend(kinds);
        }
    }
    for part in &along.parts {
        for secret in [KEY, "127.0.0.1", "server.example"] {
            if part.words.contains(secret) {
                found.wrong("a secret is shown", says(secret.to_string()));
            }
        }
        if !ever.contains(&part.kind) {
            found.wrong("a part never goes", says(format!("{:?}", part.kind)));
        }
        if part.only_by_command != (!along.command_only && !by_key.contains(&part.kind)) {
            found.wrong(
                "who sends a part",
                says(format!(
                    "{:?} only by a command: {}",
                    part.kind, part.only_by_command
                )),
            );
        }
        // Of the terms only those near the text go, as the part says.
        if part.kind != AlongKind::Terms {
            for line in lines_of(&part.words) {
                if !lines_sent.contains(&line) {
                    found.wrong(
                        "a line shown never goes",
                        says(format!("{:?}: {line}", part.kind)),
                    );
                }
            }
        }
    }
    if along.post_processes && along.command_only != by_key.is_empty() {
        found.wrong(
            "commands alone",
            says(format!(
                "command_only {}, by a key {by_key:?}",
                along.command_only
            )),
        );
    }
}

/// How many installations are made up from each of [`SEEDS`], on a thread of
/// its own; for a wide comparison take 100 and eight seeds (two minutes).
const CASES: usize = 5;
const SEEDS: [u64; 4] = [7, 14, 25, 35];

/// Compares [`CASES`] installations made up from `seed`, against a server
/// of their own; `without_end_boxes`: with every end shortcut's box taken out
/// of the diagram beside the other changes.
fn compared(seed: u64, without_end_boxes: bool) -> Found {
    let requests: Requests = Arc::default();
    let kept = Arc::clone(&requests);
    let url = http_server_answering(move |request| {
        kept.lock()
            .unwrap()
            .push(serde_json::from_str(&request.body).unwrap_or(serde_json::Value::Null));
        Some(Reply::whole("200 OK", "application/json", POLISHED))
    });
    let mut pick = Pick(seed);
    let mut found = Found::default();
    for _ in 0..CASES {
        let mut case = case(&mut pick, &url);
        if without_end_boxes && no_end_shortcut_has_a_box(&mut case).is_none() {
            continue;
        }
        found.cases += 1;
        found.changed += usize::from(
            page::editing(&case.stored, &case.scope, case.platform)
                .is_some_and(|editing| editing.changed),
        );
        compare(&case, &requests, &mut found);
    }
    found
}

#[test]
fn what_the_prompt_editor_names_is_what_the_dictations_of_the_profile_send() {
    compare_all(false);
}

/// Then the commands from outside follow the hold shortcuts' boxes, or send
/// nothing (`workflow::stored::no_exit`), and the page says the same.
#[test]
fn without_an_end_shortcut_s_box_it_still_names_what_the_dictations_send() {
    compare_all(true);
}

fn compare_all(without_end_boxes: bool) {
    let started = Instant::now();
    let threads: Vec<_> = SEEDS
        .into_iter()
        .map(|seed| std::thread::spawn(move || compared(seed, without_end_boxes)))
        .collect();
    let mut found = Found::default();
    for thread in threads {
        let one = thread.join().expect("the comparison runs");
        found.cases += one.cases;
        found.changed += one.changed;
        found.ends += one.ends;
        found.requests += one.requests;
        for (what, all) in one.wrong {
            found.wrong.entry(what).or_default().extend(all);
        }
    }
    println!(
        "{} installations, {} with a changed workflow, {} ends, {} requests in {:?}",
        found.cases,
        found.changed,
        found.ends,
        found.requests,
        started.elapsed()
    );
    for (what, all) in &found.wrong {
        println!("== {what}: {}", all.len());
        for one in all.iter().take(4) {
            println!("  - {one}");
        }
    }
    assert!(found.requests > found.cases, "the dictations are asked");
    if without_end_boxes {
        assert_eq!(found.changed, found.cases);
        assert!(found.cases > SEEDS.len() * CASES / 2, "{}", found.cases);
    }
    assert!(
        found.wrong.is_empty(),
        "{:?}",
        found
            .wrong
            .iter()
            .map(|(what, all)| (what, all.len()))
            .collect::<Vec<_>>()
    );
}

/// Where no end post-processes, the check of the word lists' names may
/// still ask a language model about a dictation: only the prompt stays
/// here, which is all the page says then.
#[test]
fn without_post_processing_the_names_may_still_be_checked_by_a_model() {
    let platform = KeyPlatform::Macos;
    let mut stored = word_list_settings(&no_server(), true);
    stored.keyboard_implementation = KeyboardImplementation::HandyKeys;
    ensure_profiles(&mut stored);
    stored.default_values = Some(ProfileValues::from_settings(&stored));
    stored::settle(&mut stored, platform, None);
    no_end_post_processes(&mut stored, &Scope::Defaults, platform).expect("a change");
    let along = along_in_scope(
        &stored,
        &Scope::Defaults,
        EDITED,
        &placeholders(),
        Collected::default(),
        platform,
    );
    assert!(!along.post_processes && along.parts.is_empty());
    let case = Case {
        stored,
        scope: Scope::Defaults,
        platform,
        prompt: EDITED,
        text: false,
        disabled: false,
        context: false,
        server: false,
        says: Vec::new(),
    };
    let ended = Ended {
        choice: EndChoice::Start("start".to_string()),
        said: None,
        by_command: true,
    };
    let dir = tempfile::tempdir().unwrap();
    let snapshot = snapshot_at(&case, &ended, collection_with(dir.path(), &[]).as_ref());
    assert!(!snapshot.post_process);
    let ports = FakePorts::new(Script {
        transcription: Ok(HEARD.to_string()),
        ..Script::default()
    });
    finish(&ports, snapshot);
    assert!(
        checked(&ports.take_events()),
        "a model is asked about names"
    );
}
