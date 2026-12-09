# Chaat agent guide

Chaat is a small native client for Microsoft Teams: Rust, egui (glow), tokio,
Microsoft Graph. These rules are for coding agents and contributors. Follow
`CONTRIBUTING.md` for the checks.

## Product boundaries

- Keep Chaat a small native client. No browser engine (no Electron, Tauri or
  embedded web views) for the interface, no telemetry, no Chaat-operated
  backend that sees user data.
- **Official, documented Microsoft APIs only.** Microsoft Graph with
  delegated permissions, and Entra ID OAuth (authorization code + PKCE,
  device code as a fallback). Never call undocumented Teams endpoints
  (`*.teams.microsoft.com/api/...`, chatsvc, trouter), never reuse Microsoft's
  first-party client IDs, never present Chaat as Microsoft's client.
- **Plugins stay outside Chaat.** Chaat may launch external plugins the
  person installs and turns on (Settings › Plugins) and read their versioned
  JSON lines (`docs/plugins.md`). How a plugin gets its data lives only in the
  plugin's repository, never in Chaat; the rule above still binds Chaat itself. Chaat
  never ships, downloads or updates a plugin, and never passes it tokens,
  settings or messages. Only when a plugin declares the need in `ready.needs`
  and the person has approved it may Chaat send it each account's ID
  (`oid.tid`) and sign-in name
  (`accounts`), the busiest presence across accounts, availability and
  activity only, never the status message (`presence`), and one random
  channel name per account for a push plugin (`push`: channel names only, no
  account IDs). A push plugin sees only what the relay sees: subscription
  ids, `clientState` and resource paths, never tokens or message text.
  The one exception to "never messages" is the `messages` need, for the
  plugin that offers `agents` (exclusive: only the first enabled one that is
  running). Only when the person has approved that need may Chaat answer its
  reads and send it message events, and only for the chats and channels on
  the per-account allow list (`settings.agent_access`, closed by default,
  `agents::access`), filtered again in the backend. Reads come from the
  local cache only (`backend/agents.rs`): never a Graph request, fetch or
  `Freshness::claim`. Text only, no HTML or URLs, 60 000 bytes an answer.
  An agent's reply or reaction is a proposal held in memory
  (`agents::proposals`) that does nothing until the person clicks Send,
  Accept or Edit; Chaat never sends or reacts on a plugin's say-so, and
  proposing needs the account's propose switch plus read access. Never log
  message text. The `typing` need is narrower still: only for the first
  enabled, running plugin that offers `typing_indicators`, and only once the
  person approved the need, may Chaat send it typing signals: the account ID,
  the chat ID and start or stop, when the person types in that chat. Never
  text, drafts or anything else from the composer; at most one start every
  20 seconds per chat, plus a stop. Typing events from the plugin are
  untrusted and only show as a short-lived "is typing" hint for chats Chaat
  already has. The `receipts` need is as narrow: only for the first enabled,
  running plugin that offers `read_receipts`, and only once the person
  approved the need, may Chaat send it `open_chat`: the account ID and the
  ID of the open 1:1 or group chat (or none), when that changes. Never text,
  names, members or anything else. Read times from the plugin are untrusted,
  kept in memory only, never logged, and only show as ticks by the person's
  own messages in chats Chaat already has, while the plugin lists `receipts`
  for the account. The `chat_events` need sends the plugin nothing: only for
  the first enabled, running plugin that offers `chat_events`, and only once
  the person approved the need, may Chaat act on its `chat_event` lines
  (account ID, chat or channel thread ID, channel root post ID, message ID,
  new or updated, whether the signed-in person wrote it; never text,
  senders or names) and `chat_events_resync`
  (account ID only), and only for accounts the
  plugin lists `chat_events` for. Chaat fetches what a hint names through
  Graph like a push (`Trigger::Push`, the push budget, chats and channels
  Chaat already has), and while hints are live for an account it runs no
  Graph push for that account. Beyond that, Chaat
  sends a plugin only the values of that plugin's own options, with secret
  ones read from the credential store by the backend worker, never from
  settings files, and never logged. A plugin file that changed since the
  person added it does not run until they say so. Chaat treats every plugin line as
  untrusted: unknown messages are ignored, and beyond showing it (and
  raising the window), nothing happens until the person clicks.
