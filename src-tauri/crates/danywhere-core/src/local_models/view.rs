//! The local model offer as the settings window shows it (plan
//! "Modellangebot nach Rechner und Sprache", 2026-12-04, part D): the rule's
//! ranking ([`super::offer`]) turned into plain values for the frontend,
//! one entry per model with whether it fits this computer and, per language
//! of the user, the numbers it is judged by, whether they were measured or
//! another language stands in, and how well it follows spoken instructions
//! ([`InstructionLevel`]).
//!
//! What the helper said of each model (`danywhere-llm-host --recommend`)
//! comes in as a [`HelperVerdict`]; [`fit_of`] turns it into the rule's
//! [`Fit`].
//!
//! The offer only suggests. A blank stored id keeps standing for the
//! catalog's first model ([`LocalModelOffer::default_model`]), not for the
//! suggestion, which changes with the user's languages and the computer: a
//! choice stays a choice (plan 2.6).

use super::languages::{normalized_or_english, PromptLanguage};
use super::offer::{self, Fit, LanguageJudgement};
use super::{Catalog, Measurement, ModelEntry};
use serde::Serialize;
use specta::Type;

/// From this share of spoken instructions followed a model follows them
/// "well".
pub const WELL: f64 = 0.7;
/// From this share "partly"; below it "hardly".
pub const PARTLY: f64 = 0.5;

/// How well a model follows spoken instructions in a language.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum InstructionLevel {
    /// At least [`WELL`].
    Well,
    /// At least [`PARTLY`].
    Partly,
    /// Below [`PARTLY`].
    Hardly,
}

impl InstructionLevel {
    /// The level of the share `instructions` (0 to 1).
    pub fn of(instructions: f64) -> Self {
        if instructions >= WELL {
            InstructionLevel::Well
        } else if instructions >= PARTLY {
            InstructionLevel::Partly
        } else {
            InstructionLevel::Hardly
        }
    }
}

/// Whether a model fits this computer, as the frontend names it.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum OfferFit {
    /// Sharplight: runs on the graphics processor.
    Gpu,
    /// Sharplight: runs, on the processor only.
    Cpu,
    /// Too little memory: as Sharplight judged it, or by the memory rule
    /// when it didn't.
    TooLittleMemory,
    /// Sharplight: too little free disk space for what is left to download.
    TooLittleDisk,
    /// Not judged by Sharplight, and the memory rule lets it run.
    Unknown,
}

impl OfferFit {
    /// As the frontend names `fit`; a model not judged that the memory rule
    /// rules out (`fits` false) has too little memory.
    fn of(fit: Fit, fits: bool) -> Self {
        match fit {
            Fit::Gpu => OfferFit::Gpu,
            Fit::Cpu => OfferFit::Cpu,
            Fit::TooLittleMemory => OfferFit::TooLittleMemory,
            Fit::TooLittleDisk => OfferFit::TooLittleDisk,
            Fit::Unknown if fits => OfferFit::Unknown,
            Fit::Unknown => OfferFit::TooLittleMemory,
        }
    }
}

/// What the helper said of one model (`--recommend`), as the core reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperVerdict {
    /// It fits, on the graphics processor or else the processor.
    Fits {
        on_gpu: bool,
    },
    TooLittleMemory,
    TooLittleDisk,
}

/// The rule's [`Fit`] for what the helper said of a model (`None`: it said
/// nothing). `offloads_to_processor`: the platform runs a model too large
/// for the graphics memory with part of it on the processor (Windows and
/// Linux, `--cpu-offload on`); Sharplight's recommendation doesn't know that
/// (alpha.639), so there "too little memory" means not judged, and the rule
/// of before (and after the download the helper's `--plan-fit`) decides.
pub fn fit_of(verdict: Option<HelperVerdict>, offloads_to_processor: bool) -> Fit {
    match verdict {
        None => Fit::Unknown,
        Some(HelperVerdict::Fits { on_gpu: true }) => Fit::Gpu,
        Some(HelperVerdict::Fits { on_gpu: false }) => Fit::Cpu,
        Some(HelperVerdict::TooLittleDisk) => Fit::TooLittleDisk,
        Some(HelperVerdict::TooLittleMemory) if offloads_to_processor => Fit::Unknown,
        Some(HelperVerdict::TooLittleMemory) => Fit::TooLittleMemory,
    }
}

/// The local models for this computer and user, as the settings window
/// shows them.
#[derive(Serialize, Debug, Clone, PartialEq, Type)]
pub struct LocalModelOffer {
    /// Every model of the catalog, best first.
    pub models: Vec<OfferedModel>,
    /// The model the setup suggests: the first in rank that fits and is
    /// suitable; `None` when none is, and the setup suggests no local model.
    pub suggested: Option<String>,
    /// The model a blank stored id stands for: the catalog's first, whatever
    /// is suggested.
    pub default_model: String,
    /// The languages the user dictates in, normalized, as judged.
    pub user_languages: Vec<String>,
    /// The languages the prompts go out in to any of the models offered, as
    /// judged, each once: the factory prompt's depends on the model and the
    /// dictation language (`prompt_choice`).
    pub prompt_languages: Vec<String>,
}

