//! DanyWhere's model offer: which catalog models the app lists, in what order,
//! and where their files come from.
//!
//! `catalog/catalog.json` stays a verbatim copy of Handy's model package so
//! upstream syncs stay simple. This module narrows it to models that are
//! practical for dictation on a laptop and serves them from DanyWhere's own
//! mirror (GitHub releases of `yaccob/DanyWhere-models`), which also works on
//! networks that block Hugging Face. Hugging Face remains the fallback.
//!
//! The offer itself is data: `model_selection.toml`, compiled in.

use once_cell::sync::Lazy;
use serde::Deserialize;

#[derive(Deserialize)]
struct Selection {
    /// Release downloads of the mirror repository.
    mirror: String,
    /// DanyWhere's own server, laid out like the mirror; tried before it.
    own_server: String,
    /// Offered models, best first.
    offered: Vec<Offered>,
    /// The spoken-language identifier the speech helper runs.
    #[serde(default)]
    language_identifier: Option<LanguageIdentifier>,
}

/// The spoken-language identifier the speech helper `danywhere-live-host`
/// runs on Sharplight for Auto: SpeechBrain's VoxLingua107 ECAPA-TDNN as its
/// folder of files, each fetched and checked like an offered model's file.
/// Not in `catalog/catalog.json`, whose detector is a GGUF that only
/// transcribe.cpp reads.
#[derive(Deserialize)]
pub struct LanguageIdentifier {
    /// Its name on the mirror: the release `{id}-{first 12 characters of
    /// the revision}` holds its files.
    pub id: String,
    /// The Hugging Face repository the files come from.
    pub repository: String,
    /// The repository's commit the files are pinned to.
    pub revision: String,
    /// Every file of the folder, each with its pinned size and SHA-256.
    pub files: Vec<IdentifierFile>,
}

/// One file of [`LanguageIdentifier`]'s folder.
#[derive(Deserialize)]
pub struct IdentifierFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl LanguageIdentifier {
    /// The folder's name among the models: its release tag on the mirror.
    pub fn folder_name(&self) -> String {
        release_tag(&self.id, &self.revision)
    }

    /// Where `file` is fetched from before Hugging Face, in the order of
    /// [`mirror_urls`].
    pub fn mirror_urls(&self, file: &IdentifierFile) -> Vec<String> {
        mirror_urls(&self.id, &self.revision, &file.name)
    }

    /// The files' sizes together.
    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// The spoken-language identifier the speech helper runs, if the offer
/// names one.
pub fn language_identifier() -> Option<&'static LanguageIdentifier> {
    SELECTION.language_identifier.as_ref()
}

/// One offered catalog model.
#[derive(Deserialize)]
pub struct Offered {
    pub id: String,
    /// A general favourite (the onboarding's pick depends on the languages).
    pub recommended: bool,
}

static SELECTION: Lazy<Selection> = Lazy::new(|| {
    toml::from_str(include_str!("model_selection.toml"))
        .expect("bundled model_selection.toml is valid")
});

/// The offered models, best first.
pub fn offered() -> &'static [Offered] {
    &SELECTION.offered
}

/// Whether DanyWhere offers the catalog model `id`.
pub fn is_offered(id: &str) -> bool {
    offered().iter().any(|o| o.id == id)
}

/// `(rank, recommended)` of an offered model; rank 1 is the best.
pub fn rank(id: &str) -> Option<(u32, bool)> {
    offered()
        .iter()
        .position(|o| o.id == id)
        .map(|i| (i as u32 + 1, offered()[i].recommended))
}

/// Mirror URL of a model file. Each model revision is its own release
/// (`{id}-{first 12 chars of the revision}`), so a new revision never
/// replaces the bytes an older DanyWhere build expects.
pub fn mirror_url(id: &str, revision: &str, filename: &str) -> String {
    url_under(&SELECTION.mirror, id, revision, filename)
}

/// Where a file of the catalog model `id` is fetched from before Hugging
/// Face, in order: DanyWhere's own server, then the mirror. Both lay the
/// files out alike.
pub fn mirror_urls(id: &str, revision: &str, filename: &str) -> Vec<String> {
    vec![
        own_server_url(id, revision, filename),
        mirror_url(id, revision, filename),
    ]
}

/// URL of a file of the model `id` on DanyWhere's own server, laid out like
/// the mirror. For files the mirror can't hold, such as the local
/// post-processing models.
pub fn own_server_url(id: &str, revision: &str, filename: &str) -> String {
    url_under(&SELECTION.own_server, id, revision, filename)
}

fn url_under(base: &str, id: &str, revision: &str, filename: &str) -> String {
    format!(
        "{}/{}/{filename}",
        base.trim_end_matches('/'),
        release_tag(id, revision)
    )
}

/// Base URL of DanyWhere's own server's model files.
#[cfg(test)]
pub fn own_server() -> &'static str {
    &SELECTION.own_server
}

/// Base URL of the mirror's release downloads.
#[cfg(test)]
pub fn mirror_releases() -> &'static str {
    &SELECTION.mirror
}

/// Release tag holding a model's files (see [`mirror_url`]).
fn release_tag(id: &str, revision: &str) -> String {
    format!("{id}-{}", &revision[..revision.len().min(12)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str, length: usize) -> bool {
        text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// The four files Sharplight's SpeechBrain importer reads from the
    /// folder (`SpeechBrainLanguageIdImporter`), at the revision and with
    /// the checksums Sharplight's verified catalog names for
    /// `voxlingua107-ecapa`.
    #[test]
    fn the_language_identifier_is_speechbrains_folder_at_its_pin() {
        let identifier = language_identifier().expect("the offer names an identifier");
        assert_eq!(identifier.id, "voxlingua107-ecapa");
        assert_eq!(
            identifier.repository,
            "speechbrain/lang-id-voxlingua107-ecapa"
        );
        assert_eq!(
            identifier.revision,
            "0253049ae131d6a4be1c4f0d8b0ff483a0f8c8e9"
        );
        let names: Vec<&str> = identifier.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "hyperparams.yaml",
                "embedding_model.ckpt",
                "classifier.ckpt",
                "label_encoder.txt"
            ]
        );
        for file in &identifier.files {
            assert!(hex(&file.sha256, 64), "{}: {}", file.name, file.sha256);
            assert!(file.size > 0, "{}", file.name);
        }
        let encoder = &identifier.files[1];
        assert_eq!(encoder.size, 84_474_355);
        assert_eq!(
            encoder.sha256,
            "ab750d5c06d713477045fa798fab5d33e959dbc0dfe4de510a9a47844c79a19a"
        );
        assert_eq!(identifier.size_bytes(), 85_240_633);
    }

    /// Like every model file: DanyWhere's own server first, then the
    /// mirror, each under the release of the identifier's revision.
    #[test]
    fn the_language_identifiers_files_come_from_danywhere_net_first() {
        let identifier = language_identifier().expect("the offer names an identifier");
        assert_eq!(identifier.folder_name(), "voxlingua107-ecapa-0253049ae131");
        let urls = identifier.mirror_urls(&identifier.files[2]);
        assert_eq!(
            urls,
            [
                "https://danywhere.net/models/voxlingua107-ecapa-0253049ae131/classifier.ckpt",
                "https://github.com/yaccob/DanyWhere-models/releases/download/\
                 voxlingua107-ecapa-0253049ae131/classifier.ckpt"
            ]
        );
    }
}
