//! DanyWhere's local models for post-processing as data: the catalog in
//! `data/local-models.toml` (compiled in), read and checked here, and the
//! rule that ranks its models for a computer and the user's languages
//! ([`offer`]), and that ranking as the settings window shows it ([`view`]).
//!
//! The file holds what to download (each model pinned to one revision and
//! its checksum), what a model needs, and how it did with DanyWhere's own
//! requests per dictation language and prompt language. The app's
//! `local_llm::catalog` reads its models from here (since 2026-12-04, plan
//! "Modellangebot nach Rechner und Sprache"); measuring scripts append their
//! numbers to the file.

pub mod languages;
pub mod offer;
pub mod prompt_choice;
pub mod strong;
pub mod view;

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::collections::HashSet;

/// One GiB.
pub const GIB: u64 = 1024 * 1024 * 1024;

/// The catalog file as compiled in.
pub const BUNDLED: &str = include_str!("../../data/local-models.toml");

static CATALOG: Lazy<Catalog> = Lazy::new(|| {
    parse(BUNDLED).unwrap_or_else(|problems| panic!("data/local-models.toml: {problems}"))
});

/// The catalog compiled into DanyWhere. A test checks it, so a broken file
/// fails the tests rather than a user's start.
pub fn bundled() -> &'static Catalog {
    &CATALOG
}

/// DanyWhere's local models and what was measured of them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Languages whose measurements stand in for a language nobody
    /// measured, in this order.
    pub stand_ins: Vec<String>,
    /// The models in the catalog's order: the setup and Storage list them
    /// in it, and the first is the one a blank or unknown stored id means.
    #[serde(rename = "model", default)]
    pub models: Vec<ModelEntry>,
    /// Models measured as a server runs them, which this computer never
    /// downloads: what was measured of them goes with them on a server's
    /// way (`post_process_place::own_model`), and no offer lists them.
    #[serde(rename = "server_model", default)]
    pub server_models: Vec<ServerModelEntry>,
    #[serde(rename = "measurement", default)]
    pub measurements: Vec<Measurement>,
}

/// A model a server runs under this id, measured there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerModelEntry {
    /// The id the server lists it by, which the setting
    /// `server_post_processing` stores.
    pub id: String,
    /// The model's own name.
    pub name: String,
}

/// A model file on Hugging Face, pinned to one revision and its checksum,
/// with what it needs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    /// What the settings store as the local provider's model.
    pub id: String,
    /// The model's own name, shown as it is in every language.
    pub name: String,
    /// Its family, for Sharplight's recommendation.
    pub family: String,
    pub repo: String,
    /// A commit, never a branch.
    pub revision: String,
    pub file: String,
    pub sha256: String,
    /// The file's size.
    pub download_bytes: u64,
    /// What it needs to run, context included.
    pub memory_bytes: u64,
    /// The rule before Sharplight judges a computer: offered from this much
    /// memory in all.
    pub min_memory_gib: u64,
    /// Offered only where Sharplight says it runs on the graphics
    /// ([`offer::fits`]); left out, false.
    #[serde(default)]
    pub gpu_only: bool,
}

impl ModelEntry {
    /// [`Self::min_memory_gib`] in bytes.
    pub fn min_memory_bytes(&self) -> u64 {
        self.min_memory_gib.saturating_mul(GIB)
    }
}

/// How a model did with one dictation language and one prompt language.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    /// The model's id.
    pub model: String,
    /// The language dictated in (a normalized code, see
    /// [`languages::normalize_language`]).
    pub dictation: String,
    /// The prompt's language.
    pub prompt: String,
    /// Share of spoken instructions followed, 0 to 1.
    pub instructions: f64,
    /// Share of dictations cleaned up without changing what was said, 0 to 1.
    pub cleanup: f64,
    /// Median time of one request on the measuring computer.
    pub seconds: f64,
    /// When, where and with what it was measured.
    pub source: String,
}

