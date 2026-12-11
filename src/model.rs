//! Chaat's own types. Views and the store never see Graph's JSON shapes; the
//! Graph layer translates into these in `graph::convert`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::html::RichText;

/// Unix time in milliseconds. Graph timestamps are converted on arrival so
/// sorting and grouping never parse strings in the frame.
pub type Millis = i64;

/// A Microsoft account signed in to Chaat: `<object id>.<tenant id>`, as MSAL
/// names a home account. `demo` for the offline sample data.
pub type AccountId = String;

/// Where a message lives.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ConversationId {
    /// A one-on-one, group or meeting chat (`19:...@thread.v2`).
    Chat(String),
    /// A channel of a team. Channel posts are threads: replies carry their
    /// root's id in [`Message::reply_to`].
    Channel { team: String, channel: String },
}

impl ConversationId {
    /// The key the store files messages under.
    pub fn key(&self) -> String {
        match self {
            Self::Chat(id) => format!("chat:{id}"),
            Self::Channel { team, channel } => format!("channel:{team}:{channel}"),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(id) = key.strip_prefix("chat:") {
            return Some(Self::Chat(id.to_owned()));
        }
        let rest = key.strip_prefix("channel:")?;
        // Team ids are GUIDs (no colon); channel ids contain colons.
        let (team, channel) = rest.split_once(':')?;
        Some(Self::Channel {
            team: team.to_owned(),
            channel: channel.to_owned(),
        })
    }

    pub fn chat_id(&self) -> Option<&str> {
        match self {
            Self::Chat(id) => Some(id),
            Self::Channel { .. } => None,
        }
    }

    pub fn is_channel(&self) -> bool {
        matches!(self, Self::Channel { .. })
    }
}

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.key())
    }
}

/// The signed-in person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub mail: Option<String>,
    pub user_principal_name: String,
    pub job_title: Option<String>,
    pub tenant_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChatKind {
    #[default]
    OneOnOne,
    Group,
    Meeting,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub user_id: String,
    pub display_name: String,
    pub email: Option<String>,
    /// The person's home organisation, when Graph says (chat members). People
    /// from other organisations can't be followed by a presence subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
}

/// The newest message of a chat, as the chat list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub message_id: String,
    pub author_id: Option<String>,
    pub author: Option<String>,
    pub text: String,
    pub at: Millis,
    pub deleted: bool,
    /// A system event, shown in italics without an author.
    #[serde(default)]
    pub system: bool,
    #[serde(default)]
    pub membership: Option<Membership>,
}

impl Preview {
    /// The chat list's line for `message`.
    pub fn of(message: &Message) -> Self {
        Self {
            message_id: message.id.clone(),
            author_id: message.author_id.clone(),
            author: Some(message.author.clone()),
            text: message.preview_text(),
            at: message.created,
            deleted: message.deleted,
            system: message.system,
            membership: message.membership.clone(),
        }
    }

    /// Whether `message` should stand in the chat list for this preview:
    /// it is newer, sent, and not people being added or removed (as in
    /// Teams, those don't move a chat up the list). A preview that is itself
    /// a membership change gives way to any newer message.
    pub fn superseded_by(this: Option<&Self>, message: &Message) -> bool {
        message.membership.is_none()
            && message.delivery == Delivery::Sent
            && this.is_none_or(|p| p.at < message.created || p.membership.is_some())
    }
}

/// A call or meeting starting or ending in a chat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallEvent {
    pub meeting: bool,
    pub ended: bool,
    /// How long it lasted ("8m 18s"), for an ended call.
    #[serde(default)]
    pub duration: Option<String>,
}

/// A meeting recording's link, from the chat's recording event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub url: String,
    pub name: String,
    /// How long it runs ("58m"), when Graph said.
    #[serde(default)]
    pub duration: Option<String>,
}

/// Someone named in a system event, with the name when Graph gave one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPerson {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// How a chat's members changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberChange {
    #[default]
    Added,
    Removed,
    Joined,
    Left,
}

/// "people" at the start of a sentence.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// People added to or removed from a chat. Graph often leaves the names
/// out, so the ids stay for the interface to name them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub change: MemberChange,
    #[serde(default)]
    pub by: Option<EventPerson>,
    #[serde(default)]
    pub members: Vec<EventPerson>,
}

