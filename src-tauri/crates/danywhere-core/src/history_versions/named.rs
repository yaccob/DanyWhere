//! DanyWhere: which version a window means. A number alone means another
//! version as soon as one beneath it was deleted, came back or was moved,
//! and the window hears of that a moment later than it happens; so a window
//! names the version as it showed it ([`VersionName`]), and what is done is
//! done to that one, wherever it is by then, or to none.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{move_version, HistoryVersion, VersionAuthor, VersionError, VersionStep};

/// A version as the window showed it when the person chose it. It is known
/// again by its text and by who made each of its steps and when, all of
/// which the database keeps anyway: a version corrected since is another
/// one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VersionName {
    /// Its number then, counted from the bottom: where it is looked for
    /// first, and which of two that are alike is meant.
    pub index: u32,
    pub text: String,
    pub steps: Vec<StepName>,
}

/// One step of a [`VersionName`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StepName {
    pub by: VersionAuthor,
    /// Unix milliseconds, `None` as in the step itself.
    pub at: Option<i64>,
}

impl StepName {
    fn of(step: &VersionStep) -> Self {
        Self {
            by: step.by,
            at: step.at,
        }
    }
}

impl VersionName {
    /// Version `index` of `versions`, named as a window names it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn of(versions: &[HistoryVersion], index: usize) -> Self {
        Self {
            index: u32::try_from(index).unwrap_or(u32::MAX),
            text: versions[index].text.clone(),
            steps: versions[index].steps.iter().map(StepName::of).collect(),
        }
    }

    fn names(&self, version: &HistoryVersion) -> bool {
        self.text == version.text
            && self
                .steps
                .iter()
                .copied()
                .eq(version.steps.iter().map(StepName::of))
    }
}

/// What says which version of a stack is meant. Outside of tests that is a
/// [`VersionName`] alone, so no command can go by a number.
pub trait VersionAt {
    /// Its number as the window saw it.
    fn seen_at(&self) -> u32;

    /// Its number in `versions` now; of several alike the one nearest to
    /// where it was seen. Error: `NoSuchVersion`, it is gone.
    fn place_in(&self, versions: &[HistoryVersion]) -> Result<u32, VersionError>;
}

impl VersionAt for VersionName {
    fn seen_at(&self) -> u32 {
        self.index
    }

    fn place_in(&self, versions: &[HistoryVersion]) -> Result<u32, VersionError> {
        (0u32..)
            .zip(versions)
            .filter(|(_, version)| self.names(version))
            .map(|(place, _)| place)
            .min_by_key(|place| place.abs_diff(self.index))
            .ok_or(VersionError::NoSuchVersion)
    }
}

impl<T: VersionAt> VersionAt for &T {
    fn seen_at(&self) -> u32 {
        (**self).seen_at()
    }

    fn place_in(&self, versions: &[HistoryVersion]) -> Result<u32, VersionError> {
        (**self).place_in(versions)
    }
}

/// For tests of what a change does, which know their stack.
#[cfg(any(test, feature = "test-support"))]
impl VersionAt for u32 {
    fn seen_at(&self) -> u32 {
        *self
    }

    fn place_in(&self, versions: &[HistoryVersion]) -> Result<u32, VersionError> {
        if (*self as usize) < versions.len() {
            Ok(*self)
        } else {
            Err(VersionError::NoSuchVersion)
        }
    }
}

