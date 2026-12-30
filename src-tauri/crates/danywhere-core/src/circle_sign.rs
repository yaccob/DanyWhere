//! Which state the workflow is in, as a person sees it: a circle without a
//! recording other than rest applies until a box leads out of it, and other
//! keys mean something else there (`workflow::states`), so the overlay and
//! the tray say it.
//!
//! - **Its name** ([`CircleSign`]): the one the person gave the circle, else
//!   "State 2" with the number the workflow's picture writes in it. That
//!   number is the picture's own: the circle's in the stored workflow, but
//!   where several are drawn as one or one more than once
//!   (`src/lib/workflowDiagram/stateNumbers.ts`), so a window that draws tells
//!   it ([`CircleNumbers`]); until then the state is named without one.
//! - **The overlay** ([`CircleTeller`]) has it as long as it applies, wherever
//!   no dictation and no message has the overlay, also where another workflow
//!   applies since the application in front changed. That rest applies again
//!   it says for [`SHOWN_FOR`], where a key, a dictation's end or the way back
//!   to rest led there. Where it takes the keyboard from the application in
//!   front while it shows (`overlay_look::takes_the_keyboard`), each state is
//!   said for that time only, and once.
//! - **A state that is over as soon as a key goes up** ([`Kept::passes`]) is
//!   none for the overlay and the tray: the one before stays
//!   ([`Stand::settled`]).
//! - **The tray** ([`tray_circle`]) has it as long as it applies, above the
//!   line that brings the workflow back to rest, which stands there wherever
//!   the workflow isn't at rest (`tray_menu::to_rest`).
//! - **Neither there** to see (the overlay off, no tray icon): the system's
//!   notification says it instead.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::tray_i18n::TrayStrings;
use crate::workflow::{CircleChange, Kept, WorkflowCircleNow, REST};

/// How long the overlay says that rest applies again, and any state where it
/// takes the keyboard while it shows.
pub const SHOWN_FOR: Duration = Duration::from_secs(3);

/// How many characters of the name stand beside the tray's icon, the "…"
/// of a longer one among them.
pub const BESIDE_ICON_CHARS: usize = 16;

/// The state the workflow is in, as it is named to the person.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CircleSign {
    Rest,
    Named {
        name: String,
    },
    /// Without a name: its number in the workflow's picture.
    Numbered {
        number: u32,
    },
    /// Without a name, and no picture was drawn yet.
    Unnumbered,
}

impl CircleSign {
    pub fn of(now: &WorkflowCircleNow, numbers: &CircleNumbers) -> Self {
        if now.circle == REST {
            return Self::Rest;
        }
        let name = now.name.as_deref().map(on_one_line).unwrap_or_default();
        if !name.is_empty() {
            return Self::Named { name };
        }
        match numbers.of(&now.layer, now.circle) {
            Some(number) => Self::Numbered { number },
            None => Self::Unnumbered,
        }
    }

    /// The name alone, as the overlay has it (`src/overlay/CirclePill.tsx`,
    /// from the same texts).
    pub fn name(&self, strings: &TrayStrings) -> String {
        match self {
            Self::Rest => strings.circle_at_rest.clone(),
            Self::Named { name } => name.clone(),
            Self::Numbered { number } => strings
                .circle_numbered
                .replace("{{n}}", &number.to_string()),
            Self::Unnumbered => strings.circle_unnumbered.clone(),
        }
    }

    /// How long the overlay shows it, unless something else shows before;
    /// `None` as long as it applies. Where the overlay `takes_the_keyboard`
    /// ([`CircleSurface::overlay_takes_the_keyboard`]) nothing stands there.
    pub fn shown_for(&self, takes_the_keyboard: bool) -> Option<Duration> {
        (takes_the_keyboard || *self == Self::Rest).then_some(SHOWN_FOR)
    }

    /// With the word that says what a person's name is of: "State: English".
    pub fn sentence(&self, strings: &TrayStrings) -> String {
        match self {
            Self::Named { name } => strings.circle_named.replace("{{name}}", name),
            _ => self.name(strings),
        }
    }
}

fn on_one_line(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A circle of a workflow and the number its picture writes in it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
pub struct CircleNumber {
    pub circle: u32,
    pub number: u32,
}

/// The circles of a layer's workflow whose number is asked for.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct CirclesToNumber {
    /// `default` or a profile's id.
    pub layer: String,
    pub circles: Vec<u32>,
}