impl Membership {
    /// "Ada added Grace to the chat." `name` fills in names Graph left out.
    pub fn describe(&self, name: impl Fn(&str) -> Option<String>) -> String {
        let named = |person: &EventPerson| {
            person
                .name
                .clone()
                .filter(|n| !n.is_empty())
                .or_else(|| name(&person.id))
        };
        let by = self
            .by
            .as_ref()
            .and_then(named)
            .unwrap_or_else(|| "Someone".into());
        let members: Vec<String> = self
            .members
            .iter()
            .map(|person| named(person).unwrap_or_else(|| "someone".into()))
            .collect();
        let members = match members.as_slice() {
            [] => "people".to_owned(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        match self.change {
            MemberChange::Added => format!("{by} added {members} to the chat."),
            MemberChange::Removed => format!("{by} removed {members} from the chat."),
            MemberChange::Joined => format!("{} joined.", capitalized(&members)),
            MemberChange::Left => format!("{} left.", capitalized(&members)),
        }
    }

    /// Ids of the people Graph gave no name for.
    pub fn unnamed(&self) -> impl Iterator<Item = &str> {
        self.by
            .iter()
            .chain(&self.members)
            .filter(|p| p.name.as_deref().is_none_or(str::is_empty))
            .map(|p| p.id.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub kind: ChatKind,
    /// The chat's name, when it has one (group and meeting chats).
    pub topic: Option<String>,
    pub members: Vec<Member>,
    pub preview: Option<Preview>,
    /// When the signed-in person last read the chat (Graph `viewpoint`).
    pub last_read: Option<Millis>,
    pub updated: Millis,
    pub web_url: Option<String>,
    /// A meeting chat's join link.
    pub join_url: Option<String>,
    /// Hidden from the list by the person (Graph `viewpoint.isHidden`).
    #[serde(default)]
    pub hidden: bool,
    /// Marked unread by the person (kept locally until it is opened or a
    /// newer message arrives).
    #[serde(default)]
    pub marked_unread: bool,
    /// Who a one-on-one chat is with when Graph does not name them, learned
    /// from their messages: an app (bot), which Graph leaves out of the
    /// members, or someone who left the organization, whom Graph drops or
    /// keeps without a name. The field keeps its first name, `app`, so older
    /// cache files still load.
    #[serde(default)]
    pub app: Option<String>,
}

/// Whether a message by `author` names the other side of a one-on-one
/// chat: written by someone other than the person, with a name.
fn names_peer(author_id: Option<&str>, author: &str, me: &str) -> bool {
    author_id != Some(me) && !author.trim().is_empty()
}

/// The person's chat with themselves, Teams' notes. Graph serves its
/// messages but not the chat itself (that answers 400), and the id is not
/// in Microsoft's documentation; Chaat builds the list entry itself.
pub const NOTES_CHAT: &str = "48:notes";

impl Chat {
    pub fn is_notes(&self) -> bool {
        self.id == NOTES_CHAT
    }

    /// A one-on-one chat with nobody named in it besides, at most, the
    /// person: a chat with an app, or with someone who left.
    pub fn lacks_peer(&self) -> bool {
        self.kind == ChatKind::OneOnOne
            && !self.is_notes()
            && self
                .members
                .iter()
                .filter(|m| !m.display_name.is_empty())
                .count()
                < 2
    }

    /// Notes who this chat is with when the chat has no named peer and
    /// `message` came from someone other than the person: an app, or
    /// someone who left (their messages keep their name).
    pub fn learn_peer_name(&mut self, message: &Message, me: &str) {
        if self.lacks_peer()
            && !message.system
            && names_peer(message.author_id.as_deref(), &message.author, me)
        {
            self.app = Some(message.author.clone());
        }
    }

    /// The same, from the list's preview, so a chat is named before it is
    /// opened when its newest message came from the other side.
    pub fn learn_peer_name_from_preview(&mut self, me: &str) {
        let Some(preview) = self.preview.as_ref().filter(|p| !p.system && !p.deleted) else {
            return;
        };
        let author = preview.author.clone().unwrap_or_default();
        if self.lacks_peer() && names_peer(preview.author_id.as_deref(), &author, me) {
            self.app = Some(author);
        }
    }

    /// Whose avatar the chat shows: the other person of a one-on-one chat,
    /// or the person themselves in their notes.
    pub fn face<'a>(&'a self, me: &str) -> Option<&'a Member> {
        if self.is_notes() {
            self.members.first()
        } else {
            self.peer(me)
        }
    }

    /// Order in the list: newest activity first, notes included.
    pub fn list_order(&self) -> std::cmp::Reverse<Millis> {
        std::cmp::Reverse(self.activity())
    }

    /// What the list and the header call the chat: its topic, or the other
    /// members' names.
    pub fn title(&self, me: &str) -> String {
        if let Some(topic) = self.topic.as_deref().filter(|t| !t.trim().is_empty()) {
            return topic.to_owned();
        }
        let mut others: Vec<&str> = self
            .members
            .iter()
            .filter(|member| member.user_id != me)
            .map(|member| member.display_name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        // Graph lists members in no promised order, and different requests
        // for the same chat disagree; sorting keeps the title from changing.
        others.sort_by_cached_key(|name| name.to_lowercase());
        match others.len() {
            // An app (bot), or someone who left, named from their messages.
            0 if self.kind == ChatKind::OneOnOne
                && let Some(app) = self.app.as_deref().filter(|a| !a.trim().is_empty()) =>
            {
                app.to_owned()
            }
            // Someone who left the organization: Graph drops them from the
            // members, or keeps them without a name.
            0 if self.kind == ChatKind::OneOnOne => "Unknown user".to_owned(),
            0 => "Just you".to_owned(),
            1..=3 => others.join(", "),
            n => format!("{}, {} and {} others", others[0], others[1], n - 2),
        }
    }

    /// The other person of a one-on-one chat.
    pub fn peer<'a>(&'a self, me: &str) -> Option<&'a Member> {
        if self.kind != ChatKind::OneOnOne {
            return None;
        }
        self.members.iter().find(|member| member.user_id != me)
    }

    /// Whether the newest message arrived after the person last read it and
    /// was written by someone else.
    pub fn is_unread(&self, me: &str) -> bool {
        if self.marked_unread {
            return true;
        }
        let Some(preview) = &self.preview else {
            return false;
        };
        if preview.author_id.as_deref() == Some(me) {
            return false;
        }
        self.last_read.is_none_or(|read| preview.at > read)
    }

    /// Sorting key for the list: the newest message, the time the list
    /// shows. Graph's `lastUpdatedDateTime` also moves for membership and
    /// other chat changes, so it orders only chats without a message.
    pub fn activity(&self) -> Millis {
        self.preview
            .as_ref()
            .map_or(self.updated, |preview| preview.at)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelKind {
    #[default]
    Standard,
    Private,
    Shared,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub description: Option<String>,
    pub kind: ChannelKind,
    pub web_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    /// The emoji itself. Graph's legacy names (`like`, `heart`, ...) are
    /// mapped to their emoji on arrival.
    pub emoji: String,
    pub users: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentKind {
    /// A file shared through OneDrive or SharePoint.
    File,
    /// The message this one replies to (Graph `messageReference`).
    Quote {
        message_id: String,
        author: Option<String>,
        preview: String,
    },
    /// An Adaptive Card or other card Chaat does not draw.
    Card,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub kind: AttachmentKind,
    pub name: Option<String>,
    pub content_type: Option<String>,
    pub url: Option<String>,
    /// A card's JSON (Graph `content`), for drawing it.
    #[serde(default)]
    pub content: Option<String>,
}

/// A file shared in a cached chat or channel message, for the Files section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedFile {
    pub message_id: String,
    pub conversation: ConversationId,
    pub author: String,
    pub author_id: Option<String>,
    pub created: Millis,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    /// Confirmed by Graph.
    #[default]
    Sent,
    /// Shown optimistically, waiting for Graph.
    Sending,
    Failed,
}

/// A forwarded message as it was (Graph `forwardedMessageReference`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Forwarded {
    pub author_id: Option<String>,
    /// Graph may leave the name out; then it is looked up by id.
    pub author: Option<String>,
    pub sent: Option<Millis>,
    /// Images only when Teams copied them onto the forward (see
    /// `graph::convert::forwarded`).
    pub body: RichText,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub conversation: Option<ConversationId>,
    /// A channel reply's root post.
    pub reply_to: Option<String>,
    pub author_id: Option<String>,
    pub author: String,
    pub created: Millis,
    pub modified: Millis,
    pub edited: bool,
    pub deleted: bool,
    /// A system event ("Ada added Grace to the chat"), drawn as a line.
    pub system: bool,
    /// A call someone else placed that nobody answered (see
    /// `graph::convert::call_missed`), offered a "Call back".
    #[serde(default)]
    pub missed_call: bool,
    /// For people added or removed: who, by id, to name them.
    #[serde(default)]
    pub membership: Option<Membership>,
    /// For a call or meeting starting or ending.
    #[serde(default)]
    pub call: Option<CallEvent>,
    /// A meeting recording's link (from the chat's recording event).
    #[serde(default)]
    pub recording: Option<Recording>,
    /// Whether this is a recording event of a call, finished or not. Graph
    /// posts one while the recording runs (no link) and one when it is done.
    #[serde(default)]
    pub recording_event: bool,
    /// Graph's `webUrl` (a link to the message in Teams), when it has one.
    #[serde(default)]
    pub web_url: Option<String>,
    /// A message was pinned or unpinned (system event).
    #[serde(default)]
    pub pin_event: bool,
    pub subject: Option<String>,
    pub importance_high: bool,
    /// Graph importance `urgent` (a subset of `importance_high`).
    #[serde(default)]
    pub urgent: bool,
    /// User ids mentioned by name.
    #[serde(default)]
    pub mentions: Vec<String>,
    /// The whole chat or channel is mentioned.
    #[serde(default)]
    pub mentions_everyone: bool,
    pub body: RichText,
    /// The message this one forwards, shown inside the bubble.
    #[serde(default)]
    pub forwarded: Option<Box<Forwarded>>,
    pub reactions: Vec<Reaction>,
    pub attachments: Vec<Attachment>,
    /// Channel posts: replies loaded with the root.
    pub replies: Vec<Message>,
    pub delivery: Delivery,
}

impl Message {
    /// Whether this message mentions `me` (or everyone).
    pub fn mentions(&self, me: &str) -> bool {
        self.mentions_everyone || self.mentions.iter().any(|id| id == me)
    }

    pub fn is_from(&self, user: &str) -> bool {
        self.author_id.as_deref() == Some(user)
    }

    /// What the chat list shows for a message: its text, the text it
    /// forwards, or its files.
    pub fn preview_text(&self) -> String {
        let text = self.body.summary(140);
        if !text.is_empty() {
            return text;
        }
        if let Some(forwarded) = &self.forwarded {
            let text = forwarded.body.summary(140);
            if !text.is_empty() {
                return text;
            }
        }
        let files: Vec<&str> = self
            .attachments
            .iter()
            .filter(|a| matches!(a.kind, AttachmentKind::File))
            .filter_map(|a| a.name.as_deref())
            .collect();
        if files.is_empty() {
            String::new()
        } else {
            format!("📎 {}", files.join(", "))
        }
    }

    pub fn quote(&self) -> Option<&Attachment> {
        self.attachments
            .iter()
            .find(|attachment| matches!(attachment.kind, AttachmentKind::Quote { .. }))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Availability {
    Available,
    Busy,
    DoNotDisturb,
    BeRightBack,
    Away,
    Offline,
    #[default]
    Unknown,
}

impl Availability {
    pub fn from_graph(value: &str) -> Self {
        match value {
            "Available" | "AvailableIdle" => Self::Available,
            "Busy" | "BusyIdle" => Self::Busy,
            "DoNotDisturb" => Self::DoNotDisturb,
            "BeRightBack" => Self::BeRightBack,
            "Away" => Self::Away,
            "Offline" => Self::Offline,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Busy => "Busy",
            Self::DoNotDisturb => "Do not disturb",
            Self::BeRightBack => "Be right back",
            Self::Away => "Away",
            Self::Offline => "Offline",
            Self::Unknown => "Status unknown",
        }
    }

    /// The value `setUserPreferredPresence` takes, for the ones a person can
    /// choose.
    pub fn graph_preferred(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Available => Some(("Available", "Available")),
            Self::Busy => Some(("Busy", "Busy")),
            Self::DoNotDisturb => Some(("DoNotDisturb", "DoNotDisturb")),
            Self::BeRightBack => Some(("BeRightBack", "BeRightBack")),
            Self::Away => Some(("Away", "Away")),
            Self::Offline => Some(("Offline", "OffWork")),
            Self::Unknown => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub availability: Availability,
    /// Graph's `activity` (`InACall`, `InAMeeting`, `Presenting`, ...).
    pub activity: Option<String>,
    pub status_message: Option<String>,
}

impl Presence {
    pub fn describe(&self) -> String {
        match self.activity.as_deref() {
            Some("InACall") => "In a call".into(),
            Some("InAConferenceCall") => "In a conference call".into(),
            Some("InAMeeting") => "In a meeting".into(),
            Some("Presenting") => "Presenting".into(),
            Some("OutOfOffice") => "Out of office".into(),
            Some("Inactive") => "Inactive".into(),
            Some("Focusing") => "Focusing".into(),
            _ => self.availability.label().into(),
        }
    }
}

/// Whether the mailbox sends automatic replies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AutoReplies {
    #[default]
    Off,
    On,
    /// Only between [`OutOfOffice::start`] and [`OutOfOffice::end`].
    Scheduled,
}

/// Who outside the organization gets the external reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExternalAudience {
    #[default]
    None,
    Contacts,
    All,
}

impl ExternalAudience {
    pub const ALL: [Self; 3] = [Self::None, Self::Contacts, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Don't reply outside my organization",
            Self::Contacts => "Reply to my contacts only",
            Self::All => "Reply to everyone outside my organization",
        }
    }
}

/// The mailbox's automatic replies (Out of Office). Teams shows the person
/// as out of office while they are on; Outlook sends the same replies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutOfOffice {
    pub replies: AutoReplies,
    /// The scheduled window, when Exchange has one.
    pub start: Option<Millis>,
    pub end: Option<Millis>,
    /// Replies as plain text.
    pub internal: String,
    pub external: String,
    pub audience: ExternalAudience,
}

impl OutOfOffice {
    /// Whether replies go out at `now`.
    pub fn active(&self, now: Millis) -> bool {
        match self.replies {
            AutoReplies::Off => false,
            AutoReplies::On => true,
            AutoReplies::Scheduled => {
                self.start.is_some_and(|start| start <= now)
                    && self.end.is_some_and(|end| now < end)
            }
        }
    }

