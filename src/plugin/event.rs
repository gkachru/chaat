//! How what a plugin host reports becomes a plugin-neutral event. Messages
//! carry no plugin name; the app adds it where it shows them. Plugin lines
//! are untrusted: text is cleaned, sign-in pages and codes are checked.

use crate::calling::RingAlert;
use crate::calling::alerts::{is_microsoft_sign_in_page, is_user_code, ring_timeout};
use crate::plugin::agent::{AgentProposal, AgentQuery, parse_proposal, parse_query};
use crate::plugin::host::HostEvent;
use crate::plugin::protocol::{
    OptionChoice, OptionSpec, PluginInfo, PluginMessage, StatusState, account_id,
    chat_conversation_id, clean_choices, clean_options, is_push_channel, message_id, option_id,
    plain_text, push_origin, typing_sender_id,
};
use crate::plugin::registry;

/// What a plugin says it provides for one account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountServices {
    /// The services it listens for (`calls`, `typing`); `None` when it did
    /// not say, which means calls.
    pub services: Option<Vec<String>>,
    /// Services it cannot provide, each with a reason from the protocol's
    /// fixed list (`network`, `sign-in`, `host`, `registrar`,
    /// `teams-setting`).
    pub unavailable: Vec<(String, String)>,
}

/// The most members one `receipts` message may carry; the rest are dropped.
/// Read receipts stop at 20 people, so this is generous.
pub const RECEIPT_MEMBERS_LIMIT: usize = 32;

/// Why a chat shows no read receipts, from `receipts_off`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptsOff {
    /// The person's own Teams read receipts are off.
    SettingOff,
    /// Teams keeps none for this chat (a meeting chat, say).
    NotAvailable,
    /// More than 20 people.
    TooLarge,
}

/// Something a plugin did, for the app to act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginEvent {
    Ready {
        info: PluginInfo,
        /// Known capabilities the plugin offers.
        offers: Vec<registry::Capability>,
        /// Known needs the plugin asked for.
        needs: Vec<registry::Need>,
        options: Vec<OptionSpec>,
        forgotten: Vec<String>,
    },
    Status {
        running: bool,
        message: Option<String>,
    },
    SignIn {
        account: Option<String>,
        verification_uri: String,
        user_code: String,
    },
    SignedIn {
        account: Option<String>,
    },
    Listening {
        account: String,
        services: AccountServices,
    },
    Error {
        account: Option<String>,
        message: String,
    },
    IncomingCall(RingAlert),
    /// The hash of the file about to run, for a plugin that has no pin yet.
    Fingerprint {
        sha256: String,
    },
    /// The file no longer matches its pin; it was not run.
    FileChanged {
        sha256: String,
    },
    /// How an option or action is doing, in the plugin's words (plain text,
    /// at most 200 characters).
    OptionStatus {
        /// An option id (`[a-z0-9_]{1,32}`); it may name no option Chaat knows.
        id: String,
        state: StatusState,
        message: Option<String>,
    },
    /// The new choices of one `choice` option; possibly none.
    OptionsUpdate {
        id: String,
        choices: Vec<OptionChoice>,
    },
    /// A push receiver message; see `push_event`.
    Push(PushEvent),
    /// Someone started (`start`) or stopped typing in a chat. The ids passed
    /// their shape checks; whether the chat exists is Chaat's to decide.
    Typing {
        account: String,
        conversation: String,
        sender: String,
        start: bool,
    },
    /// How far members of a chat have read: user object id and the time (Unix
    /// milliseconds) up to which they have read. Ids passed their shape
    /// checks; whether the chat exists is Chaat's to decide.
    Receipts {
        account: String,
        conversation: String,
        members: Vec<(String, i64)>,
    },
    /// A chat shows no read receipts.
    ReceiptsOff {
        account: String,
        conversation: String,
        reason: ReceiptsOff,
    },
    /// A message in a chat or channel thread was added (`new`) or changed.
    /// Ids passed their shape checks; whether Chaat has the chat or channel
    /// is Chaat's to decide. `root` is a channel post's id (absent for a
    /// chat), `message` the message id when the plugin named it.
    ChatEvent {
        account: String,
        conversation: String,
        root: Option<String>,
        message: Option<String>,
        new: bool,
        /// The signed-in person wrote it: it does not mark a channel unread.
        mine: bool,
    },
    /// Changes for this account may have been missed (the plugin's
    /// connection came back after a drop).
    ChatEventsResync {
        account: String,
    },
    /// A read request from the agents plugin, for one account.
    AgentQuery {
        request: u64,
        account: String,
        query: AgentQuery,
    },
    /// A reply or reaction proposal from the agents plugin.
    AgentPropose {
        request: u64,
        account: String,
        proposal: AgentProposal,
    },
}

