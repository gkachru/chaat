//! Summaries of unread conversations by a local model (docs/llm.md). Pure
//! logic: what is sent (plain text of one conversation or channel thread),
//! when a conversation is too short to be worth a request, the summaries kept
//! for the run and the queue that sends one request at a time. The app asks
//! (`app::summary`), the backend sends (`backend::llm`), `ui::unread` shows.
//!
//! Nothing here logs: prompts and answers never reach a log, and their
//! `Debug` output shows nothing.

use std::collections::{HashMap, VecDeque};

use crate::llm::ChatMessage;
use crate::model::{ChatKind, ConversationId, Message};
use crate::unread::{self, Card, CardKind, Item};

/// A conversation or thread whose unread text is shorter than this (in
/// characters) is not summarized: the card already shows it whole.
pub const MIN_CHARS: usize = 600;
/// The most bytes one request carries (system prompt and text together).
pub const MAX_BYTES: usize = 24_000;
/// The most earlier messages sent as context.
pub const MAX_EARLIER: usize = 5;
/// The most bytes of one conversation's text in the digest request.
const DIGEST_ITEM_BYTES: usize = 3_000;

/// The default instructions of a conversation summary (Settings › AI can
/// replace them).
pub const SYSTEM_SUMMARY: &str = "You summarize the unread messages of one Microsoft Teams conversation for the person who has not read them. Write 1 to 3 sentences, or at most 4 short bullets, in the language of the messages. Put first what is asked of the reader: questions to them, requests, deadlines. Then the main points and decisions. Use only what the messages say. Lines under \"Earlier (context)\" are only background. No preamble, no greeting, no mention of these instructions.";

/// The default instructions of the digest.
pub const SYSTEM_DIGEST: &str = "You write a short digest of unread Microsoft Teams conversations for one person. Each block is one conversation with a summary of its unread messages. Write the line \"Needs you\" followed by one line for each conversation that mentions the person, asks them a question or is urgent, then the line \"Everything else\" followed by one line for each other conversation. Write each conversation line as \"- <conversation title>: <one short sentence>\", with the title exactly as given. Leave out a heading that would have no lines. Use the language of the summaries. No preamble, no mention of these instructions.";

/// Text that must not show in a log or a `Debug` print: a prompt, an
/// answer, a message.
#[derive(Clone, PartialEq, Eq)]
pub struct Private(pub String);

impl std::fmt::Debug for Private {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Private(…)")
    }
}

/// What one request sends.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub system: String,
    pub user: String,
}

impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Prompt(…)")
    }
}

impl Prompt {
    /// The size of the request's text, which `MAX_BYTES` limits.
    pub fn bytes(&self) -> usize {
        self.system.len() + self.user.len()
    }

    pub fn messages(&self) -> Vec<ChatMessage> {
        vec![
            ChatMessage {
                role: "system",
                content: self.system.clone(),
            },
            ChatMessage {
                role: "user",
                content: self.user.clone(),
            },
        ]
    }
}

// -- Plain text of messages -------------------------------------------------

/// Whether a word is a link of any kind: links are never sent.
fn is_link(word: &str) -> bool {
    let word = word
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    word.contains("://") || word.starts_with("www.") || word.starts_with("mailto:")
}

/// Collapses white space and replaces every link with `[link]`.
fn scrub(text: &str) -> String {
    text.split_whitespace()
        .map(|word| if is_link(word) { "[link]" } else { word })
        .collect::<Vec<_>>()
        .join(" ")
}

fn item_text(item: &Item) -> String {
    match item {
        Item::File(name) => format!("[file: {}]", scrub(name)),
        Item::Card { title, line } => match line {
            Some(line) => format!("[card: {} - {}]", scrub(title), scrub(line)),
            None => format!("[card: {}]", scrub(title)),
        },
        Item::Image => "[image]".to_owned(),
        Item::Forwarded => "[forwarded message]".to_owned(),
        Item::Other => "[attachment]".to_owned(),
    }
}

/// A message's words and its attachments as one plain line, without links,
/// HTML or images.
fn body(message: &Message) -> String {
    let summary = unread::summarize(message);
    let mut parts = Vec::new();
    let text = scrub(&summary.text);
    if !text.is_empty() {
        parts.push(text);
    }
    parts.extend(summary.items.iter().map(item_text));
    parts.join(" ")
}

/// One message as `Name, HH:MM: text`.
pub fn line(message: &Message) -> String {
    let name = scrub(&message.author);
    let name = if name.is_empty() { "Someone" } else { &name };
    format!(
        "{name}, {}: {}",
        crate::time::clock(message.created),
        body(message)
    )
}

// -- What is summarized -------------------------------------------------------

