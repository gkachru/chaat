//! The Unread section's pure logic: one card per unread chat or channel, and
//! which cards show for a search, a type chip, a time window and a sort. No
//! interface or app state here; `ui::unread` draws the result.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{Action, Chat, ChatKind, ConversationId, Message, Millis};

const DAY_MS: i64 = 86_400_000;

/// The most new posts or replies kept per unread channel (ids only).
pub const POST_LIMIT: usize = 50;

/// A new channel post or reply a live updates hint named: ids and the time
/// Chaat heard of it, never text. Local only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    /// The thread's root post (the post itself when it is new).
    pub root: String,
    /// The new message: the root's id for a new post, a reply's id otherwise.
    pub message: String,
    /// When the hint arrived.
    #[serde(default)]
    pub at: Millis,
}

/// Unread channels (thread ids) with the new posts and replies named for
/// each. A channel can be unread without any named post.
pub type Posts = BTreeMap<String, Vec<Post>>;

/// Adds a post unless its message is already listed, dropping the oldest past
/// `POST_LIMIT`. Whether the list changed.
pub fn add_post(list: &mut Vec<Post>, post: Post) -> bool {
    if list.iter().any(|p| p.message == post.message) {
        return false;
    }
    list.push(post);
    let extra = list.len().saturating_sub(POST_LIMIT);
    list.drain(..extra);
    true
}

/// One thread of an unread channel: the root post (without its replies) and
/// the new messages in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub root: Message,
    /// The root post itself is new; otherwise it is only context.
    pub root_new: bool,
    /// The new replies, oldest first.
    pub replies: Vec<Message>,
}

/// What the cache holds for the posts one channel's hints named.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelUnread {
    pub threads: Vec<Thread>,
    /// Named roots the cache does not hold.
    pub absent_roots: Vec<String>,
    /// Roots the cache holds whose named reply is not cached.
    pub absent_replies: Vec<String>,
}

/// Whether a cached message counts as unread: not a system event, not
/// deleted, not the person's own.
fn is_new(message: &Message, me: &str) -> bool {
    !message.system && !message.deleted && !message.is_from(me)
}

/// Groups the named posts by thread from the cached root posts (`roots`, with
/// their cached replies). A thread shows its root as context and the named new
/// replies, or the new root itself.
pub fn resolve(roots: Vec<Message>, posts: &[Post], me: &str) -> ChannelUnread {
    let mut found = ChannelUnread::default();
    let mut seen: Vec<&str> = Vec::new();
    for post in posts {
        if seen.contains(&post.root.as_str()) {
            continue;
        }
        seen.push(&post.root);
        let Some(root) = roots.iter().find(|m| m.id == post.root) else {
            found.absent_roots.push(post.root.clone());
            continue;
        };
        let wanted = |id: &str| posts.iter().any(|p| p.root == post.root && p.message == id);
        let mut replies: Vec<Message> = root
            .replies
            .iter()
            .filter(|r| wanted(&r.id) && is_new(r, me))
            .cloned()
            .collect();
        replies.sort_by_key(|r| r.created);
        let missing = posts.iter().any(|p| {
            p.root == post.root
                && p.message != root.id
                && !root.replies.iter().any(|r| r.id == p.message)
        });
        if missing {
            found.absent_replies.push(post.root.clone());
        }
        let root_new = wanted(&root.id) && is_new(root, me);
        if root.deleted || (!root_new && replies.is_empty()) {
            continue;
        }
        found.threads.push(Thread {
            root: Message {
                replies: Vec::new(),
                ..root.clone()
            },
            root_new,
            replies,
        });
    }
    found.threads.sort_by_key(Thread::newest);
    found
}

impl Thread {
    /// When the thread's newest new message arrived.
    pub fn newest(&self) -> Millis {
        let root = if self.root_new { self.root.created } else { 0 };
        self.replies
            .iter()
            .map(|r| r.created)
            .max()
            .map_or(root, |reply| reply.max(root))
    }

    /// The new messages, oldest first.
    pub fn new_messages(&self) -> impl Iterator<Item = &Message> {
        self.root_new
            .then_some(&self.root)
            .into_iter()
            .chain(self.replies.iter())
    }
}

