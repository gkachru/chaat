//! Unread channels in the Unread section: the new posts and replies a live
//! updates plugin named (ids only, kept locally), the cached messages they
//! resolve to, and clearing them. Nothing here is read state in Teams: Graph
//! keeps none for channels, so Mark read clears the channel on this device.

use super::{App, UNREAD_FETCH_LIMIT};
use crate::backend::AccountCommand;
use crate::model::{Access, ConversationId};
use crate::sync::{Resource, Trigger};
use crate::unread::{self, Card, ChannelUnread, Posts};

impl App {
    /// The cards of this account's unread channels (the active account).
    pub(super) fn unread_channel_cards(&self, index: usize) -> Vec<Card> {
        let account = &self.accounts[index];
        let me = account.me();
        account
            .unread_channels
            .iter()
            .filter_map(|(channel, posts)| {
                let conversation = account.channel_conversation_of(channel)?;
                let threads = account
                    .unread_threads
                    .get(&conversation)
                    .cloned()
                    .unwrap_or_default();
                let seen = posts.iter().map(|p| p.at).max().unwrap_or(0);
                let mut card = Card::channel(
                    index,
                    conversation.clone(),
                    account.title_of(&conversation),
                    threads,
                    seen,
                    me,
                );
                card.muted = self.settings.notify.muted_channels.contains(channel);
                Some(card)
            })
            .collect()
    }

    /// Whether Chaat may ask Graph for channel messages: the account granted
    /// reading them and Graph has not refused.
    fn channel_reading(&self) -> bool {
        self.channel_access == Access::Granted
    }

    /// The channels saved before the last exit, merged with the ones marked
    /// since; the older posts first.
    pub(super) fn on_unread_channels(&mut self, loaded: Posts) {
        for (channel, mut posts) in loaded {
            for post in self.unread_channels.remove(&channel).unwrap_or_default() {
                unread::add_post(&mut posts, post);
            }
            self.unread_channels.insert(channel, posts);
        }
        if self.section == crate::model::Section::Unread {
            self.refresh_unread();
        }
    }

    /// What the cache holds of the unread channels' new posts. Opening the
    /// section is the person looking, so posts the cache lacks are fetched
    /// through the same paths as opening the channel: the channel's newest
    /// messages, and the replies of a cached post. Only channels this account
    /// lists and hints named, with `Trigger::Opened` through `claim`, once per
    /// visit and within the visit's shared cap.
    pub(super) fn on_unread_posts(&mut self, lists: Vec<(ConversationId, ChannelUnread)>) {
        for (conversation, found) in lists {
            let ConversationId::Channel { channel, .. } = &conversation else {
                continue;
            };
            if !self.unread_channels.contains_key(channel)
                || self.channel_conversation(channel).as_ref() != Some(&conversation)
            {
                continue;
            }
            if self.section == crate::model::Section::Unread && self.channel_reading() {
                let mut visit = self.unread_visit.borrow_mut();
                let page = !found.absent_roots.is_empty()
                    && visit.ask(format!("page:{channel}"), UNREAD_FETCH_LIMIT);
                let roots: Vec<String> = found
                    .absent_replies
                    .iter()
                    .filter(|root| {
                        visit.ask(format!("replies:{channel}:{root}"), UNREAD_FETCH_LIMIT)
                    })
                    .cloned()
                    .collect();
                drop(visit);
                if page {
                    self.send_account(AccountCommand::Fetch {
                        resource: Resource::Messages(conversation.clone()),
                        trigger: Trigger::Opened,
                    });
                }
                for root in roots {
                    self.send_account(AccountCommand::LoadReplies {
                        conversation: conversation.clone(),
                        root,
                    });
                }
            }
            self.unread_threads.insert(conversation, found.threads);
        }
    }

    /// Clears a channel's unread mark on this device (opening it, Mark read,
    /// Mark all read) and keeps the change. Whether it was unread.
    pub(super) fn forget_unread_channel(&mut self, channel: &str) -> bool {
        if self.unread_channels.remove(channel).is_none() {
            return false;
        }
        self.unread_threads.retain(
            |id, _| !matches!(id, ConversationId::Channel { channel: c, .. } if c == channel),
        );
        self.save_unread_channels();
        true
    }

    pub(super) fn save_unread_channels(&self) {
        self.send_account(AccountCommand::SaveUnreadChannels(
            self.unread_channels.clone(),
        ));
    }

    /// Saves one account's unread channels, whichever account is active.
    pub(super) fn save_unread_channels_of(&mut self, index: usize) {
        self.in_account(index, |app| app.save_unread_channels());
    }

    /// Whether `id` is a channel the account holds unread (a chat id never
    /// is).
    pub(super) fn is_unread_channel(&self, account: usize, id: &str) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|a| a.unread_channels.contains_key(id))
    }

    /// Mark read on a card or Mark all read: clears these unread channels
    /// (account index, thread id) on this device.
    pub(super) fn clear_unread_channels(&mut self, ids: &[(usize, String)]) {
        for (account, id) in ids {
            if *account < self.accounts.len() {
                self.in_account(*account, |app| app.forget_unread_channel(id));
            }
        }
    }
}

impl super::Account {
    /// The conversation of a channel this account lists, by its thread id.
    pub(super) fn channel_conversation_of(&self, channel: &str) -> Option<ConversationId> {
        self.channels.iter().find_map(|(team, channels)| {
            channels
                .iter()
                .any(|known| known.id == channel)
                .then(|| ConversationId::Channel {
                    team: team.clone(),
                    channel: channel.to_owned(),
                })
        })
    }
}
