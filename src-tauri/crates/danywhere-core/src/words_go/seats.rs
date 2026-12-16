//! DanyWhere: where the company that gets a dictation's text sits, for the
//! sentences that name it ("OpenAI, USA"; user, 2026-12-16). Kept by hand
//! beside the providers' list (`settings::default_post_process_providers`):
//! a provider added there and not here has no country, and the sentence
//! names it without one.
//!
//! Two kinds of place, told apart on purpose:
//!
//! - **A provider's** is the seat of the company behind it (its group's
//!   parent where a subsidiary signs the contract in some regions), not
//!   where its computers stand: that is what a person can look up and what
//!   the provider's terms name.
//! - **DanyWhere's own service's** is where its server stands
//!   ([`SERVICE_COUNTRY`]), since DanyWhere runs that server itself. It
//!   holds for `api.danywhere.net` alone; any other server, one's own or
//!   somebody else's, has no country, since DanyWhere doesn't know it.
//!
//! The countries are ISO 3166-1 alpha-2 codes; the window says them in its
//! language (`Intl.DisplayNames`).

use serde::{Deserialize, Serialize};
use specta::Type;

/// Where the server of DanyWhere's own service stands (user, 2026-12-16,
/// on the card "DanyWhere sagt überall richtig, wohin Sprache und Text
/// gehen"). A move of the server changes this line alone.
pub const SERVICE_COUNTRY: Option<&str> = Some("DE");

/// What is known of where a provider's company sits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Seat {
    /// Its company sits in this country (ISO 3166-1 alpha-2).
    Country { code: String },
    /// It passes the text on to other providers, which one it chooses:
    /// no single country can be said.
    PassesOn,
    /// Where the text is processed depends on the region the account or
    /// the address chose.
    ByRegion,
    /// Nothing is known.
    Unknown,
}

/// The seat of the provider `provider_id`'s company.
///
/// Each entry with its source and the day it was looked up:
///
/// - `openai`, `chatgpt`: OpenAI, San Francisco, USA; customers in the
///   EEA, Switzerland and the UK contract with OpenAI Ireland Ltd.
///   <https://openai.com/policies/services-agreement>, 2026-12-16.
/// - `anthropic`: Anthropic, PBC, San Francisco, USA; customers in the EEA,
///   Switzerland and the UK contract with Anthropic Ireland, Limited.
///   <https://www.anthropic.com/legal/commercial-terms>, 2026-12-16.
/// - `gemini`: Google LLC, Mountain View, USA.
///   <https://ai.google.dev/gemini-api/terms>, 2026-12-16.
/// - `groq`: Groq, Inc., California, USA; customers in the EEA and
///   Switzerland contract with Groq UK Limited.
///   <https://console.groq.com/docs/legal/services-agreement>, 2026-12-16.
/// - `cerebras`: Cerebras Systems Inc., Sunnyvale, USA.
///   <https://www.cerebras.ai/privacy>, 2026-12-16.
/// - `ollama_cloud`: Ollama, Inc., USA.
///   <https://ollama.com/terms>, 2026-12-16.
/// - `zai`: JINGSHENG HENGXING TECHNOLOGY PTE. LTD, Singapore, the party to
///   Z.ai's terms (its group, Zhipu, sits in Beijing).
///   <https://docs.z.ai/legal-agreement/terms-of-use> and
///   <https://docs.z.ai/legal-agreement/privacy-policy>, 2026-12-16.
/// - `openrouter`: passes a request on to one of many providers.
///   <https://openrouter.ai/docs/features/provider-routing>, 2026-12-16.
/// - `huggingface`: Hugging Face's own router (`router.huggingface.co`, "a
///   unified proxy layer") passes a request on to one of its partner
///   providers (Cerebras, Fireworks, Together AI, Novita, …); the page says
///   "Routing is powered by OpenRouter". Hugging Face, Inc. is a Delaware
///   corporation, which says nothing of the partner that gets the text.
///   <https://huggingface.co/docs/inference-providers/index> and
///   <https://huggingface.co/terms-of-service>, both read again 2026-12-16.
/// - `bedrock_mantle`: AWS processes a request in the region its address
///   names. <https://docs.aws.amazon.com/bedrock/latest/userguide/bedrock-regions.html>,
///   2026-12-16.
pub fn seat_of(provider_id: &str) -> Seat {
    let country = |code: &str| Seat::Country {
        code: code.to_string(),
    };
    match provider_id {
        "openai" | "chatgpt" | "anthropic" | "gemini" | "groq" | "cerebras" | "ollama_cloud" => {
            country("US")
        }
        "zai" => country("SG"),
        "openrouter" | "huggingface" => Seat::PassesOn,
        "bedrock_mantle" => Seat::ByRegion,
        _ => Seat::Unknown,
    }
}