/// What one request is about: a chat, or one thread of a channel.
pub struct Source<'a> {
    /// "1:1 chat", "group chat", "meeting chat" or "channel thread".
    pub label: &'static str,
    pub title: &'a str,
    /// Messages before the first unread one, oldest first: context only.
    pub earlier: Vec<&'a Message>,
    /// The unread messages, oldest first.
    pub unread: Vec<&'a Message>,
}

impl Source<'_> {
    /// Whether the unread text adds up to `MIN_CHARS`. Stops counting once
    /// it does.
    pub fn eligible(&self) -> bool {
        let mut total = 0;
        for message in &self.unread {
            total += body(message).chars().count();
            if total >= MIN_CHARS {
                return true;
            }
        }
        false
    }

    /// The id of the newest unread message: what a summary covers.
    pub fn covers(&self) -> String {
        self.unread
            .iter()
            .max_by_key(|m| m.created)
            .map(|m| m.id.clone())
            .unwrap_or_default()
    }

    /// The unread messages as plain lines, for a conversation too short to
    /// summarize.
    pub fn direct_text(&self) -> String {
        self.unread
            .iter()
            .map(|m| line(m))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// What a summary is kept under: the account (`oid.tid`), the chat or
/// channel, and a channel's thread (its root post).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub account: String,
    pub conversation: String,
    pub thread: Option<String>,
}

/// One thing to summarize: a chat, or one unread thread of a channel.
pub struct Unit<'a> {
    pub key: Key,
    pub source: Source<'a>,
    /// A thread's post in a few words, to tell the lines of a channel apart.
    pub heading: Option<String>,
}

fn chat_label(kind: ChatKind) -> &'static str {
    match kind {
        ChatKind::OneOnOne => "1:1 chat",
        ChatKind::Group => "group chat",
        ChatKind::Meeting => "meeting chat",
    }
}

/// The units of a card: one for a chat, one per unread thread for a channel
/// (a channel Chaat knows no post of has none).
pub fn units<'a>(card: &'a Card, account: &str) -> Vec<Unit<'a>> {
    let conversation = card.id().to_owned();
    match card.kind {
        CardKind::Chat(kind) => {
            if card.messages.is_empty() {
                return Vec::new();
            }
            vec![Unit {
                key: Key {
                    account: account.to_owned(),
                    conversation,
                    thread: None,
                },
                source: Source {
                    label: chat_label(kind),
                    title: &card.title,
                    earlier: card.context.iter().collect(),
                    unread: card.messages.iter().collect(),
                },
                heading: None,
            }]
        }
        CardKind::Channel => card
            .threads
            .iter()
            .filter(|thread| thread.new_messages().next().is_some())
            .map(|thread| Unit {
                key: Key {
                    account: account.to_owned(),
                    conversation: conversation.clone(),
                    thread: Some(thread.root.id.clone()),
                },
                source: Source {
                    label: "channel thread",
                    title: &card.title,
                    earlier: if thread.root_new {
                        Vec::new()
                    } else {
                        vec![&thread.root]
                    },
                    unread: thread.new_messages().collect(),
                },
                heading: Some(thread_heading(&thread.root)),
            })
            .collect(),
    }
}

/// A thread's post as "Name: first words".
fn thread_heading(root: &Message) -> String {
    let text = scrub(&unread::summarize(root).headline());
    let text = crate::html::truncate(&text, 60);
    format!("{}: {text}", root.author)
}

// -- The request's text ---------------------------------------------------------

