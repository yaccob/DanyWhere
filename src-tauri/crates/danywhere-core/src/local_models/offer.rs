//! Which local model DanyWhere suggests, and in what order it lists them:
//! a pure rule over the catalog's measurements, what a computer can run
//! and the user's languages (plan "Modellangebot nach Rechner und Sprache",
//! 2026-12-04, section 2.6).
//!
//! - **Suitable** is a model that cleans up at least 13 of 16 dictations in
//!   every language of the user ([`cleans_up_reliably`]): the clean-up runs
//!   with every dictation. 13 of 16 since the full series of 2026-12-04
//!   (user, 2026-12-04 23:14), 15 of 16 before.
//! - **Rank:** the weakest share of spoken instructions followed over the
//!   user's languages, so that someone dictating German and Japanese gets
//!   no model that is good in German only; on a tie the faster one first,
//!   then the catalog's order.
//! - **Suggested** is the first in rank that fits this computer and is
//!   suitable, or none.
//! - **A language nobody measured** is judged by a stand-in's numbers (the
//!   catalog's `stand_ins`) and marked as not measured. Portuguese without a
//!   region is Brazilian Portuguese with its own numbers
//!   (`languages::normalize_language`); Portuguese of Portugal is a language
//!   nobody measured, not judged by Brazilian Portuguese's.
//! - **Whether a model fits** comes from Sharplight through the helper;
//!   without an answer the rule of before holds: it fits from its
//!   `min_memory_gib` of memory in all. A model for the graphics only
//!   (`gpu_only`: Gemma 4 26B-A4B) fits only where Sharplight says it runs
//!   on the graphics, and is offered nowhere else ([`fits`]).
//! - **A model nobody measured** is listed after every measured one, is
//!   never suitable and so never suggested: Gemma 4 26B-A4B on this
//!   computer is offered beside the others, not instead of them (user,
//!   2026-12-16).
//! - **The factory prompt** is judged in the language each model gets it in
//!   for each dictation language ([`super::prompt_choice`]): the numbers
//!   that rank a model are those of the prompt it is sent.

use super::languages::{
    normalize_language, normalized_or_english, PromptLanguage, FACTORY_PROMPT_LANGUAGE,
};
use super::{Catalog, Measurement, ModelEntry};
use std::cmp::Ordering;

/// Clean-up share a suitable model reaches in every language: 13 of 16
/// (user, 2026-12-04 23:14, after the full series; 15 of 16 before).
pub const MIN_CLEANUP: f64 = 13.0 / 16.0;

/// Half the last decimal the catalog writes a share with (four): a share
/// written as `0.8125`, or computed otherwise and rounding to it, is 13 of
/// 16, whatever the binary rounding.
const SHARE_TOLERANCE: f64 = 0.000_05;

/// Whether the clean-up share `cleanup` (0 to 1) is reliable: at least
/// [`MIN_CLEANUP`]. The one place the offer, its view and the choice of the
/// factory prompt's language ([`super::prompt_choice::better_than_english`])
/// decide it.
pub fn cleans_up_reliably(cleanup: f64) -> bool {
    cleanup >= MIN_CLEANUP - SHARE_TOLERANCE
}

/// Whether a model fits this computer, as Sharplight judges it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Runs on the graphics processor.
    Gpu,
    /// Runs, but on the processor only.
    Cpu,
    /// Too little memory.
    TooLittleMemory,
    /// Too little disk space for the file.
    TooLittleDisk,
    /// Not judged (no helper, or it didn't answer).
    Unknown,
}

impl Fit {
    /// Whether it fits; `None` when not judged.
    pub fn fits(self) -> Option<bool> {
        match self {
            Fit::Gpu | Fit::Cpu => Some(true),
            Fit::TooLittleMemory | Fit::TooLittleDisk => Some(false),
            Fit::Unknown => None,
        }
    }
}

/// Whether `model` fits a computer where Sharplight said `fit` and that has
/// `total_memory_bytes` of memory: the one rule the offer, its view and the
/// setup ask (the app's `local_llm::offer::fits_now` asks it for one model
/// before anything is downloaded or loaded).
///
/// A model for the graphics only (`gpu_only`, Gemma 4 26B-A4B: user,
/// 2026-12-16, "nur dann lokal anbieten, wenn Sharplight sagt, dass es auf
/// die Grafik passt") fits by [`Fit::Gpu`] alone: not on the processor, not
/// for too little memory or disk, and not where Sharplight didn't judge it,
/// whatever the memory. Any other model fits as Sharplight says, and where
/// it didn't judge, from its `min_memory_gib` of memory in all.
pub fn fits(model: &ModelEntry, fit: Fit, total_memory_bytes: u64) -> bool {
    if model.gpu_only {
        return fit == Fit::Gpu;
    }
    fit.fits()
        .unwrap_or(total_memory_bytes >= model.min_memory_bytes())
}

/// The models in rank, and the one to suggest.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer<'a> {
    /// Every model of the catalog, best first.
    pub ranked: Vec<RankedModel<'a>>,
    /// The first in rank that fits and is suitable; `None` when none does.
    pub suggested: Option<&'a ModelEntry>,
}

