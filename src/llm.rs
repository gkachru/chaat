//! A local language model server (Ollama, LM Studio, or another
//! OpenAI-compatible one on this computer), docs/llm.md.
//!
//! Chaat only talks to a model on this computer: the base URL's host must be
//! `localhost`, `*.localhost` or a loopback address, and a name must resolve
//! to loopback addresses only. The check runs when the address is saved and
//! before every request. Redirects are not followed, and the connection goes
//! to the addresses that were checked. An optional key is sent as a bearer
//! token to that origin only. Nothing here logs URLs beyond host and port,
//! keys, prompts or answers.

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde_json::json;

/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(60);
/// The largest answer Chaat reads.
const MAX_ANSWER: usize = 2_000_000;

/// Why an address is not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalError {
    /// Not an http(s) address, or it carries a user name, password, query or
    /// fragment.
    Invalid,
    /// The host is not this computer.
    NotLocal,
}

impl LocalError {
    pub fn text(self) -> &'static str {
        match self {
            Self::Invalid => {
                "Enter an http:// or https:// address without a user name, password or query."
            }
            Self::NotLocal => "Chaat only talks to a model on this computer",
        }
    }
}

/// What a request can fail with. `text` is a fixed sentence: no response
/// body, URL or key is ever quoted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LlmError {
    Address(LocalError),
    Refused,
    Timeout,
    Network,
    Http(u16),
    ModelMissing,
    Answer,
}

impl LlmError {
    pub fn text(self) -> String {
        match self {
            Self::Address(error) => error.text().to_owned(),
            Self::Refused => "Connection refused: is the model server running?".into(),
            Self::Timeout => "The model server did not answer in time.".into(),
            Self::Network => "Could not reach the model server.".into(),
            Self::Http(status) => format!("The model server answered HTTP {status}."),
            Self::ModelMissing => "The model server does not have that model.".into(),
            Self::Answer => "The model server's answer was not understood.".into(),
        }
    }
}

impl From<LocalError> for LlmError {
    fn from(error: LocalError) -> Self {
        Self::Address(error)
    }
}

/// Looks a name up: its addresses for a port.
pub type Resolver = Arc<
    dyn Fn(String, u16) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>>
        + Send
        + Sync,
>;

/// The system's resolver.
pub fn system_resolver() -> Resolver {
    Arc::new(|host, port| {
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), port)).await?;
            Ok(found.map(|address| address.ip()).collect())
        })
    })
}

/// An address that passed the syntax check.
struct Target {
    url: Url,
    /// A name to resolve; `None` for an address written as numbers.
    name: Option<String>,
    port: u16,
}

/// The syntax part of the check: scheme, no user info, a loopback address or
/// a `localhost` name. Names are resolved by `resolve`.
fn parse(text: &str) -> Result<Target, LocalError> {
    let url = Url::parse(text.trim()).map_err(|_| LocalError::Invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(LocalError::Invalid);
    }
    let port = url.port_or_known_default().ok_or(LocalError::Invalid)?;
    // The URL parser has already turned any numeric spelling of an IPv4
    // address into dotted form and lower-cased names.
    let host = url.host_str().ok_or(LocalError::Invalid)?;
    let numbers = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(address) = numbers.parse::<IpAddr>() {
        return if loopback(address) {
            Ok(Target {
                url,
                name: None,
                port,
            })
        } else {
            Err(LocalError::NotLocal)
        };
    }
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        Ok(Target {
            url,
            name: Some(name),
            port,
        })
    } else {
        Err(LocalError::NotLocal)
    }
}