    /// What the form edits: the window only when scheduled (Exchange keeps
    /// an unused one), to the minute.
    fn normalized(&self) -> Self {
        let minute = |at: Option<Millis>| at.map(|at| at - at.rem_euclid(60_000));
        let scheduled = self.replies == AutoReplies::Scheduled;
        Self {
            start: if scheduled { minute(self.start) } else { None },
            end: if scheduled { minute(self.end) } else { None },
            internal: self.internal.trim().to_owned(),
            external: self.external.trim().to_owned(),
            ..self.clone()
        }
    }
}

/// The Out of Office settings page's fields: dates and times as typed, in
/// the computer's time zone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutOfOfficeForm {
    pub replies: AutoReplies,
    pub audience: ExternalAudience,
    pub internal: String,
    pub external: String,
    /// `2026-11-24`.
    pub start_date: String,
    /// `09:00`.
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
}

impl OutOfOfficeForm {
    /// The fields for `value`. Without a window, a scheduled one would start
    /// at the next half hour and last a day.
    pub fn new(value: &OutOfOffice, now: Millis) -> Self {
        const HALF_HOUR: Millis = 30 * 60_000;
        let next = now - now.rem_euclid(HALF_HOUR) + HALF_HOUR;
        let start = value.start.unwrap_or(next);
        let end = value.end.unwrap_or(start + 24 * 60 * 60_000);
        let (start_date, start_time) = crate::time::local_date_time(start);
        let (end_date, end_time) = crate::time::local_date_time(end);
        Self {
            replies: value.replies,
            audience: value.audience,
            internal: value.internal.clone(),
            external: value.external.clone(),
            start_date,
            start_time,
            end_date,
            end_time,
        }
    }