/// What a plugin's receiver reported, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushEvent {
    /// The receiver is reachable at this origin (`https://host[:port]`).
    Ready { url: String },
    /// A notification body on a channel (16 to 64 of `A-Za-z0-9-_`). The body
    /// is untrusted and not yet checked.
    Body { channel: String, body: String },
    /// The receiver stopped; the reason is plain text, at most 200 characters.
    Down { reason: Option<String> },
}

/// An identifier from a plugin (a call or thread id): 1 to 200 characters,
/// no whitespace, control or invisible characters. Anything else is `None`.
fn short_token(text: String) -> Option<String> {
    let ok = !text.is_empty()
        && text.chars().count() <= 200
        && !text.chars().any(|c| {
            c.is_whitespace() || c.is_control() || crate::plugin::protocol::is_invisible(c)
        });
    ok.then_some(text)
}

/// The push event for a plugin message, if it is a well-formed one.
pub fn push_event(message: PluginMessage) -> Option<PushEvent> {
    match message {
        PluginMessage::PushReady { url } => Some(PushEvent::Ready {
            url: push_origin(&url)?,
        }),
        PluginMessage::Push { channel, body } => {
            is_push_channel(&channel).then_some(PushEvent::Body { channel, body })
        }
        PluginMessage::PushDown { reason } => Some(PushEvent::Down {
            reason: reason.and_then(|text| plain_text(&text, 200)),
        }),
        _ => None,
    }
}

/// The event for something the plugin host reported, if any.
pub fn event(reported: HostEvent) -> Option<PluginEvent> {
    match reported {
        HostEvent::Stopped { error, notify } => Some(PluginEvent::Status {
            running: false,
            message: notify.then(|| format!("The plugin stopped ({error}).")),
        }),
        HostEvent::Unsupported => Some(PluginEvent::Status {
            running: false,
            message: Some("This plugin offers nothing Chaat can use.".into()),
        }),
        HostEvent::Message(message) => message_event(message),
        HostEvent::Fingerprint { sha256 } => Some(PluginEvent::Fingerprint { sha256 }),
        HostEvent::FileChanged { sha256 } => Some(PluginEvent::FileChanged { sha256 }),
        HostEvent::Flooding => Some(PluginEvent::Status {
            running: true,
            message: Some("The plugin sent too many messages; some were ignored.".into()),
        }),
    }
}

