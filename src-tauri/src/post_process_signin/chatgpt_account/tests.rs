use super::*;
use crate::post_process_signin::session::{RefreshLock, SessionStore};
use crate::post_process_signin::test_support::*;
use crate::post_process_signin::token_client::token_client;
use crate::post_process_signin::vault;
use danywhere_core::post_process_setup::{post_process_ready, with_defaults, Readiness};
use danywhere_core::settings::PostProcessMode;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[test]
fn a_forgotten_client_makes_the_next_sign_in_register_anew() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    store_chatgpt_sign_in(&vault, &mut settings, &chatgpt_session()).unwrap();
    let (client, _, _) = chatgpt_identity_from(&vault, &mut settings).unwrap();
    assert_eq!(client.as_deref(), Some(ISSUED));
    forget_chatgpt_client(&vault).expect("forgets");
    let (client, _, _) = chatgpt_identity_from(&vault, &mut settings).unwrap();
    assert_eq!(client, None, "a first registration again");
}

#[test]
fn a_chatgpt_sign_in_sets_up_the_plan_in_the_defaults_and_makes_it_usable() {
    let mut settings = new_install();
    apply_chatgpt_sign_in(&mut settings).expect("applies");
    let layer = with_defaults(&settings);
    assert!(settings.chatgpt_signed_in);
    assert_eq!(layer.post_process_provider_id, "chatgpt");
    assert_eq!(
        defaults_entry(&settings, "models", "chatgpt").as_deref(),
        Some(chatgpt::DEFAULT_MODEL)
    );
    assert_eq!(
        defaults_entry(&settings, "efforts", "chatgpt").as_deref(),
        Some(chatgpt::DEFAULT_EFFORT)
    );
    assert_eq!(post_process_ready(&layer), Readiness::Ready);
    assert_eq!(layer.post_process_mode, PostProcessMode::WithInstructionKey);
    assert!(!danywhere_core::prompt_library::requested(&layer).is_empty());
    // The profile that follows the defaults post-processes with it too.
    assert_eq!(
        settings.profiles[0].values.post_process_provider_id,
        "chatgpt"
    );
}

#[test]
fn after_a_chatgpt_sign_in_the_settings_hold_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    store_chatgpt_sign_in(&vault, &mut settings, &chatgpt_session()).expect("stores");
    let sent = serde_json::to_string(&settings).unwrap();
    for secret in [
        "chatgpt-access-secret-1",
        "chatgpt-refresh-secret-1",
        "user-subject-secret",
        "someone@example.com",
        "access_token",
        "refresh_token",
    ] {
        assert!(!sent.contains(secret), "{secret} in the settings");
    }
    let kept = vault.load();
    assert_eq!(kept.chatgpt_client_id.as_deref(), Some(ISSUED));
    let session = kept.chatgpt().expect("the session is in the file");
    assert_eq!(session.refresh_token, "chatgpt-refresh-secret-1");
    assert!(settings.chatgpt_signed_in);
}

#[test]
fn the_host_id_is_made_once_and_the_client_id_comes_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    let (client, host_id, made) = chatgpt_identity_from(&vault, &mut settings).unwrap();
    assert_eq!(client, None);
    assert!(made);
    assert!(host_id.starts_with("urn:uuid:"), "{host_id}");
    assert_eq!(
        settings.chatgpt_host_id.as_ref().map(|id| id.0.clone()),
        Some(host_id.clone())
    );
    vault
        .update(|secrets| secrets.chatgpt_client_id = Some(ISSUED.to_string()))
        .unwrap();
    let (client, again, made) = chatgpt_identity_from(&vault, &mut settings).unwrap();
    assert_eq!(client.as_deref(), Some(ISSUED));
    assert_eq!(again, host_id);
    assert!(!made);
}

