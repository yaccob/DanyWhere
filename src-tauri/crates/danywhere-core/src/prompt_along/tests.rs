use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::llm_request::PartKind;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode, SystemFacts};
use crate::workflow::edit::Edit;
use crate::workflow::page::{self, EditableExit};
use crate::workflow::{Action, PiecesOverride, RuleOverride, Step};

fn placeholders() -> Placeholders {
    Placeholders {
        dictation: "[Your dictation]".to_string(),
        earlier: "[An earlier dictation]".to_string(),
        piece: "[A collected piece]".to_string(),
        text_piece: "[A text piece]".to_string(),
        name: "[A name from a piece]".to_string(),
        app: "[Its app]".to_string(),
        instruction: "[What you say with the instruction shortcut]".to_string(),
    }
}

fn key(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        send_context: false,
        send_collected_context: false,
        post_processes: false,
        ..Default::default()
    }
}

/// What goes along with `prompt` in the defaults, whose values are the
/// flat ones of `settings`, on macOS with handy-keys.
fn along(settings: &AppSettings, prompt: &str, placeholders: &Placeholders) -> Along {
    let mut stored = settings.clone();
    stored.default_values = Some(ProfileValues::from_settings(settings));
    along_in_scope(
        &stored,
        &Scope::Defaults,
        prompt,
        placeholders,
        CONTEXT,
        KeyPlatform::Macos,
    )
}

/// A collection that holds a context piece and no text piece.
const CONTEXT: Collected = Collected {
    text: false,
    disabled_text: false,
    context: true,
};

/// A level that post-processes every dictation, with one end shortcut
/// that sends nothing along, no terms and no instruction shortcut.
fn plain() -> AppSettings {
    let mut settings = crate::settings::get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.start_keys = vec![crate::start_keys::StartKey {
        id: "start".to_string(),
        shortcut: "option+space".to_string(),
    }];
    settings.post_process_mode = PostProcessMode::Always;
    settings.custom_words = Vec::new();
    settings.profile_words = Vec::new();
    settings.active_word_list_id = None;
    settings.end_keys = vec![key("end", "ctrl+e")];
    settings.hold_keys = Vec::new();
    settings.instruction_keys = Vec::new();
    settings.post_process_request_id = "abc123".to_string();
    settings
}

fn kinds(along: &Along) -> Vec<AlongKind> {
    along.parts.iter().map(|part| part.kind).collect()
}

/// The kinds a key of the profile sends, and those only a command from
/// outside does.
fn kinds_by(along: &Along) -> (Vec<AlongKind>, Vec<AlongKind>) {
    let of = |by_command: bool| {
        along
            .parts
            .iter()
            .filter(|part| part.only_by_command == by_command)
            .map(|part| part.kind)
            .collect()
    };
    (of(false), of(true))
}

fn part(along: &Along, kind: AlongKind) -> &AlongPart {
    along
        .parts
        .iter()
        .find(|part| part.kind == kind)
        .unwrap_or_else(|| panic!("{kind:?} isn't named: {:?}", kinds(along)))
}

#[test]
fn with_nothing_switched_on_only_the_introduction_and_the_dictation_go_along() {
    let along = self::along(&plain(), "Fix the grammar.", &placeholders());
    assert!(along.post_processes);
    assert!(!along.own_form);
    assert_eq!(
        kinds(&along),
        [AlongKind::Introduction, AlongKind::Dictation]
    );
}

#[test]
fn a_profile_that_never_post_processes_sends_nothing() {
    let mut settings = plain();
    settings.post_process_mode = PostProcessMode::Never;
    settings.custom_words = vec!["Zlabinger".to_string()];
    settings.instruction_keys = vec![key("tab", "tab")];
    let along = self::along(&settings, "Fix the grammar.", &placeholders());
    assert!(!along.post_processes);
    assert!(along.parts.is_empty());
}

#[test]
fn the_terms_are_named_with_their_number_only_where_a_list_has_one() {
    let mut settings = plain();
    settings.custom_words = vec!["Zlabinger".to_string(), "Sharplight".to_string()];
    settings.profile_words = vec!["Ostermeier".to_string(), "Zlabinger".to_string()];
    let along = self::along(&settings, "Fix the grammar.", &placeholders());
    assert_eq!(part(&along, AlongKind::Terms).count, Some(3));
    assert_eq!(
        kinds(&along),
        [
            AlongKind::Introduction,
            AlongKind::Terms,
            AlongKind::Dictation
        ]
    );

    settings.custom_words = vec!["  ".to_string()];
    settings.profile_words = Vec::new();
    let without = self::along(&settings, "Fix the grammar.", &placeholders());
    assert!(!kinds(&without).contains(&AlongKind::Terms));
}

