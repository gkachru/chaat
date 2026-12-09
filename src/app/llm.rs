//! Settings > AI: the local model server's address, key, model and
//! parameters, and the per-account "Never summarize" list (docs/llm.md).

use super::App;
use crate::backend::ServiceCommand;
use crate::llm::ApiKey;
use crate::model::ToastKind;
use crate::settings::Provider;

/// The longest temperature, shortest and longest answer Settings accepts.
pub const MAX_TEMPERATURE: f32 = 2.0;
pub const TOKENS: std::ops::RangeInclusive<u32> = 16..=8192;

/// What the AI page shows beyond the saved settings.
#[derive(Debug, Default)]
pub struct LlmUi {
    /// The base URL being edited.
    pub url: String,
    /// The model name being typed.
    pub model: String,
    /// The API key being typed. Cleared once saved; never written to a file.
    pub key: String,
    /// Why the typed address was not saved.
    pub url_error: Option<String>,
    /// The models the server listed, or why it did not.
    pub models: Option<Result<Vec<String>, String>>,
    pub loading_models: bool,
    /// The last connection test.
    pub test: Option<Result<(), String>>,
    pub testing: bool,
    /// The instruction texts being edited; the default shows when none is set.
    pub summary_prompt: String,
    pub digest_prompt: String,
    /// Whether the instruction boxes are unfolded (folded on open).
    pub summary_open: bool,
    pub digest_open: bool,
}

/// The text a box shows: the stored one, or the default when none is set.
fn shown(stored: &str, default: &str) -> String {
    if stored.is_empty() { default } else { stored }.to_owned()
}

impl LlmUi {
    pub fn new(settings: &crate::settings::LlmSettings) -> Self {
        Self {
            url: settings.base_url.clone(),
            model: settings.model.clone(),
            summary_prompt: shown(&settings.summary_prompt, crate::summary::SYSTEM_SUMMARY),
            digest_prompt: shown(&settings.digest_prompt, crate::summary::SYSTEM_DIGEST),
            ..Default::default()
        }
    }

    /// Forgets what was learned about the server that was configured before.
    fn forget_server(&mut self) {
        self.models = None;
        self.test = None;
    }
}

impl App {
    pub(super) fn set_llm_provider(&mut self, provider: Provider) {
        self.settings.llm.provider = provider;
        if let Some(preset) = provider.preset_url() {
            self.settings.llm.base_url = preset.to_owned();
            self.llm_ui.url = preset.to_owned();
        }
        self.llm_ui.url_error = None;
        self.llm_ui.forget_server();
        self.mark_settings_dirty();
    }

    pub(super) fn save_llm_url(&mut self, url: String) {
        let url = url.trim().trim_end_matches('/').to_owned();
        if let Err(error) = crate::llm::check_address(&url) {
            self.llm_ui.url_error = Some(error.text().to_owned());
            return;
        }
        self.llm_ui.url_error = None;
        self.llm_ui.url = url.clone();
        if self.settings.llm.base_url != url {
            self.settings.llm.base_url = url;
            self.llm_ui.forget_server();
            self.mark_settings_dirty();
        }
    }

    pub(super) fn set_llm_model(&mut self, model: String) {
        let llm = &mut self.settings.llm;
        llm.model = model.trim().to_owned();
        self.llm_ui.model = llm.model.clone();
        if llm.model.is_empty() {
            llm.auto_summaries = false;
        }
        self.llm_ui.test = None;
        self.mark_settings_dirty();
    }

    pub(super) fn set_llm_params(&mut self, temperature: f32, max_tokens: u32) {
        let llm = &mut self.settings.llm;
        llm.temperature = if temperature.is_finite() {
            temperature.clamp(0.0, MAX_TEMPERATURE)
        } else {
            llm.temperature
        };
        llm.max_tokens = max_tokens.clamp(*TOKENS.start(), *TOKENS.end());
        self.mark_settings_dirty();
    }

    pub(super) fn set_llm_auto(&mut self, on: bool) {
        // Automatic summaries need a model to ask.
        if on && self.settings.llm.model.is_empty() {
            return;
        }
        self.settings.llm.auto_summaries = on;
        self.mark_settings_dirty();
    }

    /// Saves the instructions of a summary or the digest. Blank or the default
    /// text stores empty, so the default keeps improving for those who did not
    /// change it.
    pub(super) fn set_llm_prompt(&mut self, digest: bool, text: String) {
        let default = if digest {
            crate::summary::SYSTEM_DIGEST
        } else {
            crate::summary::SYSTEM_SUMMARY
        };
        let clean = crate::settings::LlmSettings::clean_prompt(&text, default);
        let (stored, edit) = if digest {
            (
                &mut self.settings.llm.digest_prompt,
                &mut self.llm_ui.digest_prompt,
            )
        } else {
            (
                &mut self.settings.llm.summary_prompt,
                &mut self.llm_ui.summary_prompt,
            )
        };
        *edit = shown(&clean, default);
        if *stored != clean {
            *stored = clean;
            self.mark_settings_dirty();
        }
    }

