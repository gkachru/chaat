//! Read receipts for one account: how far the other members of a chat have
//! read, as the plugin that offers `read_receipts` reports it. Kept in memory
//! only, never written to disk, and only for chats the person opened.
//!
//! A member has seen a message when their read time is at or after the
//! message's creation time. Read times only move forward.

use std::collections::BTreeMap;

use crate::model::Millis;

/// The most chats whose receipts are kept per account; opening more forgets
/// the one opened longest ago.
pub const CHAT_LIMIT: usize = 64;

/// The most members kept per chat (receipts stop at 20 people).
pub const MEMBER_LIMIT: usize = 32;

/// What is known about one chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatReceipts {
    /// Each other member's read time, by lowercase object id.
    Members(BTreeMap<String, Millis>),
    /// The chat shows no receipts.
    Off,
}

/// How far others have read a message of the person's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nobody has read it yet.
    Sent,
    /// Some members have, by object id (never all of them).
    By(Vec<String>),
    /// Every member Chaat knows of has.
    Everyone,
}

/// One account's receipts, by chat id, with the order chats were last updated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReceiptsState {
    chats: BTreeMap<String, ChatReceipts>,
    /// Chat ids, least recently updated first.
    order: Vec<String>,
}

impl ReceiptsState {
    fn touch(&mut self, chat: &str) {
        self.order.retain(|id| id != chat);
        self.order.push(chat.to_owned());
        while self.order.len() > CHAT_LIMIT {
            let oldest = self.order.remove(0);
            self.chats.remove(&oldest);
        }
    }

    /// Merges read times for `chat`, keeping the later time per member.
    pub fn merge(&mut self, chat: &str, members: &[(String, Millis)]) {
        let entry = self
            .chats
            .entry(chat.to_owned())
            .or_insert_with(|| ChatReceipts::Members(BTreeMap::new()));
        if matches!(entry, ChatReceipts::Off) {
            *entry = ChatReceipts::Members(BTreeMap::new());
        }
        let ChatReceipts::Members(known) = entry else {
            unreachable!("just made members")
        };
        for (user, read) in members {
            if let Some(time) = known.get_mut(user) {
                *time = (*time).max(*read);
            } else if known.len() < MEMBER_LIMIT {
                known.insert(user.clone(), *read);
            }
        }
        self.touch(chat);
    }

    /// The chat shows no receipts: forgets what was known for it.
    pub fn turn_off(&mut self, chat: &str) {
        self.chats.insert(chat.to_owned(), ChatReceipts::Off);
        self.touch(chat);
    }

    /// The members known for `chat` and their read times; `None` when the
    /// chat has no receipts (unknown or off).
    pub fn members(&self, chat: &str) -> Option<&BTreeMap<String, Millis>> {
        match self.chats.get(chat)? {
            ChatReceipts::Members(members) => Some(members),
            ChatReceipts::Off => None,
        }
    }

    /// Who has seen a message created at `created` in `chat`; `None` when the
    /// chat has no receipts. `others` is everyone else in the chat (lowercase
    /// object ids): a member the plugin never reported (one with no read
    /// point yet) has not read it. With `others` empty (members unknown),
    /// the reported members stand in.
    pub fn seen(&self, chat: &str, created: Millis, others: &[String]) -> Option<Seen> {
        let members = self.members(chat)?;
        let reported: Vec<String>;
        let others = if others.is_empty() {
            reported = members.keys().cloned().collect();
            if reported.is_empty() {
                return None;
            }
            &reported[..]
        } else {
            others
        };
        let readers: Vec<String> = others
            .iter()
            .filter(|user| members.get(*user).is_some_and(|read| *read >= created))
            .cloned()
            .collect();
        Some(if readers.is_empty() {
            Seen::Sent
        } else if readers.len() == others.len() {
            Seen::Everyone
        } else {
            Seen::By(readers)
        })
    }

    /// Forgets every chat.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, Millis)]) -> Vec<(String, Millis)> {
        items.iter().map(|(u, t)| ((*u).to_owned(), *t)).collect()
    }

    #[test]
    fn seen_compares_read_times_with_the_message_time() {
        let mut state = ReceiptsState::default();
        assert_eq!(state.seen("c", 10, &[]), None);
        state.merge("c", &pairs(&[("a", 100), ("b", 50)]));
        assert_eq!(state.seen("c", 40, &[]), Some(Seen::Everyone));
        assert_eq!(state.seen("c", 50, &[]), Some(Seen::Everyone));
        assert_eq!(state.seen("c", 60, &[]), Some(Seen::By(vec!["a".into()])));
        assert_eq!(state.seen("c", 101, &[]), Some(Seen::Sent));
    }

    #[test]
    fn a_member_without_a_read_point_has_not_read() {
        let mut state = ReceiptsState::default();
        state.merge("c", &pairs(&[("a", 100), ("b", 100)]));
        let everyone: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(
            state.seen("c", 50, &everyone),
            Some(Seen::By(vec!["a".into(), "b".into()]))
        );
        // A 1:1 where the other person has no read point yet: Sent.
        state.merge("d", &[]);
        assert_eq!(state.seen("d", 1, &["x".to_owned()]), Some(Seen::Sent));
        assert_eq!(state.seen("d", 1, &[]), None, "nobody known at all");
    }

    #[test]
    fn read_times_only_move_forward() {
        let mut state = ReceiptsState::default();
        state.merge("c", &pairs(&[("a", 100)]));
        state.merge("c", &pairs(&[("a", 90)]));
        assert_eq!(state.members("c").unwrap()["a"], 100);
        state.merge("c", &pairs(&[("a", 120), ("b", 5)]));
        assert_eq!(state.members("c").unwrap()["a"], 120);
        assert_eq!(state.members("c").unwrap().len(), 2);
    }

    #[test]
    fn an_off_chat_shows_nothing_until_receipts_come_again() {
        let mut state = ReceiptsState::default();
        state.merge("c", &pairs(&[("a", 100)]));
        state.turn_off("c");
        assert_eq!(state.seen("c", 1, &[]), None);
        state.merge("c", &pairs(&[("a", 100)]));
        assert_eq!(state.seen("c", 1, &[]), Some(Seen::Everyone));
    }

    #[test]
    fn chats_and_members_are_bounded() {
        let mut state = ReceiptsState::default();
        for n in 0..=CHAT_LIMIT {
            state.merge(&format!("c{n}"), &pairs(&[("a", 1)]));
        }
        assert!(
            state.members("c0").is_none(),
            "the oldest chat is forgotten"
        );
        assert!(state.members(&format!("c{CHAT_LIMIT}")).is_some());
        let many: Vec<(String, Millis)> = (0..MEMBER_LIMIT + 5)
            .map(|n| (format!("u{n}"), 1))
            .collect();
        state.merge("big", &many);
        assert_eq!(state.members("big").unwrap().len(), MEMBER_LIMIT);
        state.clear();
        assert!(state.members("big").is_none());
    }
}
