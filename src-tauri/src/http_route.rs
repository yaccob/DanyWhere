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

/// The system's proxy exceptions, read once, as reqwest reads the proxy
/// itself once, when the shared client is built: a change in the settings
/// takes effect at the app's next start.
fn system_exceptions() -> &'static ProxyExceptions {
    static EXCEPTIONS: OnceLock<ProxyExceptions> = OnceLock::new();
    EXCEPTIONS.get_or_init(|| {
        ProxyExceptions::parse(&danywhere_platform::system_proxy::proxy_exceptions())
    })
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
    use crate::llm_client::ReasoningRequest;
    use danywhere_core::post_process_setup::SetupProbe;
    use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn an_address_on_this_computer_is_asked_directly() {
        for url in [
            crate::local_llm::BASE_URL,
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

    // ---- What reaches a proxy -----------------------------------------------
    //
    // A proxy is read from the environment when a client is built, and the
    // environment belongs to the whole process. So the requests are sent by
    // a child: this test binary, started again with the proxy variables set
    // and only `child_asks_as_the_app_does` to run. The "proxy" and the
    // "server on this computer" are two listeners of the parent's that
    // keep each request's first line.

    /// Where the child finds the server on this computer.
    const TARGET_VARIABLE: &str = "DANYWHERE_TEST_ROUTE_TARGET";
    const CHILD_TEST: &str = "http_route::tests::child_asks_as_the_app_does";
    /// What the child's line with the paths its helper stand-in saw starts
    /// with.
    const HELPER_SAW: &str = "helper-saw:";
    /// An answer that suits every request the child sends: a chat
    /// completion, a message in Anthropic's format, a model list and
    /// Ollama's tags.
    const ANSWER: &str = concat!(
        r#"{"choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"#,
        r#""content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","#,
        r#""data":[{"id":"model"}],"models":[{"name":"model"}]}"#
    );
    const LIMIT: Duration = Duration::from_secs(10);

    /// A listener that answers every request with [`ANSWER`] and keeps its
    /// method and target ("POST /v1/chat/completions"; a proxy is asked
    /// with the whole address, "POST http://host/v1/chat/completions").
    struct Recorder {
        address: SocketAddr,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl Recorder {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let record = seen.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else {
                        return;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut request = Vec::new();
                    let mut buffer = [0_u8; 8192];
                    loop {
                        let read = stream.read(&mut buffer).unwrap_or(0);
                        if read == 0 {
                            break;
                        }
                        request.extend_from_slice(&buffer[..read]);
                        let text = String::from_utf8_lossy(&request);
                        let Some(end) = text.find("\r\n\r\n") else {
                            continue;
                        };
                        let length = text[..end]
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&request);
                    let mut words = text.split_whitespace();
                    if let (Some(method), Some(target)) = (words.next(), words.next()) {
                        record.lock().unwrap().push(format!("{method} {target}"));
                    }
                    let response = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{ANSWER}",
                        ANSWER.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
            });
            Self { address, seen }
        }

        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    fn custom(base_url: &str) -> PostProcessProvider {
        PostProcessProvider {
            id: "custom".to_string(),
            label: "Custom".to_string(),
            base_url: base_url.to_string(),
            allow_base_url_edit: true,
            models_endpoint: None,
            supports_structured_output: true,
            api_format: PostProcessApiFormat::OpenAi,
        }
    }

    /// The address every proxied request of the child names: one no
    /// resolver knows, so nothing leaves this computer even if the proxy
    /// were passed by.
    const ELSEWHERE: &str = "http://provider.example.invalid/v1";

    /// Servers in the local network, one of each kind `proxy_bypass` names,
    /// at addresses and names that answer nowhere (port 9, discard).
    const LOCAL_NETWORK: [&str; 10] = [
        "http://10.255.255.254:9/v1",
        "http://172.31.255.254:9/v1",
        "http://192.168.255.254:9/v1",
        "http://169.254.255.254:9/v1",
        "http://100.127.255.254:9/v1",
        "http://[fd00::dead:beef]:9/v1",
        "http://[fe80::dead:beef]:9/v1",
        "http://danywhere-proxy-probe.local:9/v1",
        "http://danywhere-proxy-probe.home.arpa:9/v1",
        "http://danywhere-proxy-probe:9/v1",
    ];
    /// A public address (TEST-NET-3, never routed): through the proxy.
    const PUBLIC_ADDRESS: &str = "http://203.0.113.5:9/v1";
    /// How long the child gives a request to the local network: a request
    /// through the proxy, a listener on this computer, has reached it by
    /// then.
    const A_MOMENT: Duration = Duration::from_millis(1500);

    /// Asks the way the app does, when started by
    /// `requests_to_this_computer_never_reach_a_proxy`; does nothing in an
    /// ordinary test run.
    #[tokio::test]
    async fn child_asks_as_the_app_does() {
        let Ok(target) = std::env::var(TARGET_VARIABLE) else {
            return;
        };
        let key = || "sk-test".to_string();
        let plain = ReasoningRequest::default();
        let here = custom(&format!("{target}/v1"));

        // Post-processing, plain and with a system prompt and a schema (the
        // request the local model's helper gets).
        crate::llm_client::send_chat_completion(&here, key(), "model", "hello".to_string(), &plain)
            .await
            .expect("post-processing");
        crate::llm_client::send_chat_completion_with_schema(
            &here,
            key(),
            "model",
            "hello".to_string(),
            Some("Clean up.".to_string()),
            Some(serde_json::json!({ "type": "object" })),
            &plain,
        )
        .await
        .expect("structured post-processing");
        // A server of the user's own that speaks Anthropic's format.
        let anthropic = PostProcessProvider {
            api_format: PostProcessApiFormat::Anthropic,
            ..here.clone()
        };
        crate::llm_client::send_chat_completion(
            &anthropic,
            key(),
            "model",
            "hello".to_string(),
            &plain,
        )
        .await
        .expect("post-processing in Anthropic's format");
        // The warm-up at the start of a recording.
        crate::llm_client::send_warmup(&here, "sk-test", "model", None, LIMIT)
            .await
            .expect("the warm-up");
        // The model list, and the setup's list of Ollama's tags.
        crate::llm_client::fetch_models(&here, key(), LIMIT)
            .await
            .expect("the model list");
        crate::app_setup_probe::NetworkProbe
            .ollama_tags(&here, "sk-test", LIMIT)
            .await
            .expect("Ollama's tags");
        // The same server by its name.
        let by_name = custom(&format!(
            "http://localhost:{}/v1",
            target.rsplit(':').next().unwrap_or_default()
        ));
        crate::llm_client::send_chat_completion(
            &by_name,
            key(),
            "model",
            "hello".to_string(),
            &plain,
        )
        .await
        .expect("post-processing at localhost");

        // The local model's helper: its start waits for the readiness
        // answer, then a warm-up goes to the address it was started at.
        use crate::local_llm::server::testing::{server, Behaviour, FakeLauncher, HOST};
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(1));
        let asked = launcher.paths.clone();
        let helper = server(launcher, LIMIT);
        let endpoint = helper
            .ensure(
                std::path::Path::new(HOST),
                std::path::Path::new("/m/a.gguf"),
                crate::local_llm::Asker::Request,
            )
            .await
            .expect("the helper's start");
        crate::llm_client::send_warmup(
            &custom(&endpoint.base_url),
            &endpoint.api_key,
            "model",
            None,
            LIMIT,
        )
        .await
        .expect("the helper's warm-up");
        println!("{HELPER_SAW} {}", asked.lock().unwrap().join(" "));

        // Servers in the local network. None of these addresses answers
        // here, so a request that goes straight there fails or waits; the
        // child gives each a moment, in which one through the proxy would
        // have reached it, and goes on. What the proxy saw is the result.
        let in_the_network: Vec<PostProcessProvider> =
            LOCAL_NETWORK.iter().map(|url| custom(url)).collect();
        let attempts = in_the_network.iter().enumerate().map(|(index, server)| {
            let plain = &plain;
            async move {
                let request = async {
                    match index {
                        // The two other ways a client is built: the model
                        // list and the setup's Ollama probe.
                        0 => crate::llm_client::fetch_models(server, "sk-test".to_string(), LIMIT)
                            .await
                            .map(|_| ()),
                        1 => crate::app_setup_probe::NetworkProbe
                            .ollama_tags(server, "sk-test", LIMIT)
                            .await
                            .map(|_| ()),
                        _ => crate::llm_client::send_chat_completion(
                            server,
                            "sk-test".to_string(),
                            "model",
                            "hello".to_string(),
                            plain,
                        )
                        .await
                        .map(|_| ()),
                    }
                };
                let _ = tokio::time::timeout(A_MOMENT, request).await;
            }
        });
        futures_util::future::join_all(attempts).await;

        // A public address and a provider elsewhere still take the
        // system's way.
        crate::llm_client::send_chat_completion(
            &custom(PUBLIC_ADDRESS),
            key(),
            "model",
            "hello".to_string(),
            &plain,
        )
        .await
        .expect("post-processing at a public address, through the proxy");
        crate::llm_client::send_chat_completion(
            &custom(ELSEWHERE),
            key(),
            "model",
            "hello".to_string(),
            &plain,
        )
        .await
        .expect("post-processing elsewhere, through the proxy");
    }

    #[test]
    fn requests_to_this_computer_never_reach_a_proxy() {
        let proxy = Recorder::start();
        let target = Recorder::start();
        let proxy_url = format!("http://{}", proxy.address);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([CHILD_TEST, "--exact", "--nocapture", "--test-threads", "1"])
            .env(TARGET_VARIABLE, format!("http://{}", target.address))
            .env_remove("NO_PROXY")
            .env_remove("no_proxy");
        for name in [
            "HTTP_PROXY",
            "http_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
        ] {
            child.env(name, &proxy_url);
        }
        let output = child.output().expect("the child runs");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "the child failed:\n{stdout}\n{stderr}"
        );

        let helper_saw = stdout
            .lines()
            .find_map(|line| line.split_once(HELPER_SAW))
            .map(|(_, paths)| paths.trim().to_string())
            .unwrap_or_default();
        let through_proxy = proxy.seen();
        let at_target = target.seen();
        let report = format!(
            "through the proxy ({}): {through_proxy:#?}\nat the server on this computer ({}): {at_target:#?}\nat the helper's stand-in: {helper_saw}",
            through_proxy.len(),
            at_target.len(),
        );
        assert_eq!(
            through_proxy,
            vec![
                format!("POST {PUBLIC_ADDRESS}/chat/completions"),
                format!("POST {ELSEWHERE}/chat/completions"),
            ],
            "only the public address and the provider elsewhere go through the proxy\n{report}"
        );
        assert_eq!(
            at_target,
            vec![
                "POST /v1/chat/completions",
                "POST /v1/chat/completions",
                "POST /v1/messages",
                "POST /v1/chat/completions",
                "GET /v1/models",
                "GET /api/tags",
                "POST /v1/chat/completions",
            ],
            "{report}"
        );
        assert!(
            helper_saw.contains("/v1/chat/completions"),
            "the helper's warm-up reaches the helper\n{report}"
        );
    }
}