#[test]
fn earlier_dictations_go_only_where_a_shortcut_that_can_post_process_sends_them() {
    let mut settings = plain();
    settings.end_keys[0].send_context = true;
    let always = along(&settings, "Fix.", &placeholders());
    assert_eq!(part(&always, AlongKind::EarlierDictations).count, None);

    // "On Request": the end without its box and no instruction shortcut
    // never post-processes; another end does, which sends none.
    settings.post_process_mode = PostProcessMode::WithInstructionKey;
    settings.end_keys.push(EndKey {
        post_processes: true,
        ..key("other", "ctrl+o")
    });
    let on_request = self::along(&settings, "Fix.", &placeholders());
    assert!(on_request.post_processes && !on_request.command_only);
    // The command that asks for post-processing ends as the first end does.
    assert_eq!(
        kinds_by(&on_request),
        (
            vec![AlongKind::Introduction, AlongKind::Dictation],
            vec![AlongKind::EarlierDictations]
        )
    );
    // Its box "Post-process" makes it go.
    settings.end_keys[0].post_processes = true;
    let boxed = along(&settings, "Fix.", &placeholders());
    assert!(kinds_by(&boxed).0.contains(&AlongKind::EarlierDictations));
    // So does an instruction shortcut with keys, after which it may.
    settings.end_keys[0].post_processes = false;
    settings.instruction_keys = vec![key("tab", "tab")];
    let after = along(&settings, "Fix.", &placeholders());
    assert!(kinds_by(&after).0.contains(&AlongKind::EarlierDictations));
}

/// Only a command from outside still ends as that shortcut does.
#[test]
fn a_shortcut_without_keys_sends_nothing_along() {
    let mut settings = plain();
    settings.end_keys = vec![key("end", ""), key("other", "ctrl+o")];
    settings.end_keys[0].send_context = true;
    settings.end_keys[0].send_collected_context = true;
    settings.instruction_keys = vec![key("silent", "")];
    let along = self::along(&settings, "Fix.", &placeholders());
    assert_eq!(
        kinds_by(&along),
        (
            vec![AlongKind::Introduction, AlongKind::Dictation],
            vec![
                AlongKind::PieceNames,
                AlongKind::EarlierDictations,
                AlongKind::Pieces
            ]
        )
    );
}

#[test]
fn the_pieces_go_only_where_a_shortcut_sends_them() {
    let mut settings = plain();
    settings.hold_keys = vec![key("hold", "ctrl+h")];
    settings.hold_keys[0].send_collected_context = true;
    let along = self::along(&settings, "Fix.", &placeholders());
    assert_eq!(
        kinds(&along),
        [
            AlongKind::Introduction,
            AlongKind::PieceNames,
            AlongKind::Dictation,
            AlongKind::Pieces
        ]
    );
    assert_eq!(part(&along, AlongKind::Pieces).count, None);
}

#[test]
fn the_spoken_instruction_goes_only_where_an_instruction_shortcut_has_keys() {
    let mut settings = plain();
    settings.instruction_keys = vec![key("tab", "tab")];
    let along = self::along(&settings, "Fix.", &placeholders());
    assert_eq!(
        kinds(&along),
        [
            AlongKind::Introduction,
            AlongKind::Dictation,
            AlongKind::Instruction
        ]
    );
}

#[test]
fn everything_switched_on_goes_in_the_order_of_the_request() {
    let mut settings = plain();
    settings.custom_words = vec!["Zlabinger".to_string()];
    settings.end_keys[0].send_context = true;
    settings.end_keys[0].send_collected_context = true;
    settings.instruction_keys = vec![key("tab", "tab")];
    let along = self::along(&settings, "Fix.", &placeholders());
    assert_eq!(
        kinds(&along),
        [
            AlongKind::Introduction,
            AlongKind::Terms,
            AlongKind::PieceNames,
            AlongKind::EarlierDictations,
            AlongKind::Dictation,
            AlongKind::Pieces,
            AlongKind::Instruction
        ]
    );
}

