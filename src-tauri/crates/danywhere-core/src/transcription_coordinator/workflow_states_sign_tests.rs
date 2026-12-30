//! What the overlay says of the workflow's state while a person dictates and
//! switches: the coordinator at its [`Desk`], and what it tells taken to the
//! overlay as `app_ports::workflow_circle` does.

use super::*;
use crate::circle_sign::tests::App as Overlay;
use crate::circle_sign::CircleSign;
use crate::workflow::WorkflowCircleNow;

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
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        Self {
            desk,
            overlay: Overlay::new(true, true),
            told: Standing::default(),
            said: Vec::new(),
            key: known.key,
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
