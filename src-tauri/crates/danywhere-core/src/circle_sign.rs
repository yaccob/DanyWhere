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
//! - **The overlay** ([`CircleTeller`]) says it for [`SHOWN_FOR`] at each
//!   change a key, a dictation's end or the way back to rest made, once no
//!   dictation and no notice has the overlay. Where another workflow
//!   applies, since the application in front changed, it says nothing.
//! - **The tray** ([`tray_circle`]) has it as long as it applies, above the
//!   line that brings the workflow back to rest, which stands there wherever
//!   the workflow isn't at rest (`tray_menu::to_rest`).
//! - **Neither there** to see (the overlay off, no tray icon): the system's
//!   notification says it instead.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::tray_i18n::TrayStrings;
use crate::workflow::{CircleChange, Kept, WorkflowCircleNow, REST};

/// How long the overlay says it.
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

    /// How long the overlay shows it, unless something else shows before.
    pub fn shown_for(&self) -> Option<Duration> {
        Some(SHOWN_FOR)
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
    /// Says it on the overlay for [`SHOWN_FOR`], in the place of what it
    /// said before.
    fn say_on_overlay(&self, sign: &CircleSign);
    /// Where a state still shows there, names it `sign` for the rest of its
    /// time; else nothing.
    fn rename_on_overlay(&self, sign: &CircleSign);
    /// Takes it off the overlay where it still shows.
    fn take_off_overlay(&self);
    /// Says it as the system's notification where no tray icon is there to
    /// see; asks the system on a thread of its own.
    fn notify_without_tray(&self, sign: &CircleSign);
}

/// What the overlay still has to say. One per app.
#[derive(Debug, Default)]
pub struct CircleTeller {
    owed: Mutex<bool>,
}

impl CircleTeller {
    /// The workflow is in the state `sign` now, because of `why`.
    pub fn changed(
        &self,
        surface: &impl CircleSurface,
        _stand: &Stand,
        sign: &CircleSign,
        why: Option<CircleChange>,
    ) {
        if why == Some(CircleChange::Workflow) {
            self.owe(false);
            surface.take_off_overlay();
        } else if !surface.overlay_shows() {
            self.owe(false);
            surface.notify_without_tray(sign);
        } else if surface.overlay_taken() {
            self.owe(true);
        } else {
            self.owe(false);
            surface.say_on_overlay(sign);
        }
    }

    /// The overlay was hidden: a state it couldn't say meanwhile is said
    /// now, as it is by now (`sign`).
    pub fn overlay_free(&self, surface: &impl CircleSurface, _stand: &Stand, sign: &CircleSign) {
        if surface.overlay_taken() || !self.owe(false) {
            return;
        }
        if surface.overlay_shows() {
            surface.say_on_overlay(sign);
        }
    }

    /// The overlay was switched on or off, or has another place.
    pub fn overlay_set(&self, _surface: &impl CircleSurface, _stand: &Stand, _sign: &CircleSign) {}

    /// The pictures were drawn with other numbers, and the state now is `sign`
    /// by them: said in the place of the number the overlay may still show.
    pub fn numbered(&self, surface: &impl CircleSurface, sign: &CircleSign) {
        if matches!(sign, CircleSign::Numbered { .. } | CircleSign::Unnumbered) {
            surface.rename_on_overlay(sign);
        }
    }

    /// Notes whether a state is still to be said; what was noted before.
    fn owe(&self, owed: bool) -> bool {
        std::mem::replace(
            &mut *self.owed.lock().unwrap_or_else(PoisonError::into_inner),
            owed,
        )
    }
}

#[cfg(test)]
mod tests;
