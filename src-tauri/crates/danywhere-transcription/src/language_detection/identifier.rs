//! DanyWhere: what identifies a recording's spoken language for Auto, as a
//! port: the speech helper `danywhere-live-host` on Sharplight where it runs
//! and its identifier (SpeechBrain's VoxLingua107 ECAPA-TDNN) is on disk,
//! else transcribe.cpp's detector in this process (the same model as a
//! GGUF), until transcribe.cpp leaves the package. Both tell the same 107
//! languages apart by the same codes.
//!
//! [`Identifiers`] asks them in order: the first that is ready answers, and
//! one that fails hands the request to the next ready one, as a model the
//! helper can't run goes back to the worker.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::warn;

use super::detector::LanguageDetector;
use super::{Identified, IdentifyError};
use crate::speech_host::HostEngine;

/// How long the helper may take to start and load the identifier for a
/// request: its first start on a system compiles what it runs.
const HELPER_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// How long the helper may take to answer a request once it holds the
/// identifier: a few seconds of speech take it a fraction of a second.
const HELPER_LIMIT: Duration = Duration::from_secs(5);

/// What identifies a recording's spoken language.
pub trait LanguageIdentifier: Send + Sync {
    /// Whether it can be asked now: its files are on disk, and it doesn't
    /// keep failing.
    fn ready(&self) -> bool;

    /// Ranks `allowed` (the identifier's codes) for 16 kHz mono `speech`.
    fn identify(&self, speech: &[f32], allowed: &[String]) -> Result<Identified, IdentifyError>;

    /// Lets its model go; the next request loads it again.
    fn unload(&self);

    /// What it is, for the log.
    fn name(&self) -> &'static str;
}

/// `allowed` ranked by their probabilities in `all` (every language of the
/// identifier with its probability over all of them), each made a share of
/// what `allowed` have together, and that sum: what transcribe.cpp's
/// detector reports as its candidates and their allowed mass. A code of
/// `allowed` that `all` doesn't name is left out.
pub fn restrict(all: &[(String, f32)], allowed: &[String]) -> (Vec<(String, f32)>, f32) {
    let named: Vec<(String, f32)> = allowed
        .iter()
        .filter_map(|code| {
            all.iter()
                .find(|(label, _)| label == code)
                .map(|(label, p)| (label.clone(), *p))
        })
        .collect();
    let mass: f32 = named.iter().map(|(_, p)| p).sum();
    if mass <= 0.0 || !mass.is_finite() {
        return (Vec::new(), 0.0);
    }
    let mut ranked: Vec<(String, f32)> = named
        .into_iter()
        .map(|(label, p)| (label, p / mass))
        .collect();
    // Stable: equal shares keep the order of `allowed`.
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    (ranked, mass)
}

/// The identifiers in the order they are asked.
pub struct Identifiers(Vec<Arc<dyn LanguageIdentifier>>);

impl Identifiers {
    pub fn new(identifiers: Vec<Arc<dyn LanguageIdentifier>>) -> Self {
        Self(identifiers)
    }

    /// Whether any of them can be asked now.
    pub fn ready(&self) -> bool {
        self.0.iter().any(|identifier| identifier.ready())
    }

    /// The first ready identifier's answer; one that fails hands the
    /// request to the next ready one. `Missing` when none is ready, the
    /// last failure when all that were failed.
    pub fn identify(
        &self,
        speech: &[f32],
        allowed: &[String],
    ) -> Result<Identified, IdentifyError> {
        let mut failed = None;
        for identifier in self.0.iter().filter(|identifier| identifier.ready()) {
            match identifier.identify(speech, allowed) {
                Ok(identified) => return Ok(identified),
                // Its files went missing meanwhile: the next one is asked.
                Err(IdentifyError::Missing) => {}
                Err(IdentifyError::Failed(e)) => {
                    warn!(
                        "Language detection: {} failed: {e:#}; asking the next detector",
                        identifier.name()
                    );
                    failed = Some(e);
                }
            }
        }
        Err(failed.map_or(IdentifyError::Missing, IdentifyError::Failed))
    }

    /// Lets every identifier's model go.
    pub fn unload(&self) {
        for identifier in &self.0 {
            identifier.unload();
        }
    }
}

