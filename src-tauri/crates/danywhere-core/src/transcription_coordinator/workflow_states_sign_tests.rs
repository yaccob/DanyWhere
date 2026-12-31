//! What the overlay says of the workflow's state while a person dictates and
//! switches: the coordinator at its [`Desk`], and what it tells taken to the
//! overlay as `app_ports::workflow_circle` does.

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::*;
use crate::circle_sign::tests::App as Overlay;
use crate::circle_sign::CircleSign;
use crate::workflow::{WorkflowCircleNow, TOGGLE};

/// Goes on to the next named state, and from the last one to rest.
const NEXT: &str = SWITCH;
/// Down it leads from rest to a state, up it leads back.
const HOLDS: &str = "ctrl+f7";
/// Begins a dictation in the first named state.
const LETTER: &str = "t";

/// The desk, its overlay, and what that said, one after the other; "-" is
/// nothing.
struct Seen {
    desk: Desk,
    overlay: Overlay,
    told: Standing,
    said: Vec<String>,
    key: String,
    /// The key that cancels a dictation [`over`] a state.
    drops: String,
}

impl Seen {
    /// The factory's workflow, whose tapped dictation ends in a state until
    /// the key that ends it is up, and with two named states.
    fn new(platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let (one, two, held) = (THREE, Target::New(3), Target::New(4));
        let named = |circle, name: &str| Edit::SetCircleName {
            circle,
            name: Some(name.to_string()),
        };
        let edits = vec![
            Edit::SetTarget {
                exit: known.end.id.clone(),
                to: TWO,
            },
            exit(TWO, On::Release, &known.key, REST_),
            exit(REST_, On::Press, NEXT, one),
            exit(one, On::Press, NEXT, two),
            exit(two, On::Press, NEXT, REST_),
            doing(
                exit(one, On::Press, LETTER, Target::Circle(known.free)),
                &[Action::StartRecording],
            ),
            exit(REST_, On::Press, HOLDS, held),
            exit(held, On::Release, HOLDS, REST_),
            named(TWO, "Ends"),
            named(one, "One"),
            named(two, "Two"),
            named(held, "Held"),
        ];
        // Work keeps the factory's workflow.
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&settings, WORK, own, platform);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        Self::at(&settings, platform, library, known.key)
    }

    fn at(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        key: String,
    ) -> Self {
        let mut desk = Desk::new(settings, platform, library);
        desk.busy = true;
        Self {
            desk,
            overlay: Overlay::new(true, true),
            told: Standing::default(),
            said: Vec::new(),
            key,
            drops: String::new(),
        }
    }

    fn does(&mut self, what: impl FnOnce(&mut Desk)) {
        what(&mut self.desk);
        let works = self.desk.records() || self.desk.is_at_work();
        let worked = self.overlay.screen.taken.get();
        if works && !worked {
            self.overlay.screen.recording_begins();
            self.looks();
        }
        let (now, passes, standing) = {
            let mut app = self.desk.shared.app();
            let (layer, kept) = (app.layer_name(), app.kept());
            let circle = app.standing.circle_of(&kept);
            let passes = kept.passes(circle, &app.standing.held);
            let now = WorkflowCircleNow::of(&layer, &kept, circle);
            (now, passes, app.standing.clone())
        };
        let why = standing.why.filter(|_| standing != self.told);
        self.told = standing;
        self.overlay.stands(now, passes, why);
        self.looks();
        if worked && !works {
            self.overlay.overlay_hidden();
            self.looks();
        }
    }

    fn looks(&mut self) {
        let says = match self.overlay.screen.says() {
            None => "-".to_string(),
            Some(CircleSign::Rest) => "rest".to_string(),
            Some(CircleSign::Named { name }) => name,
            Some(other) => format!("{other:?}"),
        };
        let before = self.said.last().map_or("-", String::as_str);
        if before != says {
            self.said.push(says);
        }
    }

    fn taps(&mut self, combo: &str) {
        self.does(|desk| desk.press(combo));
        self.does(|desk| desk.release(combo));
    }

    /// A dictation from rest or from the first state, by a tap of `start`,
    /// up to the press that ends it.
    fn dictates(&mut self, start: &str) {
        self.taps(start);
        assert!(self.desk.records(), "{start} begins a dictation");
        let key = self.key.clone();
        self.does(|desk| desk.press(&key));
        assert!(!self.desk.records(), "{key} ends it");
    }

    /// A dictation from rest that its key holds past the hold time.
    fn holds(&mut self) {
        let key = self.key.clone();
        self.does(|desk| desk.press(&key));
        self.does(|desk| desk.until(desk.now + 2 * HOLD_MS));
        assert!(self.desk.records(), "held");
    }

    fn lets_go(&mut self) {
        let key = self.key.clone();
        self.does(|desk| desk.release(&key));
    }

    fn text_is_in(&mut self) {
        self.does(Desk::finish);
    }

    fn time_passes(&mut self) {
        self.overlay.time_passes();
        self.looks();
    }
}