/// What one visit to the Unread section has fetched so far: a budget shared
/// by chats and channels, and what was already asked for.
#[derive(Debug, Default)]
pub struct Visit {
    spent: usize,
    asked: std::collections::HashSet<String>,
}

impl Visit {
    /// A new visit: nothing fetched yet.
    pub fn reset(&mut self) {
        *self = Visit::default();
    }

    /// Fetches still allowed under `limit`.
    pub fn left(&self, limit: usize) -> usize {
        limit.saturating_sub(self.spent)
    }

    /// Counts `n` fetches already made.
    pub fn spend(&mut self, n: usize) {
        self.spent += n;
    }

    /// Whether `key` may be fetched now: not asked before in this visit and
    /// within `limit`. Counts it when it may.
    pub fn ask(&mut self, key: String, limit: usize) -> bool {
        if self.spent >= limit || !self.asked.insert(key) {
            return false;
        }
        self.spent += 1;
        true
    }
}

/// What a card stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Chat(ChatKind),
    Channel,
}

/// One unread chat or channel with the messages that make it unread.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Index of the account the chat belongs to.
    pub account: usize,
    pub conversation: ConversationId,
    pub title: String,
    pub kind: CardKind,
    pub muted: bool,
    pub mentions_me: bool,
    pub urgent: bool,
    pub important: bool,
    /// When the newest unread message arrived.
    pub newest: Millis,
    /// The unread messages, oldest first.
    pub messages: Vec<Message>,
    /// A channel's unread threads, oldest first (empty for a chat, or when
    /// the cache holds none of the named posts).
    pub threads: Vec<Thread>,
    /// A chat's cached message just before the first unread one (dimmed
    /// context; `None` when the cache lacks it).
    pub context: Option<Message>,
}

impl Card {
    /// The chat's or channel's id, the key the section's actions use.
    pub fn id(&self) -> &str {
        match &self.conversation {
            ConversationId::Chat(id) => id,
            ConversationId::Channel { channel, .. } => channel,
        }
    }

    /// The card of an unread channel. `seen` is when Chaat first heard of
    /// the newest new post (0 when unknown), used when no message is cached.
    pub fn channel(
        account: usize,
        conversation: ConversationId,
        title: String,
        threads: Vec<Thread>,
        seen: Millis,
        me: &str,
    ) -> Card {
        let mut messages: Vec<Message> = threads
            .iter()
            .flat_map(Thread::new_messages)
            .cloned()
            .collect();
        messages.sort_by_key(|m| m.created);
        let newest = messages.iter().map(|m| m.created).max().unwrap_or(seen);
        Card {
            account,
            conversation,
            title,
            kind: CardKind::Channel,
            muted: false,
            mentions_me: messages.iter().any(|m| m.mentions(me)),
            urgent: messages.iter().any(|m| m.urgent),
            important: messages.iter().any(|m| m.importance_high),
            newest,
            messages,
            threads,
            context: None,
        }
    }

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
            kind: CardKind::Chat(chat.kind),
            muted,
            mentions_me: messages.iter().any(|m| m.mentions(me)),
            urgent: messages.iter().any(|m| m.urgent),
            important: messages.iter().any(|m| m.importance_high),
            newest,
            messages,
            threads: Vec::new(),
            context: None,
        })
    }
}

/// A card's messages from one sender within this long share one header.
pub const RUN_GAP_MS: Millis = 5 * 60_000;

/// Whether `message` continues `previous`'s run: the same sender, not more
/// than `RUN_GAP_MS` later.
pub fn same_run(previous: &Message, message: &Message) -> bool {
    let same_sender = match (&previous.author_id, &message.author_id) {
        (Some(a), Some(b)) => a == b,
        _ => previous.author == message.author,
    };
    same_sender && (message.created - previous.created).abs() <= RUN_GAP_MS
}

/// What a message carries besides its text, as one short line each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A shared file, by name.
    File(String),
    /// An Adaptive Card: its title and the first line after it.
    Card { title: String, line: Option<String> },
    /// An inline image.
    Image,
    /// A forwarded message with no words of its own.
    Forwarded,
    /// Anything else Chaat only knows is attached.
    Other,
}