/// Where an identifier's files are, looked up each time: they may be
/// downloaded or deleted meanwhile.
pub type Locate = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

/// The speech helper's identifier on Sharplight, in a process of the helper
/// of its own.
pub struct HelperIdentifier {
    engine: HostEngine,
    folder: Locate,
}

impl HelperIdentifier {
    /// The identifier in `folder`'s folder, run by `engine`.
    pub fn new(engine: HostEngine, folder: Locate) -> Self {
        Self { engine, folder }
    }
}

impl LanguageIdentifier for HelperIdentifier {
    fn ready(&self) -> bool {
        (self.folder)().is_some() && !self.engine.identifier_failing()
    }

    fn identify(&self, speech: &[f32], allowed: &[String]) -> Result<Identified, IdentifyError> {
        let folder = (self.folder)().ok_or(IdentifyError::Missing)?;
        let started = Instant::now();
        let all = self
            .engine
            .identify(&folder, speech, HELPER_LOAD_LIMIT, HELPER_LIMIT)
            .map_err(|reason| IdentifyError::Failed(anyhow::anyhow!(reason)))?;
        let (candidates, allowed_mass) = restrict(&all, allowed);
        Ok(Identified {
            candidates,
            allowed_mass,
            elapsed: started.elapsed(),
        })
    }

    fn unload(&self) {
        self.engine.let_identifier_go();
    }

    fn name(&self) -> &'static str {
        "the speech helper"
    }
}

/// transcribe.cpp's detector, in this process on the CPU.
pub struct TranscribeCppIdentifier {
    detector: LanguageDetector,
    file: Locate,
}

impl TranscribeCppIdentifier {
    /// The detector in the file `file` finds.
    pub fn new(file: Locate) -> Self {
        Self {
            detector: LanguageDetector::default(),
            file,
        }
    }
}

impl LanguageIdentifier for TranscribeCppIdentifier {
    fn ready(&self) -> bool {
        (self.file)().is_some()
    }

    fn identify(&self, speech: &[f32], allowed: &[String]) -> Result<Identified, IdentifyError> {
        let path = (self.file)().ok_or(IdentifyError::Missing)?;
        self.detector
            .identify(&path, speech, allowed)
            .map_err(IdentifyError::Failed)
    }

    fn unload(&self) {
        self.detector.unload();
    }

