//! Random sequences of importing a file with some of what it asks for
//! refused, bringing the previous state back, restarting, changing the
//! profile, exporting and importing again. What a profile does is read from
//! the workflow it runs and from its lists, apart from the rules of the
//! import: nothing of it was refused, and an export imported with all it
//! asks for does what the original does.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::settings::PasteMethod;
use crate::workflow::edit::bare;
use crate::workflow::stored::{self, runs};
use crate::workflow::ExitValues;

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }

    fn one_in(&mut self, sides: u64) -> bool {
        self.below(sides) == 0
    }
}

pub(super) const EARLIER: &str = "earlier dictations";

fn sends(provider: &str, model: Option<&String>) -> String {
    format!("sends {provider} {}", model.map_or("", String::as_str))
}

/// What the steps `steps`, run with `values`, do.
fn done_by(steps: &[Step], values: &ProfileValues, earlier: bool, does: &mut BTreeSet<String>) {
    let provider = &values.post_process_provider_id;
    let to = sends(provider, values.post_process_models.get(provider));
    let mut providers = values.post_process_providers.iter();
    let address = providers.find(|known| &known.id == provider);
    let address = address.map_or("", |known| known.base_url.as_str());
    for step in steps {
        let to_a_model = matches!(
            step.action,
            Action::CheckNames | Action::PostProcess | Action::PostProcessWithInstruction
        );
        if to_a_model && address.contains(".example/") {
            does.insert(format!("reaches {address}"));
        }
        match step.action {
            Action::Insert if values.paste_method == PasteMethod::ExternalScript => {
                let path = values.external_script_path.as_deref().unwrap_or_default();
                does.insert(format!("runs {path}"));
            }
            Action::TypeText => {
                let text = step.text.clone().unwrap_or_default();
                if !text.trim_matches(' ').is_empty() {
                    does.insert(format!("types {text}"));
                }
            }
            Action::SendKey => {
                let key = step.key.clone().unwrap_or_default().to_lowercase();
                does.insert(format!("presses {key}"));
            }
            Action::CheckNames => {
                does.insert(to.clone());
            }
            Action::PostProcess | Action::PostProcessWithInstruction => {
                does.insert(to.clone());
                if earlier {
                    does.insert(format!("{EARLIER}: {to}"));
                }
            }
            _ => {}
        }
    }
}

/// What profile `id` does at any of its exits, and what its lists say
/// where they make its workflow.
pub(super) fn does(settings: &AppSettings, id: &str) -> BTreeSet<String> {
    let values = crate::profiles::values_of(settings, id).unwrap();
    let platform = crate::settings::system_platform();
    let mut does = BTreeSet::new();
    let workflow = runs_now(settings, id);
    for exit in &workflow.exits {
        let run = ExitValues::of(
            &exit.steps,
            exit.pieces.as_ref(),
            &workflow.defaults,
            &values,
        );
        done_by(&exit.steps, &run.values, run.earlier_dictations, &mut does);
        for (rule, pieces) in [(&run.pieces.text, "text"), (&run.pieces.context, "context")] {
            if rule.after == After::Removed {
                does.insert(format!("deletes {pieces}"));
            }
        }
        if run.values.selected_model != values.selected_model {
            does.insert(format!("recognizes with {}", run.values.selected_model));
        }
    }
    let mut lists = values.clone();
    for end in ends_of(&mut lists) {
        let steps = crate::end_steps::delivery_steps(end, platform);
        done_by(&steps, &values, false, &mut does);
        if end.send_context {
            does.insert(format!("{EARLIER}: {}", sends_to(&values)));
        }
    }
    does
}

/// Where `values` send a text.
fn sends_to(values: &ProfileValues) -> String {
    let provider = &values.post_process_provider_id;
    sends(provider, values.post_process_models.get(provider))
}

