//! The request for what is new before an update: `release-notes.json` of
//! the newest release (`danywhere_core::update_notes::NOTES_URL`), as the
//! core's port `NotesSource`.
//!
//! It takes the way the app's other requests take (`http_route`: the
//! system's proxy), and says nothing about the computer: no cookie (this
//! crate's reqwest keeps none), no parameter, no `Referer`, and a
//! `User-Agent` of the app's name alone, without version, system or
//! language. GitHub redirects the address to its download host; a redirect
//! anywhere the core's `redirect_allowed` doesn't name (github.com and the
//! hosts under githubusercontent.com, over https on its own port), or with a
//! user in the address, is refused. A 404 is a release without notes
//! (`NotesFailure::Missing`). The answer is read up to
//! `MAX_BYTES` after any compression is undone, whatever length it
//! announces, within `TIME_LIMIT` for the whole request.
//!
//! The log says why a request failed, never what came back.

use std::time::Duration;

use danywhere_core::update_notes::{
    self, NotesFailure, NotesSource, MAX_BYTES, NOTES_URL, TIME_LIMIT, USER_AGENT,
};
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::{Attempt, Policy};

use crate::client::report_reqwest_error;

/// How many redirects a request follows: GitHub takes two.
const MAX_REDIRECTS: usize = 5;

/// How long a connection may take to open; the whole request has
/// `TIME_LIMIT`.
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// One request for the notes: where, where it may be redirected to, and
/// how long it may take.
#[derive(Debug, Clone)]
pub struct NotesRequest {
    url: String,
    redirects: Redirects,
    time_limit: Duration,
}

/// Where a request may be redirected to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Redirects {
    /// GitHub's rule, `update_notes::redirect_allowed`.
    GitHub,
    /// These hosts, with the scheme the request began with: a test's server.
    To(Vec<String>),
}

impl NotesRequest {
    /// The newest release's notes at GitHub.
    pub fn github() -> Self {
        Self {
            url: NOTES_URL.to_string(),
            redirects: Redirects::GitHub,
            time_limit: TIME_LIMIT,
        }
    }

    /// The notes at `url`, redirected only to `hosts`, within `time_limit`;
    /// tests point it at a server of their own.
    pub fn to(url: &str, hosts: &[&str], time_limit: Duration) -> Self {
        Self {
            url: url.to_string(),
            redirects: Redirects::To(hosts.iter().map(|host| host.to_string()).collect()),
            time_limit,
        }
    }

    fn client(&self) -> Result<reqwest::Client, NotesFailure> {
        let request = self.clone();
        crate::http_route::builder_for(&self.url)
            .user_agent(USER_AGENT)
            .referer(false)
            .redirect(Policy::custom(move |attempt| request.follow(attempt)))
            .connect_timeout(CONNECT_LIMIT)
            .timeout(self.time_limit)
            .build()
            .map_err(|error| {
                report_reqwest_error("Release notes: no HTTP client", &error);
                NotesFailure::Unreachable
            })
    }
}

impl NotesRequest {
    /// Whether a redirect from `from` to `to` is followed: never with a user
    /// in the address; else by GitHub's rule, or, for a test's server, to a
    /// host named with the scheme the request began with.
    pub(crate) fn may_follow(&self, from: &reqwest::Url, to: &reqwest::Url) -> bool {
        if !to.username().is_empty() || to.password().is_some() {
            return false;
        }
        let Some(host) = to.host_str() else {
            return false;
        };
        match &self.redirects {
            Redirects::GitHub => update_notes::redirect_allowed(to.scheme(), host, to.port()),
            Redirects::To(hosts) => {
                from.scheme() == to.scheme()
                    && hosts.iter().any(|named| named.eq_ignore_ascii_case(host))
            }
        }
    }

    /// Follows a redirect [`Self::may_follow`] allows, at most
    /// [`MAX_REDIRECTS`] times.
    fn follow(&self, attempt: Attempt<'_>) -> reqwest::redirect::Action {
        let allowed = attempt
            .previous()
            .first()
            .is_some_and(|first| self.may_follow(first, attempt.url()));
        if !allowed {
            attempt.error("a redirect away from the release's hosts")
        } else if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    }
}

/// A failed transfer: not reached, whatever broke (reqwest calls a body
/// cut off a decode error as well).
fn failure_of(context: &str, error: &reqwest::Error) -> NotesFailure {
    report_reqwest_error(context, error);
    NotesFailure::Unreachable
}

impl NotesSource for NotesRequest {
    async fn fetch(&self) -> Result<Vec<u8>, NotesFailure> {
        let client = self.client()?;
        let mut response = client
            .get(&self.url)
            .send()
            .await
            .map_err(|error| failure_of("Release notes: not reached", &error))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            log::warn!("Release notes: the release has none (status 404)");
            return Err(NotesFailure::Missing);
        }
        if !status.is_success() {
            log::warn!("Release notes: not reached (status {})", status.as_u16());
            return Err(NotesFailure::Unreachable);
        }
        let page = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(update_notes::is_page_type);
        if page {
            log::warn!("Release notes: a page answered in the file's place");
            return Err(NotesFailure::Unreachable);
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BYTES as u64)
        {
            log::warn!("Release notes: the answer announces more than {MAX_BYTES} bytes");
            return Err(NotesFailure::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| failure_of("Release notes: the answer broke off", &error))?
        {
            if body.len() + chunk.len() > MAX_BYTES {
                log::warn!("Release notes: the answer holds more than {MAX_BYTES} bytes");
                return Err(NotesFailure::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests;