impl Item {
    /// The words for this item, for one-line contexts and tooltips.
    pub fn label(&self) -> String {
        match self {
            Item::File(name) => name.clone(),
            Item::Card { title, .. } => title.clone(),
            Item::Image => "Image".to_owned(),
            Item::Forwarded => "Forwarded message".to_owned(),
            Item::Other => "Attachment".to_owned(),
        }
    }
}

/// A message's text and its attachments, for the Unread cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The plain text without inline images (may be empty).
    pub text: String,
    pub items: Vec<Item>,
}

impl Summary {
    /// The first thing worth showing in one line: the text, else the first
    /// item.
    pub fn headline(&self) -> String {
        let text = self.text.trim();
        if !text.is_empty() {
            return text.to_owned();
        }
        self.items.first().map(Item::label).unwrap_or_default()
    }
}

/// The texts of a card, depth first.
fn card_texts(elements: &[crate::cards::Element], out: &mut Vec<String>) {
    use crate::cards::Element;
    for element in elements {
        match element {
            Element::Text { text, markdown, .. } => out.push(if *markdown {
                crate::cards::markdown::plain(text)
            } else {
                text.clone()
            }),
            Element::Facts(facts) => {
                out.extend(
                    facts
                        .iter()
                        .map(|(t, v)| format!("{t}: {}", crate::cards::markdown::plain(v))),
                );
            }
            Element::Container(inner) => card_texts(inner, out),
            Element::Columns(columns) => columns.iter().for_each(|c| card_texts(&c.items, out)),
            _ => {}
        }
    }
}

/// Summarizes one message: its words, then a short item per attachment or
/// inline image. A message with neither gets a generic "Attachment".
pub fn summarize(message: &Message) -> Summary {
    use crate::html::Block;
    use crate::model::AttachmentKind;
    let mut image = false;
    let blocks: Vec<Block> = message
        .body
        .blocks
        .iter()
        .filter(|block| {
            let is_image = matches!(block, Block::Image { .. });
            image |= is_image;
            !is_image
        })
        .cloned()
        .collect();
    let text = crate::html::RichText { blocks }
        .to_plain()
        .trim()
        .to_owned();
    let mut items = Vec::new();
    if image {
        items.push(Item::Image);
    }
    for attachment in &message.attachments {
        match &attachment.kind {
            AttachmentKind::File => items.push(Item::File(
                attachment
                    .name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "File".to_owned()),
            )),
            AttachmentKind::Card => {
                let parsed = attachment.content.as_deref().and_then(crate::cards::parse);
                let mut texts = Vec::new();
                if let Some(card) = &parsed {
                    card_texts(&card.body, &mut texts);
                }
                let mut texts = texts
                    .into_iter()
                    .map(|t| t.trim().to_owned())
                    .filter(|t| !t.is_empty());
                match texts.next() {
                    Some(title) => items.push(Item::Card {
                        title,
                        line: texts
                            .next()
                            .and_then(|t| t.lines().next().map(str::to_owned)),
                    }),
                    None => items.push(Item::Other),
                }
            }
            AttachmentKind::Quote { .. } => {}
            AttachmentKind::Other => items.push(Item::Other),
        }
    }
    if text.is_empty() && items.is_empty() {
        items.push(if message.forwarded.is_some() {
            Item::Forwarded
        } else {
            Item::Other
        });
    }
    Summary { text, items }
}

const HOUR_MS: i64 = 3_600_000;

/// A card hidden until `until`, unless something newer than `since` arrives.
/// Kept per account in the cache; times in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snooze {
    pub until: Millis,
    pub since: Millis,
}

impl Snooze {
    /// Whether the card whose newest unread message arrived at `newest` stays
    /// hidden at `now`: the time has not come and nothing new arrived.
    pub fn active(&self, newest: Millis, now: Millis) -> bool {
        now < self.until && newest <= self.since
    }
}

/// Snoozed chats and channels by id (a chat's id or a channel's thread id).
pub type Snoozes = BTreeMap<String, Snooze>;