/// What a person does, and what the overlay says then.
type Case = (&'static str, fn(&mut Seen), &'static [&'static str]);

/// Whatever leads to rest is said for a moment, also out of a state that
/// lasts while a key is down, of which nothing is said itself.
const CASES: &[Case] = &[
    (
        "tapped, the key up before the text is in",
        |seen| {
            seen.dictates(&seen.key.clone());
            seen.lets_go();
            seen.text_is_in();
        },
        &["rest", "-"],
    ),
    (
        "tapped, the key down longer than the text takes",
        |seen| {
            seen.dictates(&seen.key.clone());
            seen.text_is_in();
            seen.lets_go();
        },
        &["rest", "-"],
    ),
    (
        "tapped twice, one after the other",
        |seen| {
            for _ in 0..2 {
                seen.dictates(&seen.key.clone());
                seen.lets_go();
                seen.text_is_in();
            }
        },
        &["rest", "-", "rest", "-"],
    ),
    (
        "tapped in the factory's workflow, which has no state to end in",
        |seen| {
            seen.does(|desk| desk.profile(Some(WORK)));
            seen.dictates(&seen.key.clone());
            seen.lets_go();
            seen.text_is_in();
        },
        &[],
    ),
    (
        "held: no state lies between the recording and rest",
        |seen| {
            let key = seen.key.clone();
            seen.does(|desk| desk.press(&key));
            seen.does(|desk| desk.until(desk.now + 2_000));
            assert!(seen.desk.records(), "held");
            seen.lets_go();
            assert!(!seen.desk.records(), "let go of");
            seen.text_is_in();
        },
        &[],
    ),
    (
        "cancelled: it is where it began",
        |seen| {
            seen.taps(&seen.key.clone());
            seen.does(Desk::escape);
            assert!(!seen.desk.records(), "cancelled");
        },
        &[],
    ),
    (
        "over two states back to rest",
        |seen| {
            for _ in 0..3 {
                seen.taps(NEXT);
            }
        },
        &["One", "Two", "rest", "-"],
    ),
    (
        "a dictation from a state that ends at rest",
        |seen| {
            seen.taps(NEXT);
            seen.dictates(LETTER);
            seen.lets_go();
            seen.text_is_in();
        },
        &["One", "-", "rest", "-"],
    ),
    (
        "a dictation cancelled in a state",
        |seen| {
            seen.taps(NEXT);
            seen.taps(LETTER);
            seen.does(Desk::escape);
        },
        &["One", "-", "One"],
    ),
    (
        "a state a key holds, and nothing dictated",
        |seen| seen.taps(HOLDS),
        &["rest", "-"],
    ),
    (
        "another profile at rest and back",
        |seen| {
            seen.taps(NEXT);
            seen.does(|desk| desk.profile(Some(WORK)));
            seen.does(|desk| desk.profile(None));
        },
        &["One", "-", "One"],
    ),
    (
        "another profile while the text is worked on",
        |seen| {
            seen.dictates(&seen.key.clone());
            seen.lets_go();
            seen.does(|desk| desk.profile(Some(WORK)));
            seen.text_is_in();
        },
        &[],
    ),
    (
        "another profile while the key is still down",
        |seen| {
            seen.dictates(&seen.key.clone());
            seen.does(|desk| desk.profile(Some(WORK)));
            seen.text_is_in();
            seen.lets_go();
            seen.does(|desk| desk.profile(None));
        },
        &[],
    ),
];

#[test]
fn whatever_leads_to_rest_is_said_for_a_moment() {
    everywhere(|platform, library, name| {
        let mut wrong = Vec::new();
        for (what, does, expected) in CASES {
            let mut seen = Seen::new(platform, library);
            does(&mut seen);
            seen.time_passes();
            if seen.said != *expected {
                let said = &seen.said;
                wrong.push(format!("{what}: {said:?} instead of {expected:?}"));
            }
        }
        assert!(wrong.is_empty(), "{name}:\n{}", wrong.join("\n"));
    });
}

/// Begins a dictation at rest. Tapped, it is pressed again to end it; held, a
/// command ends it, or another key cancels it.
const DICTATES: &str = "ctrl+f10";

/// The state between a dictation's end and rest, which waits for [`DICTATES`]
/// to go up.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Between {
    /// Drawn by a person, without a name.
    Drawn,
    /// Drawn, and the person gave it a name.
    Named,
    /// Made by DanyWhere to complete the workflow.
    Made,
}

/// The factory's workflow with a dictation from rest, whose ends all lead over
/// `between`.
fn over(between: Between, platform: KeyPlatform, library: KeyboardImplementation) -> Seen {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let (secret, holds) = (Target::New(1), Target::New(2));
    let (records, waits) = (Target::New(3), Target::New(4));
    let to = match between {
        Between::Made => REST_,
        _ => waits,
    };
    let mut by_command = ending(holds, TOGGLE, to, &known.end);
    if let Edit::AddExit { on, .. } = &mut by_command {
        *on = On::Command;
    }
    let mut edits = vec![
        doing(
            exit(REST_, On::Press, DICTATES, secret),
            &[Action::StartSecret],
        ),
        doing(
            exit(secret, On::Release, DICTATES, records),
            &[Action::RevealRecording],
        ),
        doing(
            exit(secret, On::Time, DICTATES, holds),
            &[Action::RevealRecording],
        ),
        ending(records, DICTATES, to, &known.end),
        letting_go(holds, DICTATES, REST_, &known.end),
        by_command,
        doing(
            exit(holds, On::Press, &known.key, to),
            &[Action::DiscardRecording],
        ),
    ];
    if between != Between::Made {
        edits.push(exit(waits, On::Release, DICTATES, REST_));
    }
    if between == Between::Named {
        edits.push(Edit::SetCircleName {
            circle: waits,
            name: Some("Waits".to_string()),
        });
    }
    let draws = match between {
        Between::Made => edited,
        _ => drawn_on_the_page,
    };
    let settings = draws(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut seen = Seen::at(&settings, platform, library, DICTATES.to_string());
    seen.drops = known.key;
    seen
}

/// What a person does up to the dictation's end, with [`DICTATES`] down then.
type Way = (&'static str, fn(&mut Seen));

/// Leads to where the dictation began, over no state.
const ESCAPE: &str = "cancelled with Escape";

const WAYS: &[Way] = &[
    ("tapped", |seen| {
        seen.dictates(DICTATES);
        seen.text_is_in();
    }),
    ("held", |seen| {
        seen.holds();
        seen.does(|desk| desk.commanded(TOGGLE));
        seen.text_is_in();
    }),
    ("cancelled by a key", |seen| {
        seen.holds();
        let drops = seen.drops.clone();
        seen.taps(&drops);
    }),
    (ESCAPE, |seen| {
        seen.holds();
        seen.does(Desk::escape);
    }),
];

/// A dictation from rest leads back to rest over a state that lasts while its
/// key is down. Over one that is drawn, with a name or without, the overlay
/// says "rest" for a moment once the key is up; over one DanyWhere made it was
/// rest all along, and nothing is said. Escape leads over none. The tray names no
/// state on the way.
#[test]
fn rest_is_said_for_a_moment_after_a_drawn_state_that_waited_for_the_key() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for between in [Between::Drawn, Between::Named, Between::Made] {
                for (way, does) in WAYS {
                    let system = system_name(platform);
                    let library_ = library_name(library);
                    let name = format!("{system} with {library_}, {between:?}, {way}");
                    let mut seen = over(between, platform, library);
                    does(&mut seen);
                    assert!(!seen.desk.records() && !seen.desk.is_at_work(), "{name}");
                    let waits = seen.desk.in_circle() != Some(REST);
                    assert_eq!(
                        waits,
                        *way != ESCAPE,
                        "{name}: whether a state lies between"
                    );
                    assert_eq!(seen.said, [""; 0], "{name}: the key is down");
                    assert_eq!(seen.overlay.tray_line(), None, "{name}: the key is down");

                    seen.lets_go();
                    assert_eq!(seen.desk.in_circle(), Some(REST), "{name}: up");
                    let said: &[&str] = match between {
                        Between::Drawn | Between::Named if waits => &["rest"],
                        _ => &[],
                    };
                    assert_eq!(seen.said, said, "{name}: the key is up");
                    assert_eq!(seen.overlay.tray_line(), None, "{name}: the key is up");

                    seen.time_passes();
                    let nothing = seen.overlay.screen.says().is_none();
                    assert!(nothing, "{name}: only for a moment");
                }
            }
        }
    }
}

