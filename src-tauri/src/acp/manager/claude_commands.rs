//! Slash commands in a prompt of several blocks for Claude Agent ACP.
//!
//! Troupe puts the user's words first and adds file links, context and a crew
//! member's role after them. Claude Code runs a command only when the last
//! block of the message is that command, and the adapter serves its own
//! commands (`/plugin`, `/remote-control`, `/mcp`, `/usage`) only when the
//! command is the whole prompt. So the blocks that go to the agent are put in
//! that order here. The recorded prompt stays as the user sent it.

use std::time::Duration;

use agent_client_protocol::v1::schema::{ContentBlock, EmbeddedResourceResource, TextContent};
use parking_lot::Mutex;

use crate::acp::session::DriverState;

/// How long a command sent right after setup waits for the list of commands,
/// which the adapter sends just after it answered the setup.
const COMMANDS_WAIT: Duration = Duration::from_secs(2);

/// The commands the adapter serves itself, with the start of the description
/// it lists them with. A command of the user's own by that name has another.
const PLUGIN: (&str, &str) = ("plugin", "Manage Claude Code plugins");
const REMOTE_CONTROL: (&str, &str) = ("remote-control", "Continue this session from claude.ai");
const MCP: (&str, &str) = ("mcp", "Show the MCP servers and their status");
/// Other names the adapter takes for `/plugin`.
const PLUGIN_ALIASES: [&str; 2] = ["plugins", "marketplace"];

/// What became of a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arranged {
    Unchanged,
    /// The command went last.
    Moved,
    /// Only the command is left.
    Alone,
}

/// The name of the slash command `text` starts with.
fn command_name(text: &str) -> Option<&str> {
    let rest = text.trim_start().strip_prefix('/')?;
    let name = rest.split(char::is_whitespace).next()?;
    (!name.is_empty()).then_some(name)
}

/// The command a prompt of several blocks may start with.
fn leading_command(content: &[ContentBlock]) -> Option<(&str, &str)> {
    if content.len() < 2 {
        return None;
    }
    match content.first()? {
        ContentBlock::Text(text) => Some((command_name(&text.text)?, text.text.as_str())),
        _ => None,
    }
}

/// Whether the adapter serves `text` itself. `offered` gives the description
/// of a listed command.
fn served_by_adapter<'a>(
    name: &str,
    text: &str,
    offered: &impl Fn(&str) -> Option<&'a str>,
) -> bool {
    let serves = |(command, about): (&str, &str)| {
        offered(command).is_some_and(|listed| listed.starts_with(about))
    };
    let mut words = text.split_whitespace().skip(1);
    match name {
        "plugin" => serves(PLUGIN),
        alias if PLUGIN_ALIASES.contains(&alias) => offered(alias).is_none() && serves(PLUGIN),
        "remote-control" => serves(REMOTE_CONTROL),
        "usage" => offered(name).is_some() && words.next().is_none(),
        "mcp" => {
            serves(MCP)
                && words.next().is_none_or(|action| {
                    ["reconnect", "enable", "disable"]
                        .iter()
                        .any(|known| action.eq_ignore_ascii_case(known))
                })
        }
        _ => false,
    }
}

/// Put the blocks of a prompt in the order Claude runs its command in.
pub(super) fn arrange<'a>(
    content: &mut Vec<ContentBlock>,
    offered: impl Fn(&str) -> Option<&'a str>,
) -> Arranged {
    let Some((name, text)) = leading_command(content) else {
        return Arranged::Unchanged;
    };
    let alone = served_by_adapter(name, text, &offered);
    if !alone && offered(name).is_none() {
        return Arranged::Unchanged;
    }
    let ContentBlock::Text(mut command) = content.remove(0) else {
        return Arranged::Unchanged;
    };
    // Claude Code takes no command after white space.
    command.text = command.text.trim_start().to_string();
    if alone {
        content.clear();
        content.push(ContentBlock::Text(command));
        return Arranged::Alone;
    }
    command.text = mcp_command(&command.text).unwrap_or(command.text);
    let mut context = Vec::new();
    for block in content.iter_mut() {
        // The adapter puts the text of an embedded file after every other
        // block, so it is written out here as the adapter would.
        if let ContentBlock::Resource(embedded) = block {
            if let EmbeddedResourceResource::TextResourceContents(file) = &embedded.resource {
                let uri = &file.uri;
                context.push(text_block(format!(
                    "\n<context ref=\"{uri}\">\n{}\n</context>",
                    file.text
                )));
                *block = text_block(link(uri));
            }
        }
    }
    content.extend(context);
    content.push(ContentBlock::Text(command));
    Arranged::Moved
}

