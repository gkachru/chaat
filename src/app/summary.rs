//! Summaries of unread conversations with the local model (docs/llm.md): the
//! person's clicks and the automatic switch become requests, one at a time;
//! answers are kept for the run and only shown. The text of a request is
//! built here from the cards the app already holds (the local cache, no
//! Graph request) and handed to the service backend. Nothing here logs
//! prompts or answers.

use std::hash::{Hash, Hasher};

use super::App;
use crate::backend::ServiceCommand;
use crate::model::{ConversationId, Section};
use crate::summary::{DigestCard, Private, Target, Unit, build_digest_with, build_with, units};
use crate::unread::Card;

impl App {
    /// Whether a model is set, so summaries can be asked for.
    pub fn summaries_on(&self) -> bool {
        !self.settings.llm.model.trim().is_empty()
    }

    /// The key of an account index in the summaries and the Never summarize
    /// list.
    pub fn summary_account(&self, index: usize) -> String {
        self.accounts
            .get(index)
            .and_then(|a| a.id.clone())
            .unwrap_or_default()
    }

    /// Whether the card may be summarized at all: a model is set and the
    /// conversation is not on the Never summarize list.
    pub fn card_may_summarize(&self, card: &Card) -> bool {
        self.summaries_on()
            && self
                .settings
                .llm
                .may_summarize(&self.summary_account(card.account), card.id())
    }

    /// Whether the card has something worth summarizing that has no current
    /// summary and none on its way: what the Summarize button is for.
    pub fn card_needs_summary(&self, card: &Card) -> bool {
        if !self.card_may_summarize(card) {
            return false;
        }
        let account = self.summary_account(card.account);
        units(card, &account).iter().any(|unit| {
            unit.source.eligible()
                && !self.summaries.is_current(&unit.key, &unit.source.covers())
                && !self.summaries.is_pending(&unit.key)
        })
    }

    /// The cards the Unread list shows: the ones the filters let through,
    /// then the muted ones.
    pub(crate) fn visible_unread(&self) -> (Vec<Card>, Vec<Card>) {
        let view = &self.unread_view;
        let all: Vec<Card> = if view.snoozed {
            self.snoozed_cards()
                .into_iter()
                .map(|(card, _)| card)
                .collect()
        } else {
            self.unread_cards()
        };
        let now = crate::time::now();
        let visible = crate::unread::visible(
            &all,
            &view.filter,
            view.sort,
            now,
            crate::time::local_offset_ms(now),
        );
        let (muted, loud): (Vec<&Card>, Vec<&Card>) = visible.into_iter().partition(|c| c.muted);
        (
            loud.into_iter().cloned().collect(),
            muted.into_iter().cloned().collect(),
        )
    }

    /// Queues the request for one unit, unless it has a current summary or
    /// one is on its way. Whether it was queued.
    fn queue_unit(&mut self, unit: &Unit<'_>, model: &str) -> bool {
        let covers = unit.source.covers();
        if self.summaries.is_current(&unit.key, &covers) || self.summaries.is_pending(&unit.key) {
            return false;
        }
        let prompt = build_with(&unit.source, &self.settings.llm.summary_prompt);
        self.summaries
            .enqueue_card(unit.key.clone(), prompt, covers, model)
    }

    /// Queues what the card still needs. How many requests were queued.
    fn request_card(&mut self, card: &Card) -> usize {
        if !self.card_may_summarize(card) {
            return 0;
        }
        let model = self.settings.llm.model.trim().to_owned();
        let account = self.summary_account(card.account);
        let mut queued = 0;
        for unit in units(card, &account) {
            if unit.source.eligible() && self.queue_unit(&unit, &model) {
                queued += 1;
            }
        }
        queued
    }

    /// Summarize on a card: its summaries that are missing, stale or failed.
    pub(super) fn summarize_card(&mut self, account: usize, conversation: &ConversationId) {
        let card = self
            .unread_cards()
            .into_iter()
            .find(|c| c.account == account && c.conversation == *conversation);
        if let Some(card) = card {
            self.request_card(&card);
            self.pump_summaries();
        }
    }