/// The request the builder makes for a dictation of `settings` with the
/// placeholders and `terms`, without and with a spoken instruction.
fn built(terms: &[String], instruction: Option<&str>) -> (String, String) {
    let p = placeholders();
    let parts = [Part {
        kind: PartKind::Spoken,
        text: &p.dictation,
    }];
    let earlier = [p.earlier.clone()];
    let pieces = [ContextPiece {
        text: p.piece.clone(),
        app: Some(p.app.clone()),
    }];
    llm_request::build_naming(
        &Contents {
            id: "abc123",
            prompts: &["Fix.".to_string()],
            terms,
            replaced: &[],
            earlier: &earlier,
            parts: &parts,
            last_text: &[],
            pieces: &pieces,
            instruction,
        },
        Answering::Entries,
        true,
    )
}

#[test]
fn the_words_are_what_the_builder_makes() {
    let mut settings = plain();
    settings.custom_words = vec!["Zlabinger".to_string(), "Sharplight".to_string()];
    settings.end_keys[0].send_context = true;
    settings.end_keys[0].send_collected_context = true;
    settings.instruction_keys = vec![key("tab", "tab")];
    let along = self::along(&settings, "Fix.", &placeholders());
    // The terms and the name of a piece stand in one section; the request
    // of a dictation near only one of the two has that one alone.
    let terms = crate::word_lists::merged_vocabulary(&settings);
    let (system, message) = built(&terms, None);
    let (with_a_name, _) = built(&["[A name from a piece]".to_string()], None);
    let (commanded_system, commanded_message) = built(&terms, Some(&placeholders().instruction));

    // The introduction is the system part's start, up to its first
    // section, which is the prompt's.
    let introduction = &part(&along, AlongKind::Introduction).words;
    assert!(system.starts_with(&format!(
        "{introduction}\n\n<section id=\"abc123\" name=\"instructions\""
    )));
    assert!(introduction.contains("abc123"));

    // Each other part is one or two of the request's sections, whole.
    for (kind, within) in [
        (AlongKind::Terms, &system),
        (AlongKind::PieceNames, &with_a_name),
        (AlongKind::EarlierDictations, &system),
        (AlongKind::Pieces, &message),
        (AlongKind::Dictation, &message),
    ] {
        let words = &part(&along, kind).words;
        assert!(
            words.starts_with("<section id=\"abc123\""),
            "{kind:?}: {words}"
        );
        assert!(words.ends_with("</section>"), "{kind:?}");
        assert!(
            within.contains(words.as_str()),
            "{kind:?} isn't in the request: {words}"
        );
    }
    let instruction = &part(&along, AlongKind::Instruction).words;
    let (in_system, in_message) = instruction
        .split_once("</section>\n\n")
        .expect("two sections");
    assert!(commanded_system.contains(&format!("{in_system}</section>")));
    assert!(commanded_message.ends_with(in_message));

    // The placeholders stand where the request has what only a dictation
    // has, and the terms are the settings'.
    assert!(part(&along, AlongKind::Dictation)
        .words
        .contains("[Your dictation]"));
    assert!(part(&along, AlongKind::EarlierDictations)
        .words
        .contains("[An earlier dictation]"));
    assert!(part(&along, AlongKind::Pieces)
        .words
        .contains("[A collected piece]"));
    assert!(instruction.contains("[What you say with the instruction shortcut]"));
    assert!(part(&along, AlongKind::Terms)
        .words
        .contains("Zlabinger\nSharplight"));
}

#[test]
fn a_placeholder_can_open_no_tag_of_the_form() {
    let mut p = placeholders();
    p.dictation = "<part number=\"9\">".to_string();
    let along = self::along(&plain(), "Fix.", &p);
    let words = &part(&along, AlongKind::Dictation).words;
    assert!(words.contains("< part number=\"9\">"), "{words}");
}