fn message_event(message: PluginMessage) -> Option<PluginEvent> {
    match message {
        PluginMessage::Ready {
            capabilities,
            name,
            description,
            docs_url,
            forgotten,
            needs,
            options,
        } => Some(PluginEvent::Ready {
            info: PluginInfo::from_ready(name, description, docs_url),
            offers: registry::offered(&capabilities),
            needs: registry::needs(&needs),
            options: clean_options(options),
            forgotten,
        }),
        PluginMessage::IncomingCall {
            id,
            caller,
            caller_object_id,
            video,
            group,
            thread_id,
            account,
            username,
            ring_timeout_secs,
        } => Some(PluginEvent::IncomingCall(RingAlert {
            // A call without a usable id is dropped.
            id: short_token(id)?,
            caller: caller
                .and_then(|name| plain_text(&name, 100))
                .unwrap_or_else(|| "Unknown caller".to_owned()),
            caller_object_id: caller_object_id.filter(|id| crate::realtime::is_user_id(id)),
            video,
            group,
            thread_id: thread_id.and_then(short_token),
            account: account.as_deref().and_then(account_id),
            username: username.and_then(|name| plain_text(&name, 100)),
            ring_timeout: Some(ring_timeout(ring_timeout_secs)),
        })),
        PluginMessage::SignInRequired {
            method,
            verification_uri,
            user_code,
            account,
            ..
        } => {
            // Chaat can show one kind of sign-in: a code to enter on
            // Microsoft's own sign-in page.
            if method.as_deref().is_some_and(|m| m != "device_code") {
                return Some(PluginEvent::Status {
                    running: true,
                    message: Some("The plugin asked for a sign-in Chaat can't show.".into()),
                });
            }
            (is_microsoft_sign_in_page(&verification_uri) && is_user_code(&user_code)).then_some(
                PluginEvent::SignIn {
                    account: account.as_deref().and_then(account_id),
                    verification_uri,
                    user_code,
                },
            )
        }
        PluginMessage::SignedIn { account, .. } => Some(PluginEvent::SignedIn {
            account: account.as_deref().and_then(account_id),
        }),
        PluginMessage::Listening {
            account,
            services,
            unavailable,
            ..
        } => Some(PluginEvent::Listening {
            account: account_id(&account)?,
            services: AccountServices {
                services,
                unavailable,
            },
        }),
        PluginMessage::Error { message, account } => {
            let message = plain_text(&message?, 200)?;
            Some(PluginEvent::Error {
                account: account.as_deref().and_then(account_id),
                message,
            })
        }
        PluginMessage::OptionStatus { id, state, message } => Some(PluginEvent::OptionStatus {
            id: option_id(&id)?,
            state,
            message: message.and_then(|text| plain_text(&text, 200)),
        }),
        PluginMessage::OptionsUpdate { id, choices } => Some(PluginEvent::OptionsUpdate {
            id: option_id(&id)?,
            choices: clean_choices(&choices)?,
        }),
        message @ (PluginMessage::PushReady { .. }
        | PluginMessage::Push { .. }
        | PluginMessage::PushDown { .. }) => push_event(message).map(PluginEvent::Push),
        PluginMessage::AgentQuery { id, account, query } => Some(PluginEvent::AgentQuery {
            request: id,
            account: account_id(&account)?,
            query: parse_query(&query)?,
        }),
        PluginMessage::AgentPropose {
            id,
            account,
            proposal,
        } => Some(PluginEvent::AgentPropose {
            request: id,
            account: account_id(&account)?,
            proposal: parse_proposal(&proposal)?,
        }),
        PluginMessage::Typing {
            account,
            conversation,
            sender,
            state,
        } => Some(PluginEvent::Typing {
            account: account_id(&account)?,
            conversation: chat_conversation_id(&conversation)?,
            sender: typing_sender_id(&sender)?,
            start: match state.as_str() {
                "start" => true,
                "stop" => false,
                _ => return None,
            },
        }),
        PluginMessage::Receipts {
            account,
            conversation,
            members,
        } => Some(PluginEvent::Receipts {
            account: account_id(&account)?,
            conversation: chat_conversation_id(&conversation)?,
            members: receipt_members(&members)?,
        }),
        PluginMessage::ReceiptsOff {
            account,
            conversation,
            reason,
        } => Some(PluginEvent::ReceiptsOff {
            account: account_id(&account)?,
            conversation: chat_conversation_id(&conversation)?,
            reason: match reason.as_str() {
                "setting_off" => ReceiptsOff::SettingOff,
                "not_available" => ReceiptsOff::NotAvailable,
                "too_large" => ReceiptsOff::TooLarge,
                _ => return None,
            },
        }),
        PluginMessage::ChatEvent {
            account,
            conversation,
            root,
            message,
            kind,
            mine,
        } => Some(PluginEvent::ChatEvent {
            mine,
            account: account_id(&account)?,
            conversation: chat_conversation_id(&conversation)?,
            // A malformed optional id costs the whole line: it is not a
            // plugin that follows the protocol.
            root: match root {
                Some(root) => Some(message_id(&root)?),
                None => None,
            },
            message: match message {
                Some(message) => Some(message_id(&message)?),
                None => None,
            },
            new: match kind.as_str() {
                "new" => true,
                "updated" => false,
                _ => return None,
            },
        }),
        PluginMessage::ChatEventsResync { account } => Some(PluginEvent::ChatEventsResync {
            account: account_id(&account)?,
        }),
        PluginMessage::Other => None,
    }
}