/// Drops the snoozes whose time has passed. Whether any was dropped.
pub fn prune_snoozes(snoozes: &mut Snoozes, now: Millis) -> bool {
    let before = snoozes.len();
    snoozes.retain(|_, s| s.until > now);
    snoozes.len() != before
}

/// How long a card is snoozed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeFor {
    /// Three hours.
    LaterToday,
    /// 09:00 local time the next day.
    Tomorrow,
    /// 09:00 local time next Monday (a Monday snoozes to the following one).
    NextWeek,
}

impl SnoozeFor {
    pub const ALL: [SnoozeFor; 3] = [Self::LaterToday, Self::Tomorrow, Self::NextWeek];

    pub fn label(self) -> &'static str {
        match self {
            Self::LaterToday => "Later today",
            Self::Tomorrow => "Tomorrow",
            Self::NextWeek => "Next week",
        }
    }

    /// When the snooze ends. `tz_offset_ms` is the local offset at `now`
    /// (the offset is not re-read for the target day, so a daylight saving
    /// change in between shifts it by an hour).
    pub fn until(self, now: Millis, tz_offset_ms: i64) -> Millis {
        let local_day = (now + tz_offset_ms).div_euclid(DAY_MS);
        let morning = |days: i64| (local_day + days) * DAY_MS + 9 * HOUR_MS - tz_offset_ms;
        match self {
            Self::LaterToday => now + 3 * HOUR_MS,
            Self::Tomorrow => morning(1),
            Self::NextWeek => {
                // Day 0 (1970-01-01) was a Thursday: Monday is 0 here.
                let weekday = (local_day + 3).rem_euclid(7);
                morning(7 - weekday)
            }
        }
    }
}

impl Card {
    /// The message quick reactions act on: the card's newest.
    pub fn newest_message(&self) -> Option<&Message> {
        self.messages.iter().max_by_key(|m| m.created)
    }

    /// Whether the newest message can take a reaction. Graph reacts to a
    /// channel's posts, not to replies in a thread.
    pub fn can_react(&self) -> bool {
        self.newest_message().is_some_and(|m| {
            self.kind != CardKind::Channel || self.threads.iter().any(|t| t.root.id == m.id)
        })
    }

    /// Where a reply from the card goes: `Some(None)` for a chat, the newest
    /// thread's root post for a channel, `None` for a channel whose posts
    /// are not cached (there is no thread to reply in).
    pub fn reply_root(&self) -> Option<Option<String>> {
        if self.kind != CardKind::Channel {
            return Some(None);
        }
        self.threads
            .iter()
            .max_by_key(|t| t.newest())
            .map(|t| Some(t.root.id.clone()))
    }