impl Catalog {
    /// The model `id`.
    pub fn model(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|model| model.id == id)
    }

    /// The model the local provider's stored id `id` stands for: the one it
    /// names (trimmed), or the catalog's first when `id` is `None`, blank or
    /// names no model of the catalog (as the app's `local_llm::catalog::
    /// chosen`).
    pub fn chosen(&self, id: Option<&str>) -> &ModelEntry {
        id.map(str::trim)
            .and_then(|id| self.model(id))
            .unwrap_or(&self.models[0])
    }

    /// What was measured of `model` with `dictation` and `prompt`.
    pub fn measurement(&self, model: &str, dictation: &str, prompt: &str) -> Option<&Measurement> {
        self.measurements.iter().find(|measurement| {
            measurement.model == model
                && measurement.dictation == dictation
                && measurement.prompt == prompt
        })
    }
}

/// Reads and checks a catalog. The error lists every problem, one per line.
pub fn parse(text: &str) -> Result<Catalog, String> {
    let catalog: Catalog = toml::from_str(text).map_err(|error| error.to_string())?;
    let problems = problems_of(&catalog);
    if problems.is_empty() {
        Ok(catalog)
    } else {
        Err(problems.join("\n"))
    }
}

/// Everything wrong with `catalog`.
fn problems_of(catalog: &Catalog) -> Vec<String> {
    let mut problems = Vec::new();
    if catalog.models.is_empty() {
        problems.push("no model".to_string());
    }
    let mut ids = HashSet::new();
    let mut files = HashSet::new();
    for model in &catalog.models {
        problems.extend(model_problems(model));
        if !ids.insert(model.id.as_str()) {
            problems.push(format!("model '{}' twice", model.id));
        }
        // The file name is the model's place in the models folder.
        if !files.insert(model.file.as_str()) {
            problems.push(format!("file '{}' twice", model.file));
        }
    }
    for model in &catalog.server_models {
        let id = &model.id;
        if id.trim().is_empty() || id.trim() != id {
            problems.push(format!("server model id '{id}' is blank or not trimmed"));
        }
        if model.name.trim().is_empty() {
            problems.push(format!("server model '{id}': no name"));
        }
        if !ids.insert(id.as_str()) {
            problems.push(format!("model '{id}' twice"));
        }
    }
    let mut pairs = HashSet::new();
    for measurement in &catalog.measurements {
        problems.extend(measurement_problems(catalog, measurement));
        let pair = (
            measurement.model.as_str(),
            measurement.dictation.as_str(),
            measurement.prompt.as_str(),
        );
        if !pairs.insert(pair) {
            problems.push(format!(
                "measurement of '{}' with dictation '{}' and prompt '{}' twice",
                pair.0, pair.1, pair.2
            ));
        }
    }
    let mut stand_ins = HashSet::new();
    for language in &catalog.stand_ins {
        if !is_normalized(language) {
            problems.push(format!("stand-in '{language}' is no normalized code"));
        }
        if !stand_ins.insert(language.as_str()) {
            problems.push(format!("stand-in '{language}' twice"));
        }
    }
    problems
}

fn model_problems(model: &ModelEntry) -> Vec<String> {
    let id = &model.id;
    let mut problems = Vec::new();
    if id.trim().is_empty() || id.trim() != id {
        problems.push(format!("model id '{id}' is blank or not trimmed"));
    }
    for (field, value) in [("name", &model.name), ("family", &model.family)] {
        if value.trim().is_empty() {
            problems.push(format!("model '{id}': no {field}"));
        }
    }
    if model
        .repo
        .split('/')
        .filter(|part| !part.is_empty())
        .count()
        != 2
    {
        problems.push(format!(
            "model '{id}': repo '{}' is no owner/name",
            model.repo
        ));
    }
    if !is_hex(&model.revision, 40) {
        problems.push(format!(
            "model '{id}': revision '{}' is no commit",
            model.revision
        ));
    }
    if !is_hex(&model.sha256, 64) {
        problems.push(format!(
            "model '{id}': sha256 '{}' is no checksum",
            model.sha256
        ));
    }
    if !model.file.ends_with(".gguf") || model.file.contains('/') {
        problems.push(format!(
            "model '{id}': file '{}' is no GGUF file",
            model.file
        ));
    }
    for (field, value) in [
        ("download_bytes", model.download_bytes),
        ("memory_bytes", model.memory_bytes),
        ("min_memory_gib", model.min_memory_gib),
    ] {
        if value == 0 {
            problems.push(format!("model '{id}': {field} is 0"));
        }
    }
    problems
}