/// The members of a `receipts` message: an array of `{user, read_until_ms}`
/// where `user` is an object id and the time a positive whole number of
/// milliseconds. Malformed entries are dropped, at most
/// `RECEIPT_MEMBERS_LIMIT` are kept, and anything but an array is `None`.
fn receipt_members(members: &serde_json::Value) -> Option<Vec<(String, i64)>> {
    let items = members.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                let user = typing_sender_id(item.get("user")?.as_str()?)?;
                let read = item.get("read_until_ms")?.as_i64().filter(|ms| *ms > 0)?;
                Some((user.to_ascii_lowercase(), read))
            })
            .take(RECEIPT_MEMBERS_LIMIT)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parsed(value: serde_json::Value) -> PluginMessage {
        PluginMessage::parse(&value.to_string()).expect("parses")
    }

    #[test]
    fn host_outcomes_are_neutral_statuses() {
        assert_eq!(
            event(HostEvent::Unsupported),
            Some(PluginEvent::Status {
                running: false,
                message: Some("This plugin offers nothing Chaat can use.".into()),
            })
        );
        assert_eq!(
            event(HostEvent::Stopped {
                error: "exit 1".into(),
                notify: true
            }),
            Some(PluginEvent::Status {
                running: false,
                message: Some("The plugin stopped (exit 1).".into()),
            })
        );
        assert_eq!(
            event(HostEvent::Stopped {
                error: "exit 1".into(),
                notify: false
            }),
            Some(PluginEvent::Status {
                running: false,
                message: None,
            })
        );
    }

    #[test]
    fn pinning_and_flood_reports_become_events() {
        assert_eq!(
            event(HostEvent::Fingerprint {
                sha256: "ab".into()
            }),
            Some(PluginEvent::Fingerprint {
                sha256: "ab".into()
            })
        );
        assert_eq!(
            event(HostEvent::FileChanged {
                sha256: "cd".into()
            }),
            Some(PluginEvent::FileChanged {
                sha256: "cd".into()
            })
        );
        assert_eq!(
            event(HostEvent::Flooding),
            Some(PluginEvent::Status {
                running: true,
                message: Some("The plugin sent too many messages; some were ignored.".into()),
            })
        );
    }

    #[test]
    fn ready_cleans_options_and_info() {
        let ready = parsed(json!({
            "v": 1, "type": "ready",
            "capabilities": ["presence_display", "x"],
            "name": " Status\nlight ",
            "needs": ["presence", "tokens"],
            "options": [
                {"id": "ip", "kind": "text", "label": "Bulb address"},
                {"id": "Bad Id", "kind": "text", "label": "x"}
            ]
        }));
        let Some(PluginEvent::Ready {
            info,
            offers,
            needs,
            options,
            forgotten,
        }) = event(HostEvent::Message(ready))
        else {
            panic!("ready");
        };
        assert_eq!(info.name.as_deref(), Some("Status light"));
        assert_eq!(offers, [registry::Capability::PresenceDisplay]);
        assert_eq!(needs, [registry::Need::Presence]);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].id, "ip");
        assert!(forgotten.is_empty());
    }

    #[test]
    fn sign_in_codes_and_pages_are_checked() {
        let sign_in = |method: Option<&str>, uri: &str, code: &str| {
            let mut value = json!({
                "v": 1, "type": "sign_in_required",
                "verification_uri": uri, "user_code": code, "account": "o1.t1"
            });
            if let Some(method) = method {
                value["method"] = method.into();
            }
            event(HostEvent::Message(parsed(value)))
        };
        assert_eq!(
            sign_in(None, "https://microsoft.com/devicelogin", "ABCD1234"),
            Some(PluginEvent::SignIn {
                account: Some("o1.t1".into()),
                verification_uri: "https://microsoft.com/devicelogin".into(),
                user_code: "ABCD1234".into(),
            })
        );
        assert_eq!(
            sign_in(None, "https://evil.example/login", "ABCD1234"),
            None
        );
        assert_eq!(
            sign_in(None, "https://microsoft.com/devicelogin", "no spaces"),
            None
        );
        assert!(matches!(
            sign_in(
                Some("browser"),
                "https://microsoft.com/devicelogin",
                "ABCD1234"
            ),
            Some(PluginEvent::Status { running: true, .. })
        ));
    }

    #[test]
    fn ring_alerts_are_cleaned_and_timed() {
        let ring = parsed(json!({
            "v": 1, "type": "incoming_call", "id": "c1",
            "caller": "Grace\u{202E} Hopper", "ring_timeout_secs": 1
        }));
        let Some(PluginEvent::IncomingCall(alert)) = event(HostEvent::Message(ring)) else {
            panic!("ring");
        };
        assert_eq!(alert.caller, "Grace Hopper");
        assert_eq!(alert.ring_timeout, Some(std::time::Duration::from_secs(10)));
    }

    #[test]
    fn ring_ids_must_be_short_plain_tokens() {
        let ring = |id: &str, object: &str, thread: &str| {
            event(HostEvent::Message(parsed(json!({
                "v": 1, "type": "incoming_call", "id": id,
                "caller_object_id": object, "thread_id": thread
            }))))
        };
        let Some(PluginEvent::IncomingCall(alert)) = ring("c1", "8c1e-42ab", "19:group@thread.v2")
        else {
            panic!("ring");
        };
        assert_eq!(alert.caller_object_id.as_deref(), Some("8c1e-42ab"));
        assert_eq!(alert.thread_id.as_deref(), Some("19:group@thread.v2"));
        let long = "x".repeat(201);
        for bad in ["", "a b", "c\u{200B}1", long.as_str()] {
            assert_eq!(ring(bad, "o2", "19:t"), None, "{bad:?}");
        }
        let Some(PluginEvent::IncomingCall(alert)) = ring("c1", "o'2", long.as_str()) else {
            panic!("ring");
        };
        assert_eq!(alert.caller_object_id, None);
        assert_eq!(alert.thread_id, None);
    }

    #[test]
    fn odd_account_ids_are_dropped() {
        let error = |account: &str| {
            event(HostEvent::Message(parsed(
                json!({"v":1,"type":"error","message":"boom","account":account}),
            )))
        };
        assert!(matches!(
            error("o1.t1"),
            Some(PluginEvent::Error {
                account: Some(_),
                ..
            })
        ));
        for bad in ["not an id", "a.b.c", "x\u{202E}.y", &"a".repeat(150)] {
            assert!(matches!(
                error(bad),
                Some(PluginEvent::Error { account: None, .. })
            ));
        }
        let signed_in = parsed(json!({"v":1,"type":"signed_in","account":"bad id"}));
        assert_eq!(
            event(HostEvent::Message(signed_in)),
            Some(PluginEvent::SignedIn { account: None })
        );
        let listening = parsed(json!({"v":1,"type":"listening","account":"bad id"}));
        assert_eq!(event(HostEvent::Message(listening)), None);
        let ring = parsed(json!({"v":1,"type":"incoming_call","id":"c",
            "account":"a b","username":"Ada\u{202E}\nL"}));
        let Some(PluginEvent::IncomingCall(alert)) = event(HostEvent::Message(ring)) else {
            panic!("ring");
        };
        assert_eq!(alert.account, None);
        assert_eq!(alert.username.as_deref(), Some("Ada L"));
    }

    #[test]
    fn errors_and_other_messages() {
        let with_account = parsed(json!({"v":1,"type":"error","message":"boom","account":"o1.t1"}));
        assert_eq!(
            event(HostEvent::Message(with_account)),
            Some(PluginEvent::Error {
                account: Some("o1.t1".into()),
                message: "boom".into(),
            })
        );
        let without = parsed(json!({"v":1,"type":"error","message":"boom"}));
        assert!(matches!(
            event(HostEvent::Message(without)),
            Some(PluginEvent::Error { account: None, .. })
        ));
        assert_eq!(
            event(HostEvent::Message(parsed(json!({"v":1,"type":"error"})))),
            None
        );
        assert_eq!(event(HostEvent::Message(PluginMessage::Other)), None);
        let unclean = parsed(json!({"v":1,"type":"error","message":"boom","account":"a b"}));
        assert!(matches!(
            event(HostEvent::Message(unclean)),
            Some(PluginEvent::Error { account: None, .. })
        ));
        let listening = parsed(json!({"v":1,"type":"listening","account":"o1.t1"}));
        assert_eq!(
            event(HostEvent::Message(listening)),
            Some(PluginEvent::Listening {
                account: "o1.t1".into(),
                services: Default::default()
            })
        );
    }

    #[test]
    fn push_fixtures_parse_and_serialize() {
        let fixture = |name: &str| {
            std::fs::read_to_string(format!("tests/fixtures/plugin-protocol/{name}.json"))
                .expect("fixture exists")
        };
        let channel = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJ0123456";
        assert_eq!(
            push_event(PluginMessage::parse(&fixture("push_ready")).unwrap()),
            Some(PushEvent::Ready {
                url: "https://example-words.trycloudflare.com".into()
            })
        );
        let line: serde_json::Value = serde_json::from_str(&fixture("push")).unwrap();
        assert_eq!(
            push_event(PluginMessage::parse(&fixture("push")).unwrap()),
            Some(PushEvent::Body {
                channel: channel.into(),
                body: line["body"].as_str().unwrap().into()
            })
        );
        assert_eq!(
            push_event(PluginMessage::parse(&fixture("push_down")).unwrap()),
            Some(PushEvent::Down {
                reason: Some("cloudflared stopped".into())
            })
        );
        assert!(matches!(
            event(HostEvent::Message(
                PluginMessage::parse(&fixture("push")).unwrap()
            )),
            Some(PluginEvent::Push(PushEvent::Body { .. }))
        ));
    }

    #[test]
    fn agent_fixtures_become_events() {
        let fixture = |name: &str| {
            std::fs::read_to_string(format!("tests/fixtures/plugin-protocol/{name}.json"))
                .expect("fixture exists")
        };
        let message = |name: &str| PluginMessage::parse(&fixture(name)).unwrap();
        assert_eq!(
            event(HostEvent::Message(message("agent_query"))),
            Some(PluginEvent::AgentQuery {
                request: 7,
                account: "o1.t1".into(),
                query: AgentQuery::ReadMessages {
                    conversation: "chat:19:a@thread.v2".into(),
                    before: None,
                    limit: 30
                }
            })
        );
        assert_eq!(
            event(HostEvent::Message(message("agent_propose"))),
            Some(PluginEvent::AgentPropose {
                request: 8,
                account: "o1.t1".into(),
                proposal: AgentProposal::Reply {
                    conversation: "chat:19:a@thread.v2".into(),
                    text: "On it".into(),
                    reply_to: None,
                    agent: "Claude Code".into()
                }
            })
        );
    }

    #[test]
    fn bad_agent_messages_are_dropped() {
        let parse = |line: &str| PluginMessage::parse(line).and_then(message_event);
        let query = |id: &str, account: &str, kind: &str| {
            format!(
                r#"{{"v":1,"type":"agent_query","id":{id},"account":{account},"query":{{"kind":"{kind}"}}}}"#
            )
        };
        assert!(parse(&query("1", r#""o1.t1""#, "list_chats")).is_some());
        // Odd account, unknown kind, mistyped required fields.
        assert_eq!(parse(&query("1", r#""a b""#, "list_chats")), None);
        assert_eq!(parse(&query("1", r#""o1.t1""#, "drop_table")), None);
        assert_eq!(parse(&query(r#""1""#, r#""o1.t1""#, "list_chats")), None);
        assert_eq!(parse(&query("1", "5", "list_chats")), None);
        assert_eq!(
            parse(r#"{"v":1,"type":"agent_propose","id":1,"account":"o1.t1"}"#),
            None
        );
        assert_eq!(
            parse(
                r#"{"v":1,"type":"agent_propose","id":1,"account":"o1.t1","proposal":{"kind":"reply","conversation":"c","text":"\u0007"}}"#
            ),
            None
        );
    }

    #[test]
    fn push_ready_with_bad_urls_is_dropped() {
        let long = format!("https://{}.example", "a".repeat(301));
        for url in [
            "https://h.example/x?q=1",
            "https://h.example?q=1",
            "https://h.example#f",
            "https://h.example/path",
            "https://u@h.example",
            "https://h.exam\u{200b}ple",
            "http://h.example",
            long.as_str(),
        ] {
            let message = parsed(serde_json::json!({"v":1,"type":"push_ready","url":url}));
            assert_eq!(event(HostEvent::Message(message)), None, "{url:?}");
        }
    }

    #[test]
    fn push_with_bad_channel_is_dropped() {
        let long = "a".repeat(65);
        for channel in ["short", long.as_str(), "a/b/cccccccccccccccccccc", ""] {
            let message =
                parsed(serde_json::json!({"v":1,"type":"push","channel":channel,"body":"{}"}));
            assert_eq!(event(HostEvent::Message(message)), None, "{channel:?}");
        }
    }

    #[test]
    fn push_down_reason_is_cleaned() {
        let message = parsed(serde_json::json!({
            "v":1,"type":"push_down","reason":format!("a\u{1b}[31m\nb{}", "x".repeat(300))
        }));
        let Some(PluginEvent::Push(PushEvent::Down {
            reason: Some(reason),
        })) = event(HostEvent::Message(message))
        else {
            panic!("down event");
        };
        assert!(reason.chars().count() <= 200);
        assert!(!reason.chars().any(char::is_control));
        let none = parsed(serde_json::json!({"v":1,"type":"push_down","reason":"\u{1b}"}));
        assert_eq!(
            event(HostEvent::Message(none)),
            Some(PluginEvent::Push(PushEvent::Down { reason: None }))
        );
    }

    fn event_of(value: serde_json::Value) -> Option<PluginEvent> {
        event(HostEvent::Message(parsed(value)))
    }

    #[test]
    fn the_receipts_fixtures_become_events() {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/plugin-protocol/receipts.json"),
        )
        .unwrap();
        let message = PluginMessage::parse(&text).unwrap();
        assert_eq!(
            message_event(message),
            Some(PluginEvent::Receipts {
                account: "o1.t1".into(),
                conversation: "19:a_b@unq.gbl.spaces".into(),
                members: vec![("a2".into(), 1_796_112_000_000)],
            })
        );
    }

    #[test]
    fn receipts_become_events_and_hostile_input_is_dropped() {
        let chat = "19:a_b@unq.gbl.spaces";
        let receipts = |members: serde_json::Value| {
            event_of(json!({"v":1,"type":"receipts","account":"o1.t1",
                "conversation":chat,"members":members}))
        };
        assert_eq!(
            receipts(json!([
                {"user":"AB-12","read_until_ms":1000},
                {"user":"../x","read_until_ms":5},
                {"user":"cd","read_until_ms":0},
                {"user":"ef","read_until_ms":"7"},
                {"user":"0f"},
                7
            ])),
            Some(PluginEvent::Receipts {
                account: "o1.t1".into(),
                conversation: chat.into(),
                members: vec![("ab-12".into(), 1000)],
            })
        );
        assert_eq!(receipts(json!({"user":"ab"})), None);
        let many: Vec<serde_json::Value> = (0..100)
            .map(|n| json!({"user": format!("{n:x}"), "read_until_ms": 1}))
            .collect();
        assert!(matches!(
            receipts(json!(many)),
            Some(PluginEvent::Receipts { members, .. }) if members.len() == RECEIPT_MEMBERS_LIMIT
        ));
        let bad_chat = event_of(json!({"v":1,"type":"receipts","account":"o1.t1",
            "conversation":"48:notes","members":[]}));
        assert_eq!(bad_chat, None);
        let off = |reason: &str| {
            event_of(json!({"v":1,"type":"receipts_off","account":"o1.t1",
                "conversation":chat,"reason":reason}))
        };
        assert_eq!(
            off("setting_off"),
            Some(PluginEvent::ReceiptsOff {
                account: "o1.t1".into(),
                conversation: chat.into(),
                reason: ReceiptsOff::SettingOff,
            })
        );
        assert!(matches!(
            off("too_large"),
            Some(PluginEvent::ReceiptsOff {
                reason: ReceiptsOff::TooLarge,
                ..
            })
        ));
        assert!(matches!(
            off("not_available"),
            Some(PluginEvent::ReceiptsOff {
                reason: ReceiptsOff::NotAvailable,
                ..
            })
        ));
        assert_eq!(off("nope"), None);
    }

    #[test]
    fn a_chat_event_becomes_an_event_and_hostile_input_is_dropped() {
        let event = |value: serde_json::Value| event_of(value);
        assert_eq!(
            event(json!({"v":1,"type":"chat_event","account":"o1.t1",
                "conversation":"19:general@thread.tacv2","root":"17","message":"18","kind":"new"})),
            Some(PluginEvent::ChatEvent {
                account: "o1.t1".into(),
                conversation: "19:general@thread.tacv2".into(),
                root: Some("17".into()),
                message: Some("18".into()),
                new: true,
                mine: false,
            })
        );
        assert_eq!(
            event(json!({"v":1,"type":"chat_event","account":"o1.t1",
                "conversation":"19:a_b@unq.gbl.spaces","kind":"updated"})),
            Some(PluginEvent::ChatEvent {
                account: "o1.t1".into(),
                conversation: "19:a_b@unq.gbl.spaces".into(),
                root: None,
                message: None,
                new: false,
                mine: false,
            })
        );
        for bad in [
            json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"19:a@b","kind":"deleted"}),
            json!({"v":1,"type":"chat_event","account":"bad","conversation":"19:a@b","kind":"new"}),
            json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"48:notes","kind":"new"}),
            json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"19:a/b@c","kind":"new"}),
            json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"19:a@b","root":"x","kind":"new"}),
            json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"19:a@b","message":"1;2","kind":"new"}),
        ] {
            assert_eq!(event(bad.clone()), None, "{bad}");
        }
        assert_eq!(
            event(json!({"v":1,"type":"chat_events_resync","account":"o1.t1"})),
            Some(PluginEvent::ChatEventsResync {
                account: "o1.t1".into()
            })
        );
        assert_eq!(
            event(json!({"v":1,"type":"chat_events_resync","account":"bad"})),
            None
        );
        // Without a kind the line does not parse at all.
        let no_kind = json!({"v":1,"type":"chat_event","account":"o1.t1","conversation":"19:a@b"});
        assert!(!matches!(
            PluginMessage::parse(&no_kind.to_string()),
            Some(PluginMessage::ChatEvent { .. })
        ));
    }

    #[test]
    fn typing_becomes_an_event_and_hostile_input_is_dropped() {
        let typing = |conversation: &str, sender: &str, state: &str| {
            event_of(json!({"v":1,"type":"typing","account":"o1.t1",
                "conversation":conversation,"sender":sender,"state":state}))
        };
        let chat = "19:a_b@unq.gbl.spaces";
        assert_eq!(
            typing(chat, "ab-12", "start"),
            Some(PluginEvent::Typing {
                account: "o1.t1".into(),
                conversation: chat.into(),
                sender: "ab-12".into(),
                start: true,
            })
        );
        assert!(matches!(
            typing(chat, "ab", "stop"),
            Some(PluginEvent::Typing { start: false, .. })
        ));
        for state in ["", "Start", "typing", "start "] {
            assert_eq!(typing(chat, "ab", state), None, "{state:?}");
        }
        for conversation in ["", "48:notes", "19:a b@c", "19:a@c/../x", "19:abc"] {
            assert_eq!(typing(conversation, "ab", "start"), None);
        }
        assert_eq!(typing(chat, "../x", "start"), None);
        let bad_account = event_of(json!({"v":1,"type":"typing","account":"x",
            "conversation":chat,"sender":"ab","state":"start"}));
        assert_eq!(bad_account, None);
        assert_eq!(
            PluginMessage::parse(r#"{"v":1,"type":"typing","account":5}"#),
            None
        );
    }

    #[test]
    fn option_status_becomes_an_event_with_plain_text() {
        assert_eq!(
            event_of(
                json!({"v":1,"type":"option_status","id":"find","state":"ok",
                "message":" Found\n2\u{202E} bulbs "})
            ),
            Some(PluginEvent::OptionStatus {
                id: "find".into(),
                state: StatusState::Ok,
                message: Some("Found 2 bulbs".into()),
            })
        );
        for (state, expected) in [
            ("error", StatusState::Error),
            ("working", StatusState::Working),
        ] {
            let event = event_of(json!({"v":1,"type":"option_status","id":"a","state":state}));
            assert_eq!(
                event,
                Some(PluginEvent::OptionStatus {
                    id: "a".into(),
                    state: expected,
                    message: None,
                })
            );
        }
        // A message that cleans to nothing, or isn't text, is just absent.
        let blank =
            event_of(json!({"v":1,"type":"option_status","id":"a","state":"ok","message":" "}));
        assert!(matches!(
            blank,
            Some(PluginEvent::OptionStatus { message: None, .. })
        ));
        let odd = event_of(json!({"v":1,"type":"option_status","id":"a","state":"ok","message":4}));
        assert!(matches!(
            odd,
            Some(PluginEvent::OptionStatus { message: None, .. })
        ));
        let long = event_of(
            json!({"v":1,"type":"option_status","id":"a","state":"ok","message":"x".repeat(300)}),
        );
        let Some(PluginEvent::OptionStatus {
            message: Some(message),
            ..
        }) = long
        else {
            panic!("status");
        };
        assert_eq!(message.chars().count(), 200);
    }

    #[test]
    fn option_status_with_an_unknown_state_or_bad_id_is_dropped() {
        for bad in ["done", "OK", "", "busy"] {
            let line = json!({"v":1,"type":"option_status","id":"a","state":bad}).to_string();
            assert_eq!(PluginMessage::parse(&line), None, "{bad}");
        }
        let numeric = json!({"v":1,"type":"option_status","id":"a","state":3}).to_string();
        assert_eq!(PluginMessage::parse(&numeric), None);
        let no_state = json!({"v":1,"type":"option_status","id":"a"}).to_string();
        assert_eq!(PluginMessage::parse(&no_state), None);
        for id in ["Bad Id", "", &"a".repeat(33), "a-b"] {
            let status = json!({"v":1,"type":"option_status","id":id,"state":"ok"});
            assert_eq!(event_of(status), None, "{id:?}");
        }
        let update = json!({"v":1,"type":"options_update","id":"Bad Id","choices":[]});
        assert_eq!(event_of(update), None);
    }

    #[test]
    fn options_update_cleans_choices_like_ready() {
        let update = event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":[
            {"value":"a","label":"Bulb\u{202E} A"},
            {"value":"b","label":"Bulb B"}
        ]}));
        assert_eq!(
            update,
            Some(PluginEvent::OptionsUpdate {
                id: "bulb".into(),
                choices: vec![
                    OptionChoice {
                        value: "a".into(),
                        label: "Bulb A".into()
                    },
                    OptionChoice {
                        value: "b".into(),
                        label: "Bulb B".into()
                    },
                ],
            })
        );
        // No bulbs found is a real answer.
        let none = event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":[]}));
        assert_eq!(
            none,
            Some(PluginEvent::OptionsUpdate {
                id: "bulb".into(),
                choices: vec![]
            })
        );
        let not_a_list = event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":"x"}));
        assert!(matches!(
            not_a_list,
            Some(PluginEvent::OptionsUpdate { ref choices, .. }) if choices.is_empty()
        ));
        let many: Vec<_> = (0..13)
            .map(|i| json!({"value":format!("v{i}"),"label":"L"}))
            .collect();
        assert_eq!(
            event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":many})),
            None
        );
        let dup = json!([{"value":"a","label":"A"},{"value":"a","label":"B"}]);
        assert_eq!(
            event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":dup})),
            None
        );
        let hidden = json!([{"value":"a\u{200B}","label":"A"}]);
        assert_eq!(
            event_of(json!({"v":1,"type":"options_update","id":"bulb","choices":hidden})),
            None
        );
    }
}
