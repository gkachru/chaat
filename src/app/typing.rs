//! Typing indicators in `App`: who is typing in each account's chats (from the
//! plugin that offers `typing_indicators`) and telling that plugin when the
//! person types. No Graph request is made here and nothing polls: expiry
//! asks for one repaint at the earliest deadline.

use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use super::App;
use crate::model::ConversationId;
use crate::plugin::protocol::HostMessage;
use crate::plugin::registry::Capability;
use crate::typing::OutgoingTyping;

/// What to call someone typing whose name Chaat does not know.
const UNKNOWN_NAME: &str = "Someone";

/// A little past a deadline, so the frame that handles it is not early.
const EXPIRY_MARGIN: Duration = Duration::from_millis(50);

/// The person's own typing: the chat the composer is on, a fingerprint of its
/// text (signals follow changes, not frames) and what was sent.
#[derive(Debug, Default)]
pub(super) struct OutgoingSession {
    /// The account id (`oid.tid`) and chat id the composer is on.
    target: Option<(String, String)>,
    text: u64,
    state: OutgoingTyping,
}

fn fingerprint(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl App {
    /// Who is typing in a chat of the active account: user id and display
    /// name (`Someone` when unknown), in the order they started.
    pub fn typing_names(&self, chat_id: &str) -> Vec<(String, String)> {
        self.typing_names_in(self.active, chat_id)
    }

    /// Who is typing in a chat of account `account` (an index into
    /// `accounts`), like [`App::typing_names`].
    pub fn typing_names_in(&self, account: usize, chat_id: &str) -> Vec<(String, String)> {
        let Some(account) = self.accounts.get(account) else {
            return Vec::new();
        };
        account
            .typing
            .typers(chat_id)
            .into_iter()
            .map(|user| {
                let name = account
                    .person_name(&user)
                    .unwrap_or_else(|| UNKNOWN_NAME.to_owned());
                (user, name)
            })
            .collect()
    }

    /// A typing report from plugin `plugin`. It counts only from the plugin
    /// that provides `typing_indicators`, for one of Chaat's accounts and one
    /// of that account's chats (channels are not covered), and never for the
    /// person themselves.
    pub(super) fn on_plugin_typing(
        &mut self,
        plugin: &str,
        account: &str,
        conversation: &str,
        sender: &str,
        start: bool,
    ) {
        if self.owner_of(Capability::TypingIndicators).as_deref() != Some(plugin) {
            return;
        }
        let Some(index) = self.account_index(account) else {
            return;
        };
        let target = &mut self.accounts[index];
        if !target.chats.iter().any(|chat| chat.id == conversation)
            || sender.eq_ignore_ascii_case(target.me())
        {
            return;
        }
        let sender = sender.to_ascii_lowercase();
        if start {
            target
                .typing
                .start(conversation, &sender, Instant::now(), crate::time::now());
        } else {
            target.typing.clear(conversation, &sender);
        }
    }

    /// A message from `sender` arrived in a chat: they stopped typing.
    pub(super) fn typing_message_from(
        &mut self,
        chat_id: &str,
        sender: &str,
        sent_at: crate::model::Millis,
    ) {
        self.typing
            .message_from(chat_id, &sender.to_ascii_lowercase(), sent_at);
    }

    /// Forgets everyone typing, in every account, for example when the plugin
    /// that reports it stops.
    pub(super) fn clear_typing(&mut self) {
        for account in &mut self.accounts {
            account.typing.clear_all();
        }
    }

    /// Drops typers whose signal ran out and asks for one repaint at the next
    /// deadline. Runs every frame; it never fetches.
    pub(super) fn expire_typing(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for account in &mut self.accounts {
            account.typing.expire(now);
            if let Some(at) = account.typing.next_expiry() {
                next = Some(next.map_or(at, |soonest| soonest.min(at)));
            }
        }
        if let Some(at) = next {
            ctx.request_repaint_after(at.saturating_duration_since(now) + EXPIRY_MARGIN);
        }
    }

    /// The chat the composer is on, as (account id, chat id): the open chat
    /// of the active account while its window shows. Channels have none.
    fn typing_target(&self) -> Option<(String, String)> {
        if self.window_hidden || self.hidden {
            return None;
        }
        let account = self.id.clone()?;
        match self.open.as_ref()? {
            ConversationId::Chat(chat) => Some((account, chat.clone())),
            _ => None,
        }
    }

    /// Tells the typing plugin when the person starts, keeps going or stops
    /// typing in the open chat. Runs after each frame's actions; it acts on
    /// changes of the composer text, not on frames.
    pub(super) fn sync_typing(&mut self) {
        if self.owner_of(Capability::TypingIndicators).is_none() {
            // Nobody to tell; a start that was sent is the plugin's to expire.
            self.typing_out = OutgoingSession::default();
            return;
        }
        let target = self.typing_target();
        let (has_text, text) = match &target {
            Some((_, chat)) => {
                let draft = self.drafts.get(&ConversationId::Chat(chat.clone()));
                match draft {
                    // Editing a sent message is not writing a new one.
                    Some(draft) if draft.editing.is_none() => {
                        (!draft.text.trim().is_empty(), fingerprint(&draft.text))
                    }
                    _ => (false, fingerprint("")),
                }
            }
            None => (false, fingerprint("")),
        };
        if target != self.typing_out.target {
            self.stop_typing();
            self.typing_out.state.reset();
            self.typing_out.target = target;
            // A draft that is already there is not typing.
            self.typing_out.text = text;
            return;
        }
        let Some((account, chat)) = target else {
            return;
        };
        if text == self.typing_out.text {
            return;
        }
        self.typing_out.text = text;
        if let Some(start) = self.typing_out.state.on_text(has_text, Instant::now()) {
            self.send_my_typing(&account, &chat, start);
        }
    }

    /// Sends a stop for the chat the composer was on, if a start went out.
    /// For leaving a chat, hiding the window and exit.
    pub(super) fn stop_typing(&mut self) {
        if self.typing_out.state.stop()
            && let Some((account, chat)) = self.typing_out.target.clone()
        {
            self.send_my_typing(&account, &chat, false);
        }
    }

    fn send_my_typing(&self, account: &str, chat: &str, start: bool) {
        if let Some(plugin) = self.owner_of(Capability::TypingIndicators) {
            self.send_to_plugin(
                &plugin,
                HostMessage::MyTyping {
                    account: account.to_owned(),
                    conversation: chat.to_owned(),
                    state: if start { "start" } else { "stop" }.to_owned(),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{app, plugin_entry, sent};
    use crate::app::{Draft, PluginState};
    use crate::backend::{AccountEvent, Command, Merge, ServiceCommand};
    use crate::model::{Chat, Member, Message};
    use crate::plugin::registry::Need;

    const ACCOUNT: &str = "u-me.t1";
    const CHAT: &str = "19:a_b@unq.gbl.spaces";

    type Commands = tokio::sync::mpsc::UnboundedReceiver<Command>;

    fn typing_app(approved: bool) -> (App, Commands) {
        let (mut app, _account_commands) = app();
        let (service, mut commands) = crate::backend::Backend::recording();
        app.service = service;
        app.accounts[0].id = Some(ACCOUNT.into());
        app.chats = vec![
            Chat {
                id: CHAT.into(),
                members: vec![Member {
                    user_id: "u-ada".into(),
                    display_name: "Ada Lovelace".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            Chat {
                id: "19:other@thread.v2".into(),
                ..Default::default()
            },
        ];
        plugin_entry(&mut app, "p", &["typing"]);
        if approved {
            app.settings.plugins[0].approved_needs.push("typing".into());
        }
        app.plugins.insert(
            "p".into(),
            PluginState {
                running: true,
                offers: vec![Capability::TypingIndicators],
                needs: vec![Need::Typing],
                ..Default::default()
            },
        );
        sent(&mut commands);
        (app, commands)
    }

    fn typing(app: &mut App, plugin: &str, account: &str, chat: &str, who: &str, start: bool) {
        app.on_plugin_typing(plugin, account, chat, who, start);
    }

    fn signals(commands: &mut Commands) -> Vec<String> {
        sent(commands)
            .into_iter()
            .filter_map(|command| match command {
                Command::Service(ServiceCommand::PluginSend {
                    id,
                    message:
                        HostMessage::MyTyping {
                            account,
                            conversation,
                            state,
                        },
                }) => Some(format!("{id} {account} {conversation} {state}")),
                _ => None,
            })
            .collect()
    }

    fn compose(app: &mut App, chat: &str, text: &str) {
        app.drafts.insert(
            ConversationId::Chat(chat.into()),
            Draft {
                text: text.into(),
                ..Default::default()
            },
        );
    }

    #[test]
    fn a_typing_report_is_kept_and_named() {
        let (mut app, _commands) = typing_app(true);
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", true);
        typing(&mut app, "p", ACCOUNT, CHAT, "u-zed", true);
        assert_eq!(
            app.typing_names(CHAT),
            vec![
                ("u-ada".to_owned(), "Ada Lovelace".to_owned()),
                ("u-zed".to_owned(), "Someone".to_owned()),
            ]
        );
        assert_eq!(app.typing_names_in(0, CHAT), app.typing_names(CHAT));
        assert!(app.typing_names_in(7, CHAT).is_empty());
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", false);
        assert_eq!(app.typing_names(CHAT).len(), 1);
    }

    #[test]
    fn reports_from_other_plugins_unknown_places_and_the_person_are_ignored() {
        let (mut app, _commands) = typing_app(true);
        plugin_entry(&mut app, "q", &["typing"]);
        app.plugins.insert(
            "q".into(),
            PluginState {
                running: true,
                offers: vec![Capability::TypingIndicators],
                ..Default::default()
            },
        );
        typing(&mut app, "q", ACCOUNT, CHAT, "u-ada", true);
        typing(&mut app, "nobody", ACCOUNT, CHAT, "u-ada", true);
        typing(&mut app, "p", "u-x.t9", CHAT, "u-ada", true);
        typing(
            &mut app,
            "p",
            ACCOUNT,
            "19:unknown@thread.v2",
            "u-ada",
            true,
        );
        typing(&mut app, "p", ACCOUNT, CHAT, "u-me", true);
        typing(&mut app, "p", ACCOUNT, CHAT, "U-ME", true);
        assert!(app.typing_names(CHAT).is_empty());
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", true);
        assert_eq!(app.typing_names(CHAT).len(), 1);
        // A plugin that is not running provides nothing.
        app.plugins.get_mut("p").unwrap().running = false;
        typing(&mut app, "p", ACCOUNT, CHAT, "u-bob", true);
        assert_eq!(app.typing_names(CHAT).len(), 1);
    }

    #[test]
    fn a_background_account_is_covered_too() {
        let (mut app, _commands) = typing_app(true);
        let mut second = crate::app::Account::new(crate::backend::Backend::recording().0);
        second.id = Some("u-two.t2".into());
        second.chats = vec![Chat {
            id: CHAT.into(),
            ..Default::default()
        }];
        app.accounts.push(second);
        typing(&mut app, "p", "u-two.t2", CHAT, "u-ada", true);
        assert!(app.typing_names_in(0, CHAT).is_empty());
        assert_eq!(app.typing_names_in(1, CHAT).len(), 1);
    }

    #[test]
    fn a_newer_message_clears_its_sender() {
        let (mut app, _commands) = typing_app(true);
        let ctx = egui::Context::default();
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", true);
        typing(&mut app, "p", ACCOUNT, CHAT, "u-zed", true);
        let now = crate::time::now();
        let by = |author: &str, id: &str, created| Message {
            id: id.into(),
            author_id: Some(author.into()),
            created,
            ..Default::default()
        };
        let deliver = |app: &mut App, messages: Vec<Message>| {
            app.handle(
                AccountEvent::Messages {
                    conversation: ConversationId::Chat(CHAT.into()),
                    messages,
                    merge: Merge::Latest,
                    more: None,
                    cached: false,
                },
                &ctx,
            );
        };
        // Older than the typing: stays.
        deliver(&mut app, vec![by("u-ada", "1", now - 60_000)]);
        assert_eq!(app.typing_names(CHAT).len(), 2);
        deliver(&mut app, vec![by("u-ada", "2", now + 1000)]);
        let names = app.typing_names(CHAT);
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].0, "u-zed");
        // The person's own message clears nobody.
        deliver(&mut app, vec![by("u-me", "3", now + 2000)]);
        assert_eq!(app.typing_names(CHAT).len(), 1);
    }

    #[test]
    fn the_plugin_stopping_clears_everyone() {
        let (mut app, _commands) = typing_app(true);
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", true);
        app.clear_typing();
        assert!(app.typing_names(CHAT).is_empty());
    }

    #[test]
    fn typing_in_the_open_chat_is_signalled_on_changes_and_stops_when_empty() {
        let (mut app, mut commands) = typing_app(true);
        app.open = Some(ConversationId::Chat(CHAT.into()));
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        compose(&mut app, CHAT, "h");
        app.sync_typing();
        assert_eq!(
            signals(&mut commands),
            [format!("p {ACCOUNT} {CHAT} start")]
        );
        // Unchanged text, however many frames: nothing.
        app.sync_typing();
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        // More text within 20 seconds: nothing either.
        compose(&mut app, CHAT, "hi");
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        compose(&mut app, CHAT, "");
        app.sync_typing();
        assert_eq!(signals(&mut commands), [format!("p {ACCOUNT} {CHAT} stop")]);
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
    }

    #[test]
    fn leaving_the_chat_the_window_or_the_app_sends_one_stop() {
        let (mut app, mut commands) = typing_app(true);
        app.open = Some(ConversationId::Chat(CHAT.into()));
        app.sync_typing();
        compose(&mut app, CHAT, "hello");
        app.sync_typing();
        signals(&mut commands);
        app.open = Some(ConversationId::Chat("19:other@thread.v2".into()));
        app.sync_typing();
        assert_eq!(signals(&mut commands), [format!("p {ACCOUNT} {CHAT} stop")]);
        // Back in the chat with its text: a draft is not typing.
        app.open = Some(ConversationId::Chat(CHAT.into()));
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        compose(&mut app, CHAT, "hello again");
        app.sync_typing();
        assert_eq!(signals(&mut commands).len(), 1);
        app.window_hidden = true;
        app.sync_typing();
        assert_eq!(signals(&mut commands), [format!("p {ACCOUNT} {CHAT} stop")]);
        app.window_hidden = false;
        app.sync_typing();
        compose(&mut app, CHAT, "third");
        app.sync_typing();
        assert_eq!(signals(&mut commands).len(), 1);
        app.stop_typing();
        assert_eq!(signals(&mut commands), [format!("p {ACCOUNT} {CHAT} stop")]);
        app.stop_typing();
        assert!(signals(&mut commands).is_empty());
    }

    #[test]
    fn channels_edits_and_unapproved_plugins_send_nothing() {
        let (mut app, mut commands) = typing_app(true);
        let channel = ConversationId::Channel {
            team: "t".into(),
            channel: "c".into(),
        };
        app.open = Some(channel.clone());
        app.sync_typing();
        app.drafts.insert(
            channel,
            Draft {
                text: "hi".into(),
                ..Default::default()
            },
        );
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        app.open = Some(ConversationId::Chat(CHAT.into()));
        app.sync_typing();
        app.drafts.insert(
            ConversationId::Chat(CHAT.into()),
            Draft {
                text: "fixing".into(),
                editing: Some("m1".into()),
                ..Default::default()
            },
        );
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
        // Not allowed by the person: the gate holds the signal back.
        let (mut app, mut commands) = typing_app(false);
        app.open = Some(ConversationId::Chat(CHAT.into()));
        app.sync_typing();
        compose(&mut app, CHAT, "hello");
        app.sync_typing();
        assert!(signals(&mut commands).is_empty());
    }

    #[test]
    fn expiry_forgets_typers_and_asks_for_one_repaint() {
        let (mut app, _commands) = typing_app(true);
        let ctx = egui::Context::default();
        typing(&mut app, "p", ACCOUNT, CHAT, "u-ada", true);
        app.expire_typing(&ctx);
        assert_eq!(app.typing_names(CHAT).len(), 1);
        app.accounts[0]
            .typing
            .expire(Instant::now() + crate::typing::REMOTE_TIMEOUT + Duration::from_secs(1));
        assert!(app.typing_names(CHAT).is_empty());
    }
}