fn render(header: &str, earlier: &[String], unread: &[String], left_out: usize) -> String {
    let mut out = format!("{header}\n");
    if !earlier.is_empty() {
        out.push_str("\nEarlier (context):\n");
        for line in earlier {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("\nUnread:\n");
    if left_out > 0 {
        let noun = if left_out == 1 { "message" } else { "messages" };
        out.push_str(&format!("({left_out} earlier unread {noun} left out)\n"));
    }
    for line in unread {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Cuts `text` to at most `bytes` bytes at a character boundary.
fn cut(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The request for one source: its kind and title, up to `MAX_EARLIER`
/// earlier messages as context, then the unread messages. Over `MAX_BYTES`
/// the earlier messages go first, then the oldest unread ones, and the text
/// says how many were left out.
pub fn build(source: &Source) -> Prompt {
    build_with(source, SYSTEM_SUMMARY)
}

/// `build` with these instructions; a blank text takes the default.
pub fn build_with(source: &Source, system: &str) -> Prompt {
    let system = if system.trim().is_empty() {
        SYSTEM_SUMMARY
    } else {
        system
    };
    let skip = source.earlier.len().saturating_sub(MAX_EARLIER);
    let earlier: Vec<String> = source.earlier[skip..].iter().map(|m| line(m)).collect();
    let unread: Vec<String> = source.unread.iter().map(|m| line(m)).collect();
    let header = format!("Conversation: {} ({})", scrub(source.title), source.label);
    let budget = MAX_BYTES.saturating_sub(system.len());
    let mut first_earlier = 0;
    let mut first_unread = 0;
    let user = loop {
        let text = render(
            &header,
            &earlier[first_earlier..],
            &unread[first_unread..],
            first_unread,
        );
        if text.len() <= budget {
            break text;
        }
        if first_earlier < earlier.len() {
            first_earlier += 1;
        } else if first_unread + 1 < unread.len() {
            first_unread += 1;
        } else {
            // One message is left and it alone is too long.
            let over = text.len() - budget;
            let mut last = unread.get(first_unread).cloned().unwrap_or_default();
            let keep = last.len().saturating_sub(over + '…'.len_utf8());
            last = format!("{}…", cut(&last, keep));
            break render(&header, &[], &[last], first_unread);
        }
    };
    Prompt {
        system: system.to_owned(),
        user,
    }
}

// -- The digest -------------------------------------------------------------

/// One conversation in the digest request.
pub struct DigestItem {
    pub title: String,
    /// It mentions the person or is urgent.
    pub flagged: bool,
    /// Its summary, or its short messages as they are.
    pub text: String,
}

/// The digest request from per-conversation summaries (never the raw
/// messages of a long conversation). Over `MAX_BYTES` the last
/// conversations are left out and the text says how many.
pub fn build_digest(items: &[DigestItem]) -> Prompt {
    build_digest_with(items, SYSTEM_DIGEST)
}

/// `build_digest` with these instructions; a blank text takes the default.
pub fn build_digest_with(items: &[DigestItem], system: &str) -> Prompt {
    let system = if system.trim().is_empty() {
        SYSTEM_DIGEST
    } else {
        system
    };
    let budget = MAX_BYTES.saturating_sub(system.len());
    let mut user = String::from("Unread conversations, most important first.\n");
    let mut left_out = 0;
    for (index, item) in items.iter().enumerate() {
        let flag = if item.flagged {
            " [mentions you or is urgent]"
        } else {
            ""
        };
        let block = format!(
            "\nConversation: {}{flag}\n{}\n",
            scrub(&item.title),
            cut(&item.text, DIGEST_ITEM_BYTES)
        );
        // Keep room for the note that says something was left out.
        if user.len() + block.len() + 64 > budget {
            left_out = items.len() - index;
            break;
        }
        user.push_str(&block);
    }
    if left_out > 0 {
        let noun = if left_out == 1 {
            "conversation"
        } else {
            "conversations"
        };
        user.push_str(&format!("\n({left_out} more {noun} left out)\n"));
    }
    Prompt {
        system: system.to_owned(),
        user,
    }
}

/// A conversation a digest line can lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub title: String,
    pub account: usize,
    pub conversation: ConversationId,
}

/// One line of the digest's text.
#[derive(Clone, PartialEq, Eq)]
pub struct DigestLine {
    pub text: String,
    pub heading: bool,
    /// The card the line is about (index into the digest's cards).
    pub target: Option<usize>,
}

impl std::fmt::Debug for DigestLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DigestLine(…)")
    }
}

/// Drops the list and emphasis marks a model puts before and around a line.
fn unmark(line: &str) -> String {
    let line = line.trim();
    let line = line
        .trim_start_matches(['#', '-', '*', '•'])
        .trim_start()
        .replace("**", "");
    line.trim().to_owned()
}

/// Splits the model's digest into lines and finds the conversation each one
/// names (a line that starts with its title). Anything else is kept as it
/// is: a line that leads nowhere is still shown.
pub fn parse_digest(text: &str, titles: &[&str]) -> Vec<DigestLine> {
    let mut order: Vec<usize> = (0..titles.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(titles[i].chars().count()));
    text.lines()
        .map(unmark)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let lower = line.to_lowercase();
            let target = order.iter().copied().find(|&i| {
                let title = titles[i].trim().to_lowercase();
                !title.is_empty() && lower.starts_with(&title)
            });
            let heading = target.is_none() && {
                let bare = lower.trim_end_matches(':').trim();
                bare == "needs you" || bare == "everything else" || bare == "other"
            };
            DigestLine {
                text: line,
                heading,
                target,
            }
        })
        .collect()
}

// -- Kept summaries and the queue --------------------------------------------

/// What became of one summary request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Done(Private),
    Failed(String),
}

/// A summary kept for the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub state: State,
    /// The newest unread message it covers.
    pub covers: String,
    /// The model that wrote it.
    pub model: String,
}

impl Entry {
    /// A message newer than the ones it covers arrived.
    pub fn stale(&self, newest: &str) -> bool {
        self.covers != newest
    }
}