fn measurement_problems(catalog: &Catalog, measurement: &Measurement) -> Vec<String> {
    let what = format!(
        "measurement of '{}' with dictation '{}' and prompt '{}'",
        measurement.model, measurement.dictation, measurement.prompt
    );
    let mut problems = Vec::new();
    let server_model = catalog
        .server_models
        .iter()
        .any(|model| model.id == measurement.model);
    if catalog.model(&measurement.model).is_none() && !server_model {
        problems.push(format!("{what}: no such model"));
    }
    for (field, code) in [
        ("dictation", &measurement.dictation),
        ("prompt", &measurement.prompt),
    ] {
        if !is_normalized(code) {
            problems.push(format!("{what}: {field} '{code}' is no normalized code"));
        }
    }
    for (field, value) in [
        ("instructions", measurement.instructions),
        ("cleanup", measurement.cleanup),
    ] {
        if !(0.0..=1.0).contains(&value) {
            problems.push(format!("{what}: {field} {value} is not between 0 and 1"));
        }
    }
    if !(measurement.seconds.is_finite() && measurement.seconds > 0.0) {
        problems.push(format!(
            "{what}: seconds {} is no time",
            measurement.seconds
        ));
    }
    if measurement.source.trim().is_empty() {
        problems.push(format!("{what}: no source"));
    }
    problems
}

/// Whether `code` is a language code as [`languages::normalize_language`]
/// writes it.
fn is_normalized(code: &str) -> bool {
    languages::normalize_language(code).as_deref() == Some(code)
}

fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small valid catalog; tests change one line of it.
    const VALID: &str = r#"
stand_ins = ["en"]

[[model]]
id = "test-a"
name = "Test A"
family = "test"
repo = "test/a-gguf"
revision = "0123456789abcdef0123456789abcdef01234567"
file = "test-a-q4_0.gguf"
sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
download_bytes = 5_000_000_000
memory_bytes = 6_000_000_000
min_memory_gib = 15