#[test]
fn an_ended_chatgpt_sign_in_keeps_client_and_host_id() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    let (_, host_id, _) = chatgpt_identity_from(&vault, &mut settings).unwrap();
    store_chatgpt_sign_in(&vault, &mut settings, &chatgpt_session()).unwrap();
    end_chatgpt_sign_in(&vault, &mut settings).expect("ends");
    assert!(!settings.chatgpt_signed_in);
    let kept = vault.load();
    assert!(kept.chatgpt().is_none(), "the tokens are gone");
    assert_eq!(kept.chatgpt_client_id.as_deref(), Some(ISSUED));
    assert_eq!(
        settings.chatgpt_host_id.as_ref().map(|id| id.0.clone()),
        Some(host_id)
    );
    assert_eq!(
        post_process_ready(&with_defaults(&settings)),
        Readiness::SignIn
    );
    let text = std::fs::read_to_string(vault.path()).unwrap();
    assert!(!text.contains("chatgpt-refresh-secret-1"), "{text}");
}

// --- signing out of ChatGPT ------------------------------------------------

/// OpenAI's discovery document naming a revocation endpoint on the fake
/// server, and the revocation answering `revoke_status`.
fn revocation_handler(base: Arc<Mutex<String>>, revoke_status: &'static str) -> Handler {
    Arc::new(move |seen: &Seen| {
        match seen.line.as_str() {
        "GET /.well-known/openid-configuration" => (
            "200 OK".to_string(),
            json!({
                "issuer": base.lock().unwrap().clone(),
                "token_endpoint": format!("{}/api/accounts/oauth/token", base.lock().unwrap()),
                "revocation_endpoint": format!("{}/api/accounts/oauth/revoke", base.lock().unwrap()),
            })
            .to_string(),
        ),
        "POST /api/accounts/oauth/revoke" => (revoke_status.to_string(), String::new()),
        _ => ("404 Not Found".to_string(), "{}".to_string()),
    }
    })
}

fn signed_in_vault() -> (tempfile::TempDir, Vault, AppSettings) {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    store_chatgpt_sign_in(&vault, &mut settings, &chatgpt_session()).unwrap();
    (dir, vault, settings)
}

#[tokio::test]
async fn signing_out_of_chatgpt_revokes_the_refresh_token_before_forgetting_it() {
    let base = Arc::new(Mutex::new(String::new()));
    let (url, seen) = serve(revocation_handler(base.clone(), "200 OK")).await;
    *base.lock().unwrap() = url.clone();
    let (_dir, vault, mut settings) = signed_in_vault();

    let discovery = format!("{url}/.well-known/openid-configuration");
    assert_eq!(
        revoke_chatgpt_session(&vault, &discovery, Duration::from_secs(5)).await,
        Some(true)
    );
    assert_eq!(
        lines(&seen),
        vec![
            "GET /.well-known/openid-configuration",
            "POST /api/accounts/oauth/revoke"
        ]
    );
    let form = query_of(&format!("http://x/?{}", seen.lock().unwrap()[1].body));
    assert_eq!(
        form.get("token").map(String::as_str),
        Some("chatgpt-refresh-secret-1")
    );
    assert_eq!(
        form.get("token_type_hint").map(String::as_str),
        Some("refresh_token")
    );
    assert_eq!(form.get("client_id").map(String::as_str), Some(ISSUED));
    // The session was still here while it was revoked; then it goes.
    assert!(vault.load().chatgpt().is_some());
    end_chatgpt_sign_in(&vault, &mut settings).unwrap();
    assert!(vault.load().chatgpt().is_none());
}