#[test]
fn a_prompt_with_output_brings_its_own_form_without_the_introduction() {
    let mut settings = plain();
    settings.custom_words = vec!["Zlabinger".to_string()];
    settings.end_keys[0].send_context = true;
    settings.end_keys[0].send_collected_context = true;
    settings.instruction_keys = vec![key("tab", "tab")];
    let prompt = "Clean this up:\n${output}";
    let along = self::along(&settings, prompt, &placeholders());
    assert!(along.own_form);
    assert_eq!(
        kinds(&along),
        [
            AlongKind::Terms,
            AlongKind::PieceNames,
            AlongKind::EarlierDictations,
            AlongKind::Dictation,
            AlongKind::Pieces,
            AlongKind::Instruction
        ]
    );
    // The blocks the own form puts around such a prompt, word for word.
    let terms = prompt_frame::append_known_terms("Clean this up:", &settings.custom_words);
    assert!(terms.ends_with(&part(&along, AlongKind::Terms).words));
    assert!(part(&along, AlongKind::Terms)
        .words
        .starts_with("<known_terms>"));
    assert_eq!(
        part(&along, AlongKind::EarlierDictations).words,
        crate::dictation_context::known_terms_first(
            &crate::dictation_context::build_context_block(
                &["[An earlier dictation]".to_string()],
                &[],
                false
            )
        )
    );
    // A name of a piece is written as the known terms have it.
    assert!(part(&along, AlongKind::EarlierDictations)
        .words
        .contains("except a name among the known terms"));
    let instruction = prompt_frame::with_spoken_instruction_carrying(
        "Clean this up:",
        Some("[What you say with the instruction shortcut]"),
        true,
    );
    assert!(instruction.ends_with(&part(&along, AlongKind::Instruction).words));
    assert!(part(&along, AlongKind::Pieces)
        .words
        .contains(collected_context::COLLECTED_CONTEXT_TEXT));
    assert!(part(&along, AlongKind::Pieces)
        .words
        .contains("[A collected piece]"));
    assert_eq!(part(&along, AlongKind::Dictation).words, "[Your dictation]");
}

#[test]
fn a_profile_s_page_shows_the_profile_s_values_not_those_in_use() {
    let mut stored = plain();
    crate::profiles::ensure_profiles(&mut stored);
    let mut values = crate::profiles::ProfileValues::from_settings(&stored);
    values.custom_words = vec!["Zlabinger".to_string(), "Ostermeier".to_string()];
    values.instruction_keys = vec![key("tab", "tab")];
    stored.profiles.push(crate::profiles::Profile {
        id: "profile_1795300000001".to_string(),
        name: "Mail".to_string(),
        values,
        apps: Vec::new(),
        own: Default::default(),
        own_entries: Default::default(),
        came_from: Vec::new(),
    });
    // The profile in use (the defaults here) has neither.
    let in_use = along_in_scope(
        &stored,
        &Scope::Defaults,
        "Fix.",
        &placeholders(),
        CONTEXT,
        KeyPlatform::Macos,
    );
    assert_eq!(
        kinds(&in_use),
        [AlongKind::Introduction, AlongKind::Dictation]
    );
    let on_its_page = along_in_scope(
        &stored,
        &Scope::Profile {
            id: "profile_1795300000001".to_string(),
        },
        "Fix.",
        &placeholders(),
        CONTEXT,
        KeyPlatform::Macos,
    );
    assert_eq!(part(&on_its_page, AlongKind::Terms).count, Some(2));
    assert!(kinds(&on_its_page).contains(&AlongKind::Instruction));
}

// ---- What the profile's workflow says, by which its dictations run ----------

const WORK: &str = "profile_1795300000001";

fn work() -> Scope {
    Scope::Profile {
        id: WORK.to_string(),
    }
}

/// A new installation on `platform`, its workflows moved in, with a profile
/// that follows the defaults.
fn installed(platform: KeyPlatform) -> AppSettings {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    crate::profiles::ensure_profiles(&mut settings);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let defaults = settings.default_values.clone().unwrap();
    settings
        .profiles
        .push(crate::profiles::Profile::new(WORK, "Work", defaults));
    crate::workflow::stored::settle(&mut settings, platform, None);
    settings
}

/// Changes the steps of every end of `scope`'s workflow in the diagram, as
/// the page "Workflow" does: `change` gives an end's new steps, `None`
/// where it stays.
fn change_ends(
    settings: &mut AppSettings,
    scope: &Scope,
    change: impl Fn(&EditableExit, Vec<Step>) -> Option<Vec<Step>>,
) {
    let editing = page::editing(settings, scope, KeyPlatform::Macos).expect("a workflow");
    let mut seen = std::collections::BTreeSet::new();
    let edits: Vec<Edit> = editing
        .exits
        .iter()
        .filter(|exit| {
            exit.end
                .as_ref()
                .is_some_and(|end| seen.insert(end.clone()))
        })
        .filter_map(|exit| {
            let steps: Vec<Step> = serde_json::from_value(exit.steps.clone()).unwrap();
            Some(Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: change(exit, steps)?,
            })
        })
        .collect();
    edit(settings, scope, Edit::Several { edits });
}

