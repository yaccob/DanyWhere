//! The providers' client over HTTPS on Linux, where DanyWhere builds OpenSSL
//! into its programs (native-tls's "vendored", the workspace's Cargo.toml):
//! the process maps no libssl or libcrypto of the system, and a server whose
//! certificate is trusted only through `SSL_CERT_FILE` or `SSL_CERT_DIR`, as
//! a company's own certificate authority is, answers the model list; without
//! either the same server is refused for its certificate.
//!
//! native-tls reads the certificates' places once per process
//! (`openssl_probe::probe`, from the environment first), so each case runs
//! in a process of its own: this test starts the ignored test below again,
//! with the environment the case needs. Nothing leaves this computer.

#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::settings::get_default_settings;
use danywhere_llm::client::fetch_models;
use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::rsa::Rsa;
use openssl::ssl::{SslAcceptor, SslFiletype, SslMethod};
use openssl::x509::extension::{BasicConstraints, SubjectAlternativeName};
use openssl::x509::{X509NameBuilder, X509};

const CHILD: &str = "a_request_in_a_process_of_its_own";
const MODEL: &str = "model-of-its-own";

/// A self-signed certificate for 127.0.0.1 and localhost, its own authority,
/// and its key, in PEM.
fn certificate_of_its_own() -> (Vec<u8>, Vec<u8>, String) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", "DanyWhere test authority")
        .unwrap();
    let name = name.build();
    let mut cert = X509::builder().unwrap();
    cert.set_version(2).unwrap();
    let serial = BigNum::from_u32(1).unwrap().to_asn1_integer().unwrap();
    cert.set_serial_number(&serial).unwrap();
    cert.set_subject_name(&name).unwrap();
    cert.set_issuer_name(&name).unwrap();
    cert.set_pubkey(&key).unwrap();
    cert.set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    cert.set_not_after(&Asn1Time::days_from_now(1).unwrap())
        .unwrap();
    cert.append_extension(BasicConstraints::new().critical().ca().build().unwrap())
        .unwrap();
    let san = SubjectAlternativeName::new()
        .ip("127.0.0.1")
        .dns("localhost")
        .build(&cert.x509v3_context(None, None))
        .unwrap();
    cert.append_extension(san).unwrap();
    cert.sign(&key, MessageDigest::sha256()).unwrap();
    let cert = cert.build();
    // The name a folder of certificates gives it (c_rehash): its subject's
    // hash, ".0".
    let hashed = format!("{:08x}.0", cert.subject_name_hash());
    (
        cert.to_pem().unwrap(),
        key.private_key_to_pem_pkcs8().unwrap(),
        hashed,
    )
}

/// Runs the ignored test below in a new process with `env`, and gives back
/// whether it passed and what it said.
fn in_a_process_of_its_own(
    env: &[(&str, &Path)],
    expect: &str,
    cert: &Path,
    key: &Path,
) -> (bool, String) {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([CHILD, "--exact", "--ignored", "--nocapture"])
        .env_remove("SSL_CERT_FILE")
        .env_remove("SSL_CERT_DIR")
        .env("DANYWHERE_OWN_OPENSSL_CERT", cert)
        .env("DANYWHERE_OWN_OPENSSL_KEY", key)
        .env("DANYWHERE_OWN_OPENSSL_EXPECT", expect);
    for (name, value) in env {
        child.env(name, value);
    }
    let output = child.output().unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success() && said.contains("1 passed"), said)
}

#[test]
fn https_with_a_certificate_of_its_own_through_ssl_cert_file_and_dir() {
    let dir = tempfile::tempdir().unwrap();
    let (cert_pem, key_pem, hashed) = certificate_of_its_own();
    let cert = dir.path().join("own-authority.pem");
    let key = dir.path().join("own-key.pem");
    let folder = dir.path().join("certs");
    std::fs::write(&cert, &cert_pem).unwrap();
    std::fs::write(&key, &key_pem).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(hashed), &cert_pem).unwrap();

    let (passed, said) =
        in_a_process_of_its_own(&[("SSL_CERT_FILE", &cert)], "answered", &cert, &key);
    assert!(passed, "through SSL_CERT_FILE:\n{said}");

    let (passed, said) =
        in_a_process_of_its_own(&[("SSL_CERT_DIR", &folder)], "answered", &cert, &key);
    assert!(passed, "through SSL_CERT_DIR:\n{said}");

    let (passed, said) = in_a_process_of_its_own(&[], "refused", &cert, &key);
    assert!(passed, "with the system's certificates alone:\n{said}");
}

