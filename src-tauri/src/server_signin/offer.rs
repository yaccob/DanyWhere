//! What a Sharplight server offers for signing in from the app: a small
//! JSON document its front serves under the sign-in base
//! (`https://api.danywhere.net/auth/v1/providers`; sidecar
//! `qa/out/2026-12-11_0131_auftrag-stufe-2-anmeldung-aus-der-app-bauen/
//! schnittstelle.md`, section 1), and each provider's OIDC discovery
//! document. The server names its providers and the app's client ids there,
//! so the app needs no new build when a client id comes or changes, and a
//! server that offers nothing (another one, or one without the document)
//! leaves the key field alone.

use serde::Deserialize;
use std::time::Duration;

use super::may_carry_tokens;

/// How long the offer and a discovery document may take.
pub const OFFER_LIMIT: Duration = Duration::from_secs(4);

/// The scopes a provider is asked for when the offer names none.
pub const DEFAULT_SCOPES: [&str; 4] = ["openid", "email", "profile", "offline_access"];

/// The sign-in base of a Sharplight server's base address: its last path
/// segment `v1` becomes `auth/v1` (`https://api.danywhere.net/v1` →
/// `https://api.danywhere.net/auth/v1`). `None` for an address that doesn't
/// end in `/v1` or can't carry a token.
pub fn sign_in_base(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/');
    let front = address.strip_suffix("/v1")?;
    let base = format!("{front}/auth/v1");
    // The front alone, without a path: it must still be an address.
    let parsed = reqwest::Url::parse(&base).ok()?;
    (parsed.host_str().is_some() && may_carry_tokens(&base)).then_some(base)
}

/// What the server offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Its providers, in its order.
    pub providers: Vec<OfferedProvider>,
    /// Where it exchanges a provider's ID token for its own token.
    pub exchange: String,
    /// Its console, where a person is unlocked.
    pub console: Option<String>,
}

/// A provider the server offers.
#[derive(Clone, PartialEq, Eq)]
pub struct OfferedProvider {
    /// Its id (`google`, `github`, …).
    pub id: String,
    /// Its name as the server writes it (`Google`).
    pub name: String,
    pub issuer: String,
    /// The app's client id there.
    pub client_id: String,
    /// The client's secret, where the provider asks for one; Google's
    /// desktop clients carry one that is no secret.
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    /// More parameters for the provider's page (`access_type=offline`).
    pub authorize_params: Vec<(String, String)>,
}

impl std::fmt::Debug for OfferedProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OfferedProvider")
            .field("id", &self.id)
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "<hidden>"),
            )
            .field("scopes", &self.scopes)
            .finish()
    }
}

impl Offer {
    /// The provider `id`.
    pub fn provider(&self, id: &str) -> Option<&OfferedProvider> {
        self.providers.iter().find(|provider| provider.id == id)
    }
}

/// The document as it comes; everything optional, so that a field the app
/// doesn't know or one that is missing only leaves a provider out.
#[derive(Deserialize)]
struct OfferDocument {
    #[serde(default)]
    providers: Vec<ProviderDocument>,
    exchange: Option<String>,
    console: Option<String>,
}

#[derive(Deserialize)]
struct ProviderDocument {
    id: Option<String>,
    name: Option<String>,
    issuer: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    scopes: Option<Vec<String>>,
    #[serde(default)]
    authorize_params: std::collections::BTreeMap<String, String>,
}

/// The server's offer for the sign-in base `base`, read from `body`: `None`
/// for a body that is no such document or offers nothing.
pub fn read_offer(base: &str, body: &[u8]) -> Option<Offer> {
    let document: OfferDocument = serde_json::from_slice(body).ok()?;
    let exchange = match document.exchange.map(|url| url.trim().to_string()) {
        Some(url) if !url.is_empty() => url,
        _ => format!("{base}/token"),
    };
    if !may_carry_tokens(&exchange) {
        log::warn!("The server's sign-in names an exchange that can't carry a token; no sign-in");
        return None;
    }
    let providers: Vec<OfferedProvider> = document
        .providers
        .into_iter()
        .filter_map(provider_of)
        .collect();
    if providers.is_empty() {
        return None;
    }
    let console = document
        .console
        .map(|url| url.trim().to_string())
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"));
    Some(Offer {
        providers,
        exchange,
        console,
    })
}