/// What a queued request is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    Card(Key),
    Digest,
}

/// One request waiting or running.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub purpose: Purpose,
    pub prompt: Prompt,
    /// The (account, conversation) pairs the text came from. All of them must
    /// still be allowed when the request is sent.
    pub scope: Vec<(String, String)>,
    /// The model the request is for.
    pub model: String,
    /// For a card: the newest message the request covers.
    pub covers: String,
}

/// One conversation of a digest.
#[derive(Clone, Debug)]
pub struct DigestCard {
    pub target: Target,
    pub flagged: bool,
    /// The summaries to use, if they arrive.
    pub keys: Vec<Key>,
    /// Short conversations contribute their messages as they are.
    pub direct: Vec<Private>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Waiting for the per-conversation summaries.
    Collecting,
    /// The digest request is out.
    Asking,
    Done {
        lines: Vec<DigestLine>,
        model: String,
    },
    Failed(String),
}

/// A digest of the unread conversations listed when it was asked for.
#[derive(Clone, Debug)]
pub struct Digest {
    pub cards: Vec<DigestCard>,
    pub stage: Stage,
}

impl Digest {
    /// Whether the digest is still being made.
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Collecting | Stage::Asking)
    }
}

/// All summaries of this run, the queue and the digest.
#[derive(Debug, Default)]
pub struct Summaries {
    entries: HashMap<Key, Entry>,
    queue: VecDeque<Job>,
    running: Option<(u64, Purpose)>,
    next_id: u64,
    /// Bumped on every change, so a caller can tell whether anything moved.
    pub version: u64,
    pub digest: Option<Digest>,
    /// The model the digest request went to.
    digest_model: String,
}

impl Summaries {
    pub fn get(&self, key: &Key) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// Whether a summary of what the newest message is exists and is done.
    pub fn is_current(&self, key: &Key, newest: &str) -> bool {
        self.entries
            .get(key)
            .is_some_and(|e| matches!(e.state, State::Done(_)) && !e.stale(newest))
    }

    /// Whether a request for the key is waiting or out.
    pub fn is_pending(&self, key: &Key) -> bool {
        self.entries
            .get(key)
            .is_some_and(|e| e.state == State::Pending)
    }

    /// The id of the request that is out, if one is.
    pub fn running(&self) -> Option<u64> {
        self.running.as_ref().map(|(id, _)| *id)
    }

    /// How many requests are waiting, not counting the one that is out.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Queues a request for `key`, which covers up to message `covers`.
    /// Nothing is queued when one is already waiting for the key.
    pub fn enqueue_card(&mut self, key: Key, prompt: Prompt, covers: String, model: &str) -> bool {
        if self.is_pending(&key) {
            return false;
        }
        let id = self.next_id();
        self.entries.insert(
            key.clone(),
            Entry {
                state: State::Pending,
                covers: covers.clone(),
                model: model.to_owned(),
            },
        );
        self.queue.push_back(Job {
            id,
            scope: vec![(key.account.clone(), key.conversation.clone())],
            purpose: Purpose::Card(key),
            prompt,
            model: model.to_owned(),
            covers,
        });
        self.version += 1;
        true
    }

    /// Whether a card request is waiting or out.
    pub fn has_card_jobs(&self) -> bool {
        self.queue
            .iter()
            .any(|job| matches!(job.purpose, Purpose::Card(_)))
            || matches!(self.running, Some((_, Purpose::Card(_))))
    }

    /// The next request to send, when none is out. A request that
    /// `allowed` refuses is dropped, its summary forgotten (a digest is
    /// dismissed).
    pub fn take_next(&mut self, allowed: impl Fn(&Job) -> bool) -> Option<Job> {
        if self.running.is_some() {
            return None;
        }
        while let Some(job) = self.queue.pop_front() {
            if allowed(&job) {
                self.running = Some((job.id, job.purpose.clone()));
                return Some(job);
            }
            self.drop_job(&job);
        }
        None
    }

    fn drop_job(&mut self, job: &Job) {
        match &job.purpose {
            Purpose::Card(key) => {
                self.entries.remove(key);
            }
            Purpose::Digest => self.digest = None,
        }
        self.version += 1;
    }

