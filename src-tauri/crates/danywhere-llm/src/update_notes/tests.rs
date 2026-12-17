//! The request for the notes against a server made up here: it answers each
//! request as the test says, byte for byte, and keeps what it was asked.

use super::*;
use danywhere_core::update_notes::{read, NotesKept};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

const GOOD: &str = r#"{"schema":1,"versions":[{"version":"0.10.1","date":"2026-12-16","notes":{"en":"New","de":"Neu"}}]}"#;

/// What the made-up server does with one request.
enum Answer {
    /// Writes these bytes and closes the connection.
    Raw(Vec<u8>),
    /// Says nothing for this long.
    Silent(Duration),
    /// Writes these bytes, then says nothing more for this long.
    Stalled(Vec<u8>, Duration),
    /// Writes the head, then the body one byte at a time, `every` apart.
    Trickle {
        head: Vec<u8>,
        body: Vec<u8>,
        every: Duration,
    },
}

/// A request as the server got it: its first line and its headers, with
/// their names in lower case.
#[derive(Debug, Clone)]
struct Asked {
    line: String,
    headers: Vec<(String, String)>,
}

impl Asked {
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.headers.iter().map(|(name, _)| name.clone()).collect();
        names.sort();
        names
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(named, _)| named == name)
            .map(|(_, value)| value.as_str())
    }
}

struct Server {
    port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Server {
    fn start(answer: impl Fn(&Asked, u16) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let kept = Arc::clone(&kept);
                let answer = Arc::clone(&answer);
                thread::spawn(move || serve(stream, &kept, &*answer, port));
            }
        });
        Self { port, asked }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

fn serve(
    mut stream: TcpStream,
    kept: &Mutex<Vec<Asked>>,
    answer: &(dyn Fn(&Asked, u16) -> Answer + Send + Sync),
    port: u16,
) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let mut lines = text.split("\r\n").filter(|line| !line.is_empty());
    let line = lines.next().unwrap_or_default().to_string();
    let headers = lines
        .filter_map(|header| header.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let asked = Asked { line, headers };
    kept.lock().unwrap().push(asked.clone());
    match answer(&asked, port) {
        Answer::Raw(bytes) => {
            let _ = stream.write_all(&bytes);
            let _ = stream.flush();
        }
        Answer::Silent(time) => thread::sleep(time),
        Answer::Stalled(bytes, time) => {
            let _ = stream.write_all(&bytes);
            let _ = stream.flush();
            thread::sleep(time);
        }
        Answer::Trickle { head, body, every } => {
            let _ = stream.write_all(&head);
            for byte in body {
                if stream.write_all(&[byte]).is_err() || stream.flush().is_err() {
                    return;
                }
                thread::sleep(every);
            }
        }
    }
}

fn response(status: &str, headers: &[(&str, String)], body: &[u8]) -> Answer {
    let mut raw = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for (name, value) in headers {
        raw.push_str(&format!("{name}: {value}\r\n"));
    }
    raw.push_str("\r\n");
    let mut raw = raw.into_bytes();
    raw.extend_from_slice(body);
    Answer::Raw(raw)
}

fn file(body: &str) -> Answer {
    response(
        "200 OK",
        &[
            ("Content-Type", "application/octet-stream".to_string()),
            ("Content-Length", body.len().to_string()),
        ],
        body.as_bytes(),
    )
}

/// What a request whose answer comes is given: long enough for a full
/// computer, since nothing waits for it.
const PLENTY: Duration = Duration::from_secs(10);

/// A request to `url`, redirected only to `127.0.0.1`, within [`PLENTY`].
fn request(url: &str) -> NotesRequest {
    NotesRequest::to(url, &["127.0.0.1"], PLENTY)
}

#[tokio::test]
async fn the_good_file_comes_whole() {
    let server = Server::start(|_, _| file(GOOD));
    let bytes = request(&server.url("/release-notes.json"))
        .fetch()
        .await
        .unwrap();
    let versions = read(&bytes).unwrap();
    assert_eq!(versions[0].version, "0.10.1");
    assert_eq!(versions[0].notes["de"], "Neu");
}

