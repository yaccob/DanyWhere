//! DanyWhere: why a dictation got no text from this computer's speech
//! helper, in what the person can do about it ([`SpeechFailure`]). The
//! helper tried the GPU and the CPU by then (`crate::helper_rescue`), and
//! nothing else here would run the model.
//!
//! The reason as the helper says it, an English sentence with a stack of
//! causes, is for the log. The person gets a text in their own language:
//! what happened, that the recording waits in History to be transcribed
//! again, and what helps where something does. The backend sends the
//! failure's [`id`](SpeechFailure::id) as the notice's detail, and
//! `src/lib/speechFailure.ts` says it in words.

use std::fmt;

use crate::helper_rescue::Failure;
use crate::recognition::Unavailable;

/// Why, as far as it changes what a person can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechFailure {
    /// Neither the GPU nor the computer had enough free memory for the
    /// model or the recording.
    TooLittleMemory,
    /// The helper can't read the model's file: it is damaged, or laid out
    /// for another program.
    FileDamaged,
    /// This computer runs no speech models (`crate::speech_here`).
    NotThisComputer,
    /// This installation has no speech helper.
    HelperMissing,
    /// The helper ended, hung or failed for another reason.
    Other,
}

impl SpeechFailure {
    /// Every failure.
    pub const ALL: [Self; 5] = [
        Self::TooLittleMemory,
        Self::FileDamaged,
        Self::NotThisComputer,
        Self::HelperMissing,
        Self::Other,
    ];

    /// The failure as the notice's detail names it.
    pub fn id(self) -> &'static str {
        match self {
            Self::TooLittleMemory => "too_little_memory",
            Self::FileDamaged => "file_damaged",
            Self::NotThisComputer => "not_this_computer",
            Self::HelperMissing => "helper_missing",
            Self::Other => "speech_failed",
        }
    }

    /// The failure a notice's detail names by its [`id`](Self::id); `None`
    /// for any other detail (a raw error).
    pub fn of_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| failure.id() == id)
    }

    /// Of a load or a run the helper ended as `how`, saying `reason`.
    /// `lasts`: whether a refusal for that reason is the file's own and not
    /// the computer's state (a file another program holds).
    pub fn of(how: Failure, reason: &str, lasts: bool) -> Self {
        let said = reason.to_lowercase();
        // .NET, Vulkan and Metal each say it in words of their own, and all
        // of them name the memory. "Protected memory" is a crash.
        if said.contains("memory") && !said.contains("protected memory") {
            Self::TooLittleMemory
        } else if how == Failure::Refused && lasts {
            Self::FileDamaged
        } else {
            Self::Other
        }
    }
}

impl From<Unavailable> for SpeechFailure {
    fn from(unavailable: Unavailable) -> Self {
        match unavailable {
            Unavailable::NotThisComputer => Self::NotThisComputer,
            Unavailable::NoHelper => Self::HelperMissing,
            Unavailable::OtherFamily | Unavailable::FileRefused => Self::FileDamaged,
        }
    }
}

/// The error of a load or a transcription that failed on this computer.
/// Displays as its reason, for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechFailed {
    pub why: SpeechFailure,
    /// What failed, as a sentence for the log.
    pub reason: String,
}

impl SpeechFailed {
    pub fn new(why: SpeechFailure, reason: impl Into<String>) -> Self {
        Self {
            why,
            reason: reason.into(),
        }
    }
}

impl fmt::Display for SpeechFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for SpeechFailed {}

/// DanyWhere: a speech model this computer has no files of, or doesn't
/// know any more (never downloaded, deleted, a choice whose model went):
/// the person downloads or chooses one, so the notice offers no report
/// ([`notice_origin`]). Displays as its text, for the log and the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelMissing(pub String);

impl fmt::Display for ModelMissing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelMissing {}

impl ModelMissing {
    /// `message` as such an error.
    pub fn error(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self(message.into()))
    }
}

/// DanyWhere: where a transcription's or a load's failure `error` came
/// from, for its notice (`NoticeCode::cause`): a [`ModelMissing`]
/// anywhere in its chain is the person's; anything else the detail sorts.
pub fn notice_origin(error: &anyhow::Error) -> Option<crate::notices::NoticeOrigin> {
    error
        .chain()
        .any(|cause| cause.is::<ModelMissing>())
        .then_some(crate::notices::NoticeOrigin::ModelMissing)
}

/// What a notice about `error` gets as its detail: the failure's id, which
/// the frontend says in words, or, for any other error, its text.
pub fn notice_detail(error: &anyhow::Error) -> String {
    error
        .downcast_ref::<SpeechFailed>()
        .map_or_else(|| error.to_string(), |failed| failed.why.id().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_little_memory_is_told_whoever_says_it() {
        for reason in [
            "no provider loads the model (vulkan: OutOfMemoryException: 1129 MiB needed, 300 MiB \
             free; cpu: OutOfMemoryException: x)",
            "vulkan: DeviceException: not enough device memory",
            "the helper process ended: Out of memory.",
        ] {
            for how in [Failure::Refused, Failure::Broke] {
                assert_eq!(
                    SpeechFailure::of(how, reason, false),
                    SpeechFailure::TooLittleMemory,
                    "{reason}"
                );
            }
        }
    }

    #[test]
    fn a_refused_file_is_damaged_unless_the_computers_state_refused_it() {
        let reason = "no provider loads the model (metal: InvalidDataException: tensor 'a' has \
                      the unknown type 77; cpu: the same)";
        assert_eq!(
            SpeechFailure::of(Failure::Refused, reason, true),
            SpeechFailure::FileDamaged
        );
        assert_eq!(
            SpeechFailure::of(Failure::Refused, "IOException: another program", false),
            SpeechFailure::Other
        );
        // A crash is no want of memory.
        assert_eq!(
            SpeechFailure::of(
                Failure::Broke,
                "AccessViolationException: Attempted to read or write protected memory.",
                false
            ),
            SpeechFailure::Other
        );
        // What broke or hung says nothing of the file.
        for how in [Failure::Broke, Failure::TimedOut] {
            assert_eq!(
                SpeechFailure::of(how, "the helper process ended", true),
                SpeechFailure::Other
            );
        }
    }

    #[test]
    fn every_failure_has_an_id_of_its_own() {
        let ids: std::collections::HashSet<_> =
            SpeechFailure::ALL.iter().map(|why| why.id()).collect();
        assert_eq!(ids.len(), SpeechFailure::ALL.len());
    }

    #[test]
    fn a_notice_gets_the_id_and_the_log_the_reason() {
        let failed = SpeechFailed::new(SpeechFailure::TooLittleMemory, "metal: out of memory");
        let error = anyhow::Error::new(failed);
        assert_eq!(notice_detail(&error), "too_little_memory");
        assert_eq!(error.to_string(), "metal: out of memory");
        // Another error is said as it is.
        let other = anyhow::anyhow!("the recording is empty");
        assert_eq!(notice_detail(&other), "the recording is empty");
    }
}