/// Ends a dictation that [`DICTATES`] holds.
const ENDS: &str = "ctrl+f8";

/// The factory's workflow with the states "One" and "Two", which [`NEXT`]
/// leads through. In "One" a held [`DICTATES`] dictates, and [`ENDS`] ends that
/// over `between`, from where it goes on to `to` once [`DICTATES`] is up.
fn from_one(
    between: Between,
    to: Target,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Seen {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let (one, two) = (Target::New(1), Target::New(2));
    let (records, waits) = (Target::New(3), Target::New(4));
    let named = |circle, name: &str| Edit::SetCircleName {
        circle,
        name: Some(name.to_string()),
    };
    let ends_in = match between {
        Between::Made => to,
        _ => waits,
    };
    let mut edits = vec![
        exit(REST_, On::Press, NEXT, one),
        exit(one, On::Press, NEXT, two),
        exit(two, On::Press, NEXT, REST_),
        doing(
            exit(one, On::Press, DICTATES, records),
            &[Action::StartRecording],
        ),
        letting_go(records, DICTATES, one, &known.end),
        ending(records, ENDS, ends_in, &known.end),
        named(one, "One"),
        named(two, "Two"),
    ];
    if between != Between::Made {
        edits.push(exit(waits, On::Release, DICTATES, to));
    }
    if between == Between::Named {
        edits.push(named(waits, "Waits"));
    }
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    Seen::at(&settings, platform, library, DICTATES.to_string())
}

/// A dictation from a named state ends by another key than the one that holds
/// it, and leads elsewhere: from then on the tray doesn't name the state it
/// began in, though that key is still down.
#[test]
fn the_tray_lets_go_of_the_state_a_dictation_began_in_as_it_ends() {
    let named = |name: &str| Some(format!("State: {name}"));
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for between in [Between::Drawn, Between::Named, Between::Made] {
                for (to, after) in [(REST_, None), (Target::New(2), named("Two"))] {
                    let (system, library_) = (system_name(platform), library_name(library));
                    let name = format!("{system} with {library_}, {between:?}, to {after:?}");
                    let mut seen = from_one(between, to, platform, library);
                    seen.taps(NEXT);
                    seen.does(|desk| desk.press(DICTATES));
                    assert!(seen.desk.records(), "{name}");
                    assert_eq!(seen.overlay.tray_line(), named("One"), "{name}: dictates");

                    seen.does(|desk| desk.press(ENDS));
                    seen.text_is_in();
                    seen.does(|desk| desk.release(ENDS));
                    assert!(!seen.desk.records() && !seen.desk.is_at_work(), "{name}");
                    if seen.overlay.tray_line() == named("One") {
                        wrong.push(name.clone());
                    }

                    seen.lets_go();
                    assert_eq!(seen.overlay.tray_line(), after, "{name}: the key is up");
                }
            }
        }
    }
    let count = wrong.len();
    assert!(count == 0, "{count} still name it:\n{}", wrong.join("\n"));
}

