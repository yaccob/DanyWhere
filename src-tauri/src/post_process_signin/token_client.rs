//! DanyWhere: the HTTP clients for the sign-in's requests that carry a code
//! or a token.

use std::time::Duration;

/// The client for requests that carry a code or a token: no redirects, so a
/// 307/308 can't send them to another address.
pub(crate) fn token_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| format!("Failed to build the sign-in HTTP client: {error}"))
}

/// [`token_client`] with `timeout` for connecting and for each request,
/// for what happens on the side: OpenRouter's tier asked again
/// (`openrouter_tier`), the revocation when signing out of ChatGPT.
pub(super) fn short_token_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(timeout)
        .timeout(timeout)
        .build()
        .map_err(|error| format!("Failed to build the sign-in HTTP client: {error}"))
}

#[cfg(test)]
mod tests;
