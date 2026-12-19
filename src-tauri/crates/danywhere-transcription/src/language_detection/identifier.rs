//! DanyWhere: what identifies a recording's spoken language for Auto, as a
//! port: the speech helper `danywhere-live-host` on Sharplight, where it runs
//! and its identifier (SpeechBrain's VoxLingua107 ECAPA-TDNN) is on disk. It
//! tells 107 languages apart.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Identified, IdentifyError};
use crate::speech_host::HostEngine;

/// How long the helper may take to start and load the identifier for a
/// request: its first start on a system compiles what it runs.
const HELPER_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// How long the helper may take to answer a request once it holds the
/// identifier: a few seconds of speech take it a fraction of a second.
const HELPER_LIMIT: Duration = Duration::from_secs(5);

/// How long the helper's identifier may take for a request by these limits,
/// its start and load included: a step of a dictation's work of its own
/// ("Forward typed keys", `danywhere_core::typed_keys::Keeper::on_step`).
pub const LONGEST: Duration = HELPER_LOAD_LIMIT.saturating_add(HELPER_LIMIT);

/// What identifies a recording's spoken language.
pub trait LanguageIdentifier: Send + Sync {
    /// Whether it can be asked now: its files are on disk, and it doesn't
    /// keep failing.
    fn ready(&self) -> bool;

    /// Ranks `allowed` (the identifier's codes) for 16 kHz mono `speech`.
    fn identify(&self, speech: &[f32], allowed: &[String]) -> Result<Identified, IdentifyError>;

    /// Lets its model go; the next request loads it again.
    fn unload(&self);
}

/// `allowed` ranked by their probabilities in `all` (every language of the
/// identifier with its probability over all of them), each made a share of
/// what `allowed` have together, and that sum: the candidates and their
/// allowed mass. A code of `allowed` that `all` doesn't name is left out.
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