/// Where the key's release leads back to the state the dictation began in, the
/// tray names none until then, and that one again from then on. Over a state
/// DanyWhere made the dictation ended there already, and the name stays.
#[test]
fn a_dictation_that_leads_back_to_its_state_is_named_again_once_the_key_is_up() {
    let one = Some("State: One".to_string());
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for between in [Between::Drawn, Between::Named, Between::Made] {
                let (system, library_) = (system_name(platform), library_name(library));
                let name = format!("{system} with {library_}, {between:?}");
                let mut seen = from_one(between, Target::New(1), platform, library);
                seen.taps(NEXT);
                let begins_in = seen.desk.in_circle();
                seen.does(|desk| desk.press(DICTATES));
                assert!(seen.desk.records(), "{name}");
                seen.does(|desk| desk.press(ENDS));
                seen.text_is_in();
                seen.does(|desk| desk.release(ENDS));
                assert!(!seen.desk.records() && !seen.desk.is_at_work(), "{name}");
                let down = one.clone().filter(|_| between == Between::Made);
                assert_eq!(seen.overlay.tray_line(), down, "{name}: the key is down");

                seen.lets_go();
                assert_eq!(seen.desk.in_circle(), begins_in, "{name}: up");
                assert_eq!(seen.overlay.tray_line(), one, "{name}: the key is up");
                assert_eq!(seen.said, ["One", "-", "One"], "{name}");
            }
        }
    }
}

