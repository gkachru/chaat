//! Live updates through a plugin (docs/realtime.md#through-a-live-updates-plugin):
//! the plugin that offers `chat_events` says which chat or channel changed,
//! by id only, and Chaat fetches it through Graph with `Trigger::Push`, within
//! the push budget. While a plugin's live updates are live for an account,
//! that account uses no Graph push. Nothing here polls, and no hint ever
//! carries message text.

use super::App;
use crate::backend::AccountCommand;
use crate::model::ConversationId;
use crate::plugin::registry::{Capability, Need};

/// The `listening` service that says live updates are live for an account.
pub(super) const CHAT_EVENTS_SERVICE: &str = "chat_events";

impl App {
    /// The plugin whose live updates Chaat uses: the first enabled one in list
    /// order that is running and offers `chat_events`, once the person allowed
    /// its `chat_events` need.
    pub fn chat_events_owner(&self) -> Option<String> {
        let owner = self.owner_of(Capability::ChatEvents)?;
        self.settings
            .plugins
            .iter()
            .find(|entry| entry.id == owner)
            .is_some_and(|entry| Self::plugin_need_effective(entry, Need::ChatEvents))
            .then_some(owner)
    }

    /// Whether a plugin's live updates are live for account `index`: the
    /// owner, allowed, names `chat_events` among the account's services.
    pub fn chat_events_live_for(&self, index: usize) -> bool {
        if self.demo {
            return false;
        }
        let (Some(plugin), Some(account)) = (
            self.chat_events_owner(),
            self.accounts
                .get(index)
                .and_then(|account| account.id.as_ref()),
        ) else {
            return false;
        };
        self.plugins.get(&plugin).is_some_and(|state| {
            state.running
                && state
                    .listening_services
                    .get(account)
                    .and_then(|services| services.services.as_ref())
                    .is_some_and(|services| services.iter().any(|s| s == CHAT_EVENTS_SERVICE))
        })
    }

    /// Tells each account backend whether live updates are live for it, when
    /// that changes. Runs after each frame's actions; it sends only on a
    /// change.
    pub(super) fn sync_chat_events(&mut self) {
        for index in 0..self.accounts.len() {
            let live = self.chat_events_live_for(index);
            let account = &mut self.accounts[index];
            if account.chat_events_live != live {
                account.chat_events_live = live;
                account.backend.send(AccountCommand::ChatEventsLive(live));
            }
        }
    }

    /// A chat or channel changed, says plugin `plugin`. Only the owner is
    /// heard, only for an account it is live for, and only for a chat, or a
    /// channel the person has open in this run (so its team is known and
    /// channel reading is allowed). The backend fetches it within the push
    /// budget; a forged line can cause fetches within those limits and
    /// nothing else. `unread`: a new message by someone else, which marks a
    /// listed channel unread unless it is open; the hint's `root` and
    /// `message` ids are kept with it (ids only, untrusted: they are only
    /// ever looked up in the cache or asked of Graph under that channel).
    pub(super) fn on_plugin_chat_event(
        &mut self,
        plugin: &str,
        account: &str,
        conversation: &str,
        unread: bool,
        ids: (Option<&str>, Option<&str>),
    ) {
        let Some(index) = self.chat_events_target(plugin, account) else {
            return;
        };
        if unread && is_channel_thread(conversation) {
            self.mark_channel_unread(index, conversation, ids);
        }
        let target = &self.accounts[index];
        let id = if is_channel_thread(conversation) {
            if !crate::auth::has_scope(&target.granted, crate::auth::CHANNEL_READ_SCOPE) {
                return;
            }
            let Some(team) = target.channels.iter().find_map(|(team, channels)| {
                channels
                    .iter()
                    .any(|channel| channel.id == conversation)
                    .then(|| team.clone())
            }) else {
                return;
            };
            let id = ConversationId::Channel {
                team,
                channel: conversation.to_owned(),
            };
            if !target.conversations.contains_key(&id) {
                return;
            }
            id
        } else if target.chats.iter().any(|chat| chat.id == conversation) {
            ConversationId::Chat(conversation.to_owned())
        } else {
            // A chat Chaat does not have (new, or made up): the chat list
            // shows it if it exists; its messages load when opened.
            target.backend.send(AccountCommand::ChatsChanged);
            return;
        };
        target.backend.send(AccountCommand::ChatChanged(id));
    }