fn edit(settings: &mut AppSettings, scope: &Scope, edit: Edit) {
    let edit = serde_json::to_value(edit).unwrap();
    page::edit(settings, scope, &edit, KeyPlatform::Macos).expect("a change the page takes");
    crate::workflow::stored::settle(settings, KeyPlatform::Macos, None);
}

fn is_post_processing(step: &Step) -> bool {
    matches!(
        step.action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

fn without_post_processing(steps: Vec<Step>) -> Option<Vec<Step>> {
    steps.iter().any(is_post_processing).then(|| {
        steps
            .into_iter()
            .filter(|step| !is_post_processing(step))
            .collect()
    })
}

fn named(settings: &AppSettings, scope: &Scope, collected: Collected) -> Along {
    along_in_scope(
        settings,
        scope,
        "Fix.",
        &placeholders(),
        collected,
        KeyPlatform::Macos,
    )
}

/// The lists still send earlier dictations; the diagram, by which the
/// dictations run, no longer does.
#[test]
fn earlier_dictations_a_changed_workflow_leaves_out_arent_named() {
    let mut settings = installed(KeyPlatform::Macos);
    let before = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(kinds(&before).contains(&AlongKind::EarlierDictations));
    change_ends(&mut settings, &Scope::Defaults, |_, mut steps| {
        for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
            step.earlier_dictations = Some(false);
        }
        Some(steps)
    });
    assert!(settings
        .default_values
        .as_ref()
        .unwrap()
        .end_keys
        .iter()
        .any(|end| end.send_context));
    for scope in [Scope::Defaults, work()] {
        let after = named(&settings, &scope, CONTEXT);
        assert!(after.post_processes);
        assert!(
            !kinds(&after).contains(&AlongKind::EarlierDictations),
            "{scope:?}: {:?}",
            kinds(&after)
        );
    }
}

/// A profile's own diagram: its page shows it, the defaults' page doesn't.
#[test]
fn a_post_processing_step_added_in_a_profile_s_diagram_counts_on_its_page_alone() {
    let mut settings = installed(KeyPlatform::Macos);
    // As spoken, whichever key ends it: nothing but the instruction key
    // post-processes.
    let defaults = settings.default_values.as_mut().unwrap();
    for end in defaults.end_keys.iter_mut().chain(&mut defaults.hold_keys) {
        end.post_processes = false;
        end.send_context = false;
    }
    for key in defaults.instruction_keys.iter_mut() {
        key.shortcut = String::new();
    }
    let defaults = defaults.clone();
    settings.profiles.iter_mut().for_each(|profile| {
        if profile.id == WORK {
            profile.values = defaults.clone();
        }
    });
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Macos, None);
    change_ends(&mut settings, &work(), |exit, mut steps| {
        if exit.on == "command" || steps.iter().any(is_post_processing) {
            return None;
        }
        let at = steps
            .iter()
            .position(|step| step.action == Action::Recognize)?;
        steps.insert(
            at + 1,
            Step {
                earlier_dictations: Some(true),
                ..Step::of(Action::PostProcess)
            },
        );
        Some(steps)
    });
    let on_its_page = named(&settings, &work(), Collected::default());
    assert!(on_its_page.post_processes);
    assert!(!on_its_page.command_only);
    assert_eq!(
        kinds(&on_its_page),
        [
            AlongKind::Introduction,
            AlongKind::EarlierDictations,
            AlongKind::Dictation
        ]
    );
    // In the defaults no key post-processes, only the command from outside
    // that asks for it.
    let in_defaults = named(&settings, &Scope::Defaults, Collected::default());
    assert!(in_defaults.command_only);
    assert!(!kinds(&in_defaults).contains(&AlongKind::EarlierDictations));
}