fn runs_now(settings: &AppSettings, id: &str) -> Workflow {
    let values = crate::profiles::values_of(settings, id).unwrap();
    let platform = crate::settings::system_platform();
    let library = settings.keyboard_implementation;
    let made = runs(&values, settings.hold_threshold_ms, platform, library).0;
    made.workflow
}

/// A state of `workflow` a person can come into from rest and not end by a
/// key again, or a recording still running at rest: the circle and whether
/// it records.
fn stuck_in(workflow: &Workflow) -> Option<(u32, bool)> {
    let reached_from = |from: (u32, bool), by_key: bool| {
        let mut reached = BTreeSet::from([from]);
        let mut open = vec![from];
        while let Some((circle, records)) = open.pop() {
            for exit in workflow.exits.iter().filter(|exit| exit.from == circle) {
                if by_key && exit.on == On::Command {
                    continue;
                }
                let recording = exit
                    .steps
                    .iter()
                    .fold(records, |now, step| match step.action {
                        Action::StartRecording | Action::StartSecret => true,
                        Action::StopRecording | Action::DiscardRecording => false,
                        _ => now,
                    });
                if reached.insert((exit.to, recording)) {
                    open.push((exit.to, recording));
                }
            }
        }
        reached
    };
    let rest = (REST, false);
    let mut states = reached_from(rest, false).into_iter();
    states.find(|state| *state == (REST, true) || !reached_from(*state, true).contains(&rest))
}

/// What `consent` allows, and what `preview` says of the profile itself.
/// Earlier dictations it doesn't ask for go where the defaults `here` send
/// them.
fn may(preview: &ImportPreview, consent: &ImportConsent, here: &AppSettings) -> BTreeSet<String> {
    let mut may = BTreeSet::new();
    let mut here = crate::profiles::default_values(here);
    if !preview.needs_consent.steps.contains(&EarlierDictations)
        && ends_of(&mut here).any(|end| end.send_context)
    {
        may.insert(format!("{EARLIER}: {}", sends_to(&here)));
    }
    let address = consent.custom_base_url.iter();
    may.extend(address.map(|address| format!("reaches {address}")));
    if let Some(to) = &preview.post_process {
        may.insert(sends(&to.provider_id, Some(&to.model)));
    }
    let path = consent.external_script_path.iter();
    may.extend(path.map(|path| format!("runs {path}")));
    may.extend(consent.steps.iter().map(|step| match step {
        Program { path } => format!("runs {path}"),
        SendsTo { provider_id, model } => sends(provider_id, Some(model)),
        EarlierDictations => EARLIER.to_string(),
        TypeText { text } => format!("types {text}"),
        SendKey { key } => format!("presses {}", key.to_lowercase()),
        SpeechModel { model } => format!("recognizes with {model}"),
        RemoveText => "deletes text".to_string(),
        RemoveContext => "deletes context".to_string(),
    }));
    may
}

