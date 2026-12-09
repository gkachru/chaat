//! Process-wide settings, as JSON in the config folder.
//!
//! Unknown fields are ignored and missing ones take their defaults, so files
//! written by older or newer versions keep loading. Writes go through a
//! temporary file and a rename. Secrets never go here: refresh tokens live in
//! the OS credential store (`crate::secrets`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    /// Follow the desktop's light or dark preference.
    #[default]
    System,
    Light,
    Dark,
    /// A shared fastframe palette by file name (`Nord.json`, ...).
    Palette(String),
}

/// One external plugin the person added (Settings › Plugins).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginEntry {
    /// A stable name made by `plugin_id_for`; keys commands, events and the
    /// plugin's secret option values.
    pub id: String,
    /// The plugin's executable.
    pub path: PathBuf,
    /// Whether Chaat launches it.
    pub enabled: bool,
    /// What its `ready` asked for (`accounts`, `presence`), remembered so the
    /// next `hello` can answer before `ready` arrives.
    pub needs: Vec<String>,
    /// Accounts (`oid.tid`) signed out of Chaat while the plugin wasn't
    /// running: it forgets their sign-ins when it next starts.
    pub forget: Vec<String>,
    /// Values of the options the plugin described, by option ID. Secret
    /// options never appear here.
    pub options: BTreeMap<String, serde_json::Value>,
    /// IDs of the secret options that have a value in the credential store.
    pub secrets: Vec<String>,
    /// The needs the person allowed (`accounts`, `presence`). Chaat sends
    /// accounts or presence only for a need that is both declared in the
    /// plugin's current `ready` and listed here.
    pub approved_needs: Vec<String>,
    /// The needs the person refused. A need in neither list is pending.
    pub denied_needs: Vec<String>,
    /// SHA-256 (lowercase hex) of the plugin file Chaat trusts. `None` trusts
    /// the file on first use; the host reports the hash and Chaat stores it.
    pub sha256: Option<String>,
    /// A random id given when the entry is made. Secret saves carry it, so a
    /// late answer for a removed plugin of the same id is ignored.
    pub instance: String,
    /// The person has not finished the add flow (Done or Cancel). Such an
    /// entry does not start at launch; it starts only while its setup page is
    /// open.
    pub setup_pending: bool,
}