/// A desktop's shortcuts may call the commands instead of the app's own
/// (Wayland), so what only a command sends is named too, and the part says
/// so.
#[test]
fn what_only_a_command_from_outside_sends_is_named_and_says_so() {
    let mut settings = installed(KeyPlatform::Macos);
    let before = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(before.parts.iter().all(|part| !part.only_by_command));
    let by_a_key: std::collections::BTreeSet<Option<String>> =
        page::editing(&settings, &Scope::Defaults, KeyPlatform::Macos)
            .unwrap()
            .exits
            .into_iter()
            .filter(|exit| exit.on != "command")
            .map(|exit| exit.end)
            .collect();
    change_ends(&mut settings, &Scope::Defaults, |exit, mut steps| {
        for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
            step.earlier_dictations = Some(!by_a_key.contains(&exit.end));
        }
        Some(steps)
    });
    let after = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(!after.command_only);
    assert_eq!(kinds(&after), kinds(&before));
    assert_eq!(kinds_by(&after).1, [AlongKind::EarlierDictations]);
}

/// The mode still says "On Request" and the keys' boxes still ask; the
/// diagram has no post-processing step left.
#[test]
fn a_workflow_whose_steps_dont_post_process_sends_nothing() {
    let mut settings = installed(KeyPlatform::Macos);
    let instructs: Vec<Edit> = page::editing(&settings, &Scope::Defaults, KeyPlatform::Macos)
        .unwrap()
        .exits
        .iter()
        .filter(|exit| exit.steps.to_string().contains("start_instruction"))
        .map(|exit| Edit::RemoveExit {
            exit: exit.id.clone(),
        })
        .collect();
    edit(
        &mut settings,
        &Scope::Defaults,
        Edit::Several { edits: instructs },
    );
    change_ends(&mut settings, &Scope::Defaults, |exit, steps| {
        (exit.on != "command")
            .then(|| without_post_processing(steps))
            .flatten()
    });
    // Only the command from outside that asks for post-processing is left.
    let left = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(left.post_processes && left.command_only, "{left:?}");
    change_ends(&mut settings, &Scope::Defaults, |_, steps| {
        without_post_processing(steps)
    });
    let nothing = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(!nothing.post_processes, "{:?}", kinds(&nothing));
    assert!(nothing.parts.is_empty());
}

/// No end shortcut has a box left and no hold shortcut's post-processes:
/// the plain command, whose own exit still says so by the mode, sends nothing
/// either, so only the command that asks for post-processing is named, and
/// without that one nothing is.
#[test]
fn without_a_key_s_box_that_sends_the_plain_command_isnt_named_either() {
    let mut settings = installed(KeyPlatform::Macos);
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.post_process_mode = PostProcessMode::Always;
    settings.post_process_mode = PostProcessMode::Always;
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Macos, None);
    let boxes_of_keys = |exit: &EditableExit| {
        exit.on != "command" && (exit.end.is_some() || exit.steps.to_string().contains("start_i"))
    };
    let remove = |settings: &mut AppSettings, which: &dyn Fn(&EditableExit) -> bool| {
        let edits = page::editing(settings, &Scope::Defaults, KeyPlatform::Macos)
            .unwrap()
            .exits
            .iter()
            .filter(|exit| which(exit))
            .map(|exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            })
            .collect();
        edit(settings, &Scope::Defaults, Edit::Several { edits });
    };
    let before = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(before.post_processes && !before.command_only);
    remove(&mut settings, &boxes_of_keys);
    let asking = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(asking.post_processes && asking.command_only, "{asking:?}");
    remove(&mut settings, &|exit| {
        exit.keys.as_deref() == Some(crate::workflow::TOGGLE_POST_PROCESS)
    });
    let nothing = named(&settings, &Scope::Defaults, CONTEXT);
    assert!(!nothing.post_processes, "{:?}", kinds(&nothing));
    assert!(nothing.parts.is_empty());
}