/// A provider of the document, when it has what a sign-in needs.
fn provider_of(document: ProviderDocument) -> Option<OfferedProvider> {
    let text = |value: Option<String>| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let id = text(document.id)?;
    let issuer = text(document.issuer)?;
    let client_id = text(document.client_id)?;
    if !may_carry_tokens(&issuer) {
        log::warn!("The server's sign-in names a provider '{id}' whose issuer can't carry a token; left out");
        return None;
    }
    let scopes = document
        .scopes
        .map(|scopes| {
            scopes
                .into_iter()
                .map(|scope| scope.trim().to_string())
                .filter(|scope| !scope.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|scopes| !scopes.is_empty())
        .unwrap_or_else(|| {
            DEFAULT_SCOPES
                .iter()
                .map(|scope| scope.to_string())
                .collect()
        });
    Some(OfferedProvider {
        name: text(document.name).unwrap_or_else(|| id.clone()),
        id,
        issuer,
        client_id,
        client_secret: text(document.client_secret),
        scopes,
        authorize_params: document.authorize_params.into_iter().collect(),
    })
}

/// Why the offer couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferError {
    /// The server didn't answer.
    Unreachable,
    /// It answered, but offers no sign-in.
    NoOffer,
}

/// Asks the server behind the sign-in base `base` for its offer.
pub async fn fetch_offer(http: &reqwest::Client, base: &str) -> Result<Offer, OfferError> {
    let response = http
        .get(format!("{base}/providers"))
        .timeout(OFFER_LIMIT)
        .send()
        .await
        .map_err(|_| OfferError::Unreachable)?;
    match response.status().as_u16() {
        200..=299 => {}
        502..=504 => return Err(OfferError::Unreachable),
        _ => return Err(OfferError::NoOffer),
    }
    let body = response
        .bytes()
        .await
        .map_err(|_| OfferError::Unreachable)?;
    read_offer(base, &body).ok_or(OfferError::NoOffer)
}

/// A provider's OIDC discovery, as far as the app needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
}

#[derive(Deserialize)]
struct DiscoveryDocument {
    issuer: Option<String>,
    authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    revocation_endpoint: Option<String>,
}

/// The discovery document of `issuer`, read from `body`: `None` when it
/// names another issuer, lacks an endpoint or names one that can't carry a
/// token.
pub fn read_discovery(issuer: &str, body: &[u8]) -> Option<Discovery> {
    let document: DiscoveryDocument = serde_json::from_slice(body).ok()?;
    // OIDC Discovery 1.0, section 4.3: exactly the issuer asked.
    if document.issuer.as_deref() != Some(issuer) {
        return None;
    }
    let authorization_endpoint = document
        .authorization_endpoint
        .filter(|url| may_carry_tokens(url))?;
    let token_endpoint = document
        .token_endpoint
        .filter(|url| may_carry_tokens(url))?;
    let revocation_endpoint = document
        .revocation_endpoint
        .filter(|url| may_carry_tokens(url));
    Some(Discovery {
        authorization_endpoint,
        token_endpoint,
        revocation_endpoint,
    })
}

/// Where `issuer`'s discovery document is.
pub fn discovery_url(issuer: &str) -> String {
    format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    )
}

