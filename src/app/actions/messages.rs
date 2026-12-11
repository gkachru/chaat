//! App actions: messages.

use super::super::*;

impl App {
    pub(in crate::app) fn apply_edit(
        &mut self,
        conversation: ConversationId,
        message: String,
        text: String,
    ) {
        let html = html::compose(&text);
        if let Some(entry) = self.conversations.get_mut(&conversation)
            && let Some(found) = entry.find_mut(&message)
        {
            found.body = html::parse(&html);
            found.edited = true;
        }
        self.send_account(AccountCommand::Edit {
            conversation: conversation.clone(),
            message,
            html,
        });
        self.drafts.remove(&conversation);
    }

    pub(in crate::app) fn apply_delete(&mut self, conversation: ConversationId, message: String) {
        if let Some(entry) = self.conversations.get_mut(&conversation)
            && let Some(found) = entry.find_mut(&message)
        {
            found.deleted = true;
            found.body = html::RichText::default();
        }
        self.send_account(AccountCommand::Delete {
            conversation,
            message,
        });
    }

    pub(in crate::app) fn apply_react(
        &mut self,
        conversation: ConversationId,
        message: String,
        emoji: String,
        on: bool,
    ) {
        let me = self.me().to_owned();
        if let Some(entry) = self.conversations.get_mut(&conversation)
            && let Some(found) = entry.find_mut(&message)
        {
            toggle_reaction(&mut found.reactions, &emoji, &me, on);
        }
        // The Unread cards hold their own copies of the messages.
        for unread in self
            .unread_messages
            .get_mut(&conversation)
            .into_iter()
            .flatten()
        {
            if unread.id == message {
                toggle_reaction(&mut unread.reactions, &emoji, &me, on);
            }
        }
        for thread in self
            .unread_threads
            .get_mut(&conversation)
            .into_iter()
            .flatten()
        {
            if thread.root.id == message {
                toggle_reaction(&mut thread.root.reactions, &emoji, &me, on);
            }
            for reply in thread.replies.iter_mut().filter(|r| r.id == message) {
                toggle_reaction(&mut reply.reactions, &emoji, &me, on);
            }
        }
        self.send_account(AccountCommand::React {
            conversation,
            message,
            emoji,
            on,
        });
    }

    pub(in crate::app) fn apply_load_older(&mut self, conversation: ConversationId) {
        if !self.demo {
            let resource = Resource::Messages(conversation.clone());
            if self.loading.contains(&resource) {
                return;
            }
            let before = self.conversations.get(&conversation).and_then(|c| {
                c.messages
                    .iter()
                    .filter(|m| m.delivery == Delivery::Sent)
                    .map(|m| m.created)
                    .min()
            });
            self.loading.insert(resource);
            self.backend.send(AccountCommand::LoadOlder {
                conversation,
                before,
            });
        } else if let Some(entry) = self.conversations.get_mut(&conversation) {
            entry.more = false;
        }
    }

    /// Asks Graph for a thread's replies, at most once a minute per thread.
    pub(in crate::app) fn apply_load_replies(
        &mut self,
        conversation: ConversationId,
        message: String,
    ) {
        let now = Instant::now();
        let entry = self.conversations.entry(conversation.clone()).or_default();
        if entry
            .replies_asked
            .get(&message)
            .is_some_and(|at| now.duration_since(*at) < Self::REPLIES_REUSE)
        {
            return;
        }
        entry.replies_asked.insert(message.clone(), now);
        self.send_account(AccountCommand::LoadReplies {
            conversation,
            root: message,
        });
    }

    pub(in crate::app) fn apply_toggle_thread(&mut self, root: String) {
        if let Some(open) = self.open.clone() {
            let entry = self.conversations.entry(open).or_default();
            entry.heights.remove(&root);
            if !entry.expanded.remove(&root) {
                entry.expanded.insert(root);
            }
            entry.layout.invalidate();
        }
    }

    pub(in crate::app) fn apply_retry_send(
        &mut self,
        conversation: ConversationId,
        local_id: String,
    ) {
        if let Some(pending) = self.pending_sends.get(&local_id).cloned() {
            if let Some(entry) = self.conversations.get_mut(&conversation)
                && let Some(found) = entry.find_mut(&local_id)
            {
                found.delivery = Delivery::Sending;
            }
            self.backend
                .send(AccountCommand::Send(crate::outbox::SendPayload {
                    conversation,
                    local_id,
                    html: pending.html,
                    reply_to: pending.reply_to,
                    mentions: pending.mentions,
                    files: pending.files,
                    images: pending.images,
                    recipients: pending.recipients,
                }));
        }
    }

    pub(in crate::app) fn apply_find_next(&mut self, step: i32, ctx: &egui::Context) {
        self.find_remote_now(ctx);
        if let Some(find) = &mut self.find
            && !find.hits.is_empty()
        {
            let count = find.hits.len() as i64;
            find.current = (find.current as i64 + i64::from(step)).rem_euclid(count) as usize;
            self.jump_to = Some(find.hits[find.current].message_id.clone());
        }
    }