#[tokio::test]
async fn a_404_is_a_release_without_notes() {
    let server = Server::start(|_, _| {
        response(
            "404 Not Found",
            &[("Content-Length", "9".into())],
            b"Not Found",
        )
    });
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::Missing)
    );
}

#[tokio::test]
async fn another_error_status_is_not_reached() {
    for status in ["500 Internal Server Error", "403 Forbidden", "410 Gone"] {
        let server =
            Server::start(move |_, _| response(status, &[("Content-Length", "2".into())], b"no"));
        assert_eq!(
            request(&server.url("/release-notes.json")).fetch().await,
            Err(NotesFailure::Unreachable),
            "{status}"
        );
    }
}

#[tokio::test]
async fn a_404_after_githubs_redirect_is_a_release_without_notes() {
    let server = Server::start(|asked, port| {
        if asked.line.contains("/latest/") {
            response(
                "302 Found",
                &[
                    ("Location", format!("http://127.0.0.1:{port}/gone")),
                    ("Content-Length", "0".into()),
                ],
                b"",
            )
        } else {
            response("404 Not Found", &[("Content-Length", "0".into())], b"")
        }
    });
    assert_eq!(
        request(&server.url("/latest/release-notes.json"))
            .fetch()
            .await,
        Err(NotesFailure::Missing)
    );
}

#[tokio::test]
async fn a_server_that_trickles_is_not_reached_within_the_time_limit() {
    // One byte a while, each well within any time limit between two reads:
    // the limit is the whole request's.
    let server = Server::start(|_, _| Answer::Trickle {
        head: format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", GOOD.len()).into_bytes(),
        body: GOOD.as_bytes().to_vec(),
        every: Duration::from_millis(100),
    });
    let notes = NotesRequest::to(
        &server.url("/release-notes.json"),
        &["127.0.0.1"],
        Duration::from_millis(800),
    );
    let began = Instant::now();
    assert_eq!(notes.fetch().await, Err(NotesFailure::Unreachable));
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(700) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[tokio::test]
async fn a_server_that_says_nothing_is_not_reached_within_the_time_limit() {
    let server = Server::start(|_, _| Answer::Silent(Duration::from_secs(10)));
    let notes = NotesRequest::to(
        &server.url("/release-notes.json"),
        &["127.0.0.1"],
        Duration::from_millis(500),
    );
    let began = Instant::now();
    assert_eq!(notes.fetch().await, Err(NotesFailure::Unreachable));
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
}

/// The head and half of the file.
fn half_of_the_file() -> Vec<u8> {
    let mut raw = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", GOOD.len()).into_bytes();
    raw.extend_from_slice(&GOOD.as_bytes()[..GOOD.len() / 2]);
    raw
}

#[tokio::test]
async fn a_body_that_stops_coming_is_not_reached_within_the_time_limit() {
    let server = Server::start(|_, _| Answer::Stalled(half_of_the_file(), Duration::from_secs(10)));
    let notes = NotesRequest::to(
        &server.url("/release-notes.json"),
        &["127.0.0.1"],
        Duration::from_millis(500),
    );
    let began = Instant::now();
    assert_eq!(notes.fetch().await, Err(NotesFailure::Unreachable));
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
}

#[tokio::test]
async fn a_body_cut_off_is_not_reached() {
    let server = Server::start(|_, _| Answer::Raw(half_of_the_file()));
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::Unreachable)
    );
}

