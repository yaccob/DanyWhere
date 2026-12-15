//! DanyWhere: the app's side of the browser sign-in
//! (`post_process_signin::app_side::SignInAppPorts`): the stored settings,
//! the effects of changed settings, the sign-in's event and the window in front. The app keeps it
//! in Tauri's state from the start (`lib.rs`).

use crate::app_ports::AppSide;
use crate::post_process_signin::app_side::{SettingsChange, SignInAppPorts};
use danywhere_core::events::{CoreEvent, EventSink, SignInFinished};
use danywhere_core::settings::AppSettings;

impl SignInAppPorts for AppSide {
    fn settings(&self) -> AppSettings {
        crate::settings_store::get_settings(&self.0)
    }

    fn update_settings(
        &self,
        change: SettingsChange<'_>,
    ) -> Result<(AppSettings, AppSettings), String> {
        crate::settings_store::update_settings(&self.0, change)
    }

    fn settings_changed(&self, before: &AppSettings, after: &AppSettings) {
        danywhere_core::profile_effects::apply(self, before, after);
    }

    fn sign_in_finished(&self, event: SignInFinished) {
        self.send(CoreEvent::SignInFinished(event));
    }

    fn show_main_window(&self) {
        crate::app_ports::main_window::show_main_window(&self.0);
    }
}

// What a dictation after an OpenRouter sign-in sends: the sign-in's part is
// in `post_process_signin::openrouter_account`'s tests, this is the app's
// post-processing with the settings it leaves (review of 2026-11-27, H1 and
// M1).
#[cfg(test)]
mod tests {
    use crate::post_process_signin::completion::{
        openrouter_model, OpenRouterSignedIn, OpenRouterState,
    };
    use crate::post_process_signin::openrouter::{self, KeyInfo};
    use crate::post_process_signin::openrouter_account::{
        apply_openrouter_sign_in, drop_retired_free_models,
    };
    use crate::post_process_signin::sign_ins::SignInIntent;
    use danywhere_core::post_process_setup::with_defaults;
    use danywhere_core::profile_layers;
    use danywhere_core::profile_layers::Scope;
    use danywhere_core::settings::{get_default_settings, AppSettings, PostProcessMode};
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// The free models the sign-in found.
    const FREE: [&str; 2] = [
        "nvidia/nemotron-3.5-super-vl:free",
        "inclusionai/ling-3.2-flash:free",
    ];

    /// A new installation's settings (the defaults never post-process)
    /// after an OpenRouter sign-in for `intent`, on an account on the free
    /// tier or with credit.
    fn signed_in(intent: SignInIntent, free_tier: bool) -> AppSettings {
        signed_in_with(intent, free_tier, &FREE)
    }

    /// [`signed_in`] where the sign-in found `free`.
    fn signed_in_with(intent: SignInIntent, free_tier: bool, free: &[&str]) -> AppSettings {
        let mut settings = get_default_settings();
        danywhere_core::profiles::ensure_profiles(&mut settings);
        profile_layers::set_value(
            &mut settings,
            &Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(PostProcessMode::Never).unwrap(),
        )
        .unwrap();
        let free_models: Vec<String> = free.iter().map(|model| model.to_string()).collect();
        let signed_in = OpenRouterSignedIn {
            key: "sk-or-v1-key-for-the-test".to_string(),
            state: OpenRouterState {
                info: KeyInfo {
                    free_tier,
                    limit_usd: Some(10.0),
                    usage_usd: 0.0,
                    label: None,
                    limit_remaining_usd: Some(10.0),
                    free_requests_remaining: Some(50),
                },
                model: openrouter_model(Some(intent), free_tier, &free_models),
                free_models,
                intent: Some(intent),
            },
        };
        apply_openrouter_sign_in(&mut settings, &signed_in, 1).unwrap();
        settings
    }

    /// Answers one chat completion request with a polished text; hands its
    /// request line and body over.
    fn serve_chat() -> (String, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (seen, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 8192];
            loop {
                let n = stream.read(&mut buffer).unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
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
                    let first = text.lines().next().unwrap_or("");
                    let line = first.rsplit_once(' ').map_or(first, |(line, _)| line);
                    let _ = seen.send((line.to_string(), text[end + 4..].to_string()));
                    break;
                }
            }
            let reply =
                json!({"choices": [{"message": {"content": "{\"transcription\":\"Polished.\"}"}}]})
                    .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = stream.write_all(response.as_bytes());
        });
        (format!("http://{address}"), heard)
    }

    /// Post-processes "hello there" with `settings`' defaults, OpenRouter
    /// pointed at a fake server; returns the request's body.
    fn dictation_body(settings: &AppSettings) -> Value {
        let (chat, heard) = serve_chat();
        let mut layer = with_defaults(settings);
        layer
            .post_process_provider_mut("openrouter")
            .expect("OpenRouter is a provider")
            .base_url = format!("{chat}/api/v1");
        let processed =
            danywhere_core::runtime::block_on(crate::actions::process_transcription_with_settings(
                &layer,
                "hello there",
                None,
                true,
                &[],
                None,
                |_| None,
            ));
        assert_eq!(
            processed.post_processed_text.as_deref(),
            Some("Polished."),
            "{:?}",
            processed.post_process_failure
        );
        let (line, body) = heard.recv().expect("a request");
        assert_eq!(line, "POST /api/v1/chat/completions");
        serde_json::from_str(&body).expect("a JSON body")
    }

    #[test]
    fn after_the_credit_way_on_the_free_tier_a_dictation_never_sends_a_free_model() {
        let body = dictation_body(&signed_in(SignInIntent::Credit, true));
        // The paid model, no free fallback, no data kept.
        assert_eq!(body["model"], openrouter::PAID_MODEL);
        assert!(body.get("models").is_none(), "{body}");
        assert_eq!(body["provider"]["data_collection"], "deny");
        assert!(!body.to_string().contains(":free"), "{body}");
    }

    #[test]
    fn after_the_free_way_on_an_account_with_credit_a_dictation_keeps_the_free_models() {
        let body = dictation_body(&signed_in(SignInIntent::Free, false));
        assert_eq!(body["model"], FREE[0]);
        assert_eq!(body["models"], json!(FREE));
        assert!(body.get("provider").is_none(), "{body}");
    }

    // ERNIE 5.5 Flash is no longer free at OpenRouter and no longer asked
    // (the user, 2026-12-07). An installation that signed in while it was
    // the first free model (0.6.0 to 0.9.4) stored it as the model and at
    // the head of the models to try; the app's start takes it out
    // (`drop_retired_free_models`), and the dictation asks the next ones.
    #[test]
    fn a_dictation_after_a_sign_in_from_before_ernie_left_no_longer_asks_ernie() {
        const ERNIE: &str = "baidu/ernie-5.5-flash-preview:free";
        const PARTICLE: &str = "particle-ai/particle-1:free";
        const NEMOTRON: &str = "nvidia/nemotron-3.5-super-vl:free";
        let mut settings = signed_in_with(SignInIntent::Free, true, &[ERNIE, PARTICLE, NEMOTRON]);
        drop_retired_free_models(&mut settings).expect("the stored connection is cleaned");
        let body = dictation_body(&settings);
        assert_eq!(body["model"], PARTICLE);
        assert_eq!(body["models"], json!([PARTICLE, NEMOTRON]));
        assert!(!body.to_string().contains("ernie-5.5"), "{body}");
        assert!(body.get("provider").is_none(), "{body}");
    }
}