/// One model in the offer.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedModel<'a> {
    pub model: &'a ModelEntry,
    /// As Sharplight judged it.
    pub fit: Fit,
    /// Whether it fits ([`fits`]): as [`Self::fit`] says, or when not
    /// judged by the model's `min_memory_gib`; a model for the graphics
    /// only by [`Fit::Gpu`] alone.
    pub fits: bool,
    /// Whether a menu offers it: every model but one for the graphics only
    /// that doesn't fit ([`fits`]), which a menu lists only where it is
    /// already downloaded or chosen.
    pub offered: bool,
    /// Whether it cleans up at least [`MIN_CLEANUP`] in every language
    /// ([`cleans_up_reliably`]).
    pub suitable: bool,
    /// One per language of the user and prompt language, in that order.
    pub languages: Vec<LanguageJudgement<'a>>,
}

/// How a model is judged for one dictation language and prompt language.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageJudgement<'a> {
    pub dictation: String,
    pub prompt: String,
    /// The measurement it is judged by: of this pair itself, or a
    /// stand-in's when nobody measured the pair; `None` when nothing that
    /// could stand in was measured either.
    pub judged_by: Option<&'a Measurement>,
}

impl LanguageJudgement<'_> {
    /// Whether the numbers are this pair's own.
    pub fn measured(&self) -> bool {
        self.judged_by.is_some_and(|measurement| {
            measurement.dictation == self.dictation && measurement.prompt == self.prompt
        })
    }
}

/// Ranks the catalog's models for a computer and a user.
///
/// - `fit_of`: what Sharplight said of each model ([`Fit::Unknown`] for
///   any it didn't judge);
/// - `user_languages`: what the user dictates in
///   ([`super::languages::user_languages`]);
/// - `prompts`: what the prompts are written in
///   ([`super::languages::prompt_languages`]); the factory prompt counts in
///   the language each model gets it in for each dictation language;
/// - `total_memory_bytes`: the computer's memory, for the rule when a model
///   wasn't judged.
///
/// Codes are normalized here as well; no language counts as English.
pub fn offer<'a>(
    catalog: &'a Catalog,
    fit_of: impl Fn(&ModelEntry) -> Fit,
    user_languages: &[String],
    prompts: &[PromptLanguage],
    total_memory_bytes: u64,
) -> Offer<'a> {
    let user_languages = normalized_or_english(user_languages);
    let mut ranked: Vec<RankedModel<'a>> = catalog
        .models
        .iter()
        .map(|model| {
            let fit = fit_of(model);
            let fits = fits(model, fit, total_memory_bytes);
            // A model for the graphics only is offered only where it fits;
            // any other is listed, greyed out where it doesn't.
            let offered = fits || !model.gpu_only;
            let languages: Vec<LanguageJudgement<'a>> = user_languages
                .iter()
                .flat_map(|dictation| {
                    sent_prompt_languages(catalog, &model.id, dictation, prompts)
                        .into_iter()
                        .map(move |prompt| LanguageJudgement {
                            dictation: dictation.clone(),
                            judged_by: judged_by(catalog, &model.id, dictation, &prompt),
                            prompt,
                        })
                })
                .collect();
            let suitable = languages.iter().all(|judgement| {
                judgement
                    .judged_by
                    .is_some_and(|measurement| cleans_up_reliably(measurement.cleanup))
            });
            RankedModel {
                model,
                fit,
                fits,
                offered,
                suitable,
                languages,
            }
        })
        .collect();
    // A stable sort: on equal numbers the catalog's order stays.
    ranked.sort_by(by_rank);
    let suggested = ranked
        .iter()
        .find(|ranked| ranked.fits && ranked.suitable)
        .map(|ranked| ranked.model);
    Offer { ranked, suggested }
}

/// The languages `prompts` go out in to `model` for a dictation in
/// `dictation`, normalized, each once: the factory prompt's as
/// [`super::prompt_choice::factory_prompt_language`] picks it, any other's
/// as written; English when there is none.
fn sent_prompt_languages(
    catalog: &Catalog,
    model: &str,
    dictation: &str,
    prompts: &[PromptLanguage],
) -> Vec<String> {
    let mut languages: Vec<String> = Vec::new();
    for prompt in prompts {
        let language = match prompt {
            PromptLanguage::Factory => {
                super::prompt_choice::factory_prompt_language(catalog, model, Some(dictation))
                    .language
            }
            PromptLanguage::Written(code) => {
                normalize_language(code).unwrap_or_else(|| FACTORY_PROMPT_LANGUAGE.to_string())
            }
        };
        if !languages.contains(&language) {
            languages.push(language);
        }
    }
    if languages.is_empty() {
        languages.push(FACTORY_PROMPT_LANGUAGE.to_string());
    }
    languages
}