#[tokio::test]
async fn a_broken_file_is_unreadable() {
    let server = Server::start(|_, _| file(r#"{"schema":1,"versions":[{"version":"0.1"#));
    let notes = NotesKept::new();
    assert_eq!(
        notes
            .notes_for("0.10.1", &request(&server.url("/release-notes.json")))
            .await,
        Err(NotesFailure::Unreadable)
    );
}

#[tokio::test]
async fn a_file_of_another_schema_is_unreadable() {
    let server = Server::start(|_, _| file(r#"{"schema":2,"versions":[]}"#));
    let notes = NotesKept::new();
    assert_eq!(
        notes
            .notes_for("0.10.1", &request(&server.url("/release-notes.json")))
            .await,
        Err(NotesFailure::Unreadable)
    );
}

/// Five MB of a valid beginning followed by white space.
fn five_mb() -> Vec<u8> {
    let mut body = GOOD.as_bytes().to_vec();
    body.resize(5 * 1024 * 1024, b' ');
    body
}

#[tokio::test]
async fn a_file_that_claims_1_kb_and_sends_5_mb_never_gives_5_mb() {
    let server = Server::start(|_, _| {
        response(
            "200 OK",
            &[("Content-Length", "1024".to_string())],
            &five_mb(),
        )
    });
    let bytes = request(&server.url("/release-notes.json")).fetch().await;
    // The client reads what was announced, not a byte more.
    assert_eq!(bytes.as_ref().map(Vec::len), Ok(1024));
    assert!(read(&bytes.unwrap()).is_ok());
}

#[tokio::test]
async fn five_mb_without_a_length_are_too_large() {
    let server = Server::start(|_, _| {
        let body = five_mb();
        let mut raw =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
        for chunk in body.chunks(64 * 1024) {
            raw.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            raw.extend_from_slice(chunk);
            raw.extend_from_slice(b"\r\n");
        }
        raw.extend_from_slice(b"0\r\n\r\n");
        Answer::Raw(raw)
    });
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::TooLarge)
    );
}

#[tokio::test]
async fn five_mb_announced_are_too_large_before_they_come() {
    let server = Server::start(|_, _| {
        response(
            "200 OK",
            &[("Content-Length", (5 * 1024 * 1024).to_string())],
            b"",
        )
    });
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::TooLarge)
    );
}

#[tokio::test]
async fn a_small_file_that_unpacks_to_5_mb_is_too_large() {
    use flate2::{write::GzEncoder, Compression};
    let mut packed = GzEncoder::new(Vec::new(), Compression::best());
    packed.write_all(&five_mb()).unwrap();
    let packed = packed.finish().unwrap();
    assert!(packed.len() < 64 * 1024, "{}", packed.len());
    let server = Server::start(move |_, _| {
        response(
            "200 OK",
            &[
                ("Content-Encoding", "gzip".to_string()),
                ("Content-Length", packed.len().to_string()),
            ],
            &packed,
        )
    });
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::TooLarge)
    );
}

#[tokio::test]
async fn githubs_redirect_to_its_download_host_is_followed() {
    // `localhost` stands for the download host, `127.0.0.1` for github.com.
    let server = Server::start(|asked, port| {
        if asked.line.contains("/latest/") {
            response(
                "302 Found",
                &[
                    (
                        "Location",
                        format!("http://localhost:{port}/download/release-notes.json"),
                    ),
                    ("Set-Cookie", "logged_in=no; Path=/".to_string()),
                    ("Content-Length", "0".to_string()),
                ],
                b"",
            )
        } else {
            file(GOOD)
        }
    });
    let notes = NotesRequest::to(
        &server.url("/latest/release-notes.json"),
        &["127.0.0.1", "localhost"],
        PLENTY,
    );
    assert!(read(&notes.fetch().await.unwrap()).is_ok());
    let asked = server.asked();
    assert_eq!(asked.len(), 2);
    // The second request carries no cookie and no Referer either.
    assert_eq!(asked[1].names(), asked[0].names());
    assert_eq!(asked[1].header("cookie"), None);
    assert_eq!(asked[1].header("referer"), None);
}

#[tokio::test]
async fn a_redirect_to_another_host_is_refused() {
    let other = Server::start(|_, _| file(GOOD));
    let other_url = format!("http://localhost:{}/release-notes.json", other.port);
    let server = Server::start(move |_, _| {
        response(
            "302 Found",
            &[
                ("Location", other_url.clone()),
                ("Content-Length", "0".into()),
            ],
            b"",
        )
    });
    assert_eq!(
        request(&server.url("/release-notes.json")).fetch().await,
        Err(NotesFailure::Unreachable)
    );
    assert!(other.asked().is_empty());
}