    /// Sends the next queued request when none is out. A request whose
    /// conversation went on the Never summarize list meanwhile, or that has no
    /// model any more, is dropped, and the address is checked again.
    fn pump_summaries(&mut self) {
        let llm = self.settings.llm.clone();
        let model = llm.model.trim().to_owned();
        while let Some(job) = self.summaries.take_next(|job| {
            !model.is_empty()
                && job
                    .scope
                    .iter()
                    .all(|(account, conversation)| llm.may_summarize(account, conversation))
        }) {
            let base_url = self.settings.llm.base_url.clone();
            if let Err(error) = crate::llm::check_address(&base_url) {
                self.summaries.finish(job.id, Err(error.text().to_owned()));
                self.advance_digest();
                continue;
            }
            self.service.send(ServiceCommand::Summarize {
                id: job.id,
                base_url,
                model: job.model.clone(),
                temperature: self.settings.llm.temperature,
                max_tokens: self.settings.llm.max_tokens,
                prompt: job.prompt,
            });
            break;
        }
    }

    /// The model's answer, or its failure, for request `id`.
    pub fn handle_summary(&mut self, id: u64, result: Result<Private, String>) {
        if self.summaries.finish(id, result) {
            self.advance_digest();
            self.pump_summaries();
        }
    }

    /// Summarize all: asks for the missing summaries of the cards listed,
    /// then the digest of them.
    pub(super) fn summarize_all(&mut self) {
        if !self.summaries_on() || self.summaries.digest.as_ref().is_some_and(|d| d.busy()) {
            return;
        }
        let (loud, muted) = self.visible_unread();
        let mut cards = loud;
        if self.unread_view.muted_open {
            cards.extend(muted);
        }
        let model = self.settings.llm.model.trim().to_owned();
        let mut digest = Vec::new();
        for card in &cards {
            if !self.card_may_summarize(card) {
                continue;
            }
            let account = self.summary_account(card.account);
            let mut keys = Vec::new();
            let mut direct = Vec::new();
            for unit in units(card, &account) {
                if unit.source.eligible() {
                    self.queue_unit(&unit, &model);
                    keys.push(unit.key);
                } else {
                    // Short: its messages go in as they are, with no request.
                    direct.push(Private(unit.source.direct_text()));
                }
            }
            if keys.is_empty() && direct.is_empty() {
                continue;
            }
            digest.push(DigestCard {
                target: Target {
                    title: card.title.clone(),
                    account: card.account,
                    conversation: card.conversation.clone(),
                },
                flagged: card.mentions_me || card.urgent,
                keys,
                direct,
            });
        }
        if digest.is_empty() {
            return;
        }
        // What needs the person comes first; the rest keeps the list's order.
        digest.sort_by_key(|card| !card.flagged);
        self.summaries.start_digest(digest);
        self.advance_digest();
        self.pump_summaries();
    }