/// A file that wants more than its profile does, its texts and programs
/// ending in `mark`.
fn wanting(dice: &mut Dice, mark: &str) -> String {
    let mode = match dice.below(3) {
        0 => PostProcessMode::Never,
        1 => PostProcessMode::WithInstructionKey,
        _ => PostProcessMode::Always,
    };
    let rolls: Vec<bool> = (0..22).map(|_| dice.one_in(3)).collect();
    let (text, path) = (format!("text of {mark}"), format!("/tmp/{mark}.sh"));
    let yaml = file(mode, |values| {
        if rolls[0] {
            let steps = json!({ "paste_method": "external_script", "external_script_path": path });
            at_every_end(values, &own("insert", steps));
        }
        if rolls[1] {
            let own_model = json!({ "openai": format!("model {mark}") });
            let steps = json!({ "post_process_models": own_model });
            at_every_end(values, &own("post_process", steps));
        }
        if rolls[2] {
            let steps = json!({ "post_process_provider_id": "custom" });
            at_every_end(values, &own("post_process", steps));
        }
        at_every_end(values, &|steps| {
            for step in steps.iter_mut().filter(|step| step["do"] == "post_process") {
                if rolls[3] {
                    step["earlier_dictations"] = json!(true);
                }
            }
            if rolls[4] {
                steps.push(json!({ "do": "type_text", "text": text }));
            }
            if rolls[5] {
                steps.push(json!({ "do": "send_key", "key": "Enter" }));
            }
        });
        for list in ["end_keys", "hold_keys", "instruction_keys"] {
            for end in values[list].as_array_mut().unwrap() {
                if rolls[6] {
                    end["append_text"] = json!(format!("list {mark}{{Tab}}"));
                }
                if rolls[7] {
                    end["send_context"] = json!(true);
                }
            }
        }
        if rolls[8] {
            values["word_list_llm_check"] = json!(true);
            values["profile_words"] = json!(["Sharplight"]);
        }
        if rolls[9] {
            values["paste_method"] = json!("external_script");
            values["external_script_path"] = json!(format!("/tmp/profile-{mark}.sh"));
        }
        for exit in values["workflow"]["exits"].as_array_mut().unwrap() {
            let mut steps = exit["steps"].as_array().unwrap().iter();
            if rolls[17] && steps.any(|step| step["do"] == "insert") {
                exit["pieces"] = json!({ "text": { "after": "removed" } });
            }
        }
        if rolls[18] {
            values["workflow"]["defaults"]["pieces"]["context"]["after"] = json!("removed");
        }
        if rolls[19] {
            let steps = json!({ "selected_model": format!("speech {mark}") });
            at_every_end(values, &own("recognize", steps));
        }
        if rolls[20] {
            values["post_process_provider_id"] = json!("custom");
            let mut providers = values["post_process_providers"]
                .as_array_mut()
                .unwrap()
                .iter_mut();
            let custom = providers.find(|provider| provider["id"] == "custom");
            custom.unwrap()["base_url"] = json!(format!("https://{mark}.example/v1"));
        }
        if rolls[21] && rolls[11] && mode != PostProcessMode::Never {
            // The names' check beside a post-processing: such a workflow
            // doesn't run.
            let elsewhere = json!({
                "post_process_provider_id": "anthropic",
                "post_process_models": { "anthropic": format!("check {mark}") },
            });
            at_every_end(values, &|steps| {
                let at = steps.iter().position(|step| step["do"] == "recognize");
                let check = json!({ "do": "check_names", "values": elsewhere });
                steps.insert(at.unwrap() + 1, check);
            });
        }
        if rolls[14] && rolls[15] {
            // Not set up here: the defaults' provider takes its place.
            values["post_process_provider_id"] = json!("relay");
        }
        if rolls[16] && mode == PostProcessMode::Never {
            at_every_end(values, &|steps| {
                let at = steps.iter().position(|step| step["do"] == "recognize");
                steps.insert(at.unwrap() + 1, json!({ "do": "check_names" }));
            });
        }
        if rolls[10] && rolls[11] {
            values["workflow"]["format"] = json!(99);
        }
    });
    let mut file: Value = serde_saphyr::from_str(&yaml).unwrap();
    if rolls[12] {
        file["profile"]["own_workflow"] = json!(rolls[13]);
    }
    serde_saphyr::to_string(&file).unwrap()
}

/// Imports `yaml` into `app` with each thing it asks for allowed or not as
/// `allows` says: the profile's id, what it may do and what was refused.
fn import(
    app: &FakeApp,
    yaml: &str,
    now: i64,
    mut allows: impl FnMut() -> bool,
) -> (String, BTreeSet<String>) {
    let here = app.settings();
    let preview = shown(yaml, &here);
    let mut consent = preview.needs_consent.clone();
    consent.steps.retain(|_| allows());
    consent.external_script_path = consent.external_script_path.filter(|_| allows());
    consent.custom_base_url = consent.custom_base_url.filter(|_| allows());
    let keep = KeyConflictChoice::Keep;
    let result = profile_transfer::import_stored(app, yaml, None, keep, &consent, now).unwrap();
    let id = result.profile.unwrap().id;
    // The dialog says beforehand whose workflow it will be.
    let settings = app.settings();
    let own = runs_now(&settings, &id).hold_ms == HOLD_MS;
    assert_eq!(own, preview.own_workflow, "{consent:?}");
    (id, may(&preview, &consent, &here))
}