impl PluginEntry {
    /// A fresh random instance id (32 lowercase hex digits).
    pub fn new_instance() -> String {
        let mut bytes = [0u8; 16];
        // getrandom only fails when the OS has no entropy source at all; the
        // instance then falls back to the clock, which is enough to tell two
        // entries of one id apart.
        if getrandom::fill(&mut bytes).is_err() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            bytes = now.to_le_bytes();
        }
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// How one account looks in the account rail (all optional; unset means
/// automatic).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountLook {
    pub name: Option<String>,
    /// A Lucide icon name from `account_look::ICONS`.
    pub icon: Option<String>,
    /// A `#rrggbb` swatch from `account_look::SWATCHES`.
    pub color: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Per-account rail looks, keyed by `oid.tid`.
    pub account_looks: BTreeMap<String, AccountLook>,
    /// Show Unified Chats (the logo tile) instead of one account.
    pub unified: bool,
    /// Unified only: hide the account tiles and always show all accounts together.
    pub unified_only: bool,
    /// The Entra ID application (client) ID Chaat signs in with. Each person or
    /// organisation registers their own; see docs/azure-app-registration.md.
    pub client_id: String,
    /// `organizations` (any work or school account), or one tenant's ID or
    /// domain.
    pub tenant: String,
    pub theme: ThemeChoice,
    pub notifications: bool,
    /// What notifies, and when (see docs/notifications.md).
    pub notify: crate::notify::rules::NotifySettings,
    /// Keep syncing in the tray when the window closes.
    pub keep_running: bool,
    /// The interface zoom.
    pub zoom: f32,
    pub sidebar_width: f32,
    /// The account shown at start (kept for settings files from 0.1).
    pub account: Option<String>,
    /// Every signed-in account, in the order they were added.
    pub accounts: Vec<String>,
    /// Keep a presence session while Chaat runs, so people see you available
    /// (needs Presence.ReadWrite).
    pub presence_session: bool,
    pub perf_overlay: bool,
    /// Windows and Linux: draw the title bar's buttons in Chaat's own header
    /// instead of the system's window frame.
    pub custom_titlebar: bool,
    pub window: Option<WindowGeometry>,
    /// A chaat-relay for push updates, `https://…`.
    pub relay_url: Option<String>,
    /// Whether the relay's access key is in the credential store. The key
    /// itself never goes in this file.
    pub relay_key_set: bool,
    pub calls: CallSettings,
    /// External plugins, in the order they were added.
    pub plugins: Vec<PluginEntry>,
    /// Set once the call-alerts fields in `calls` were carried into `plugins`,
    /// so removing every plugin later does not bring the old one back.
    pub plugins_migrated: bool,
    /// Check GitHub once a day and download verified app updates.
    pub automatic_updates: bool,
    pub last_update_check: i64,
    /// The organization's name, from a setup file.
    #[serde(default)]
    pub org_label: Option<String>,
    /// What an `agents` plugin may read and propose, by account (`oid.tid`).
    /// A missing account is fully closed.
    pub agent_access: BTreeMap<String, crate::agents::access::AgentAccess>,
    /// Chats pinned to the top of the chat list, by chat id. Kept on this
    /// device only: Graph has no pinned-chats API, so Teams never sees them.
    pub pinned_chats: BTreeSet<String>,
    /// The local language model server for summaries (docs/llm.md).
    pub llm: LlmSettings,
}

/// Which kind of local model server the address belongs to. Ollama and LM
/// Studio fill in their usual address; Custom leaves it to the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    #[default]
    Ollama,
    LmStudio,
    Custom,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Ollama, Self::LmStudio, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::Custom => "Custom",
        }
    }

    /// The address a preset fills in; none for Custom.
    pub fn preset_url(self) -> Option<&'static str> {
        match self {
            Self::Ollama => Some("http://localhost:11434/v1"),
            Self::LmStudio => Some("http://localhost:1234/v1"),
            Self::Custom => None,
        }
    }
}

/// Settings > AI. The API key is in the credential store, never here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmSettings {
    pub provider: Provider,
    /// An OpenAI-compatible base URL whose host is this computer
    /// (`llm::check_address`).
    pub base_url: String,
    pub model: String,
    pub temperature: f32,
    /// The longest answer, in tokens.
    pub max_tokens: u32,
    /// Summarize unread conversations without a click. Off unless the
    /// person turns it on, and only once a model is set.
    pub auto_summaries: bool,
    /// Whether the server's API key is in the credential store.
    pub key_set: bool,
    /// Chats and channels never summarized, by account (`oid.tid`), as
    /// chat IDs and channel thread IDs.
    pub never_summarize: BTreeMap<String, BTreeSet<String>>,
    /// Instructions of a conversation summary; empty takes the default
    /// (`summary::SYSTEM_SUMMARY`).
    pub summary_prompt: String,
    /// Instructions of the digest; empty takes the default.
    pub digest_prompt: String,
}

/// The most characters of an instruction text.
pub const MAX_PROMPT_CHARS: usize = 4_000;

impl Default for LlmSettings {
    fn default() -> Self {
        Self {
            provider: Provider::Ollama,
            base_url: Provider::Ollama.preset_url().unwrap_or_default().into(),
            model: String::new(),
            temperature: 0.2,
            max_tokens: 400,
            auto_summaries: false,
            key_set: false,
            never_summarize: BTreeMap::new(),
            summary_prompt: String::new(),
            digest_prompt: String::new(),
        }
    }
}

