//! The Unread section's pure logic: one card per unread chat, and which
//! cards show for a search, a type chip, a time window and a sort. No
//! interface or app state here; `ui::unread` draws the result.

use crate::model::{Chat, ChatKind, ConversationId, Message, Millis};

const DAY_MS: i64 = 86_400_000;

/// One unread chat with the messages that make it unread.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Index of the account the chat belongs to.
    pub account: usize,
    pub conversation: ConversationId,
    pub title: String,
    pub kind: ChatKind,
    pub muted: bool,
    pub mentions_me: bool,
    pub urgent: bool,
    pub important: bool,
    /// When the newest unread message arrived.
    pub newest: Millis,
    /// The unread messages, oldest first.
    pub messages: Vec<Message>,
}

impl Card {
    /// The card of an unread chat. `None` when the chat has no unread cached
    /// message and is not marked unread.
    pub fn build(
        account: usize,
        chat: &Chat,
        messages: Vec<Message>,
        me: &str,
        muted: bool,
    ) -> Option<Card> {
        if messages.is_empty() && !chat.marked_unread {
            return None;
        }
        let newest = messages
            .iter()
            .map(|m| m.created)
            .max()
            .or(chat.preview.as_ref().map(|p| p.at))
            .unwrap_or(chat.updated);
        Some(Card {
            account,
            conversation: ConversationId::Chat(chat.id.clone()),
            title: chat.title(me),
            kind: chat.kind,
            muted,
            mentions_me: messages.iter().any(|m| m.mentions(me)),
            urgent: messages.iter().any(|m| m.urgent),
            important: messages.iter().any(|m| m.importance_high),
            newest,
            messages,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KindFilter {
    #[default]
    All,
    Mentions,
    OneOnOne,
    Group,
    Meeting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Since {
    #[default]
    All,
    Today,
    Yesterday,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Priority,
    Newest,
    Oldest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub query: String,
    pub kind: KindFilter,
    pub since: Since,
    /// Only this account's cards (Unified view).
    pub account: Option<usize>,
}

/// What the summary strip shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub mentions: usize,
    pub chats: usize,
    pub channels: usize,
}

/// A card's priority: mention 0, urgent 1, important 2, then 1:1 3, group 4,
/// meeting 5. Lower comes first.
pub fn rank(card: &Card) -> u8 {
    if card.mentions_me {
        0
    } else if card.urgent {
        1
    } else if card.important {
        2
    } else {
        match card.kind {
            ChatKind::OneOnOne => 3,
            ChatKind::Group => 4,
            ChatKind::Meeting => 5,
        }
    }
}

pub fn counts(cards: &[Card]) -> Counts {
    Counts {
        mentions: cards.iter().filter(|c| c.mentions_me).count(),
        chats: cards.len(),
        channels: 0,
    }
}

fn matches_query(card: &Card, needle: &str) -> bool {
    needle.is_empty()
        || card.title.to_lowercase().contains(needle)
        || card.messages.iter().any(|m| {
            m.author.to_lowercase().contains(needle)
                || m.body.to_plain().to_lowercase().contains(needle)
        })
}

/// The cards to show, in order. Muted cards always come after unmuted ones.
pub fn visible<'a>(
    cards: &'a [Card],
    filter: &Filter,
    sort: Sort,
    now: Millis,
    tz_offset_ms: i64,
) -> Vec<&'a Card> {
    let needle = filter.query.trim().to_lowercase();
    let today = (now + tz_offset_ms).div_euclid(DAY_MS) * DAY_MS - tz_offset_ms;
    let mut shown: Vec<&Card> = cards
        .iter()
        .filter(|card| filter.account.is_none_or(|a| card.account == a))
        .filter(|card| match filter.kind {
            KindFilter::All => true,
            KindFilter::Mentions => card.mentions_me,
            KindFilter::OneOnOne => card.kind == ChatKind::OneOnOne,
            KindFilter::Group => card.kind == ChatKind::Group,
            KindFilter::Meeting => card.kind == ChatKind::Meeting,
        })
        .filter(|card| match filter.since {
            Since::All => true,
            Since::Today => card.newest >= today,
            Since::Yesterday => card.newest >= today - DAY_MS && card.newest < today,
        })
        .filter(|card| matches_query(card, &needle))
        .collect();
    shown.sort_by(|a, b| {
        a.muted.cmp(&b.muted).then_with(|| match sort {
            Sort::Priority => rank(a).cmp(&rank(b)).then_with(|| b.newest.cmp(&a.newest)),
            Sort::Newest => b.newest.cmp(&a.newest),
            Sort::Oldest => a.newest.cmp(&b.newest),
        })
    });
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::RichText;

    fn card(id: &str, kind: ChatKind, newest: Millis) -> Card {
        Card {
            account: 0,
            conversation: ConversationId::Chat(id.into()),
            title: id.into(),
            kind,
            muted: false,
            mentions_me: false,
            urgent: false,
            important: false,
            newest,
            messages: Vec::new(),
        }
    }

    fn ids(cards: Vec<&Card>) -> Vec<String> {
        cards.iter().map(|c| c.title.clone()).collect()
    }

    fn three() -> Vec<Card> {
        let mut group = card("group", ChatKind::Group, 10);
        group.mentions_me = true;
        let mut meeting = card("meeting", ChatKind::Meeting, 20);
        meeting.urgent = true;
        vec![card("one", ChatKind::OneOnOne, 30), group, meeting]
    }

    #[test]
    fn priority_order_is_mention_urgent_one_on_one() {
        let cards = three();
        let got = visible(&cards, &Filter::default(), Sort::Priority, 100, 0);
        assert_eq!(ids(got), ["group", "meeting", "one"]);
        assert_eq!(rank(&cards[0]), 3);
        assert_eq!(rank(&cards[1]), 0);
        assert_eq!(rank(&cards[2]), 1);
    }

    #[test]
    fn query_matches_title_sender_or_text_case_insensitively() {
        let mut by_text = card("a", ChatKind::Group, 1);
        by_text.messages.push(Message {
            author: "Ada".into(),
            body: RichText::plain("Ready to Deploy?"),
            ..Default::default()
        });
        let by_title = card("Deploy room", ChatKind::Group, 2);
        let mut by_sender = card("c", ChatKind::Group, 3);
        by_sender.messages.push(Message {
            author: "Deployer".into(),
            ..Default::default()
        });
        let none = card("d", ChatKind::Group, 4);
        let cards = vec![by_text, by_title, by_sender, none];
        let filter = Filter {
            query: "deploy".into(),
            ..Default::default()
        };
        let got = visible(&cards, &filter, Sort::Newest, 100, 0);
        assert_eq!(ids(got), ["c", "Deploy room", "a"]);
        assert_eq!(
            visible(&cards, &Filter::default(), Sort::Newest, 100, 0).len(),
            4
        );
    }

    #[test]
    fn counts_mentions_and_chats() {
        assert_eq!(
            counts(&three()),
            Counts {
                mentions: 1,
                chats: 3,
                channels: 0
            }
        );
    }

    #[test]
    fn muted_sort_last() {
        let mut muted = card("muted", ChatKind::OneOnOne, 99);
        muted.mentions_me = true;
        muted.muted = true;
        let cards = vec![muted, card("plain", ChatKind::Meeting, 1)];
        for sort in [Sort::Priority, Sort::Newest, Sort::Oldest] {
            let got = visible(&cards, &Filter::default(), sort, 100, 0);
            assert_eq!(ids(got), ["plain", "muted"], "{sort:?}");
        }
    }

    #[test]
    fn since_today_uses_local_midnight() {
        let hour = 3_600_000;
        // UTC+2: local midnight of day 10 is 22:00 UTC of day 9.
        let tz = 2 * hour;
        let midnight = 10 * DAY_MS - tz;
        let now = midnight + 5 * hour;
        let cards = vec![
            card("after", ChatKind::Group, midnight),
            card("before", ChatKind::Group, midnight - 1),
            card("yesterday-start", ChatKind::Group, midnight - DAY_MS),
            card("older", ChatKind::Group, midnight - DAY_MS - 1),
        ];
        let today = Filter {
            since: Since::Today,
            ..Default::default()
        };
        assert_eq!(
            ids(visible(&cards, &today, Sort::Newest, now, tz)),
            ["after"]
        );
        let yesterday = Filter {
            since: Since::Yesterday,
            ..Default::default()
        };
        assert_eq!(
            ids(visible(&cards, &yesterday, Sort::Newest, now, tz)),
            ["before", "yesterday-start"]
        );
    }

    #[test]
    fn oldest_sort_reverses_newest() {
        let cards = three();
        let newest = ids(visible(&cards, &Filter::default(), Sort::Newest, 100, 0));
        let mut oldest = ids(visible(&cards, &Filter::default(), Sort::Oldest, 100, 0));
        oldest.reverse();
        assert_eq!(newest, oldest);
    }

    #[test]
    fn build_needs_messages_or_a_manual_mark() {
        let chat = Chat {
            id: "c".into(),
            ..Default::default()
        };
        assert!(Card::build(0, &chat, Vec::new(), "me", false).is_none());
        let marked = Chat {
            marked_unread: true,
            ..chat
        };
        assert!(Card::build(0, &marked, Vec::new(), "me", false).is_some());
    }
}