/// The circles of `kept`, the workflow of `layer`, a person sees by their
/// number: those without a recording that have no name. `None` where it has
/// none, as no workflow has that the lists make, so nothing is drawn for it.
pub fn to_number(layer: &str, kept: &Kept) -> Option<CirclesToNumber> {
    let mut circles: Vec<u32> = kept
        .idle
        .iter()
        .copied()
        .filter(|circle| *circle != REST && kept.made.workflow.circle_name(*circle).is_none())
        .collect();
    circles.sort_unstable();
    (!circles.is_empty()).then(|| CirclesToNumber {
        layer: layer.to_string(),
        circles,
    })
}

/// The numbers of the circles in the pictures of the layers' workflows, as
/// drawn last. One per app.
#[derive(Debug, Default)]
pub struct CircleNumbers(Mutex<HashMap<String, Vec<CircleNumber>>>);

impl CircleNumbers {
    /// The picture of `layer`'s workflow has `numbers` now; whether that is
    /// another answer than before.
    pub fn tell(&self, layer: &str, numbers: Vec<CircleNumber>) -> bool {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let before = known.insert(layer.to_string(), numbers.clone());
        before.unwrap_or_default() != numbers
    }

    fn of(&self, layer: &str, circle: u32) -> Option<u32> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(layer)?
            .iter()
            .find(|one| one.circle == circle)
            .map(|one| one.number)
    }
}

/// The state as the tray has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayCircle {
    /// The menu's line, with the whole name.
    pub line: String,
    /// Beside the icon, where the system shows text there.
    pub title: Option<String>,
    /// The tooltip's line, elsewhere.
    pub tooltip: Option<String>,
}

/// The tray's part for `sign`; `None` at rest, where the tray looks as it
/// does without states.
pub fn tray_circle(
    sign: &CircleSign,
    platform: KeyPlatform,
    strings: &TrayStrings,
) -> Option<TrayCircle> {
    if *sign == CircleSign::Rest {
        return None;
    }
    let line = sign.sentence(strings);
    let (title, tooltip) = match platform {
        KeyPlatform::Macos | KeyPlatform::Linux => (Some(cut(&sign.name(strings))), None),
        KeyPlatform::Windows => (None, Some(line.clone())),
    };
    Some(TrayCircle {
        line,
        title,
        tooltip,
    })
}

/// `name` in [`BESIDE_ICON_CHARS`] at most.
fn cut(name: &str) -> String {
    if name.chars().count() <= BESIDE_ICON_CHARS {
        return name.to_string();
    }
    let kept: String = name.chars().take(BESIDE_ICON_CHARS - 1).collect();
    format!("{}…", kept.trim_end())
}

/// What stands beside the tray's icon: the state, then the numbers of the
/// collected pieces. The name is set apart (Unicode's isolates), so one
/// written from right to left doesn't turn the numbers round.
pub fn beside_icon(circle: Option<&TrayCircle>, collected: Option<&str>) -> Option<String> {
    let name = circle.and_then(|circle| circle.title.as_deref());
    match (name, collected) {
        (Some(name), Some(numbers)) => Some(format!("\u{2068}{name}\u{2069}  {numbers}")),
        (one, other) => one.or(other).map(str::to_string),
    }
}

/// Where the workflow is, as the teller goes by it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub now: WorkflowCircleNow,
    /// Whether that is over with a key that is down ([`Kept::passes`]).
    pub passes: bool,
    /// Where it is for a person, on the overlay and in the tray: `now`, but
    /// where that passes, where it was before, and rest where another
    /// workflow applies since.
    pub settled: WorkflowCircleNow,
}

impl Stand {
    /// The workflow is in `now` after `before`, the one told last, and why:
    /// `said` is the coordinator's word ([`CircleChange::between`]).
    pub fn after(
        before: Option<&Self>,
        now: WorkflowCircleNow,
        passes: bool,
        said: Option<CircleChange>,
    ) -> (Self, Option<CircleChange>) {
        let why = CircleChange::between(before.map(|before| &before.now), &now, said);
        let settled = match before {
            _ if !passes => now.clone(),
            Some(before) if why != Some(CircleChange::Workflow) => before.settled.clone(),
            _ => WorkflowCircleNow::at_rest(&now.layer),
        };
        let stand = Self {
            now,
            passes,
            settled,
        };
        (stand, why)
    }
}

/// The overlay and the notification, as the teller needs them.
pub trait CircleSurface {
    /// The overlay is switched on.
    fn overlay_shows(&self) -> bool;
    /// A recording has the overlay or is about to, a dictation still works
    /// on its text under it, or a notice shows there.
    fn overlay_taken(&self) -> bool;
    /// Nothing shows on the overlay, or only a state that stands there.
    fn overlay_gives_way(&self) -> bool;
    /// The overlay takes the keyboard from the application in front while it
    /// shows (`overlay_look::takes_the_keyboard`).
    fn overlay_takes_the_keyboard(&self) -> bool;
    /// Says it on the overlay for its time ([`CircleSign::shown_for`]), in the
    /// place of what it said before.
    fn say_on_overlay(&self, sign: &CircleSign);
    /// Where a state still shows there, names it `sign`; else nothing.
    fn rename_on_overlay(&self, sign: &CircleSign);
    /// Takes it off the overlay where it still shows.
    fn take_off_overlay(&self);
    /// Says it as the system's notification where no tray icon is there to
    /// see; asks the system on a thread of its own.
    fn notify_without_tray(&self, sign: &CircleSign);
}

