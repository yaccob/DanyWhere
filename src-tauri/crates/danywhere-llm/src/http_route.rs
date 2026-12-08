//! DanyWhere: which way an HTTP request takes. A request to this computer
//! or to the local network (the local model's helper, a server of the
//! user's own on `localhost` or on another computer at home) goes straight
//! there and never through a proxy, whatever the system's settings or the
//! environment say: a proxy, usually a company's, can't reach this
//! computer's loopback address or the user's own network, and one that
//! could would read a dictation that was meant to stay inside it. Every
//! other request takes the way the system prescribes, its proxy included,
//! as before; only the hosts the system's proxy settings exempt (on macOS
//! "Bypass proxy settings for these hosts and domains", which reqwest
//! doesn't read) go past it as well. Which hosts go straight there decides
//! `danywhere_core::proxy_bypass`; this module reads the host from the URL
//! with reqwest's own parser, so it judges the host reqwest connects to.
//!
//! Who reads the system's exempt hosts is handed over from outside
//! ([`set_system_exceptions`]): this crate names no platform, and the
//! program `danywhere-server`, which has none to ask, runs without them.

use danywhere_core::proxy_bypass::{self, Host, ProxyExceptions, Reach};
use std::sync::OnceLock;

/// The way a request takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Straight to the address, past any proxy.
    Direct,
    /// As the system and the environment prescribe.
    System,
}

