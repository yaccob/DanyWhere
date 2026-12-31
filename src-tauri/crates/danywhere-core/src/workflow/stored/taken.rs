//! The transition a recording ended through, as whoever carries out its end
//! later knows it: the dictation itself, a redo of it and its entry in History
//! ([`TakenExit`]). Several transitions may end a recording alike and say
//! something else; the end alone then doesn't tell which one was taken.
//! `no_exit::Ends::reading_as` is the one place that asks.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::workflow::edit::as_carried_out;
use crate::workflow::model::{Exit, On, Workflow};

/// A transition by what it does: the SHA-256, in hex, of its actions, its rule
/// for the pieces and whether a command from outside takes it. By that it is
/// found again only while a workflow still has it with the same actions, also
/// in the same one of another profile, which an id alone wouldn't say; and
/// History keeps no text that an action types.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(transparent)]
pub struct TakenExit(String);

impl TakenExit {
    pub(super) fn of(exit: &Exit) -> Self {
        let does = serde_json::json!({
            "command": exit.on == On::Command,
            "steps": as_carried_out(&exit.steps),
            "pieces": exit.pieces,
        });
        let digest = Sha256::digest(does.to_string().as_bytes());
        Self(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// The transition `id` of `workflow`.
    pub fn in_workflow(workflow: &Workflow, id: &str) -> Option<Self> {
        let mut exits = workflow.exits.iter();
        exits.find(|exit| exit.id == id).map(Self::of)
    }

    /// Whether `exit` does what it did.
    pub(super) fn is(&self, exit: &Exit) -> bool {
        *self == Self::of(exit)
    }
}

/// Small workflows where several transitions end a recording alike.
#[cfg(test)]
pub(crate) mod testing {
    use crate::append_text::KeyPlatform;
    use crate::end_keys::EndKey;
    use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
    use crate::settings::AppSettings;
    use crate::start_keys::StartKey;
    use crate::workflow::edit::{Edit, Target};
    use crate::workflow::stored;
    use crate::workflow::{Action, Exit, Followed, KeptWorkflows, On, Step, Workflow, REST};

    /// The id of the end shortcut F9 of both workflows.
    pub(crate) const END: &str = "end";
    /// The id of the hold shortcut of [`held`].
    pub(crate) const HOLD: &str = "hold";

    /// `settings` with exactly these keys, the defaults' workflow made of them.
    fn with_keys(
        mut settings: AppSettings,
        start: Option<&str>,
        hold: Option<&str>,
        end: EndKey,
        instruction: Option<&str>,
    ) -> AppSettings {
        let of = |id: &str, keys: &str| EndKey {
            id: id.to_string(),
            shortcut: keys.to_string(),
            ..EndKey::default()
        };
        let starts = start.map(|keys| StartKey {
            id: "start".to_string(),
            shortcut: keys.to_string(),
        });
        settings.onboarding_completed = true;
        settings.start_keys = starts.into_iter().collect();
        settings.hold_keys = hold.map(|keys| of(HOLD, keys)).into_iter().collect();
        settings.end_keys = vec![EndKey {
            id: END.to_string(),
            shortcut: "f9".to_string(),
            ..end
        }];
        let instructions = instruction.map(|keys| of("say", keys));
        settings.instruction_keys = instructions.into_iter().collect();
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        stored::settle(&mut settings, KeyPlatform::current(), None);
        settings
    }

    /// The defaults' workflow of `settings`.
    pub(crate) fn drawn(settings: &AppSettings) -> Workflow {
        let defaults = settings.default_values.as_ref().expect("the defaults");
        let stored = defaults.workflow.as_ref().expect("a workflow");
        Workflow::from_json(stored).expect("it reads")
    }

    /// The transition `keys` takes out of `from` on `on`.
    pub(crate) fn exit(settings: &AppSettings, from: u32, on: On, keys: &str) -> Exit {
        let exits = drawn(settings).exits;
        let taken =
            |exit: &&Exit| exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys);
        exits
            .iter()
            .find(taken)
            .cloned()
            .unwrap_or_else(|| panic!("no transition for {on:?} {keys} out of {from}: {exits:#?}"))
    }

    /// `settings` with `edits` made in the defaults' workflow, as the page
    /// makes them; every transition out of a state a way leads to runs.
    pub(crate) fn edited(settings: &AppSettings, edits: Vec<Edit>) -> AppSettings {
        let (mut settings, platform) = (settings.clone(), KeyPlatform::current());
        let edit = Edit::Several { edits };
        stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
            .expect("the page takes it");
        stored::settle(&mut settings, platform, None);
        let kept = followed(&settings).kept;
        let runs: Vec<&String> = kept
            .made
            .workflow
            .exits
            .iter()
            .map(|exit| &exit.id)
            .collect();
        let workflow = drawn(&settings);
        let reached = crate::workflow::phases_of(&workflow);
        let stopped = workflow
            .exits
            .iter()
            .filter(|exit| !runs.contains(&&exit.id) && !reached.of(exit.from).is_empty());
        let stopped: Vec<_> = stopped
            .map(|exit| (&exit.id, exit.from, &exit.on, &exit.keys))
            .collect();
        assert!(
            stopped.is_empty(),
            "drawn and doesn't run: {stopped:?} of\n{}",
            picture(&settings)
        );
        settings
    }

    /// What a recording in the defaults follows with `settings`.
    pub(crate) fn followed(settings: &AppSettings) -> Followed {
        let library = settings.keyboard_implementation;
        Followed {
            layer: DEFAULT_PROFILE_ID.to_string(),
            kept: KeptWorkflows::default().of(settings, KeyPlatform::current(), library),
        }
    }

    /// The defaults' workflow in lines, for the tests' messages.
    pub(crate) fn picture(settings: &AppSettings) -> String {
        let origins = &followed(settings).kept.made.origins;
        let workflow = drawn(settings);
        let phases = crate::workflow::phases_of(&workflow);
        let line = |exit: &Exit| {
            let steps: Vec<&str> = exit.steps.iter().map(|step| step.action.name()).collect();
            let keys = exit.keys.as_deref().unwrap_or_default();
            let (from, to) = (exit.from, exit.to);
            let (spoken, origin) = (phases.spoken(from), origins.get(&exit.id));
            format!(
                "{from} {spoken:?} {:?} {keys} -> {to} {steps:?} {origin:?}",
                exit.on
            )
        };
        let lines: Vec<String> = workflow.exits.iter().map(line).collect();
        lines.join("\n")
    }

    const HOME: Target = Target::Circle(REST);

    /// A new transition from the state `from` to `to`; `like`: whose end it is.
    fn adds(from: Target, keys: &str, to: Target, steps: Vec<Step>, like: Option<&Exit>) -> Edit {
        Edit::AddExit {
            from,
            on: On::Press,
            keys: Some(keys.to_string()),
            ms: None,
            to,
            steps,
            like: like.map(|exit| exit.id.clone()),
        }
    }

    /// `keys` begins the text in `to` from rest.
    fn records(keys: &str, to: Target) -> Edit {
        adds(HOME, keys, to, vec![Step::of(Action::StartRecording)], None)
    }

    /// `keys` begins a spoken instruction in `to` from rest.
    fn instructs(keys: &str, to: Target) -> Edit {
        adds(
            HOME,
            keys,
            to,
            vec![Step::of(Action::StartInstruction)],
            None,
        )
    }

    /// `steps`, those of an end that inserts, with a language model asked with
    /// the spoken instruction before that where `asks`, else with none asked.
    fn asking(steps: &[Step], asks: bool) -> Vec<Step> {
        let mut steps = steps.to_vec();
        steps.retain(|step| !crate::workflow::step_values::post_processes(&step.action));
        if asks {
            let mut heard = steps.iter();
            let heard = heard.position(|step| step.action == Action::Recognize);
            let step = Step::of(Action::PostProcessWithInstruction);
            steps.insert(heard.expect("it recognizes") + 1, step);
        }
        steps
    }

    /// Two states in which F8 begins a spoken instruction and F9 ends the
    /// recording: the first, in which F9 begins the text and F8 goes on to the
    /// instruction, and the second, in which F8 begins the instruction from
    /// rest. F9 sends the instruction to a language model out of the first
    /// (`first_asks`) or out of the second, and out of the other only inserts.
    /// F7 inserts a text alone out of the first.
    pub(crate) fn two_states(settings: AppSettings, first_asks: bool) -> AppSettings {
        let settings = with_keys(settings, Some("f9"), None, EndKey::default(), Some("f8"));
        let begin = exit(&settings, REST, On::Press, "f9");
        let end = exit(&settings, begin.to, On::Press, "f9");
        let goes_on = exit(&settings, begin.to, On::Press, "f8");
        let (first, second) = (Target::Circle(begin.to), Target::New(1));
        let edits = vec![
            Edit::SetTarget {
                exit: goes_on.id,
                to: first,
            },
            instructs("f8", second),
            adds(
                second,
                "f9",
                HOME,
                asking(&end.steps, !first_asks),
                Some(&end),
            ),
            // Linux hears a key during a recording that begins something at rest.
            records("f7", first),
            adds(first, "f7", HOME, asking(&end.steps, false), None),
            Edit::SetStepsOfEnd {
                steps: asking(&end.steps, first_asks),
                exit: end.id,
            },
        ];
        edited(&settings, edits)
    }

    /// The numbers of the two states of [`two_states`].
    pub(crate) fn states(settings: &AppSettings) -> (u32, u32) {
        let begins = |keys: &str| exit(settings, REST, On::Press, keys).to;
        (begins("f9"), begins("f8"))
    }

    /// Two states that both record the text or a spoken instruction, F8 begins
    /// the instruction and F9 ends both: the text out of the first with
    /// post-processing, the instruction out of the second. What F9 doesn't end,
    /// F7 does out of the first and F6 out of the second.
    pub(crate) fn both_record_both(mut settings: AppSettings) -> AppSettings {
        settings.post_process_mode = crate::settings::PostProcessMode::Always;
        let settings = with_keys(settings, Some("f9"), None, EndKey::default(), Some("f8"));
        let begin = exit(&settings, REST, On::Press, "f9");
        let end = exit(&settings, begin.to, On::Press, "f9");
        let goes_on = exit(&settings, begin.to, On::Press, "f8");
        let (first, second) = (Target::Circle(begin.to), Target::New(1));
        let inserts = || asking(&end.steps, false);
        let edits = vec![
            instructs("f8", first),
            Edit::SetTarget {
                exit: goes_on.id,
                to: second,
            },
            records("f7", first),
            adds(first, "f7", HOME, inserts(), None),
            adds(second, "f9", HOME, asking(&end.steps, true), Some(&end)),
        ];
        let settings = edited(&settings, edits);
        // Once F9 ends the instruction there, the second state gets the text too.
        let second = Target::Circle(exit(&settings, begin.to, On::Press, "f8").to);
        let edits = vec![
            records("f6", second),
            adds(second, "f6", HOME, inserts(), None),
        ];
        edited(&settings, edits)
    }

    /// A key held to record, F8, whose release only inserts the text, in a
    /// state where F6 records a spoken instruction from rest and sends it, and
    /// beside it the state where the command from outside records, which
    /// `settings`' mode has post-process there as F9 does, F9 with the prompt
    /// `prompt`. Linux hears F6 and F9 since both begin something at rest too.
    pub(crate) fn held(settings: AppSettings, prompt: &str) -> AppSettings {
        let end = EndKey {
            post_processes: true,
            prompt_id: prompt.to_string(),
            ..EndKey::default()
        };
        let settings = with_keys(settings, None, Some("f8"), end, None);
        let release = release(&settings);
        let by_command = drawn(&settings).exits.into_iter().find(|exit| {
            exit.from == REST && crate::workflow::commands::is_for(exit, crate::workflow::TOGGLE)
        });
        let by_command = Target::Circle(by_command.expect("the command begins").to);
        let there = Target::Circle(release.from);
        let edits = vec![
            records("f9", by_command),
            instructs("f6", there),
            adds(there, "f6", HOME, asking(&release.steps, true), None),
        ];
        let settings = edited(&settings, edits);
        // The command stays with the end that is F8's release: where it ends out
        // of the same state, the release would get an end of its own.
        let beside = drawn(&settings)
            .exits
            .into_iter()
            .filter(|exit| exit.from == release.from && exit.on == On::Command);
        let mut edits: Vec<Edit> = beside
            .map(|exit| Edit::RemoveExit { exit: exit.id })
            .collect();
        edits.push(Edit::SetStepsOfEnd {
            exit: release.id,
            steps: asking(&release.steps, false),
        });
        edited(&settings, edits)
    }

    /// The release of F8 that ends the recording of [`held`].
    pub(crate) fn release(settings: &AppSettings) -> Exit {
        let exits = drawn(settings).exits.into_iter();
        let mut releases = exits.filter(|exit| {
            let ends = exit
                .steps
                .iter()
                .any(|step| step.action == Action::Recognize);
            exit.on == On::Release && exit.keys.as_deref() == Some("f8") && ends
        });
        let release = releases.next().expect("F8's release ends");
        assert_eq!(releases.next(), None, "another release of F8 ends");
        release
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{Action, PiecesOverride, Step, REST};

    fn exit(id: &str, on: On, steps: &[Step]) -> Exit {
        Exit {
            id: id.to_string(),
            from: 1,
            on,
            keys: Some("f9".to_string()),
            more_keys: Vec::new(),
            ms: None,
            to: REST,
            steps: steps.to_vec(),
            pieces: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn a_transition_is_known_by_its_actions_and_by_who_takes_it() {
        let steps = [Step::of(Action::Recognize), Step::of(Action::Insert)];
        let key = exit("one", On::Press, &steps);
        let taken = TakenExit::of(&key);
        // Another key's or another place's with the same actions does the same.
        assert!(taken.is(&exit("two", On::Release, &steps)));
        // Out of a secret recording it shows the recording first.
        let shows = [&[Step::of(Action::RevealRecording)], &steps[..]].concat();
        assert!(taken.is(&exit("one", On::Press, &shows)));

        assert!(!taken.is(&exit("one", On::Command, &steps)), "a command's");
        assert!(!taken.is(&exit("one", On::Press, &steps[1..])));
        let pieces = Some(PiecesOverride::factory());
        assert!(!taken.is(&Exit { pieces, ..key }));
    }
}