- **Local LLM summaries.** Only when the person has set an LLM endpoint
  (Settings › AI) whose host is this computer (loopback names and
  addresses only, checked when saved and before each request) may Chaat
  send it message text, and only: the unread messages of one conversation
  or channel thread and up to 5 earlier ones, or summaries Chaat made
  earlier, as plain text (sender name, time, text; no HTML, URLs, images
  or attachments), at most 24 000 bytes a request, never for a
  conversation on the person's "Never summarize" list, on the person's
  click or automatically when they turned that on. Never a non-loopback
  endpoint. An optional key lives in the credential store and goes only
  to that endpoint, never with a Graph token. Requests, prompts and
  answers are never logged. Answers are text shown to the person; Chaat
  never sends, reacts or changes anything because of one. (`src/llm.rs`,
  `docs/llm.md`.)
- **Never poll Graph.** Microsoft's Teams API rules allow fetching when the
  person looks and at most one unattended refresh a day. Polling violates
  the Microsoft APIs Terms of Use. Every refresh of a cached list (chats,
  channels, messages, older pages) goes through `sync::Freshness::claim`
  with a `Trigger` caused by the person. On-demand lookups for what the
  person is looking at or typing (names, photos, presence of an open chat,
  inline images, people and message search, meeting lookups) and the
  person's own writes skip `claim`, but each must be deduplicated (an
  asked-set, a reuse window or a cache) and searches wait for typing to
  pause. Do not add timers that fetch data. Real-time work goes through Graph change notifications
  (`src/realtime.rs`, the `relay/` crate, `docs/realtime.md`), which trigger
  ordinary fetches with `Trigger::Push`. A push plugin's forwarded bodies take
  the same path and trigger the same `Trigger::Push` fetches, and so do a live
  updates plugin's `chat_event` hints (`app::chat_events`). Subscriptions
  carry no resource data, so the relay and a push plugin never see message
  content; keep it that way.
- **Least privilege.** Do not add a Graph scope to `auth::SIGN_IN_SCOPES`
  without a feature in the interface that needs it. Scopes that one feature
  needs, and every scope needing admin consent, are requested the first time
  the feature is used (`auth::OPTIONAL_SCOPES`, `App::ensure_scope`). Update
  `docs/permissions.md` and `docs/azure-app-registration.md` in the same
  change.
- Don't advertise a capability the API lacks. `docs/features.md` and
  `docs/microsoft-api-research.md` are the source of truth. Before promising
  a Teams feature, check it there. If the API gained a capability, update
  those pages in the same change.
- Calls run in Microsoft's own clients (Teams on the web by default), never
  in Chaat: Microsoft's licence covers call media only there. Chaat starts the
  browser from an argument list with Teams links only (`calling::browser`),
  and never shares tokens with Teams on the web (docs/calling.md).
- Don't use Microsoft or Teams logos or names in a way that implies
  endorsement. Chaat "works with Microsoft Teams".
- Don't broaden a task into adjacent features or a general refactor.

## Architecture

- `src/ui/` draws views and pushes `model::Action`s. `App::apply`
  (`src/app.rs`) runs them after the frame. Never mutate shared state from
  inside a view, beyond the view's own scratch fields (composer, filters).
- Network and disk work belongs to the backend runtime
  (`src/backend/worker.rs`), never the interface thread. The sides talk only
  through `backend::Command` and `backend::Event`. Each event wakes the window.
  Nothing should request continuous repaints.
- State that belongs to one signed-in person goes in `app::Account`, not
  `App`. `App` dereferences to the active account; events from background
  accounts are applied with that account swapped in and `App::hidden` set.