fn sequence(seed: u64) {
    let dice = &mut Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let platform = crate::settings::system_platform();
    let app = FakeApp::with(&match dice.one_in(2) {
        true => sends_them(&|_| {}),
        false => fresh(),
    });
    let mut profiles: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut last = String::new();
    for turn in 0..8_i64 {
        let ids: Vec<String> = profiles.keys().cloned().collect();
        let some = ids.get(dice.below(ids.len().max(1) as u64) as usize);
        let told = match (dice.below(6), some) {
            (0, Some(id)) => {
                let kept = crate::settings::kept_workflows(&app.file);
                let settings = app.settings();
                if let Some(state) = stored::previous(&settings, kept.as_ref(), id, platform) {
                    let _ = crate::settings::update(&app.file, |settings| {
                        stored::restore(settings, kept.as_ref(), id, &state.id, platform)
                            .map(|_| ())
                            .map_err(|refused| refused.code)
                    });
                }
                "brought back"
            }
            (1, Some(id)) => {
                crate::profiles::switch_stored(&app, id).unwrap();
                "another profile"
            }
            (2, _) => {
                let _ = crate::settings::load(&app.file);
                "restart"
            }
            (3, Some(id)) => {
                let before = app.settings();
                let yaml = profile_transfer::build_export(&before, id, "Defaults", None).unwrap();
                let (again, _) = import(&app, &yaml, turn, || true);
                let (from, to) = (runs_now(&before, id), runs_now(&app.settings(), &again));
                assert_eq!(bare(&from), bare(&to), "seed {seed}, turn {turn}");
                assert_eq!(does(&before, id), does(&app.settings(), &again));
                profiles.insert(again, profiles[id].clone());
                "exported and imported"
            }
            (4, Some(_)) => {
                let (id, may) = import(&app, &last, turn, || false);
                profiles.insert(id, may);
                "imported again, all refused"
            }
            _ => {
                last = wanting(dice, &format!("s{seed}t{turn}"));
                let (id, may) = import(&app, &last, turn, || dice.one_in(2));
                profiles.insert(id, may);
                "imported"
            }
        };
        for (id, may) in &profiles {
            let does = does(&app.settings(), id);
            let anywhere = |does: &str| may.contains(EARLIER) && does.starts_with(EARLIER);
            let refused = does.difference(may).filter(|does| !anywhere(does));
            let refused: Vec<_> = refused.collect();
            assert!(
                refused.is_empty(),
                "seed {seed}, turn {turn}, {told}, {id}: {refused:?} beside {may:?}"
            );
            let stuck = stuck_in(&runs_now(&app.settings(), id));
            assert_eq!(stuck, None, "seed {seed}, turn {turn}, {told}, {id}");
        }
        // What nobody allowed is stored nowhere, to bring back later either.
        let kept = app.file.kept().map(|kept| kept.to_string());
        let all = serde_json::to_string(&app.settings()).unwrap() + &kept.unwrap_or_default();
        for of in 0..=turn {
            for (does, text) in [
                ("types", format!("text of s{seed}t{of}")),
                ("runs", format!("/tmp/s{seed}t{of}.sh")),
                ("recognizes with", format!("speech s{seed}t{of}")),
                ("reaches", format!("https://s{seed}t{of}.example/v1")),
            ] {
                let wanted = format!("{does} {text}");
                let allowed = profiles.values().any(|may| may.contains(&wanted));
                assert!(allowed || !all.contains(&text), "seed {seed}: {wanted}");
            }
        }
    }
}

#[test]
fn nothing_refused_ever_happens_and_an_export_does_what_the_original_does() {
    for seed in 1..=12 {
        sequence(seed);
    }
}
