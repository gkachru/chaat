//! Read receipts in `App`: how far others have read each account's open chat
//! (from the plugin that offers `read_receipts`), and telling that plugin
//! which chat is open. No Graph request is made here, nothing is fetched and
//! nothing polls: Chaat sends `open_chat` when the open chat changes, and
//! only to a plugin the person allowed the `receipts` need.

use super::App;
use crate::model::{ChatKind, ConversationId, Millis};
use crate::plugin::event::ReceiptsOff;
use crate::plugin::protocol::HostMessage;
use crate::plugin::registry::Capability;
use crate::receipts::Seen;

/// The `listening` service that says receipts are live for an account.
const RECEIPTS_SERVICE: &str = "receipts";

/// What was last told to the receipts plugin: its id, the account and the
/// open chat (`None` for none).
pub(super) type OpenChatSent = Option<(String, String, Option<String>)>;

/// How a message of the person's has been read, for the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadState {
    /// Whether every member Chaat knows of has read it (in a 1:1, the other
    /// person has).
    pub everyone: bool,
    /// Whether anyone has.
    pub seen: bool,
    /// "Sent", "Seen", "Seen by Ada, Bea" or "Seen by everyone".
    pub label: String,
}

impl App {
    /// Whether the receipts plugin says receipts are live for the active
    /// account: running, providing `read_receipts`, and naming `receipts`
    /// among the account's services (it does not while its option or the
    /// person's own Teams setting is off).
    fn receipts_live(&self) -> bool {
        let (Some(plugin), Some(account)) = (self.owner_of(Capability::ReadReceipts), &self.id)
        else {
            return false;
        };
        self.plugins.get(&plugin).is_some_and(|state| {
            state.running
                && state
                    .listening_services
                    .get(account)
                    .and_then(|services| services.services.as_ref())
                    .is_some_and(|services| services.iter().any(|s| s == RECEIPTS_SERVICE))
        })
    }

    /// Whether chat `chat_id` of the active account keeps a column for read
    /// ticks: a receipts plugin is live for the account and it is a 1:1 or
    /// group chat. Reserved before the plugin reports, so ticks arriving
    /// later do not move the messages.
    pub fn receipts_gutter(&self, chat_id: &str) -> bool {
        self.receipts_live()
            && self
                .chats
                .iter()
                .any(|chat| chat.id == chat_id && is_receipts_chat(chat.kind))
    }

    /// How a message of the person's created at `created` in chat `chat_id`
    /// of the active account has been read; `None` when the chat shows no
    /// receipts.
    pub fn read_state(&self, chat_id: &str, created: Millis) -> Option<ReadState> {
        if !self.receipts_live() {
            return None;
        }
        let chat = self.chats.iter().find(|chat| chat.id == chat_id)?;
        let one_on_one = chat.kind == ChatKind::OneOnOne;
        let me = self.me().to_ascii_lowercase();
        let mut others: Vec<String> = chat
            .members
            .iter()
            .map(|member| member.user_id.to_ascii_lowercase())
            .filter(|user| !user.is_empty() && *user != me)
            .collect();
        others.sort();
        others.dedup();
        let seen = self.receipts.seen(chat_id, created, &others)?;
        Some(match seen {
            Seen::Sent => ReadState {
                everyone: false,
                seen: false,
                label: "Sent".to_owned(),
            },
            Seen::Everyone => ReadState {
                everyone: true,
                seen: true,
                label: if one_on_one {
                    "Seen"
                } else {
                    "Seen by everyone"
                }
                .to_owned(),
            },
            Seen::By(users) => {
                let names: Vec<String> = users
                    .iter()
                    .map(|user| {
                        self.person_name(user)
                            .unwrap_or_else(|| "someone".to_owned())
                    })
                    .collect();
                ReadState {
                    everyone: false,
                    seen: true,
                    label: format!("Seen by {}", names.join(", ")),
                }
            }
        })
    }

