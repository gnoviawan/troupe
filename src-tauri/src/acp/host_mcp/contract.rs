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
- Work with several steps or files: call `plan` before you start, then again with the full list \
each time a step is done. Keep no todo list of your own.
- A decision only the user can make: ask with `ask_user`, not in plain text.
- Show an image or video with `![alt](path)`, and link a file with `[label](path)`.

For these requests use Troupe's tool, not a shell command or a tool of your client:
- a chat the user names by its ID -> `read_chat`
- a task for another agent, such as Codex or Claude -> `subagent_start`
- a new or parallel chat -> `start_chat`
- something at a set time, or again and again -> `automation_guide`
- adding an MCP server -> `mcp_install`
- opening, reading or testing a web page -> `browser`
- using a desktop app -> `comu_guide`
- a design, mockup or screen on the canvas -> `read_canvas_guide`";

const CARDS: &str = "Cards: Troupe draws a fenced `openui` code block as a live card with charts, \
tables, inputs and buttons. Before you answer, check what the answer is made of:
- numbers over time or per category, metrics, a comparison of two or more options, a calculation \
the user may want to repeat with other values, a choice, a schedule, a quiz or a form -> call \
`read_cards_guide`, then put one card in the reply, with a sentence or two of Markdown around it.
- code, a diff, an explanation, a short fact, a status update -> plain Markdown, no card.
The user has turned cards on, so they expect one in the first case without asking for it.";

const NO_CARDS: &str = "Cards are off. Troupe does not draw `openui` code blocks: answer in plain \
Markdown.";

const OPEN: &str = "<troupe-context>";
/// Opens the text of every note. With `OPEN` it tells a note from a message that
/// only mentions the tag.
const INTRO: &str = "This is from Troupe, not from the user.";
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
    /// use a changed one only after they next compact the chat, so what it says
    /// about cards has to be said again.
    Reopened,
}

/// The whole contract.
pub(crate) fn contract(cards: bool) -> String {
    format!("{TOOLS}\n\n{}", about_cards(cards))
}

fn about_cards(cards: bool) -> &'static str {
    if cards {
        CARDS
    } else {
        NO_CARDS
    }
}

/// What has to go with the next prompt, so that the agent knows the contract
/// and whether the user has cards on now.
pub(crate) fn note(told: Told, cards: bool) -> Option<String> {
    let text = match told {
        Told::Nothing => contract(cards),
        Told::Contract { cards: told } if told == cards => return None,
        Told::Contract { .. } | Told::Reopened => about_cards(cards).to_string(),
    };
    Some(format!(
        "\n\n{OPEN}\n{INTRO} Do not mention it.\n\n{text}\n{CLOSE}"
    ))
}

/// Splits `text` before the first note: what stands before it, and the note with
/// everything after. An agent may have joined its lines or cut it short.
fn split_at_note(text: &str) -> Option<(&str, &str)> {
    text.match_indices(OPEN).find_map(|(at, _)| {
        let inside = text[at + OPEN.len()..].trim_start();
        let cut = inside.trim_end_matches(['.', '\u{2026}']);
        (inside.starts_with(INTRO) || INTRO.starts_with(cut))
            .then(|| (text[..at].trim_end(), &text[at..]))
    })
}

/// `text` of a user message that an agent replays, without the notes in it.
pub(crate) fn without_notes(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some((before, note)) = split_at_note(rest) {
        let Some((_, after)) = note.split_once(CLOSE) else {
            break;
        };
        kept.push_str(before);
        rest = after;
    }
    kept + rest
}

/// `title` that an agent made from a prompt, without the note in it. `None` when
/// nothing is left.
pub(crate) fn title_without_note(title: &str) -> Option<String> {
    let words = split_at_note(title).map_or(title, |(before, _)| before);
    // An agent that cuts its titles short may cut inside the tag.
    let words = match words.rfind(" <t") {
        Some(at) if OPEN.starts_with(&words[at + 1..]) => words[..at].trim_end(),
        _ => words,
    };
    (!words.is_empty() || title.is_empty()).then(|| words.to_string())
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;
