# Changelog

What changed in each Chaat release. The release workflow copies a
version's section into its GitHub release, so every version needs one
here before its tag is pushed ([releasing](docs/updates.md)).

## 0.11.3 (2026-12-11)

### Added

- The image viewer has a film strip. When you open an image in a chat
  with more than one, every image already loaded in that chat shows
  along the bottom, oldest first, with the current one outlined. Click
  a tile, press Left or Right, or use the arrows at the picture's
  edges to step through them.

## 0.11.2 (2026-12-11)

### Changed

- In Unread, a card you mark read (or answer with Reply) leaves the
  list at once instead of staying dimmed until you leave the section. U
  still brings back the last one.

### Fixed

- A meeting chat that another organization owns no longer shows a
  "refused access" error every time you open it. Microsoft Graph does
  not let Chaat read such chats, so Chaat now says so in one line under
  the header, with Open in Teams, and stops asking.
- Mark all read in Unread no longer leaves cards you had already marked
  read behind.
- The note at the bottom of the Unread list no longer touches the
  window's bottom edge.

## 0.11.1 (2026-12-10)

### Added

- Jira, incoming webhook and other Office 365 connector cards show as
  cards, with their title, details, facts and link buttons. They used to
  show as an "Attachment" file.

### Changed

- Cards from bots like Sentry look closer to Teams. Dates and times in
  card text show in your local time, columns keep the widths the card
  asks for, a small logo stays small, and buttons sit side by side.
  Buttons that only work in Teams (such as Resolve or Assign) are shown,
  and clicking one opens the message in Teams; a note under them says
  so.
- A card image opens in the browser when you click its placeholder.
  Images are still never downloaded.
- Headings in card text show as bold lines, and card links that carried
  escaped characters open the right address.

### Fixed

- Channel posts were slightly wider than the space for them.
- On Windows, the status dot on the taskbar button comes back when the
  window is reopened from the tray.
- On Linux, the plugin picker opens in /usr/lib/chaat/plugins, where the
  plugins' packages install.
- Summarize all in Unread no longer shows when there is nothing it can
  summarize.
- On macOS, the content under the window's drag area no longer sits 6
  points lower than on Windows and Linux.

## 0.11.0 (2026-12-09)

### Added

- An Unread section, first in the rail (⌘1), to catch up in one place.
  Each unread chat is a card with only the messages that make it unread,
  plus the message before them for context. Channels with new posts or
  replies (through a live updates plugin) get cards too, one thread at a
  time. The sidebar lists the cards with search, a Filter button (type,
  time, account, snoozed) and sorting, priority first: mentions, urgent,
  then 1:1, group, meeting and channels. Muted chats and channels come
  last.
- From a card: quick reactions, a one-line reply, Snooze (later today,
  tomorrow or next week), Mark read with Undo, Open, and Mark all read.
  Keys: J and K move, Space marks read, R replies, O opens, Z snoozes, U
  undoes, S summarizes. Alt Shift Down opens the next unread conversation
  from anywhere.
- Summaries from a language model on your computer. Settings > AI sets up
  Ollama, LM Studio or another OpenAI-compatible server, which must run on
  this computer: Chaat refuses any other address, so message text never
  leaves it. Summarize a long card, or turn on automatic summaries, and
  Summarize all builds one digest with what needs you first. The
  instructions sent to the model can be edited. Summaries stay in memory,
  are never logged, and never act on anything. A "Never summarize" list
  keeps chosen chats and channels out.
- Mute a channel on this computer, from its menu, like chats: no
  notifications except mentions, and no counts.
- Adaptive Card text shows the formatting Teams supports: bold, italic,
  lists and links.

### Changed

- The section shortcuts follow the rail: ⌘1 Unread, ⌘2 Chats, ⌘3 Teams,
  ⌘4 Calendar, ⌘5 Calls, ⌘6 Recordings, ⌘7 Files.
- The Files and Recordings sidebars put their filters behind one Filter
  button with a Sort menu, so they no longer wrap onto several rows.

## 0.10.1 (2026-12-09)

### Added

- The app icon shows what is waiting, as in Teams. On Windows the taskbar
  button has a red badge with the number of unread chats across all
  accounts, or a dot for your status when nothing is unread. On Ubuntu the
  dock icon shows the unread count. With "Keep running" on, the tray icon
  shows your status, and its tooltip both. Your status is as of Chaat's
  last update, so a change made elsewhere can show late.

## 0.10.0 (2026-12-09)

### Added

- Live updates through an optional plugin you install. When a plugin offers
  them and you approve it in Settings > Plugins, Chaat fetches a chat or
  channel as soon as the plugin says it changed, with no push relay or
  tunnel. The plugin passes on IDs only, never message text or names. While
  it is live for an account, Chaat runs no Graph push for that account.
- Channels with new posts or replies from other people show in bold with a
  dot, and their team and the Teams icon in the rail show a count. Opening
  the channel clears it. This needs a live updates plugin, and is kept only
  on this computer: Teams has no channel read state Chaat can use.

### Fixed

- A one-on-one chat with a bot is named after the bot instead of "Unknown
  user".
- A chat with someone who has since left the organization is named after
  them instead of "Unknown user".
- A card's buttons each take their own row, so long titles no longer
  squeeze the last button into a narrow column.

## 0.9.3 (2026-12-03)

### Fixed