    /// Read times from plugin `plugin`. They count only from the plugin that
    /// provides `read_receipts`, for one of Chaat's accounts and one of its
    /// 1:1 or group chats, and never for the person themselves.
    pub(super) fn on_plugin_receipts(
        &mut self,
        plugin: &str,
        account: &str,
        conversation: &str,
        members: &[(String, Millis)],
    ) {
        let Some(index) = self.receipts_target(plugin, account, conversation) else {
            return;
        };
        let target = &mut self.accounts[index];
        let me = target.me().to_ascii_lowercase();
        let others: Vec<(String, Millis)> = members
            .iter()
            .filter(|(user, _)| *user != me)
            .cloned()
            .collect();
        target.receipts.merge(conversation, &others);
    }

    /// A chat shows no read receipts, from plugin `plugin`.
    pub(super) fn on_plugin_receipts_off(
        &mut self,
        plugin: &str,
        account: &str,
        conversation: &str,
        _reason: ReceiptsOff,
    ) {
        if let Some(index) = self.receipts_target(plugin, account, conversation) {
            self.accounts[index].receipts.turn_off(conversation);
        }
    }

    /// The account index for a receipts message that counts.
    fn receipts_target(&self, plugin: &str, account: &str, conversation: &str) -> Option<usize> {
        if self.owner_of(Capability::ReadReceipts).as_deref() != Some(plugin) {
            return None;
        }
        let index = self.account_index(account)?;
        self.accounts[index]
            .chats
            .iter()
            .any(|chat| chat.id == conversation && is_receipts_chat(chat.kind))
            .then_some(index)
    }

    /// Forgets every read time, in every account, for example when the
    /// plugin that reports them stops.
    pub(super) fn clear_receipts(&mut self) {
        for account in &mut self.accounts {
            account.receipts.clear();
        }
    }

    /// The open chat to tell the receipts plugin about: the active account's
    /// open 1:1 or group chat, or none.
    fn open_receipts_chat(&self) -> Option<String> {
        let ConversationId::Chat(chat) = self.open.as_ref()? else {
            return None;
        };
        self.chats
            .iter()
            .find(|c| &c.id == chat)
            .filter(|c| is_receipts_chat(c.kind))
            .map(|c| c.id.clone())
    }

    /// Tells the receipts plugin which chat is open when that changes. Runs
    /// after each frame's actions; it sends only on a change, and again once
    /// the plugin can receive it (after it starts, or the need is approved).
    /// Switching accounts tells the plugin the previous account has none open.
    pub(super) fn sync_open_chat(&mut self) {
        let Some(plugin) = self.owner_of(Capability::ReadReceipts) else {
            self.open_chat_sent = None;
            return;
        };
        let Some(account) = self.id.clone() else {
            return;
        };
        let chat = self.open_receipts_chat();
        let wanted = Some((plugin.clone(), account.clone(), chat.clone()));
        if wanted == self.open_chat_sent {
            return;
        }
        let message = HostMessage::OpenChat {
            account: account.clone(),
            conversation: chat,
        };
        if !self.plugin_may_receive(&plugin, &message) {
            // Not running yet, or the need is not approved: try again later.
            self.open_chat_sent = None;
            return;
        }
        if let Some((sent_plugin, sent_account, Some(_))) = &self.open_chat_sent
            && *sent_plugin == plugin
            && *sent_account != account
        {
            self.send_to_plugin(
                &plugin,
                HostMessage::OpenChat {
                    account: sent_account.clone(),
                    conversation: None,
                },
            );
        }
        self.send_to_plugin(&plugin, message);
        self.open_chat_sent = wanted;
    }
}