/// The stack with version `from` moved to where version `to` is
/// ([`move_version`]): past it on the side the person moved it to, so a
/// version that came or went since changes nothing about the two. `None`:
/// nothing moves.
pub fn move_version_to(
    versions: &[HistoryVersion],
    from: &impl VersionAt,
    to: &impl VersionAt,
) -> Result<Option<Vec<HistoryVersion>>, VersionError> {
    let (at, target) = (from.place_in(versions)?, to.place_in(versions)?);
    if at == target {
        return Ok(None);
    }
    let up = from.seen_at() < to.seen_at();
    // `target` once `from` is taken out, and above it on the way up.
    let place = target - u32::from(at < target) + u32::from(up);
    move_version(versions, at, place)
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::*;
    use super::*;
    use VersionAuthor::{Ai, Transcription, User};

    fn made(text: &str, by: VersionAuthor, at: i64) -> HistoryVersion {
        HistoryVersion::made_of(text, step(by, at))
    }

    fn stack() -> Vec<HistoryVersion> {
        vec![
            made("raw", Transcription, 1),
            made("Clean.", Ai, 2),
            made("Cleaner.", Ai, 3),
            made("Mine.", User, 4),
        ]
    }

    /// The cases the window's `placeOf` (`versions.ts`) is held to as well.
    #[test]
    fn the_cases_the_window_keeps_to() {
        #[derive(Deserialize)]
        struct Case {
            what: String,
            stack: Vec<HistoryVersion>,
            name: VersionName,
            place: Option<u32>,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!("named_cases.json")).unwrap();
        assert!(cases.len() > 10);
        for case in cases {
            let place = case.name.place_in(&case.stack).ok();
            assert_eq!(place, case.place, "{}", case.what);
        }
    }

    #[test]
    fn a_version_is_found_wherever_it_went() {
        let seen = stack();
        for index in 0..4 {
            let name = VersionName::of(&seen, index);
            assert_eq!(name.place_in(&seen), Ok(index as u32));
            for gone in 0..4 {
                let left = delete_version(&seen, gone).unwrap();
                let found = left.iter().position(|v| v.text == seen[index].text);
                let found = found.map(|at| at as u32).ok_or(VersionError::NoSuchVersion);
                assert_eq!(name.place_in(&left), found, "{index} without {gone}");
                assert_eq!(found.is_err(), gone as usize == index);
            }
            for to in 0..4 {
                let moved = move_version(&seen, 0, to).unwrap().unwrap_or(seen.clone());
                let found = moved
                    .iter()
                    .position(|v| v.text == seen[index].text)
                    .unwrap();
                assert_eq!(name.place_in(&moved), Ok(found as u32));
            }
        }
    }

    #[test]
    fn a_corrected_version_is_another_one() {
        let name = VersionName::of(&stack(), 3);
        let corrected = save_version(&stack(), 3, "Mine, too.", SaveVersionMode::Replace, 9)
            .unwrap()
            .unwrap();
        assert_eq!(name.place_in(&corrected), Err(VersionError::NoSuchVersion));
        // Also where a second correction brought the text back.
        let back = save_version(&corrected, 3, "Mine.", SaveVersionMode::Replace, 10)
            .unwrap()
            .unwrap();
        assert_eq!(name.place_in(&back), Err(VersionError::NoSuchVersion));
    }

    /// The same text by another hand or from another time isn't it.
    #[test]
    fn the_same_text_made_otherwise_is_another_one() {
        let name = VersionName::of(&stack(), 1);
        for other in [made("Clean.", User, 2), made("Clean.", Ai, 8)] {
            assert_eq!(
                name.place_in(&[stack()[0].clone(), other]),
                Err(VersionError::NoSuchVersion)
            );
        }
    }

    /// What an entry keeps of another request (`replaced`) changes with that
    /// one's deleting, not the version.
    #[test]
    fn what_a_version_keeps_of_another_request_does_not_count() {
        let mut keeps = stack();
        let name = VersionName::of(&keeps, 1);
        keeps[1].steps[0].replaced = Some(Box::new(step(Ai, 7)));
        keeps[1].steps[0].model = Some("a-model".into());
        assert_eq!(name.place_in(&keeps), Ok(1));
    }

    #[test]
    fn of_two_alike_the_nearest_is_meant() {
        let twin = || test_version("same", User);
        let seen = [twin(), test_version("other", Ai), twin()];
        assert_eq!(VersionName::of(&seen, 0).place_in(&seen), Ok(0));
        assert_eq!(VersionName::of(&seen, 2).place_in(&seen), Ok(2));
        assert_eq!(VersionName::of(&seen, 2).place_in(&seen[..2]), Ok(0));
    }

    #[test]
    fn a_name_comes_back_from_the_window_as_it_went() {
        let mut versions = stack();
        versions[1].steps[0].at = None;
        versions[1].text = "Straße 👩‍👩‍👧\r\n\u{0}\"".into();
        for index in 0..4 {
            let name = VersionName::of(&versions, index);
            let json = serde_json::to_string(&name).unwrap();
            let back: VersionName = serde_json::from_str(&json).unwrap();
            assert_eq!(back.place_in(&versions), Ok(index as u32));
        }
    }

    /// In the stack the window showed, moving goes by the numbers.
    #[test]
    fn moving_in_the_stack_seen_is_moving_by_number() {
        for from in 0..4u32 {
            for to in 0..4u32 {
                let name = |index: u32| VersionName::of(&stack(), index as usize);
                assert_eq!(
                    move_version_to(&stack(), &name(from), &name(to)),
                    move_version(&stack(), from, to),
                    "{from} {to}"
                );
            }
        }
    }

    #[test]
    fn a_version_moves_past_the_one_meant_in_a_stack_changed_since() {
        let seen = stack();
        let name = |index| VersionName::of(&seen, index);
        let moved = |now: &[HistoryVersion], from, to| {
            let moved = move_version_to(now, &name(from), &name(to)).unwrap();
            texts(&moved.unwrap_or(now.to_vec())).join(" | ")
        };
        // One came on top: it stays there.
        let mut more = seen.clone();
        more.push(made("New.", Ai, 9));
        assert_eq!(moved(&more, 0, 3), "Clean. | Cleaner. | Mine. | raw | New.");
        // One beneath is gone.
        assert_eq!(moved(&seen[1..], 1, 2), "Cleaner. | Clean. | Mine.");
        assert_eq!(moved(&seen[1..], 3, 1), "Mine. | Clean. | Cleaner.");
        // It is on the other side already.
        let swapped = move_version(&seen, 1, 2).unwrap().unwrap();
        assert_eq!(moved(&swapped, 1, 2), "raw | Cleaner. | Clean. | Mine.");
        // Either of the two is gone.
        for (from, to) in [(0, 1), (1, 0)] {
            assert_eq!(
                move_version_to(&seen[1..], &name(from), &name(to)),
                Err(VersionError::NoSuchVersion)
            );
        }
    }
}