[[measurement]]
model = "test-a"
dictation = "de"
prompt = "en"
instructions = 0.75
cleanup = 1.0
seconds = 1.9
source = "a test"
"#;

    fn problems_with(from: &str, to: &str) -> String {
        assert!(VALID.contains(from), "{from} not in the test catalog");
        parse(&VALID.replacen(from, to, 1)).expect_err("refused")
    }

    #[test]
    fn the_test_catalog_is_valid() {
        let catalog = parse(VALID).expect("valid");
        assert_eq!(catalog.models.len(), 1);
        assert_eq!(catalog.models[0].min_memory_bytes(), 15 * GIB);
        assert_eq!(
            catalog
                .measurement("test-a", "de", "en")
                .map(|m| m.instructions),
            Some(0.75)
        );
        assert_eq!(catalog.measurement("test-a", "de", "de"), None);
    }

    /// The file compiled into DanyWhere loads and passes every check.
    #[test]
    fn the_bundled_catalog_is_valid() {
        let catalog = parse(BUNDLED).unwrap_or_else(|problems| panic!("{problems}"));
        assert_eq!(&catalog, bundled());
        assert!(!catalog.stand_ins.is_empty());
        assert_eq!(catalog.stand_ins[0], "en", "English stands in first");
    }

    /// The languages of the full series of 2026-12-04 (sidecar note
    /// `2026-12-04_2300_volle-reihe-modellangebot-ergebnis.md`).
    const MEASURED_LANGUAGES: [&str; 14] = [
        "en", "de", "es", "fr", "pl", "ru", "uk", "hu", "sl", "pt-BR", "ar", "he", "ja", "zh",
    ];

    /// Today's two models with the pins they were released with, and the
    /// numbers of the full series of 2026-12-04: 14 dictation languages, each
    /// with the factory prompt in English and, but for English, in the
    /// dictation language, 12 spoken instructions and 16 dictations to clean
    /// up each. Gemma 4 E2B and Ministral 3 3B were measured too, but are not
    /// offered (user, 2026-12-04 23:14), so their numbers aren't here.
    /// Gemma 4 26B-A4B as DanyWhere's Sharplight server runs it, measured
    /// there on 2026-12-12 in Spanish and Japanese (sidecar note
    /// `2026-12-12_2050_auftrag-weichen-nach-dem-rechnenden-modell.md`):
    /// a model of the server's, which no offer lists.
    #[test]
    fn the_bundled_catalog_has_the_server_s_model_with_its_numbers() {
        let catalog = bundled();
        assert_eq!(
            catalog
                .server_models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["gemma-4-26b-a4b"]
        );
        assert!(
            catalog.model("gemma-4-26b-a4b").is_none(),
            "never downloaded"
        );
        let share = |dictation, prompt| {
            let m = catalog
                .measurement("gemma-4-26b-a4b", dictation, prompt)
                .unwrap_or_else(|| panic!("{dictation}/{prompt}"));
            assert!(m.source.starts_with("server series 2026-12-12"));
            (m.instructions, m.cleanup)
        };
        assert_eq!(share("es", "en"), (0.8333, 0.875));
        assert_eq!(share("es", "es"), (0.9167, 1.0));
        assert_eq!(share("ja", "en"), (1.0, 0.75));
        assert_eq!(share("ja", "ja"), (0.9167, 0.9063));
        assert!(catalog.measurement("gemma-4-26b-a4b", "de", "de").is_none());
    }

    #[test]
    fn a_measurement_needs_a_model_of_either_kind() {
        let measured_by = |model: &str| {
            VALID.replacen(
                "model = \"test-a\"\ndictation",
                &format!("model = \"{model}\"\ndictation"),
                1,
            )
        };
        let problems = parse(&measured_by("big")).expect_err("refused");
        assert!(
            problems.contains(
                "measurement of 'big' with dictation 'de' and prompt 'en': no such model"
            ),
            "{problems}"
        );
        // A model a server runs, measured there.
        let server_model =
            |id: &str| format!("\n[[server_model]]\nid = \"{id}\"\nname = \"Big\"\n");
        let catalog = parse(&(measured_by("big") + &server_model("big"))).expect("valid");
        assert_eq!(
            catalog.measurement("big", "de", "en").map(|m| m.cleanup),
            Some(1.0)
        );
        assert!(catalog.model("big").is_none(), "no download");
        // An id is one model's, whichever kind.
        let problems = parse(&(VALID.to_string() + &server_model("test-a"))).expect_err("refused");
        assert!(problems.contains("model 'test-a' twice"), "{problems}");
        let problems = parse(&(VALID.to_string() + &server_model(" big"))).expect_err("refused");
        assert!(
            problems.contains("server model id ' big' is blank or not trimmed"),
            "{problems}"
        );
    }

    #[test]
    fn the_bundled_catalog_has_the_full_series_numbers() {
        let catalog = bundled();
        assert_eq!(
            catalog
                .models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["gemma-4-12b", "gemma-4-e4b", "gemma-4-26b-a4b-local"]
        );
        for model in ["gemma-4-12b", "gemma-4-e4b"] {
            for language in MEASURED_LANGUAGES {
                for prompt in ["en", language] {
                    let measured = catalog
                        .measurement(model, language, prompt)
                        .unwrap_or_else(|| panic!("{model} {language}/{prompt}"));
                    assert!(
                        measured.source.starts_with("full series 2026-12-04"),
                        "{model} {language}/{prompt}: one run, one judge for all numbers"
                    );
                }
            }
        }
        assert_eq!(
            catalog
                .measurements
                .iter()
                .filter(|measured| catalog.model(&measured.model).is_some())
                .count(),
            2 * (14 + 13)
        );
        let share = |model, dictation, prompt| {
            let m = catalog.measurement(model, dictation, prompt).unwrap();
            (m.instructions, m.cleanup)
        };
        // Spanish: 12B cleans up 16 of 16 with its own prompt, 10 with English.
        assert_eq!(share("gemma-4-12b", "es", "en"), (0.9167, 0.625));
        assert_eq!(share("gemma-4-12b", "es", "es"), (0.9167, 1.0));
        assert_eq!(share("gemma-4-12b", "sl", "sl"), (0.5833, 0.8125));
        assert_eq!(share("gemma-4-e4b", "pt-BR", "en"), (0.6667, 0.6875));
        assert_eq!(share("gemma-4-e4b", "ja", "ja"), (0.6667, 0.6875));
        // Requests that failed (HTTP 500) count neither way: 13 of 15
        // cleaned up, 6 of 7 instructions followed.
        assert_eq!(share("gemma-4-12b", "uk", "uk"), (0.9167, 0.8667));
        assert_eq!(share("gemma-4-12b", "ar", "en"), (0.8571, 0.75));
        let seconds = |model, dictation, prompt| {
            catalog
                .measurement(model, dictation, prompt)
                .unwrap()
                .seconds
        };
        assert_eq!(seconds("gemma-4-12b", "de", "en"), 2.4);
        assert_eq!(seconds("gemma-4-e4b", "zh", "zh"), 0.9);
        // Every request of Slovenian ran while another model was loaded:
        // the model's median over all its undisturbed requests stands in.
        assert_eq!(seconds("gemma-4-12b", "sl", "sl"), 2.5);
        assert_eq!(seconds("gemma-4-e4b", "sl", "sl"), 1.1);
        for model in &catalog.models {
            assert_eq!(model.min_memory_bytes(), 15 * GIB, "{}", model.id);
            assert!(model.memory_bytes > model.download_bytes, "{}", model.id);
        }
    }

    /// Gemma 4 26B-A4B on this computer (user, 2026-12-16): Google's QAT
    /// file of the same kind as the two others, pinned to the revision and
    /// checksum Hugging Face lists, last in the catalog's order so that a
    /// blank stored id still stands for Gemma 4 12B, for the graphics only,
    /// with an id of its own beside the server's `gemma-4-26b-a4b`, and
    /// without a measurement: the server's numbers aren't this computer's.
    #[test]
    fn the_bundled_catalog_has_gemma_4_26b_for_the_graphics_without_numbers() {
        let catalog = bundled();
        let large = catalog.model("gemma-4-26b-a4b-local").expect("listed");
        assert_eq!(large.name, "Gemma 4 26B-A4B");
        assert_eq!(large.repo, "google/gemma-4-26B-A4B-it-qat-q4_0-gguf");
        assert_eq!(large.revision, "d1c082be9cf3c8a514acf63b8761f4b41935842e");
        assert_eq!(large.file, "gemma-4-26B_q4_0-it.gguf");
        assert_eq!(
            large.sha256,
            "3eca3b8f6d7baf218a7dd6bba5fb59a56ee25fe2d567b6f5f589b4f697eca51d"
        );
        assert_eq!(large.download_bytes, 14_439_363_584);
        assert!(large.gpu_only);
        assert!(catalog.models.iter().filter(|m| m.gpu_only).count() == 1);
        assert_eq!(catalog.chosen(None).id, "gemma-4-12b");
        assert_eq!(
            catalog.models.last().map(|m| m.id.as_str()),
            Some(large.id.as_str())
        );
        assert!(catalog
            .measurements
            .iter()
            .all(|measured| measured.model != large.id));
        assert!(catalog
            .server_models
            .iter()
            .any(|model| model.id == "gemma-4-26b-a4b"));
    }

    #[test]
    fn gpu_only_is_false_unless_written() {
        let catalog = parse(VALID).expect("valid");
        assert!(!catalog.models[0].gpu_only);
        let catalog = parse(&VALID.replacen(
            "min_memory_gib = 15",
            "min_memory_gib = 15\ngpu_only = true",
            1,
        ))
        .expect("valid");
        assert!(catalog.models[0].gpu_only);
    }

    #[test]
    fn a_model_without_pins_is_refused() {
        let problems = problems_with(
            "revision = \"0123456789abcdef0123456789abcdef01234567\"",
            "revision = \"main\"",
        );
        assert!(problems.contains("'test-a'"), "{problems}");
        assert!(problems.contains("revision 'main'"), "{problems}");

        let problems = problems_with("sha256 = \"0123456789abcdef", "sha256 = \"");
        assert!(problems.contains("sha256"), "{problems}");

        let problems = problems_with("repo = \"test/a-gguf\"", "repo = \"\"");
        assert!(problems.contains("repo"), "{problems}");

        let problems = problems_with("file = \"test-a-q4_0.gguf\"", "file = \"test-a.bin\"");
        assert!(problems.contains("file 'test-a.bin'"), "{problems}");

        let problems = problems_with("download_bytes = 5_000_000_000", "download_bytes = 0");
        assert!(problems.contains("download_bytes"), "{problems}");

        // A pin left out altogether.
        let problems = problems_with(
            "sha256 = \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n",
            "",
        );
        assert!(problems.contains("sha256"), "{problems}");
    }

    #[test]
    fn ids_and_files_are_unique() {
        let second = VALID
            .split("[[measurement]]")
            .next()
            .unwrap()
            .split("[[model]]")
            .nth(1)
            .unwrap();
        let twice = format!("{VALID}\n[[model]]{second}");
        let problems = parse(&twice).expect_err("refused");
        assert!(problems.contains("model 'test-a' twice"), "{problems}");
        assert!(
            problems.contains("file 'test-a-q4_0.gguf' twice"),
            "{problems}"
        );

        let problems = problems_with("id = \"test-a\"", "id = \" test-a\"");
        assert!(problems.contains("not trimmed"), "{problems}");
    }

    #[test]
    fn a_measured_language_has_both_values_between_0_and_1() {
        let problems = problems_with("cleanup = 1.0", "cleanup = 1.2");
        assert!(problems.contains("cleanup 1.2"), "{problems}");

        let problems = problems_with("instructions = 0.75", "instructions = -0.1");
        assert!(problems.contains("instructions -0.1"), "{problems}");

        let problems = problems_with("instructions = 0.75", "instructions = nan");
        assert!(problems.contains("instructions NaN"), "{problems}");

        let problems = problems_with("cleanup = 1.0\n", "");
        assert!(problems.contains("cleanup"), "{problems}");

        let problems = problems_with("seconds = 1.9", "seconds = 0.0");
        assert!(problems.contains("seconds 0"), "{problems}");
    }

    #[test]
    fn a_measurement_names_a_known_model_and_normalized_languages() {
        let problems = problems_with("model = \"test-a\"", "model = \"llama-9\"");
        assert!(problems.contains("'llama-9'"), "{problems}");
        assert!(problems.contains("no such model"), "{problems}");

        let problems = problems_with("dictation = \"de\"", "dictation = \"de-AT\"");
        assert!(problems.contains("dictation 'de-AT'"), "{problems}");

        let problems = problems_with("prompt = \"en\"", "prompt = \"EN\"");
        assert!(problems.contains("prompt 'EN'"), "{problems}");

        let problems = problems_with("stand_ins = [\"en\"]", "stand_ins = [\"en\", \"zh-Hans\"]");
        assert!(problems.contains("stand-in 'zh-Hans'"), "{problems}");

        let measurement = VALID.split("[[measurement]]").nth(1).unwrap();
        let twice = format!("{VALID}\n[[measurement]]{measurement}");
        let problems = parse(&twice).expect_err("refused");
        assert!(problems.contains("twice"), "{problems}");
    }

    /// A misspelt field is an error, not a value silently left out.
    #[test]
    fn an_unknown_field_is_refused() {
        let problems = problems_with("cleanup = 1.0", "cleanup = 1.0\ncleanups = 1.0");
        assert!(problems.contains("cleanups"), "{problems}");
    }
}