/// The measurement `model` is judged by for `dictation` and `prompt`: the
/// pair's own; else, for the dictation language, then each stand-in, the
/// pair with this prompt language or else with the factory prompt's. (A
/// normalized code's base language is never another code of the catalog:
/// without a region Portuguese is `pt-BR`.)
fn judged_by<'a>(
    catalog: &'a Catalog,
    model: &str,
    dictation: &str,
    prompt: &str,
) -> Option<&'a Measurement> {
    let mut dictations = vec![dictation];
    for language in catalog.stand_ins.iter().map(String::as_str) {
        if !dictations.contains(&language) {
            dictations.push(language);
        }
    }
    let mut prompts = vec![prompt];
    if prompt != FACTORY_PROMPT_LANGUAGE {
        prompts.push(FACTORY_PROMPT_LANGUAGE);
    }
    dictations.iter().find_map(|dictation| {
        prompts
            .iter()
            .find_map(|prompt| catalog.measurement(model, dictation, prompt))
    })
}

/// The weakest share of instructions followed and the slowest time over a
/// model's judgements; `None` when any has no numbers.
fn standing(ranked: &RankedModel) -> Option<(f64, f64)> {
    ranked
        .languages
        .iter()
        .try_fold((f64::INFINITY, 0.0_f64), |(weakest, slowest), judgement| {
            let measurement = judgement.judged_by?;
            Some((
                weakest.min(measurement.instructions),
                slowest.max(measurement.seconds),
            ))
        })
}