impl LlmSettings {
    /// A typed instruction text as it is stored: trimmed, cut to
    /// `MAX_PROMPT_CHARS`, and empty when blank or the same as `default`.
    pub fn clean_prompt(text: &str, default: &str) -> String {
        let text = text.trim();
        let text: String = text.chars().take(MAX_PROMPT_CHARS).collect();
        let text = text.trim_end();
        if text == default {
            String::new()
        } else {
            text.to_owned()
        }
    }

    /// Whether this conversation of the account may be summarized.
    pub fn may_summarize(&self, account: &str, conversation: &str) -> bool {
        !self
            .never_summarize
            .get(account)
            .is_some_and(|list| list.contains(conversation))
    }
}

/// How calls and meetings open (docs/calling.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallSettings {
    pub open_in: crate::calling::CallsOpenIn,
    /// Edge or Chrome for app windows; `None` takes the first installed.
    pub browser: Option<crate::calling::browser::BrowserKind>,
    /// Move Chaat beside the call window while a call runs.
    pub dock: bool,
    /// One browser profile per account, so each profile holds one Microsoft
    /// sign-in. Profile folders by account ID.
    pub profile_per_account: bool,
    pub profiles: std::collections::BTreeMap<String, String>,
    /// Signing out of Chaat also signs the call browser out of Microsoft.
    pub sign_out_browser: bool,
    /// Every web link (messages, calendar, "Open in Teams") opens in the
    /// call browser and profile instead of the default browser.
    pub links_in_browser: bool,
    /// An external plugin that delivers incoming-call alerts (Chaat itself uses
    /// only official Graph APIs, which cannot ring; see docs/calling.md). When
    /// set and `call_alerts` is on, Chaat launches this executable and shows a
    /// ring toast for each call it reports. Empty means no plugin.
    pub call_alerts_plugin: Option<std::path::PathBuf>,
    /// Whether the call-alerts plugin is active. Off unless a path is set.
    pub call_alerts: bool,
    /// Accounts (`oid.tid`) signed out of Chaat while the call-alerts plugin
    /// wasn't running: it forgets their sign-ins when it next starts.
    pub call_alerts_forget: Vec<String>,
}

impl Default for CallSettings {
    fn default() -> Self {
        Self {
            open_in: crate::calling::CallsOpenIn::AppWindow,
            browser: None,
            dock: true,
            profile_per_account: false,
            profiles: std::collections::BTreeMap::new(),
            sign_out_browser: false,
            links_in_browser: false,
            call_alerts_plugin: None,
            call_alerts: false,
            call_alerts_forget: Vec::new(),
        }
    }
}

/// The window's last normal size and place, in logical pixels (egui points
/// at a zoom factor of 1), and whether it was maximized. This is the only
/// window geometry Chaat keeps: eframe's own `window.ron` also saved a
/// minimized window's size, which reopened Chaat as a tiny window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

impl WindowGeometry {
    /// The shared geometry, which skips minimized and full-screen windows
    /// and ignores values out of any sane range.
    pub fn shared(geometry: Option<Self>) -> fastframe_shell::window::Geometry {
        geometry.map_or_else(Default::default, |g| fastframe_shell::window::Geometry {
            size: Some([g.width, g.height]),
            position: g.x.zip(g.y).map(|(x, y)| [x, y]),
            maximized: g.maximized,
        })
    }

