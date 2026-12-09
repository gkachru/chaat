//! The service backend's part of the local model server settings: the API
//! key in the credential store, and the model list and connection test.
//! Errors are fixed texts; nothing from a response, no key and no URL is
//! logged or reported.

use std::sync::Arc;

use crate::llm::{self, ApiKey, Resolver};
use crate::secrets::{LLM_KEY, SecretStore};

/// Stores the key, or removes it (`None`). Blocking: run it off the
/// interface thread. Returns whether the credential store took it.
pub(super) fn save_key(secrets: &dyn SecretStore, key: Option<ApiKey>) -> bool {
    let result = match key {
        Some(key) => secrets.write(LLM_KEY, &key.0),
        None => secrets.delete(LLM_KEY),
    };
    if result.is_err() {
        log::warn!("could not save the model server key");
    }
    result.is_ok()
}

/// The stored key, if there is one. Blocking.
fn read_key(secrets: &dyn SecretStore) -> Option<String> {
    secrets
        .read(LLM_KEY)
        .ok()
        .flatten()
        .filter(|k| !k.is_empty())
}

async fn key(secrets: &Arc<dyn SecretStore>) -> Option<String> {
    let secrets = Arc::clone(secrets);
    tokio::task::spawn_blocking(move || read_key(secrets.as_ref()))
        .await
        .ok()
        .flatten()
}

/// The models the server at `base` offers.
pub(super) async fn models(
    secrets: &Arc<dyn SecretStore>,
    base: &str,
    resolver: &Resolver,
) -> Result<Vec<String>, String> {
    let key = key(secrets).await;
    llm::models(base, key.as_deref(), resolver)
        .await
        .map_err(|error| error.text())
}

/// Checks the connection to the server at `base`.
pub(super) async fn test(
    secrets: &Arc<dyn SecretStore>,
    base: &str,
    model: &str,
    resolver: &Resolver,
) -> Result<(), String> {
    let key = key(secrets).await;
    llm::test(base, key.as_deref(), Some(model), resolver)
        .await
        .map_err(|error| error.text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn the_key_is_saved_and_removed_in_the_credential_store() {
        let store = MemoryStore::default();
        assert!(save_key(&store, Some(ApiKey("sekret".into()))));
        assert_eq!(read_key(&store).as_deref(), Some("sekret"));
        assert!(save_key(&store, None));
        assert_eq!(read_key(&store), None);
    }

    #[tokio::test]
    async fn the_stored_key_goes_to_the_server_as_a_bearer_token() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(header("authorization", "Bearer sekret"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"data": [{"id": "m"}]})),
            )
            .mount(&server)
            .await;
        let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let base = format!("{}/v1", server.uri());
        let resolver = llm::system_resolver();
        assert_eq!(
            models(&store, &base, &resolver).await,
            Err("The model server answered HTTP 404.".to_owned()),
            "no key stored: no bearer header, so the mock does not match"
        );
        store.write(LLM_KEY, "sekret").unwrap();
        assert_eq!(
            models(&store, &base, &resolver).await,
            Ok(vec!["m".to_owned()])
        );
    }

    #[tokio::test]
    async fn a_remote_address_is_refused_before_any_request() {
        let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let error = test(
            &store,
            "https://api.example.com/v1",
            "m",
            &llm::system_resolver(),
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Chaat only talks to a model on this computer");
    }
}
