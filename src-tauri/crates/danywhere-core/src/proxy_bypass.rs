//! DanyWhere: which hosts a request reaches past any proxy.
//!
//! A request to this computer or to the local network (the local model's
//! helper, Ollama on `localhost`, a model server on another computer at
//! home) goes straight there: a proxy, usually a company's, can't reach a
//! loopback or private address of the user's network, and one that could
//! would read a dictation that was meant to stay inside it. Every other
//! request takes the way the system prescribes, its proxy included.
//!
//! The host is judged as the URL writes it; no name is looked up. A lookup
//! would cost time before every request, and what a name resolves to here
//! can differ from what it resolves to behind the proxy (split DNS), so a
//! name of the company's that points at a private address may be reachable
//! only through the proxy. And a public name that resolves to a private
//! address would steer a request past a proxy the user didn't choose to
//! bypass. Who runs a server in the local network under such a name can
//! write its address, a `.local` name or a name without a dot instead, or
//! list the name among the system's proxy exceptions.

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
    /// `192.168/16`), a link-local one (`169.254/16`, `fe80::/10`), an IPv6
    /// unique local address (`fc00::/7`), a `.local` name or a name without
    /// a dot.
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
    } else if address.is_private() || address.is_link_local() {
        Reach::LocalNetwork
    } else {
        Reach::Elsewhere
    }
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
    } else if !name.is_empty() && (!name.contains('.') || name.ends_with(".local")) {
        Reach::LocalNetwork
    } else {
        Reach::Elsewhere
    }
}

/// Whether a request to `host` goes straight there, past any proxy: one to
/// this computer or to the local network.
pub fn bypasses_proxy(host: Host<'_>) -> bool {
    reach_of(host) != Reach::Elsewhere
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
            ip("100.64.0.1"),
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
            Host::Name("127.0.0.1.example.com"),
            Host::Name("provider.example.invalid"),
        ] {
            assert_eq!(reach_of(host), Reach::Elsewhere, "{host:?}");
        }
    }

    #[test]
    fn only_requests_elsewhere_take_a_proxy() {
        assert!(bypasses_proxy(ip("127.0.0.1")));
        assert!(bypasses_proxy(ip("192.168.1.10")));
        assert!(bypasses_proxy(Host::Name("nas.local")));
        assert!(bypasses_proxy(Host::Name("ollama")));
        assert!(!bypasses_proxy(Host::Name("api.openai.com")));
        assert!(!bypasses_proxy(ip("8.8.8.8")));
    }
}