/// An exit's own rule for the pieces decides, for each kind of them.
#[test]
fn the_pieces_go_by_the_exits_rule_and_only_where_there_are_some() {
    let all = Collected {
        text: true,
        disabled_text: false,
        context: true,
    };
    let mut settings = installed(KeyPlatform::Macos);
    let pieces = [AlongKind::PieceNames, AlongKind::Pieces];
    let some = named(&settings, &Scope::Defaults, all);
    assert!(pieces.iter().all(|kind| kinds(&some).contains(kind)));
    let words = &part(&some, AlongKind::Pieces).words;
    assert!(
        words.contains("<part number=\"2\" kind=\"selected\" from=\"[Its app]\">\n[A text piece]"),
        "{words}"
    );
    assert!(
        words.contains("<piece number=\"1\" from=\"[Its app]\">\n[A collected piece]"),
        "{words}"
    );
    assert!(!part(&some, AlongKind::Dictation)
        .words
        .contains("[A text piece]"));

    // An empty collection sends nothing.
    let none = named(&settings, &Scope::Defaults, Collected::default());
    assert!(!pieces.iter().any(|kind| kinds(&none).contains(kind)));
    // Only text: no name of the context, no context.
    let text = Collected {
        context: false,
        ..all
    };
    let only_text = named(&settings, &Scope::Defaults, text);
    assert!(!kinds(&only_text).contains(&AlongKind::PieceNames));
    assert!(!part(&only_text, AlongKind::Pieces)
        .words
        .contains("name=\"context\""));

    // Both left behind by every end's own rule.
    let behind = Some(RuleOverride {
        along: Some(false),
        ..RuleOverride::default()
    });
    let editing = page::editing(&settings, &Scope::Defaults, KeyPlatform::Macos).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let edits = editing
        .exits
        .iter()
        .filter(|exit| {
            exit.end
                .as_ref()
                .is_some_and(|end| seen.insert(end.clone()))
        })
        .map(|exit| Edit::SetPiecesOfEnd {
            exit: exit.id.clone(),
            pieces: Some(PiecesOverride {
                text: behind.clone(),
                context: behind.clone(),
                ..PiecesOverride::default()
            }),
        })
        .collect();
    edit(&mut settings, &Scope::Defaults, Edit::Several { edits });
    let left_behind = named(&settings, &Scope::Defaults, all);
    assert!(left_behind.post_processes);
    assert!(
        !pieces.iter().any(|kind| kinds(&left_behind).contains(kind)),
        "{:?}",
        kinds(&left_behind)
    );
}

/// Text already put in goes only with a spoken instruction alone, as the
/// text worked on last.
#[test]
fn text_already_put_in_goes_with_an_instruction_alone_as_the_last_text() {
    let settings = installed(KeyPlatform::Macos);
    let disabled = Collected {
        disabled_text: true,
        ..Collected::default()
    };
    let along = named(&settings, &Scope::Defaults, disabled);
    let words = &part(&along, AlongKind::Pieces).words;
    assert!(words.contains("name=\"last_text\""), "{words}");
    assert!(words.contains("[A text piece]"));

    let mut without = settings;
    let defaults = without.default_values.as_mut().unwrap();
    for key in defaults.instruction_keys.iter_mut() {
        key.shortcut = String::new();
    }
    crate::workflow::stored::settle(&mut without, KeyPlatform::Macos, None);
    let along = named(&without, &Scope::Defaults, disabled);
    assert!(!kinds(&along).contains(&AlongKind::Pieces));
}

/// A step that names a prompt of its own sends it as the command of its
/// end, beside the profile's prompts.
#[test]
fn the_prompt_a_step_names_is_a_part_of_its_own() {
    let mut settings = installed(KeyPlatform::Macos);
    settings
        .post_process_prompts
        .push(crate::settings::LLMPrompt {
            id: "prompt_1797000000001".to_string(),
            name: "English".to_string(),
            prompt: "Translate it into English.".to_string(),
        });
    let before = named(&settings, &Scope::Defaults, Collected::default());
    assert!(!kinds(&before).contains(&AlongKind::StepPrompts));
    change_ends(&mut settings, &Scope::Defaults, |_, mut steps| {
        let step = steps
            .iter_mut()
            .find(|step| step.action == Action::PostProcess)?;
        step.prompt_id = Some("prompt_1797000000001".to_string());
        Some(steps)
    });
    let after = named(&settings, &Scope::Defaults, Collected::default());
    let prompts = part(&after, AlongKind::StepPrompts);
    assert_eq!(prompts.names, ["English"]);
    assert!(prompts
        .words
        .contains("name=\"spoken_instruction\" role=\"command\""));
    assert!(prompts.words.contains("Translate it into English."));
    // One the library no longer holds goes with nobody.
    settings.post_process_prompts.pop();
    let gone = named(&settings, &Scope::Defaults, Collected::default());
    assert!(!kinds(&gone).contains(&AlongKind::StepPrompts));
}

