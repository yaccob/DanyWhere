//! DanyWhere: what a loaded speech model can do, in DanyWhere's own words
//! ([`Capabilities`]). The catalog knows it of its own models, and a model
//! file of the person's own says it in its header.

/// What a loaded speech model can do, as the transcription reads it: which
/// languages it writes, and whether it translates, streams and detects the
/// language spoken.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// The languages the model writes, by the codes the model names them.
    pub languages: Vec<String>,
    /// It translates into English.
    pub supports_translate: bool,
    /// It decodes a recording while it runs (its own stream).
    pub supports_streaming: bool,
    /// It finds the language spoken itself.
    pub supports_language_detect: bool,
}