    /// The settings to save, or why they can't be.
    pub fn value(&self) -> Result<OutOfOffice, &'static str> {
        let (start, end) = if self.replies == AutoReplies::Scheduled {
            let start = crate::time::from_local(&self.start_date, &self.start_time);
            let end = crate::time::from_local(&self.end_date, &self.end_time);
            let (Some(start), Some(end)) = (start, end) else {
                return Err("Enter dates like 2026-11-24 and times like 09:00.");
            };
            if end <= start {
                return Err("The end must be after the start.");
            }
            (Some(start), Some(end))
        } else {
            (None, None)
        };
        Ok(OutOfOffice {
            replies: self.replies,
            start,
            end,
            internal: self.internal.trim().to_owned(),
            external: self.external.trim().to_owned(),
            audience: self.audience,
        })
    }

    /// Whether the fields differ from `saved`.
    pub fn changed_from(&self, saved: &OutOfOffice) -> bool {
        !self
            .value()
            .is_ok_and(|value| value.normalized() == saved.normalized())
    }
}

/// An upcoming calendar event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub subject: String,
    pub start: Millis,
    pub end: Millis,
    pub all_day: bool,
    pub location: Option<String>,
    pub organizer: Option<String>,
    /// The Teams join link, for online meetings.
    pub join_url: Option<String>,
    pub web_link: Option<String>,
    pub cancelled: bool,
    pub preview: Option<String>,
}

/// Where a feature stands for the signed-in account, from the scopes the
/// token carries and the answers Graph gave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access {
    #[default]
    Unknown,
    Granted,
    /// The scope was not granted; usually tenant admin consent is needed.
    NeedsConsent,
    /// Graph refused (403) even though the scope looked granted.
    Forbidden,
}

/// A person mentioned in a message being written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionRef {
    pub user_id: String,
    pub name: String,
}

/// A message found by search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub conversation: ConversationId,
    pub message_id: String,
    pub author: String,
    pub snippet: String,
    pub at: Millis,
}

/// Find in the open conversation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindState {
    /// What the bar holds.
    pub query: String,
    /// Hits for `searched`, newest first.
    pub hits: Vec<SearchHit>,
    /// The hit shown now, an index into `hits`.
    pub current: usize,
    /// The query the hits answer.
    pub searched: String,
}

/// A page of the settings view, which takes the place of the sidebar and
/// the open conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    Account,
    OutOfOffice,
    General,
    Notifications,
    Appearance,
    Calls,
    Push,
    Ai,
    Shortcuts,
    Plugins,
    Advanced,
    About,
}

impl SettingsPage {
    pub const ALL: [Self; 12] = [
        Self::Account,
        Self::OutOfOffice,
        Self::General,
        Self::Appearance,
        Self::Notifications,
        Self::Calls,
        Self::Push,
        Self::Ai,
        Self::Plugins,
        Self::Shortcuts,
        Self::Advanced,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::OutOfOffice => "Out of office",
            Self::General => "General",
            Self::Notifications => "Notifications",
            Self::Appearance => "Appearance",
            Self::Calls => "Calls and meetings",
            Self::Push => "Push updates",
            Self::Ai => "AI",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::Plugins => "Plugins",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }
}

/// The rail's destinations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Section {
    #[default]
    Chats,
    Teams,
    Calendar,
    Calls,
    Recordings,
    Files,
    Unread,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::Unread,
        Self::Chats,
        Self::Teams,
        Self::Calendar,
        Self::Calls,
        Self::Recordings,
        Self::Files,
    ];

    pub fn label(self) -> &'static str {
        match self {
            // The chat list carries the app's name, like its rail logo.
            Self::Chats => "Chaat",
            Self::Teams => "Teams",
            Self::Calendar => "Calendar",
            Self::Calls => "Calls",
            Self::Recordings => "Recordings",
            Self::Files => "Files",
            Self::Unread => "Unread",
        }
    }
}

/// The setup file flow and export form, as `Action::Setup`.
#[derive(Clone, Debug, PartialEq)]
pub enum SetupAction {
    /// Choose a setup file with the file picker.
    ChooseFile,
    /// A setup file was dropped on the window.
    DroppedFile(std::path::PathBuf),
    /// Open the chosen setup file with the typed passphrase.
    OpenFile,
    /// Apply the reviewed setup file.
    Apply,
    /// Cancel the setup file flow.
    Cancel,
    /// Show or hide the manual sign-in fields.
    ShowManual(bool),
    /// Open or close the export form.
    OpenExportForm(bool),
    /// Write a setup file from the export form.
    Export,
    /// Hide the passphrase shown after an export.
    DismissPassphrase,
}

/// The plugins list and pages in Settings, as `Action::Plugin`.
#[derive(Clone, Debug, PartialEq)]
pub enum PluginAction {
    /// Picks a plugin's executable with the system's file picker and adds it
    /// to the plugin list, turned on.
    Add,
    /// Stops a plugin and removes it, with its stored secrets.
    Remove(String),
    SetEnabled(String, bool),
    /// Allows everything the plugin's `ready` asked for that is still
    /// pending (account IDs, presence), and sends it.
    ApproveNeeds(String),
    /// Refuses what is pending; the plugin keeps running without it.
    DenyNeeds(String),
    /// Runs the plugin file that no longer matches its stored hash: stores
    /// the new hash, clears the approved and denied needs (the new program
    /// must ask again) and restarts it.
    TrustFile(String),
    /// Turns a plugin off whose file changed, and drops the question.
    KeepOff(String),
    /// Changes one of a plugin's described options (never a secret). The
    /// value is checked first; an invalid one is neither stored nor sent, and
    /// its error appears in `App::plugin_option_errors`.
    SetOption {
        plugin: String,
        option: String,
        value: serde_json::Value,
    },
    /// Clicks the button of an `action` option. Sent only to a running plugin
    /// that has said `ready`.
    RunAction {
        plugin: String,
        action: String,
    },
    /// "Reset to defaults" for one section (`None`: options without a
    /// section). Secrets stay.
    ResetSection {
        plugin: String,
        section: Option<String>,
    },
    /// Opens a plugin's page in Settings › Plugins (also from Push updates
    /// and Calls).
    Open(String),
    /// Back to the plugins list.
    BackToPlugins,
    /// Enters the reorder mode of the plugins list.
    StartReorder,
    EndReorder,
    /// Moves a plugin to a place in the list (its final index). List order
    /// decides which plugin provides push and call alerts.
    Move {
        id: String,
        to: usize,
    },
    /// Finishes the add flow: approves the listed needs, refuses the other
    /// pending ones and clears `setup_pending`.
    FinishSetup {
        id: String,
        allow: Vec<String>,
    },
    /// Cancels the add flow: removes the entry as Remove does.
    CancelSetup(String),
    /// Starts a plugin again after it failed in the add flow.
    RetryStart(String),
    /// Stores (or, with `None`, removes) a plugin's secret option value in
    /// the credential store.
    SetSecret {
        plugin: String,
        option: String,
        value: Option<String>,
    },
    /// Asks a plugin for a sign-in code for this account now.
    SignIn {
        plugin: String,
        account: String,
    },
    /// Hides a plugin's sign-in panel; the plugin keeps waiting.
    HideSignIn {
        plugin: String,
        account: Option<String>,
    },
}