    /// Marks a channel the account lists unread, unless it is the one open
    /// in that account, keeps the post or reply the hint named, and saves the
    /// set in the cache. At most `UNREAD_CHANNEL_LIMIT` channels and
    /// `unread::POST_LIMIT` posts each.
    fn mark_channel_unread(
        &mut self,
        index: usize,
        channel: &str,
        (root, message): (Option<&str>, Option<&str>),
    ) {
        let account = &mut self.accounts[index];
        let listed = account
            .channels
            .values()
            .flatten()
            .any(|known| known.id == channel);
        let open = matches!(
            &account.open,
            Some(ConversationId::Channel { channel: open, .. }) if open == channel
        );
        let known = account.unread_channels.contains_key(channel);
        if !listed || open || (!known && account.unread_channels.len() >= UNREAD_CHANNEL_LIMIT) {
            return;
        }
        let mut changed = !known;
        let posts = account
            .unread_channels
            .entry(channel.to_owned())
            .or_default();
        // A new post names itself; a reply names its post.
        if let Some(root) = root.or(message) {
            changed |= crate::unread::add_post(
                posts,
                crate::unread::Post {
                    root: root.to_owned(),
                    message: message.unwrap_or(root).to_owned(),
                    at: crate::time::now(),
                },
            );
        }
        if !changed {
            return;
        }
        self.save_unread_channels_of(index);
        if self.section == crate::model::Section::Unread {
            self.in_account(index, |app| app.refresh_unread_channel(channel));
        }
    }

    /// The plugin's connection for an account came back after a drop:
    /// refresh the chat list once, as after missed notices.
    pub(super) fn on_plugin_chat_events_resync(&mut self, plugin: &str, account: &str) {
        if let Some(index) = self.chat_events_target(plugin, account) {
            self.accounts[index]
                .backend
                .send(AccountCommand::ChatsChanged);
        }
    }

    /// The account a live updates line counts for: from the owner, for an
    /// account it is live for.
    fn chat_events_target(&self, plugin: &str, account: &str) -> Option<usize> {
        if self.chat_events_owner().as_deref() != Some(plugin) {
            return None;
        }
        let index = self.account_index(account)?;
        self.chat_events_live_for(index).then_some(index)
    }
}

/// The most channels kept unread for one account.
const UNREAD_CHANNEL_LIMIT: usize = 1000;