    /// The settings form of `geometry`, or `None` while it has no size.
    pub fn from_shared(geometry: fastframe_shell::window::Geometry) -> Option<Self> {
        let [width, height] = geometry.size?;
        Some(Self {
            width,
            height,
            x: geometry.position.map(|p| p[0]),
            y: geometry.position.map(|p| p[1]),
            maximized: geometry.maximized,
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            account_looks: BTreeMap::new(),
            unified: true,
            unified_only: false,
            client_id: String::new(),
            tenant: "organizations".into(),
            theme: ThemeChoice::System,
            notifications: true,
            notify: Default::default(),
            // Off by default: without push notifications a hidden Chaat
            // cannot learn about new messages (docs/realtime.md).
            keep_running: false,
            zoom: 1.0,
            sidebar_width: 300.0,
            account: None,
            accounts: Vec::new(),
            presence_session: true,
            perf_overlay: false,
            custom_titlebar: true,
            window: None,
            relay_url: None,
            relay_key_set: false,
            calls: CallSettings::default(),
            plugins: Vec::new(),
            plugins_migrated: false,
            automatic_updates: true,
            last_update_check: 0,
            org_label: None,
            agent_access: BTreeMap::new(),
            pinned_chats: BTreeSet::new(),
            llm: LlmSettings::default(),
        }
    }
}

impl Settings {
    /// Reads the settings, falling back to defaults when the file is missing
    /// or damaged (the damaged copy is kept beside it for inspection).
    pub fn load(path: &Path) -> Self {
        let mut settings = match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(settings) => settings,
                Err(error) => {
                    log::warn!("settings unreadable ({error}); starting from defaults");
                    let _ = std::fs::rename(path, path.with_extension("json.damaged"));
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        };
        // Environment overrides, for development and managed installs.
        if let Some(client_id) = std::env::var("CHAAT_CLIENT_ID").ok()
            && !client_id.trim().is_empty()
        {
            settings.client_id = client_id.trim().to_owned();
        }
        if let Some(tenant) = std::env::var("CHAAT_TENANT").ok()
            && !tenant.trim().is_empty()
        {
            settings.tenant = tenant.trim().to_owned();
        }
        // 0.1 remembered one account; carry it over.
        if settings.accounts.is_empty()
            && let Some(account) = &settings.account
        {
            settings.accounts.push(account.clone());
        }
        settings.migrate_plugins();
        settings.tidy_plugins();
        settings.zoom = settings.zoom.clamp(0.5, 3.0);
        settings.sidebar_width = settings.sidebar_width.clamp(220.0, 520.0);
        settings
    }

    /// Carries the old call-alerts fields into `plugins`, once. Returns whether
    /// anything changed. The old fields stay as they are.
    pub fn migrate_plugins(&mut self) -> bool {
        if self.plugins_migrated {
            return false;
        }
        self.plugins_migrated = true;
        if let Some(path) = self.calls.call_alerts_plugin.clone() {
            self.plugins.push(PluginEntry {
                id: "call-alerts".into(),
                path,
                enabled: self.calls.call_alerts,
                needs: vec!["accounts".into()],
                // It already received the accounts before consent existed.
                approved_needs: vec!["accounts".into()],
                forget: self.calls.call_alerts_forget.clone(),
                instance: PluginEntry::new_instance(),
                ..PluginEntry::default()
            });
        }
        true
    }

    /// Drops plugin entries whose id an earlier entry already has (the first
    /// is kept), and gives entries that lack an instance one. Returns whether
    /// anything changed.
    pub fn tidy_plugins(&mut self) -> bool {
        let before = self.plugins.len();
        let mut seen = std::collections::HashSet::new();
        self.plugins.retain(|entry| seen.insert(entry.id.clone()));
        let mut changed = self.plugins.len() != before;
        for entry in &mut self.plugins {
            if entry.instance.is_empty() {
                entry.instance = PluginEntry::new_instance();
                changed = true;
            }
        }
        changed
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        crate::paths::write_atomically(path, &json)
    }