/// What the overlay says of the workflow's state. One per app.
#[derive(Debug, Default)]
pub struct CircleTeller(Mutex<Said>);

#[derive(Debug, Default)]
struct Said {
    /// The overlay couldn't say yet what it says for a time only: that rest
    /// applies again, or any state where it takes the keyboard.
    owes: bool,
    /// [`Stand::settled`] as told last; none is rest.
    settled: Option<WorkflowCircleNow>,
}

impl CircleTeller {
    /// The workflow is where `stand` says now, named `sign`, because of `why`;
    /// `None` where only [`Stand::passes`] is another.
    pub fn changed(
        &self,
        surface: &impl CircleSurface,
        stand: &Stand,
        sign: &CircleSign,
        why: Option<CircleChange>,
    ) {
        if why == Some(CircleChange::Workflow) {
            self.settles(&stand.settled);
            self.owe(false);
            let says = !stand.passes && Self::stands(surface, sign) && surface.overlay_shows();
            if says && !surface.overlay_taken() && surface.overlay_gives_way() {
                surface.say_on_overlay(sign);
            } else {
                // A message there, such as the profile's name, has its time:
                // its hide brings the state (`overlay_free`), and so does that
                // of a word on the workflow before.
                surface.take_off_overlay();
            }
            return;
        }
        if stand.passes {
            return;
        }
        let is_back = !self.settles(&stand.settled);
        if is_back && !self.said().owes {
            // Only a state that passed lay between, so it was said already.
            self.overlay_free(surface, stand, sign);
        } else if !surface.overlay_shows() {
            self.owe(false);
            surface.take_off_overlay();
            surface.notify_without_tray(sign);
        } else if surface.overlay_taken() {
            self.owe(!Self::stands(surface, sign));
            // By a dictation that shows nothing, the state before may stand.
            surface.take_off_overlay();
        } else {
            self.owe(false);
            surface.say_on_overlay(sign);
        }
    }

    /// Whether `sign` stands on the overlay as long as it applies.
    fn stands(surface: &impl CircleSurface, sign: &CircleSign) -> bool {
        sign.shown_for(surface.overlay_takes_the_keyboard())
            .is_none()
    }

    /// The overlay may be free (it was hidden, or a dictation is over): the
    /// state that applies by now (`sign`) comes back where it stands there,
    /// and one with a time of its own is said where it couldn't be meanwhile.
    pub fn overlay_free(&self, surface: &impl CircleSurface, stand: &Stand, sign: &CircleSign) {
        if stand.passes || surface.overlay_taken() || !surface.overlay_gives_way() {
            return;
        }
        let owes = self.owe(false);
        if (owes || Self::stands(surface, sign)) && surface.overlay_shows() {
            surface.say_on_overlay(sign);
        }
    }

    /// The overlay was switched on or off, or has another place: a state shows
    /// only while it is on, and there.
    pub fn overlay_set(&self, surface: &impl CircleSurface, stand: &Stand, sign: &CircleSign) {
        if surface.overlay_shows() {
            self.overlay_free(surface, stand, sign);
        } else {
            surface.take_off_overlay();
        }
    }

    /// The pictures were drawn with other numbers, and the state now is `sign`
    /// by them: said in the place of the number the overlay may still show.
    pub fn numbered(&self, surface: &impl CircleSurface, sign: &CircleSign) {
        if matches!(sign, CircleSign::Numbered { .. } | CircleSign::Unnumbered) {
            surface.rename_on_overlay(sign);
        }
    }

    /// Never held while `surface` is called: a hide asks again at once.
    fn said(&self) -> MutexGuard<'_, Said> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes whether a word is still to be said; what was noted before.
    fn owe(&self, owes: bool) -> bool {
        std::mem::replace(&mut self.said().owes, owes)
    }

    /// Notes where the workflow is for a person ([`Stand::settled`]); whether
    /// it was elsewhere before.
    fn settles(&self, settled: &WorkflowCircleNow) -> bool {
        let before = self.said().settled.replace(settled.clone());
        match before {
            Some(before) => before != *settled,
            None => settled.circle != REST,
        }
    }
}

#[cfg(test)]
mod tests;