/// Whether a thread id is a team channel's (`@thread.tacv2`, or the older
/// `@thread.skype`).
pub(super) fn is_channel_thread(conversation: &str) -> bool {
    conversation.ends_with("@thread.tacv2") || conversation.ends_with("@thread.skype")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PluginState;
    use crate::app::tests::{app, plugin_entry, sent};
    use crate::backend::Command;
    use crate::model::Channel;
    use crate::plugin::event::AccountServices;

    const ACCOUNT: &str = "u-me.t1";
    const CHAT: &str = "19:a_b@unq.gbl.spaces";
    const TEAM: &str = "team-1";
    const CHANNEL: &str = "19:general@thread.tacv2";

    type Commands = tokio::sync::mpsc::UnboundedReceiver<Command>;

    /// An app whose plugin `p` offers live updates, says they are live for
    /// the account, and (when `approved`) is allowed `chat_events`.
    fn events_app(approved: bool) -> (App, Commands) {
        let (mut app, mut commands) = app();
        app.accounts[0].id = Some(ACCOUNT.into());
        app.accounts[0].chats = vec![crate::model::Chat {
            id: CHAT.into(),
            ..Default::default()
        }];
        plugin_entry(&mut app, "p", &["chat_events"]);
        if approved {
            app.settings.plugins[0]
                .approved_needs
                .push("chat_events".into());
        }
        let mut state = PluginState {
            running: true,
            offers: vec![Capability::ChatEvents],
            needs: vec![Need::ChatEvents],
            ..Default::default()
        };
        state.listening.push(ACCOUNT.into());
        state.listening_services.insert(
            ACCOUNT.into(),
            AccountServices {
                services: Some(vec!["calls".into(), CHAT_EVENTS_SERVICE.into()]),
                unavailable: Vec::new(),
            },
        );
        app.plugins.insert("p".into(), state);
        sent(&mut commands);
        (app, commands)
    }

    fn shown(commands: &mut Commands) -> Vec<String> {
        sent(commands)
            .into_iter()
            .filter_map(|command| match command {
                Command::Account(
                    command @ (AccountCommand::ChatEventsLive(_)
                    | AccountCommand::ChatChanged(_)
                    | AccountCommand::ChatsChanged),
                ) => Some(format!("{command:?}")),
                _ => None,
            })
            .collect()
    }

    fn live(on: bool) -> String {
        format!("{:?}", AccountCommand::ChatEventsLive(on))
    }

    fn changed(id: ConversationId) -> String {
        format!("{:?}", AccountCommand::ChatChanged(id))
    }

    fn set_services(app: &mut App, services: &[&str]) {
        app.plugins
            .get_mut("p")
            .unwrap()
            .listening_services
            .get_mut(ACCOUNT)
            .unwrap()
            .services = Some(services.iter().map(|s| (*s).to_owned()).collect());
    }

    #[test]
    fn the_backend_hears_once_when_live_updates_start_and_stop() {
        let (mut app, mut commands) = events_app(true);
        app.sync_chat_events();
        assert_eq!(shown(&mut commands), [live(true)]);
        app.sync_chat_events();
        assert!(shown(&mut commands).is_empty(), "only on a change");
        set_services(&mut app, &["calls"]);
        app.sync_chat_events();
        assert_eq!(shown(&mut commands), [live(false)]);
    }

    #[test]
    fn without_approval_nothing_is_live() {
        let (mut app, mut commands) = events_app(false);
        assert_eq!(app.chat_events_owner(), None);
        app.sync_chat_events();
        assert!(shown(&mut commands).is_empty());
        app.on_plugin_chat_event("p", ACCOUNT, CHAT, true, (None, None));
        assert!(shown(&mut commands).is_empty());
    }

    #[test]
    fn a_stopped_plugin_is_no_longer_live() {
        let (mut app, mut commands) = events_app(true);
        app.sync_chat_events();
        sent(&mut commands);
        app.plugins.get_mut("p").unwrap().running = false;
        app.sync_chat_events();
        assert_eq!(shown(&mut commands), [live(false)]);
    }

    #[test]
    fn an_unknown_chat_refreshes_only_the_chat_list() {
        let (mut app, mut commands) = events_app(true);
        app.accounts[0].chats.clear();
        app.on_plugin_chat_event("p", ACCOUNT, CHAT, true, (None, None));
        assert_eq!(
            shown(&mut commands),
            [format!("{:?}", AccountCommand::ChatsChanged)]
        );
    }

    #[test]
    fn a_resync_refreshes_the_chat_list_only_from_the_live_owner() {
        let (mut app, mut commands) = events_app(true);
        app.on_plugin_chat_events_resync("other", ACCOUNT);
        app.on_plugin_chat_events_resync("p", "u-x.t9");
        assert!(shown(&mut commands).is_empty());
        app.on_plugin_chat_events_resync("p", ACCOUNT);
        assert_eq!(
            shown(&mut commands),
            [format!("{:?}", AccountCommand::ChatsChanged)]
        );
    }

    #[test]
    fn a_chat_event_asks_the_account_to_fetch_the_chat() {
        let (mut app, mut commands) = events_app(true);
        app.on_plugin_chat_event("p", ACCOUNT, CHAT, true, (None, None));
        assert_eq!(
            shown(&mut commands),
            [changed(ConversationId::Chat(CHAT.into()))]
        );
    }

    #[test]
    fn events_from_others_unknown_accounts_or_while_not_live_are_dropped() {
        let (mut app, mut commands) = events_app(true);
        app.on_plugin_chat_event("other", ACCOUNT, CHAT, true, (None, None));
        app.on_plugin_chat_event("p", "u-x.t9", CHAT, true, (None, None));
        set_services(&mut app, &["calls"]);
        app.on_plugin_chat_event("p", ACCOUNT, CHAT, true, (None, None));
        assert!(shown(&mut commands).is_empty());
    }

    #[test]
    fn a_channel_counts_only_when_open_and_readable() {
        let (mut app, mut commands) = events_app(true);
        let id = ConversationId::Channel {
            team: TEAM.into(),
            channel: CHANNEL.into(),
        };
        // Unknown channel: dropped.
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        app.accounts[0].channels.insert(
            TEAM.into(),
            vec![Channel {
                id: CHANNEL.into(),
                team_id: TEAM.into(),
                ..Default::default()
            }],
        );
        // Known but not opened in this run: dropped.
        app.accounts[0].granted = crate::auth::CHANNEL_READ_SCOPE.into();
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        app.accounts[0]
            .conversations
            .insert(id.clone(), Default::default());
        // Open, but channel reading not granted: dropped.
        app.accounts[0].granted.clear();
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        assert!(shown(&mut commands).is_empty());
        app.accounts[0].granted = crate::auth::CHANNEL_READ_SCOPE.into();
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        assert_eq!(shown(&mut commands), [changed(id)]);
    }

    fn saved(commands: &mut Commands) -> Vec<Vec<String>> {
        sent(commands)
            .into_iter()
            .filter_map(|command| match command {
                Command::Account(AccountCommand::SaveUnreadChannels(channels)) => {
                    Some(channels.into_keys().collect())
                }
                _ => None,
            })
            .collect()
    }

    /// Someone else's post marks a listed channel unread, whether or not it
    /// was ever opened and without channel reading; opening it clears it.
    #[test]
    fn a_post_by_someone_else_marks_a_channel_unread_until_opened() {
        let (mut app, mut commands) = events_app(true);
        let id = ConversationId::Channel {
            team: TEAM.into(),
            channel: CHANNEL.into(),
        };
        // Not in the account's channel lists: ignored.
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        assert!(app.accounts[0].unread_channels.is_empty());
        app.accounts[0].channels.insert(
            TEAM.into(),
            vec![Channel {
                id: CHANNEL.into(),
                team_id: TEAM.into(),
                ..Default::default()
            }],
        );
        // An edit, or the person's own post: not unread.
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, false, (None, None));
        // Another plugin: not heard.
        app.on_plugin_chat_event("other", ACCOUNT, CHANNEL, true, (None, None));
        assert!(app.accounts[0].unread_channels.is_empty());
        assert!(saved(&mut commands).is_empty());

        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        assert_eq!(
            saved(&mut commands),
            [vec![CHANNEL.to_owned()]],
            "saved once"
        );
        assert_eq!(app.accounts[0].unread_channel_count(&Default::default()), 1);
        assert_eq!(app.accounts[0].team_unread(TEAM, &Default::default()), 1);

        app.open_conversation(id);
        assert_eq!(app.accounts[0].unread_channel_count(&Default::default()), 0);
        assert_eq!(saved(&mut commands), [Vec::<String>::new()]);
        // While it is open, new posts do not mark it.
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (None, None));
        assert!(app.accounts[0].unread_channels.is_empty());
    }

    fn named(posts: &[(&str, &str)]) -> Vec<(String, String)> {
        posts
            .iter()
            .map(|(r, m)| ((*r).to_owned(), (*m).to_owned()))
            .collect()
    }

    fn list_channel(app: &mut App) {
        app.accounts[0].channels.insert(
            TEAM.into(),
            vec![Channel {
                id: CHANNEL.into(),
                team_id: TEAM.into(),
                ..Default::default()
            }],
        );
    }

    fn kept(app: &App) -> Vec<(String, String)> {
        named(
            &app.accounts[0].unread_channels[CHANNEL]
                .iter()
                .map(|p| (p.root.as_str(), p.message.as_str()))
                .collect::<Vec<_>>(),
        )
    }

    /// A hint's ids are kept with the channel: a new post names itself, a
    /// reply names its post. Each is saved; repeats are not.
    #[test]
    fn a_hint_keeps_the_post_and_reply_ids() {
        let (mut app, mut commands) = events_app(true);
        list_channel(&mut app);
        let hint = |app: &mut App, root, message| {
            app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (root, message))
        };
        hint(&mut app, Some("100"), Some("100"));
        hint(&mut app, Some("100"), Some("103"));
        hint(&mut app, Some("100"), Some("103"));
        hint(&mut app, None, Some("300"));
        hint(&mut app, Some("400"), None);
        // An edit names nothing new.
        app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, false, (Some("500"), Some("501")));
        assert_eq!(
            kept(&app),
            named(&[
                ("100", "100"),
                ("100", "103"),
                ("300", "300"),
                ("400", "400")
            ])
        );
        assert_eq!(saved(&mut commands).len(), 4, "once per change");
        assert!(
            app.accounts[0].unread_channels[CHANNEL]
                .iter()
                .all(|p| p.at > 0)
        );
    }

    #[test]
    fn at_most_fifty_posts_are_kept_per_channel() {
        let (mut app, _commands) = events_app(true);
        list_channel(&mut app);
        for n in 0..60 {
            let id = (1000 + n).to_string();
            app.on_plugin_chat_event("p", ACCOUNT, CHANNEL, true, (Some(&id), Some(&id)));
        }
        let posts = &app.accounts[0].unread_channels[CHANNEL];
        assert_eq!(posts.len(), crate::unread::POST_LIMIT);
        assert_eq!(posts[0].message, "1010", "the oldest were dropped");
        assert_eq!(posts[49].message, "1059");
    }

    #[test]
    fn unread_channels_from_the_cache_join_the_ones_marked() {
        let (mut app, _commands) = events_app(true);
        app.accounts[0]
            .unread_channels
            .insert("19:new@thread.tacv2".into(), Vec::new());
        app.handle(
            crate::backend::AccountEvent::UnreadChannels(
                [(CHANNEL.to_owned(), Vec::new())].into_iter().collect(),
            ),
            &egui::Context::default(),
        );
        assert_eq!(app.accounts[0].unread_channels.len(), 2);
    }

    #[test]
    fn it_provides_live_updates_and_says_what_stops() {
        let (app, _commands) = events_app(true);
        assert_eq!(app.plugin_provides("p"), [Capability::ChatEvents]);
        let consequences = app.turn_off_consequences("p").unwrap();
        assert!(consequences.contains("Live updates stop"), "{consequences}");
    }

    #[test]
    fn channel_threads_are_told_apart() {
        assert!(is_channel_thread(CHANNEL));
        assert!(is_channel_thread("19:x@thread.skype"));
        assert!(!is_channel_thread(CHAT));
        assert!(!is_channel_thread("19:group@thread.v2"));
    }
}