#[tokio::test]
async fn a_revocation_openai_refuses_or_never_gets_still_signs_out_here() {
    let base = Arc::new(Mutex::new(String::new()));
    let (url, seen) = serve(revocation_handler(base.clone(), "503 Service Unavailable")).await;
    *base.lock().unwrap() = url.clone();
    let (_dir, vault, mut settings) = signed_in_vault();
    let discovery = format!("{url}/.well-known/openid-configuration");
    assert_eq!(
        revoke_chatgpt_session(&vault, &discovery, Duration::from_secs(5)).await,
        Some(false)
    );
    assert_eq!(lines(&seen).len(), 2);
    // Nobody listens there.
    let gone = "http://127.0.0.1:9/.well-known/openid-configuration";
    assert_eq!(
        revoke_chatgpt_session(&vault, gone, Duration::from_secs(2)).await,
        Some(false)
    );
    end_chatgpt_sign_in(&vault, &mut settings).unwrap();
    assert!(vault.load().chatgpt().is_none());
    assert!(!settings.chatgpt_signed_in);
}

#[tokio::test]
async fn without_a_chatgpt_session_nothing_is_revoked() {
    let base = Arc::new(Mutex::new(String::new()));
    let (url, seen) = serve(revocation_handler(base.clone(), "200 OK")).await;
    *base.lock().unwrap() = url.clone();
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let discovery = format!("{url}/.well-known/openid-configuration");
    assert_eq!(
        revoke_chatgpt_session(&vault, &discovery, Duration::from_secs(5)).await,
        None
    );
    assert!(lines(&seen).is_empty(), "{:?}", lines(&seen));
}

// --- review of 2026-11-27: the outcome of signing out, and N2 -------------

#[test]
fn the_disconnect_outcome_reads_as_the_frontend_expects() {
    for (confirmed, expected) in [
        (Some(true), json!(true)),
        (Some(false), json!(false)),
        (None, Value::Null),
    ] {
        assert_eq!(
            serde_json::to_value(DisconnectOutcome {
                revoke_confirmed: confirmed
            })
            .unwrap(),
            json!({ "revoke_confirmed": expected })
        );
    }
}

#[tokio::test]
async fn signing_out_says_whether_openai_confirmed_the_end() {
    let base = Arc::new(Mutex::new(String::new()));
    let (url, _seen) = serve(revocation_handler(base.clone(), "200 OK")).await;
    *base.lock().unwrap() = url.clone();
    let discovery = format!("{url}/.well-known/openid-configuration");
    let (_dir, vault, mut settings) = signed_in_vault();
    let refresh = RefreshLock::default();
    let outcome = sign_out_chatgpt(&refresh, &vault, &discovery, Duration::from_secs(5), || {
        end_chatgpt_sign_in(&vault, &mut settings)
    })
    .await
    .expect("signs out");
    assert_eq!(outcome.revoke_confirmed, Some(true));
    assert!(vault.load().chatgpt().is_none());
    assert!(!settings.chatgpt_signed_in);
    // Nothing stored any more: nothing to confirm.
    let outcome = sign_out_chatgpt(&refresh, &vault, &discovery, Duration::from_secs(5), || {
        end_chatgpt_sign_in(&vault, &mut settings)
    })
    .await
    .expect("signs out");
    assert_eq!(outcome.revoke_confirmed, None);

    // OpenAI refuses: ended here only, and the user is told.
    let refused = Arc::new(Mutex::new(String::new()));
    let (url, _seen) = serve(revocation_handler(
        refused.clone(),
        "503 Service Unavailable",
    ))
    .await;
    *refused.lock().unwrap() = url.clone();
    let (_dir, vault, mut settings) = signed_in_vault();
    let outcome = sign_out_chatgpt(
        &refresh,
        &vault,
        &format!("{url}/.well-known/openid-configuration"),
        Duration::from_secs(5),
        || end_chatgpt_sign_in(&vault, &mut settings),
    )
    .await
    .expect("signs out here");
    assert_eq!(outcome.revoke_confirmed, Some(false));
    assert!(vault.load().chatgpt().is_none());
}

/// The sign-in's file as the requests' session store, as the app's.
struct VaultStore<'a>(&'a Vault, RefreshLock);