/// Calls `judge` with the host of `url`, or gives `None` when `url` isn't an
/// `http` or `https` address with a host. A user name before an `@`, a path
/// or a fragment never passes for the host.
fn with_host<R>(url: &str, judge: impl FnOnce(Host<'_>) -> R) -> Option<R> {
    let url = reqwest::Url::parse(url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    // An IPv6 host comes in brackets: `[::1]`.
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    Some(match unbracketed.parse::<std::net::IpAddr>() {
        Ok(address) => judge(Host::Ip(address)),
        Err(_) => judge(Host::Name(host)),
    })
}

/// Where the host of `url` lies (`proxy_bypass::reach_of`), or `None` when
/// `url` isn't an `http` or `https` address with a host.
pub fn reach_of_url(url: &str) -> Option<Reach> {
    with_host(url, proxy_bypass::reach_of)
}

/// The way a request to `url` takes: [`Route::Direct`] for an address on
/// this computer or in the local network, or for a host the system's proxy
/// settings exempt (`proxy_bypass::bypasses_proxy`), [`Route::System`] for
/// anything else.
pub fn route_for(url: &str) -> Route {
    route_with(url, system_exceptions())
}

/// [`route_for`] with the system's proxy exceptions given.
fn route_with(url: &str, exceptions: &ProxyExceptions) -> Route {
    match with_host(url, |host| proxy_bypass::bypasses_proxy(host, exceptions)) {
        Some(true) => Route::Direct,
        Some(false) | None => Route::System,
    }
}

/// The system's proxy exceptions of one process: read once, when the first
/// request is routed, from the source handed over before then. reqwest reads
/// the proxy itself once too, when the shared client is built, so a change
/// in the settings takes effect at the program's next start.
struct SystemExceptions {
    /// Who reads them; none in a program that has no platform to ask.
    source: OnceLock<fn() -> Vec<String>>,
    read: OnceLock<ProxyExceptions>,
}

impl SystemExceptions {
    const fn new() -> Self {
        Self {
            source: OnceLock::new(),
            read: OnceLock::new(),
        }
    }

    /// Takes `source` as the one to read from, unless another was taken or
    /// the exceptions were read already; says whether it was taken.
    fn set_source(&self, source: fn() -> Vec<String>) -> bool {
        self.read.get().is_none() && self.source.set(source).is_ok()
    }

    /// The exceptions: the source's, or none without a source.
    fn get(&self) -> &ProxyExceptions {
        self.read.get_or_init(|| {
            self.source
                .get()
                .map(|source| ProxyExceptions::parse(&source()))
                .unwrap_or_default()
        })
    }
}

/// This process's exceptions ([`set_system_exceptions`]).
static SYSTEM_EXCEPTIONS: SystemExceptions = SystemExceptions::new();

/// Hands over who reads the hosts the system's proxy settings exempt (on
/// macOS the list "Bypass proxy settings for these hosts and domains"), once,
/// at the program's start and before its first request. This crate asks no
/// platform itself: the app hands over the platform adapter's reading
/// (`danywhere_platform::system_proxy`). A program that hands nothing over
/// has no exceptions of the system, as `danywhere-server`; an address on
/// this computer or in the local network goes straight there all the same.
pub fn set_system_exceptions(read: fn() -> Vec<String>) {
    if !SYSTEM_EXCEPTIONS.set_source(read) {
        log::warn!(
            "The system's proxy exceptions were handed over twice, or after the first request; keeping what was there"
        );
    }
}

/// The system's proxy exceptions, read once ([`SystemExceptions`]).
fn system_exceptions() -> &'static ProxyExceptions {
    SYSTEM_EXCEPTIONS.get()
}

/// A client builder for requests to `url`, on the way [`route_for`] names.
pub fn builder_for(url: &str) -> reqwest::ClientBuilder {
    match route_for(url) {
        Route::Direct => reqwest::Client::builder().no_proxy(),
        Route::System => reqwest::Client::builder(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_on_this_computer_is_asked_directly() {
        for url in [
            // What the app stores for its own model (`local_llm::BASE_URL`).
            danywhere_core::settings::LOCAL_MODEL_BASE_URL,
            "http://127.0.0.1:54321/v1",
            "http://127.0.0.1:54321/v1/chat/completions",
            "http://127.8.9.10/",
            "http://localhost:11434/v1",
            "http://LOCALHOST:1234/v1/",
            "https://localhost/v1",
            "http://[::1]:8080/v1",
        ] {
            assert_eq!(route_for(url), Route::Direct, "{url}");
            assert_eq!(reach_of_url(url), Some(Reach::ThisComputer), "{url}");
        }
    }

    #[test]
    fn an_address_in_the_local_network_is_asked_directly() {
        for url in [
            "http://192.168.1.10:11434/v1",
            "http://192.168.178.20:1234/v1/chat/completions",
            "http://10.0.0.1:1234/v1",
            // WHATWG's short form of 10.0.0.1, as reqwest reads it.
            "http://10.1:1234/v1",
            "http://172.16.5.4/v1",
            "https://172.31.255.254/v1",
            "http://169.254.10.20:8080/v1",
            "http://[fe80::1]:11434/v1",
            "http://[fd12:3456:789a::1]:11434/v1",
            "http://nas.local:11434/v1",
            "http://Studio-Mac.local./v1",
            "http://ollama:11434/v1",
            "http://gpu-box/v1",
            "http://100.101.102.103:11434/v1",
            "http://[::ffff:100.101.102.103]:11434/v1",
            "http://ollama.home.arpa:11434/v1",
            "  http://192.168.1.10:11434/v1  ",
        ] {
            assert_eq!(route_for(url), Route::Direct, "{url}");
            assert_eq!(reach_of_url(url), Some(Reach::LocalNetwork), "{url}");
        }
    }

    #[test]
    fn a_host_the_system_s_settings_exempt_is_asked_directly() {
        let exceptions = ProxyExceptions::parse(&["*.corp.example.com", "203.0.113.0/24"]);
        for url in [
            "https://llm.corp.example.com/v1",
            "http://203.0.113.5:8080/v1",
            "http://192.168.1.10:11434/v1",
            "http://localhost:11434/v1",
        ] {
            assert_eq!(route_with(url, &exceptions), Route::Direct, "{url}");
        }
        for url in [
            "https://api.openai.com/v1",
            "https://corp.example.com/v1",
            "http://198.51.100.5/v1",
            "http://llm.corp.example.com@example.com/v1",
            "ftp://llm.corp.example.com/",
        ] {
            assert_eq!(route_with(url, &exceptions), Route::System, "{url}");
        }
    }

    #[test]
    fn any_other_address_takes_the_system_s_way() {
        for url in [
            "https://api.openai.com/v1",
            "https://openrouter.ai/api/v1",
            "http://203.0.113.5:11434/v1",
            "http://172.32.0.1/v1",
            "http://100.63.255.255/v1",
            "http://100.128.0.1/v1",
            "http://nas.local.example.com/v1",
            "http://nas.home.arpa.example.com/v1",
            // A name that may point at a private address is not looked up.
            "http://ollama.home.example.com:11434/v1",
            "http://localhost.example.com/v1",
            "http://127.0.0.1.example.com/v1",
            "http://example.com/127.0.0.1",
            // The host is example.com; what stands before the `@` is a
            // user name.
            "http://127.0.0.1@example.com/v1",
            "http://localhost:80@example.com/v1",
            "http://example.com/#@127.0.0.1/",
            "http://192.168.1.10@example.com/v1",
            "http://nas.local@example.com/v1",
            "http://example.com/192.168.1.10",
            "ftp://127.0.0.1/",
            "ftp://192.168.1.10/",
            "not a url",
            "",
        ] {
            assert_eq!(route_for(url), Route::System, "{url}");
        }
    }

    // ---- The system's exceptions come from outside ---------------------------

    fn a_company_s_list() -> Vec<String> {
        vec!["*.corp.example.com".to_string()]
    }

    #[test]
    fn without_a_source_the_system_exempts_no_host() {
        let system = SystemExceptions::new();
        assert_eq!(system.get(), &ProxyExceptions::default());
        assert_eq!(
            route_with("https://llm.corp.example.com/v1", system.get()),
            Route::System
        );
        // This computer and the local network need no list.
        assert_eq!(
            route_with("http://127.0.0.1:8080/v1", system.get()),
            Route::Direct
        );
        assert_eq!(
            route_with("http://192.168.1.10:11434/v1", system.get()),
            Route::Direct
        );
    }

    #[test]
    fn a_source_handed_over_before_the_first_request_names_the_exempt_hosts_and_is_asked_once() {
        static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn counted() -> Vec<String> {
            ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            a_company_s_list()
        }
        let system = SystemExceptions::new();
        assert!(system.set_source(counted), "the source is taken");
        assert_eq!(
            route_with("https://llm.corp.example.com/v1", system.get()),
            Route::Direct
        );
        assert_eq!(
            route_with("https://api.openai.com/v1", system.get()),
            Route::System
        );
        assert_eq!(ASKED.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_second_source_or_one_after_the_first_request_is_not_taken() {
        fn another_list() -> Vec<String> {
            vec!["*.other.example.com".to_string()]
        }
        let system = SystemExceptions::new();
        assert!(system.set_source(a_company_s_list));
        assert!(!system.set_source(another_list), "the first one stays");
        assert_eq!(
            route_with("https://llm.other.example.com/v1", system.get()),
            Route::System
        );
        assert_eq!(
            route_with("https://llm.corp.example.com/v1", system.get()),
            Route::Direct
        );

        // Read without a source: one that comes later changes nothing.
        let late = SystemExceptions::new();
        assert_eq!(late.get(), &ProxyExceptions::default());
        assert!(!late.set_source(a_company_s_list), "too late");
        assert_eq!(
            route_with("https://llm.corp.example.com/v1", late.get()),
            Route::System
        );
    }
}
