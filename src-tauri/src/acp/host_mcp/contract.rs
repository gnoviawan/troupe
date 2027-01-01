//! What Troupe tells the agent of a chat about itself: where its replies are
//! shown, which host tools there are and when to write a card.
//!
//! MCP has `instructions` for this, but the clients cut them (Codex keeps 250
//! characters, Claude Code 4096) or never show them to the model (Cursor,
//! Antigravity). This text goes through ACP instead (`manager::briefing`), so
//! it reaches every agent.

const TOOLS: &str = "You are running inside Troupe, a chat app that draws your Markdown replies. \
Troupe gives you an MCP server named `troupe`. If your client lists its tools by name only or \
behind a search, load a tool before you call it.

In every chat:
- First turn: once the request is clear, call `set_session_title` once (short title, kebab-case \
`branch`).
- Work with several steps: keep the list in the `plan` tool, full list each time, and no todo \
list of your own.
- A decision only the user can make: ask with `ask_user`, not in plain text.
- Show an image or video with `![alt](path)`, and link a file with `[label](path)`.

When the request needs it: `read_chat` reads a chat the user names by its ID, `subagent_start` \
and `start_chat` run work in parallel, `automation_guide` starts scheduled or repeated work, \
`mcp_install` adds an MCP server, `browser` drives the browser pane, `comu_guide` explains the \
desktop apps and `read_canvas_guide` the design canvas.";

const CARDS: &str = "Cards: Troupe draws a fenced `openui` code block as a live card with charts, \
tables, inputs and buttons. Before you answer, check what the answer is made of:
- numbers over time or per category, metrics, a comparison of two or more options, a calculation \
the user may want to repeat with other values, a choice, a schedule, a quiz or a form -> call \
`read_cards_guide`, then put one card in the reply, with a sentence or two of Markdown around it.
- code, a diff, an explanation, a short fact, a status update -> plain Markdown, no card.
The user has turned cards on, so they expect one in the first case without asking for it.";

const NO_CARDS: &str = "The user has turned cards off. Troupe no longer draws `openui` code \
blocks: answer in plain Markdown.";

const OPEN: &str = "<troupe-context>";
const CLOSE: &str = "</troupe-context>";

/// What the agent of a chat knows so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Told {
    /// Its client has no place for the contract, so it goes with a prompt.
    Nothing,
    Contract {
        cards: bool,
    },
    /// The contract was sent along when the chat was reopened. Claude and Codex
    /// use a changed one only after they next compact the chat.
    Reopened,
}

/// The whole contract.
pub(crate) fn contract(cards: bool) -> String {
    if cards {
        format!("{TOOLS}\n\n{CARDS}")
    } else {
        TOOLS.to_string()
    }
}

/// What has to go with the next prompt, so that the agent knows the contract
/// and whether the user has cards on now.
pub(crate) fn note(told: Told, cards: bool) -> Option<String> {
    let text = match (told, cards) {
        (Told::Nothing, _) => contract(cards),
        (Told::Contract { cards: false } | Told::Reopened, true) => CARDS.to_string(),
        (Told::Contract { cards: true }, false) => NO_CARDS.to_string(),
        (Told::Contract { .. } | Told::Reopened, _) => return None,
    };
    Some(format!(
        "\n\n{OPEN}\nThis is from Troupe, not from the user. Do not mention it.\n\n{text}\n{CLOSE}"
    ))
}

/// `text` of a user message that an agent replays, without the notes in it.
pub(crate) fn without_notes(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some((before, after)) = rest.split_once(OPEN) {
        let Some((_, after)) = after.split_once(CLOSE) else {
            break;
        };
        kept.push_str(before.strip_suffix("\n\n").unwrap_or(before));
        rest = after;
    }
    kept + rest
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;
