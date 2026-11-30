# Architecture

Chaat follows the architecture of [Spotifast](https://github.com/crmne/spotifast)
and [ZapFast](https://github.com/crmne/zapfast). It is one native process with
a window drawn by egui, a background runtime that does all I/O, and
one-directional data flow between them.

```
                         ┌─────────────────────────── interface thread ───────────────────────────┐
  input ──► egui frame ──► ui/* views ──(read)── App state ◄──(apply)── Action queue ◄──(push)── ui/*
                         │                         ▲                                                │
                         │                   Event │ (drained each frame)            Command │      │
                         └─────────────────────────┼─────────────────────────────────────────┼──────┘
                                                   │                                         ▼
                         ┌──────────────────────── backend thread (tokio) ─────────────────────────┐
                         │  worker loop ──► tasks: auth (PKCE, refresh) · Graph client · SQLite    │
                         │                         cache · sync policy · media downloads          │
                         └──────────────────────────────────────────────────────────────────────────┘
```

## Rules

1. **Views draw and emit actions.** `src/ui/` reads `App` and pushes
   `model::Action`s. `App::apply` runs them after the frame. A view may only
   change its own scratch state (the composer text, a filter), never shared
   state it is drawing from.
2. **The interface thread never waits.** Every network and disk operation
   runs on the backend's tokio runtime (`src/backend/worker.rs`). The two
   sides exchange `backend::Command` and `backend::Event` over channels. Each
   event wakes the window through `fastframe_shell::Waker`. Nothing repaints
   without input or an event, so an idle Chaat draws no frames.
3. **Optimistic and cached.** A sent message, a reaction or an edit appears
   at once, marked *Sending* where it matters. Graph's answer reconciles it.
   Every list opens from the SQLite cache before the network answers.
4. **No polling.** Every refresh of a cached list (chats, channels,
   messages, older pages) goes through `src/sync.rs`. On-demand lookups for
   what the person is looking at or typing (names, photos, presence, images,
   search) skip it, but each is deduplicated elsewhere by a cache, an
   asked-set or a reuse window. Every fetch answers something the person did,
   or a Graph change notification (see [realtime.md](realtime.md)).
5. **Platform code stays behind `cfg`.** Shared code compiles on macOS,
   Windows and Linux. Platform pieces come from fastframe crates or sit
   in `#[cfg(target_os = …)]` blocks.

`fastframe-titlebar` handles macOS header presses and traffic-light alignment.
On Windows and Linux it draws Chaat's own title bar by default, with minimize,
maximize and close in the header; "Use Chaat's own title bar" in Settings ›
General turns it off for the system's window frame. `ui/widgets.rs`
handles dragging and double-clicking the headers.

## Accounts

Each signed-in account is an `app::Account`: its own backend runtime, session,
chats, teams, drafts and push connection. `App` holds them all and
dereferences to the active one, so views and actions read `app.chats` and
work on whichever account is shown. Events from a background account are
applied with that account swapped in as the active one and `App::hidden`
set, which keeps their notifications and unread counts while drawing nothing.
Adding an account starts a new, empty slot; a sign-in that turns out to be an
account already open is retired.

## Modules

| Module | Role |
|---|---|
| `main.rs` | CLI, logging, single instance, tray, the eframe window and the window shell (`fastframe-shell`) |
| `app.rs` | `App` state, event handling, the action reducer, optimistic sends, message merging |
| `model.rs` | Chaat's own types (`Chat`, `Message`, `Team`, `Channel`, `Meeting`, `Presence`, `Action`, …) |
| `ui/` | Views: rail, chat list, teams tree, conversation (virtualized history, composer, threads), find in the open conversation (`find.rs`), calendar, calls, recordings (`recordings.rs`), shared files (`files.rs`), welcome/sign-in, settings (pages in place of the sidebar and content), overlays (⌘K switcher, new chat, dialogs), widgets, rich text |
| `html.rs` | Teams HTML → `RichText` (a tolerant tokenizer, no browser engine) and composer markdown → HTML |
| `cards.rs` | Adaptive Cards read for display only; never submits a card or fetches its images |
| `compose_format.rs` | Format bar and shortcut edits on the draft text (pure text and selection in, text and selection out) |
| `compose_style.rs` | Live styling of markdown in the composer; the markers stay in the text, dimmed |
| `emoji.rs` | Emoji search for the picker, `:shortcode:` and emoticon conversion while typing |
| `outbox.rs` | Drafts and unsent messages that survive a restart, and the rules for sending them again |
| `images.rs` | Local image sources, bounded thumbnail textures and short-lived originals; decoding on one worker, no URL fetches |
| `clipboard.rs` | Pasted images, kept in memory until sent as Graph hosted content |
| `time.rs` | Graph's ISO 8601 timestamps in, short local labels out |
| `backend.rs`, `backend/worker.rs` | The runtime thread, `Command`/`Event`, and the worker's tasks |
| `auth/` | Entra ID: PKCE authorize URL, loopback listener, token endpoint (code, refresh, device code), `Session` with refresh-token rotation |
| `secrets.rs` | Refresh tokens and the relay access key in the OS credential store (`keyring-core` with each platform's native store) |
| `settings.rs` | Process-wide settings as JSON in the config folder; unknown fields ignored, missing ones defaulted, no secrets |
| `paths.rs` | Where Chaat keeps its files (config, data and state folders) and atomic writes |
| `setup_file/` | The encrypted setup file: container format, Argon2id key derivation, EFF-wordlist passphrases, payload ([setup-file.md](setup-file.md)) |
| `graph/` | Graph client (token only to the Graph origin, 401 refresh, `Retry-After`), endpoints (`api.rs`; OneDrive uploads and sharing in `files.rs`; people, new chats and your own presence in `people.rs`; Out of office in `mailbox.rs`), JSON shapes (`types.rs`), translation (`convert.rs`) |
| `store.rs` | Per-account SQLite cache with FTS5 search |
| `sync.rs` | Fetch policy (no polling; dedupe repeated requests) |
| `calling/` | Calls in Teams on the web: finding Edge and Chrome and starting their app windows (`browser.rs`), docking geometry (`dock.rs`), the call session behind the call bar (`session.rs`), checks for call alerts from a plugin (`alerts.rs`); the app side is in `app/calls.rs` ([calling.md](calling.md)) |
| `plugin/` | External plugins: the host, the line protocol, capabilities and needs (`registry.rs`), and the agent protocol parser (`agent.rs`, untrusted input) ([plugins.md](plugins.md)) |
| `agents/` | Pure agent state: the per-account allow list (`access.rs`), pending reply and reaction proposals (`proposals.rs`), and the plain view of a message and its size fit (`view.rs`) |
| `app/agents.rs` | Chooses the one agents plugin, checks access, answers plugin lines, shows proposals and runs your clicks as ordinary `Action`s; sends new-message and user-sent events |
| `backend/agents.rs` | Answers agent reads from the SQLite cache on the blocking pool (8 at once, 60 000-byte answers); never calls Graph |
| `realtime.rs` | Push updates: relay WebSocket, Graph subscription lifecycle, notification parsing |
| `relay_protocol.rs` | Constants the app and the relay agree on; both crates compile this file |
| `relay/` (crate `chaat-relay`, binary `chaat-relay`) | The self-hostable relay: validation handshake, forwarding of Graph notifications, optional client access key |
| `account_look.rs` | Automatic account names (sign-in domain), the icon and color choices, and resolving an account's look from settings |
| `app/unified.rs` | The Unified view: merges each account's cached chats, channels and calendar entries, and routes actions to the right account |
| `theme.rs` | Palettes (fastframe-theme compatible), visuals, type scale, Lucide icon table; script fallback fonts loaded on demand (`theme/lazy_fonts.rs`) |
| `pacing.rs` | A frame-rate ceiling for native render loops whose OpenGL swap does not block for vsync; never schedules a frame |
| `platform.rs` | App icon rasterization, tray item, single-instance slot |
| `touchpad.rs` | Windows precision touchpads: turns their fractional wheel lines into touch scrolling, glides on after the fingers lift, and uses the late momentum message Windows sends ~350 ms later (it made the view stop, then jump) to end the glide where the system would and to calibrate later glides, and holds pointer movement back from egui until the glide ends so it stays on the list it started on |
| `notify.rs`, `notify/` | Desktop notifications, shown from a short-lived thread; which messages notify and their text (`rules.rs`); pause, urgent repeats and the seen set (`schedule.rs`) |
| `updates.rs` | App updates through fastframe-update; never uses Graph credentials |
| `notices.rs` | The license notices embedded in the binary, printed by `chaat --licenses` |
| `demo.rs` | Offline sample data for the interface tests (not reachable from the app) |

## Data on disk

| What | Where |
|---|---|
| Settings (no secrets) | config folder, `settings.json` |
| Cache: chats, messages, teams, channels, meetings, photos | data folder, `accounts/<account>/chaat.db` (0600) |
| Drafts and messages not yet confirmed as sent (text is never logged) | `accounts/<account>/chaat.db`, tables `drafts` and `outbox` |
| Account record (name, granted scopes; no tokens) | `accounts/<account>/account.json` |
| Push subscriptions this installation made and has not deleted yet (ids only) | `accounts/<account>/push-subscriptions.json` |
| People Graph refused to follow for presence, for a week (user ids and times) | `accounts/<account>/presence-refused.json` |
| Signed-in accounts, in order | `settings.json`, `accounts` |
| Pinned chats (chat ids, one set for every account; never sent anywhere) | `settings.json`, `pinned_chats` |
| What agents may read and propose, per account (`chats` and `channels`: none, selected keys or all; `propose`); closed when absent. Pending proposals are not stored | `settings.json`, `agent_access` |
| Refresh token | OS credential store, service `app.chaat.Chaat` (on Windows, split across entries when longer than one holds) |
| Push relay access key (shared by all accounts; kept on sign-out) | OS credential store, `relay-key`; `settings.json` records only `relay_key_set` |
| Logs (no message contents, tokens or URLs with queries) | state folder, `chaat.log` (the previous run in `chaat.log.1`), `panic.log` |

Signing out deletes that account's refresh token and folder.

## Agents data flow

```
agent ─► plugin ─ agent_query ─► App::on_agent_query ─(plugin approved, account known)─► AccountCommand::AgentRead
                                                                                             │ cache only
plugin ◄─ agent_result ◄─ Event ◄───────── backend/agents.rs (filters by allow list again) ◄─┘
plugin ─ agent_propose ─► App (allow list, propose switch) ─► Proposals (memory) ─► card / pill
you click Send, Edit, Discard, Accept ─► Action ─► ordinary send or React ─► agent_outcome ─► plugin
```

Events (`new_message`, `user_sent`) go out from `App` only for allowed
conversations. A plugin never sees a Graph shape, a token or a URL.

## Rendering and performance

- **Shared text fields.** `ui::widgets::text_field` applies input padding and
  the same font to placeholder and entered text, so empty and filled search
  fields keep the same height. Settings and sign-in reuse it for their fields.
- **glow** (OpenGL) renderer, the same as Spotifast and ZapFast. It keeps the
  binary small.
- The egui and winit forks shared by the crmne apps carry fixes that matter
  for an idle client, most importantly egui's busy-loop fix.
- **Virtualized lists.** The chat list uses fixed-height rows
  (`ScrollArea::show_rows`). The message history keeps a height per message,
  uses a prefix-sum index to find rows within two viewports of the screen,
  and estimates the rest. Unchanged frames avoid scanning the full history.
  RAM retains at most 12 conversations and 2,000 inactive messages and replies,
  except conversations with unsent messages or replies. The active history
  stays intact; evicted histories reopen from SQLite. Drafts stay separate.
- **One galley per paragraph.** Message text is laid out once per frame as
  selectable labels. Links are found from the galley's character positions,
  with no per-word widgets.
- **Lazy media.** Avatars and inline images are fetched only when drawn on
  screen, a few at a time. Photos are cached for a week. Encoded Graph images
  have a 128 MiB disk cache per account, so RAM eviction does not force a
  download. One worker decodes local image bytes. Encoded sources and inactive
  thumbnail textures each have a 16 MiB RAM budget; visible thumbnails can
  exceed that budget. Full-resolution textures live only while previewed.
  CPU pixels are released after upload. Draft and pending-send PNGs remain
  available independently of the image cache.
- **Event-driven rendering.** Loading indicators are static. Native frames
  have a ceiling at the display refresh rate even when OpenGL vsync does not
  block. The ceiling never schedules a repaint.
- **Script fonts on demand.** The normal platform font loads at startup.
  Visible text missing a glyph triggers a worker to load the existing script
  fallbacks, then wakes the window and invalidates history height estimates.

App-wide update work uses a separate backend handle, so downloads survive account switching and sign-out. `updates.rs` configures fastframe-update and its pinned publisher key. All checks, downloads, helper handoffs and startup receipts run off the UI thread. `clipboard.rs` reads and PNG-encodes images on a blocking backend task only after a composer paste action; the image bytes stay in the draft and pending-send record until Graph accepts the message.