/// Best first: the higher weakest share of instructions, then the shorter
/// slowest time; a model without numbers after every other.
fn by_rank(a: &RankedModel, b: &RankedModel) -> Ordering {
    match (standing(a), standing(b)) {
        (Some((weakest_a, slowest_a)), Some((weakest_b, slowest_b))) => weakest_b
            .total_cmp(&weakest_a)
            .then_with(|| slowest_a.total_cmp(&slowest_b)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{bundled, parse, GIB};
    use super::*;

    const SIXTEEN_GB: u64 = 16 * GIB;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|code| code.to_string()).collect()
    }

    /// A test catalog: one `[[model]]` per id (made-up pins, 15 GiB), and
    /// a measurement per `(model, dictation, prompt, instructions, cleanup,
    /// seconds)`.
    fn catalog(
        stand_ins: &[&str],
        models: &[&str],
        measured: &[(&str, &str, &str, f64, f64, f64)],
    ) -> Catalog {
        let mut text = format!("stand_ins = {stand_ins:?}\n");
        for (n, id) in models.iter().enumerate() {
            text.push_str(&format!(
                "[[model]]\nid = \"{id}\"\nname = \"{id}\"\nfamily = \"test\"\n\
                 repo = \"test/{id}\"\nrevision = \"{n:040}\"\nfile = \"{id}.gguf\"\n\
                 sha256 = \"{n:064}\"\ndownload_bytes = 5000000000\n\
                 memory_bytes = 6000000000\nmin_memory_gib = 15\n"
            ));
        }
        for (model, dictation, prompt, instructions, cleanup, seconds) in measured {
            text.push_str(&format!(
                "[[measurement]]\nmodel = \"{model}\"\ndictation = \"{dictation}\"\n\
                 prompt = \"{prompt}\"\ninstructions = {instructions:?}\n\
                 cleanup = {cleanup:?}\nseconds = {seconds:?}\nsource = \"test\"\n"
            ));
        }
        parse(&text).unwrap_or_else(|problems| panic!("{problems}\n{text}"))
    }

    /// Prompts written in these languages, none the factory prompt.
    fn written(list: &[&str]) -> Vec<PromptLanguage> {
        list.iter()
            .map(|code| PromptLanguage::Written(code.to_string()))
            .collect()
    }

    fn ids<'a>(offer: &Offer<'a>) -> Vec<&'a str> {
        offer.ranked.iter().map(|m| m.model.id.as_str()).collect()
    }

    fn suggested<'a>(offer: &Offer<'a>) -> Option<&'a str> {
        offer.suggested.map(|model| model.id.as_str())
    }

    fn unjudged(_: &ModelEntry) -> Fit {
        Fit::Unknown
    }

    fn on_gpu(_: &ModelEntry) -> Fit {
        Fit::Gpu
    }

    /// Two models measured in German and Japanese: "german" is the best in
    /// German and weak in Japanese, "steady" a little worse in German and
    /// fair in Japanese.
    fn german_and_japanese() -> Catalog {
        catalog(
            &["en"],
            &["german", "steady"],
            &[
                ("german", "de", "en", 0.9, 1.0, 2.0),
                ("german", "ja", "en", 0.2, 1.0, 2.0),
                ("steady", "de", "en", 0.7, 1.0, 1.0),
                ("steady", "ja", "en", 0.6, 1.0, 1.0),
            ],
        )
    }

    /// The full series' numbers with an English prompt (an own prompt the
    /// user wrote in English): Gemma 4 12B for German and English, and for a
    /// language nobody measured, which English's numbers judge; in Spanish,
    /// Hungarian and Chinese neither model cleans up reliably with it (12B 10
    /// of 16 in each). The memory rule decides while Sharplight doesn't judge.
    #[test]
    fn the_bundled_catalog_with_an_english_prompt() {
        for language in ["de", "en", "ko", "it"] {
            let offer = offer(
                bundled(),
                unjudged,
                &codes(&[language]),
                &written(&["en"]),
                SIXTEEN_GB,
            );
            assert_eq!(
                ids(&offer),
                ["gemma-4-12b", "gemma-4-e4b", LARGE],
                "{language}"
            );
            assert_eq!(suggested(&offer), Some("gemma-4-12b"), "{language}");
            assert!(
                offer.ranked.iter().all(|m| m.fits == (m.model.id != LARGE)),
                "{language}: by the memory rule, but for the graphics only"
            );
        }
        for language in ["es", "hu", "zh"] {
            let offer = offer(
                bundled(),
                unjudged,
                &codes(&[language]),
                &written(&["en"]),
                SIXTEEN_GB,
            );
            assert_eq!(suggested(&offer), None, "{language}");
            assert!(offer.ranked.iter().all(|m| !m.suitable), "{language}");
        }
        assert_eq!(
            suggested(&offer(
                bundled(),
                unjudged,
                &codes(&["de"]),
                &written(&["en"]),
                8 * GIB
            )),
            None,
            "below 15 GiB nothing fits"
        );
    }

    /// The prompt languages `model` is judged by in `offer`, per language.
    fn pairs(offer: &Offer, id: &str) -> Vec<(String, String)> {
        offer
            .ranked
            .iter()
            .find(|m| m.model.id == id)
            .unwrap()
            .languages
            .iter()
            .map(|j| (j.dictation.clone(), j.prompt.clone()))
            .collect()
    }

    fn pair(dictation: &str, prompt: &str) -> (String, String) {
        (dictation.to_string(), prompt.to_string())
    }

    /// The factory prompt is judged in the language each model gets it in:
    /// for Spanish Gemma 4 12B by its numbers with the translation (16 of 16
    /// cleaned up; 10 with the English text). A language without a
    /// translation gets the English text, judged by English's numbers.
    #[test]
    fn the_factory_prompt_is_judged_in_the_language_each_model_gets_it_in() {
        let factory = [PromptLanguage::Factory];
        let spanish = offer(bundled(), unjudged, &codes(&["es"]), &factory, SIXTEEN_GB);
        assert_eq!(suggested(&spanish), Some("gemma-4-12b"));
        assert_eq!(pairs(&spanish, "gemma-4-12b"), [pair("es", "es")]);
        assert!(spanish.ranked[0].languages[0].measured());
        assert_eq!(
            spanish.ranked[0].languages[0]
                .judged_by
                .map(|m| (m.instructions, m.cleanup)),
            Some((0.9167, 1.0))
        );

        let korean = offer(bundled(), unjudged, &codes(&["ko"]), &factory, SIXTEEN_GB);
        assert_eq!(pairs(&korean, "gemma-4-12b"), [pair("ko", "en")]);
        assert_eq!(
            korean.ranked[0].languages[0]
                .judged_by
                .map(|m| m.dictation.as_str()),
            Some("en")
        );
        assert_eq!(suggested(&korean), Some("gemma-4-12b"));
    }

    /// The full series per dictation language, for a user of that one
    /// language with the factory prompt on a 16 GB computer Sharplight
    /// didn't judge: the language each model gets the prompt in
    /// ([`super::super::prompt_choice`]), whether it cleans up reliably with
    /// it ([`cleans_up_reliably`]), and the model suggested. Gemma 4 12B is
    /// suitable in all 14 languages, Gemma 4 E4B in all but Brazilian
    /// Portuguese and Japanese (user, 2026-12-04 23:14). Every row that
    /// differs is listed.
    #[test]
    fn the_full_series_per_dictation_language() {
        let factory = [PromptLanguage::Factory];
        let twelve_b = Some("gemma-4-12b");
        let mut differing = Vec::new();
        for (language, twelve_b_gets, e4b_gets, expected) in [
            ("en", ("en", true), ("en", true), twelve_b),
            ("de", ("en", true), ("de", true), twelve_b),
            ("es", ("es", true), ("es", true), twelve_b),
            ("fr", ("fr", true), ("fr", true), twelve_b),
            ("pl", ("pl", true), ("pl", true), twelve_b),
            ("ru", ("en", true), ("ru", true), twelve_b),
            ("uk", ("en", true), ("uk", true), twelve_b),
            ("hu", ("hu", true), ("hu", true), twelve_b),
            ("sl", ("sl", true), ("sl", true), twelve_b),
            ("pt-BR", ("pt-BR", true), ("en", false), twelve_b),
            ("ar", ("ar", true), ("ar", true), twelve_b),
            ("he", ("he", true), ("he", true), twelve_b),
            ("ja", ("ja", true), ("ja", false), twelve_b),
            ("zh", ("zh", true), ("zh", true), twelve_b),
        ] {
            let offer = offer(
                bundled(),
                unjudged,
                &codes(&[language]),
                &factory,
                SIXTEEN_GB,
            );
            for (id, (prompt, suitable)) in
                [("gemma-4-12b", twelve_b_gets), ("gemma-4-e4b", e4b_gets)]
            {
                let model = offer.ranked.iter().find(|m| m.model.id == id).unwrap();
                assert!(model.languages[0].measured(), "{id} {language}");
                let got = (model.languages[0].prompt.as_str(), model.suitable);
                if got != (prompt, suitable) {
                    differing.push(format!(
                        "{language} {id}: prompt and suitable {got:?}, expected {:?}",
                        (prompt, suitable)
                    ));
                }
            }
            if suggested(&offer) != expected {
                differing.push(format!(
                    "{language}: suggested {:?}, expected {expected:?}",
                    suggested(&offer)
                ));
            }
        }
        assert!(differing.is_empty(), "{}", differing.join("\n"));
    }

    /// Suitable from 13 of 16 dictations cleaned up (user, 2026-12-04
    /// 23:14; 15 of 16 before): 13 of 16 is, computed or written as the
    /// catalog writes it, 12 of 16 is not.
    #[test]
    fn suitable_from_13_of_16() {
        for share in [13.0 / 16.0, 0.8125, 13.0 / 15.0, 14.0 / 16.0, 1.0] {
            assert!(cleans_up_reliably(share), "{share}");
        }
        for share in [12.0 / 16.0, 0.8124, 0.0] {
            assert!(!cleans_up_reliably(share), "{share}");
        }
        let catalog = catalog(
            &["en"],
            &["twelve", "thirteen"],
            &[
                ("twelve", "de", "en", 0.9, 0.75, 1.0),
                ("thirteen", "de", "en", 0.5, 0.8125, 1.0),
            ],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["twelve", "thirteen"]);
        assert!(!offer.ranked[0].suitable, "12 of 16");
        assert!(offer.ranked[1].suitable, "13 of 16");
        assert_eq!(suggested(&offer), Some("thirteen"));
    }

    /// With the factory prompt and an own German prompt a German user's
    /// pairs are each prompt language once: Gemma 4 12B gets the factory
    /// prompt in English (a tie in German), so English and German; Gemma 4
    /// E4B gets it in German, so German once.
    #[test]
    fn the_factory_and_an_own_prompt_count_each_language_once() {
        let prompts = [
            PromptLanguage::Factory,
            PromptLanguage::Written("de".into()),
        ];
        let offer = offer(bundled(), unjudged, &codes(&["de"]), &prompts, SIXTEEN_GB);
        assert_eq!(
            pairs(&offer, "gemma-4-12b"),
            [pair("de", "en"), pair("de", "de")]
        );
        assert_eq!(
            pairs(&offer, "gemma-4-e4b"),
            [pair("de", "de")],
            "de/de once"
        );
    }

    #[test]
    fn the_numbers_of_the_one_language_decide() {
        let catalog = german_and_japanese();
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["german", "steady"]);
        assert_eq!(suggested(&offer), Some("german"));
        let offer = super::offer(
            &catalog,
            on_gpu,
            &codes(&["ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["steady", "german"]);
    }

    /// Someone dictating German and Japanese gets no model that is good in
    /// German only: the weakest language ranks.
    #[test]
    fn with_two_languages_the_weaker_one_ranks() {
        let catalog = german_and_japanese();
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de", "ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["steady", "german"]);
        assert_eq!(suggested(&offer), Some("steady"));
        let german = &offer.ranked[1];
        assert_eq!(
            german
                .languages
                .iter()
                .map(|j| (
                    j.dictation.as_str(),
                    j.prompt.as_str(),
                    j.judged_by.map(|m| m.instructions)
                ))
                .collect::<Vec<_>>(),
            [("de", "en", Some(0.9)), ("ja", "en", Some(0.2))]
        );
        assert!(german.languages.iter().all(LanguageJudgement::measured));
    }

    /// The clean-up runs with every dictation: a model below 13 of 16 in
    /// any language of the user is listed in its rank but not suggested.
    #[test]
    fn a_model_that_cleans_up_badly_in_one_language_is_not_suggested() {
        let catalog = catalog(
            &["en"],
            &["sloppy", "careful"],
            &[
                ("sloppy", "de", "en", 1.0, 1.0, 1.0),
                ("sloppy", "ja", "en", 1.0, 0.75, 1.0),
                ("careful", "de", "en", 0.5, 1.0, 1.0),
                ("careful", "ja", "en", 0.5, 0.8125, 1.0),
            ],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de", "ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["sloppy", "careful"]);
        assert!(!offer.ranked[0].suitable, "12 of 16 in Japanese");
        assert!(offer.ranked[1].suitable, "exactly 13 of 16");
        assert_eq!(suggested(&offer), Some("careful"));
        let german_only = super::offer(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(suggested(&german_only), Some("sloppy"));
    }

    #[test]
    fn on_a_tie_the_faster_model_ranks_first() {
        let catalog = catalog(
            &["en"],
            &["slow", "fast", "fast-in-german"],
            &[
                ("slow", "de", "en", 0.75, 1.0, 1.9),
                ("slow", "ja", "en", 0.75, 1.0, 1.9),
                ("fast", "de", "en", 0.75, 1.0, 0.9),
                ("fast", "ja", "en", 0.75, 1.0, 0.9),
                ("fast-in-german", "de", "en", 0.75, 1.0, 0.5),
                ("fast-in-german", "ja", "en", 0.75, 1.0, 3.0),
            ],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["fast-in-german", "fast", "slow"]);
        // In German and Japanese the slowest language's time counts.
        let offer = super::offer(
            &catalog,
            on_gpu,
            &codes(&["de", "ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["fast", "slow", "fast-in-german"]);
        // Same numbers: the catalog's order.
        let twins = self::catalog(
            &["en"],
            &["first", "second"],
            &[
                ("second", "de", "en", 0.75, 1.0, 1.0),
                ("first", "de", "en", 0.75, 1.0, 1.0),
            ],
        );
        let offer = super::offer(
            &twins,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["first", "second"]);
    }

    /// Only a model that fits is suggested; one on the processor fits.
    #[test]
    fn only_a_model_that_fits_is_suggested() {
        let catalog = german_and_japanese();
        let user = codes(&["de"]);
        let prompts = written(&["en"]);
        for (german, steady, expected) in [
            (Fit::TooLittleMemory, Fit::Gpu, Some("steady")),
            (Fit::TooLittleDisk, Fit::Cpu, Some("steady")),
            (Fit::TooLittleMemory, Fit::TooLittleDisk, None),
            (Fit::Cpu, Fit::Gpu, Some("german")),
        ] {
            let fit_of = |model: &ModelEntry| if model.id == "german" { german } else { steady };
            let offer = offer(&catalog, fit_of, &user, &prompts, SIXTEEN_GB);
            assert_eq!(ids(&offer), ["german", "steady"], "the rank stays");
            assert_eq!(suggested(&offer), expected, "{german:?} {steady:?}");
            assert_eq!(offer.ranked[0].fit, german);
            assert_eq!(offer.ranked[0].fits, german.fits().unwrap());
        }
    }

    /// Without Sharplight's word the rule of before decides: a model fits
    /// from its `min_memory_gib` in all, whatever the memory of another.
    #[test]
    fn a_model_not_judged_fits_by_the_memory_rule() {
        let catalog = parse(&toml_with_big_model()).unwrap();
        let user = codes(&["de"]);
        let prompts = written(&["en"]);
        let offer = offer(&catalog, unjudged, &user, &prompts, SIXTEEN_GB);
        assert_eq!(ids(&offer), ["big", "small"]);
        assert!(!offer.ranked[0].fits, "big needs 24 GiB");
        assert!(offer.ranked[1].fits);
        assert_eq!(suggested(&offer), Some("small"));
        let offer = super::offer(&catalog, unjudged, &user, &prompts, 32 * GIB);
        assert_eq!(suggested(&offer), Some("big"));
        let offer = super::offer(&catalog, unjudged, &user, &prompts, 15 * GIB - 1);
        assert_eq!(suggested(&offer), None);
        // Sharplight's word wins over the rule.
        let offer = super::offer(&catalog, on_gpu, &user, &prompts, 8 * GIB);
        assert_eq!(suggested(&offer), Some("big"));
    }

    fn toml_with_big_model() -> String {
        let mut text = String::from("stand_ins = [\"en\"]\n");
        for (n, (id, gib, instructions)) in
            [("big", 24, 0.9), ("small", 15, 0.5)].iter().enumerate()
        {
            text.push_str(&format!(
                "[[model]]\nid = \"{id}\"\nname = \"{id}\"\nfamily = \"test\"\n\
                 repo = \"test/{id}\"\nrevision = \"{n:040}\"\nfile = \"{id}.gguf\"\n\
                 sha256 = \"{n:064}\"\ndownload_bytes = 5000000000\n\
                 memory_bytes = 6000000000\nmin_memory_gib = {gib}\n\
                 [[measurement]]\nmodel = \"{id}\"\ndictation = \"de\"\nprompt = \"en\"\n\
                 instructions = {instructions:?}\ncleanup = 1.0\nseconds = 1.0\nsource = \"test\"\n"
            ));
        }
        text
    }

    /// Portuguese without a region counts as Brazilian Portuguese (user,
    /// 2026-12-05 00:36): the offer for `pt` is the one for `pt-BR`, with
    /// its numbers. Gemma 4 12B gets the translation and cleans up 13 of 16,
    /// Gemma 4 E4B the English text and cleans up 11 of 16, so it is not
    /// suitable; 12B is suggested.
    #[test]
    fn portuguese_without_a_region_is_judged_by_the_brazilian_numbers() {
        let factory = [PromptLanguage::Factory];
        let portuguese = offer(bundled(), unjudged, &codes(&["pt"]), &factory, SIXTEEN_GB);
        assert_eq!(pairs(&portuguese, "gemma-4-12b"), [pair("pt-BR", "pt-BR")]);
        assert_eq!(pairs(&portuguese, "gemma-4-e4b"), [pair("pt-BR", "en")]);
        let judged: Vec<_> = portuguese
            .ranked
            .iter()
            .map(|model| {
                let judgement = &model.languages[0];
                (
                    model.model.id.as_str(),
                    judgement.judged_by.map(|m| (m.instructions, m.cleanup)),
                    judgement.measured(),
                    model.suitable,
                )
            })
            .collect();
        assert_eq!(
            judged,
            [
                ("gemma-4-12b", Some((0.9167, 0.8125)), true, true),
                ("gemma-4-e4b", Some((0.6667, 0.6875)), true, false),
                // Nobody measured it, nor any language that could stand in.
                (LARGE, None, false, false),
            ]
        );
        assert_eq!(suggested(&portuguese), Some("gemma-4-12b"));
        assert_eq!(
            portuguese,
            offer(
                bundled(),
                unjudged,
                &codes(&["pt-BR"]),
                &factory,
                SIXTEEN_GB
            )
        );
    }

    /// Portuguese of Portugal has neither numbers nor a translation of its
    /// own: English's numbers stand in, with the English text, as for any
    /// language nobody measured; not Brazilian Portuguese's.
    #[test]
    fn portuguese_of_portugal_is_judged_by_a_stand_in() {
        let factory = [PromptLanguage::Factory];
        let offer = offer(
            bundled(),
            unjudged,
            &codes(&["pt-PT"]),
            &factory,
            SIXTEEN_GB,
        );
        for model in &offer.ranked {
            let judgement = &model.languages[0];
            // Nothing stands in for a model nobody measured.
            let stand_in = (model.model.id != LARGE).then_some("en");
            assert_eq!(
                (
                    judgement.dictation.as_str(),
                    judgement.prompt.as_str(),
                    judgement.judged_by.map(|m| m.dictation.as_str()),
                    judgement.measured(),
                ),
                ("pt-PT", "en", stand_in, false),
                "{}",
                model.model.id
            );
        }
        assert_eq!(suggested(&offer), Some("gemma-4-12b"));
    }

    /// A language nobody measured is judged by the catalog's stand-ins and
    /// marked as not measured; Portuguese of Portugal too, not by Brazilian
    /// Portuguese.
    #[test]
    fn a_language_nobody_measured_is_judged_by_a_stand_in() {
        let catalog = catalog(
            &["en", "de"],
            &["a"],
            &[
                ("a", "en", "en", 0.8, 1.0, 1.0),
                ("a", "de", "en", 0.7, 1.0, 1.0),
                ("a", "pt-BR", "en", 0.6, 1.0, 1.0),
            ],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["fr", "pt-PT", "de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        let judged: Vec<_> = offer.ranked[0]
            .languages
            .iter()
            .map(|j| {
                (
                    j.dictation.as_str(),
                    j.judged_by.map(|m| m.dictation.as_str()),
                    j.measured(),
                )
            })
            .collect();
        assert_eq!(
            judged,
            [
                ("fr", Some("en"), false),
                ("pt-PT", Some("en"), false),
                ("de", Some("de"), true)
            ]
        );
        assert_eq!(suggested(&offer), Some("a"));
    }

    /// Today only German is measured: the catalog's second stand-in judges
    /// every other language.
    #[test]
    fn until_english_is_measured_german_stands_in() {
        let catalog = catalog(&["en", "de"], &["a"], &[("a", "de", "en", 0.75, 1.0, 1.9)]);
        let offer = offer(
            &catalog,
            unjudged,
            &codes(&["ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        let judgement = &offer.ranked[0].languages[0];
        assert_eq!(
            judgement.judged_by.map(|m| m.dictation.as_str()),
            Some("de")
        );
        assert!(!judgement.measured());
        assert_eq!(suggested(&offer), Some("a"));
    }

    /// A model with no number that could stand in is not suitable and ranks
    /// after every judged model.
    #[test]
    fn a_model_without_numbers_is_not_suggested() {
        let catalog = catalog(
            &["en"],
            &["new", "known"],
            &[("known", "de", "en", 0.1, 1.0, 9.0)],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["known", "new"]);
        assert_eq!(offer.ranked[1].languages[0].judged_by, None);
        assert!(!offer.ranked[1].suitable);
        assert_eq!(suggested(&offer), Some("known"));
    }

    /// An own prompt in German is judged by the German prompt's numbers when
    /// they exist, else by the factory prompt's (English); with a factory
    /// and an own prompt both count, and the weaker ranks.
    #[test]
    fn the_prompt_language_picks_the_numbers() {
        let catalog = catalog(
            &["en"],
            &["a", "b"],
            &[
                ("a", "de", "en", 0.9, 1.0, 1.0),
                ("a", "de", "de", 0.3, 1.0, 1.0),
                ("b", "de", "en", 0.6, 1.0, 1.0),
            ],
        );
        let german = codes(&["de"]);
        let offer = offer(&catalog, on_gpu, &german, &written(&["de"]), SIXTEEN_GB);
        assert_eq!(ids(&offer), ["b", "a"]);
        let b = &offer.ranked[0].languages[0];
        assert_eq!(
            b.judged_by
                .map(|m| (m.dictation.as_str(), m.prompt.as_str())),
            Some(("de", "en"))
        );
        assert!(!b.measured(), "the German prompt wasn't measured for b");

        let offer = super::offer(&catalog, on_gpu, &german, &written(&["en"]), SIXTEEN_GB);
        assert_eq!(ids(&offer), ["a", "b"]);

        let offer = super::offer(
            &catalog,
            on_gpu,
            &german,
            &written(&["en", "de"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["b", "a"], "a's weaker pair is 0.3");
        assert_eq!(offer.ranked[1].languages.len(), 2);
    }

    /// Codes are normalized, each counted once, and no language is English.
    #[test]
    fn languages_are_normalized_and_none_is_english() {
        let catalog = catalog(
            &[],
            &["a"],
            &[
                ("a", "en", "en", 0.8, 1.0, 1.0),
                ("a", "zh", "en", 0.5, 1.0, 1.0),
            ],
        );
        let offer = offer(
            &catalog,
            on_gpu,
            &codes(&["zh-Hans", "zh-TW"]),
            &written(&["EN"]),
            SIXTEEN_GB,
        );
        let languages = &offer.ranked[0].languages;
        assert_eq!(languages.len(), 1);
        assert_eq!(
            (
                languages[0].dictation.as_str(),
                languages[0].prompt.as_str()
            ),
            ("zh", "en")
        );
        assert!(languages[0].measured());

        let offer = super::offer(&catalog, on_gpu, &[], &[], SIXTEEN_GB);
        let languages = &offer.ranked[0].languages;
        assert_eq!(
            (
                languages[0].dictation.as_str(),
                languages[0].prompt.as_str()
            ),
            ("en", "en")
        );
        assert!(languages[0].measured());
    }

    /// The id of Gemma 4 26B-A4B on this computer (user, 2026-12-16).
    const LARGE: &str = "gemma-4-26b-a4b-local";

    /// Gemma 4 26B-A4B on this computer, beside the two models of before
    /// (user, 2026-12-16): offered where Sharplight says it runs on the
    /// graphics and nowhere else, not on the processor, not where Sharplight
    /// didn't judge it (whatever the memory), and never suggested: on every
    /// computer and for every language the same model as without it.
    #[test]
    fn gemma_4_26b_is_offered_only_on_the_graphics_and_suggested_never() {
        let with = bundled();
        assert!(with.model(LARGE).is_some(), "{LARGE} in the catalog");
        let mut without = with.clone();
        without.models.retain(|model| model.id != LARGE);
        let fits = [
            Fit::Gpu,
            Fit::Cpu,
            Fit::Unknown,
            Fit::TooLittleMemory,
            Fit::TooLittleDisk,
        ];
        let prompts = [vec![PromptLanguage::Factory], written(&["en"])];
        for large in fits {
            for others in fits {
                let fit_of = |model: &ModelEntry| if model.id == LARGE { large } else { others };
                for language in ["de", "en", "es", "ja", "ko", "sl"] {
                    for prompts in &prompts {
                        for memory in [8 * GIB, SIXTEEN_GB, 128 * GIB] {
                            let user = codes(&[language]);
                            let now = offer(with, fit_of, &user, prompts, memory);
                            let before = offer(&without, fit_of, &user, prompts, memory);
                            let what = format!("{large:?} {others:?} {language} {memory}");
                            assert_eq!(suggested(&now), suggested(&before), "{what}");
                            let ranked = now
                                .ranked
                                .iter()
                                .find(|ranked| ranked.model.id == LARGE)
                                .unwrap_or_else(|| panic!("{what}: listed"));
                            assert_eq!(ranked.fits, large == Fit::Gpu, "{what}");
                            assert_eq!(ranked.offered, large == Fit::Gpu, "{what}");
                            assert!(!ranked.suitable, "{what}: nobody measured it");
                            assert_eq!(ids(&now).last(), Some(&LARGE), "{what}: last");
                            for model in now.ranked.iter().filter(|m| m.model.id != LARGE) {
                                assert!(model.offered, "{what}: {}", model.model.id);
                            }
                        }
                    }
                }
            }
        }
    }

    /// The one rule for whether a model is offered on a computer, which the
    /// setup can ask before anything is loaded: a model for the graphics
    /// only by Sharplight's `Fit::Gpu`, any other by Sharplight's word or,
    /// without it, by the memory rule.
    #[test]
    fn whether_a_model_fits_is_one_rule() {
        let large = bundled().model(LARGE).expect("in the catalog");
        let twelve = bundled().model("gemma-4-12b").unwrap();
        assert!(large.gpu_only && !twelve.gpu_only);
        for (fit, memory, large_fits, twelve_fits) in [
            (Fit::Gpu, 8 * GIB, true, true),
            (Fit::Cpu, 128 * GIB, false, true),
            (Fit::Unknown, 128 * GIB, false, true),
            (Fit::Unknown, 8 * GIB, false, false),
            (Fit::TooLittleMemory, 128 * GIB, false, false),
            (Fit::TooLittleDisk, 128 * GIB, false, false),
        ] {
            assert_eq!(fits(large, fit, memory), large_fits, "{fit:?} {memory}");
            assert_eq!(fits(twelve, fit, memory), twelve_fits, "{fit:?} {memory}");
        }
    }
}