    pub(in crate::app) fn apply_delete_failed(
        &mut self,
        conversation: ConversationId,
        local_id: String,
    ) {
        if let Some(entry) = self.conversations.get_mut(&conversation) {
            entry.layout.invalidate();
            entry.heights.remove(&local_id);
            entry.messages.retain(|m| m.id != local_id);
            for message in &mut entry.messages {
                message.replies.retain(|r| r.id != local_id);
            }
        }
        self.pending_sends.remove(&local_id);
        self.send_account(AccountCommand::DropOutbox(local_id));
    }

    /// Asks for each photo not loaded yet, or whose texture was evicted;
    /// the demo has no directory to ask.
    pub(in crate::app) fn apply_load_photos(&mut self, users: Vec<String>, ctx: &egui::Context) {
        if self.demo {
            return;
        }
        for user in users {
            let missing = match self.photos.get(&user) {
                Some(Image::Ready(uri)) => !crate::images::contains(ctx, uri),
                None => true,
                _ => false,
            };
            if missing {
                self.photos.insert(user.clone(), Image::Loading);
                self.backend.send(AccountCommand::Photo(user));
            }
        }
    }

    pub(in crate::app) fn apply_load_media(&mut self, url: String, ctx: &egui::Context) {
        let missing = match self.media.get(&url) {
            Some(Image::Ready(uri)) => !crate::images::contains(ctx, uri),
            None => true,
            _ => false,
        };
        if missing {
            let demo = self.demo;
            self.media.insert(url.clone(), Image::Loading);
            if demo {
                self.media.insert(url, Image::Missing);
            } else {
                self.backend.send(AccountCommand::Media(url));
            }
        }
    }

    /// Puts a draft or sending image's bytes back in the image cache after
    /// eviction. False when `uri` is not one of them.
    pub(in crate::app) fn restore_local_image(&self, uri: &str, ctx: &egui::Context) -> bool {
        let local = self
            .accounts
            .iter()
            .flat_map(|a| {
                a.drafts
                    .values()
                    .flat_map(|d| &d.images)
                    .chain(a.pending_sends.values().flat_map(|s| &s.images))
            })
            .find(|image| image.uri() == uri)
            .cloned();
        let Some(image) = local else { return false };
        crate::images::include(ctx, uri.to_owned(), image.png);
        true
    }

    pub(in crate::app) fn apply_preview_image(&mut self, uri: String, ctx: &egui::Context) {
        if !crate::images::contains(ctx, &uri) {
            self.restore_local_image(&uri, ctx);
        }
        // A message's image (a sending one's too) is shown by its source
        // URL, so the viewer can step through the conversation's album from
        // it. Its local bytes were put back above, so nothing is fetched for it.
        let src = self.media.iter().find_map(|(url, state)| {
            matches!(state, Image::Ready(stored) if *stored == uri).then(|| url.clone())
        });
        if let Some(src) = src {
            self.apply_view_image(src, ctx);
            return;
        }
        self.overlay = Some(Overlay::ImagePreview(Preview::Local(uri)));
    }

    pub(in crate::app) fn apply_search_messages(&mut self, query: String) {
        self.switcher.searched = query.clone();
        self.switcher.hits.clear();
        self.switcher.remote_hits.clear();
        if query.trim().is_empty() {
            return;
        }
        self.switcher.unified_hits.clear();
        if self.unified_view() {
            // One search per signed-in account; each answer fills its own
            // entries in `unified_hits`.
            for index in 0..self.accounts.len() {
                if self.accounts[index].id.is_none() {
                    continue;
                }
                let found = self.in_account(index, |app| {
                    if app.demo {
                        app.local_search(&query)
                    } else {
                        app.backend.send(AccountCommand::Search(query.clone()));
                        Vec::new()
                    }
                });
                self.switcher
                    .unified_hits
                    .extend(found.into_iter().map(|hit| (index, hit)));
            }
            return;
        }
        if self.demo {
            self.switcher.hits = self.local_search(&query);
        } else {
            self.backend.send(AccountCommand::Search(query));
        }
    }

    /// Opens or updates find. A query of two characters or more searches the
    /// local cache at once; Microsoft Search (three or more) waits until the
    /// query has been still for `FIND_REMOTE_DELAY` or Enter is pressed.
    pub(in crate::app) fn find_query(&mut self, query: String) {
        let Some(conversation) = self.open.clone() else {
            return;
        };
        let find = self.find.get_or_insert_with(Default::default);
        find.query = query.clone();
        if find.searched == query {
            return;
        }
        find.searched = query.clone();
        find.hits.clear();
        find.current = 0;
        self.find_remote = None;
        if query.trim().chars().count() >= 2 && !self.demo {
            if query.trim().chars().count() >= 3 {
                self.find_remote = Some((
                    conversation.clone(),
                    query.clone(),
                    Instant::now() + Self::FIND_REMOTE_DELAY,
                ));
            }
            self.backend.send(AccountCommand::SearchIn {
                conversation,
                query,
                remote: false,
            });
        }
    }