/// One model of the offer.
#[derive(Serialize, Debug, Clone, PartialEq, Type)]
pub struct OfferedModel {
    pub model_id: String,
    /// Its place in the ranking, from 1.
    pub rank: u32,
    pub fit: OfferFit,
    /// Whether it fits: as Sharplight said, or by the memory rule; a model
    /// for the graphics only by Sharplight's "graphics" alone
    /// ([`offer::fits`]).
    pub fits: bool,
    /// Whether a menu offers it: false only for a model for the graphics
    /// only that doesn't fit there, which a menu lists only where it is
    /// downloaded or chosen.
    pub offered: bool,
    /// Whether it cleans up dictations reliably in every language of the
    /// user ([`offer::MIN_CLEANUP`]).
    pub suitable: bool,
    /// One per language of the user, in their order.
    pub languages: Vec<OfferedLanguage>,
    /// For a model too large for this computer, what it needs and what
    /// there is ([`LocalModelOffer::count_shortages`]); `None` for one that
    /// fits, that only lacks disk space, or whose lack no numbers show.
    pub shortage: Option<Shortage>,
}

/// Why a model is too large for this computer, in numbers.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
pub struct Shortage {
    /// The memory the model needs.
    pub need_bytes: u64,
    /// What this computer has for it; `None` when nothing counted that.
    pub have_bytes: Option<u64>,
    /// Both speak of graphics memory.
    pub graphics: bool,
}

/// What Sharplight counted for one model (`--recommend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counted {
    /// The memory the model needs.
    pub need_bytes: u64,
    /// The most memory a model may need here.
    pub budget_bytes: u64,
    /// What a model could occupy of the graphics memory, with a device.
    pub graphics_bytes: Option<u64>,
    /// Its verdict was "too little memory".
    pub too_little_memory: bool,
}

/// What `model` of the offer lacks on this computer, with `entry` its
/// catalog entry, `counted` what Sharplight counted for it (`None`: it
/// didn't answer) and `total_memory_bytes` the computer's memory.
fn shortage(
    model: &OfferedModel,
    entry: &ModelEntry,
    counted: Option<Counted>,
    total_memory_bytes: u64,
) -> Option<Shortage> {
    // A full disk is no matter of memory, and the download says it itself.
    if model.fits || model.fit == OfferFit::TooLittleDisk {
        return None;
    }
    let found = match counted {
        // It runs, on the processor only: the graphics memory is what lacks.
        Some(counted) if model.fit == OfferFit::Cpu => Shortage {
            need_bytes: counted.need_bytes,
            have_bytes: counted.graphics_bytes,
            graphics: true,
        },
        Some(counted) if counted.too_little_memory => Shortage {
            need_bytes: counted.need_bytes,
            have_bytes: Some(counted.budget_bytes),
            graphics: false,
        },
        _ if total_memory_bytes < entry.min_memory_bytes() => Shortage {
            need_bytes: entry.min_memory_bytes(),
            have_bytes: Some(total_memory_bytes),
            graphics: false,
        },
        // Only a model for the graphics lacks something here, and nothing
        // counted the graphics memory.
        _ => Shortage {
            need_bytes: entry.memory_bytes,
            have_bytes: None,
            graphics: true,
        },
    };
    // An amount that couldn't be read (0), or one that doesn't show the lack
    // (Sharplight keeps a share of the graphics memory free, so a model may
    // need less than there is in all), would contradict the sentence.
    match found.have_bytes {
        Some(have) if have == 0 || have >= found.need_bytes => None,
        _ => Some(found),
    }
}

impl LocalModelOffer {
    /// Fills in [`OfferedModel::shortage`] of every model, from what
    /// Sharplight `counted` for it and the computer's memory.
    pub fn count_shortages(
        &mut self,
        catalog: &Catalog,
        counted: impl Fn(&ModelEntry) -> Option<Counted>,
        total_memory_bytes: u64,
    ) {
        for model in &mut self.models {
            model.shortage = catalog
                .model(&model.model_id)
                .and_then(|entry| shortage(model, entry, counted(entry), total_memory_bytes));
        }
    }
}