    /// Queues the digest request once every conversation's summary is in.
    fn advance_digest(&mut self) {
        if !self.summaries.digest_ready() {
            return;
        }
        let items = self.summaries.digest_items();
        if items.is_empty() {
            self.summaries
                .fail_digest("There was nothing to put in a digest.".to_owned());
            return;
        }
        let scope: Vec<(String, String)> = self
            .summaries
            .digest
            .as_ref()
            .map(|d| {
                d.cards
                    .iter()
                    .filter(|c| items.iter().any(|i| i.title == c.target.title))
                    .map(|c| {
                        let id = match &c.target.conversation {
                            ConversationId::Chat(id) => id.clone(),
                            ConversationId::Channel { channel, .. } => channel.clone(),
                        };
                        (self.summary_account(c.target.account), id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let model = self.settings.llm.model.trim().to_owned();
        self.summaries.enqueue_digest(
            build_digest_with(&items, &self.settings.llm.digest_prompt),
            scope,
            &model,
        );
    }

    /// Automatic summaries: with the switch on, the first visible card that
    /// has never been summarized in this run gets a request, one at a time,
    /// so the visible cards go first. Looks again only when the cards or the
    /// summaries changed.
    pub(super) fn queue_auto_summaries(&mut self) {
        if !self.settings.llm.auto_summaries
            || !self.summaries_on()
            || self.section != Section::Unread
            || !self.shows_workspace()
            || self.unread_view.snoozed
            || self.settings_page.is_some()
            || self.overlay.is_some()
            || self.summaries.running().is_some()
            || self.summaries.waiting() > 0
        {
            return;
        }
        let (loud, muted) = self.visible_unread();
        let mut cards = loud;
        if self.unread_view.muted_open {
            cards.extend(muted);
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.summaries.version.hash(&mut hasher);
        self.settings.llm.model.hash(&mut hasher);
        for card in &cards {
            (card.account, card.id(), card.newest, card.messages.len()).hash(&mut hasher);
        }
        let state = hasher.finish();
        if state == self.auto_summary_state {
            return;
        }
        self.auto_summary_state = state;
        let model = self.settings.llm.model.trim().to_owned();
        for card in &cards {
            if !self.card_may_summarize(card) {
                continue;
            }
            let account = self.summary_account(card.account);
            for unit in units(card, &account) {
                // Once: a unit that has any summary, even a stale or failed
                // one, is left to the person's click.
                if unit.source.eligible()
                    && self.summaries.get(&unit.key).is_none()
                    && self.queue_unit(&unit, &model)
                {
                    self.pump_summaries();
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::demo_app;
    use crate::backend::{Backend, Command};
    use crate::html::RichText;
    use crate::model::Message;
    use crate::summary::{self, Key};

    fn said(id: &str, author: &str, created: i64, text: &str) -> Message {
        Message {
            id: id.into(),
            author: author.into(),
            author_id: Some(format!("u-{author}")),
            created,
            body: RichText::plain(text),
            ..Default::default()
        }
    }

    type Commands = tokio::sync::mpsc::UnboundedReceiver<Command>;

    /// A demo app with a model set, a recording service and one unread chat
    /// holding `texts`. Returns the chat's id.
    fn app_with(texts: &[&str]) -> (App, tempfile::TempDir, Commands, String) {
        let (mut app, dir) = demo_app();
        app.demo = false;
        let (service, commands) = Backend::recording();
        app.service = service;
        app.settings.llm.model = "llama3".into();
        let me = app.me().to_owned();
        let id = {
            let chat = app
                .chats
                .iter_mut()
                .find(|c| c.is_unread(&me))
                .expect("an unread chat");
            chat.id.clone()
        };
        // Read every other chat so the card is the only one.
        let later = crate::time::now() + 10_000;
        for chat in &mut app.chats {
            if chat.id != id {
                chat.last_read = Some(later);
                chat.marked_unread = false;
            }
        }
        let now = crate::time::now();
        let messages: Vec<Message> = texts
            .iter()
            .enumerate()
            .map(|(n, text)| said(&format!("m{n}"), "Ada", now - 100_000 + n as i64, text))
            .collect();
        app.unread_messages
            .insert(ConversationId::Chat(id.clone()), messages);
        (app, dir, commands, id)
    }

    fn long() -> String {
        "word ".repeat(130)
    }

    fn sent(commands: &mut Commands) -> Vec<(u64, crate::summary::Prompt, String)> {
        let mut found = Vec::new();
        while let Ok(command) = commands.try_recv() {
            if let Command::Service(ServiceCommand::Summarize {
                id, prompt, model, ..
            }) = command
            {
                found.push((id, prompt, model));
            }
        }
        found
    }

    fn card_of(app: &App, id: &str) -> Card {
        app.unread_cards()
            .into_iter()
            .find(|c| c.id() == id)
            .expect("the card")
    }

    #[test]
    fn a_click_sends_one_request_with_the_plain_text() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        let card = card_of(&app, &id);
        app.summarize_card(card.account, &card.conversation);
        let requests = sent(&mut commands);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].2, "llama3");
        assert!(requests[0].1.user.contains("Unread:"));
        assert!(requests[0].1.bytes() <= summary::MAX_BYTES);
        // A second click while it is out sends nothing.
        app.summarize_card(card.account, &card.conversation);
        assert!(sent(&mut commands).is_empty());
    }

    #[test]
    fn requests_queue_and_go_out_one_at_a_time() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        // A second long chat.
        let second = {
            let mut copy = app.chats.iter().find(|c| c.id == id).unwrap().clone();
            copy.id = "19:second@thread.v2".into();
            copy.last_read = None;
            copy
        };
        let second_id = second.id.clone();
        app.chats.push(second);
        let now = crate::time::now();
        app.unread_messages.insert(
            ConversationId::Chat(second_id.clone()),
            vec![said("s0", "Bob", now - 50_000, &long())],
        );
        for chat in &mut app.chats {
            if chat.id == second_id {
                chat.marked_unread = true;
            }
        }
        let first = card_of(&app, &id);
        let other = card_of(&app, &second_id);
        app.summarize_card(first.account, &first.conversation);
        app.summarize_card(other.account, &other.conversation);
        let out = sent(&mut commands);
        assert_eq!(out.len(), 1, "one at a time");
        assert_eq!(app.summaries.waiting(), 1);
        app.handle_summary(out[0].0, Ok(Private("Ada asks for a review.".into())));
        let next = sent(&mut commands);
        assert_eq!(next.len(), 1, "the answer frees the next request");
        assert_ne!(next[0].0, out[0].0);
    }

    #[test]
    fn a_short_conversation_gets_no_request() {
        let (mut app, _dir, mut commands, id) = app_with(&["short one", "short two"]);
        let card = card_of(&app, &id);
        app.summarize_card(card.account, &card.conversation);
        assert!(sent(&mut commands).is_empty());
        assert!(app.summaries.running().is_none());
    }

    #[test]
    fn the_answer_is_kept_and_a_newer_message_makes_it_stale() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        let card = card_of(&app, &id);
        app.summarize_card(card.account, &card.conversation);
        let out = sent(&mut commands);
        app.handle_summary(out[0].0, Ok(Private("Summary text".into())));
        let account = app.summary_account(card.account);
        let key = Key {
            account,
            conversation: id.clone(),
            thread: None,
        };
        assert!(app.summaries.is_current(&key, "m0"));
        // A new message arrives: the summary no longer covers the newest.
        let now = crate::time::now();
        app.unread_messages
            .get_mut(&ConversationId::Chat(id.clone()))
            .unwrap()
            .push(said("m1", "Bob", now, "one more"));
        let card = card_of(&app, &id);
        let units = units(&card, &key.account);
        assert!(
            app.summaries
                .get(&key)
                .unwrap()
                .stale(&units[0].source.covers())
        );
        // Refresh asks again.
        app.summarize_card(card.account, &card.conversation);
        assert_eq!(sent(&mut commands).len(), 1);
    }

    #[test]
    fn a_failure_is_kept_and_retry_asks_again() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        let card = card_of(&app, &id);
        app.summarize_card(card.account, &card.conversation);
        let out = sent(&mut commands);
        app.handle_summary(
            out[0].0,
            Err("The model server did not answer in time.".into()),
        );
        let key = Key {
            account: app.summary_account(card.account),
            conversation: id.clone(),
            thread: None,
        };
        assert!(matches!(
            app.summaries.get(&key).unwrap().state,
            summary::State::Failed(_)
        ));
        app.summarize_card(card.account, &card.conversation);
        assert_eq!(sent(&mut commands).len(), 1, "Retry");
    }

    #[test]
    fn never_summarize_blocks_a_click_and_the_automatic_request() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        app.settings.llm.auto_summaries = true;
        app.section = Section::Unread;
        let card = card_of(&app, &id);
        let account = app.summary_account(card.account);
        app.settings
            .llm
            .never_summarize
            .entry(account)
            .or_default()
            .insert(id.clone());
        assert!(!app.card_may_summarize(&card));
        app.summarize_card(card.account, &card.conversation);
        app.queue_auto_summaries();
        assert!(sent(&mut commands).is_empty());
        assert!(app.summaries.running().is_none());
    }

    #[test]
    fn a_conversation_put_on_the_list_while_queued_is_not_sent() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        let card = card_of(&app, &id);
        // Something else is out, so this one waits.
        let account = app.summary_account(card.account);
        app.summaries.enqueue_card(
            Key {
                account: account.clone(),
                conversation: "other".into(),
                thread: None,
            },
            crate::summary::Prompt {
                system: "s".into(),
                user: "u".into(),
            },
            "1".into(),
            "llama3",
        );
        app.pump_summaries();
        assert_eq!(sent(&mut commands).len(), 1);
        app.summarize_card(card.account, &card.conversation);
        assert!(sent(&mut commands).is_empty(), "queued behind the first");
        app.settings
            .llm
            .never_summarize
            .entry(account)
            .or_default()
            .insert(id.clone());
        let first = app.summaries.running().unwrap();
        app.handle_summary(first, Ok(Private("x".into())));
        assert!(sent(&mut commands).is_empty(), "dropped at the last moment");
    }

    #[test]
    fn automatic_summaries_are_off_by_default_and_ask_once_when_on() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        app.section = Section::Unread;
        app.queue_auto_summaries();
        assert!(sent(&mut commands).is_empty(), "the switch is off");
        app.settings.llm.auto_summaries = true;
        app.queue_auto_summaries();
        let out = sent(&mut commands);
        assert_eq!(out.len(), 1);
        // It failed: not asked again by itself.
        app.handle_summary(
            out[0].0,
            Err("The model server did not answer in time.".into()),
        );
        app.queue_auto_summaries();
        app.queue_auto_summaries();
        assert!(sent(&mut commands).is_empty());
        // Another section: nothing.
        let _ = id;
        app.section = Section::Chats;
        app.settings.llm.model = "other".into();
        app.queue_auto_summaries();
        assert!(sent(&mut commands).is_empty());
    }

    #[test]
    fn a_non_local_address_never_leaves_the_app() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        app.settings.llm.base_url = "https://api.example.com/v1".into();
        let card = card_of(&app, &id);
        app.summarize_card(card.account, &card.conversation);
        assert!(sent(&mut commands).is_empty());
        let key = Key {
            account: app.summary_account(card.account),
            conversation: id,
            thread: None,
        };
        assert_eq!(
            app.summaries.get(&key).unwrap().state,
            summary::State::Failed("Chaat only talks to a model on this computer".into())
        );
    }