    pub(super) fn set_llm_key(&mut self, key: Option<String>) {
        let key = key.map(|key| key.trim().to_owned());
        if key.as_deref().is_some_and(str::is_empty) {
            return;
        }
        // The service backend owns the credential store write.
        if !self.demo {
            self.service
                .send(ServiceCommand::SaveLlmKey(key.map(ApiKey)));
        }
    }

    pub(in crate::app) fn handle_llm_key_saved(&mut self, set: bool, ok: bool) {
        if !ok {
            self.toast(
                ToastKind::Error,
                "The key could not be saved in the system's credential store.",
            );
            return;
        }
        self.settings.llm.key_set = set;
        self.llm_ui.key.clear();
        self.llm_ui.forget_server();
        self.mark_settings_dirty();
    }

    pub(super) fn load_llm_models(&mut self) {
        if self.demo || self.llm_ui.loading_models {
            return;
        }
        let base_url = self.settings.llm.base_url.clone();
        if let Err(error) = crate::llm::check_address(&base_url) {
            self.llm_ui.models = Some(Err(error.text().to_owned()));
            return;
        }
        self.llm_ui.loading_models = true;
        self.service.send(ServiceCommand::LlmModels { base_url });
    }

    pub(in crate::app) fn handle_llm_models(&mut self, result: Result<Vec<String>, String>) {
        self.llm_ui.loading_models = false;
        self.llm_ui.models = Some(result);
    }

    pub(super) fn test_llm(&mut self) {
        if self.demo || self.llm_ui.testing {
            return;
        }
        let base_url = self.settings.llm.base_url.clone();
        if let Err(error) = crate::llm::check_address(&base_url) {
            self.llm_ui.test = Some(Err(error.text().to_owned()));
            return;
        }
        self.llm_ui.testing = true;
        self.llm_ui.test = None;
        self.service.send(ServiceCommand::TestLlm {
            base_url,
            model: self.settings.llm.model.clone(),
        });
    }

    pub(in crate::app) fn handle_llm_tested(&mut self, result: Result<(), String>) {
        self.llm_ui.testing = false;
        self.llm_ui.test = Some(result);
    }

    /// Adds a chat or channel of the account on screen to its "Never
    /// summarize" list, or takes it off.
    pub(super) fn never_summarize(&mut self, conversation: String, never: bool) {
        let account = self.id.clone().unwrap_or_default();
        let lists = &mut self.settings.llm.never_summarize;
        let changed = if never {
            lists.entry(account).or_default().insert(conversation)
        } else if let Some(list) = lists.get_mut(&account) {
            let removed = list.remove(&conversation);
            if list.is_empty() {
                lists.remove(&account);
            }
            removed
        } else {
            false
        };
        if changed {
            self.mark_settings_dirty();
        }
    }