/// A dictation from a named state that ends on the way to rest: the overlay
/// says "rest" for a moment, over a drawn state once the key is up, over one
/// DanyWhere made as soon as the text is in.
#[test]
fn rest_is_said_for_a_moment_after_a_dictation_from_a_named_state() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for between in [Between::Drawn, Between::Named, Between::Made] {
                let (system, library_) = (system_name(platform), library_name(library));
                let name = format!("{system} with {library_}, {between:?}");
                let mut seen = from_one(between, REST_, platform, library);
                seen.taps(NEXT);
                seen.does(|desk| desk.press(DICTATES));
                assert!(seen.desk.records(), "{name}");
                seen.does(|desk| desk.press(ENDS));
                seen.text_is_in();
                seen.does(|desk| desk.release(ENDS));
                let down: &[&str] = match between {
                    Between::Made => &["One", "-", "rest"],
                    _ => &["One", "-"],
                };
                assert_eq!(seen.said, down, "{name}: the key is down");

                seen.lets_go();
                assert_eq!(seen.desk.in_circle(), Some(REST), "{name}: up");
                assert_eq!(seen.said, ["One", "-", "rest"], "{name}: the key is up");
                assert_eq!(seen.overlay.tray_line(), None, "{name}: the key is up");
                seen.time_passes();
                let nothing = seen.overlay.screen.says().is_none();
                assert!(nothing, "{name}: only for a moment");
            }
        }
    }
}