    fn name(&self) -> &'static str {
        "transcribe.cpp"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|c| c.to_string()).collect()
    }

    fn all(list: &[(&str, f32)]) -> Vec<(String, f32)> {
        list.iter().map(|(c, p)| (c.to_string(), *p)).collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn the_allowed_languages_are_ranked_by_their_share_of_what_they_have_together() {
        let (ranked, mass) = restrict(
            &all(&[("fr", 0.1), ("en", 0.6), ("de", 0.3)]),
            &codes(&["de", "en"]),
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].0, "en");
        assert!(close(ranked[0].1, 0.6 / 0.9), "{ranked:?}");
        assert_eq!(ranked[1].0, "de");
        assert!(close(ranked[1].1, 0.3 / 0.9), "{ranked:?}");
        assert!(close(mass, 0.9), "{mass}");
    }

    #[test]
    fn a_code_the_identifier_doesnt_name_is_left_out() {
        let (ranked, mass) = restrict(&all(&[("de", 0.3), ("en", 0.7)]), &codes(&["de", "xx"]));
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].0, "de");
        assert!(close(ranked[0].1, 1.0));
        assert!(close(mass, 0.3));
        // None of them named: nothing to rank, and no mass.
        let (ranked, mass) = restrict(&all(&[("de", 1.0)]), &codes(&["xx"]));
        assert!(ranked.is_empty());
        assert!(close(mass, 0.0));
    }

    /// An identifier that answers as it is told, and counts its requests.
    struct Fake {
        ready: bool,
        answer: Mutex<Option<Result<Identified, IdentifyError>>>,
        asked: AtomicUsize,
        unloaded: AtomicUsize,
    }

    impl Fake {
        fn new(ready: bool, answer: Result<Identified, IdentifyError>) -> Arc<Self> {
            Arc::new(Self {
                ready,
                answer: Mutex::new(Some(answer)),
                asked: AtomicUsize::new(0),
                unloaded: AtomicUsize::new(0),
            })
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    impl LanguageIdentifier for Fake {
        fn ready(&self) -> bool {
            self.ready
        }

        fn identify(&self, _: &[f32], _: &[String]) -> Result<Identified, IdentifyError> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            self.answer
                .lock()
                .unwrap()
                .take()
                .unwrap_or(Err(IdentifyError::Missing))
        }

        fn unload(&self) {
            self.unloaded.fetch_add(1, Ordering::SeqCst);
        }

        fn name(&self) -> &'static str {
            "a fake"
        }
    }

    fn found(code: &str) -> Result<Identified, IdentifyError> {
        Ok(Identified {
            candidates: vec![(code.to_string(), 1.0)],
            allowed_mass: 1.0,
            elapsed: Duration::ZERO,
        })
    }

    fn top(answer: Result<Identified, IdentifyError>) -> Option<String> {
        answer
            .ok()
            .map(|identified| identified.candidates[0].0.clone())
    }

    fn chain(first: &Arc<Fake>, second: &Arc<Fake>) -> Identifiers {
        let first: Arc<dyn LanguageIdentifier> = first.clone();
        let second: Arc<dyn LanguageIdentifier> = second.clone();
        Identifiers::new(vec![first, second])
    }

    #[test]
    fn the_first_ready_identifier_answers() {
        let helper = Fake::new(true, found("de"));
        let cpp = Fake::new(true, found("en"));
        let identifiers = chain(&helper, &cpp);
        assert!(identifiers.ready());
        assert_eq!(top(identifiers.identify(&[], &[])), Some("de".to_string()));
        assert_eq!((helper.asked(), cpp.asked()), (1, 0));
    }

    #[test]
    fn one_that_isnt_ready_is_passed_over() {
        let helper = Fake::new(false, found("de"));
        let cpp = Fake::new(true, found("en"));
        let identifiers = chain(&helper, &cpp);
        assert!(identifiers.ready());
        assert_eq!(top(identifiers.identify(&[], &[])), Some("en".to_string()));
        assert_eq!((helper.asked(), cpp.asked()), (0, 1));
    }

    #[test]
    fn one_that_fails_hands_the_request_on() {
        let helper = Fake::new(true, Err(IdentifyError::Failed(anyhow::anyhow!("hung"))));
        let cpp = Fake::new(true, found("en"));
        let identifiers = chain(&helper, &cpp);
        assert_eq!(top(identifiers.identify(&[], &[])), Some("en".to_string()));
        assert_eq!((helper.asked(), cpp.asked()), (1, 1));
    }

    #[test]
    fn without_a_ready_identifier_the_answer_is_missing() {
        let helper = Fake::new(false, found("de"));
        let cpp = Fake::new(false, found("en"));
        let identifiers = chain(&helper, &cpp);
        assert!(!identifiers.ready());
        assert!(matches!(
            identifiers.identify(&[], &[]),
            Err(IdentifyError::Missing)
        ));
        assert_eq!((helper.asked(), cpp.asked()), (0, 0));
    }

    #[test]
    fn when_all_fail_the_last_failure_is_told() {
        let helper = Fake::new(true, Err(IdentifyError::Failed(anyhow::anyhow!("hung"))));
        let cpp = Fake::new(true, Err(IdentifyError::Failed(anyhow::anyhow!("broke"))));
        let identifiers = chain(&helper, &cpp);
        match identifiers.identify(&[], &[]) {
            Err(IdentifyError::Failed(e)) => assert_eq!(e.to_string(), "broke"),
            _ => panic!("both failed"),
        }
    }

    #[test]
    fn unloading_lets_every_identifier_go() {
        let helper = Fake::new(true, found("de"));
        let cpp = Fake::new(true, found("en"));
        chain(&helper, &cpp).unload();
        assert_eq!(helper.unloaded.load(Ordering::SeqCst), 1);
        assert_eq!(cpp.unloaded.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_helper_without_its_folder_is_not_ready_and_starts_nothing() {
        let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
        let helper = HelperIdentifier::new(engine, Arc::new(|| None));
        assert!(!helper.ready());
        assert!(matches!(
            helper.identify(&[0.0; 16_000], &codes(&["de"])),
            Err(IdentifyError::Missing)
        ));
    }
}
