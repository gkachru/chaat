# Plugin protocol fixtures

One JSON message per file, exactly as sent on the wire (one line). Chaat's
tests parse the messages it receives and check that the messages it sends
equal these (as JSON values; key order doesn't matter). A plugin can copy
these files into its own tests to check the same messages from its side.

Chaat to plugin: hello, accounts, forget, sign_in, options, presence, action, push_channels, my_typing (the person is typing in a chat), open_chat (the chat open for an account, or null), shutdown.
Plugin to Chaat: ready, ready_options (a ready with needs and options), ready_options_rich (a ready with every option kind, format, limit and `visible_when`), sign_in_required, signed_in, listening, listening_services (a listening with `services` and `unavailable`), incoming_call, error, option_status, options_update, push_ready (the receiver's public https address), push (one forwarded notification body on a channel), push_down (the receiver stopped), agent_query (a read request), agent_propose (a reply proposal), typing (someone started or stopped typing in a chat), ready_typing (a ready with the typing_indicators, read_receipts and chat_events capabilities and the typing, receipts and chat_events needs), chat_event (a chat or channel changed: ids only), chat_event_mine (the same, written by the signed-in person), chat_events_resync (the plugin's connection came back; changes may have been missed), receipts (members' read times in a chat), receipts_off (a chat shows no read receipts), listening_receipts (receipts unavailable while the person's Teams setting is off).

Not here yet: the agent messages Chaat sends (agent_result, agent_outcome and
agent_event). docs/plugins.md describes them and shows an example.
