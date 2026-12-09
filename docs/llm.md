# Local language model (Settings › AI)

Status: settings only. Chaat can be pointed at a language model server and
tested, but it does not summarize anything yet; summaries are the next phase
([plan](plans/2026-12-09-catch-up.md)). Until then no message text is sent to
any model.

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
- **Never summarize:** a per-account list of chats and channels that are
  never summarized. Add one with Never summarize in the right-click menu of
  a chat or of a channel in the Teams tree; Remove it on this page or with
  Allow summaries.

## What is sent, and what is not logged

Today: nothing about messages. A model list request, and the test request
with a fixed one-word prompt. When summaries arrive, the rules in AGENTS.md
apply: plain text of the unread messages of one conversation, only on your
click or when you turned automatic summaries on, never for a conversation on
the Never summarize list.

Chaat never logs URLs beyond host and port, keys, prompts or answers.

## Permissions

None. This feature calls no Microsoft Graph endpoint and adds no scope
([permissions.md](permissions.md)).
