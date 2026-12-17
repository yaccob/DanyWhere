//! DanyWhere: signing in to a Sharplight server from the app (sidecar note
//! `2026-12-11_0105_auftrag-stufe-2-anmeldung-aus-der-app-planen`, way A;
//! the user's 210 b, 211 a and 212 a of 2026-12-11). The person signs in at
//! the identity provider the server names (Google directly, GitHub through
//! the server's Dex), in the browser, with PKCE and a loopback callback; the
//! provider's ID token is then exchanged at the server for a token of its
//! own (`slt_…`, a quarter of an hour), which the link to the server sends
//! in the key's place (`danywhere_transcription::sharplight_client::
//! BearerSource`). The provider's refresh token keeps the sign-in alive in
//! the app's sign-in file (`post_process_signin::vault`), so the person signs
//! in once, not every quarter of an hour.
//!
//! - [`offer`]: what the server offers (its document under the sign-in
//!   base, `…/auth/v1/providers`) and each provider's OIDC discovery;
//! - [`provider`]: the provider's side (the browser's page, a code redeemed,
//!   tokens renewed and revoked, the ID token's claims read);
//! - [`exchange`]: the server's side (the ID token exchanged for its own);
//! - [`session`]: the sign-in as each request uses it (renewed one at a
//!   time, before it is due);
//! - [`commands`]: the sign-in as the app runs it (one at a time, the state
//!   the page Server shows, signing out, the pasted key).
//!
//! Nothing here is platform code: the browser opens through the app's
//! opener, the callback comes to `http://localhost:<port>/` on every system.

pub mod app;
pub mod commands;
pub mod exchange;
#[cfg(test)]
pub(crate) mod fake;
pub mod offer;
pub mod provider;
pub mod session;

/// What tells the sign-in the time, in seconds since the Unix epoch: the
/// system's clock in the app ([`system_clock`]), one the test sets in tests,
/// so that a token runs out when the test says and not when the machine has
/// taken long enough.
pub type Clock = std::sync::Arc<dyn Fn() -> i64 + Send + Sync>;

/// The system's clock, as the app's sign-in reads the time.
pub fn system_clock() -> Clock {
    std::sync::Arc::new(unix_now)
}

/// Seconds since this clock was made, on the system's monotonic clock:
/// how long the sign-in has held a token, whatever the computer's clock is
/// set to meanwhile.
pub fn monotonic_clock() -> Clock {
    let start = std::time::Instant::now();
    std::sync::Arc::new(move || start.elapsed().as_secs() as i64)
}

/// Now, in seconds since the Unix epoch.
pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// The client for requests that carry a code or a token: no redirects, so a
/// 307/308 can't send them to another address.
pub(crate) fn token_client(timeout: std::time::Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(timeout.min(std::time::Duration::from_secs(10)))
        .timeout(timeout)
        .build()
        .map_err(|error| format!("Cannot build the sign-in's HTTP client: {error}"))
}

/// Whether `url` may carry a code or a token: HTTPS, or HTTP to this
/// computer only (a test server, a tunnel to a server).
pub(crate) fn may_carry_tokens(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or_default();
    match parsed.scheme() {
        "https" => !host.is_empty(),
        "http" => {
            host == "localhost"
                || host
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_this_computer_may_carry_a_token() {
        assert!(may_carry_tokens(
            "https://accounts.google.com/o/oauth2/v2/auth"
        ));
        assert!(may_carry_tokens("http://127.0.0.1:18600/auth/v1/token"));
        assert!(may_carry_tokens("http://localhost:5556/dex/token"));
        assert!(may_carry_tokens("http://[::1]:8080/token"));
        assert!(!may_carry_tokens("http://login.danywhere.net/token"));
        assert!(!may_carry_tokens("http://192.168.1.20/token"));
        assert!(!may_carry_tokens("ftp://example.com/token"));
        assert!(!may_carry_tokens("not an address"));
    }
}
