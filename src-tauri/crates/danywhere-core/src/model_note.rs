//! What the Models page says beside a speech model on this computer whose
//! dictations take longer than usual or don't work ([`ModelNote`]): its file
//! can't be read, the CPU runs it until the GPU is ready, or it is slow
//! without a GPU.

use serde::{Deserialize, Serialize};
use specta::Type;

/// What there is to say of a model; the page has the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelNote {
    /// The speech helper refused its file, on the CPU too
    /// (`crate::recognition::Unavailable::FileRefused`).
    FileUnreadable,
    /// The app prepares the helper for it on the GPU; the CPU runs it until
    /// then (`crate::recognition::Preparation::Pending`).
    PreparingForGpu,
    /// It runs on the CPU, where its family takes most of a dictation's own
    /// length (`crate::recognition::FileFamily::slow_without_gpu`).
    SlowWithoutGpu,
}

/// A model on this computer with its note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NotedModel {
    pub model_id: String,
    pub note: ModelNote,
}

/// What the app knows of a model on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelFacts {
    /// The helper refused its file as it is now.
    pub refused: bool,
    /// Its preparation is due, and the app will see to it.
    pub preparing: bool,
    /// Its family is slow on this computer's processor.
    pub slow_on_the_cpu: bool,
    /// The helper runs models on the CPU here: there is no GPU for speech, or
    /// the settings leave it alone.
    pub cpu_only: bool,
}

/// The one thing to say of a model, if there is any: first what keeps it from
/// running, then what passes, then what stays.
pub fn note_of(facts: ModelFacts) -> Option<ModelNote> {
    if facts.refused {
        Some(ModelNote::FileUnreadable)
    } else if facts.preparing && !facts.cpu_only {
        Some(ModelNote::PreparingForGpu)
    } else if facts.slow_on_the_cpu && facts.cpu_only {
        Some(ModelNote::SlowWithoutGpu)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_runs_as_it_should_has_no_note() {
        assert_eq!(note_of(ModelFacts::default()), None);
        // Slow on the CPU, but the GPU runs it; on the CPU, but quick there.
        assert_eq!(
            note_of(ModelFacts {
                slow_on_the_cpu: true,
                ..Default::default()
            }),
            None
        );
        assert_eq!(
            note_of(ModelFacts {
                cpu_only: true,
                ..Default::default()
            }),
            None
        );
    }

    #[test]
    fn the_note_says_what_matters_most() {
        let everything = ModelFacts {
            refused: true,
            preparing: true,
            slow_on_the_cpu: true,
            cpu_only: true,
        };
        assert_eq!(note_of(everything), Some(ModelNote::FileUnreadable));
        let readable = ModelFacts {
            refused: false,
            cpu_only: false,
            ..everything
        };
        assert_eq!(note_of(readable), Some(ModelNote::PreparingForGpu));
        let on_the_cpu = ModelFacts {
            preparing: false,
            cpu_only: true,
            ..readable
        };
        assert_eq!(note_of(on_the_cpu), Some(ModelNote::SlowWithoutGpu));
    }

    /// Where the helper runs on the CPU for good nothing is prepared,
    /// whatever a marker says.
    #[test]
    fn nothing_is_prepared_for_a_gpu_nobody_uses() {
        let facts = ModelFacts {
            preparing: true,
            cpu_only: true,
            ..Default::default()
        };
        assert_eq!(note_of(facts), None);
    }
}