/// The libraries this process has mapped whose names say OpenSSL.
fn openssl_libraries_mapped() -> Vec<String> {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let mut found: Vec<String> = maps
        .lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            name.starts_with("libssl.so") || name.starts_with("libcrypto.so")
        })
        .map(str::to_string)
        .collect();
    found.dedup();
    found
}

/// An HTTPS server on 127.0.0.1 with the certificate, answering every request
/// below its own path with a model list; counts the requests it answered.
/// Returns its base address with that path. It stays a TLS server of its own
/// rather than `llm_test_server::http_server`, which speaks plain HTTP, but
/// keeps its rules: another test's request that reaches its port (another
/// path) is dropped unanswered, and each connection is read on a thread of
/// its own with a time limit, so one that says nothing holds no other up.
fn serve(cert: &str, key: &str) -> (String, Arc<AtomicUsize>) {
    let mut acceptor = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls()).unwrap();
    acceptor
        .set_private_key_file(key, SslFiletype::PEM)
        .unwrap();
    acceptor.set_certificate_chain_file(cert).unwrap();
    let acceptor = Arc::new(acceptor.build());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let path = format!("/test-server-{}", std::process::id());
    let base = format!("https://127.0.0.1:{port}{path}");
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let acceptor = Arc::clone(&acceptor);
            let counted = Arc::clone(&counted);
            let path = path.clone();
            std::thread::spawn(move || {
                let limit = Some(Duration::from_secs(10));
                if stream.set_read_timeout(limit).is_err()
                    || stream.set_write_timeout(limit).is_err()
                {
                    return;
                }
                let Ok(mut tls) = acceptor.accept(stream) else {
                    return;
                };
                let mut request = Vec::new();
                let mut buffer = [0_u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match tls.read(&mut buffer) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buffer[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&request);
                let target = text.split(' ').nth(1).unwrap_or_default();
                if !target.starts_with(&format!("{path}/")) {
                    return;
                }
                counted.fetch_add(1, Ordering::SeqCst);
                let body = format!(r#"{{"data":[{{"id":"{MODEL}"}}]}}"#);
                let _ = write!(
                    tls,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.shutdown();
            });
        }
    });
    (base, requests)
}

#[test]
#[ignore = "run in a process of its own by https_with_a_certificate_of_its_own_through_ssl_cert_file_and_dir"]
fn a_request_in_a_process_of_its_own() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let (base, requests) = serve(
        &var("DANYWHERE_OWN_OPENSSL_CERT"),
        &var("DANYWHERE_OWN_OPENSSL_KEY"),
    );
    let mut provider = get_default_settings()
        .post_process_providers
        .into_iter()
        .find(|provider| provider.id == "custom")
        .expect("the provider Custom");
    provider.base_url = format!("{base}/v1");

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let models = runtime.block_on(fetch_models(
        &provider,
        String::new(),
        Duration::from_secs(10),
        &danywhere_core::post_process_effort::EffortMemory::new(),
    ));

    // The TLS that just ran is the one built in: nothing of the system's.
    assert_eq!(openssl_libraries_mapped(), Vec::<String>::new());
    match var("DANYWHERE_OWN_OPENSSL_EXPECT").as_str() {
        "answered" => {
            assert_eq!(models, Ok(vec![MODEL.to_string()]));
            assert_eq!(requests.load(Ordering::SeqCst), 1);
        }
        "refused" => {
            let error = models.expect_err("a certificate nobody trusts");
            assert!(
                error.contains("certificate verify failed"),
                "refused for another reason: {error}"
            );
            assert_eq!(requests.load(Ordering::SeqCst), 0);
        }
        other => panic!("unknown expectation {other}"),
    }
}
