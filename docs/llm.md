# Local language model (Settings › AI)

Chaat can summarize the unread messages of a conversation with a language
model that runs on this computer ([plan](plans/2026-12-09-catch-up.md)). It
needs a model set in Settings › AI; without one nothing is ever sent.

## Local only

Chaat only talks to a model on this computer. The base URL's host must be
`localhost`, a name ending in `.localhost`, an address in `127.0.0.0/8`, or
`::1` (written `[::1]`). A name must also resolve to loopback addresses only,
so a `localhost` that was mapped elsewhere is refused. The address must use
`http://` or `https://` and carry no user name, password, query or fragment.

Anything else (a cloud API, another computer on your network, `0.0.0.0`)
shows "Chaat only talks to a model on this computer" and is not saved. The
check runs when you save the address and before every request. Redirects are
not followed, a system proxy is not used, and the connection goes to the
addresses that were checked.

## Settings

- **Provider:** Ollama (`http://localhost:11434/v1`), LM Studio
  (`http://localhost:1234/v1`) or Custom. A preset fills in the address;
  only Custom lets you edit it.
- **API key** (optional, for a local server with authentication on): kept in
  the system credential store, never in a settings file, and sent only to
  the configured address as a bearer token. Settings shows "Saved" and
  Remove.
- **Model:** type it, or press Load models to list the server's models
  (`GET {base}/models`) and pick one.
- **Temperature** (default 0.2) and **Max answer length** (default 400
  tokens).
- **Test connection:** one tiny chat completion (`POST {base}/chat/completions`
  with `max_tokens` 1) with the chosen model, or the model list when no model
  is set. Results are short fixed texts (connection refused, HTTP status,
  model not found); the server's answer is never shown or logged.
- **Automatic summaries:** off by default and shown only once a model is set.
- **Summary instructions** and **Digest instructions** (shown once a model
  is set): the system text that tells the model what to write. Each box shows
  the default until you change it; the text is saved when the box loses focus,
  is capped at 4 000 characters, and Reset to default (enabled only for a
  customized text) stores nothing, so people who never edit a prompt get
  future improvements. Keep the `- title: sentence` lines in the digest
  instructions so each line links to its card. A change applies to new
  requests; summaries already made stay. What stays fixed: Chaat appends the
  messages after the instructions, the whole request is still capped at
  24 000 bytes (a long prompt leaves less room for messages), and the
  request goes only to the local model.
- **Never summarize:** a per-account list of chats and channels that are
  never summarized. Add one with Never summarize in the right-click menu of
  a chat or of a channel in the Teams tree; Remove it on this page or with
  Allow summaries.

## Summaries

- **Summarize** (icon button, key `S`) on an Unread card summarizes its unread
  messages. A chat is one summary; a channel is one summary per unread thread
  (its post plus the new replies), one line each. The answer shows in a
  "Summary · model" block above the messages, with a turning loader and
  "Summarizing…" while the model works. A failure shows a fixed text and
  Retry; the server's answer to an error is never shown.
- **Short conversations are not summarized.** When the unread text of a
  conversation or thread adds up to under 600 characters, the card already
  shows it whole: no button and no automatic request.
- **Stale:** a message newer than the ones a summary covers marks it "Older
  than the newest message", with Refresh. Summaries live in memory for the
  run and are not saved.
- **Automatic summaries** (Settings › AI, off by default): while the Unread
  section shows, the visible cards that have no summary yet get one, one
  request at a time. A failed or stale summary is not asked for again by
  itself.
- **Summarize all** (Unread header): summarizes every listed long card that
  lacks a current summary, then makes one more request that combines those
  summaries (and the plain text of short cards, with no request of their own)
  into a digest: "Needs you" first (mentions, questions to you, urgent),
  then the rest. The digest shows at the top of the list; a line that starts
  with a conversation's title selects its card. Dismiss closes it.
- **One request at a time.** Clicks and the automatic switch share one queue.

## What is sent, and what is not logged

A summary request is one `POST {base}/chat/completions` (not streamed) to the
local address, after the address was checked again. It carries a short fixed
instruction and, as plain text, the conversation's kind and title, up to five
earlier messages marked "Earlier (context)" and the unread messages, one per
line as `Name, HH:MM: text`. Links are replaced by `[link]`; a file shows as
`[file: name]`, a card as its title and first line, an image as `[image]`;
there is no HTML, URL, image or attachment content. A request is at most
24 000 bytes; when more is unread the oldest unread messages are left out and
the text says how many. The digest request carries the per-conversation
summaries, not the raw messages of a long conversation, with the same limit.

Only on your click, or when you turned Automatic summaries on, and never for
a chat or channel on the Never summarize list (checked again when a queued
request is sent). The messages come from the local cache; summaries make no
Microsoft Graph request. Answers are only shown: Chaat never acts on them.

Chaat never logs URLs beyond host and port, keys, prompts or answers, and
their `Debug` output shows nothing.

## Permissions

None. This feature calls no Microsoft Graph endpoint and adds no scope
([permissions.md](permissions.md)).
