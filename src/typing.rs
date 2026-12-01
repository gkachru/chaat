//! Who is typing, and when to tell others the person is. Pure state: a typing
//! plugin reports it (`plugin::event::PluginEvent::Typing`), `app::typing`
//! feeds it in and the views read it. Nothing here fetches anything.
//!
//! A typer is forgotten when they stop, when a message of theirs arrives
//! that is newer than their typing, or after [`REMOTE_TIMEOUT`] without a
//! refresh (a typing signal repeats about every 20 seconds).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::Millis;

/// The longest time between two "typing" signals Chaat sends while the
/// person keeps typing.
pub const SEND_INTERVAL: Duration = Duration::from_secs(20);
/// How long someone counts as typing after their last signal.
pub const REMOTE_TIMEOUT: Duration = Duration::from_secs(22);
/// The most typers kept per chat. The plugin is untrusted and must not grow
/// memory with endless distinct senders; the one quiet longest is dropped.
pub const MAX_TYPERS_PER_CHAT: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Typer {
    user_id: String,
    last_seen: Instant,
    /// Wall-clock time of the last signal, to compare with a message's time.
    last_seen_at: Millis,
}

/// The people typing, by conversation (a chat id), in arrival order.
#[derive(Debug, Default)]
pub struct TypingState {
    conversations: HashMap<String, Vec<Typer>>,
}

impl TypingState {
    /// `user_id` is typing in `conversation` as of `now` (`at` on the clock
    /// that messages use).
    pub fn start(&mut self, conversation: &str, user_id: &str, now: Instant, at: Millis) {
        let typers = self
            .conversations
            .entry(conversation.to_owned())
            .or_default();
        match typers.iter_mut().find(|typer| typer.user_id == user_id) {
            Some(typer) => {
                typer.last_seen = now;
                typer.last_seen_at = at;
            }
            None => {
                if typers.len() >= MAX_TYPERS_PER_CHAT
                    && let Some(oldest) = typers
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, typer)| typer.last_seen)
                        .map(|(index, _)| index)
                {
                    typers.remove(oldest);
                }
                typers.push(Typer {
                    user_id: user_id.to_owned(),
                    last_seen: now,
                    last_seen_at: at,
                });
            }
        }
    }

    /// `user_id` stopped typing. Whether anything changed.
    pub fn clear(&mut self, conversation: &str, user_id: &str) -> bool {
        self.remove_where(conversation, |typer| typer.user_id == user_id)
    }

    /// A message from `user_id` was sent at `sent_at`: they are no longer
    /// typing, unless the message is older than their typing. Whether
    /// anything changed.
    pub fn message_from(&mut self, conversation: &str, user_id: &str, sent_at: Millis) -> bool {
        self.remove_where(conversation, |typer| {
            typer.user_id == user_id && sent_at >= typer.last_seen_at
        })
    }

    /// Forgets everyone whose last signal is [`REMOTE_TIMEOUT`] old. Whether
    /// anything changed.
    pub fn expire(&mut self, now: Instant) -> bool {
        let before = self.count();
        for typers in self.conversations.values_mut() {
            typers.retain(|typer| now.saturating_duration_since(typer.last_seen) < REMOTE_TIMEOUT);
        }
        self.conversations.retain(|_, typers| !typers.is_empty());
        before != self.count()
    }

    /// When the next typer runs out, if anyone is typing.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.conversations
            .values()
            .flatten()
            .map(|typer| typer.last_seen + REMOTE_TIMEOUT)
            .min()
    }

    /// The user ids typing in a conversation, in arrival order.
    pub fn typers(&self, conversation: &str) -> Vec<String> {
        self.conversations
            .get(conversation)
            .into_iter()
            .flatten()
            .map(|typer| typer.user_id.clone())
            .collect()
    }

    /// Forgets everyone, for example when the plugin that reports typing
    /// stops. Whether anything changed.
    pub fn clear_all(&mut self) -> bool {
        let changed = !self.conversations.is_empty();
        self.conversations.clear();
        changed
    }

    fn count(&self) -> usize {
        self.conversations.values().map(Vec::len).sum()
    }

    fn remove_where(&mut self, conversation: &str, matches: impl Fn(&Typer) -> bool) -> bool {
        let Some(typers) = self.conversations.get_mut(conversation) else {
            return false;
        };
        let before = typers.len();
        typers.retain(|typer| !matches(typer));
        let changed = typers.len() != before;
        if typers.is_empty() {
            self.conversations.remove(conversation);
        }
        changed
    }
}