#[tokio::test]
async fn a_redirect_with_a_user_or_too_often_is_refused() {
    let server = Server::start(|asked, port| {
        let location = if asked.line.contains("/user") {
            format!("http://me@127.0.0.1:{port}/file")
        } else {
            format!("http://127.0.0.1:{port}/again")
        };
        response(
            "302 Found",
            &[("Location", location), ("Content-Length", "0".into())],
            b"",
        )
    });
    assert_eq!(
        request(&server.url("/user")).fetch().await,
        Err(NotesFailure::Unreachable)
    );
    assert_eq!(server.asked().len(), 1);
    assert_eq!(
        request(&server.url("/again")).fetch().await,
        Err(NotesFailure::Unreachable)
    );
    assert!(server.asked().len() <= 1 + MAX_REDIRECTS + 1);
}

#[tokio::test]
async fn a_captive_portal_is_not_reached() {
    let page = "<!DOCTYPE html><html><body>Accept the terms of the hotel's Wi-Fi</body></html>";
    let server = Server::start(move |asked, port| {
        if asked.line.contains("/portal") {
            response(
                "200 OK",
                &[
                    ("Content-Type", "text/html".into()),
                    ("Content-Length", page.len().to_string()),
                ],
                page.as_bytes(),
            )
        } else if asked.line.contains("/untyped") {
            response(
                "200 OK",
                &[("Content-Length", page.len().to_string())],
                page.as_bytes(),
            )
        } else {
            // The portal's sign-in elsewhere.
            response(
                "302 Found",
                &[
                    ("Location", format!("http://portal.example:{port}/portal")),
                    ("Content-Length", "0".into()),
                ],
                b"",
            )
        }
    });
    let notes = NotesKept::new();
    for path in ["/portal", "/untyped", "/release-notes.json"] {
        assert_eq!(
            notes.notes_for("0.10.1", &request(&server.url(path))).await,
            Err(NotesFailure::Unreachable),
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_request_says_nothing_about_the_computer() {
    let server = Server::start(|_, _| file(GOOD));
    request(&server.url("/yaccob/DanyWhere/releases/latest/download/release-notes.json"))
        .fetch()
        .await
        .unwrap();
    let asked = server.asked();
    assert_eq!(asked.len(), 1);
    let asked = &asked[0];
    assert_eq!(
        asked.line,
        "GET /yaccob/DanyWhere/releases/latest/download/release-notes.json HTTP/1.1"
    );
    assert_eq!(
        asked.names(),
        ["accept", "accept-encoding", "host", "user-agent"]
    );
    assert_eq!(asked.header("user-agent"), Some("DanyWhere"));
    assert_eq!(asked.header("accept"), Some("*/*"));
    let encodings = asked.header("accept-encoding").unwrap();
    assert!(
        encodings
            .split(',')
            .all(|encoding| ["gzip", "br", "deflate", "zstd"].contains(&encoding.trim())),
        "{encodings}"
    );
}

#[test]
fn the_real_request_asks_github_alone() {
    let real = NotesRequest::github();
    assert_eq!(real.url, NOTES_URL);
    assert_eq!(real.time_limit, TIME_LIMIT);
}

#[test]
fn the_real_request_follows_github_to_its_download_hosts_alone() {
    let real = NotesRequest::github();
    let from = reqwest::Url::parse(NOTES_URL).unwrap();
    for to in [
        "https://github.com/yaccob/DanyWhere/releases/download/v0.10.1/release-notes.json",
        "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=x",
        "https://objects.githubusercontent.com/x",
        "https://a-host-github-names-later.githubusercontent.com:443/x",
    ] {
        let to = reqwest::Url::parse(to).unwrap();
        assert!(real.may_follow(&from, &to), "{to}");
    }
    for to in [
        "http://release-assets.githubusercontent.com/x",
        "https://release-assets.githubusercontent.com:8443/x",
        "https://githubusercontent.com.evil/x",
        "https://evilgithubusercontent.com/x",
        "https://githubusercontent.com/x",
        "https://user@release-assets.githubusercontent.com/x",
        "https://evil.example/x",
        "https://127.0.0.1/x",
    ] {
        let to = reqwest::Url::parse(to).unwrap();
        assert!(!real.may_follow(&from, &to), "{to}");
    }
}
