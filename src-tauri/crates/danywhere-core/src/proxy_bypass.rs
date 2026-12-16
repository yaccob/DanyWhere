//! DanyWhere: which hosts a request reaches past any proxy.
//!
//! A request to this computer or to the local network (the local model's
//! helper, Ollama on `localhost`, a model server on another computer at
//! home or in the user's tailnet) goes straight there: a proxy, usually a
//! company's, can't reach a loopback or private address of the user's
//! network, and one that could
//! would read a dictation that was meant to stay inside it. So does a
//! request to a host the system's own proxy settings exempt (macOS: "Bypass
//! proxy settings for these hosts and domains", [`ProxyExceptions`]). Every
//! other request takes the way the system prescribes, its proxy included.
//!
//! The host is judged as the URL writes it; no name is looked up. A lookup
//! would cost time before every request, and what a name resolves to here
//! can differ from what it resolves to behind the proxy (split DNS), so a
//! name of the company's that points at a private address may be reachable
//! only through the proxy. And a public name that resolves to a private
//! address would steer a request past a proxy the user didn't choose to
//! bypass. Who runs a server in the local network under such a name can
//! write its address, a `.local` or `.home.arpa` name or a name without a
//! dot instead, or list the name among the system's proxy exceptions.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// A request's host as its URL writes it, before any name lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host<'a> {
    Ip(IpAddr),
    /// A domain name, as the URL parser normalised it (lower case).
    Name(&'a str),
}

/// Where a host lies, judged by how it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// This computer: a loopback address (`127.0.0.0/8`, `::1`) or
    /// `localhost`.
    ThisComputer,
    /// The local network: a private IPv4 address (`10/8`, `172.16/12`,
    /// `192.168/16`), a link-local one (`169.254/16`, `fe80::/10`), a shared
    /// one (`100.64/10`, Tailscale's), an IPv6 unique local address
    /// (`fc00::/7`), a `.local` or `.home.arpa` name or a name without a dot.
    LocalNetwork,
    /// Anywhere else.
    Elsewhere,
}

/// Where `host` lies; see [`Reach`].
pub fn reach_of(host: Host<'_>) -> Reach {
    match host {
        Host::Ip(address) => reach_of_address(address),
        Host::Name(name) => reach_of_name(name),
    }
}

fn reach_of_address(address: IpAddr) -> Reach {
    // `::ffff:192.168.1.10` is the IPv4 address in IPv6's writing.
    match address.to_canonical() {
        IpAddr::V4(address) => reach_of_v4(address),
        IpAddr::V6(address) => reach_of_v6(address),
    }
}

fn reach_of_v4(address: Ipv4Addr) -> Reach {
    if address.is_loopback() {
        Reach::ThisComputer
    } else if address.is_private() || address.is_link_local() || is_shared(address) {
        Reach::LocalNetwork
    } else {
        Reach::Elsewhere
    }
}

/// Whether `address` lies in `100.64.0.0/10`, the shared address space
/// (RFC 6598) Tailscale gives the computers of a tailnet and carriers use
/// behind their NAT; never a public server's address.
fn is_shared(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && second & 0xc0 == 64
}

fn reach_of_v6(address: Ipv6Addr) -> Reach {
    let first = address.segments()[0];
    if address.is_loopback() {
        Reach::ThisComputer
    } else if first & 0xffc0 == 0xfe80 || first & 0xfe00 == 0xfc00 {
        // Link-local `fe80::/10`, unique local `fc00::/7`.
        Reach::LocalNetwork
    } else {
        Reach::Elsewhere
    }
}

fn reach_of_name(name: &str) -> Reach {
    // `nas.local.` is the same name as `nas.local`.
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" {
        Reach::ThisComputer
    } else if !name.is_empty()
        && (!name.contains('.')
            || name.ends_with(".local")
            || name == "home.arpa"
            || name.ends_with(".home.arpa"))
    {
        Reach::LocalNetwork
    } else {
        Reach::Elsewhere
    }
}