fn loopback(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_loopback(),
        // An IPv4 loopback inside an IPv6 address counts as one too.
        IpAddr::V6(address) => {
            address.is_loopback() || address.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// Whether `text` is an address Chaat may save: the syntax check alone, with
/// no lookup. The full check (`is_local`) still runs before every request.
pub fn check_address(text: &str) -> Result<(), LocalError> {
    parse(text).map(|_| ())
}

/// The full check, resolving a name with `resolver`. Returns the addresses
/// to connect to for a name (empty for numbers).
async fn verify(text: &str, resolver: &Resolver) -> Result<(Target, Vec<SocketAddr>), LocalError> {
    let target = parse(text)?;
    let Some(name) = &target.name else {
        return Ok((target, Vec::new()));
    };
    let found = resolver(name.clone(), target.port)
        .await
        .map_err(|_| LocalError::NotLocal)?;
    if found.is_empty() || !found.iter().copied().all(loopback) {
        return Err(LocalError::NotLocal);
    }
    let port = target.port;
    let addresses = found
        .into_iter()
        .map(|address| SocketAddr::new(address, port))
        .collect();
    Ok((target, addresses))
}

/// Whether the address is this computer, with `resolver` for a name.
pub async fn is_local_with(text: &str, resolver: &Resolver) -> Result<(), LocalError> {
    verify(text, resolver).await.map(|_| ())
}

/// Whether the address is this computer, with the system's resolver.
pub async fn is_local(text: &str) -> Result<(), LocalError> {
    is_local_with(text, &system_resolver()).await
}

/// The OpenAI-compatible server's models (`GET {base}/models`, `data[].id`).
pub async fn models(
    base: &str,
    key: Option<&str>,
    resolver: &Resolver,
) -> Result<Vec<String>, LlmError> {
    let body = request(base, key, resolver, "models", None).await?;
    let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| LlmError::Answer)?;
    let list = value
        .get("data")
        .and_then(|data| data.as_array())
        .ok_or(LlmError::Answer)?;
    Ok(list
        .iter()
        .filter_map(|model| model.get("id")?.as_str())
        .map(str::to_owned)
        .collect())
}

/// Checks the connection: a one-token chat completion with `model`, or the
/// model list when no model is set.
pub async fn test(
    base: &str,
    key: Option<&str>,
    model: Option<&str>,
    resolver: &Resolver,
) -> Result<(), LlmError> {
    let Some(model) = model.filter(|model| !model.trim().is_empty()) else {
        return models(base, key, resolver).await.map(|_| ());
    };
    let body = json!({
        "model": model.trim(),
        "messages": [{"role": "user", "content": "Hi"}],
        "max_tokens": 1,
        "stream": false,
    });
    request(base, key, resolver, "chat/completions", Some(body))
        .await
        .map(|_| ())
        .map_err(|error| match error {
            LlmError::Http(404) => LlmError::ModelMissing,
            other => other,
        })
}

/// One request to `{base}/{path}`: a GET, or a POST of `body`.
async fn request(
    base: &str,
    key: Option<&str>,
    resolver: &Resolver,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<Vec<u8>, LlmError> {
    let (target, addresses) = verify(base, resolver).await?;
    let url = format!("{}/{path}", target.url.as_str().trim_end_matches('/'));
    log::debug!(
        "model server request to {}:{}",
        target.url.host_str().unwrap_or_default(),
        target.port
    );
    let mut client = reqwest::Client::builder()
        .user_agent(concat!("Chaat/", env!("CARGO_PKG_VERSION")))
        // A redirect could lead off this computer.
        .redirect(reqwest::redirect::Policy::none())
        // A system proxy is not this computer.
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(TIMEOUT);
    if let Some(name) = &target.name {
        // Connect to the addresses that were checked, not to a second lookup.
        client = client.resolve_to_addrs(name, &addresses);
    }
    let client = client.build().map_err(|_| LlmError::Network)?;
    let mut request = match body {
        Some(body) => client.post(&url).json(&body),
        None => client.get(&url),
    };
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        request = request.bearer_auth(key);
    }
    let response = request.send().await.map_err(classify)?;
    let status = response.status();
    if !status.is_success() {
        return Err(LlmError::Http(status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ANSWER as u64)
    {
        return Err(LlmError::Answer);
    }
    let bytes = response.bytes().await.map_err(classify)?;
    if bytes.len() > MAX_ANSWER {
        return Err(LlmError::Answer);
    }
    Ok(bytes.to_vec())
}

fn classify(error: reqwest::Error) -> LlmError {
    if error.is_timeout() {
        LlmError::Timeout
    } else if error.is_connect() {
        LlmError::Refused
    } else {
        LlmError::Network
    }
}

/// An API key. Its `Debug` shows nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(pub String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn fixed(addresses: &'static [&'static str]) -> Resolver {
        Arc::new(move |_, _| {
            Box::pin(async move { Ok(addresses.iter().map(|a| a.parse().unwrap()).collect()) })
        })
    }

    fn refusing() -> Resolver {
        Arc::new(|_, _| Box::pin(async { Err(std::io::Error::other("no")) }))
    }

    #[tokio::test]
    async fn only_this_computer_is_local() {
        let loopback = fixed(&["127.0.0.1", "::1"]);
        for ok in [
            "http://localhost:11434/v1",
            "http://LOCALHOST/v1",
            "http://localhost./v1",
            "http://sub.localhost:1234/v1",
            "https://127.0.0.1:8443/v1",
            "http://127.0.0.2/v1",
            "http://127.255.255.254/v1",
            "http://[::1]:1234/v1",
            "http://[::ffff:127.0.0.1]:1234/v1",
        ] {
            assert_eq!(is_local_with(ok, &loopback).await, Ok(()), "{ok}");
        }
        for (bad, why) in [
            ("http://0.0.0.0:1234/v1", LocalError::NotLocal),
            ("http://10.0.0.5:1234/v1", LocalError::NotLocal),
            ("http://192.168.1.20:11434/v1", LocalError::NotLocal),
            ("http://[::]:1234/v1", LocalError::NotLocal),
            ("http://[fe80::1]/v1", LocalError::NotLocal),
            ("https://example.com/v1", LocalError::NotLocal),
            ("http://localhost.example.com/v1", LocalError::NotLocal),
            ("http://notlocalhost/v1", LocalError::NotLocal),
            ("http://user:pw@localhost/v1", LocalError::Invalid),
            ("http://user@127.0.0.1/v1", LocalError::Invalid),
            ("ftp://localhost/v1", LocalError::Invalid),
            ("http://localhost/v1?key=1", LocalError::Invalid),
            ("http://localhost/v1#x", LocalError::Invalid),
            ("localhost:1234", LocalError::Invalid),
            ("", LocalError::Invalid),
        ] {
            assert_eq!(is_local_with(bad, &loopback).await, Err(why), "{bad}");
        }
    }

    #[tokio::test]
    async fn a_name_must_resolve_to_loopback_only() {
        let url = "http://localhost:1234/v1";
        assert_eq!(is_local_with(url, &fixed(&["127.0.0.1"])).await, Ok(()));
        for resolver in [
            fixed(&["10.0.0.5"]),
            fixed(&["127.0.0.1", "10.0.0.5"]),
            fixed(&[]),
            refusing(),
        ] {
            assert_eq!(
                is_local_with(url, &resolver).await,
                Err(LocalError::NotLocal)
            );
        }
        // Numbers need no lookup.
        assert_eq!(
            is_local_with("http://127.0.0.1/v1", &refusing()).await,
            Ok(())
        );
        assert_eq!(check_address("http://localhost/v1"), Ok(()));
        assert_eq!(
            check_address("http://example.com/v1"),
            Err(LocalError::NotLocal)
        );
    }

    #[tokio::test]
    async fn models_are_listed_and_the_key_is_sent_only_when_set() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(header("authorization", "Bearer sekret"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(
                    json!({"data": [{"id": "llama3"}, {"id": "qwen"}, {"nope": 1}]}),
                ),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
            .expect(1)
            .mount(&server)
            .await;
        let base = format!("{}/v1/", server.uri());
        let resolver = system_resolver();
        assert_eq!(
            models(&base, Some("sekret"), &resolver).await,
            Ok(vec!["llama3".to_owned(), "qwen".to_owned()])
        );
        let requests = {
            assert_eq!(models(&base, None, &resolver).await, Ok(vec![]));
            server.received_requests().await.unwrap()
        };
        assert!(requests[1].headers.get("authorization").is_none());
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let elsewhere = MockServer::start().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/v1/models", elsewhere.uri())),
            )
            .mount(&server)
            .await;
        let base = format!("{}/v1", server.uri());
        assert_eq!(
            models(&base, Some("sekret"), &system_resolver()).await,
            Err(LlmError::Http(302))
        );
        assert!(elsewhere.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn failures_become_fixed_texts_without_the_body() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret prompt text"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/bad/models"))
            .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
            .mount(&server)
            .await;
        let resolver = system_resolver();
        let error = models(&format!("{}/v1", server.uri()), None, &resolver)
            .await
            .unwrap_err();
        assert_eq!(error, LlmError::Http(500));
        assert_eq!(error.text(), "The model server answered HTTP 500.");
        assert_eq!(
            models(&format!("{}/bad", server.uri()), None, &resolver).await,
            Err(LlmError::Answer)
        );
        // Nothing listens on a port that was just freed.
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        assert_eq!(
            models(&format!("http://127.0.0.1:{closed}/v1"), None, &resolver).await,
            Err(LlmError::Refused)
        );
        assert_eq!(
            models("http://10.0.0.5/v1", None, &resolver).await,
            Err(LlmError::Address(LocalError::NotLocal))
        );
    }

    #[tokio::test]
    async fn the_test_is_a_one_token_completion_and_names_a_missing_model() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(wiremock::matchers::body_partial_json(
                json!({"model": "llama3", "max_tokens": 1}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"choices": []})))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(404).set_body_string("model 'x' not found"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
            .mount(&server)
            .await;
        let base = format!("{}/v1", server.uri());
        let resolver = system_resolver();
        assert_eq!(test(&base, None, Some("llama3"), &resolver).await, Ok(()));
        assert_eq!(
            test(&base, None, Some("gone"), &resolver).await,
            Err(LlmError::ModelMissing)
        );
        assert_eq!(test(&base, None, None, &resolver).await, Ok(()));
        assert_eq!(test(&base, None, Some("  "), &resolver).await, Ok(()));
    }

    #[test]
    fn a_key_does_not_show_in_debug_output() {
        assert_eq!(format!("{:?}", ApiKey("sekret".into())), "ApiKey(…)");
    }
}