/// How a model is judged for one language of the user, over the languages
/// its prompts go out in: the weakest share and the slowest time.
#[derive(Serialize, Debug, Clone, PartialEq, Type)]
pub struct OfferedLanguage {
    /// The language dictated in, normalized.
    pub language: String,
    /// Share of spoken instructions followed, 0 to 1; `None` when nothing
    /// could judge it.
    pub instructions: Option<f64>,
    /// Share of dictations cleaned up, 0 to 1.
    pub cleanup: Option<f64>,
    /// Seconds per request on the measuring computer.
    pub seconds: Option<f64>,
    /// [`InstructionLevel::of`] the share of instructions.
    pub level: Option<InstructionLevel>,
    /// The clean-up reaches [`offer::MIN_CLEANUP`].
    pub cleans_up: bool,
    /// Every prompt language was measured with this language itself.
    pub measured: bool,
    /// The numbers are this language's own, although for a prompt language
    /// the factory prompt's may stand in.
    pub own_numbers: bool,
    /// When the numbers aren't this language's own: the language whose
    /// numbers stand in; `None` when nothing could.
    pub replaced_by: Option<String>,
}

/// The offer of `catalog` for a computer and a user, with the arguments of
/// [`offer::offer`].
pub fn offer_view(
    catalog: &Catalog,
    fit_of: impl Fn(&ModelEntry) -> Fit,
    user_languages: &[String],
    prompts: &[PromptLanguage],
    total_memory_bytes: u64,
) -> LocalModelOffer {
    let ranked = offer::offer(catalog, fit_of, user_languages, prompts, total_memory_bytes);
    let mut prompt_languages: Vec<String> = Vec::new();
    for judgement in ranked
        .ranked
        .iter()
        .filter(|model| model.offered)
        .flat_map(|model| &model.languages)
    {
        if !prompt_languages.contains(&judgement.prompt) {
            prompt_languages.push(judgement.prompt.clone());
        }
    }
    // As the rule normalized them.
    let user_languages = normalized_or_english(user_languages);
    let models = ranked
        .ranked
        .iter()
        .zip(1u32..)
        .map(|(model, rank)| OfferedModel {
            model_id: model.model.id.clone(),
            rank,
            fit: OfferFit::of(model.fit, model.fits),
            fits: model.fits,
            offered: model.offered,
            suitable: model.suitable,
            languages: user_languages
                .iter()
                .map(|language| offered_language(language, &model.languages))
                .collect(),
            shortage: None,
        })
        .collect();
    LocalModelOffer {
        models,
        suggested: ranked.suggested.map(|model| model.id.clone()),
        default_model: catalog
            .models
            .first()
            .map(|model| model.id.clone())
            .unwrap_or_default(),
        user_languages,
        prompt_languages,
    }
}

