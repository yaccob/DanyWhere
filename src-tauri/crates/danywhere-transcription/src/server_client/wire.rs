//! DanyWhere: how the app's bytes reach a DanyWhere server, and how it sees
//! that the server is still there.
//!
//! A connection is a WebSocket over any stream of bytes ([`Dial`]): a socket
//! in the app, two pipes in a test. The request names the versions of the
//! protocol the app speaks and its access key; an answer that opens no
//! session says why ([`Down`]).
//!
//! The server shows that it is there by what arrives ([`Activity`]): any
//! byte of an answer, and any byte it made room for when the app had more to
//! send than the connection took at once. The second counts because a large
//! message on a slow line keeps the app's signs of life waiting behind it,
//! and the server's answers to them with them: a line that carries the
//! message, however slowly, is not a dead one.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use danywhere_core::server_protocol::{Refused, REFUSED_HEADER, SUBPROTOCOLS};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::{client_async_tls_with_config, MaybeTlsStream, WebSocketStream};

/// A stream of bytes to a server.
pub trait Wire: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Wire for T {}

/// Any stream of bytes to a server.
pub type BoxedWire = Box<dyn Wire>;

/// A dial under way.
pub type Dialing = Pin<Box<dyn Future<Output = io::Result<BoxedWire>> + Send>>;

/// How the app's bytes reach a server's `host` and `port`.
pub trait Dial: Send + Sync {
    fn dial(&self, host: &str, port: u16) -> Dialing;
}

/// A socket of this computer's network.
pub struct TcpDial;

impl Dial for TcpDial {
    fn dial(&self, host: &str, port: u16) -> Dialing {
        let host = host.to_string();
        Box::pin(async move {
            let stream = TcpStream::connect((host.as_str(), port)).await?;
            // A stream's audio comes in small messages that must not wait
            // for more to fill a packet.
            let _ = stream.set_nodelay(true);
            Ok(Box::new(stream) as BoxedWire)
        })
    }
}

/// The server the app is to hold a session with.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    /// Where it is: `ws://host:port` or `wss://host:port`; without a scheme
    /// it is `ws://`.
    pub address: String,
    /// The app's access key.
    pub key: String,
}

// Never the key: a target may end up in a log line.
impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Target {
    /// The target the settings name; `None` for an empty address: nothing
    /// is set, and nothing changes.
    pub fn from_settings(address: &str, key: &str) -> Option<Self> {
        let address = address.trim();
        (!address.is_empty()).then(|| Self {
            address: address.to_string(),
            key: key.trim().to_string(),
        })
    }
}

/// Why no session is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Down {
    /// The address is none, or the key can't be sent as one.
    Invalid,
    /// Nothing answered at the address, or the connection ended.
    Unreachable,
    /// The server answered and opened no session.
    Refused(Refused),
    /// Something answered that is no DanyWhere server of a version the app
    /// speaks.
    NotAServer,
    /// The server answered that it is busy and to ask again later (a
    /// Sharplight server's, or its front's, 429): it is there, and the link
    /// asks again in its rhythm.
    Busy,
}

/// When the server last showed that it is there. Kept as exactly as the
/// clock tells it: a server on the same computer answers a sign of life
/// within the millisecond it was sent in, and an answer rounded down to its
/// millisecond would look older than the sign it answers.
#[derive(Debug)]
pub struct Activity {
    /// What the times below count from.
    base: Instant,
    /// When bytes of the server last arrived, in ns after `base`.
    read_ns: AtomicU64,
    /// When the server last made room for bytes that had to wait for it.
    pushed_ns: AtomicU64,
    /// A write waits for room.
    waiting: AtomicBool,
}

impl Activity {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            base: Instant::now(),
            read_ns: AtomicU64::new(0),
            pushed_ns: AtomicU64::new(0),
            waiting: AtomicBool::new(false),
        })
    }

    /// Now, in ns after `base`; a connection lasts no 584 years.
    fn now_ns(&self) -> u64 {
        u64::try_from(Instant::now().duration_since(self.base).as_nanos()).unwrap_or(u64::MAX)
    }

    /// The server's last sign that it is there: bytes of its own, or room
    /// it made for bytes of the app that waited.
    pub fn last_sign(&self) -> Instant {
        let ns = self
            .read_ns
            .load(Ordering::Relaxed)
            .max(self.pushed_ns.load(Ordering::Relaxed));
        self.base + std::time::Duration::from_nanos(ns)
    }
}

