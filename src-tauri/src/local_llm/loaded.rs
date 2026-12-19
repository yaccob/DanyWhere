//! DanyWhere: whether the local model is loaded now, without waiting for
//! anything, and its start in the background for the next request: the
//! word lists' check asks the first and, where it isn't, begins the second
//! instead of waiting for a start whose limit would come on top of its own
//! (`word_list_check::AskProvider::ready_now`).

use super::catalog::{self, LocalModel};
use super::{activity, model_path, resolve, server, Asker, Paths, PATHS, SERVER};
use danywhere_core::settings::PostProcessProvider;

/// Whether the local model `model_id` stands for ([`catalog::chosen`]) is
/// loaded now and answers at once, without a start first. Asks nothing and
/// waits for nothing: the word lists' check, whose limit a start's own
/// limit would come on top of, doesn't wait for one
/// (`word_list_check::AskProvider::ready_now`).
pub fn loaded_now(model_id: &str) -> bool {
    loaded_with(SERVER.get(), PATHS.get(), catalog::models(), model_id)
}

/// [`loaded_now`] with the server, the paths and the models passed in.
pub(super) fn loaded_with(
    server: Option<&server::LocalServer>,
    paths: Option<&Paths>,
    models: &[LocalModel],
    model_id: &str,
) -> bool {
    let (Some(server), Some(paths)) = (server, paths) else {
        return false;
    };
    let file = model_path(&paths.models_dir, catalog::chosen(models, Some(model_id)));
    activity::of_model(&server.activity_at(std::time::Instant::now()), &file)
        == activity::LocalModelActivity::Ready
}

/// Starts the local model `model_id` stands for in the background, for the
/// next request; nobody waits for it, as for a warm-up's.
pub fn start_for_next(provider: &PostProcessProvider, model_id: &str) {
    let provider = provider.clone();
    let model_id = model_id.to_string();
    danywhere_core::runtime::spawn(async move {
        if let Err(error) = resolve(&provider, "", &model_id, Asker::WarmUp).await {
            log::info!("The local model didn't start for the next dictation: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::server::testing::{Behaviour, FakeLauncher};
    use super::super::tests::{downloaded, provider};
    use super::super::{resolve_with, BASE_URL, PROVIDER_ID};
    use super::*;
    use std::time::Duration;

    // The word lists' check doesn't wait for the local model's start: it
    // asks whether the model is loaded now, which waits for nothing.
    #[tokio::test]
    async fn the_model_counts_as_loaded_only_once_its_server_answers() {
        let dir = tempfile::tempdir().unwrap();
        let paths = downloaded(dir.path());
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let server = server::LocalServer::new(Box::new(launcher), Duration::from_secs(10));
        let models = catalog::models();
        assert!(!loaded_with(
            Some(&server),
            Some(&paths),
            models,
            "gemma-4-12b"
        ));
        assert!(!loaded_with(None, Some(&paths), models, "gemma-4-12b"));
        resolve_with(
            Some(&server),
            Some(&paths),
            true,
            models,
            &provider(PROVIDER_ID, BASE_URL),
            "",
            "gemma-4-12b",
            Asker::WarmUp,
        )
        .await
        .unwrap();
        assert!(loaded_with(
            Some(&server),
            Some(&paths),
            models,
            "gemma-4-12b"
        ));
        // A blank id stands for the suggested model, as for a request.
        let suggested = catalog::chosen(models, Some("")).id;
        assert_eq!(
            loaded_with(Some(&server), Some(&paths), models, ""),
            suggested == "gemma-4-12b"
        );
        // Another model isn't the one loaded.
        let other = models
            .iter()
            .find(|model| model.id != "gemma-4-12b")
            .expect("another model");
        assert!(!loaded_with(Some(&server), Some(&paths), models, other.id));
        server.stop().await;
        assert!(!loaded_with(
            Some(&server),
            Some(&paths),
            models,
            "gemma-4-12b"
        ));
    }
}
