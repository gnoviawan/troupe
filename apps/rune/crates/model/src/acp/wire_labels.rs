//! The wire framings a user prompt carries besides skills, reversed for display
//! (`lib/conversation-envelope.ts`, `lib/composer/note-tokens.ts`, `lib/composer/tool-tokens.ts`):
//! the transcript envelopes of mentioned chats and notes (dropped), the inline labels of
//! chats and notes (back to their pills), and a tool's instruction text (back to its pill).
//! Each reads the framing exactly and leaves anything that does not match verbatim.

use crate::composer::doc::{
    CONV_END, CONV_START, NOTE_END, NOTE_START, SEP, TOOL_END, TOOL_START, conversation_token,
    is_js_space, is_note_id, note_token,
};
use crate::composer::wire::TOOLS;

const CONVERSATION_CLOSE: &str = "\n</termul-conversation>";
const NOTE_CLOSE: &str = "\n</troupe-note>";

/// `parseConversationEnvelope(text) !== null`: `<termul-conversation id="…" title="…">`, a
/// line break, the transcript and the closing tag. An empty id or title is no envelope.
pub(super) fn is_conversation_envelope(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("<termul-conversation id=\"") else {
        return false;
    };
    let Some((id, rest)) = rest.split_once('"') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(" title=\"") else {
        return false;
    };
    let Some((title, rest)) = rest.split_once('"') else {
        return false;
    };
    rest.starts_with(">\n")
        && text.ends_with(CONVERSATION_CLOSE)
        && !id.is_empty()
        && !title.is_empty()
}

/// `isNoteEnvelope`.
pub(super) fn is_note_envelope(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("<troupe-note id=\"") else {
        return false;
    };
    let Some((id, rest)) = rest.split_once('"') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(" label=\"") else {
        return false;
    };
    let Some((_, rest)) = rest.split_once('"') else {
        return false;
    };
    is_note_id(id) && rest.starts_with(">\n") && text.ends_with(NOTE_CLOSE)
}

/// What a label restore reads: the label's opening, the suffix that ties it to one id, the gap
/// notes the wire may add after the title, how an id reads, and the token it becomes.
struct Labels<'a> {
    open: &'a str,
    suffix: &'a str,
    gaps: &'a [&'a str],
    /// The id at the start of the text after the suffix.
    id_of: fn(&str) -> Option<&str>,
    token: fn(&str, &str) -> String,
}

impl Labels<'_> {
    /// The label that starts at `start`: its title, id and end. The title is lazy, one line, and
    /// stops at a later opening, so typed text never swallows a real label.
    fn label_at<'t>(&self, text: &'t str, start: usize) -> Option<(&'t str, &'t str, usize)> {
        let body = start + self.open.len();
        let mut at = body;
        loop {
            let c = text[at..].chars().next()?;
            if c == '\n' || text[at..].starts_with(self.open) {
                return None;
            }
            at += c.len_utf8();
            if let Some((id, len)) = self.tail(&text[at..]) {
                return Some((&text[body..at], id, at + len));
            }
        }
    }

    /// The optional gap note, the suffix, the id and `])` at the start of `rest`: the id and the
    /// length of all of it.
    fn tail<'t>(&self, rest: &'t str) -> Option<(&'t str, usize)> {
        let after_gap = |after: &'t str, skipped: usize| {
            let after_suffix = after.strip_prefix(self.suffix)?;
            let id = (self.id_of)(after_suffix)?;
            after_suffix[id.len()..]
                .starts_with("])")
                .then(|| (id, skipped + self.suffix.len() + id.len() + 2))
        };
        self.gaps
            .iter()
            .find_map(|note| {
                rest.strip_prefix(note)
                    .and_then(|after| after_gap(after, note.len()))
            })
            .or_else(|| after_gap(rest, 0))
    }

    fn restore(&self, text: &str) -> String {
        let mut out = String::new();
        let mut i = 0;
        while let Some(found) = text[i..].find(self.open) {
            let start = i + found;
            match self.label_at(text, start) {
                Some((title, id, end)) => {
                    out.push_str(&text[i..start]);
                    out.push_str(&(self.token)(title, id));
                    i = end;
                }
                None => {
                    out.push_str(&text[i..=start]);
                    i = start + 1;
                }
            }
        }
        out.push_str(&text[i..]);
        out
    }
}