- Agents (`src/agents/`, `src/app/agents.rs`, `src/backend/agents.rs`,
  `src/plugin/agent.rs`): `agents` holds pure state (allow list, pending
  proposals, the plain message view), `plugin/agent.rs` parses untrusted
  plugin input, the backend answers reads from the cache, and `App` decides
  access, shows proposals and runs the person's clicks as ordinary `Action`s.
- Graph JSON stays in `src/graph/types.rs`. Translate it into `model` types
  in `src/graph/convert.rs`. Views never see Graph shapes.
- `graph::Graph` sends the access token only to its own origin. Never build
  requests that bypass it, and never fetch message-provided URLs on other
  hosts with credentials. Don't fetch them at all for images, since that
  leaks read receipts.
- Platform integrations go behind `cfg(target_os = …)` or fastframe crates.
  A change for one platform must keep the other two compiling.
- Settings files stay readable and backward compatible (`#[serde(default)]`,
  unknown fields ignored) and are written atomically
  (`paths::write_atomically`). Secrets go to `secrets.rs`, never to files.
- The interface is optimistic: what the person did shows at once (marked
  *Sending* where it matters), and the backend makes it true. A failed send
  stays visible with Retry; it never silently disappears.
- egui and winit come from the crmne forks shared with Spotifast and ZapFast
  (`[patch.crates-io]` in `Cargo.toml`). Move all their crates to a new
  revision together, matching fastframe's README.
- Prefer existing dependencies. Explain any new crate in `Cargo.toml` next
  to it.

## Privacy

- Never log message contents, names, email addresses, tokens, authorization
  codes, or URLs with query strings at levels that ship. Use
  `AuthStatus::log_label` and the fixed error texts in `auth::token` and
  `graph`.
- Graph error messages can quote request data; keep only the error code.
- Tests use fixtures and mock servers (`wiremock`); they never touch a real
  tenant or the OS credential store (`secrets::MemoryStore`).

## Interface

- Dense, calm, readable. Use the palette in `theme.rs`, the shared widgets in
  `ui/widgets.rs`, and the type scale (11, 12, 13, 14, 15, 18, 20, 24, 30
  points). Avoid new sizes; each one grows the glyph atlas.
- Four animations are allowed. The typing dots above the composer repaint
  about 3 times a second, only while a typing line is visible and the window
  is shown. The loader icon turns (`widgets::spinner`, 10 repaints a second)
  only while Chaat waits on the local model and the spinner is drawn. An inline image that arrives while in view fades in once over
  0.15 s (`rich::IMAGE_FADE`). A message jumped to (quote, pin, search)
  flashes for 2 s (`message::FLASH_HOLD`, `FLASH_FADE`). Nothing else
  animates.
- New icons are 24 px Lucide outlines in white (`assets/icons/`), listed in
  the `icons!` table in `theme.rs`. Prefer fastframe's shared Lucide icons.
- Check changes in both themes and at narrow and wide sizes, in
  `tests/ui_smoke.rs` (the sample data in `src/demo.rs` is for tests only).

## Definition of done

- Focused tests for changed behaviour: unit tests next to the code, Graph
  behaviour against `wiremock`, interface behaviour in `tests/ui_smoke.rs`
  (headless egui frames over the demo).
- `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all-targets` pass. Don't weaken a lint or delete a test to get
  there without saying why.
- Update README and `docs/` when behaviour, permissions, files or network
  access change.
- macOS builds installed for real accounts must reuse a persistent
  `CODESIGN_IDENTITY`. Never replace a signed-in installation with an ad-hoc
  CI artifact: its build-specific identity causes recurring Keychain prompts.
  Ad-hoc signing (`CODESIGN_IDENTITY=-`) is for offline demos only. See
  `docs/macos-keychain.md`.
- Report platform coverage honestly: say whether something was run, or only
  compiled.
- Never use em dashes in public replies or release notes.

## Branches

Work on `main` in small commits, each compiling and passing the checks. Keep
history linear: squash pull requests, no merge commits.