/// Agent access and proposals, as `Action::Agent`.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentAction {
    /// Replaces what agents may use in one account (`oid.tid`).
    SetAccess {
        account: String,
        access: crate::agents::access::AgentAccess,
    },
    /// Lets agents read (or stop reading) one conversation of the active
    /// account.
    LetRead {
        conversation: ConversationId,
        on: bool,
    },
    /// Sends the proposed reply as the person.
    Send { proposal: String },
    /// Moves the proposed reply into the conversation's draft.
    Edit { proposal: String },
    /// Drops a proposed reply or reaction.
    Discard { proposal: String },
    /// Applies a proposed reaction.
    AcceptReaction { proposal: String },
}

/// Filters of the Unified chat list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnifiedFilter {
    pub text: String,
    pub unread_only: bool,
    pub groups_only: bool,
    pub meetings_only: bool,
    pub hidden_only: bool,
}

/// What a view asks the app to do. Views push these; `App::apply` runs them
/// after the frame, so no view mutates state it is drawing from.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Show Unified Chats (the logo tile).
    ShowUnified,
    /// Show one account by index, leaving Unified.
    ShowAccount(usize),
    /// Select a meeting in the Calendar list of the active account.
    SelectMeeting(String),
    /// Open a chat in account `0` and mark it read in every account that has it.
    OpenSharedChat(usize, String),
    /// Keep Unified Chats on and the account switch off (Settings).
    SetUnifiedOnly(bool),
    /// Run an action for the account at this index, then restore the active one.
    ForAccount(usize, Box<Action>),
    /// Save the rail look of the account at this index.
    SetAccountLook(usize, crate::settings::AccountLook),
    CheckUpdate,
    DownloadUpdate,
    InstallUpdate,
    SetAutomaticUpdates(bool),
    SetNotify(crate::notify::rules::NotifySettings),
    /// Mute (true) or unmute a chat on this device, by conversation id.
    MuteChat(String, bool),
    /// Mute (true) or unmute a channel on this device, by channel thread id.
    MuteChannel(String, bool),
    /// Pin (true) or unpin a chat at the top of the chat list, on this device.
    PinChat(String, bool),
    /// Notify when this person becomes available (or stop).
    FollowAvailable {
        user: String,
        name: String,
        on: bool,
    },
    PauseNotifications(Option<crate::notify::schedule::PauseFor>),
    TestNotification,
    Navigate(Section),
    OpenConversation(ConversationId),
    HideChat(String),
    UnhideChat(String),
    MarkChatUnread(String),
    MarkChatRead(String),
    /// Mark read from an Unread card (account index, chat id). The card
    /// leaves the list; U brings it back.
    MarkUnreadCardRead {
        account: usize,
        chat: String,
    },
    /// Reply from an Unread card: send `text` to `conversation` in the card's
    /// account (`root` is a channel thread's root post), then mark the card
    /// read like Mark read.
    ReplyFromCard {
        account: usize,
        conversation: ConversationId,
        root: Option<String>,
        text: String,
    },
    /// Hide an Unread card until the time (or until something new arrives).
    SnoozeCard {
        account: usize,
        chat: String,
        until: crate::unread::SnoozeFor,
    },
    /// Show a snoozed Unread card again.
    UnsnoozeCard {
        account: usize,
        chat: String,
    },
    /// Make the card last marked read in this visit unread again.
    UndoUnreadRead,
    /// Open the top unread conversation (default filters, not snoozed or
    /// muted) without entering the Unread section.
    OpenNextUnread,
    /// Ask before marking these chats (account index, chat id) read.
    OpenMarkAllRead(Vec<(usize, String)>),
    /// Mark these chats (account index, chat id) read, a few at a time.
    MarkAllRead {
        chats: Vec<(usize, String)>,
    },
    PinMessage {
        chat: String,
        message: String,
    },
    UnpinMessage {
        chat: String,
        pin: String,
    },
    CopyMessageLink {
        conversation: ConversationId,
        message: String,
    },
    /// The person clicked the button of a toast (by toast id).
    ToastAction(u64),
    /// Opens a conversation scrolled to a message (search, notifications).
    OpenMessage {
        conversation: ConversationId,
        message: String,
    },
    ToggleTeam(String),
    CloseConversation,
    /// Moves the selection in the current list (Alt+Up/Down).
    Step(i32),

    Send {
        conversation: ConversationId,
        text: String,
        reply_to: Option<String>,
        /// People mentioned with `@`, in the order they were picked.
        mentions: Vec<MentionRef>,
        /// Files to upload to OneDrive and share in the message.
        files: Vec<std::path::PathBuf>,
        images: Vec<crate::clipboard::InlineImage>,
    },
    Edit {
        conversation: ConversationId,
        message: String,
        text: String,
    },
    Delete {
        conversation: ConversationId,
        message: String,
    },
    React {
        conversation: ConversationId,
        message: String,
        emoji: String,
        on: bool,
    },
    /// Quotes a chat message, or opens a channel thread, in the composer.
    StartReply(String),
    StartEdit(String),
    CancelCompose,
    LoadOlder(ConversationId),
    LoadReplies {
        conversation: ConversationId,
        message: String,
    },
    /// Shows a channel thread's replies inline.
    ToggleThread(String),
    RetrySend {
        conversation: ConversationId,
        local_id: String,
    },
    /// Opens find in the open conversation (`Some`), setting its query, or
    /// closes it (`None`).
    Find(Option<String>),
    /// Steps to an older (`1`) or newer (`-1`) find hit, wrapping around.
    FindNext(i32),
    /// Scrolls the open conversation to its newest message.
    JumpToLatest,
    /// Removes a message that failed to send, and its saved copy.
    DeleteFailed {
        conversation: ConversationId,
        local_id: String,
    },
    /// Opens the file picker for the open conversation.
    AttachFiles,
    Paste {
        conversation: ConversationId,
        range: (usize, usize),
        text: String,
    },
    /// Opens an image already registered in the interface's local cache.
    PreviewImage(String),
    /// Shows a message image in the viewer, by source URL (the film strip).
    ViewImage(String),
    /// Moves the viewer to the previous (-1) or next (1) image of the album.
    StepImage(i8),
    /// Adds files (picked or dropped) to the open conversation's draft.
    AddFiles(Vec<std::path::PathBuf>),
    /// Removes a file from the draft, by position.
    RemoveFile(usize),
    LoadMedia(String),

    SignIn,
    SignInWithCode,
    CancelSignIn,
    SignOut,
    /// Asks for an extra scope (incremental consent), such as channel
    /// message reading.
    RequestScope(&'static str),
    SaveAppRegistration {
        client_id: String,
        tenant: String,
    },
    /// Sets the signed-in person's availability; `None` resets it.
    SetAvailability(Option<Availability>),
    SetStatusMessage(String),
    /// How long the status message lasts (the dialog's "Clear after").
    SetStatusExpiry(StatusExpiry),
    OpenStatusMessage,
    /// Settings, on the Out of Office page, asking for the scope it needs.
    OpenOutOfOffice,
    /// Saves the automatic replies (Out of Office).
    SetOutOfOffice(OutOfOffice),
    /// Whether Chaat keeps a presence session (shows you available while it
    /// runs).
    SetPresenceSession(bool),

    SwitchAccount(usize),
    AddAccount,
    /// Abandons an account being added and goes back to the previous one.
    CancelAddAccount,

    OpenNewChat,
    /// Opens the Add people dialog for a group chat (chat id).
    OpenAddPeople(String),
    /// Adds people to a group chat; `history` shows them the earlier messages.
    AddMembers {
        chat: String,
        members: Vec<Member>,
        history: bool,
    },
    /// Opens the Leave dialog for a group chat (chat id).
    OpenLeaveChat(String),
    /// Leaves a group chat (chat id).
    LeaveChat(String),
    /// The people panel of a group chat was opened (chat id).
    PeopleOpened(String),
    /// Looks people up in the directory for the new-chat dialog or mentions.
    SearchPeople(String),
    CreateChat {
        members: Vec<Member>,
        topic: Option<String>,
    },

    JoinMeeting(String),
    StartCall {
        users: Vec<String>,
        video: bool,
    },
    /// Closes the call bar (the call itself is in Teams) and restores the
    /// window.
    CallDone,
    /// Brings the call window forward.
    ShowCall,
    /// Docks Chaat beside the call window (`true`) or restores its size.
    DockWindow(bool),
    /// Looks up the meeting's chat, asking for OnlineMeetings.Read first.
    FindMeetingChat,
    /// The setup file flow and export form.
    Setup(SetupAction),
    /// Shows the call's join link as a QR code, to join on a phone.
    JoinOnPhone,
    /// Opens Teams on the web once, to sign in there ahead of calls.
    PrepareTeamsWeb,
    SetCallSettings(crate::settings::CallSettings),
    OpenUrl(String),
    CopyText(String),

    OpenSwitcher,
    CloseOverlay,
    SearchMessages(String),
    /// Settings, on the page last shown.
    OpenSettings,
    /// Settings, on the keyboard shortcuts page.
    OpenShortcuts,
    ShowSettingsPage(SettingsPage),
    CloseSettings,
    SetTheme(crate::settings::ThemeChoice),
    SetNotifications(bool),
    SetKeepRunning(bool),
    /// Windows and Linux: Chaat's own title bar, or the system's frame.
    SetCustomTitlebar(bool),
    /// The push relay's URL; empty turns push off.
    SetRelay(String),
    /// The relay's access key; `None` removes it.
    SetRelayKey(Option<String>),
    /// Connect to the relay again now, for accounts whose push failed.
    RetryRelay,
    /// Settings > AI: the kind of model server. A preset also sets the
    /// address.
    SetLlmProvider(crate::settings::Provider),
    /// Settings > AI: save the base URL, if its host is this computer.
    SaveLlmUrl(String),
    SetLlmModel(String),
    SetLlmParams {
        temperature: f32,
        max_tokens: u32,
    },
    SetLlmAuto(bool),
    /// Settings > AI: the instructions of a summary or, with `digest`, of the
    /// digest. Empty takes the default.
    SetLlmPrompt {
        digest: bool,
        text: String,
    },
    /// The model server's API key; `None` removes it.
    SetLlmKey(Option<String>),
    /// Ask the model server for its models.
    LoadLlmModels,
    TestLlm,
    /// Unread: summarize a card with the local model (each unread thread of
    /// a channel), the ones without a current summary.
    SummarizeCard {
        account: usize,
        conversation: ConversationId,
    },
    /// Unread: a digest of the listed cards, summarizing the long ones first.
    SummarizeAll,
    DismissDigest,
    /// Never summarize (true) or allow summaries of (false) a chat or
    /// channel of the account this action runs for, by chat or channel ID.
    NeverSummarize {
        conversation: String,
        never: bool,
    },
    /// Look up the names Graph left out of a system event, by user id.
    LookUpNames(Vec<String>),
    /// Load the photos of avatars drawn without one, by user id.
    LoadPhotos(Vec<String>),
    TogglePerfOverlay,
    /// Open the folder holding Chaat's log in the file manager.
    OpenLogFolder,
    Refresh,
    DismissToast(u64),
    /// The ring toast's "Place call": call the caller back in Teams.
    RingPlaceCall(String),
    /// The ring toast's "Open chat": the chat with the caller, in Chaat.
    RingOpenChat(String),
    /// Closes a ring toast (by its call id).
    DismissRing(String),
    /// The plugins list and pages in Settings.
    Plugin(PluginAction),
    /// What agents may use and what they propose.
    Agent(AgentAction),
    Quit,
}