fn chat_id(rest: &str) -> Option<&str> {
    let end = rest
        .find(|c: char| c == ']' || is_js_space(c))
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// `restoreConversationLabels`: each `(conversation: <title>[, transcript <gap>] [termul-chat:<id>])`
/// becomes its chat pill. The id suffix ties a label to one session, so typed text and a
/// same-titled chat never match.
pub(super) fn restore_conversation_labels(text: &str) -> String {
    if !text.contains("[termul-chat:") {
        return text.to_owned();
    }
    Labels {
        open: "(conversation: ",
        suffix: " [termul-chat:",
        gaps: &[
            ", transcript unavailable",
            ", transcript omitted: context limit",
            ", transcript partial: earlier history unavailable",
        ],
        id_of: chat_id,
        token: |title, id| conversation_token(&unescape_opening(title, "conversation"), id),
    }
    .restore(text)
}

fn note_id(rest: &str) -> Option<&str> {
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
        .unwrap_or(rest.len());
    is_note_id(&rest[..end]).then(|| &rest[..end])
}

/// The inverse of the wire's escape: one backslash less before every `(<word>\+: `.
fn unescape_opening(label: &str, word: &str) -> String {
    let opening = format!("({word}\\");
    let mut out = String::new();
    let mut rest = label;
    while let Some(at) = rest.find(&opening) {
        let slash_at = at + opening.len() - 1;
        out.push_str(&rest[..slash_at]);
        let after = &rest[slash_at..];
        let slashes = after.chars().take_while(|c| *c == '\\').count();
        if after[slashes..].starts_with(": ") {
            out.push_str(&after[1..slashes]);
        } else {
            out.push_str(&after[..slashes]);
        }
        rest = &after[slashes..];
    }
    out.push_str(rest);
    out
}

/// `restoreNoteLabels`: each `(note: <label> [troupe-note:<id>])` becomes its note pill.
pub(super) fn restore_note_labels(text: &str) -> String {
    if !text.contains("[troupe-note:") {
        return text.to_owned();
    }
    Labels {
        open: "(note: ",
        suffix: " [troupe-note:",
        gaps: &[],
        id_of: note_id,
        token: |label, id| note_token(&unescape_opening(label, "note"), id),
    }
    .restore(text)
}

/// `restoreToolTokens`: each tool's instruction text, current or the 0.4.x host's, becomes its
/// pill again.
pub(super) fn restore_tool_tokens(text: &str) -> String {
    let mut text = text.to_owned();
    for tool in &TOOLS {
        let legacy = tool.wire.replace("troupe MCP server", "termul MCP server");
        for wire in [tool.wire, legacy.as_str()] {
            if text.contains(wire) {
                text = text.replace(wire, &format!("{TOOL_START}{}{TOOL_END}", tool.id));
            }
        }
    }
    text
}

/// A run of text or one well-formed token of a display string.
pub(super) enum Piece {
    Text(String),
    /// The token as `decode` rewrote it.
    Token(String),
}

/// `parseConversationSegments` and `parseNoteSegments` in one: the text runs and the tokens
/// `decode` accepts, each rewritten. A malformed token stays text; a start with no end ends the
/// walk and the rest is text.
fn pieces(
    value: &str,
    start: char,
    end: char,
    decode: impl Fn(&str) -> Option<String>,
) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while let Some(found) = value[i..].find(start) {
        let at = i + found;
        let inner_at = at + start.len_utf8();
        let Some(stop) = value[inner_at..].find(end) else {
            break;
        };
        let stop = inner_at + stop;
        text.push_str(&value[i..at]);
        match decode(&value[inner_at..stop]) {
            Some(token) => {
                if !text.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut text)));
                }
                out.push(Piece::Token(token));
            }
            None => text.push_str(&value[at..stop + end.len_utf8()]),
        }
        i = stop + end.len_utf8();
    }
    text.push_str(&value[i..]);
    if !text.is_empty() {
        out.push(Piece::Text(text));
    }
    out
}

/// A chat token's title and session id, both non-empty (the first separator splits them).
pub(super) fn chat_pieces(value: &str) -> Vec<Piece> {
    pieces(value, CONV_START, CONV_END, |inner| {
        let (title, id) = inner.split_once(SEP)?;
        (!title.is_empty() && !id.is_empty()).then(|| conversation_token(title, id))
    })
}

/// A note token's label and id (the last separator splits them).
pub(super) fn note_pieces(value: &str) -> Vec<Piece> {
    pieces(value, NOTE_START, NOTE_END, |inner| {
        let (label, id) = inner.rsplit_once(SEP)?;
        (!label.is_empty() && is_note_id(id)).then(|| note_token(label, id))
    })
}

/// A canvas token's pill: its label and node ids must decode; the token stays as written.
pub(super) fn canvas_pieces(value: &str) -> Vec<Piece> {
    use crate::canvas_mention::{TOKEN_END, TOKEN_START, decode};
    pieces(value, TOKEN_START, TOKEN_END, |inner| {
        decode(inner).map(|_| format!("{TOKEN_START}{inner}{TOKEN_END}"))
    })
}