    pub fn has_app_registration(&self) -> bool {
        is_guid(self.client_id.trim())
    }
}

/// An ID for a plugin from its file name: lowercase ASCII letters and digits
/// joined by single dashes, made unique among `taken` with `-2`, `-3`, ...
pub fn plugin_id_for(path: &Path, taken: &[String]) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mut base = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() { "plugin" } else { base };
    let mut id = base.to_owned();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Whether `value` looks like a GUID (Entra application and tenant IDs).
pub fn is_guid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_geometry_round_trips_through_the_shared_one() {
        let saved = super::WindowGeometry {
            width: 1424.0,
            height: 1082.0,
            x: Some(862.0),
            y: Some(189.0),
            maximized: true,
        };
        let shared = super::WindowGeometry::shared(Some(saved));
        assert_eq!(super::WindowGeometry::from_shared(shared), Some(saved));

        let unplaced = super::WindowGeometry {
            x: None,
            y: None,
            ..saved
        };
        let shared = super::WindowGeometry::shared(Some(unplaced));
        assert_eq!(shared.position, None);
        assert_eq!(super::WindowGeometry::from_shared(shared), Some(unplaced));

        assert_eq!(
            super::WindowGeometry::from_shared(super::WindowGeometry::shared(None)),
            None
        );
    }

    #[test]
    fn unified_only_defaults_false() {
        let s: super::Settings = serde_json::from_str("{}").unwrap();
        assert!(!s.unified_only);
    }

    #[test]
    fn account_look_fields_default_from_empty_json() {
        let s: super::Settings = serde_json::from_str("{}").unwrap();
        assert!(s.account_looks.is_empty());
        assert!(s.unified);
    }