    /// Records the answer to request `id`. Whether it was the request that
    /// was out (an answer to anything else is ignored).
    pub fn finish(&mut self, id: u64, result: Result<Private, String>) -> bool {
        let Some((running, purpose)) = self.running.take() else {
            return false;
        };
        if running != id {
            self.running = Some((running, purpose));
            return false;
        }
        match purpose {
            Purpose::Card(key) => {
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.state = match result {
                        Ok(text) => State::Done(text),
                        Err(error) => State::Failed(error),
                    };
                }
            }
            Purpose::Digest => {
                if let Some(digest) = &mut self.digest {
                    digest.stage = match result {
                        Ok(text) => {
                            let titles: Vec<&str> = digest
                                .cards
                                .iter()
                                .map(|c| c.target.title.as_str())
                                .collect();
                            Stage::Done {
                                lines: parse_digest(&text.0, &titles),
                                model: self.digest_model.clone(),
                            }
                        }
                        Err(error) => Stage::Failed(error),
                    };
                }
            }
        }
        self.version += 1;
        true
    }

    /// Starts a digest over `cards`, replacing any before it.
    pub fn start_digest(&mut self, cards: Vec<DigestCard>) {
        self.digest = Some(Digest {
            cards,
            stage: Stage::Collecting,
        });
        self.version += 1;
    }

    pub fn dismiss_digest(&mut self) {
        self.digest = None;
        self.queue.retain(|job| job.purpose != Purpose::Digest);
        self.version += 1;
    }

    /// Whether the digest waits for summaries and none is left to wait for.
    pub fn digest_ready(&self) -> bool {
        self.digest
            .as_ref()
            .is_some_and(|d| d.stage == Stage::Collecting)
            && !self.has_card_jobs()
    }

    /// The conversations of the digest with the text to send for each:
    /// their summaries, else their short messages. Conversations with
    /// nothing are left out.
    pub fn digest_items(&self) -> Vec<DigestItem> {
        let Some(digest) = &self.digest else {
            return Vec::new();
        };
        digest
            .cards
            .iter()
            .filter_map(|card| {
                let mut parts: Vec<&str> = Vec::new();
                for key in &card.keys {
                    if let Some(Entry {
                        state: State::Done(text),
                        ..
                    }) = self.entries.get(key)
                    {
                        parts.push(&text.0);
                    }
                }
                parts.extend(card.direct.iter().map(|p| p.0.as_str()));
                if parts.is_empty() {
                    return None;
                }
                Some(DigestItem {
                    title: card.target.title.clone(),
                    flagged: card.flagged,
                    text: parts.join("\n"),
                })
            })
            .collect()
    }

    /// Queues the digest request. The digest moves to `Asking`.
    pub fn enqueue_digest(&mut self, prompt: Prompt, scope: Vec<(String, String)>, model: &str) {
        let id = self.next_id();
        if let Some(digest) = &mut self.digest {
            digest.stage = Stage::Asking;
        }
        self.digest_model = model.to_owned();
        self.queue.push_back(Job {
            id,
            purpose: Purpose::Digest,
            prompt,
            scope,
            model: model.to_owned(),
            covers: String::new(),
        });
        self.version += 1;
    }

    /// Marks the digest failed without a request.
    pub fn fail_digest(&mut self, error: String) {
        if let Some(digest) = &mut self.digest {
            digest.stage = Stage::Failed(error);
            self.version += 1;
        }
    }

    /// Forgets every summary and request (the accounts changed).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.queue.clear();
        self.running = None;
        self.digest = None;
        self.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::RichText;
    use crate::unread::Thread;

    fn said(id: &str, author: &str, created: i64, text: &str) -> Message {
        Message {
            id: id.into(),
            author: author.into(),
            author_id: Some(author.into()),
            created,
            body: RichText::plain(text),
            ..Default::default()
        }
    }

    fn source<'a>(earlier: &[&'a Message], unread: &[&'a Message]) -> Source<'a> {
        Source {
            label: "group chat",
            title: "Release room",
            earlier: earlier.to_vec(),
            unread: unread.to_vec(),
        }
    }

    #[test]
    fn a_line_is_name_time_and_plain_text() {
        let m = said("1", "Ada", 1_700_000_000_000, "Can you review\nthis today?");
        assert_eq!(
            line(&m),
            format!(
                "Ada, {}: Can you review this today?",
                crate::time::clock(m.created)
            )
        );
        let nameless = said("2", "", 1, "hi");
        assert!(line(&nameless).starts_with("Someone, "));
    }

    #[test]
    fn links_html_and_attachments_are_plain_words() {
        use crate::model::{Attachment, AttachmentKind};
        let attach = |kind, name: Option<&str>, content: Option<&str>| Attachment {
            id: "a".into(),
            kind,
            name: name.map(str::to_owned),
            content_type: None,
            url: Some("https://files.example/secret?token=1".into()),
            content: content.map(str::to_owned),
        };
        let mut m = said(
            "1",
            "Ada",
            5,
            "see https://x.test/a?b=1 and (www.y.test) or mailto:a@b.test now",
        );
        m.attachments
            .push(attach(AttachmentKind::File, Some("Plan.xlsx"), None));
        m.attachments.push(attach(
            AttachmentKind::Card,
            None,
            Some(
                r#"{"type":"AdaptiveCard","body":[{"type":"TextBlock","text":"Build failed"},{"type":"TextBlock","text":"see https://ci.test/run/1"}]}"#,
            ),
        ));
        m.body.blocks.push(crate::html::Block::Image {
            src: "https://img.test/x.png".into(),
            alt: None,
            width: None,
            height: None,
        });
        let text = line(&m);
        assert!(
            text.ends_with(
                "see [link] and [link] or [link] now [image] [file: Plan.xlsx] [card: Build failed - see [link]]"
            ),
            "{text}"
        );
        for banned in ["http", "www.", "<", "secret"] {
            assert!(!text.contains(banned), "{banned} in {text}");
        }
        // Parsed HTML turns into words, not markup.
        let html = Message {
            body: crate::html::parse(
                r#"<p>Hi <b>team</b>, <a href="https://x.test">the site</a></p>"#,
            ),
            ..said("3", "Bob", 6, "")
        };
        let text = line(&html);
        assert!(text.ends_with("Hi team, the site"), "{text}");
    }

    #[test]
    fn the_prompt_has_the_kind_context_and_unread_messages() {
        let before = said("0", "Ada", 1_000, "Is the build green?");
        let a = said("1", "Bob", 2_000, "Yes, it passed");
        let b = said("2", "Ada", 3_000, "Then ship it");
        let prompt = build(&source(&[&before], &[&a, &b]));
        assert_eq!(prompt.system, SYSTEM_SUMMARY);
        let want = format!(
            "Conversation: Release room (group chat)\n\nEarlier (context):\n{}\n\nUnread:\n{}\n{}\n",
            line(&before),
            line(&a),
            line(&b)
        );
        assert_eq!(prompt.user, want);
        // Without context there is no such section.
        let plain = build(&source(&[], &[&a]));
        assert!(!plain.user.contains("Earlier"));
        assert_eq!(prompt.messages().len(), 2);
        assert_eq!(prompt.messages()[0].role, "system");
    }

    #[test]
    fn at_most_five_earlier_messages_are_sent() {
        let earlier: Vec<Message> = (0..8)
            .map(|n| said(&n.to_string(), "Ada", n, &format!("old {n}")))
            .collect();
        let refs: Vec<&Message> = earlier.iter().collect();
        let unread = said("9", "Bob", 100, "new");
        let prompt = build(&source(&refs, &[&unread]));
        assert!(!prompt.user.contains("old 2"));
        assert!(prompt.user.contains("old 3") && prompt.user.contains("old 7"));
    }

    #[test]
    fn over_the_cap_the_oldest_unread_go_first_and_the_text_says_so() {
        let texts: Vec<Message> = (0..30)
            .map(|n| {
                said(
                    &n.to_string(),
                    "Ada",
                    n,
                    &format!("m{n:02} {}", "x".repeat(1_500)),
                )
            })
            .collect();
        let refs: Vec<&Message> = texts.iter().collect();
        let context = said("c", "Bob", 0, "context");
        let prompt = build(&source(&[&context], &refs));
        assert!(prompt.bytes() <= MAX_BYTES, "{}", prompt.bytes());
        assert!(!prompt.user.contains("Earlier"), "context is dropped first");
        let kept = prompt.user.matches("Ada, ").count();
        assert!(kept > 0 && kept < 30);
        let left_out = 30 - kept;
        assert!(
            prompt
                .user
                .contains(&format!("({left_out} earlier unread messages left out)")),
            "{}",
            &prompt.user[..200]
        );
        assert!(prompt.user.contains("m29"), "the newest is kept");
        assert!(!prompt.user.contains("m00 "), "the oldest is gone");
    }

    #[test]
    fn custom_instructions_replace_the_default_and_blank_takes_it() {
        let a = said("1", "Bob", 2_000, "Yes, it passed");
        let src = source(&[], &[&a]);
        assert_eq!(build_with(&src, "Be terse.").system, "Be terse.");
        assert_eq!(build_with(&src, "").system, SYSTEM_SUMMARY);
        assert_eq!(build_with(&src, "  \n ").system, SYSTEM_SUMMARY);
        let items = [DigestItem {
            title: "Room".into(),
            flagged: false,
            text: "hello".into(),
        }];
        assert_eq!(build_digest_with(&items, "List them.").system, "List them.");
        assert_eq!(build_digest_with(&items, " ").system, SYSTEM_DIGEST);
    }

    #[test]
    fn the_cap_counts_a_long_custom_prompt() {
        let system = "y".repeat(16_000);
        let texts: Vec<Message> = (0..30)
            .map(|n| {
                said(
                    &n.to_string(),
                    "Ada",
                    n,
                    &format!("m{n:02} {}", "x".repeat(1_500)),
                )
            })
            .collect();
        let refs: Vec<&Message> = texts.iter().collect();
        let long = build_with(&source(&[], &refs), &system);
        assert!(long.bytes() <= MAX_BYTES, "{}", long.bytes());
        let short = build(&source(&[], &refs));
        assert!(long.user.len() < short.user.len());
        let items: Vec<DigestItem> = (0..20)
            .map(|n| DigestItem {
                title: format!("Room {n}"),
                flagged: false,
                text: "z".repeat(2_000),
            })
            .collect();
        assert!(build_digest_with(&items, &system).bytes() <= MAX_BYTES);
    }

    #[test]
    fn one_message_over_the_cap_is_cut() {
        let big = said("1", "Ada", 1, &"é".repeat(30_000));
        let prompt = build(&source(&[], &[&big]));
        assert!(prompt.bytes() <= MAX_BYTES);
        assert!(prompt.user.contains('…'));
    }

    #[test]
    fn short_conversations_are_not_eligible_at_600_characters() {
        let body_len = |m: &Message| body(m).chars().count();
        let short = said("1", "Ada", 1, &"a".repeat(599));
        assert_eq!(body_len(&short), 599);
        assert!(!source(&[], &[&short]).eligible());
        let exact = said("2", "Ada", 2, &"a".repeat(600));
        assert!(source(&[], &[&exact]).eligible());
        // Several short messages add up.
        let parts: Vec<Message> = (0..4)
            .map(|n| said(&n.to_string(), "Ada", n, &"b".repeat(150)))
            .collect();
        let refs: Vec<&Message> = parts.iter().collect();
        assert!(source(&[], &refs).eligible());
        // Context does not count.
        assert!(!source(&[&exact], &[&short]).eligible());
    }

    #[test]
    fn a_channel_is_one_unit_per_thread_with_its_post_as_context() {
        let root_a = said("100", "Ada", 10, "Deploy plan?");
        let reply = said("101", "Bob", 20, &"x".repeat(700));
        let root_b = said("200", "Cy", 30, "Lunch at noon");
        let card = Card::channel(
            0,
            ConversationId::Channel {
                team: "t".into(),
                channel: "c".into(),
            },
            "Team > Ops".into(),
            vec![
                Thread {
                    root: root_a,
                    root_new: false,
                    replies: vec![reply],
                },
                Thread {
                    root: root_b,
                    root_new: true,
                    replies: Vec::new(),
                },
            ],
            0,
            "me",
        );
        let units = units(&card, "o.t");
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].key.thread.as_deref(), Some("100"));
        assert_eq!(units[0].key.conversation, "c");
        assert_eq!(units[0].source.earlier.len(), 1);
        assert!(units[0].source.eligible());
        assert_eq!(units[0].source.covers(), "101");
        assert!(!units[1].source.eligible());
        assert!(units[1].source.earlier.is_empty());
        assert_eq!(units[1].heading.as_deref(), Some("Cy: Lunch at noon"));
        let prompt = build(&units[0].source);
        assert!(prompt.user.contains("(channel thread)"));
    }

    fn key(conversation: &str) -> Key {
        Key {
            account: "o.t".into(),
            conversation: conversation.into(),
            thread: None,
        }
    }

    fn prompt() -> Prompt {
        Prompt {
            system: "s".into(),
            user: "u".into(),
        }
    }

    #[test]
    fn requests_go_out_one_at_a_time() {
        let mut s = Summaries::default();
        assert!(s.enqueue_card(key("a"), prompt(), "1".into(), "m"));
        assert!(
            !s.enqueue_card(key("a"), prompt(), "1".into(), "m"),
            "already waiting"
        );
        assert!(s.enqueue_card(key("b"), prompt(), "2".into(), "m"));
        let first = s.take_next(|_| true).expect("a request");
        assert!(s.take_next(|_| true).is_none(), "one is out");
        assert_eq!(s.running(), Some(first.id));
        assert!(
            !s.finish(first.id + 7, Ok(Private("x".into()))),
            "not that one"
        );
        assert!(s.finish(first.id, Ok(Private("done".into()))));
        assert!(s.is_current(&key("a"), "1"));
        let second = s.take_next(|_| true).expect("the next");
        assert_eq!(second.purpose, Purpose::Card(key("b")));
        assert!(s.finish(second.id, Err("boom".into())));
        assert_eq!(
            s.get(&key("b")).unwrap().state,
            State::Failed("boom".into())
        );
        assert!(s.take_next(|_| true).is_none());
    }

    #[test]
    fn a_newer_message_makes_a_summary_stale() {
        let mut s = Summaries::default();
        s.enqueue_card(key("a"), prompt(), "10".into(), "m");
        let job = s.take_next(|_| true).unwrap();
        s.finish(job.id, Ok(Private("x".into())));
        assert!(s.is_current(&key("a"), "10"));
        assert!(!s.is_current(&key("a"), "11"));
        assert!(s.get(&key("a")).unwrap().stale("11"));
        // A failed one is never current.
        s.enqueue_card(key("b"), prompt(), "1".into(), "m");
        let job = s.take_next(|_| true).unwrap();
        s.finish(job.id, Err("e".into()));
        assert!(!s.is_current(&key("b"), "1"));
    }

    #[test]
    fn a_refused_request_is_dropped_and_forgotten() {
        let mut s = Summaries::default();
        s.enqueue_card(key("a"), prompt(), "1".into(), "m");
        s.enqueue_card(key("b"), prompt(), "1".into(), "m");
        let job = s.take_next(|job| job.scope[0].1 != "a").expect("b");
        assert_eq!(job.purpose, Purpose::Card(key("b")));
        assert!(s.get(&key("a")).is_none());
    }

    #[test]
    fn the_digest_uses_summaries_and_short_messages_not_raw_long_ones() {
        let mut s = Summaries::default();
        let target = |title: &str| Target {
            title: title.into(),
            account: 0,
            conversation: ConversationId::Chat(title.into()),
        };
        s.start_digest(vec![
            DigestCard {
                target: target("Long chat"),
                flagged: true,
                keys: vec![key("long")],
                direct: Vec::new(),
            },
            DigestCard {
                target: target("Short chat"),
                flagged: false,
                keys: Vec::new(),
                direct: vec![Private("Ada, 10:00: lunch?".into())],
            },
            DigestCard {
                target: target("Failed chat"),
                flagged: false,
                keys: vec![key("failed")],
                direct: Vec::new(),
            },
        ]);
        s.enqueue_card(key("long"), prompt(), "1".into(), "m");
        s.enqueue_card(key("failed"), prompt(), "1".into(), "m");
        assert!(!s.digest_ready());
        let job = s.take_next(|_| true).unwrap();
        s.finish(
            job.id,
            Ok(Private("They need a decision by Friday.".into())),
        );
        let job = s.take_next(|_| true).unwrap();
        s.finish(job.id, Err("x".into()));
        assert!(s.digest_ready());
        let items = s.digest_items();
        assert_eq!(items.len(), 2, "the failed one has nothing to say");
        assert_eq!(items[0].text, "They need a decision by Friday.");
        assert!(items[0].flagged);
        assert_eq!(items[1].text, "Ada, 10:00: lunch?");
        let digest = build_digest(&items);
        assert!(
            digest
                .user
                .contains("Conversation: Long chat [mentions you or is urgent]")
        );
        assert!(digest.user.contains("They need a decision by Friday."));
        s.enqueue_digest(digest, vec![("o.t".into(), "long".into())], "m");
        let job = s.take_next(|_| true).unwrap();
        s.finish(
            job.id,
            Ok(Private(
                "**Needs you**\n- **Long chat**: decide by Friday\nEverything else:\n- Short chat: lunch\n- Nobody: stray"
                    .into(),
            )),
        );
        let Some(Digest {
            stage: Stage::Done { lines, .. },
            ..
        }) = &s.digest
        else {
            panic!("done");
        };
        assert_eq!(lines.len(), 5);
        assert!(lines[0].heading && lines[0].text == "Needs you");
        assert_eq!(lines[1].target, Some(0));
        assert!(lines[2].heading);
        assert_eq!(lines[3].target, Some(1));
        assert_eq!(lines[4].target, None);
        assert!(!lines[4].heading);
    }

    #[test]
    fn the_digest_request_respects_the_cap() {
        let items: Vec<DigestItem> = (0..40)
            .map(|n| DigestItem {
                title: format!("Chat {n}"),
                flagged: false,
                text: "y".repeat(2_000),
            })
            .collect();
        let prompt = build_digest(&items);
        assert!(prompt.bytes() <= MAX_BYTES, "{}", prompt.bytes());
        assert!(prompt.user.contains("more conversations left out)"));
        assert!(prompt.user.contains("Chat 0"));
        assert!(!prompt.user.contains("Chat 39"));
    }

    #[test]
    fn prompts_and_answers_do_not_show_in_debug_output() {
        let p = Prompt {
            system: "sys".into(),
            user: "secret text".into(),
        };
        assert!(!format!("{p:?}").contains("secret"));
        assert!(!format!("{:?}", Private("secret".into())).contains("secret"));
        let job = Job {
            id: 1,
            purpose: Purpose::Digest,
            prompt: p,
            scope: Vec::new(),
            model: "m".into(),
            covers: String::new(),
        };
        assert!(!format!("{job:?}").contains("secret"));
    }
}