/// Calls `judge` with the host of `url`, or gives `None` where `url` isn't
/// an `http` or `https` address with a host. The one reading of an address
/// for every question about where it lies (the providers' client,
/// `danywhere_llm::http_route`; whom the sentences name, `words_go`; the
/// window's badge, `src/lib/providerLocation.ts`, held to the same table of
/// cases, `address_reach_cases.json`): a URL parser as WHATWG writes it
/// (the `url` crate, which reqwest connects by), so a scheme in capitals,
/// a user name and password before an `@`, a path or a fragment are read as
/// the request reads them, and never pass for the host.
pub fn with_url_host<R>(url: &str, judge: impl FnOnce(Host<'_>) -> R) -> Option<R> {
    let url = url::Url::parse(url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    // An IPv6 host comes in brackets: `[::1]`.
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    Some(match unbracketed.parse::<IpAddr>() {
        Ok(address) => judge(Host::Ip(address)),
        Err(_) => judge(Host::Name(host)),
    })
}

/// Where the host of `url` lies ([`reach_of`]); `None` where `url` can't be
/// read as an `http` or `https` address with a host.
pub fn reach_of_url(url: &str) -> Option<Reach> {
    with_url_host(url, reach_of)
}

/// The host of `url` as the parser reads it (lower case, without a final
/// dot, an IPv6 address in brackets), with where it lies; `None` where
/// `url` can't be read ([`with_url_host`]).
pub fn host_and_reach_of_url(url: &str) -> Option<(String, Reach)> {
    with_url_host(url, |host| {
        let shown = match host {
            Host::Ip(IpAddr::V6(address)) => format!("[{address}]"),
            Host::Ip(address) => address.to_string(),
            Host::Name(name) => name.trim_end_matches('.').to_string(),
        };
        (shown, reach_of(host))
    })
}

/// The hosts the system's proxy settings exempt from the proxy, as written
/// there: on macOS the list "Bypass proxy settings for these hosts and
/// domains" (`*.local`, `169.254/16` from the factory). An entry is
///
/// - `*`: every host;
/// - an address or a network: `203.0.113.7`, `10.20.0.0/16`, `fd00::/8`,
///   also shortened as macOS writes it (`169.254/16`);
/// - a pattern with `*`: `*.corp.example.com`, `192.168.1.*`, matched
///   against the whole host as the URL writes it;
/// - a domain, with or without a leading dot: the name itself and every
///   name under it.
///
/// An entry that is none of these (a port, a scheme) never matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProxyExceptions(Vec<Exception>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Exception {
    Every,
    Network(IpAddr, u8),
    Pattern(String),
    Domain(String),
}

impl ProxyExceptions {
    /// The exceptions in `entries`, as the system lists them.
    pub fn parse<S: AsRef<str>>(entries: &[S]) -> Self {
        Self(
            entries
                .iter()
                .filter_map(|entry| Exception::parse(entry.as_ref()))
                .collect(),
        )
    }

    /// Whether one of the exceptions names `host`.
    pub fn matches(&self, host: Host<'_>) -> bool {
        let host = match host {
            Host::Ip(address) => Judged::Ip(address.to_canonical()),
            Host::Name(name) => Judged::Name(name.trim_end_matches('.').to_ascii_lowercase()),
        };
        self.0.iter().any(|exception| exception.matches(&host))
    }
}

/// A host ready to be matched: an address in its canonical form, a name in
/// lower case without a trailing dot.
enum Judged {
    Ip(IpAddr),
    Name(String),
}

impl Exception {
    fn parse(entry: &str) -> Option<Self> {
        let entry = entry.trim().trim_end_matches('.').to_ascii_lowercase();
        if entry.is_empty() {
            return None;
        }
        if entry == "*" {
            return Some(Self::Every);
        }
        if let Some((address, bits)) = entry.split_once('/') {
            return network(address, bits);
        }
        let unbracketed = entry.trim_start_matches('[').trim_end_matches(']');
        if let Ok(address) = unbracketed.parse::<IpAddr>() {
            let address = address.to_canonical();
            let bits = if address.is_ipv4() { 32 } else { 128 };
            return Some(Self::Network(address, bits));
        }
        if entry.contains(':') {
            // A port or a scheme: no host is written so.
            return None;
        }
        if entry.contains('*') {
            return Some(Self::Pattern(entry));
        }
        let domain = entry.trim_start_matches('.');
        (!domain.is_empty()).then(|| Self::Domain(domain.to_string()))
    }

    fn matches(&self, host: &Judged) -> bool {
        match (self, host) {
            (Self::Every, _) => true,
            (Self::Network(network, bits), Judged::Ip(address)) => {
                in_network(*address, *network, *bits)
            }
            (Self::Pattern(pattern), Judged::Ip(address)) => {
                wildcard_match(pattern, &address.to_string())
            }
            (Self::Pattern(pattern), Judged::Name(name)) => wildcard_match(pattern, name),
            (Self::Domain(domain), Judged::Name(name)) => {
                name == domain
                    || name
                        .strip_suffix(domain.as_str())
                        .is_some_and(|rest| rest.ends_with('.'))
            }
            (Self::Network(..), Judged::Name(_)) | (Self::Domain(_), Judged::Ip(_)) => false,
        }
    }
}

/// A network written `address/bits`; macOS shortens an IPv4 address to its
/// leading parts (`169.254/16` is `169.254.0.0/16`).
fn network(address: &str, bits: &str) -> Option<Exception> {
    let bits: u8 = bits.parse().ok()?;
    let address = match address.parse::<IpAddr>() {
        Ok(address) => address.to_canonical(),
        Err(_) => {
            let parts: Vec<&str> = address.split('.').collect();
            if parts.is_empty() || parts.len() > 4 {
                return None;
            }
            let mut octets = [0_u8; 4];
            for (octet, part) in octets.iter_mut().zip(parts) {
                *octet = part.parse().ok()?;
            }
            IpAddr::V4(Ipv4Addr::from(octets))
        }
    };
    let longest = if address.is_ipv4() { 32 } else { 128 };
    (bits <= longest).then_some(Exception::Network(address, bits))
}

/// Whether `address` lies in `network/bits`; an address of the other family
/// never does.
fn in_network(address: IpAddr, network: IpAddr, bits: u8) -> bool {
    match (address, network) {
        (IpAddr::V4(address), IpAddr::V4(network)) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0);
            u32::from(address) & mask == u32::from(network) & mask
        }
        (IpAddr::V6(address), IpAddr::V6(network)) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(bits)).unwrap_or(0);
            u128::from(address) & mask == u128::from(network) & mask
        }
        _ => false,
    }
}