/// Asks `issuer` for its discovery document; `None` when it doesn't answer
/// or answers with none.
pub async fn fetch_discovery(http: &reqwest::Client, issuer: &str) -> Option<Discovery> {
    let response = http
        .get(discovery_url(issuer))
        .timeout(OFFER_LIMIT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.bytes().await.ok()?;
    read_discovery(issuer, &body)
}

#[cfg(test)]
mod tests {
    use super::super::fake::Fake;
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    const BASE: &str = "https://api.danywhere.net/auth/v1";

    fn document() -> serde_json::Value {
        json!({
            "providers": [
                {
                    "id": "google", "name": "Google",
                    "issuer": "https://accounts.google.com",
                    "client_id": "desktop.apps.googleusercontent.com",
                    "client_secret": "GOCSPX-not-a-secret",
                    "scopes": ["openid", "email", "profile"],
                    "authorize_params": {"access_type": "offline", "prompt": "consent"},
                    "logo": "unknown fields are read over"
                },
                {
                    "id": "github", "name": "GitHub",
                    "issuer": "https://login.danywhere.net",
                    "client_id": "danywhere-app",
                    "authorize_params": {"connector_id": "github"}
                },
                {"id": "broken", "name": "No client", "issuer": "https://idp.example"}
            ],
            "exchange": "https://api.danywhere.net/auth/v1/token",
            "console": "https://account.danywhere.net"
        })
    }

    #[test]
    fn the_sign_in_base_is_the_v1_address_with_auth_before_it() {
        assert_eq!(
            sign_in_base("https://api.danywhere.net/v1").as_deref(),
            Some(BASE)
        );
        assert_eq!(
            sign_in_base("  https://api.danywhere.net/v1/ ").as_deref(),
            Some(BASE)
        );
        assert_eq!(
            sign_in_base("https://host.example/s/acme/team/v1").as_deref(),
            Some("https://host.example/s/acme/team/auth/v1")
        );
        assert_eq!(
            sign_in_base("http://127.0.0.1:18600/v1").as_deref(),
            Some("http://127.0.0.1:18600/auth/v1")
        );
        // No `/v1` at the end, nothing, or plain HTTP to another computer.
        assert_eq!(sign_in_base("https://api.danywhere.net/v2"), None);
        assert_eq!(sign_in_base("https://api.danywhere.net"), None);
        assert_eq!(sign_in_base(""), None);
        assert_eq!(sign_in_base("http://server.example/v1"), None);
    }

    #[test]
    fn the_offer_names_its_providers_in_order_and_leaves_out_what_is_incomplete() {
        let offer = read_offer(BASE, document().to_string().as_bytes()).unwrap();
        let ids: Vec<&str> = offer.providers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["google", "github"]);
        let google = offer.provider("google").unwrap();
        assert_eq!(google.client_secret.as_deref(), Some("GOCSPX-not-a-secret"));
        assert_eq!(google.scopes, ["openid", "email", "profile"]);
        assert_eq!(
            google.authorize_params,
            vec![
                ("access_type".to_string(), "offline".to_string()),
                ("prompt".to_string(), "consent".to_string())
            ]
        );
        let github = offer.provider("github").unwrap();
        assert_eq!(github.client_secret, None);
        assert_eq!(github.scopes, DEFAULT_SCOPES);
        assert_eq!(offer.exchange, "https://api.danywhere.net/auth/v1/token");
        assert_eq!(
            offer.console.as_deref(),
            Some("https://account.danywhere.net")
        );
        assert!(!format!("{offer:?}").contains("GOCSPX"));
    }

    #[test]
    fn an_offer_without_exchange_exchanges_under_its_base_and_a_bad_one_offers_nothing() {
        let mut bare = document();
        bare.as_object_mut().unwrap().remove("exchange");
        bare.as_object_mut().unwrap().remove("console");
        let offer = read_offer(BASE, bare.to_string().as_bytes()).unwrap();
        assert_eq!(offer.exchange, format!("{BASE}/token"));
        assert_eq!(offer.console, None);

        // An exchange that can't carry a token is none; no providers is
        // no offer; a page is no offer.
        let mut plain = document();
        plain["exchange"] = json!("http://api.danywhere.net/auth/v1/token");
        assert_eq!(read_offer(BASE, plain.to_string().as_bytes()), None);
        assert_eq!(read_offer(BASE, br#"{"providers":[]}"#), None);
        assert_eq!(read_offer(BASE, b"<html>a page</html>"), None);
        // A provider whose issuer is plain HTTP elsewhere is left out.
        let mut insecure = document();
        insecure["providers"][0]["issuer"] = json!("http://accounts.google.com");
        let offer = read_offer(BASE, insecure.to_string().as_bytes()).unwrap();
        assert_eq!(offer.providers.len(), 1);
    }

    #[test]
    fn a_discovery_document_must_name_its_issuer_and_endpoints_that_carry_tokens() {
        let issuer = "https://accounts.google.com";
        let good = json!({
            "issuer": issuer,
            "authorization_endpoint": "https://accounts.google.com/o/oauth2/v2/auth",
            "token_endpoint": "https://oauth2.googleapis.com/token",
            "revocation_endpoint": "https://oauth2.googleapis.com/revoke"
        });
        let read = read_discovery(issuer, good.to_string().as_bytes()).unwrap();
        assert_eq!(read.token_endpoint, "https://oauth2.googleapis.com/token");
        assert_eq!(
            read.revocation_endpoint.as_deref(),
            Some("https://oauth2.googleapis.com/revoke")
        );
        // Dex names no revocation endpoint.
        let mut dex = good.clone();
        dex.as_object_mut().unwrap().remove("revocation_endpoint");
        assert_eq!(
            read_discovery(issuer, dex.to_string().as_bytes())
                .unwrap()
                .revocation_endpoint,
            None
        );
        let mut other = good.clone();
        other["issuer"] = json!("https://evil.example");
        assert_eq!(read_discovery(issuer, other.to_string().as_bytes()), None);
        let mut plain = good.clone();
        plain["token_endpoint"] = json!("http://oauth2.googleapis.com/token");
        assert_eq!(read_discovery(issuer, plain.to_string().as_bytes()), None);
        let mut missing = good;
        missing
            .as_object_mut()
            .unwrap()
            .remove("authorization_endpoint");
        assert_eq!(read_discovery(issuer, missing.to_string().as_bytes()), None);
        assert_eq!(
            discovery_url("https://login.danywhere.net/"),
            "https://login.danywhere.net/.well-known/openid-configuration"
        );
    }

    #[tokio::test]
    async fn the_offer_and_a_discovery_are_asked_of_the_server_and_the_provider() {
        let answers = document();
        let fake = Fake::start(Arc::new(move |seen| match seen.path.as_str() {
            "/auth/v1/providers" => ("200 OK".to_string(), answers.to_string()),
            _ => ("404 Not Found".to_string(), "{}".to_string()),
        }))
        .await;
        let http = reqwest::Client::new();
        let base = format!("{}/auth/v1", fake.base);
        let offer = fetch_offer(&http, &base).await.unwrap();
        assert_eq!(offer.providers.len(), 2);
        assert_eq!(fake.seen_at("/auth/v1/providers")[0].method, "GET");

        // A server without the document offers nothing; one that isn't there
        // isn't reached.
        let none = Fake::start(Arc::new(|_| ("404 Not Found".into(), "{}".into()))).await;
        assert_eq!(
            fetch_offer(&http, &format!("{}/auth/v1", none.base)).await,
            Err(OfferError::NoOffer)
        );
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}/auth/v1", free.local_addr().unwrap());
        drop(free);
        assert_eq!(
            fetch_offer(&http, &gone).await,
            Err(OfferError::Unreachable)
        );

        let issuer = fake.base.clone();
        let provider = Fake::start(Arc::new(move |seen| {
            if seen.path == "/.well-known/openid-configuration" {
                (
                    "200 OK".to_string(),
                    json!({
                        "issuer": issuer,
                        "authorization_endpoint": format!("{issuer}/auth"),
                        "token_endpoint": format!("{issuer}/token")
                    })
                    .to_string(),
                )
            } else {
                ("404 Not Found".to_string(), "{}".to_string())
            }
        }))
        .await;
        // The fake answers for the issuer it was told, which is the first
        // fake's address: asked at its own, the discovery names another.
        assert_eq!(fetch_discovery(&http, &provider.base).await, None);
    }
}