    /// Sends the waiting Microsoft Search once it is due (`now` at or past
    /// its deadline). Drops it when find closed, the
    /// conversation changed or the query moved on. While it waits, asks for
    /// one repaint at its deadline, so the frame that sends it runs.
    pub(in crate::app) fn send_due_find_search(&mut self, now: Instant, ctx: &egui::Context) {
        let Some((conversation, query, due)) = self.find_remote.take() else {
            return;
        };
        let current = self.open.as_ref() == Some(&conversation)
            && self
                .find
                .as_ref()
                .is_some_and(|find| find.searched == query);
        if !current {
            return;
        }
        if now < due {
            ctx.request_repaint_after(due - now);
            self.find_remote = Some((conversation, query, due));
            return;
        }
        self.backend.send(AccountCommand::SearchIn {
            conversation,
            query,
            remote: true,
        });
    }

    /// Enter in the find bar: Microsoft Search for the query now, if it is
    /// still waiting.
    pub(in crate::app) fn find_remote_now(&mut self, ctx: &egui::Context) {
        if let Some((_, _, due)) = &mut self.find_remote {
            *due = Instant::now();
        }
        self.send_due_find_search(Instant::now(), ctx);
    }

    /// Search over loaded messages, for the demo.
    pub(in crate::app) fn local_search(&self, query: &str) -> Vec<SearchHit> {
        let needle = query.to_lowercase();
        let mut hits: Vec<SearchHit> = self
            .conversations
            .iter()
            .flat_map(|(id, conversation)| {
                conversation
                    .messages
                    .iter()
                    .flat_map(|m| std::iter::once(m).chain(m.replies.iter()))
                    .filter(|m| !m.system && m.body.to_plain().to_lowercase().contains(&needle))
                    .map(move |m| SearchHit {
                        conversation: id.clone(),
                        message_id: m
                            .reply_to
                            .clone()
                            .filter(|_| id.is_channel())
                            .unwrap_or_else(|| m.id.clone()),
                        author: m.author.clone(),
                        snippet: m.body.summary(140),
                        at: m.created,
                    })
            })
            .collect();
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.at));
        hits.truncate(50);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{demo_app, sent};
    use crate::backend::Command;

    #[test]
    fn unified_search_asks_each_account() {
        let (mut app, _d) = demo_app();
        app.demo = false;
        app.unified = true;
        let (b0, mut r0) = Backend::recording();
        let (b1, mut r1) = Backend::recording();
        app.accounts[0].backend = b0;
        app.accounts[1].backend = b1;
        let ctx = egui::Context::default();
        app.apply(Action::SearchMessages("lunch".into()), &ctx);
        for rx in [&mut r0, &mut r1] {
            let found = sent(rx);
            assert_eq!(found.len(), 1);
            assert!(matches!(
                &found[0],
                Command::Account(AccountCommand::Search(q)) if q == "lunch"
            ));
        }
        assert_eq!(app.active, 0);
        // Not unified: only the active account is asked.
        app.unified = false;
        app.apply(Action::SearchMessages("lunch".into()), &ctx);
        assert_eq!(sent(&mut r0).len(), 1);
        assert!(sent(&mut r1).is_empty());
    }

    #[test]
    fn unified_demo_search_fills_hits_per_account() {
        let (mut app, _d) = demo_app();
        app.unified = true;
        let ctx = egui::Context::default();
        let word = app.accounts[1]
            .conversations
            .values()
            .flat_map(|c| c.messages.iter())
            .map(|m| m.body.to_plain())
            .find(|t| !t.trim().is_empty())
            .expect("a message in account 1");
        let word = word.split_whitespace().next().unwrap().to_string();
        app.apply(Action::SearchMessages(word), &ctx);
        assert!(app.switcher.unified_hits.iter().any(|(i, _)| *i == 1));
        assert_eq!(app.active, 0);
    }

    #[test]
    fn unified_results_replace_one_account_and_drop_stale() {
        let (mut app, _d) = demo_app();
        app.unified = true;
        let hit = |id: &str| SearchHit {
            conversation: ConversationId::Chat("c".into()),
            message_id: id.into(),
            author: String::new(),
            snippet: String::new(),
            at: 0,
        };
        app.switcher.searched = "q".into();
        app.switcher.unified_hits = vec![(0, hit("a")), (1, hit("b"))];
        let event = |query: &str, id: &str| AccountEvent::SearchResults {
            query: query.into(),
            hits: vec![hit(id)],
            remote: false,
        };
        let ctx = egui::Context::default();
        app.in_account(1, |a| a.handle(event("old", "x"), &ctx));
        assert_eq!(app.switcher.unified_hits.len(), 2);
        app.in_account(1, |a| a.handle(event("q", "c"), &ctx));
        let ids: Vec<(usize, &str)> = app
            .switcher
            .unified_hits
            .iter()
            .map(|(i, h)| (*i, h.message_id.as_str()))
            .collect();
        assert_eq!(ids, vec![(0, "a"), (1, "c")]);
        assert_eq!(app.active, 0);
    }
}