/// Whether `text` matches `pattern` as a whole, `*` standing for any run
/// of characters, dots included.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let middle_and_last: Vec<&str> = parts.collect();
    let Some((last, middle)) = middle_and_last.split_last() else {
        // No `*`: the whole text must have been the prefix.
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// Whether a request to `host` goes straight there, past any proxy: one to
/// this computer or to the local network, or one to a host the system's
/// proxy settings exempt.
pub fn bypasses_proxy(host: Host<'_>, exceptions: &ProxyExceptions) -> bool {
    reach_of(host) != Reach::Elsewhere || exceptions.matches(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> Host<'static> {
        Host::Ip(text.parse().expect("an IP address"))
    }

    #[test]
    fn loopback_addresses_and_localhost_are_this_computer() {
        for host in [
            ip("127.0.0.1"),
            ip("127.8.9.10"),
            ip("::1"),
            ip("::ffff:127.0.0.1"),
            Host::Name("localhost"),
            Host::Name("LOCALHOST"),
            Host::Name("localhost."),
        ] {
            assert_eq!(reach_of(host), Reach::ThisComputer, "{host:?}");
        }
    }

    #[test]
    fn private_and_link_local_addresses_are_the_local_network() {
        for host in [
            ip("10.0.0.1"),
            ip("10.255.255.254"),
            ip("172.16.0.1"),
            ip("172.31.255.254"),
            ip("192.168.0.1"),
            ip("192.168.178.20"),
            ip("169.254.0.1"),
            ip("169.254.255.254"),
            ip("fe80::1"),
            ip("febf::1"),
            ip("fc00::1"),
            ip("fd12:3456:789a::1"),
            ip("::ffff:192.168.1.10"),
        ] {
            assert_eq!(reach_of(host), Reach::LocalNetwork, "{host:?}");
        }
    }

    #[test]
    fn shared_addresses_and_home_arpa_names_are_the_local_network() {
        for host in [
            // `100.64/10`: Tailscale's addresses, a carrier's shared ones.
            ip("100.64.0.1"),
            ip("100.100.100.100"),
            ip("100.101.102.103"),
            ip("100.127.255.254"),
            ip("::ffff:100.101.102.103"),
            // `.home.arpa`: the home network's own domain (RFC 8375).
            Host::Name("home.arpa"),
            Host::Name("nas.home.arpa"),
            Host::Name("NAS.Home.Arpa"),
            Host::Name("ollama.home.arpa."),
            Host::Name("gpu.lab.home.arpa"),
        ] {
            assert_eq!(reach_of(host), Reach::LocalNetwork, "{host:?}");
        }
    }

    #[test]
    fn local_names_and_names_without_a_dot_are_the_local_network() {
        for host in [
            Host::Name("nas.local"),
            Host::Name("NAS.LOCAL"),
            Host::Name("ollama.local."),
            Host::Name("living-room.mac.local"),
            Host::Name("local"),
            Host::Name("ollama"),
            Host::Name("gpu-box"),
            Host::Name("gpu-box."),
        ] {
            assert_eq!(reach_of(host), Reach::LocalNetwork, "{host:?}");
        }
    }

    #[test]
    fn every_other_host_is_elsewhere() {
        for host in [
            ip("8.8.8.8"),
            ip("203.0.113.5"),
            ip("172.15.255.255"),
            ip("172.32.0.1"),
            ip("192.169.0.1"),
            ip("11.0.0.1"),
            ip("169.253.0.1"),
            ip("100.63.255.255"),
            ip("100.128.0.1"),
            ip("0.0.0.0"),
            ip("2001:db8::1"),
            ip("fec0::1"),
            ip("fe00::1"),
            ip("::"),
            ip("::ffff:8.8.8.8"),
            Host::Name("api.openai.com"),
            Host::Name("openrouter.ai"),
            Host::Name("localhost.example.com"),
            Host::Name("local.example.com"),
            Host::Name("nas.local.example.com"),
            Host::Name("example.localdomain"),
            Host::Name("myhome.arpa"),
            Host::Name("home.arpa.example.com"),
            Host::Name("nas.home.arpa.example.com"),
            Host::Name("127.0.0.1.example.com"),
            Host::Name("provider.example.invalid"),
        ] {
            assert_eq!(reach_of(host), Reach::Elsewhere, "{host:?}");
        }
    }

    #[test]
    fn only_requests_elsewhere_take_a_proxy() {
        let none = ProxyExceptions::default();
        assert!(bypasses_proxy(ip("127.0.0.1"), &none));
        assert!(bypasses_proxy(ip("192.168.1.10"), &none));
        assert!(bypasses_proxy(Host::Name("nas.local"), &none));
        assert!(bypasses_proxy(Host::Name("ollama"), &none));
        assert!(bypasses_proxy(ip("100.101.102.103"), &none));
        assert!(bypasses_proxy(Host::Name("nas.home.arpa"), &none));
        assert!(!bypasses_proxy(Host::Name("api.openai.com"), &none));
        assert!(!bypasses_proxy(ip("8.8.8.8"), &none));
    }

    /// A list as a company might set it, the factory's two entries first.
    fn company_list() -> ProxyExceptions {
        ProxyExceptions::parse(&[
            "*.local",
            "169.254/16",
            "*.corp.example.com",
            "intranet.example.org",
            ".example.net",
            "10.20.0.0/16",
            "172.20/16",
            "192.168.1.*",
            "203.0.113.7",
            "2001:db8:42::/48",
            "LLM-Gateway.Example.COM",
            "  spaced.example.com  ",
            "gateway.example.edu.",
        ])
    }

    #[test]
    fn the_system_s_exceptions_name_hosts_and_networks() {
        let list = company_list();
        for host in [
            Host::Name("nas.local"),
            ip("169.254.3.4"),
            Host::Name("gpu.corp.example.com"),
            Host::Name("a.b.corp.example.com"),
            Host::Name("intranet.example.org"),
            Host::Name("wiki.intranet.example.org"),
            Host::Name("example.net"),
            Host::Name("x.example.net"),
            ip("10.20.0.1"),
            ip("10.20.255.254"),
            ip("172.20.9.9"),
            ip("192.168.1.20"),
            ip("203.0.113.7"),
            ip("::ffff:203.0.113.7"),
            ip("2001:db8:42:1::5"),
            Host::Name("llm-gateway.example.com"),
            Host::Name("spaced.example.com"),
            Host::Name("gateway.example.edu"),
            Host::Name("gateway.example.edu."),
        ] {
            assert!(list.matches(host), "{host:?}");
        }
        for host in [
            Host::Name("corp.example.com"),
            Host::Name("corp.example.com.evil.example"),
            Host::Name("notintranet.example.org"),
            Host::Name("example.org"),
            Host::Name("example.network"),
            Host::Name("api.openai.com"),
            Host::Name("local"),
            ip("10.21.0.1"),
            ip("172.21.0.1"),
            ip("192.168.2.20"),
            ip("203.0.113.8"),
            ip("2001:db8:43::1"),
            Host::Name("llm-gateway.example.com.evil.example"),
        ] {
            assert!(!list.matches(host), "{host:?}");
        }
    }

    #[test]
    fn a_star_exempts_every_host_and_an_empty_list_none() {
        let every = ProxyExceptions::parse(&["*"]);
        assert!(every.matches(Host::Name("api.openai.com")));
        assert!(every.matches(ip("8.8.8.8")));
        let none = ProxyExceptions::parse::<&str>(&[]);
        assert!(!none.matches(Host::Name("api.openai.com")));
        assert!(!none.matches(ip("10.20.0.1")));
    }

    #[test]
    fn entries_that_are_no_host_never_match() {
        let list = ProxyExceptions::parse(&[
            "",
            "   ",
            "300.1/8",
            "10.0.0.0/40",
            "fd00::/129",
            "a/b",
            "/16",
            "example.com:8080",
            "http://example.com",
        ]);
        for host in [
            Host::Name("example.com"),
            Host::Name("api.openai.com"),
            ip("10.0.0.1"),
            ip("8.8.8.8"),
        ] {
            assert!(!list.matches(host), "{host:?}");
        }
    }

    #[test]
    fn a_host_the_system_exempts_takes_no_proxy() {
        let list = company_list();
        assert!(bypasses_proxy(Host::Name("gpu.corp.example.com"), &list));
        assert!(bypasses_proxy(ip("203.0.113.7"), &list));
        assert!(!bypasses_proxy(Host::Name("api.openai.com"), &list));
        assert!(!bypasses_proxy(ip("203.0.113.8"), &list));
    }
}

#[cfg(test)]
mod address_reach_cases {
    use super::*;

    /// The table the window's test reads too (`src/lib/providerLocation.test.ts`).
    #[test]
    fn address_reach_cases() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("address_reach_cases.json")).expect("the table");
        let cases = table["cases"].as_array().expect("cases");
        let mut failed = Vec::new();
        for case in cases {
            let url = case["url"].as_str().expect("url");
            let expected = match (case["host"].as_str(), case["reach"].as_str()) {
                (Some(host), Some(reach)) => Some((host.to_string(), reach.to_string())),
                _ => None,
            };
            let actual = host_and_reach_of_url(url).map(|(host, reach)| {
                let reach = match reach {
                    Reach::ThisComputer => "this_computer",
                    Reach::LocalNetwork => "local_network",
                    Reach::Elsewhere => "elsewhere",
                };
                (host, reach.to_string())
            });
            if actual != expected {
                failed.push(format!("{url:?}: expected {expected:?}, actual {actual:?}"));
            }
        }
        assert!(
            failed.is_empty(),
            "{} of {} cases failed:\n{}",
            failed.len(),
            cases.len(),
            failed.join("\n")
        );
    }
}
