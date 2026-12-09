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

/// What a summary request asks with.
pub(super) struct Ask<'a> {
    pub base_url: &'a str,
    pub model: &'a str,
    pub temperature: f32,
    pub max_tokens: u32,
}

/// One summary: the model's answer to `prompt`. The address is checked
/// before the request, and a prompt over the size limit is refused.
pub(super) async fn summarize(
    secrets: &Arc<dyn SecretStore>,
    ask: Ask<'_>,
    prompt: &crate::summary::Prompt,
    resolver: &Resolver,
) -> Result<String, String> {
    if prompt.bytes() > crate::summary::MAX_BYTES {
        return Err("The text to summarize is too long.".to_owned());
    }
    let key = key(secrets).await;
    llm::chat(
        ask.base_url,
        key.as_deref(),
        ask.model,
        ask.temperature,
        ask.max_tokens,
        &prompt.messages(),
        resolver,
    )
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
    async fn a_summary_is_the_models_answer_and_sends_the_stored_key() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(header("authorization", "Bearer sekret"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({"choices": [{"message": {"content": "A short summary."}}]}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        store.write(LLM_KEY, "sekret").unwrap();
        let base = format!("{}/v1", server.uri());
        let prompt = crate::summary::Prompt {
            system: "s".into(),
            user: "u".into(),
        };
        let ask = || Ask {
            base_url: &base,
            model: "m",
            temperature: 0.2,
            max_tokens: 100,
        };
        assert_eq!(
            summarize(&store, ask(), &prompt, &llm::system_resolver()).await,
            Ok("A short summary.".to_owned())
        );
        // A prompt over the limit is refused without a request.
        let big = crate::summary::Prompt {
            system: "s".into(),
            user: "x".repeat(crate::summary::MAX_BYTES),
        };
        assert!(
            summarize(&store, ask(), &big, &llm::system_resolver())
                .await
                .is_err()
        );
        let remote = Ask {
            base_url: "https://api.example.com/v1",
            ..ask()
        };
        assert_eq!(
            summarize(&store, remote, &prompt, &llm::system_resolver()).await,
            Err("Chaat only talks to a model on this computer".to_owned())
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
