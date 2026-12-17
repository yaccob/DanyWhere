//! DanyWhere: an address on this computer where nobody listens, for the
//! tests of every crate (`test-support`): a request there fails at once,
//! as one to a server that is gone.
//!
//! A port taken and given back again is no such address. Tests run side by
//! side, and a test that starts a server of its own a moment later may get
//! that very port from the system; the request meant to find nobody then
//! reaches the other test's server, which takes it for its own, and both
//! tests fail now and then. Nor is it safe from the request itself: the
//! system may give the connection that port as its own end, and the
//! connection then reaches itself.
//!
//! Port 1 has neither problem. The system hands out ports from its dynamic
//! range (Linux 32768 to 60999, macOS and Windows 49152 to 65535), both for
//! a server that asks for any port and for a connection's own end, so no
//! test's server gets it and no connection reaches itself there; no test
//! binds it, and on Linux only root could. A port that is bound and never
//! listens would do on Linux and Windows, but macOS drops a connection to
//! it unanswered instead of refusing it.

use std::net::SocketAddr;

/// The port nobody listens on.
const PORT: u16 = 1;

/// The address, on 127.0.0.1, where every connection is refused.
pub fn refused_address() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], PORT))
}

/// [`refused_address`] as an address of the web: `http://127.0.0.1:1`.
pub fn refused_url() -> String {
    format!("http://{}", refused_address())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn every_connection_is_refused() {
        for _ in 0..3 {
            let error = TcpStream::connect(refused_address()).expect_err("nobody listens");
            assert_eq!(error.kind(), ErrorKind::ConnectionRefused, "{error}");
        }
    }

    #[test]
    fn it_is_the_same_address_for_every_test() {
        assert_eq!(refused_address(), refused_address());
        assert_eq!(refused_url(), "http://127.0.0.1:1");
    }

    #[test]
    fn no_server_of_another_test_gets_its_port() {
        // A server that asks the system for any port never gets it. A few
        // at once only: macOS allows a process 256 open files out of the
        // box, and the tests beside this one need theirs.
        let others: Vec<TcpListener> = (0..16)
            .map(|_| TcpListener::bind("127.0.0.1:0").expect("a port"))
            .collect();
        assert!(others
            .iter()
            .all(|other| other.local_addr().unwrap().port() != PORT));
    }
}
