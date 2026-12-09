use super::*;

/// The most unread messages one chat's card carries.
pub const UNREAD_MESSAGE_LIMIT: usize = 50;

/// Drops what never counts as unread: system events, deleted messages and
/// the person's own.
fn keep_unread(messages: &mut Vec<Message>, me: &str) {
    messages.retain(|m| !m.system && !m.deleted && !m.is_from(me));
}

impl Worker {
    /// Answers `AccountCommand::Unread` from the local cache only.
    pub(super) fn unread(&mut self, chats: Vec<(ConversationId, Option<crate::model::Millis>)>) {
        let Some(account) = &self.account else { return };
        let me = account.record.user_id().to_owned();
        let store = Arc::clone(&account.store);
        let out = self.out.clone();
        tokio::spawn(async move {
            let lists = {
                let store = store.lock().unwrap_or_else(|p| p.into_inner());
                chats
                    .into_iter()
                    .map(|(chat, after)| {
                        let mut found = store
                            .messages_after(&chat, after, UNREAD_MESSAGE_LIMIT)
                            .unwrap_or_else(|_| {
                                log::warn!("could not read the cached unread messages");
                                Vec::new()
                            });
                        keep_unread(&mut found, &me);
                        (chat, found)
                    })
                    .collect()
            };
            out.send(AccountEvent::Unread(lists));
        });
    }

    /// Answers `AccountCommand::UnreadPosts` from the local cache only: the
    /// cached root posts the hints named, grouped by thread.
    pub(super) fn unread_posts(
        &mut self,
        channels: Vec<(ConversationId, Vec<crate::unread::Post>)>,
    ) {
        let Some(account) = &self.account else { return };
        let me = account.record.user_id().to_owned();
        let store = Arc::clone(&account.store);
        let out = self.out.clone();
        tokio::spawn(async move {
            let lists = {
                let store = store.lock().unwrap_or_else(|p| p.into_inner());
                channels
                    .into_iter()
                    .map(|(channel, posts)| {
                        let mut roots: Vec<String> = Vec::new();
                        for post in &posts {
                            if !roots.contains(&post.root) {
                                roots.push(post.root.clone());
                            }
                        }
                        let cached = store.messages_by_ids(&channel, &roots).unwrap_or_else(|_| {
                            log::warn!("could not read the cached channel posts");
                            Vec::new()
                        });
                        (channel, crate::unread::resolve(cached, &posts, &me))
                    })
                    .collect()
            };
            out.send(AccountEvent::UnreadPosts(lists));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_messages_drop_mine_and_system() {
        let make = |id: &str, author: &str, system: bool, deleted: bool| Message {
            id: id.into(),
            author_id: Some(author.into()),
            system,
            deleted,
            ..Default::default()
        };
        let mut messages = vec![
            make("theirs", "u-ada", false, false),
            make("mine", "u-me", false, false),
            make("event", "u-ada", true, false),
            make("gone", "u-ada", false, true),
        ];
        keep_unread(&mut messages, "u-me");
        let ids: Vec<_> = messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["theirs"]);
    }
}