/// How a model is judged for the user's language `language`, from its
/// judgements of every pair with a prompt language.
fn offered_language(language: &str, judgements: &[LanguageJudgement]) -> OfferedLanguage {
    let pairs: Vec<&LanguageJudgement> = judgements
        .iter()
        .filter(|judgement| judgement.dictation == language)
        .collect();
    // Numbers only where every pair has some, as the rule ranks.
    let measurements: Option<Vec<&Measurement>> = pairs
        .iter()
        .map(|judgement| judgement.judged_by)
        .collect::<Option<Vec<_>>>()
        .filter(|measurements| !measurements.is_empty());
    let weakest = |value: fn(&Measurement) -> f64| {
        measurements
            .as_ref()
            .map(|list| list.iter().map(|m| value(m)).fold(f64::INFINITY, f64::min))
    };
    let instructions = weakest(|m| m.instructions);
    let cleanup = weakest(|m| m.cleanup);
    let seconds = measurements
        .as_ref()
        .map(|list| list.iter().map(|m| m.seconds).fold(0.0, f64::max));
    let own_numbers = measurements
        .as_ref()
        .is_some_and(|list| list.iter().all(|m| m.dictation == language));
    let replaced_by = if own_numbers {
        None
    } else {
        pairs
            .iter()
            .filter_map(|judgement| judgement.judged_by)
            .find(|m| m.dictation != language)
            .map(|m| m.dictation.clone())
    };
    OfferedLanguage {
        language: language.to_string(),
        instructions,
        cleanup,
        seconds,
        level: instructions.map(InstructionLevel::of),
        cleans_up: cleanup.is_some_and(offer::cleans_up_reliably),
        measured: !pairs.is_empty() && pairs.iter().all(|judgement| judgement.measured()),
        own_numbers,
        replaced_by,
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

    /// A test catalog: one `[[model]]` per id (made-up pins, 15 GiB), and a
    /// measurement per `(model, dictation, prompt, instructions, cleanup,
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

    fn unjudged(_: &ModelEntry) -> Fit {
        Fit::Unknown
    }

    fn on_gpu(_: &ModelEntry) -> Fit {
        Fit::Gpu
    }

    /// Prompts written in these languages, none the factory prompt.
    fn written(list: &[&str]) -> Vec<PromptLanguage> {
        list.iter()
            .map(|code| PromptLanguage::Written(code.to_string()))
            .collect()
    }

    fn ids(offer: &LocalModelOffer) -> Vec<&str> {
        offer.models.iter().map(|m| m.model_id.as_str()).collect()
    }

    fn model<'a>(offer: &'a LocalModelOffer, id: &str) -> &'a OfferedModel {
        offer
            .models
            .iter()
            .find(|m| m.model_id == id)
            .unwrap_or_else(|| panic!("{id} in the offer"))
    }

    /// Today's catalog on a 16 GB computer Sharplight didn't judge, for a
    /// German user with an English prompt: Gemma 4 12B suggested, it
    /// follows instructions well (11 of 12), E4B partly (6 of 12); both
    /// measured, both clean up.
    #[test]
    fn todays_catalog_suggests_gemma_4_12b_for_german() {
        let offer = offer_view(
            bundled(),
            unjudged,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(
            ids(&offer),
            ["gemma-4-12b", "gemma-4-e4b", "gemma-4-26b-a4b-local"]
        );
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        assert_eq!(offer.default_model, "gemma-4-12b");
        assert_eq!(offer.user_languages, codes(&["de"]));
        assert_eq!(offer.prompt_languages, codes(&["en"]));
        let gemma_12b = model(&offer, "gemma-4-12b");
        assert_eq!(gemma_12b.rank, 1);
        assert_eq!((gemma_12b.fit, gemma_12b.fits), (OfferFit::Unknown, true));
        assert!(gemma_12b.suitable);
        let german = &gemma_12b.languages[0];
        assert_eq!(german.language, "de");
        assert_eq!(german.instructions, Some(0.9167));
        assert_eq!(german.cleanup, Some(1.0));
        assert_eq!(german.seconds, Some(2.4));
        assert_eq!(german.level, Some(InstructionLevel::Well));
        assert!(german.cleans_up && german.measured && german.own_numbers);
        assert_eq!(german.replaced_by, None);
        let gemma_e4b = model(&offer, "gemma-4-e4b");
        assert_eq!(gemma_e4b.rank, 2);
        assert_eq!(gemma_e4b.languages[0].level, Some(InstructionLevel::Partly));
        assert!(gemma_e4b.languages[0].measured);
        // Not judged by Sharplight: the model for the graphics only isn't
        // offered, whatever the memory.
        let large = model(&offer, "gemma-4-26b-a4b-local");
        assert_eq!(large.rank, 3);
        assert_eq!(
            (large.fit, large.fits, large.offered),
            (OfferFit::TooLittleMemory, false, false)
        );
        assert!(gemma_12b.offered && gemma_e4b.offered);
    }

    /// Gemma 4 26B-A4B on this computer where Sharplight says it runs on
    /// the graphics: offered, ranked after the measured models and not
    /// suggested, and the menu gets no number for it, in any language,
    /// since nobody measured it on a computer (the server's numbers of
    /// `gemma-4-26b-a4b` are another model's). On the processor only it
    /// isn't offered.
    #[test]
    fn gemma_4_26b_on_the_graphics_is_offered_without_numbers() {
        for language in ["de", "es", "ja", "ko"] {
            let offer = offer_view(
                bundled(),
                on_gpu,
                &codes(&[language]),
                &[PromptLanguage::Factory],
                SIXTEEN_GB,
            );
            assert_eq!(
                offer.suggested.as_deref(),
                Some("gemma-4-12b"),
                "{language}"
            );
            let large = model(&offer, "gemma-4-26b-a4b-local");
            assert_eq!(large.rank, 3, "{language}");
            assert_eq!(
                (large.fit, large.fits, large.offered),
                (OfferFit::Gpu, true, true)
            );
            assert!(!large.suitable, "{language}");
            let judged = &large.languages[0];
            assert_eq!(
                (
                    judged.instructions,
                    judged.cleanup,
                    judged.seconds,
                    judged.level
                ),
                (None, None, None, None),
                "{language}"
            );
            assert!(!judged.cleans_up && !judged.measured && !judged.own_numbers);
            assert_eq!(judged.replaced_by, None, "{language}");
        }
        let on_cpu = offer_view(
            bundled(),
            |_: &ModelEntry| Fit::Cpu,
            &codes(&["de"]),
            &[PromptLanguage::Factory],
            SIXTEEN_GB,
        );
        let large = model(&on_cpu, "gemma-4-26b-a4b-local");
        assert_eq!(
            (large.fit, large.fits, large.offered),
            (OfferFit::Cpu, false, false)
        );
        assert!(model(&on_cpu, "gemma-4-12b").fits);
    }

    /// The menu's lines come from the numbers of the prompt that goes out:
    /// a Spanish user with the factory prompt sees Gemma 4 12B judged with
    /// the Spanish text (cleans up 16 of 16, follows 11 of 12 instructions,
    /// "well"), not with the English one (10 of 16, unreliable).
    #[test]
    fn the_menu_lines_use_the_numbers_of_the_prompt_that_goes_out() {
        let offer = offer_view(
            bundled(),
            unjudged,
            &codes(&["es"]),
            &[PromptLanguage::Factory],
            SIXTEEN_GB,
        );
        assert_eq!(offer.prompt_languages, codes(&["es"]));
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        let spanish = &model(&offer, "gemma-4-12b").languages[0];
        assert_eq!(spanish.cleanup, Some(1.0));
        assert!(spanish.cleans_up && spanish.measured && spanish.own_numbers);
        assert_eq!(spanish.instructions, Some(0.9167));
        assert_eq!(spanish.level, Some(InstructionLevel::Well));

        // German: 12B gets the English text (a tie), E4B the German one.
        let offer = offer_view(
            bundled(),
            unjudged,
            &codes(&["de"]),
            &[PromptLanguage::Factory],
            SIXTEEN_GB,
        );
        assert_eq!(offer.prompt_languages, codes(&["en", "de"]));
        let german_12b = &model(&offer, "gemma-4-12b").languages[0];
        assert_eq!(german_12b.instructions, Some(0.9167));
        assert_eq!(german_12b.seconds, Some(2.4));
        let german_e4b = &model(&offer, "gemma-4-e4b").languages[0];
        assert_eq!(
            (german_e4b.instructions, german_e4b.cleanup),
            (Some(0.75), Some(0.9375))
        );
    }

    /// Portuguese without a region counts as Brazilian Portuguese (user,
    /// 2026-12-05 00:36): the menu names it `pt-BR` with its own numbers,
    /// Gemma 4 12B with the translation (follows 11 of 12, "well"; cleans up
    /// 13 of 16), Gemma 4 E4B with the English text (8 of 12, "partly";
    /// cleans up 11 of 16, unreliably). Portuguese of Portugal names English
    /// as its stand-in.
    #[test]
    fn portuguese_shows_the_brazilian_numbers() {
        let factory = [PromptLanguage::Factory];
        let offer = offer_view(bundled(), unjudged, &codes(&["pt"]), &factory, SIXTEEN_GB);
        assert_eq!(offer.user_languages, codes(&["pt-BR"]));
        assert_eq!(offer.prompt_languages, codes(&["pt-BR", "en"]));
        assert_eq!(offer.suggested.as_deref(), Some("gemma-4-12b"));
        let lines: Vec<_> = ["gemma-4-12b", "gemma-4-e4b"]
            .iter()
            .map(|id| {
                let language = &model(&offer, id).languages[0];
                (
                    language.language.as_str(),
                    language.instructions,
                    language.cleanup,
                    language.level,
                    language.cleans_up,
                    language.measured && language.own_numbers,
                    language.replaced_by.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            [
                (
                    "pt-BR",
                    Some(0.9167),
                    Some(0.8125),
                    Some(InstructionLevel::Well),
                    true,
                    true,
                    None
                ),
                (
                    "pt-BR",
                    Some(0.6667),
                    Some(0.6875),
                    Some(InstructionLevel::Partly),
                    false,
                    true,
                    None
                ),
            ]
        );

        let european = offer_view(
            bundled(),
            unjudged,
            &codes(&["pt-PT"]),
            &factory,
            SIXTEEN_GB,
        );
        assert_eq!(european.user_languages, codes(&["pt-PT"]));
        let language = &model(&european, "gemma-4-12b").languages[0];
        assert!(!language.own_numbers);
        assert_eq!(language.replaced_by.as_deref(), Some("en"));
    }

    /// A choice stays a choice (plan 2.6): the model a blank stored id
    /// stands for is the catalog's first, also when the offer suggests
    /// another one for these languages.
    #[test]
    fn the_default_model_stays_the_catalogs_first_whatever_is_suggested() {
        let catalog = catalog(
            &["en"],
            &["first", "better"],
            &[
                ("first", "de", "en", 0.3, 1.0, 1.0),
                ("better", "de", "en", 0.9, 1.0, 1.0),
            ],
        );
        let offer = offer_view(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(ids(&offer), ["better", "first"]);
        assert_eq!(offer.suggested.as_deref(), Some("better"));
        assert_eq!(offer.default_model, "first");
    }

    /// Where no model fits or none is suitable, nothing is suggested, and
    /// each says why it doesn't fit.
    #[test]
    fn nothing_is_suggested_where_no_suitable_model_fits() {
        let catalog = catalog(
            &["en"],
            &["big", "full", "sloppy"],
            &[
                ("big", "de", "en", 0.9, 1.0, 1.0),
                ("full", "de", "en", 0.8, 1.0, 1.0),
                ("sloppy", "de", "en", 0.7, 0.5, 1.0),
            ],
        );
        let fit_of = |model: &ModelEntry| match model.id.as_str() {
            "big" => Fit::TooLittleMemory,
            "full" => Fit::TooLittleDisk,
            _ => Fit::Cpu,
        };
        let offer = offer_view(
            &catalog,
            fit_of,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(offer.suggested, None);
        let big = model(&offer, "big");
        assert_eq!((big.fit, big.fits), (OfferFit::TooLittleMemory, false));
        let full = model(&offer, "full");
        assert_eq!((full.fit, full.fits), (OfferFit::TooLittleDisk, false));
        let sloppy = model(&offer, "sloppy");
        assert_eq!((sloppy.fit, sloppy.fits), (OfferFit::Cpu, true));
        assert!(!sloppy.suitable);
        assert!(!sloppy.languages[0].cleans_up);
        assert_eq!(sloppy.languages[0].level, Some(InstructionLevel::Well));
    }

    /// Without Sharplight's word the memory rule says whether it fits; a
    /// model it rules out counts as too little memory.
    #[test]
    fn the_memory_rule_names_too_little_memory() {
        let offer = offer_view(
            bundled(),
            unjudged,
            &codes(&["de"]),
            &written(&["en"]),
            8 * GIB,
        );
        assert_eq!(offer.suggested, None);
        for model in &offer.models {
            assert_eq!(
                (model.fit, model.fits),
                (OfferFit::TooLittleMemory, false),
                "{}",
                model.model_id
            );
        }
    }

    /// A language nobody measured is judged by a stand-in's numbers, and
    /// says whose.
    #[test]
    fn a_language_nobody_measured_names_its_stand_in() {
        let catalog = catalog(
            &["en"],
            &["a"],
            &[
                ("a", "de", "en", 0.8, 1.0, 1.0),
                ("a", "en", "en", 0.45, 1.0, 1.2),
            ],
        );
        let offer = offer_view(
            &catalog,
            on_gpu,
            &codes(&["de", "ja"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        let languages = &model(&offer, "a").languages;
        assert_eq!(
            languages
                .iter()
                .map(|l| l.language.as_str())
                .collect::<Vec<_>>(),
            ["de", "ja"]
        );
        let japanese = &languages[1];
        assert!(!japanese.measured && !japanese.own_numbers);
        assert_eq!(japanese.replaced_by.as_deref(), Some("en"));
        assert_eq!(japanese.instructions, Some(0.45));
        assert_eq!(japanese.seconds, Some(1.2));
        assert_eq!(japanese.level, Some(InstructionLevel::Hardly));
        assert!(languages[0].measured);
    }

    /// The full series measured 14 languages; the offer works with any
    /// number of them, each with its own level.
    #[test]
    fn any_number_of_measured_languages_each_with_its_level() {
        let measured: Vec<(&str, &str, &str, f64, f64, f64)> = [
            ("de", 0.9),
            ("en", 0.7),
            ("es", 0.69),
            ("hu", 0.5),
            ("ja", 0.49),
            ("zh", 0.0),
        ]
        .iter()
        .map(|(language, share)| ("a", *language, "en", *share, 1.0, 1.0))
        .collect();
        let catalog = catalog(&["en"], &["a"], &measured);
        let offer = offer_view(
            &catalog,
            on_gpu,
            &codes(&["de", "en", "es", "hu", "ja", "zh-Hans"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        assert_eq!(
            offer.user_languages,
            codes(&["de", "en", "es", "hu", "ja", "zh"])
        );
        let levels: Vec<_> = model(&offer, "a")
            .languages
            .iter()
            .map(|l| (l.language.as_str(), l.level, l.measured))
            .collect();
        use InstructionLevel::*;
        assert_eq!(
            levels,
            [
                ("de", Some(Well), true),
                ("en", Some(Well), true),
                ("es", Some(Partly), true),
                ("hu", Some(Partly), true),
                ("ja", Some(Hardly), true),
                ("zh", Some(Hardly), true),
            ]
        );
        assert_eq!(offer.suggested.as_deref(), Some("a"));
    }

    /// An own prompt in German that nobody measured: German's numbers with
    /// the factory prompt stand in, so the numbers are still German's own,
    /// but not every prompt language was measured; the weaker pair counts.
    #[test]
    fn an_unmeasured_prompt_language_keeps_the_languages_own_numbers() {
        let catalog = catalog(
            &["en"],
            &["a"],
            &[
                ("a", "de", "en", 0.8, 1.0, 1.0),
                ("a", "en", "en", 0.6, 1.0, 1.0),
                ("a", "en", "de", 0.4, 1.0, 2.5),
            ],
        );
        let offer = offer_view(
            &catalog,
            on_gpu,
            &codes(&["de", "en"]),
            &written(&["en", "de"]),
            SIXTEEN_GB,
        );
        assert_eq!(offer.prompt_languages, codes(&["en", "de"]));
        let languages = &model(&offer, "a").languages;
        let german = &languages[0];
        assert!(!german.measured, "de/de wasn't measured");
        assert!(german.own_numbers);
        assert_eq!(german.replaced_by, None);
        assert_eq!(german.instructions, Some(0.8));
        let english = &languages[1];
        assert!(english.measured && english.own_numbers);
        assert_eq!(english.instructions, Some(0.4), "the weaker prompt");
        assert_eq!(english.seconds, Some(2.5), "the slower prompt");
        assert_eq!(english.level, Some(InstructionLevel::Hardly));
    }

    /// A model with nothing that could judge it has no numbers and no level.
    #[test]
    fn a_model_without_numbers_has_no_level() {
        let catalog = catalog(
            &["en"],
            &["known", "new"],
            &[("known", "de", "en", 0.8, 1.0, 1.0)],
        );
        let offer = offer_view(
            &catalog,
            on_gpu,
            &codes(&["de"]),
            &written(&["en"]),
            SIXTEEN_GB,
        );
        let new = model(&offer, "new");
        assert_eq!(new.rank, 2);
        assert!(!new.suitable);
        let german = &new.languages[0];
        assert_eq!(
            (
                german.instructions,
                german.cleanup,
                german.seconds,
                german.level
            ),
            (None, None, None, None)
        );
        assert!(!german.measured && !german.own_numbers && !german.cleans_up);
        assert_eq!(german.replaced_by, None);
    }

    #[test]
    fn the_levels_have_their_thresholds() {
        use InstructionLevel::*;
        for (share, level) in [
            (1.0, Well),
            (0.75, Well),
            (WELL, Well),
            (0.6999, Partly),
            (PARTLY, Partly),
            (0.4999, Hardly),
            (5.0 / 12.0, Hardly),
            (0.0, Hardly),
        ] {
            assert_eq!(InstructionLevel::of(share), level, "{share}");
        }
    }

    /// The helper's word becomes the rule's fit; on Windows and Linux "too
    /// little memory" is no verdict, since the helper's recommendation knows
    /// no part of a model on the processor (alpha.639).
    #[test]
    fn the_helpers_verdict_becomes_a_fit() {
        for offloads in [false, true] {
            assert_eq!(fit_of(None, offloads), Fit::Unknown);
            assert_eq!(
                fit_of(Some(HelperVerdict::Fits { on_gpu: true }), offloads),
                Fit::Gpu
            );
            assert_eq!(
                fit_of(Some(HelperVerdict::Fits { on_gpu: false }), offloads),
                Fit::Cpu
            );
            assert_eq!(
                fit_of(Some(HelperVerdict::TooLittleDisk), offloads),
                Fit::TooLittleDisk
            );
        }
        assert_eq!(
            fit_of(Some(HelperVerdict::TooLittleMemory), false),
            Fit::TooLittleMemory
        );
        assert_eq!(
            fit_of(Some(HelperVerdict::TooLittleMemory), true),
            Fit::Unknown
        );
    }

    /// The names the frontend reads in `bindings.ts`.
    #[test]
    fn the_frontend_reads_snake_case_names() {
        assert_eq!(
            serde_json::to_string(&OfferFit::TooLittleMemory).unwrap(),
            "\"too_little_memory\""
        );
        assert_eq!(
            serde_json::to_string(&InstructionLevel::Hardly).unwrap(),
            "\"hardly\""
        );
    }

    /// What each model of `bundled()` lacks, where Sharplight counts 17 GB
    /// of need against `budget` and 8 GiB of graphics memory.
    fn shortages(fit: Fit, too_little_memory: bool, total: u64) -> Vec<Option<Shortage>> {
        let catalog = bundled();
        let mut offer = offer_view(catalog, |_| fit, &codes(&["de"]), &[], total);
        offer.count_shortages(
            catalog,
            |entry| {
                (fit != Fit::Unknown || too_little_memory).then_some(Counted {
                    need_bytes: entry.memory_bytes,
                    budget_bytes: 5 * GIB,
                    graphics_bytes: Some(8 * GIB),
                    too_little_memory,
                })
            },
            total,
        );
        offer.models.iter().map(|model| model.shortage).collect()
    }

    fn need_of(index: usize) -> u64 {
        let catalog = bundled();
        let offer = offer_view(catalog, unjudged, &codes(&["de"]), &[], SIXTEEN_GB);
        catalog
            .model(&offer.models[index].model_id)
            .unwrap()
            .memory_bytes
    }

    #[test]
    fn a_model_that_fits_lacks_nothing() {
        assert!(shortages(Fit::Gpu, false, SIXTEEN_GB)
            .iter()
            .all(Option::is_none));
    }

    #[test]
    fn too_little_disk_is_no_shortage_of_memory() {
        assert!(shortages(Fit::TooLittleDisk, false, SIXTEEN_GB)
            .iter()
            .all(Option::is_none));
    }

    #[test]
    fn sharplights_need_stands_against_its_budget() {
        for (index, shortage) in shortages(Fit::TooLittleMemory, true, 24 * GIB)
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                shortage,
                Some(Shortage {
                    need_bytes: need_of(index),
                    have_bytes: Some(5 * GIB),
                    graphics: false
                })
            );
        }
    }

    /// Windows and Linux: "too little memory" leaves 12B and E4B to the
    /// memory rule; the model for the graphics only is counted.
    #[test]
    fn where_a_model_may_run_partly_on_the_processor_only_the_graphics_one_lacks() {
        let found = shortages(Fit::Unknown, true, SIXTEEN_GB);
        let catalog = bundled();
        let offer = offer_view(catalog, unjudged, &codes(&["de"]), &[], SIXTEEN_GB);
        for (model, shortage) in offer.models.iter().zip(found) {
            let only_graphics = catalog.model(&model.model_id).unwrap().gpu_only;
            assert_eq!(
                shortage.map(|s| (s.have_bytes, s.graphics)),
                only_graphics.then_some((Some(5 * GIB), false))
            );
        }
    }

    #[test]
    fn on_the_processor_only_the_graphics_memory_is_named() {
        let catalog = bundled();
        let mut offer = offer_view(catalog, |_| Fit::Cpu, &codes(&["de"]), &[], SIXTEEN_GB);
        offer.count_shortages(
            catalog,
            |entry| {
                Some(Counted {
                    need_bytes: entry.memory_bytes,
                    budget_bytes: 30 * GIB,
                    graphics_bytes: Some(8 * GIB),
                    too_little_memory: false,
                })
            },
            SIXTEEN_GB,
        );
        for model in &offer.models {
            let only_graphics = catalog.model(&model.model_id).unwrap().gpu_only;
            assert_eq!(
                model.shortage.map(|s| (s.have_bytes, s.graphics)),
                only_graphics.then_some((Some(8 * GIB), true))
            );
        }
    }

    #[test]
    fn without_sharplight_the_memory_rule_gives_the_numbers() {
        for shortage in shortages(Fit::Unknown, false, 8 * GIB) {
            assert_eq!(
                shortage,
                Some(Shortage {
                    need_bytes: 15 * GIB,
                    have_bytes: Some(8 * GIB),
                    graphics: false
                })
            );
        }
    }

    /// Every need against every amount, 0 for "couldn't be read" included:
    /// a sentence that names both never says there is enough, nor that there
    /// is none.
    #[test]
    fn what_there_is_is_always_less_than_the_need_and_never_nothing() {
        let catalog = bundled();
        let amounts = [0, 1, 8 * GIB, 15 * GIB, 16 * GIB, 17 * GIB, 64 * GIB];
        let fits = [
            Fit::Gpu,
            Fit::Cpu,
            Fit::TooLittleMemory,
            Fit::TooLittleDisk,
            Fit::Unknown,
        ];
        let mut wrong = Vec::new();
        for fit in fits {
            for total in amounts {
                for budget_bytes in amounts {
                    for graphics in amounts.map(Some).into_iter().chain([None]) {
                        let mut offer = offer_view(catalog, |_| fit, &codes(&["de"]), &[], total);
                        let count = |entry: &ModelEntry| {
                            (fit != Fit::Unknown || budget_bytes > 0).then_some(Counted {
                                need_bytes: entry.memory_bytes,
                                budget_bytes,
                                graphics_bytes: graphics,
                                too_little_memory: !matches!(fit, Fit::Gpu | Fit::Cpu),
                            })
                        };
                        offer.count_shortages(catalog, count, total);
                        for model in offer.models {
                            let Some(shortage) = model.shortage else {
                                continue;
                            };
                            let sound = match shortage.have_bytes {
                                Some(have) => have > 0 && have < shortage.need_bytes,
                                None => shortage.graphics,
                            };
                            if !sound || model.fits {
                                wrong.push((model.model_id, fit, total, shortage));
                            }
                        }
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} wrong, first {:?}",
            wrong.len(),
            wrong[0]
        );
    }

    /// Nothing counted the graphics memory: no number is made up for it.
    #[test]
    fn without_sharplight_the_graphics_memory_stays_unknown() {
        let catalog = bundled();
        let found = shortages(Fit::Unknown, false, 64 * GIB);
        let offer = offer_view(catalog, unjudged, &codes(&["de"]), &[], 64 * GIB);
        for (model, shortage) in offer.models.iter().zip(found) {
            let entry = catalog.model(&model.model_id).unwrap();
            assert_eq!(
                shortage,
                entry.gpu_only.then_some(Shortage {
                    need_bytes: entry.memory_bytes,
                    have_bytes: None,
                    graphics: true
                })
            );
        }
    }
}