/// The typing line of a chat: "Ada is typing", "Ada and Alan are typing",
/// "Ada, Alan and 2 others are typing". Empty for nobody.
pub fn typing_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => format!("{only} is typing"),
        [first, second] => format!("{first} and {second} are typing"),
        [first, second, rest @ ..] => {
            let others = rest.len();
            let word = if others == 1 { "other" } else { "others" };
            format!("{first}, {second} and {others} {word} are typing")
        }
    }
}

/// The chat list's preview while people type: "typing…" in a one-on-one
/// chat, "Ada is typing…" or "2 people are typing…" in others. Empty for
/// nobody.
pub fn preview_label(names: &[String], one_on_one: bool) -> String {
    match names {
        [] => String::new(),
        [_] if one_on_one => "typing\u{2026}".to_owned(),
        [only] => {
            let first = only.split_whitespace().next().unwrap_or(only);
            format!("{first} is typing\u{2026}")
        }
        _ => format!("{} people are typing\u{2026}", names.len()),
    }
}

/// When to tell others the person is typing: once when text appears, again
/// every [`SEND_INTERVAL`] while it keeps changing, and a stop when it
/// empties.
#[derive(Debug, Default)]
pub struct OutgoingTyping {
    sent_at: Option<Instant>,
}

impl OutgoingTyping {
    /// The composer text changed. `Some(true)` asks for a start signal,
    /// `Some(false)` for a stop, `None` for nothing.
    pub fn on_text(&mut self, has_text: bool, now: Instant) -> Option<bool> {
        if !has_text {
            return self.sent_at.take().map(|_| false);
        }
        let due = self
            .sent_at
            .is_none_or(|sent_at| now.saturating_duration_since(sent_at) >= SEND_INTERVAL);
        due.then(|| {
            self.sent_at = Some(now);
            true
        })
    }

    /// Whether a stop is owed (a start was sent and no stop since); forgets
    /// the start.
    pub fn stop(&mut self) -> bool {
        self.sent_at.take().is_some()
    }