impl SessionStore for VaultStore<'_> {
    fn refresh_lock(&self) -> &RefreshLock {
        &self.1
    }
    fn load(&self) -> Option<ChatGptSession> {
        self.0.load().chatgpt()
    }
    fn save(&self, session: &ChatGptSession) -> Result<(), String> {
        self.0
            .update(|secrets| secrets.chatgpt_session = Some(session.into()))
    }
    fn expire(&self) {
        let _ = self.0.update(|secrets| secrets.chatgpt_session = None);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signing_out_waits_for_a_refresh_and_revokes_its_new_token() {
    // The token endpoint says when the refresh's request has reached it,
    // and answers after a moment: from then on the refresh is under way
    // and holds the lock, and the sign-out comes while it runs. No head
    // start by the clock stands in for that.
    let renewed = json!({
        "access_token": "access-2", "refresh_token": "refresh-2",
        "token_type": "Bearer", "expires_in": 3600, "scope": PLAN_SCOPES,
    })
    .to_string();
    let under_way = Arc::new(tokio::sync::Notify::new());
    let reached = under_way.clone();
    let (token_base, _) = serve(Arc::new(move |_| {
        reached.notify_one();
        std::thread::sleep(Duration::from_millis(400));
        ("200 OK".to_string(), renewed.clone())
    }))
    .await;
    let base = Arc::new(Mutex::new(String::new()));
    let (url, seen) = serve(revocation_handler(base.clone(), "200 OK")).await;
    *base.lock().unwrap() = url.clone();
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::new(dir.path().join(vault::FILE_NAME));
    let mut settings = new_install();
    let mut due = chatgpt_session();
    due.expires_at = now() + 60;
    store_chatgpt_sign_in(&vault, &mut settings, &due).unwrap();

    let store = VaultStore(&vault, RefreshLock::default());
    let client = token_client().unwrap();
    let token_url = format!("{token_base}/api/accounts/oauth/token");
    let discovery = format!("{url}/.well-known/openid-configuration");
    let refresh = super::super::session::fresh_session(&store, &client, &token_url, now());
    let sign_out = async {
        under_way.notified().await;
        sign_out_chatgpt(
            store.refresh_lock(),
            &vault,
            &discovery,
            Duration::from_secs(5),
            || end_chatgpt_sign_in(&vault, &mut settings),
        )
        .await
    };
    let (renewed, outcome) = tokio::join!(refresh, sign_out);
    assert_eq!(renewed.expect("refreshed").refresh_token, "refresh-2");
    assert_eq!(outcome.expect("signed out").revoke_confirmed, Some(true));
    let revoked = seen
        .lock()
        .unwrap()
        .iter()
        .find(|seen| seen.line == "POST /api/accounts/oauth/revoke")
        .cloned()
        .expect("revoked");
    assert_eq!(
        query_of(&format!("http://x/?{}", revoked.body))
            .get("token")
            .map(String::as_str),
        Some("refresh-2"),
        "the renewed token is the one that lives"
    );
    assert!(vault.load().chatgpt().is_none(), "no session left behind");
    assert!(!settings.chatgpt_signed_in);
}

#[test]
fn a_way_that_replaces_chatgpt_leaves_its_session_behind() {
    let (_dir, _vault, settings) = signed_in_vault();
    assert!(!leaves_chatgpt_behind(&settings, true), "still in use");
    let mut replaced = settings.clone();
    danywhere_core::post_process_setup::apply_setup_choice(
        &mut replaced,
        &SetupChoice {
            provider_id: "groq".to_string(),
            model: Some("openai/gpt-oss-120b".to_string()),
            api_key: Some("gsk-test-key".to_string()),
            effort: None,
        },
    )
    .unwrap();
    assert!(leaves_chatgpt_behind(&replaced, true));
    assert!(!leaves_chatgpt_behind(&replaced, false), "nothing stored");
    // A profile that still post-processes through the plan keeps it.
    let mut kept = replaced.clone();
    kept.profiles[0].values.post_process_provider_id = "chatgpt".to_string();
    assert!(!leaves_chatgpt_behind(&kept, true));
}