/// How a message toast looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

/// A button on a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    /// Unhide the chat with this id.
    UndoHide(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub action: Option<ToastAction>,
    /// The account the toast is about (index), when there are several.
    pub account: Option<usize>,
}

/// A pinned message of a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedMessage {
    /// The pin's own id (for unpinning).
    pub id: String,
    pub message_id: String,
    pub author: String,
    pub preview: String,
    pub at: Millis,
}

/// How long a status message lasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusExpiry {
    #[default]
    Never,
    Today,
    OneHour,
    FourHours,
    ThisWeek,
}

/// A sign-in a plugin is waiting for: the person enters the code at the page.
/// The plugin signs in on its own; Chaat only shows this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSignIn {
    /// The plugin's id in the plugin list.
    pub plugin: String,
    /// The Chaat account (`oid.tid`) it is for; `None` from an older plugin.
    pub account: Option<String>,
    /// That account's sign-in name, to say whom to sign in as.
    pub username: Option<String>,
    pub verification_uri: String,
    pub user_code: String,
}
/// A ringing call the call-alerts plugin reported, as the ring toast shows it.
/// Chaat cannot answer it (calls run in Teams); the toast offers to call back
/// or open the chat. The plugin cannot tell when the call stops ringing, so the
/// toast expires on a timer.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// The plugin's call id.
    pub id: String,
    pub caller: String,
    pub video: bool,
    pub group: bool,
    /// The chat to open: the group call's thread, or the one-on-one chat with
    /// the caller, when Chaat has it.
    pub chat: Option<ConversationId>,
    /// The caller, when Chaat knows them from a chat's members. Their email
    /// address is what a call back dials.
    pub member: Option<Member>,
    /// The Chaat account (`oid.tid`) it rang on, when Chaat has that account.
    /// Its buttons switch to that account first.
    pub account: Option<String>,
    /// The account to name on the card, when that isn't obvious.
    pub account_name: Option<String>,
    /// How long the card stays: as long as the plugin said the call rings.
    pub shown_for: std::time::Duration,
    /// When the ring arrived, for the toast's expiry.
    pub arrived: std::time::Instant,
}