- The buttons on the bar that appears when you point at a message work in
  every chat again. In some chats a click moved the messages a few pixels
  and the button missed it.
- Chaat no longer opens as a tiny window after it was closed while
  minimized. It also reopens maximized when you left it maximized.

## 0.9.2 (2026-12-02)

### Changed

- The bar that appears when you point at a message has an Edit button on
  your own messages, and four quick reactions instead of six. All six are
  still under Add a reaction.
- Pause notifications in the account menu opens a submenu of durations.
- With a typing indicators plugin, "X is typing" floats over the bottom of
  the history instead of taking a row of its own above the composer.

### Fixed

- Opening a chat shows it once, at its newest message, without a blank
  frame, a glide from older messages or messages shifting while it loads.
- Opening a chat at a message (from a quote, pin or search) goes straight
  there.
- The messages no longer jump when the pinned messages banner arrives, when
  the composer changes height, or when a code block with a long line gets
  its scroll bar.
- Cards, inline images and your own messages keep their size from the first
  frame they are drawn.

## 0.9.1 (2026-12-02)

### Changed

- Attachments show an icon and color for their type (PDF, document,
  spreadsheet, presentation, image, video, audio, archive, code), with the
  type under the file name.
- Jump to latest counts the new messages from others that arrived while
  you were scrolled up, and appears as soon as one does.
- Hovering a message time shows the full date.
- A message you jump to from a quote, pin or search stays highlighted long
  enough to see.

### Fixed

- Rows above the view that change height (an edit, an image arriving) no
  longer push the messages you are reading. Inline images fade in once
  when they are ready.
- With a read receipts plugin running, ticks that arrive later no longer
  move the messages.

## 0.9.0 (2026-12-01)

### Added

- Forwarded messages show "Forwarded", the original author and time, and
  the original text and images, instead of an empty bubble. The chat list
  and notifications use the forwarded text.

### Changed

- Messages missed while Chaat was closed, asleep or offline (sent more than
  10 minutes before Chaat learned of them) no longer raise one notification
  per chat. Mentions and urgent messages still notify; unread badges show
  the rest.

### Fixed

- Opening a chat lands on the newest message and stays there while newer
  messages load.

Cached messages are converted again once after updating, to pick up
forwards.

## 0.8.0 (2026-12-01)

### Added

- Read receipts through an optional plugin that offers `read_receipts`.
  Microsoft Graph has no read state for other people, so Chaat cannot show
  receipts on its own.
  - A tick right of each of your messages in 1:1 and group chats: one when
    sent, two once someone has read it, accent colored once everyone has.
    Hover for Sent, Seen, Seen by or Seen by everyone.
  - With the new `receipts` need approved, Chaat tells the plugin which 1:1
    or group chat is open: the account and chat ID only.
  - No ticks in meeting chats, channels, chats over 20 people, or while
    your own Teams read receipts are off. Settings > Plugins says so.
  - Read times are kept in memory only, never on disk or in logs.

## 0.7.0 (2026-12-01)

### Added

- Typing indicators through an optional plugin that offers
  `typing_indicators`. Microsoft Graph has no typing API.
  - "X is typing" above the composer, and "typing..." in the chat list
    preview.
  - A typer clears on their next message, or 22 seconds after the last
    signal.
  - Your own typing goes to the plugin only after you approve the new
    `typing` need: the chat ID and start or stop, never any text. Chats
    only, not channels.
  - Settings > Plugins shows which plugin provides typing, per account.

## 0.6.0 (2026-11-30)

### Added

- Pinned chats: Pin and Unpin in a chat's menu. Pinned chats lead the list
  under a Pinned heading, the rest under Recent, in each account and in
  Unified. Graph has no pinned-chats API, so pins are kept on this device
  only and do not sync with Teams.

### Changed

- The formatting hint under the composer is gone; the format bar covers it.

## 0.5.0 (2026-11-29)

### Added

- Files section (`⌘6`): files shared in chats and channels, newest first,
  with search, type filters, a chats or channels filter and sorting. Open a
  file in the browser, copy its link or go to its message. Built from the
  local cache: no new permission and no extra requests.
- Recordings: search by recording or meeting chat name, sort by date, name
  or meeting chat, and every account's recordings in Unified.

### Fixed

- File links with spaces now open in the browser chosen under "Open all
  links in" instead of the default browser.
- The setup file passphrase dialog fits its content.
- With Unified only, the logo is centered above the rule.

## 0.4.1 (2026-11-27)

First public release. Highlights:

- Several work or school accounts in one window, each with its own tile,
  plus a Unified view of chats, teams, calendar and calls across accounts.
- Chats and channels: history, send, quote replies, reactions, edit,
  delete, mentions, files, drafts and an outbox that survives a restart,
  a format bar, emoji, code blocks and tables, pinned messages and find in
  chat.
- Calendar with meeting reminders and Join, and meeting recording links.
  Calls and meetings run in Teams on the web beside Chaat.
- Local full-text search plus Microsoft Search, and a `⌘K` switcher.
- Notifications with quiet rules, mute and urgent repeats.
- Plugins: push updates, AI agents that propose replies you approve,
  presence lights and call alerts, each with the data you approve and
  nothing more.
- Signed updates for Windows and Linux, and a `.deb` for Ubuntu 22.04+ and
  Debian 12+. No macOS release yet.
