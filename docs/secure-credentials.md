# Secure credential input

The host MCP server exposes `secret_request`, `secret_exec`, and `secret_list`.
Agents supply a credential name and its purpose. The React and Rune clients show
a password card in the question dock with Save and Cancel. A name has 1-64
letters, digits, or underscores and does not start with a digit, so `$NAME` works
in a shell. A value has at least 4 characters and no NUL. The password goes
directly to `answer_secret` on the existing server transport. This request uses
`Replay::Never`; neither its payload nor a receipt enters the command ledger.
It never goes through the agent question responder or the chat store.

The host saves the value through the existing OS keychain helpers, under service
`com.termul.manager`, account `agent-secret:<project_id>:<NAME>`. Unassigned chats
use `global`. A separate keychain account `agent-secret-index:<scope>` contains
only the sorted names for `secret_list`. A locked or unavailable keychain is an
error. There is no file store. A successful tool call returns `stored NAME`;
Cancel returns `cancelled`. A failed save leaves the card open for another try.

Question request and cancellation events carry only the request ID, credential
name, description, and chat routing metadata. These are safe for session replay.
The answer route stores the value before sending a status to the parked tool.
No value is emitted as an event or sent to the MCP child. Logs contain operation
boundaries, credential counts, and exit codes, without passwords or commands.

`secret_exec` reads the requested values on the host and runs `sh -c` with those
environment variables. Use `$NAME` in commands. Missing values return
`secret_missing:NAME`. The default working directory is the chat directory;
`cwd` overrides it. The timeout defaults to 120 seconds and accepts 1-600.
The host drains both output pipes, retains at most 1 MB from each, masks the
retained output, and returns at most 30,000 characters plus the exit code.
Stdout precedes stderr in the combined result. Unix shell process groups are
killed when the shell exits, on timeout, or on cancellation, so a background
child does not delay the result.

Masking covers exact values, standard and URL-safe base64 (with and without
padding), URL percent encoding and form spaces, and lower/uppercase hex. Matching
runs against the original output so a replacement label is never processed again.

## Limits

This tool runs arbitrary commands. It is not a sandbox. A deliberately malicious
command can transmit a credential over the network, write it to a file, detach a
process, or return it through an unrecognized encoding or in separate pieces.
Masking prevents accidental disclosure through the returned output; it cannot
stop a command from using the environment it was given. Host administrators and
process inspection permissions remain part of the trust boundary.

Values exist transiently in UI and host memory and the command environment.
They are not guaranteed to be erased from every allocator or OS buffer.

There is no deletion UI in this change. Keychain entries persist across host
restarts. Visual parity capture is blocked because the scripted parity agent does
not issue credential requests; `chat.secret-input` records that limitation.
