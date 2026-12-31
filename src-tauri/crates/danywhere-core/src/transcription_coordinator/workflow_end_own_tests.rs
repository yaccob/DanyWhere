//! What becomes of a text whose recording ends without a key (a service or
//! "Copy Last Transcript", the overlay's "Insert" while another app holds the
//! keys, a key held into another profile), where a person drew the ends of the
//! profile in front anew: from the keys and the page's changes to whether a
//! language model gets the text, and by which prompt. As it is: only an end that
//! stands for one of the lists says it (`workflow::stored`'s `no_exit`), a drawn
//! one of its own never does, and the text goes to nobody.

use super::*;

/// A third key, beside [`HERE`] and [`ELSEWHERE`].
const THIRD: &str = "ctrl+f11";

const FIRST: Option<&str> = Some("prompt_1797000000001");
const SECOND: Option<&str> = Some("prompt_1797000000002");

/// How a recording ends that a key began.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    /// By letting go of that key.
    ItsKey,
    /// By a service, or "Copy Last Transcript".
    Service,
    /// By the overlay's button while another app holds the keys.
    Button,
}

const WITHOUT_A_KEY: [By; 2] = [By::Service, By::Button];

/// What a dictation's end does with the text: the profile whose language model
/// gets it, the prompt, and whether a key is pressed after it.
type Does = (Option<&'static str>, Option<String>, bool);

const TO_NOBODY: Does = (None, None, false);

/// `key` held records, and letting go of it is an end of its own that presses ↩
/// and asks a language model with `prompt`, or neither. The `nr` tells the
/// states apart.
fn own_end(nr: u32, key: &str, prompt: Option<&str>) -> [Edit; 2] {
    let records = Target::New(nr);
    let start = exit(REST_, On::Press, key, records);
    let mut end = drawn_end(records, On::Release, key, prompt.is_some());
    let Edit::AddExit { steps, .. } = &mut end else {
        unreachable!()
    };
    for step in steps {
        if step.action == Action::PostProcess {
            step.prompt_id = prompt.map(str::to_string);
        }
    }
    [doing(start, &[Action::StartRecording]), end]
}

/// `settings` with an end of its own on each key of `ends` in `layer`, in this
/// order in the file, and without the lists' ends unless `beside` them.
fn with_own_ends(
    settings: &AppSettings,
    layer: Option<&str>,
    ends: &[(&str, Option<&str>)],
    beside: bool,
) -> AppSettings {
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let kept = app::workflow_for(rules(), &keys_of(settings, layer), platform, library);
    let listed = kept.made.workflow.exits.iter().filter(|exit| {
        let ends = matches!(kept.made.origins.get(&exit.id), Some(Origin::Ends(_)));
        !beside && ends && exit.on != On::Command
    });
    let gone = listed.map(|exit| Edit::RemoveExit {
        exit: exit.id.clone(),
    });
    let mut edits: Vec<_> = gone.collect();
    for (nr, (key, prompt)) in (1..).zip(ends) {
        edits.extend(own_end(nr, key, *prompt));
    }
    let settings = edited(
        settings,
        layer.unwrap_or(DEFAULT_PROFILE_ID),
        edits,
        platform,
    );
    let kept = app::workflow_for(rules(), &keys_of(&settings, layer), platform, library);
    let own = kept.made.workflow.exits.iter().filter(|exit| {
        let origin = kept.made.origins.get(&exit.id);
        matches!(origin, Some(Origin::Ends(EndChoice::OfBox(_))))
    });
    let own: Vec<_> = own.filter_map(|exit| exit.keys.as_deref()).collect();
    let drawn: Vec<_> = ends.iter().map(|(key, _)| *key).collect();
    assert_eq!(own, drawn, "the ends of their own, in the file's order");
    settings
}

/// Two profiles in `mode`, whose lists ask a language model at every end where
/// `lists` do, each with a provider of its own.
fn in_mode(library: KeyboardImplementation, mode: PostProcessMode, lists: bool) -> AppSettings {
    let asks = |values: &mut ProfileValues| {
        let (hold, end) = (lists, lists);
        Asks { hold, end }.set(values);
        values.post_process_mode = mode;
    };
    asking_apart(two_profiles(library, asks, asks))
}

/// `key` held in `began` and the recording ended `by` that with `front` in front.
fn played(settings: &AppSettings, key: &str, [began, front]: [Option<&str>; 2], by: By) -> Does {
    let library = settings.keyboard_implementation;
    let mut desk = Desk::new(settings, KeyPlatform::current(), library);
    desk.profile(began);
    desk.press(key);
    desk.until(desk.now + 2 * HOLD_MS);
    desk.profile(front);
    assert!(desk.records(), "{key} holds a recording");
    match by {
        By::ItsKey => desk.release(key),
        By::Service => desk.command(Command::Finish { end: None }),
        By::Button => desk.command(Command::Finish {
            end: Some(EndChoice::InsertOnly),
        }),
    }
    assert!(!desk.records(), "{by:?} ends it");
    let snapshot = ends_with(&desk, began, front);
    let (_, _, asks, presses) = does(&snapshot);
    let provider = [None, Some(WORK)]
        .map(provider_of)
        .into_iter()
        .find(|one| *one == snapshot.settings.post_process_provider_id);
    let to = asks.then(|| provider.expect("a profile's provider"));
    (to, snapshot.taken.prompt_id.filter(|_| asks), presses)
}

/// With each library, in each profile and in both modes that may ask a language
/// model, the lists' ends asking none or each, for a workflow with nothing but the `ends` of its own: each does what is
/// drawn once its key is let go of, and without a key the text goes to nobody,
/// whichever of the keys the recording was begun with.
fn goes_to_nobody_without_a_key(ends: &[(&str, Option<&str>)]) {
    for library in LIBRARIES {
        for (mode, lists) in [
            (PostProcessMode::WithInstructionKey, false),
            (PostProcessMode::Always, true),
        ] {
            for layer in [None, Some(WORK)] {
                let settings = in_mode(library, mode, lists);
                let settings = with_own_ends(&settings, layer, ends, false);
                for (key, prompt) in ends {
                    let name = format!("{}, {mode:?}, {layer:?}, {key}", library_name(library));
                    let to = prompt.map(|_| provider_of(layer));
                    let drawn = (to, prompt.map(str::to_string), prompt.is_some());
                    let found = played(&settings, key, [layer; 2], By::ItsKey);
                    assert_eq!(found, drawn, "{name}");
                    for by in WITHOUT_A_KEY {
                        let found = played(&settings, key, [layer; 2], by);
                        assert_eq!(found, TO_NOBODY, "{name}, {by:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn with_nothing_but_own_ends_that_all_post_process_alike_the_text_goes_to_nobody() {
    goes_to_nobody_without_a_key(&[(HERE, FIRST)]);
    goes_to_nobody_without_a_key(&[(HERE, FIRST), (ELSEWHERE, FIRST)]);
}

#[test]
fn with_nothing_but_own_ends_one_of_which_post_processes_the_text_goes_to_nobody() {
    goes_to_nobody_without_a_key(&[(HERE, FIRST), (ELSEWHERE, None)]);
    goes_to_nobody_without_a_key(&[(HERE, None), (ELSEWHERE, FIRST)]);
}

#[test]
fn with_nothing_but_own_ends_of_two_prompts_the_text_goes_to_nobody() {
    goes_to_nobody_without_a_key(&[(HERE, FIRST), (ELSEWHERE, SECOND)]);
}

/// Beside the lists' ends one of its own says nothing for an end without a key,
/// not even where its own key holds the recording: the lists' end does.
#[test]
fn beside_the_lists_ends_one_of_its_own_says_nothing_without_a_key() {
    for library in LIBRARIES {
        for layer in [None, Some(WORK)] {
            for (own, lists) in [(FIRST, false), (None, true)] {
                let mode = match lists {
                    true => PostProcessMode::Always,
                    false => PostProcessMode::WithInstructionKey,
                };
                let settings = in_mode(library, mode, lists);
                let settings = with_own_ends(&settings, layer, &[(HERE, own)], true);
                for by in WITHOUT_A_KEY {
                    let name = format!("{}, {layer:?}, {own:?}, {by:?}", library_name(library));
                    let expected = (lists.then(|| provider_of(layer)), None, false);
                    let found = played(&settings, HERE, [layer; 2], by);
                    assert_eq!(found, expected, "{name}");
                }
            }
        }
    }
}

/// A key held into another profile, where it means nothing and all ends are drawn
/// anew: letting go of it ends the recording there without a key of that one, and
/// the text goes to nobody, whatever those ends say, and whatever the one says
/// that is drawn where it began.
#[test]
fn a_key_held_into_a_profile_with_nothing_but_own_ends_sends_the_text_to_nobody() {
    let there = [
        [FIRST, FIRST],
        [FIRST, None],
        [None, FIRST],
        [FIRST, SECOND],
        [None, None],
    ];
    each_way(|library, ways, asks, name| {
        let [began, front] = ways;
        let mode = match asks {
            true => PostProcessMode::Always,
            false => PostProcessMode::WithInstructionKey,
        };
        for prompts in there {
            let mut drawn = [
                (front, vec![(ELSEWHERE, prompts[0]), (THIRD, prompts[1])]),
                (began, vec![(HERE, FIRST.filter(|_| asks))]),
            ];
            // The defaults' last, as in `drawn_in_both`.
            drawn.sort_by_key(|(layer, _)| layer.is_none());
            let mut settings = in_mode(library, mode, asks);
            for (layer, ends) in drawn {
                settings = with_own_ends(&settings, layer, &ends, false);
            }
            let found = played(&settings, HERE, ways, By::ItsKey);
            assert_eq!(found, TO_NOBODY, "{name}, {prompts:?}");
        }
    });
}