    #[test]
    fn summarize_all_summarizes_long_cards_then_asks_for_one_digest() {
        let (mut app, _dir, mut commands, id) = app_with(&[&long()]);
        app.section = Section::Unread;
        // A short chat that contributes its text directly.
        let short = {
            let mut copy = app.chats.iter().find(|c| c.id == id).unwrap().clone();
            copy.id = "19:short@thread.v2".into();
            copy.topic = Some("Lunch".into());
            copy.marked_unread = true;
            copy
        };
        let short_id = short.id.clone();
        app.chats.push(short);
        let now = crate::time::now();
        app.unread_messages.insert(
            ConversationId::Chat(short_id),
            vec![said("x0", "Cy", now - 1_000, "Lunch at noon?")],
        );
        app.summarize_all();
        let out = sent(&mut commands);
        assert_eq!(out.len(), 1, "the long chat first");
        assert!(out[0].1.user.contains("Unread:"));
        assert!(app.summaries.digest.as_ref().unwrap().busy());
        app.handle_summary(out[0].0, Ok(Private("Ada wants a review today.".into())));
        let digest = sent(&mut commands);
        assert_eq!(digest.len(), 1, "then one digest request");
        let user = &digest[0].1.user;
        assert!(user.contains("Ada wants a review today."), "{user}");
        assert!(user.contains("Lunch at noon?"), "{user}");
        assert!(
            !user.contains("word word word"),
            "not the raw long messages"
        );
        assert!(digest[0].1.bytes() <= summary::MAX_BYTES);
        app.handle_summary(
            digest[0].0,
            Ok(Private("Everything else\n- Lunch: lunch".into())),
        );
        assert!(matches!(
            app.summaries.digest.as_ref().unwrap().stage,
            summary::Stage::Done { .. }
        ));
        app.summaries.dismiss_digest();
        assert!(app.summaries.digest.is_none());
    }
}