/// A stream of bytes that notes when the server showed that it is there.
pub struct Counted<S> {
    inner: S,
    activity: Arc<Activity>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) && buf.filled().len() > before {
            let now = self.activity.now_ns();
            self.activity.read_ns.store(now, Ordering::Relaxed);
        }
        poll
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        match Pin::new(&mut self.inner).poll_write(cx, data) {
            Poll::Pending => {
                self.activity.waiting.store(true, Ordering::Relaxed);
                Poll::Pending
            }
            Poll::Ready(Ok(written)) => {
                // Bytes that had to wait went out: the other side took what
                // was in their way.
                if self.activity.waiting.swap(false, Ordering::Relaxed) && written > 0 {
                    let now = self.activity.now_ns();
                    self.activity.pushed_ns.store(now, Ordering::Relaxed);
                }
                Poll::Ready(Ok(written))
            }
            failed => failed,
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// A WebSocket to a server.
pub type Socket = WebSocketStream<MaybeTlsStream<Counted<BoxedWire>>>;

/// The request that asks `target` for a session, and where its bytes go.
fn request(target: &Target) -> Result<(Request, String, u16), Down> {
    let address = target.address.trim();
    let url = if address.contains("://") {
        address.to_string()
    } else {
        format!("ws://{address}")
    };
    let mut request = url.into_client_request().map_err(|_| Down::Invalid)?;
    let uri = request.uri();
    let default_port = match uri.scheme_str() {
        Some("ws") => 80,
        Some("wss") => 443,
        _ => return Err(Down::Invalid),
    };
    let host = uri
        .host()
        .filter(|host| !host.is_empty())
        .ok_or(Down::Invalid)?
        .to_string();
    let port = uri.port_u16().unwrap_or(default_port);
    let key =
        HeaderValue::from_str(&format!("Bearer {}", target.key)).map_err(|_| Down::Invalid)?;
    let versions = HeaderValue::from_str(&SUBPROTOCOLS.join(", ")).map_err(|_| Down::Invalid)?;
    let headers = request.headers_mut();
    headers.insert("Authorization", key);
    headers.insert("Sec-WebSocket-Protocol", versions);
    Ok((request, host, port))
}

/// Opens a WebSocket to `target` over `dial`: encrypted for `wss://`. The
/// server's `hello` is the caller's to read.
pub async fn open(dial: &dyn Dial, target: &Target) -> Result<(Socket, Arc<Activity>), Down> {
    let (request, host, port) = request(target)?;
    let wire = dial
        .dial(&host, port)
        .await
        .map_err(|_| Down::Unreachable)?;
    let activity = Activity::new();
    let counted = Counted {
        inner: wire,
        activity: Arc::clone(&activity),
    };
    match client_async_tls_with_config(request, counted, None, None).await {
        Ok((socket, _)) => Ok((socket, activity)),
        Err(WsError::Http(response)) => Err(response
            .headers()
            .get(REFUSED_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(Refused::parse)
            .map_or(Down::NotAServer, Down::Refused)),
        Err(WsError::Io(_) | WsError::ConnectionClosed | WsError::AlreadyClosed) => {
            Err(Down::Unreachable)
        }
        Err(_) => Err(Down::NotAServer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn target(address: &str) -> Target {
        Target {
            address: address.to_string(),
            key: "annas-key".to_string(),
        }
    }

    #[test]
    fn an_empty_address_is_no_target() {
        assert_eq!(Target::from_settings("", "a-key"), None);
        assert_eq!(Target::from_settings("   ", ""), None);
        assert_eq!(
            Target::from_settings(" server.example:8443 ", " a-key\n"),
            Some(Target {
                address: "server.example:8443".to_string(),
                key: "a-key".to_string()
            })
        );
    }

    #[test]
    fn a_target_never_shows_its_key() {
        let shown = format!("{:?}", target("ws://server.example:8443"));
        assert!(shown.contains("server.example"), "{shown}");
        assert!(!shown.contains("annas-key"), "{shown}");
    }

    #[test]
    fn the_request_names_the_versions_and_the_key_and_where_its_bytes_go() {
        let (asked, host, port) = request(&target("ws://server.example:8443")).expect("a request");
        assert_eq!((host.as_str(), port), ("server.example", 8443));
        assert_eq!(
            asked.headers().get("authorization").unwrap(),
            "Bearer annas-key"
        );
        assert_eq!(
            asked.headers().get("sec-websocket-protocol").unwrap(),
            "danywhere.v1"
        );
        // Without a scheme it is an unencrypted address; each scheme has its
        // port.
        let (_, host, port) = request(&target("192.168.1.20:9000")).expect("a request");
        assert_eq!((host.as_str(), port), ("192.168.1.20", 9000));
        let (_, _, port) = request(&target("ws://server.example")).expect("a request");
        assert_eq!(port, 80);
        let (asked, _, port) = request(&target("wss://server.example/")).expect("a request");
        assert_eq!(port, 443);
        assert_eq!(asked.uri().scheme_str(), Some("wss"));
    }

    #[test]
    fn what_is_no_address_and_a_key_that_cannot_be_sent_are_invalid() {
        for address in [
            "http://server.example",
            "ws://",
            "not an address",
            "wss://:8443",
        ] {
            assert_eq!(
                request(&target(address)).err(),
                Some(Down::Invalid),
                "{address}"
            );
        }
        let odd = Target {
            address: "ws://server.example".to_string(),
            key: "a key\nwith a line break".to_string(),
        };
        assert_eq!(request(&odd).err(), Some(Down::Invalid));
    }

    fn counted(
        inner: tokio::io::DuplexStream,
    ) -> (Counted<tokio::io::DuplexStream>, Arc<Activity>) {
        let activity = Activity::new();
        (
            Counted {
                inner,
                activity: Arc::clone(&activity),
            },
            activity,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn bytes_of_the_server_are_a_sign_that_it_is_there() {
        let (ours, mut theirs) = tokio::io::duplex(1024);
        let (mut ours, activity) = counted(ours);
        let begun = Instant::now();
        assert_eq!(activity.last_sign(), begun);

        tokio::time::advance(Duration::from_secs(3)).await;
        theirs.write_all(b"hello").await.unwrap();
        let mut got = [0u8; 5];
        ours.read_exact(&mut got).await.unwrap();
        assert_eq!(activity.last_sign(), begun + Duration::from_secs(3));
    }

    #[tokio::test(start_paused = true)]
    async fn bytes_the_app_sends_at_once_are_no_sign_of_the_server() {
        let (ours, _theirs) = tokio::io::duplex(1024);
        let (mut ours, activity) = counted(ours);
        let begun = Instant::now();
        tokio::time::advance(Duration::from_secs(3)).await;
        // They fit into the connection's buffer: nobody need be there.
        ours.write_all(&[0u8; 512]).await.unwrap();
        assert_eq!(activity.last_sign(), begun);
    }

    #[tokio::test(start_paused = true)]
    async fn room_the_server_makes_for_waiting_bytes_is_a_sign_that_it_is_there() {
        let (ours, mut theirs) = tokio::io::duplex(1024);
        let (mut ours, activity) = counted(ours);
        let begun = Instant::now();
        // More than the connection takes at once: the rest waits.
        let sending = tokio::spawn(async move {
            ours.write_all(&[0u8; 4096]).await.unwrap();
            ours
        });
        tokio::time::advance(Duration::from_secs(5)).await;
        assert_eq!(activity.last_sign(), begun, "nobody has taken anything");
        // The server reads: what waited goes out.
        let mut taken = vec![0u8; 4096];
        theirs.read_exact(&mut taken).await.unwrap();
        let _ours = sending.await.unwrap();
        assert_eq!(activity.last_sign(), begun + Duration::from_secs(5));
    }
}