/// Where only a spoken instruction brings a dictation to a model, the words
/// are those of a request that carries one. On the running system and on
/// Linux: applying a template checks its keys for the running one, and only
/// Linux' lists pass on each.
#[test]
fn the_words_are_those_of_a_request_the_workflow_sends() {
    for platform in [crate::settings::system_platform(), KeyPlatform::Linux] {
        let mut settings = installed(platform);
        page::apply_template(
            &mut settings,
            &Scope::Defaults,
            crate::workflow::templates::Template::OneKeyAsSpoken,
            platform,
        )
        .unwrap();
        let p = placeholders();
        let along = along_in_scope(&settings, &Scope::Defaults, "Fix.", &p, CONTEXT, platform);
        assert!(!along.command_only, "{platform:?}");
        let commanded = built(std::slice::from_ref(&p.name), Some(&p.instruction));
        for (kind, within) in [
            (AlongKind::Introduction, &commanded.0),
            (AlongKind::Dictation, &commanded.1),
            (AlongKind::Pieces, &commanded.1),
        ] {
            let id = crate::llm_request::id_of(&settings);
            let words = part(&along, kind).words.replace(id, "abc123");
            assert!(within.contains(&words), "{platform:?} {kind:?}: {words}");
        }
        assert!(
            kinds(&along).contains(&AlongKind::Instruction),
            "{platform:?}"
        );
    }
}

/// Linux registers no key of a recording's own: an instruction shortcut is
/// never heard there.
#[test]
fn an_instruction_shortcut_the_system_doesnt_hear_brings_no_instruction() {
    let settings = installed(KeyPlatform::Linux);
    let mut with_a_key = settings.clone();
    let defaults = with_a_key.default_values.as_mut().unwrap();
    defaults.instruction_keys = vec![key("tab", "tab")];
    crate::workflow::stored::settle(&mut with_a_key, KeyPlatform::Linux, None);
    let on_linux = along_in_scope(
        &with_a_key,
        &Scope::Defaults,
        "Fix.",
        &placeholders(),
        CONTEXT,
        KeyPlatform::Linux,
    );
    assert!(on_linux.post_processes);
    assert!(
        !kinds(&on_linux).contains(&AlongKind::Instruction),
        "{:?}",
        kinds(&on_linux)
    );
}

/// A provider without an answer's schema gets the request's form for one
/// text, without the sentences on entries.
#[test]
fn the_introduction_is_the_one_the_provider_gets() {
    let mut settings = plain();
    settings.post_process_provider_id = "anthropic".to_string();
    let anthropic = along(&settings, "Fix.", &placeholders());
    settings.post_process_provider_id = "openai".to_string();
    let openai = along(&settings, "Fix.", &placeholders());
    let introduction = |along: &Along| part(along, AlongKind::Introduction).words.clone();
    assert!(introduction(&openai).contains("return each part as an entry of its own"));
    assert!(!introduction(&anthropic).contains("as an entry of its own"));
}

/// What a dictation of a new installation does until its post-processing is
/// set up isn't the editor's to say.
#[test]
fn a_new_installation_names_what_will_go_before_the_setup_is_finished() {
    let mut settings = installed(KeyPlatform::Macos);
    settings.not_set_up_told = true;
    for key in settings
        .default_values
        .as_mut()
        .unwrap()
        .instruction_keys
        .iter_mut()
    {
        key.shortcut = String::new();
    }
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Macos, None);
    let along = named(&settings, &Scope::Defaults, Collected::default());
    assert!(along.post_processes && !along.command_only);
}

#[test]
fn the_collection_s_pieces_count_by_their_kind() {
    let piece = |role: Role, disabled: bool| CollectedPiece {
        id: "piece_1".to_string(),
        text: "x".to_string(),
        app_name: None,
        app_id: None,
        window_title: None,
        taken_at_ms: 0,
        role,
        disabled,
        other: Default::default(),
    };
    assert_eq!(Collected::of(&[]), Collected::default());
    assert_eq!(
        Collected::of(&[piece(Role::Text, false)]),
        Collected {
            text: true,
            ..Collected::default()
        }
    );
    assert_eq!(
        Collected::of(&[piece(Role::Text, true), piece(Role::Context, true)]),
        Collected {
            disabled_text: true,
            ..Collected::default()
        }
    );
    assert_eq!(Collected::of(&[piece(Role::Context, false)]), CONTEXT);
}