fn text_block(text: String) -> ContentBlock {
    ContentBlock::Text(TextContent::new(text))
}

/// The adapter's `formatUriAsLink`.
fn link(uri: &str) -> String {
    let name = if let Some(path) = uri.strip_prefix("file://") {
        path.rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(path)
    } else if uri.starts_with("zed://") {
        uri.rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(uri)
    } else {
        return uri.to_string();
    };
    format!("[@{name}]({uri})")
}

/// `/mcp:server:command args` as Claude Code names it. The adapter rewrites
/// only the first text block so.
fn mcp_command(text: &str) -> Option<String> {
    let (server, rest) = text.strip_prefix("/mcp:")?.split_once(':')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (command, args) = rest.split_at(end);
    if server.is_empty() || command.is_empty() {
        return None;
    }
    let args = args.trim_start();
    let gap = if args.is_empty() { "" } else { " " };
    Some(format!("/{server}:{command} (MCP){gap}{args}"))
}

/// [`arrange`] with the commands `session_id` offers. Changes nothing for
/// another agent.
pub(super) fn arrange_now(
    state: &mut DriverState,
    session_id: &str,
    content: &mut Vec<ContentBlock>,
) -> Arranged {
    let claude = state.claude();
    if !claude.is_claude() {
        return Arranged::Unchanged;
    }
    let before = content.len();
    let arranged = arrange(content, |name| claude.command(session_id, name));
    let chat = crate::logging::redact_session_id(session_id);
    match arranged {
        Arranged::Unchanged => {}
        Arranged::Moved => log::info!(
            "[acp] session {chat}: moved the slash command after {} other block(s) for Claude",
            before - 1
        ),
        Arranged::Alone => log::info!(
            "[acp] session {chat}: sent the slash command alone for Claude, without {} other block(s)",
            before - 1
        ),
    }
    arranged
}

/// Whether `content` is a command the adapter serves itself, which cannot
/// join a running turn.
pub(super) fn needs_own_turn(
    state: &mut DriverState,
    session_id: &str,
    content: &[ContentBlock],
) -> bool {
    let [ContentBlock::Text(text)] = content else {
        return false;
    };
    let claude = state.claude();
    command_name(&text.text).is_some_and(|name| {
        served_by_adapter(name, &text.text, &|name| claude.command(session_id, name))
    })
}

/// [`arrange_now`] for a prompt. One sent right after setup waits a moment
/// for the list of commands.
pub(super) async fn arrange_prompt(
    state: &Mutex<DriverState>,
    session_id: &str,
    content: &mut Vec<ContentBlock>,
) {
    if leading_command(content).is_none() {
        return;
    }
    let deadline = tokio::time::Instant::now() + COMMANDS_WAIT;
    loop {
        let Some(announced) = state.lock().claude().awaits_commands(session_id) else {
            break;
        };
        let notified = announced.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if state.lock().claude().awaits_commands(session_id).is_none() {
            break;
        }
        if tokio::time::timeout_at(deadline, notified).await.is_err() {
            log::warn!(
                "[acp] session {}: Claude listed no commands in {COMMANDS_WAIT:?}; the prompt goes as it is",
                crate::logging::redact_session_id(session_id)
            );
            state.lock().claude().stop_awaiting(session_id);
            break;
        }
    }
    arrange_now(&mut state.lock(), session_id, content);
}

#[cfg(test)]
#[path = "claude_commands_tests.rs"]
mod tests;