    /// Whether the conversation (chat ID or channel thread ID) of the
    /// account on screen is on the "Never summarize" list.
    pub fn never_summarized(&self, conversation: &str) -> bool {
        let account = self.id.as_deref().unwrap_or_default();
        !self.settings.llm.may_summarize(account, conversation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::demo_app as app;
    use crate::backend::{Backend, Command};

    #[test]
    fn a_preset_fills_the_address_and_custom_keeps_it() {
        let (mut app, _dir) = app();
        app.set_llm_provider(Provider::LmStudio);
        assert_eq!(app.settings.llm.base_url, "http://localhost:1234/v1");
        assert_eq!(app.llm_ui.url, "http://localhost:1234/v1");
        app.set_llm_provider(Provider::Custom);
        assert_eq!(app.settings.llm.base_url, "http://localhost:1234/v1");
        assert_eq!(app.settings.llm.provider, Provider::Custom);
    }

    #[test]
    fn a_non_local_address_is_refused_and_not_saved() {
        let (mut app, _dir) = app();
        let before = app.settings.llm.base_url.clone();
        for url in ["https://api.example.com/v1", "http://192.168.1.5:11434/v1"] {
            app.save_llm_url(url.into());
            assert_eq!(
                app.llm_ui.url_error.as_deref(),
                Some("Chaat only talks to a model on this computer")
            );
            assert_eq!(app.settings.llm.base_url, before);
        }
        app.save_llm_url(" http://127.0.0.1:8080/v1/ ".into());
        assert_eq!(app.llm_ui.url_error, None);
        assert_eq!(app.settings.llm.base_url, "http://127.0.0.1:8080/v1");
    }

    #[test]
    fn automatic_summaries_need_a_model_and_go_off_without_one() {
        let (mut app, _dir) = app();
        app.set_llm_auto(true);
        assert!(!app.settings.llm.auto_summaries);
        app.set_llm_model(" llama3 ".into());
        assert_eq!(app.settings.llm.model, "llama3");
        app.set_llm_auto(true);
        assert!(app.settings.llm.auto_summaries);
        app.set_llm_model("".into());
        assert!(!app.settings.llm.auto_summaries);
    }

    #[test]
    fn prompts_are_stored_capped_and_reset_stores_empty() {
        use crate::summary::{SYSTEM_DIGEST, SYSTEM_SUMMARY};
        let (mut app, _dir) = app();
        assert_eq!(app.llm_ui.summary_prompt, SYSTEM_SUMMARY);
        assert_eq!(app.llm_ui.digest_prompt, SYSTEM_DIGEST);
        app.set_llm_prompt(false, "Be brief.".into());
        assert_eq!(app.settings.llm.summary_prompt, "Be brief.");
        assert_eq!(app.llm_ui.summary_prompt, "Be brief.");
        app.set_llm_prompt(true, "x".repeat(9_000));
        assert_eq!(app.settings.llm.digest_prompt.chars().count(), 4_000);
        app.set_llm_prompt(false, String::new());
        assert_eq!(app.settings.llm.summary_prompt, "");
        assert_eq!(app.llm_ui.summary_prompt, SYSTEM_SUMMARY);
        app.set_llm_prompt(true, SYSTEM_DIGEST.into());
        assert_eq!(app.settings.llm.digest_prompt, "");
    }

    #[test]
    fn parameters_are_clamped() {
        let (mut app, _dir) = app();
        app.set_llm_params(9.0, 1);
        assert_eq!(
            (app.settings.llm.temperature, app.settings.llm.max_tokens),
            (2.0, 16)
        );
        app.set_llm_params(f32::NAN, 100_000);
        assert_eq!(
            (app.settings.llm.temperature, app.settings.llm.max_tokens),
            (2.0, 8192)
        );
    }

    #[test]
    fn never_summarize_is_kept_per_account() {
        let (mut app, _dir) = app();
        app.id = Some("o1.t".into());
        app.never_summarize("19:a@thread.v2".into(), true);
        assert!(app.never_summarized("19:a@thread.v2"));
        app.id = Some("o2.t".into());
        assert!(!app.never_summarized("19:a@thread.v2"));
        app.id = Some("o1.t".into());
        app.never_summarize("19:a@thread.v2".into(), false);
        assert!(!app.never_summarized("19:a@thread.v2"));
        assert!(app.settings.llm.never_summarize.is_empty());
    }

    #[test]
    fn keys_go_to_the_service_and_the_answer_sets_the_flag() {
        let (mut app, _dir) = app();
        app.demo = false;
        let (service, mut commands) = Backend::recording();
        app.service = service;
        app.set_llm_key(Some("   ".into()));
        assert!(commands.try_recv().is_err(), "an empty key is not sent");
        app.set_llm_key(Some(" sekret ".into()));
        match commands.try_recv() {
            Ok(Command::Service(ServiceCommand::SaveLlmKey(Some(key)))) => {
                assert_eq!(key.0, "sekret")
            }
            other => panic!("unexpected {other:?}"),
        }
        app.llm_ui.key = "sekret".into();
        app.handle_llm_key_saved(true, true);
        assert!(app.settings.llm.key_set);
        assert!(app.llm_ui.key.is_empty());
        app.set_llm_key(None);
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::Service(ServiceCommand::SaveLlmKey(None)))
        ));
        app.handle_llm_key_saved(false, true);
        assert!(!app.settings.llm.key_set);
        // A failed write changes nothing.
        app.handle_llm_key_saved(true, false);
        assert!(!app.settings.llm.key_set);
    }

    #[test]
    fn results_of_the_service_reach_the_page() {
        let (mut app, _dir) = app();
        app.llm_ui.loading_models = true;
        app.llm_ui.testing = true;
        app.handle_llm_models(Ok(vec!["m".into()]));
        app.handle_llm_tested(Err("The model server answered HTTP 500.".into()));
        assert!(!app.llm_ui.loading_models && !app.llm_ui.testing);
        assert_eq!(app.llm_ui.models, Some(Ok(vec!["m".to_owned()])));
        assert!(matches!(app.llm_ui.test, Some(Err(_))));
    }
}