    /// Forgets a start without a stop.
    pub fn reset(&mut self) {
        self.sent_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn at(seconds: i64) -> Millis {
        1_790_000_000_000 + seconds * 1000
    }

    #[test]
    fn the_line_names_one_or_two_and_counts_the_rest() {
        assert_eq!(typing_line(&[]), "");
        assert_eq!(
            typing_line(&names(&["Ada Lovelace"])),
            "Ada Lovelace is typing"
        );
        assert_eq!(
            typing_line(&names(&["Ada", "Alan"])),
            "Ada and Alan are typing"
        );
        assert_eq!(
            typing_line(&names(&["A", "B", "C"])),
            "A, B and 1 other are typing"
        );
        assert_eq!(
            typing_line(&names(&["A", "B", "C", "D"])),
            "A, B and 2 others are typing"
        );
    }

    #[test]
    fn preview_label_depends_on_chat_kind_and_count() {
        assert_eq!(
            preview_label(&names(&["Ada Lovelace"]), true),
            "typing\u{2026}"
        );
        assert_eq!(
            preview_label(&names(&["Ada Lovelace"]), false),
            "Ada is typing\u{2026}"
        );
        assert_eq!(
            preview_label(&names(&["Ada Lovelace", "Alan Turing"]), false),
            "2 people are typing\u{2026}"
        );
        assert_eq!(
            preview_label(&names(&["A", "B"]), true),
            "2 people are typing\u{2026}"
        );
        assert_eq!(preview_label(&[], false), "");
    }

    #[test]
    fn a_flood_of_senders_is_capped_and_drops_the_longest_quiet() {
        let mut state = TypingState::default();
        let base = Instant::now();
        for n in 0..(MAX_TYPERS_PER_CHAT * 3) {
            state.start(
                "c",
                &format!("u{n}"),
                base + Duration::from_millis(n as u64),
                at(0),
            );
        }
        let typers = state.typers("c");
        assert_eq!(typers.len(), MAX_TYPERS_PER_CHAT);
        assert_eq!(typers.last().map(String::as_str), Some("u47"));
        assert!(!typers.contains(&"u0".to_owned()));
    }

    #[test]
    fn start_refreshes_without_duplicating_and_keeps_order() {
        let mut state = TypingState::default();
        let now = Instant::now();
        state.start("c", "u1", now, at(0));
        state.start("c", "u2", now, at(0));
        state.start("c", "u1", now + Duration::from_secs(5), at(5));
        assert_eq!(state.typers("c"), names(&["u1", "u2"]));
        assert!(state.typers("other").is_empty());
    }

    #[test]
    fn clear_removes_only_that_user() {
        let mut state = TypingState::default();
        let now = Instant::now();
        state.start("c", "u1", now, at(0));
        state.start("c", "u2", now, at(0));
        assert!(state.clear("c", "u1"));
        assert!(!state.clear("c", "u1"));
        assert_eq!(state.typers("c"), names(&["u2"]));
        assert!(state.clear("c", "u2"));
        assert!(state.typers("c").is_empty());
        assert_eq!(state.next_expiry(), None);
    }

    #[test]
    fn a_message_clears_its_sender_only_when_sent_after_the_typing() {
        let mut state = TypingState::default();
        let now = Instant::now();
        state.start("c", "u1", now, at(10));
        assert!(!state.message_from("c", "u1", at(9)));
        assert!(!state.message_from("c", "u2", at(11)));
        assert!(!state.message_from("other", "u1", at(11)));
        assert!(state.message_from("c", "u1", at(11)));
        assert!(state.typers("c").is_empty());
    }

    #[test]
    fn typers_expire_after_the_timeout_and_a_refresh_extends_it() {
        let mut state = TypingState::default();
        let start = Instant::now();
        state.start("c", "u1", start, at(0));
        state.start("c", "u2", start + Duration::from_secs(10), at(10));
        assert_eq!(state.next_expiry(), Some(start + REMOTE_TIMEOUT));
        assert!(!state.expire(start + REMOTE_TIMEOUT - Duration::from_millis(1)));
        assert!(state.expire(start + REMOTE_TIMEOUT));
        assert_eq!(state.typers("c"), names(&["u2"]));
        assert_eq!(
            state.next_expiry(),
            Some(start + Duration::from_secs(10) + REMOTE_TIMEOUT)
        );
        assert!(state.expire(start + Duration::from_secs(32)));
        assert_eq!(state.next_expiry(), None);
        assert!(!state.expire(start + Duration::from_secs(100)));
    }

    #[test]
    fn clear_all_forgets_everyone() {
        let mut state = TypingState::default();
        assert!(!state.clear_all());
        state.start("c", "u1", Instant::now(), at(0));
        assert!(state.clear_all());
        assert!(state.typers("c").is_empty());
    }

    #[test]
    fn outgoing_sends_at_most_every_twenty_seconds_while_typing() {
        let mut outgoing = OutgoingTyping::default();
        let start = Instant::now();
        assert_eq!(outgoing.on_text(true, start), Some(true));
        assert_eq!(
            outgoing.on_text(true, start + Duration::from_secs(19)),
            None
        );
        assert_eq!(
            outgoing.on_text(true, start + Duration::from_secs(20)),
            Some(true)
        );
    }

    #[test]
    fn outgoing_clears_once_when_the_text_empties() {
        let mut outgoing = OutgoingTyping::default();
        let start = Instant::now();
        assert_eq!(outgoing.on_text(false, start), None);
        outgoing.on_text(true, start);
        assert_eq!(outgoing.on_text(false, start), Some(false));
        assert_eq!(outgoing.on_text(false, start), None);
        assert_eq!(outgoing.on_text(true, start), Some(true));
    }

    #[test]
    fn outgoing_stop_reports_only_after_a_start_was_sent() {
        let mut outgoing = OutgoingTyping::default();
        assert!(!outgoing.stop());
        outgoing.on_text(true, Instant::now());
        assert!(outgoing.stop());
        assert!(!outgoing.stop());
    }

    #[test]
    fn outgoing_reset_forgets_without_a_stop() {
        let mut outgoing = OutgoingTyping::default();
        let start = Instant::now();
        outgoing.on_text(true, start);
        outgoing.reset();
        assert_eq!(outgoing.on_text(false, start), None);
    }
}
