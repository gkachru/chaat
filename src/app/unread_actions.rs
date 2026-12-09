//! Acting from an Unread card: replying, snoozing, undoing a Mark read and
//! opening the next unread conversation. The views only push the actions.

use std::time::Duration;

use super::App;
use crate::model::{Action, ConversationId, Millis};
use crate::unread::{self, Card, Filter, Snooze, SnoozeFor, Snoozes, Sort};

impl App {
    /// The snooze hiding `card` at `now`, if any.
    pub(crate) fn snooze_of(&self, card: &Card, now: Millis) -> Option<Snooze> {
        self.accounts
            .get(card.account)?
            .snoozes
            .get(card.id())
            .copied()
            .filter(|s| s.active(card.newest, now))
    }

    /// The cards snoozed right now with their snoozes, soonest to wake first.
    pub(crate) fn snoozed_cards(&self) -> Vec<(Card, Snooze)> {
        let now = crate::time::now();
        let accounts = self.unread_accounts();
        let mut found: Vec<(Card, Snooze)> = self
            .cards_where(|id| {
                accounts
                    .iter()
                    .any(|&a| self.accounts[a].snoozes.contains_key(id))
            })
            .into_iter()
            .filter_map(|card| {
                let snooze = self.snooze_of(&card, now)?;
                Some((card, snooze))
            })
            .collect();
        found.sort_by_key(|(_, s)| s.until);
        found
    }

    /// How many unread chats and channels are snoozed now, in the accounts
    /// the Unread section lists (the rail's badge leaves them out).
    pub(crate) fn snoozed_unread(&self) -> usize {
        let any = self
            .unread_accounts()
            .iter()
            .any(|&a| !self.accounts[a].snoozes.is_empty());
        if !any {
            return 0;
        }
        // Muted channels are not in the badge, so they are not taken off it.
        self.snoozed_cards()
            .iter()
            .filter(|(card, _)| !(card.conversation.is_channel() && card.muted))
            .count()
    }

    /// Asks egui to wake once, when the next snooze ends, so the card shows
    /// again. Not a timer that fetches anything.
    pub(crate) fn schedule_snooze_wake(&self, ctx: &egui::Context) {
        let now = crate::time::now();
        let next = self
            .accounts
            .iter()
            .flat_map(|a| a.snoozes.values())
            .map(|s| s.until)
            .filter(|until| *until > now)
            .min();
        if let Some(until) = next {
            let wait = u64::try_from(until - now).unwrap_or(0) + 100;
            ctx.request_repaint_after(Duration::from_millis(wait));
        }
    }

    /// The snoozes saved before the last exit, merged under the ones made
    /// since.
    pub(super) fn on_snoozes(&mut self, loaded: Snoozes) {
        for (id, snooze) in loaded {
            self.snoozes.entry(id).or_insert(snooze);
        }
        if unread::prune_snoozes(&mut self.snoozes, crate::time::now()) {
            self.save_snoozes();
        }
    }

    pub(super) fn save_snoozes(&self) {
        self.send_account(crate::backend::AccountCommand::SaveSnoozes(
            self.snoozes.clone(),
        ));
    }

    pub(super) fn apply_snooze_card(&mut self, account: usize, chat: String, when: SnoozeFor) {
        if account >= self.accounts.len() {
            return;
        }
        let now = crate::time::now();
        let newest = self
            .unread_cards()
            .iter()
            .find(|c| c.account == account && c.id() == chat)
            .map_or(0, |c| c.newest);
        let until = when.until(now, crate::time::local_offset_ms(now));
        self.unread_view.card_left(account, &chat);
        self.in_account(account, |app| {
            unread::prune_snoozes(&mut app.snoozes, now);
            // A message at or before now is already counted; a newer one wakes
            // the card.
            app.snoozes.insert(
                chat,
                Snooze {
                    until,
                    since: now.max(newest),
                },
            );
            app.save_snoozes();
        });
    }

    pub(super) fn apply_unsnooze_card(&mut self, account: usize, chat: String) {
        if account >= self.accounts.len() {
            return;
        }
        self.in_account(account, |app| {
            if app.snoozes.remove(&chat).is_some() {
                app.save_snoozes();
            }
        });
    }

    /// Replies from a card: marks it read, then sends through the normal send
    /// path in the card's account, so a failure stays visible with Retry.
    /// The card is marked first because the person's own message would
    /// otherwise make the chat read and drop the card from the list.
    pub(super) fn apply_reply_from_card(
        &mut self,
        account: usize,
        conversation: ConversationId,
        root: Option<String>,
        text: String,
        ctx: &egui::Context,
    ) {
        if text.trim().is_empty() || account >= self.accounts.len() {
            return;
        }
        let id = match &conversation {
            ConversationId::Chat(id) => id.clone(),
            ConversationId::Channel { channel, .. } => channel.clone(),
        };
        self.apply_mark_unread_card_read(account, id, ctx);
        self.apply_for_account(
            account,
            Action::Send {
                conversation,
                text,
                reply_to: root,
                mentions: Vec::new(),
                files: Vec::new(),
                images: Vec::new(),
            },
            ctx,
        );
    }

    /// Makes the card last marked read this visit unread again: a chat goes
    /// back through `MarkChatUnread`, a channel gets its saved posts back.
    pub(super) fn apply_undo_unread_read(&mut self) {
        let Some(undo) = self.unread_view.undo.pop() else {
            return;
        };
        self.unread_view
            .read
            .remove(&(undo.account, undo.chat.clone()));
        self.unread_view
            .kept
            .retain(|k| !(k.account == undo.account && k.id() == undo.chat));
        if undo.account >= self.accounts.len() {
            return;
        }
        self.in_account(undo.account, |app| match undo.posts {
            Some(posts) => {
                app.unread_channels.insert(undo.chat, posts);
                app.save_unread_channels();
                if app.section == crate::model::Section::Unread {
                    app.refresh_unread();
                }
            }
            None => {
                // Put the old read time back first: the card then shows its
                // unread messages again, not just "Marked as unread".
                if let Some(previous) = undo.last_read
                    && let Some(entry) = app.chats.iter_mut().find(|c| c.id == undo.chat)
                {
                    entry.last_read = previous;
                }
                app.mark_chat_unread(undo.chat);
            }
        });
    }

    /// The conversation Alt Shift Down opens: the top card under the default
    /// filters, not snoozed (the list leaves those out), muted or read this
    /// visit.
    pub(super) fn next_unread_card(&self) -> Option<Card> {
        let now = crate::time::now();
        let cards = self.unread_cards();
        unread::visible(
            &cards,
            &Filter::default(),
            Sort::Priority,
            now,
            crate::time::local_offset_ms(now),
        )
        .into_iter()
        .find(|c| {
            !c.muted
                && !self
                    .unread_view
                    .read
                    .contains(&(c.account, c.id().to_owned()))
        })
        .cloned()
    }

    pub(super) fn apply_open_next_unread(&mut self, ctx: &egui::Context) {
        let Some(card) = self.next_unread_card() else {
            return;
        };
        if card.account != self.active {
            self.apply_switch_account(card.account);
        }
        self.apply_one(card.open_action(), ctx);
    }
}