    /// What Open does: the conversation, and for a channel with a cached new
    /// post, scrolled to the newest thread's post.
    pub fn open_action(&self) -> Action {
        let newest = self
            .threads
            .iter()
            .max_by_key(|t| t.newest())
            .map(|t| t.root.id.clone());
        match newest {
            Some(message) if self.kind == CardKind::Channel => Action::OpenMessage {
                conversation: self.conversation.clone(),
                message,
            },
            _ => Action::OpenConversation(self.conversation.clone()),
        }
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
    Channels,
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
/// meeting 5, channel 6. Lower comes first.
pub fn rank(card: &Card) -> u8 {
    if card.mentions_me {
        0
    } else if card.urgent {
        1
    } else if card.important {
        2
    } else {
        match card.kind {
            CardKind::Chat(ChatKind::OneOnOne) => 3,
            CardKind::Chat(ChatKind::Group) => 4,
            CardKind::Chat(ChatKind::Meeting) => 5,
            CardKind::Channel => 6,
        }
    }
}

pub fn counts(cards: &[Card]) -> Counts {
    Counts {
        mentions: cards.iter().filter(|c| c.mentions_me).count(),
        chats: cards
            .iter()
            .filter(|c| matches!(c.kind, CardKind::Chat(_)))
            .count(),
        channels: cards.iter().filter(|c| c.kind == CardKind::Channel).count(),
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
            KindFilter::OneOnOne => card.kind == CardKind::Chat(ChatKind::OneOnOne),
            KindFilter::Group => card.kind == CardKind::Chat(ChatKind::Group),
            KindFilter::Meeting => card.kind == CardKind::Chat(ChatKind::Meeting),
            KindFilter::Channels => card.kind == CardKind::Channel,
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
            kind: CardKind::Chat(kind),
            muted: false,
            mentions_me: false,
            urgent: false,
            important: false,
            newest,
            messages: Vec::new(),
            threads: Vec::new(),
            context: None,
        }
    }

    fn channel_card(name: &str, newest: Millis) -> Card {
        Card {
            kind: CardKind::Channel,
            ..card(name, ChatKind::Group, newest)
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
    fn channels_rank_after_meetings_unless_they_mention_me() {
        let plain = channel_card("Team > General", 50);
        let mut mention = channel_card("Team > Ops", 5);
        mention.mentions_me = true;
        let cards = vec![
            plain.clone(),
            card("meeting", ChatKind::Meeting, 1),
            mention.clone(),
        ];
        assert_eq!(rank(&plain), 6);
        assert_eq!(rank(&mention), 0);
        let got = visible(&cards, &Filter::default(), Sort::Priority, 100, 0);
        assert_eq!(ids(got), ["Team > Ops", "meeting", "Team > General"]);
    }

    #[test]
    fn the_channels_filter_and_counts() {
        let mut mention = channel_card("Team > Ops", 5);
        mention.mentions_me = true;
        let cards = vec![
            channel_card("Team > General", 50),
            mention,
            card("one", ChatKind::OneOnOne, 1),
        ];
        let only = Filter {
            kind: KindFilter::Channels,
            ..Default::default()
        };
        let got = visible(&cards, &only, Sort::Newest, 100, 0);
        assert_eq!(ids(got), ["Team > General", "Team > Ops"]);
        let group = Filter {
            kind: KindFilter::Group,
            ..Default::default()
        };
        assert_eq!(visible(&cards, &group, Sort::Newest, 100, 0).len(), 0);
        let mentions = Filter {
            kind: KindFilter::Mentions,
            ..Default::default()
        };
        assert_eq!(
            ids(visible(&cards, &mentions, Sort::Newest, 100, 0)),
            ["Team > Ops"]
        );
        assert_eq!(
            counts(&cards),
            Counts {
                mentions: 1,
                chats: 1,
                channels: 2
            }
        );
    }

    fn post(root: &str, message: &str) -> Post {
        Post {
            root: root.into(),
            message: message.into(),
            at: 7,
        }
    }

    fn cached(id: &str, author: &str, created: Millis, replies: Vec<Message>) -> Message {
        Message {
            id: id.into(),
            author: author.into(),
            author_id: Some(author.into()),
            created,
            replies,
            ..Default::default()
        }
    }

    #[test]
    fn posts_group_by_thread_with_the_root_as_context() {
        let root_a = cached(
            "100",
            "u-ada",
            10,
            vec![
                cached("101", "u-bob", 20, vec![]),
                cached("102", "u-me", 30, vec![]),
                cached("103", "u-bob", 40, vec![]),
            ],
        );
        let root_b = cached("200", "u-cy", 50, vec![]);
        let posts = [
            post("100", "103"),
            post("100", "101"),
            post("100", "102"),
            post("200", "200"),
            post("300", "300"),
            post("400", "401"),
        ];
        let got = resolve(vec![root_b, root_a], &posts, "u-me");
        assert_eq!(got.absent_roots, ["300", "400"]);
        assert!(got.absent_replies.is_empty());
        assert_eq!(got.threads.len(), 2);
        let first = &got.threads[0];
        assert_eq!(first.root.id, "100");
        assert!(!first.root_new, "the root is only context");
        assert!(first.root.replies.is_empty());
        let reply_ids: Vec<_> = first.replies.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(reply_ids, ["101", "103"], "mine is left out, oldest first");
        let second = &got.threads[1];
        assert!(second.root_new && second.replies.is_empty());
        let card = Card::channel(
            0,
            ConversationId::Channel {
                team: "t".into(),
                channel: "c".into(),
            },
            "T > C".into(),
            got.threads,
            0,
            "u-me",
        );
        let ids: Vec<_> = card.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["101", "103", "200"]);
        assert_eq!(card.newest, 50);
        assert_eq!(card.id(), "c");
    }

    #[test]
    fn a_reply_missing_from_the_cache_is_reported() {
        let root = cached("100", "u-ada", 10, vec![cached("101", "u-bob", 20, vec![])]);
        let got = resolve(
            vec![root],
            &[post("100", "101"), post("100", "105")],
            "u-me",
        );
        assert_eq!(got.absent_replies, ["100"]);
        assert_eq!(got.threads.len(), 1);
        assert_eq!(got.threads[0].replies.len(), 1);
    }

    #[test]
    fn a_channel_card_without_messages_uses_when_it_was_heard_of() {
        let id = ConversationId::Channel {
            team: "t".into(),
            channel: "c".into(),
        };
        let card = Card::channel(0, id, "T > C".into(), Vec::new(), 77, "me");
        assert_eq!(card.newest, 77);
        assert!(card.messages.is_empty() && card.threads.is_empty());
    }

    #[test]
    fn posts_are_capped_and_not_repeated() {
        let mut list = Vec::new();
        for n in 0..POST_LIMIT + 5 {
            assert!(add_post(&mut list, post("1", &n.to_string())));
        }
        assert!(!add_post(
            &mut list,
            post("1", &(POST_LIMIT + 4).to_string())
        ));
        assert_eq!(list.len(), POST_LIMIT);
        assert_eq!(list[0].message, "5", "the oldest were dropped");
    }

    fn said(author: &str, created: Millis, text: &str) -> Message {
        Message {
            id: format!("{author}{created}"),
            author: author.into(),
            author_id: Some(author.into()),
            created,
            body: RichText::plain(text),
            ..Default::default()
        }
    }

    #[test]
    fn a_run_breaks_on_sender_or_a_long_pause() {
        let a = said("ada", 1_000, "x");
        assert!(same_run(&a, &said("ada", 1_000 + RUN_GAP_MS, "y")));
        assert!(!same_run(&a, &said("ada", 1_001 + RUN_GAP_MS, "y")));
        assert!(!same_run(&a, &said("grace", 2_000, "y")));
    }

    #[test]
    fn summaries_name_files_cards_images_and_the_rest() {
        use crate::model::{Attachment, AttachmentKind};
        let attach = |kind, name: Option<&str>, content: Option<&str>| Attachment {
            id: "a".into(),
            kind,
            name: name.map(str::to_owned),
            content_type: None,
            url: None,
            content: content.map(str::to_owned),
        };
        let mut m = said("ada", 1, "see this");
        m.attachments
            .push(attach(AttachmentKind::File, Some("Plan.xlsx"), None));
        let s = summarize(&m);
        assert_eq!(s.text, "see this");
        assert_eq!(s.items, [Item::File("Plan.xlsx".into())]);

        let mut card = said("bot", 1, "");
        card.attachments.push(attach(
            AttachmentKind::Card,
            None,
            Some(
                r#"{"type":"AdaptiveCard","body":[{"type":"TextBlock","text":"Build failed"},{"type":"TextBlock","text":"main\nline two"}]}"#,
            ),
        ));
        let s = summarize(&card);
        assert_eq!(s.text, "");
        assert_eq!(
            s.items,
            [Item::Card {
                title: "Build failed".into(),
                line: Some("main".into())
            }]
        );
        assert_eq!(s.headline(), "Build failed");

        let mut alert = said("bot", 1, "");
        alert.attachments.push(attach(
            AttachmentKind::Card,
            None,
            Some(
                r#"{"type":"AdaptiveCard","body":[{"type":"TextBlock","text":"**HostCpuHigh**"},{"type":"TextBlock","text":"**Instance** = [ai-srv1](https://x.test)\n**Severity** = Warning"},{"type":"RichTextBlock","inlines":[{"type":"TextRun","text":"**kept**"}]}]}"#,
            ),
        ));
        assert_eq!(
            summarize(&alert).items,
            [Item::Card {
                title: "HostCpuHigh".into(),
                line: Some("Instance = ai-srv1".into())
            }]
        );

        let mut pic = said("ada", 1, "");
        pic.body.blocks.push(crate::html::Block::Image {
            src: "x".into(),
            alt: None,
            width: None,
            height: None,
        });
        assert_eq!(summarize(&pic).items, [Item::Image]);
        assert_eq!(summarize(&pic).text, "");
        assert_eq!(summarize(&said("ada", 1, "")).items, [Item::Other]);
        let mut odd = said("ada", 1, "hi");
        odd.attachments
            .push(attach(AttachmentKind::Card, None, Some("not json")));
        assert_eq!(summarize(&odd).items, [Item::Other]);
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

    const WED_10_UTC: Millis = 1_796_810_400_000;

    #[test]
    fn snooze_ends_at_the_local_morning() {
        let at = |when: SnoozeFor, now, offset| when.until(now, offset);
        assert_eq!(
            at(SnoozeFor::LaterToday, WED_10_UTC, 0),
            WED_10_UTC + 3 * HOUR_MS
        );
        assert_eq!(at(SnoozeFor::Tomorrow, WED_10_UTC, 0), 1_796_893_200_000);
        // Monday 14 December 09:00.
        assert_eq!(at(SnoozeFor::NextWeek, WED_10_UTC, 0), 1_797_238_800_000);
        // Thursday 01:30 in +05:30: tomorrow is Friday, next Monday the 14th.
        let late = 1_796_846_400_000;
        let offset = 19_800_000;
        assert_eq!(at(SnoozeFor::Tomorrow, late, offset), 1_796_959_800_000);
        assert_eq!(at(SnoozeFor::NextWeek, late, offset), 1_797_219_000_000);
        // A Monday goes to the next Monday, a Sunday to the day after.
        assert_eq!(
            at(SnoozeFor::NextWeek, 1_797_249_600_000, 0),
            1_797_843_600_000
        );
        assert_eq!(
            at(SnoozeFor::NextWeek, 1_797_163_200_000, 0),
            1_797_238_800_000
        );
    }

    #[test]
    fn a_snooze_holds_until_its_time_or_something_newer() {
        let snooze = Snooze {
            until: 100,
            since: 50,
        };
        assert!(snooze.active(50, 99));
        assert!(!snooze.active(50, 100), "the time came");
        assert!(!snooze.active(51, 60), "something newer arrived");
        let mut all = Snoozes::new();
        all.insert("a".into(), snooze);
        all.insert(
            "b".into(),
            Snooze {
                until: 200,
                since: 0,
            },
        );
        assert!(prune_snoozes(&mut all, 150));
        assert_eq!(all.keys().collect::<Vec<_>>(), ["b"]);
        assert!(!prune_snoozes(&mut all, 150));
    }

    #[test]
    fn a_channel_card_replies_in_its_newest_thread_and_reacts_to_posts_only() {
        let post = |id: &str, created: Millis| Message {
            id: id.into(),
            created,
            ..Default::default()
        };
        let thread = |root: &str, created: Millis, reply: Option<(&str, Millis)>| Thread {
            root: post(root, created),
            root_new: reply.is_none(),
            replies: reply.map(|(id, at)| post(id, at)).into_iter().collect(),
        };
        let conversation = ConversationId::Channel {
            team: "t".into(),
            channel: "c".into(),
        };
        let card = Card::channel(
            0,
            conversation.clone(),
            "x".into(),
            vec![thread("r1", 10, Some(("r1a", 90))), thread("r2", 50, None)],
            0,
            "u-me",
        );
        assert_eq!(card.reply_root(), Some(Some("r1".to_owned())));
        assert!(!card.can_react(), "the newest is a reply");
        let card = Card::channel(0, conversation.clone(), "x".into(), Vec::new(), 5, "u-me");
        assert_eq!(card.reply_root(), None);
        let chat = Card::build(
            0,
            &Chat {
                id: "19:a".into(),
                ..Default::default()
            },
            vec![post("m", 5)],
            "u-me",
            false,
        )
        .unwrap();
        assert_eq!(chat.reply_root(), Some(None));
        assert!(chat.can_react());
    }
}