impl Ring {
    /// The address a call back dials, if Chaat knows it.
    pub fn email(&self) -> Option<&str> {
        self.member.as_ref().and_then(|m| m.email.as_deref())
    }

    /// Whether "Open chat" can do anything: Chaat has the chat, or knows the
    /// caller well enough to start one.
    pub fn can_open_chat(&self) -> bool {
        self.chat.is_some() || self.member.is_some()
    }
}

/// Turns Graph's legacy reaction names into emoji. Newer reactions already
/// arrive as the emoji.
pub fn reaction_emoji(reaction: &str) -> String {
    match reaction {
        "like" => "👍".into(),
        "heart" => "❤️".into(),
        "laugh" => "😆".into(),
        "surprised" => "😮".into(),
        "sad" => "😢".into(),
        "angry" => "😡".into(),
        other => other.to_owned(),
    }
}

/// The reactions offered on hover, in Teams' order.
pub const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😆", "😮", "😢", "😡"];

/// How many of `QUICK_REACTIONS` the message hover bar and the Unread cards
/// show: Like, Heart, Laugh and Surprised. Sad and Angry stay in the picker.
pub const BAR_REACTIONS: usize = 4;

/// What the quick reactions are called, in the same order.
pub const QUICK_REACTION_NAMES: [&str; 6] = ["Like", "Heart", "Laugh", "Surprised", "Sad", "Angry"];

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> Member {
        Member {
            tenant_id: None,
            user_id: id.into(),
            display_name: name.into(),
            email: None,
        }
    }

    #[test]
    fn old_message_json_without_recording_event_loads() {
        let mut value = serde_json::to_value(Message::default()).unwrap();
        value.as_object_mut().unwrap().remove("recording_event");
        let message: Message = serde_json::from_value(value).unwrap();
        assert!(!message.recording_event);
    }

    #[test]
    fn old_message_json_without_recording_loads() {
        let mut value = serde_json::to_value(Message::default()).unwrap();
        value.as_object_mut().unwrap().remove("recording");
        let message: Message = serde_json::from_value(value).unwrap();
        assert_eq!(message.recording, None);
    }

    #[test]
    fn conversation_keys_round_trip() {
        let chat = ConversationId::Chat("19:abc@thread.v2".into());
        assert_eq!(ConversationId::from_key(&chat.key()), Some(chat));
        let channel = ConversationId::Channel {
            team: "2f8e2b0c-1111-4a0a-9c55-000000000000".into(),
            channel: "19:general@thread.tacv2".into(),
        };
        assert_eq!(ConversationId::from_key(&channel.key()), Some(channel));
        assert_eq!(ConversationId::from_key("nonsense"), None);
    }

    #[test]
    fn chat_titles_name_the_other_members() {
        let mut chat = Chat {
            members: vec![member("me", "Me"), member("a", "Ada")],
            ..Default::default()
        };
        assert_eq!(chat.title("me"), "Ada");
        chat.members.extend([
            member("b", "Grace"),
            member("c", "Katherine"),
            member("d", "Dorothy"),
        ]);
        assert_eq!(chat.title("me"), "Ada, Dorothy and 2 others");
        chat.topic = Some("Launch".into());
        assert_eq!(chat.title("me"), "Launch");
    }

    #[test]
    fn chat_titles_do_not_depend_on_graphs_member_order() {
        let chat = |members| Chat {
            members,
            ..Default::default()
        };
        let one = chat(vec![
            member("me", "Me"),
            member("a", "Person A"),
            member("b", "person B"),
        ]);
        let other = chat(vec![
            member("b", "person B"),
            member("me", "Me"),
            member("a", "Person A"),
        ]);
        assert_eq!(one.title("me"), "Person A, person B");
        assert_eq!(other.title("me"), one.title("me"));
    }

    #[test]
    fn membership_changes_read_like_teams() {
        let person = |id: &str, name: Option<&str>| EventPerson {
            id: id.into(),
            name: name.map(str::to_owned),
        };
        let added = Membership {
            change: MemberChange::Added,
            by: Some(person("u-s", Some("Shiv"))),
            members: vec![person("u-g", Some("Gautam")), person("u-r", None)],
        };
        assert_eq!(
            added.describe(|id| (id == "u-r").then(|| "Rishu".to_owned())),
            "Shiv added Gautam and Rishu to the chat."
        );
        let joined = Membership {
            change: MemberChange::Joined,
            by: None,
            members: Vec::new(),
        };
        assert_eq!(joined.describe(|_| None), "People joined.");
    }

    #[test]
    fn a_one_on_one_chat_with_someone_gone_is_an_unknown_user() {
        let mut chat = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me")],
            ..Default::default()
        };
        assert_eq!(chat.title("u-me"), "Unknown user");
        chat.members.push(member("u-gone", ""));
        assert_eq!(chat.title("u-me"), "Unknown user", "kept without a name");
        chat.kind = ChatKind::Group;
        assert_eq!(chat.title("u-me"), "Just you");
    }

    /// Graph keeps someone who left as a member without a name, but their
    /// messages still carry it.
    #[test]
    fn a_one_on_one_chat_with_someone_gone_is_named_from_their_messages() {
        let mut chat = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me"), member("u-gone", "")],
            preview: Some(Preview {
                author_id: Some("u-me".into()),
                author: Some("Me".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        chat.learn_peer_name_from_preview("u-me");
        assert_eq!(chat.title("u-me"), "Unknown user", "my own preview");
        let theirs = Message {
            author_id: Some("u-gone".into()),
            author: "Puneet Mehra".into(),
            ..Default::default()
        };
        chat.learn_peer_name(&theirs, "u-me");
        assert_eq!(chat.title("u-me"), "Puneet Mehra");

        let mut listed = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me")],
            preview: Some(Preview {
                author_id: Some("u-gone".into()),
                author: Some("Puneet Mehra".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        listed.learn_peer_name_from_preview("u-me");
        assert_eq!(listed.title("u-me"), "Puneet Mehra");

        // A chat whose peer has a name is left alone.
        let mut named = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me"), member("u-ada", "Ada")],
            ..Default::default()
        };
        named.learn_peer_name(&theirs, "u-me");
        assert_eq!(named.app, None);
        assert_eq!(named.title("u-me"), "Ada");
    }

    /// Graph leaves a bot out of the members; its messages name it.
    #[test]
    fn a_one_on_one_chat_with_an_app_is_named_after_it() {
        let mut chat = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me")],
            ..Default::default()
        };
        let mine = Message {
            author_id: Some("u-me".into()),
            author: "Me".into(),
            ..Default::default()
        };
        let event = Message {
            system: true,
            author: "Someone".into(),
            ..Default::default()
        };
        chat.learn_peer_name(&mine, "u-me");
        chat.learn_peer_name(&event, "u-me");
        assert_eq!(chat.title("u-me"), "Unknown user");
        let bot = Message {
            author: "eaf-dev".into(),
            ..Default::default()
        };
        chat.learn_peer_name(&bot, "u-me");
        assert_eq!(chat.title("u-me"), "eaf-dev");

        // A chat with a named person never takes an app's name.
        let mut people = Chat {
            kind: ChatKind::OneOnOne,
            members: vec![member("u-me", "Me"), member("u-ada", "Ada")],
            ..Default::default()
        };
        people.learn_peer_name(&bot, "u-me");
        assert_eq!(people.app, None);
        assert_eq!(people.title("u-me"), "Ada");
    }

    #[test]
    fn the_list_orders_by_the_message_it_shows_not_chat_changes() {
        let chat = |updated: Millis, at: Millis| Chat {
            updated,
            preview: Some(Preview {
                at,
                ..Default::default()
            }),
            ..Default::default()
        };
        // Someone removed later (`updated`) must not lift an older message.
        assert_eq!(chat(9_000, 1_000).activity(), 1_000);
        let empty = Chat {
            updated: 5_000,
            ..Default::default()
        };
        assert_eq!(empty.activity(), 5_000, "a chat without messages");
    }

    #[test]
    fn unread_ignores_own_messages_and_read_marks() {
        let mut chat = Chat {
            preview: Some(Preview {
                author_id: Some("a".into()),
                at: 2_000,
                ..Default::default()
            }),
            last_read: Some(1_000),
            ..Default::default()
        };
        assert!(chat.is_unread("me"));
        chat.last_read = Some(3_000);
        assert!(!chat.is_unread("me"));
        chat.last_read = None;
        chat.preview.as_mut().unwrap().author_id = Some("me".into());
        assert!(!chat.is_unread("me"));
    }

    #[test]
    fn out_of_office_form_round_trips_and_validates() {
        let now = crate::time::from_local("2026-11-19", "10:10").unwrap();
        let off = OutOfOffice::default();
        let mut form = OutOfOfficeForm::new(&off, now);
        assert!(!form.changed_from(&off));
        assert_eq!(
            (form.start_date.as_str(), form.start_time.as_str()),
            ("2026-11-19", "10:30")
        );
        assert_eq!(
            (form.end_date.as_str(), form.end_time.as_str()),
            ("2026-11-20", "10:30")
        );

        form.replies = AutoReplies::Scheduled;
        form.internal = " Back Monday \n".into();
        assert!(form.changed_from(&off));
        let value = form.value().unwrap();
        assert_eq!(value.internal, "Back Monday");
        assert_eq!(value.end.unwrap() - value.start.unwrap(), 24 * 60 * 60_000);
        assert!(!value.active(now));
        assert!(value.active(value.start.unwrap()));
        // The saved value, with seconds and the same text, is unchanged.
        let mut saved = value.clone();
        saved.start = saved.start.map(|s| s + 7_000);
        assert!(!OutOfOfficeForm::new(&saved, now).changed_from(&saved));
        assert!(!form.changed_from(&saved));

        form.end_time = "10:00".into();
        form.end_date = form.start_date.clone();
        assert_eq!(form.value(), Err("The end must be after the start."));
        assert!(form.changed_from(&saved));
        form.end_date = "next week".into();
        assert!(form.value().unwrap_err().starts_with("Enter dates"));

        // Turning replies on ignores the unused window Exchange keeps.
        let on = OutOfOffice {
            replies: AutoReplies::On,
            ..saved.clone()
        };
        let mut form = OutOfOfficeForm::new(&on, now);
        form.start_date = "garbage".into();
        assert!(!form.changed_from(&on));
        assert!(on.active(0));
        // A schedule without a window (unreadable times) is not shown as on.
        let unknown = OutOfOffice {
            replies: AutoReplies::Scheduled,
            ..Default::default()
        };
        assert!(!unknown.active(now));
    }

    #[test]
    fn legacy_reactions_become_emoji() {
        assert_eq!(reaction_emoji("like"), "👍");
        assert_eq!(reaction_emoji("🎉"), "🎉");
    }

    #[test]
    fn old_cache_chat_loads() {
        let chat: Chat = serde_json::from_str(
            r#"{"id":"c","kind":"Group","topic":null,"members":[],"preview":null,
            "last_read":null,"updated":0,"web_url":null,"join_url":null}"#,
        )
        .unwrap();
        assert!(!chat.hidden);
        assert!(!chat.marked_unread);
    }

    #[test]
    fn old_cache_attachment_loads() {
        let attachment: Attachment = serde_json::from_str(
            r#"{"id":"a","kind":"Card","name":null,"content_type":null,"url":null}"#,
        )
        .unwrap();
        assert_eq!(attachment.content, None);
    }

    #[test]
    fn marked_unread_is_unread() {
        let chat = Chat {
            preview: Some(Preview {
                author_id: Some("me".into()),
                at: 10,
                ..Preview::default()
            }),
            last_read: Some(20),
            ..Chat::default()
        };
        assert!(!chat.is_unread("me"));
        let chat = Chat {
            marked_unread: true,
            ..chat
        };
        assert!(chat.is_unread("me"));
    }
}