/// Whether a chat of this kind can show read receipts: 1:1 and group chats.
fn is_receipts_chat(kind: ChatKind) -> bool {
    matches!(kind, ChatKind::OneOnOne | ChatKind::Group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PluginState;
    use crate::app::tests::{app, plugin_entry, sent};
    use crate::backend::{Command, ServiceCommand};
    use crate::model::{Chat, Member};
    use crate::plugin::event::AccountServices;
    use crate::plugin::registry::Need;

    const ACCOUNT: &str = "u-me.t1";
    const CHAT: &str = "19:a_b@unq.gbl.spaces";
    const GROUP: &str = "19:group@thread.v2";
    const MEETING: &str = "19:meeting_x@thread.v2";

    type Commands = tokio::sync::mpsc::UnboundedReceiver<Command>;

    fn member(id: &str, name: &str) -> Member {
        Member {
            user_id: id.into(),
            display_name: name.into(),
            ..Default::default()
        }
    }

    fn receipts_app(approved: bool) -> (App, Commands) {
        let (mut app, _account_commands) = app();
        let (service, mut commands) = crate::backend::Backend::recording();
        app.service = service;
        app.accounts[0].id = Some(ACCOUNT.into());
        app.chats = vec![
            Chat {
                id: CHAT.into(),
                members: vec![member("u-ada", "Ada Lovelace")],
                ..Default::default()
            },
            Chat {
                id: GROUP.into(),
                kind: ChatKind::Group,
                members: vec![member("u-ada", "Ada Lovelace"), member("u-bea", "Bea")],
                ..Default::default()
            },
            Chat {
                id: MEETING.into(),
                kind: ChatKind::Meeting,
                ..Default::default()
            },
        ];
        plugin_entry(&mut app, "p", &["receipts"]);
        if approved {
            app.settings.plugins[0]
                .approved_needs
                .push("receipts".into());
        }
        let mut state = PluginState {
            running: true,
            offers: vec![Capability::ReadReceipts],
            needs: vec![Need::Receipts],
            ..Default::default()
        };
        state.listening.push(ACCOUNT.into());
        state.listening_services.insert(
            ACCOUNT.into(),
            AccountServices {
                services: Some(vec!["receipts".into()]),
                unavailable: Vec::new(),
            },
        );
        app.plugins.insert("p".into(), state);
        sent(&mut commands);
        (app, commands)
    }

    fn opened(commands: &mut Commands) -> Vec<String> {
        sent(commands)
            .into_iter()
            .filter_map(|command| match command {
                Command::Service(ServiceCommand::PluginSend {
                    id,
                    message:
                        HostMessage::OpenChat {
                            account,
                            conversation,
                        },
                }) => Some(format!(
                    "{id} {account} {}",
                    conversation.as_deref().unwrap_or("none")
                )),
                _ => None,
            })
            .collect()
    }

    fn open(app: &mut App, chat: &str) {
        app.open = Some(ConversationId::Chat(chat.into()));
        app.sync_open_chat();
    }

    #[test]
    fn the_open_chat_is_sent_once_per_change_and_only_for_chats_with_receipts() {
        let (mut app, mut commands) = receipts_app(true);
        app.sync_open_chat();
        assert_eq!(opened(&mut commands), ["p u-me.t1 none"]);
        open(&mut app, CHAT);
        app.sync_open_chat();
        assert_eq!(opened(&mut commands), [format!("p u-me.t1 {CHAT}")]);
        open(&mut app, MEETING);
        assert_eq!(opened(&mut commands), ["p u-me.t1 none"]);
        open(&mut app, GROUP);
        assert_eq!(opened(&mut commands), [format!("p u-me.t1 {GROUP}")]);
        app.open = Some(ConversationId::Channel {
            team: "t".into(),
            channel: "c".into(),
        });
        app.sync_open_chat();
        assert_eq!(opened(&mut commands), ["p u-me.t1 none"]);
    }

    #[test]
    fn nothing_is_sent_until_the_need_is_approved_and_then_it_is() {
        let (mut app, mut commands) = receipts_app(false);
        open(&mut app, CHAT);
        assert!(opened(&mut commands).is_empty());
        app.settings.plugins[0]
            .approved_needs
            .push("receipts".into());
        app.sync_open_chat();
        assert_eq!(opened(&mut commands), [format!("p u-me.t1 {CHAT}")]);
        // A stop and a new start tell the plugin again.
        app.plugins.get_mut("p").unwrap().running = false;
        app.sync_open_chat();
        app.plugins.get_mut("p").unwrap().running = true;
        app.sync_open_chat();
        assert_eq!(opened(&mut commands), [format!("p u-me.t1 {CHAT}")]);
    }

    #[test]
    fn read_times_give_sent_seen_and_seen_by_everyone() {
        let (mut app, _commands) = receipts_app(true);
        app.on_plugin_receipts(
            "p",
            ACCOUNT,
            GROUP,
            &[
                ("u-ada".into(), 100),
                ("u-bea".into(), 50),
                ("u-me".into(), 900),
            ],
        );
        let label = |app: &App, at| app.read_state(GROUP, at).map(|s| s.label);
        assert_eq!(label(&app, 40).as_deref(), Some("Seen by everyone"));
        assert_eq!(label(&app, 60).as_deref(), Some("Seen by Ada Lovelace"));
        assert_eq!(label(&app, 200).as_deref(), Some("Sent"));
        // Cy joined and has no read point: not everyone has read.
        app.chats[1].members.push(member("u-cy", "Cy"));
        assert_eq!(
            label(&app, 40).as_deref(),
            Some("Seen by Ada Lovelace, Bea")
        );
        // A 1:1 the other person has not read at all yet still says Sent.
        app.on_plugin_receipts("p", ACCOUNT, CHAT, &[]);
        assert_eq!(
            app.read_state(CHAT, 1).map(|s| s.label).as_deref(),
            Some("Sent")
        );
        app.on_plugin_receipts("p", ACCOUNT, CHAT, &[("u-ada".into(), 100)]);
        let one = app.read_state(CHAT, 100).unwrap();
        assert!(one.everyone && one.seen);
        assert_eq!(one.label, "Seen");
        app.on_plugin_receipts_off("p", ACCOUNT, CHAT, ReceiptsOff::SettingOff);
        assert_eq!(app.read_state(CHAT, 1), None);
    }

    #[test]
    fn receipts_from_elsewhere_or_for_other_places_are_ignored() {
        let (mut app, _commands) = receipts_app(true);
        let ada = [("u-ada".to_owned(), 100)];
        app.on_plugin_receipts("q", ACCOUNT, CHAT, &ada);
        app.on_plugin_receipts("p", "u-x.t9", CHAT, &ada);
        app.on_plugin_receipts("p", ACCOUNT, "19:unknown@thread.v2", &ada);
        app.on_plugin_receipts("p", ACCOUNT, MEETING, &ada);
        assert_eq!(app.read_state(CHAT, 1), None);
        assert_eq!(app.read_state(MEETING, 1), None);
        // Only the person's own read time: the other person has not read.
        app.on_plugin_receipts("p", ACCOUNT, CHAT, &[("u-me".into(), 100)]);
        assert_eq!(
            app.read_state(CHAT, 1).map(|s| s.label).as_deref(),
            Some("Sent")
        );
    }

    #[test]
    fn ticks_show_only_while_the_plugin_says_receipts_are_live() {
        let (mut app, _commands) = receipts_app(true);
        app.on_plugin_receipts("p", ACCOUNT, CHAT, &[("u-ada".into(), 100)]);
        assert!(app.read_state(CHAT, 1).is_some());
        // Its option off, or the person's Teams setting off: no `receipts`.
        app.plugins.get_mut("p").unwrap().listening_services.insert(
            ACCOUNT.into(),
            AccountServices {
                services: Some(Vec::new()),
                unavailable: vec![("receipts".into(), "teams-setting".into())],
            },
        );
        assert_eq!(app.read_state(CHAT, 1), None);
        app.plugins
            .get_mut("p")
            .unwrap()
            .listening_services
            .get_mut(ACCOUNT)
            .unwrap()
            .services = Some(vec!["receipts".into()]);
        assert!(app.read_state(CHAT, 1).is_some());
        app.clear_receipts();
        assert_eq!(app.read_state(CHAT, 1), None);
    }

    #[test]
    fn the_tick_column_is_kept_before_any_read_time_arrives() {
        let (mut app, _commands) = receipts_app(true);
        assert_eq!(app.read_state(CHAT, 1), None, "nothing reported yet");
        assert!(app.receipts_gutter(CHAT), "the column is kept already");
        assert!(app.receipts_gutter(GROUP));
        assert!(!app.receipts_gutter(MEETING), "meeting chats get no ticks");
        app.plugins.get_mut("p").unwrap().running = false;
        assert!(!app.receipts_gutter(CHAT), "no plugin, no column");
    }
}
