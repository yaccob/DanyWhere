//! The updater plugin's own requests against a stub server that stops
//! sending on an open connection, and against one that sends slowly.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tauri::test::MockRuntime;
use tauri_plugin_updater::UpdaterExt;

use super::super::{failure_of, within_silence};
use danywhere_core::updates::install::InstallFailure;

// A throwaway key pair of the updater plugin's own tests (tauri-plugin-updater
// 2.14.1, `offline_tests`), base64 as the configuration holds them, and the
// signature of the payload `test` for version 2.0.0.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=";
const PACKAGE: &[u8] = b"test";

/// How the stub sends a body: whole, its first half and then nothing on
/// the open connection, or a byte at a time with a pause before each.
#[derive(Clone, Copy)]
enum Pace {
    Whole,
    HalfThenNothing,
    ByteEvery(Duration),
}

/// How long the stub holds a connection it stopped sending on: longer
/// than any test waits.
const HELD_OPEN: Duration = Duration::from_secs(60);

fn send(stream: &mut TcpStream, content_type: &str, body: &[u8], pace: Pace) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    match pace {
        Pace::Whole => {
            let _ = stream.write_all(body);
        }
        Pace::HalfThenNothing => {
            let _ = stream.write_all(&body[..body.len() / 2]);
            let _ = stream.flush();
            thread::sleep(HELD_OPEN);
        }
        Pace::ByteEvery(pause) => {
            for byte in body {
                thread::sleep(pause);
                if stream.write_all(&[*byte]).is_err() || stream.flush().is_err() {
                    return;
                }
            }
        }
    }
}

/// A stub of the update server on 127.0.0.1: `/latest.json` names version
/// 2.0.0 and `/package`, the update file at its pace and the package at
/// the pace of its turn, the last one for every later request. Gives the
/// base address. As `llm_test_server::http_server` does, it answers only
/// below a path of its own, which the base address ends in, so another
/// test's stray request takes no package's turn, and it reads a request
/// within a time limit.
fn stub(update_file: Pace, packages: Vec<Pace>) -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let turn = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the stub");
    let own = format!(
        "/test-server-{}-update-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let base = format!(
        "http://{}{own}",
        listener.local_addr().expect("its address")
    );
    let manifest = serde_json::json!({
        "version": "2.0.0",
        "platforms": {
            "test-target": { "url": format!("{base}/package"), "signature": SIGNATURE }
        }
    })
    .to_string();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let manifest = manifest.clone();
            let turn = turn.clone();
            let packages = packages.clone();
            let own = own.clone();
            thread::spawn(move || {
                if stream
                    .set_read_timeout(Some(Duration::from_secs(60)))
                    .is_err()
                {
                    return;
                }
                let mut request = Vec::new();
                let mut buffer = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buffer[..n]),
                    }
                }
                let request = String::from_utf8_lossy(&request);
                if request.starts_with(&format!("GET {own}/latest.json")) {
                    send(
                        &mut stream,
                        "application/json",
                        manifest.as_bytes(),
                        update_file,
                    );
                } else if request.starts_with(&format!("GET {own}/package")) {
                    let at = turn.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let pace = packages[at.min(packages.len() - 1)];
                    send(&mut stream, "application/octet-stream", PACKAGE, pace);
                }
            });
        }
    });
    base
}

/// An app on Tauri's mock runtime with the updater plugin, its update file
/// at the stub.
fn app(base: &str) -> tauri::App<MockRuntime> {
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({
            "pubkey": PUBLIC_KEY,
            "endpoints": [format!("{base}/latest.json")],
            "dangerousInsecureTransportProtocol": true,
        }),
    );
    tauri::test::mock_builder()
        .plugin(
            tauri_plugin_updater::Builder::new()
                .target("test-target")
                .build(),
        )
        .build(context)
        .expect("the mock app")
}

/// What one try of a look and the package's loading gave, and how long it
/// took.
type Try = (Result<Vec<u8>, tauri_plugin_updater::Error>, Duration);

/// Tries, one after the other on the same app, a look and the package's
/// loading as the app port makes them, with `limit` for the time without
/// a byte: one try per pace in `packages`. `None` where they didn't all
/// come back within `guard`.
fn tries(
    update_file: Pace,
    packages: Vec<Pace>,
    limit: Duration,
    guard: Duration,
) -> Option<Vec<Try>> {
    let count = packages.len();
    let base = stub(update_file, packages);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let app = app(&base);
        for _ in 0..count {
            let began = Instant::now();
            let result = within_silence(app.updater_builder(), limit)
                .build()
                .and_then(|updater| {
                    tauri::async_runtime::block_on(async {
                        let update = updater
                            .check()
                            .await?
                            .ok_or(tauri_plugin_updater::Error::ReleaseNotFound)?;
                        update.download(|_, _| {}, || {}).await
                    })
                });
            if tx.send((result, began.elapsed())).is_err() {
                return;
            }
        }
    });
    let ends = Instant::now() + guard;
    (0..count)
        .map(|_| {
            rx.recv_timeout(ends.saturating_duration_since(Instant::now()))
                .ok()
        })
        .collect()
}

fn one_try(update_file: Pace, package: Pace) -> Try {
    tries(update_file, vec![package], LIMIT, GUARD)
        .and_then(|mut all| all.pop())
        .expect("the try still hangs 15 s after it began")
}

const LIMIT: Duration = Duration::from_millis(600);
const GUARD: Duration = Duration::from_secs(15);

#[test]
fn a_package_that_stops_coming_on_an_open_connection_fails_as_stalled() {
    let (result, took) = one_try(Pace::Whole, Pace::HalfThenNothing);
    let error = result.expect_err("half a package isn't a package");
    assert_eq!(
        failure_of(&error).reason,
        InstallFailure::Stalled,
        "{error}"
    );
    assert!(took >= LIMIT, "failed after {took:?}, before the limit");
}

#[test]
fn after_a_stalled_package_the_next_try_loads_it() {
    let all = tries(
        Pace::Whole,
        vec![Pace::HalfThenNothing, Pace::Whole],
        LIMIT,
        GUARD,
    )
    .expect("the first try still hangs 15 s after it began");
    let [(first, _), (second, _)] = <[Try; 2]>::try_from(all).expect("two tries");
    let error = first.expect_err("half a package isn't a package");
    assert_eq!(
        failure_of(&error).reason,
        InstallFailure::Stalled,
        "{error}"
    );
    assert_eq!(second.expect("the second try loads the package"), PACKAGE);
}

#[test]
fn an_update_file_that_stops_coming_fails_as_stalled() {
    let (result, _) = one_try(Pace::HalfThenNothing, Pace::Whole);
    let error = result.expect_err("half an update file isn't an answer");
    assert_eq!(
        failure_of(&error).reason,
        InstallFailure::Stalled,
        "{error}"
    );
}

#[test]
fn a_slow_package_that_still_moves_is_loaded_past_the_limit() {
    // A byte every half of the limit: four bytes take longer than the
    // limit as a whole, no pause between two of them reaches it.
    let (result, took) = one_try(Pace::Whole, Pace::ByteEvery(LIMIT / 2));
    assert_eq!(result.expect("the slow package is loaded"), PACKAGE);
    assert!(took > LIMIT, "took {took:?}, the test proves nothing");
}

#[test]
fn a_package_that_comes_at_once_is_loaded() {
    let (result, _) = one_try(Pace::Whole, Pace::Whole);
    assert_eq!(result.expect("the package is loaded"), PACKAGE);
}