    #[test]
    fn account_looks_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = super::Settings::default();
        settings.account_looks.insert(
            "o.t".into(),
            super::AccountLook {
                name: Some("Work".into()),
                icon: Some("star".into()),
                color: Some("#3f8fd2".into()),
            },
        );
        settings.save(&path).unwrap();
        let loaded: super::Settings =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.account_looks, settings.account_looks);
    }

    #[test]
    fn unknown_look_fields_ignored() {
        let s: super::Settings =
            serde_json::from_str(r#"{"account_looks":{"o.t":{"name":"A","shape":"x"}}}"#).unwrap();
        assert_eq!(s.account_looks["o.t"].name.as_deref(), Some("A"));
    }

    #[test]
    fn old_settings_file_without_notify_gets_defaults() {
        let settings: super::Settings = serde_json::from_str(r#"{"notifications": true}"#).unwrap();
        assert_eq!(
            settings.notify,
            crate::notify::rules::NotifySettings::default()
        );
        assert!(settings.notify.quiet_when_dnd);
    }

    #[test]
    fn notify_settings_round_trip() {
        let mut notify = crate::notify::rules::NotifySettings::default();
        notify.muted_chats.insert("19:a@thread.v2".into());
        notify.muted_channels.insert("19:c@thread.tacv2".into());
        notify
            .follow_available
            .insert("u-1".into(), "Ada Lovelace".into());
        notify.paused_until = Some(42);
        let json = serde_json::to_string(&notify).unwrap();
        let back: crate::notify::rules::NotifySettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, notify);
        let partial: crate::notify::rules::NotifySettings =
            serde_json::from_str(r#"{"flash": false}"#).unwrap();
        assert!(!partial.flash && partial.preview);
        // Settings saved before channels could be muted still load.
        let old: crate::notify::rules::NotifySettings =
            serde_json::from_str(r#"{"muted_chats": ["19:a@thread.v2"]}"#).unwrap();
        assert!(old.muted_channels.is_empty());
        assert_eq!(old.muted_chats.len(), 1);
    }

    #[test]
    fn old_settings_file_loads() {
        let settings: super::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.org_label, None);
    }

    use super::*;

    #[test]
    fn missing_fields_take_defaults_and_unknown_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"notifications": false, "from_the_future": 1}"#).unwrap();
        let settings = Settings::load(&path);
        assert!(!settings.notifications);
        assert_eq!(settings.tenant, "organizations");
    }

    #[test]
    fn damaged_files_are_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{not json").unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings, Settings::load(&dir.path().join("absent.json")));
        assert!(path.with_extension("json.damaged").exists());
    }

    #[test]
    fn save_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            client_id: "00000000-0000-0000-0000-000000000000".into(),
            theme: ThemeChoice::Palette("Nord.json".into()),
            plugins_migrated: true,
            ..Default::default()
        };
        settings.save(&path).unwrap();
        // Environment overrides would make this flaky if set in CI.
        if std::env::var("CHAAT_CLIENT_ID").ok().is_none()
            && std::env::var("CHAAT_TENANT").ok().is_none()
        {
            assert_eq!(Settings::load(&path), settings);
        }
    }

    #[test]
    fn prompts_default_empty_round_trip_and_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"llm": {"model": "m"}}"#).unwrap();
        let old = Settings::load(&path);
        assert_eq!(old.llm.model, "m");
        assert!(old.llm.summary_prompt.is_empty() && old.llm.digest_prompt.is_empty());
        let mut settings = old;
        settings.llm.summary_prompt = "Be brief.".into();
        settings.llm.digest_prompt = "List.".into();
        settings.save(&path).unwrap();
        let back = Settings::load(&path);
        assert_eq!(back.llm.summary_prompt, "Be brief.");
        assert_eq!(back.llm.digest_prompt, "List.");
        let long = "é".repeat(5_000);
        let cut = LlmSettings::clean_prompt(&long, "d");
        assert_eq!(cut.chars().count(), MAX_PROMPT_CHARS);
        assert_eq!(LlmSettings::clean_prompt("  \n", "d"), "");
        assert_eq!(LlmSettings::clean_prompt("d ", "d"), "");
    }

    #[test]
    fn llm_settings_round_trip_and_old_files_get_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"zoom": 1.5}"#).unwrap();
        let old = Settings::load(&path);
        assert_eq!(old.llm, LlmSettings::default());
        assert_eq!(old.llm.base_url, "http://localhost:11434/v1");
        assert!(!old.llm.auto_summaries && !old.llm.key_set);
        assert_eq!((old.llm.temperature, old.llm.max_tokens), (0.2, 400));

        let mut settings = Settings {
            plugins_migrated: true,
            ..Default::default()
        };
        settings.llm.provider = Provider::Custom;
        settings.llm.base_url = "http://localhost:8080/v1".into();
        settings.llm.model = "qwen".into();
        settings.llm.auto_summaries = true;
        settings
            .llm
            .never_summarize
            .entry("o.t".into())
            .or_default()
            .insert("19:a@thread.v2".into());
        settings.save(&path).unwrap();
        if std::env::var("CHAAT_CLIENT_ID").ok().is_none()
            && std::env::var("CHAAT_TENANT").ok().is_none()
        {
            assert_eq!(Settings::load(&path), settings);
        }
        assert!(!settings.llm.may_summarize("o.t", "19:a@thread.v2"));
        assert!(settings.llm.may_summarize("o.t", "19:b@thread.v2"));
        assert!(settings.llm.may_summarize("p.t", "19:a@thread.v2"));
        // Unknown fields inside the block are ignored.
        std::fs::write(&path, r#"{"llm": {"model": "m", "future": 1}}"#).unwrap();
        assert_eq!(Settings::load(&path).llm.model, "m");
    }

    #[test]
    fn a_single_account_from_0_1_is_carried_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"account": "o.t"}"#).unwrap();
        assert_eq!(Settings::load(&path).accounts, ["o.t"]);
    }

    const OLD: &str = r#"{"calls":{"call_alerts_plugin":"C:/p/cca.exe","call_alerts":true,"call_alerts_forget":["o.t"]}}"#;

    #[test]
    fn old_call_alerts_fields_migrate_to_one_entry() {
        let mut settings: Settings = serde_json::from_str(OLD).unwrap();
        assert!(settings.migrate_plugins());
        let instance = settings.plugins[0].instance.clone();
        assert_eq!(instance.len(), 32);
        assert_eq!(
            settings.plugins,
            [PluginEntry {
                id: "call-alerts".into(),
                path: "C:/p/cca.exe".into(),
                enabled: true,
                needs: vec!["accounts".into()],
                // It already received accounts, so they stay approved.
                approved_needs: vec!["accounts".into()],
                forget: vec!["o.t".into()],
                instance,
                ..PluginEntry::default()
            }]
        );
        assert!(settings.calls.call_alerts_plugin.is_some());
    }

    #[test]
    fn migration_runs_once_even_after_every_plugin_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, OLD).unwrap();
        let mut settings = Settings::load(&path);
        assert_eq!(settings.plugins.len(), 1);
        assert!(!settings.migrate_plugins());
        settings.plugins.clear();
        settings.save(&path).unwrap();
        let reloaded = Settings::load(&path);
        assert!(reloaded.plugins.is_empty());
        assert!(reloaded.plugins_migrated);
    }

    #[test]
    fn duplicate_plugin_ids_are_dropped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"plugins_migrated":true,"plugins":[
                {"id":"a","path":"first.exe","instance":"i1"},
                {"id":"b","path":"b.exe"},
                {"id":"a","path":"second.exe","instance":"i2"}]}"#,
        )
        .unwrap();
        let settings = Settings::load(&path);
        let ids: Vec<&str> = settings.plugins.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(settings.plugins[0].path, Path::new("first.exe"));
        assert_eq!(settings.plugins[0].instance, "i1");
        assert_eq!(
            settings.plugins[1].instance.len(),
            32,
            "an entry without an instance gets one"
        );
    }

    #[test]
    fn no_old_plugin_means_no_entry_but_migrated() {
        let mut settings = Settings::default();
        assert!(settings.migrate_plugins());
        assert!(settings.plugins.is_empty());
        assert!(settings.plugins_migrated);
        assert!(!settings.migrate_plugins());
    }

    #[test]
    fn entries_round_trip_and_unknown_fields_are_ignored() {
        let entry = PluginEntry {
            id: "status-light".into(),
            path: "/opt/busy".into(),
            enabled: true,
            needs: vec!["presence".into()],
            forget: vec![],
            options: BTreeMap::from([("brightness".into(), serde_json::json!(3))]),
            secrets: vec!["token".into()],
            approved_needs: vec!["presence".into()],
            denied_needs: vec!["accounts".into()],
            sha256: Some("ab".repeat(32)),
            instance: "0123456789abcdef0123456789abcdef".into(),
            setup_pending: true,
        };
        let settings = Settings {
            plugins: vec![entry.clone()],
            plugins_migrated: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.plugins, [entry]);
        let partial: PluginEntry =
            serde_json::from_str(r#"{"id":"x","path":"p","from_the_future":true}"#).unwrap();
        assert_eq!(partial.id, "x");
        assert!(!partial.enabled);
        assert!(partial.options.is_empty());
        assert!(!partial.setup_pending, "older settings load as finished");
    }

    #[test]
    fn ids_are_lowercase_ascii_dashes() {
        let id = |p: &str, taken: &[&str]| {
            let taken: Vec<String> = taken.iter().map(|t| t.to_string()).collect();
            plugin_id_for(Path::new(p), &taken)
        };
        assert_eq!(id("C:/x/Chaat Status-Light.exe", &[]), "chaat-status-light");
        assert_eq!(
            id("C:/x/Chaat Status-Light.exe", &["chaat-status-light"]),
            "chaat-status-light-2"
        );
        assert_eq!(id("/x/a.exe", &["a", "a-2"]), "a-3");
        assert_eq!(id("/x/__My  Plug_in__.sh", &[]), "my-plug-in");
        assert_eq!(id("/x/\u{e9}\u{e9}.exe", &[]), "plugin");
        assert_eq!(id("", &[]), "plugin");
    }

    #[test]
    fn guids() {
        assert!(is_guid("6731de76-14a6-49ae-97bc-6eba6914391e"));
        assert!(!is_guid("not-a-guid"));
        assert!(!is_guid("6731de76-14a6-49ae-97bc-6eba6914391"));
    }
}
