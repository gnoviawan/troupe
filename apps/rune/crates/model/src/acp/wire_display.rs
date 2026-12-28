//! The display text of a persisted user prompt (`lib/skills-wire-reverse.ts`,
//! `wireBlocksToDisplay`).
//!
//! The composer sends WIRE text (`# Agent Skills` path framing, file markers, chat and note
//! labels, a tool's instruction text, quoted selections) and keeps DISPLAY text (the sentinel
//! tokens the bubble draws as chips) in the chat it sends from. The host stores the wire blocks,
//! so a resumed chat, a restored history and a prompt echoed from another client would show the
//! raw framing. This reads the framing back, exactly: anything that does not match
//! byte for byte passes through unchanged.

use serde_json::Value;
use unicode_general_category::{GeneralCategory as Gc, get_general_category};

use super::wire_labels::{
    Piece, canvas_pieces, chat_pieces, is_conversation_envelope, is_note_envelope, note_pieces,
    restore_conversation_labels, restore_note_labels, restore_tool_tokens,
};
use crate::composer::doc::{CMD_END, CMD_START, Pill, SKILL_END, SKILL_START, is_js_space};
use crate::composer::wire::{SkillSeg, skill_segments};

const SKILLS_HEADER: &str = "# Agent Skills";
const SEPARATOR: &str = "\n\n---\n\n";

/// `[\p{L}\p{N}\p{M}_.-]`: a skill name's characters.
fn is_name_char(c: char) -> bool {
    matches!(c, '_' | '.' | '-')
        || matches!(
            get_general_category(c),
            Gc::UppercaseLetter
                | Gc::LowercaseLetter
                | Gc::TitlecaseLetter
                | Gc::ModifierLetter
                | Gc::OtherLetter
                | Gc::NonspacingMark
                | Gc::SpacingMark
                | Gc::EnclosingMark
                | Gc::DecimalNumber
                | Gc::LetterNumber
                | Gc::OtherNumber
        )
}

fn skill_token(name: &str) -> String {
    format!("{SKILL_START}{name}{SKILL_END}")
}

fn command_token(name: &str) -> String {
    format!("{CMD_START}{name}{CMD_END}")
}

/// `parseHeaderLine`: a `name: path` line with a valid name and a non-empty path (the first
/// `": "` splits, so a Windows drive letter in the path survives).
fn header_entry(line: &str) -> Option<(&str, &str)> {
    let at = line.find(": ").filter(|at| *at > 0)?;
    let (name, path) = (&line[..at], &line[at + 2..]);
    (name.chars().all(is_name_char) && !path.is_empty()).then_some((name, path))
}

/// `^\/(\S+) ` where the skills header follows: the command and the prefix's length.
fn framed_command_prefix(text: &str) -> Option<(&str, usize)> {
    let rest = text.strip_prefix('/')?;
    let name_len = rest.find(is_js_space).unwrap_or(rest.len());
    let after_name = rest[name_len..].strip_prefix(' ')?;
    (name_len > 0 && after_name.starts_with(SKILLS_HEADER))
        .then(|| (&rest[..name_len], name_len + 2))
}

/// `(<name>)` markers of the user text whose name is framed become skill tokens; true when one
/// did.
fn skill_markers(user_text: &str, framed: &[&str]) -> (String, bool) {
    let mut out = String::new();
    let mut resolved = false;
    let mut i = 0;
    while let Some(found) = user_text[i..].find('(') {
        let open = i + found;
        let name_len = user_text[open + 1..]
            .find(|c| !is_name_char(c))
            .unwrap_or(user_text.len() - open - 1);
        let name = &user_text[open + 1..open + 1 + name_len];
        let close = open + 1 + name_len;
        if !name.is_empty() && user_text[close..].starts_with(')') && framed.contains(&name) {
            out.push_str(&user_text[i..open]);
            out.push_str(&skill_token(name));
            resolved = true;
            i = close + 1;
        } else {
            out.push_str(&user_text[i..=open]);
            i = open + 1;
        }
    }
    out.push_str(&user_text[i..]);
    (out, resolved)
}

/// The skills a prompt's framing names, each with the path its `SKILL.md` was framed with, in
/// first-seen order.
pub(crate) type SkillPaths = Vec<(String, String)>;

/// `framedSkillsToDisplay`: the display of a body that starts with the skills framing and the
/// skills it frames, or None when it is not exactly that framing.
fn framed_skills_to_display(body: &str) -> Option<(String, SkillPaths)> {
    let after_header = body.strip_prefix(SKILLS_HEADER)?;
    let header_and_body = after_header.strip_prefix("\n\n")?;
    let (header_lines, user_text) = match header_and_body.find(SEPARATOR) {
        None => {
            // A token-free send: the skills section is the whole wire.
            if header_and_body.contains("\n\n") {
                return None;
            }
            (header_and_body, None)
        }
        Some(at) => {
            let lines = &header_and_body[..at];
            // A framing header never holds a blank line.
            if lines.contains("\n\n") || lines.is_empty() {
                return None;
            }
            (lines, Some(&header_and_body[at + SEPARATOR.len()..]))
        }
    };
    let mut framed: Vec<&str> = Vec::new();
    let mut paths: SkillPaths = Vec::new();
    for line in header_lines.split('\n') {
        let (name, path) = header_entry(line)?;
        if !framed.contains(&name) {
            framed.push(name);
            paths.push((name.to_owned(), path.to_owned()));
        }
    }
    let display = match user_text {
        // A separator with nothing after it is a split-streaming prefix: keep the raw text.
        Some("") => None,
        // Chips for the framed skills, never `""`, which would blank the bubble.
        None => Some(
            framed
                .iter()
                .map(|name| skill_token(name))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        // No marker that resolves: not a completed framing, so verbatim.
        Some(user_text) => {
            let (display, resolved) = skill_markers(user_text, &framed);
            resolved.then_some(display)
        }
    }?;
    Some((display, paths))
}

/// `skillsWireTextToDisplay`, with the skills the framing carried.
fn skills_wire_text_to_display(wire: &str) -> (String, SkillPaths) {
    if !wire.contains(SKILLS_HEADER) {
        return (wire.to_owned(), Vec::new());
    }
    let text = wire.replace("\r\n", "\n");
    let command = framed_command_prefix(&text);
    let body = &text[command.map_or(0, |(_, len)| len)..];
    let Some((display, paths)) = framed_skills_to_display(body) else {
        return (wire.to_owned(), Vec::new());
    };
    let display = match command {
        None => display,
        Some((name, _)) if display.is_empty() => command_token(name),
        Some((name, _)) => format!("{} {display}", command_token(name)),
    };
    (display, paths)
}

// ----- Selection contexts ---------------------------------------------------------------------

const LABEL_SUFFIX: &str = " (selected from the conversation):";

fn context_label(n: usize) -> String {
    format!("Context {n}{LABEL_SUFFIX}")
}

/// `(\\*)\[Context (\d+)\]` over `text`, each match rewritten by `edit(slashes, digits)`.
fn replace_markers(text: &str, mut edit: impl FnMut(&str, &str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        let slashes = text[i..].bytes().take_while(|b| *b == b'\\').count();
        let after = i + slashes;
        let marker = text[after..].strip_prefix("[Context ").and_then(|rest| {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            (digits > 0 && rest[digits..].starts_with(']')).then_some(digits)
        });
        let Some(digits) = marker else {
            // No marker follows the run, so none of its tails starts one either: skip it whole
            // rather than rescanning it a character at a time.
            if slashes > 0 {
                out.push_str(&text[i..after]);
                i = after;
                continue;
            }
            let c = text[i..].chars().next().expect("i is inside the text");
            out.push(c);
            i += c.len_utf8();
            continue;
        };
        let start = after + "[Context ".len();
        let end = start + digits + 1;
        let replaced = edit(&text[i..after], &text[start..start + digits]);
        out.push_str(&replaced.unwrap_or_else(|| text[i..end].to_owned()));
        i = end;
    }
    out
}

/// `unescapeMarker`: a typed marker loses one escaping backslash.
fn unescape_marker(slashes: &str, digits: &str) -> Option<String> {
    (!slashes.is_empty()).then(|| format!("{}[Context {digits}]", &slashes[1..]))
}

/// One quoted block's context: a single fenced block is code, anything else prose. A `(name)`
/// the skill reverse turned into a skill token inside the quote reads as typed again.
fn decode_quoted_body(lines: &[&str]) -> crate::composer::wire::Context {
    let body = lines.join("\n");
    let mut context =
        crate::composer::wire::fenced_block(&body).unwrap_or(crate::composer::wire::Context {
            text: body,
            language: None,
        });
    context.text = skill_segments(&context.text)
        .into_iter()
        .map(|seg| match seg {
            SkillSeg::Skill(name) => format!("({name})"),
            SkillSeg::Text(text) => text,
        })
        .collect();
    context
}

fn context_token(context: crate::composer::wire::Context) -> String {
    Pill::Context {
        text: context.text,
        language: context.language,
    }
    .token()
}

/// `promptToDisplay`: the display string of a prompt that is exactly the quote blocks, then the
/// sentence with its `[Context N]` markers; None for anything else.
fn contexts_prompt_to_display(text: &str) -> Option<String> {
    let mut prefix = String::new();
    let mut rest = text;
    if let Some(command) = rest.strip_prefix('/') {
        let name_len = command.find(is_js_space).unwrap_or(command.len());
        let after = &command[name_len..];
        if name_len > 0
            && let Some(after) = after.strip_prefix("\n\n")
            && after.starts_with(&format!("{}\n", context_label(1)))
        {
            prefix = format!("{} ", command_token(&command[..name_len]));
            rest = after;
        }
    }
    let lines: Vec<&str> = rest.split('\n').collect();
    let mut contexts = Vec::new();
    let mut i = 0;
    while lines.get(i).copied() == Some(context_label(contexts.len() + 1).as_str()) {
        i += 1;
        let mut quoted: Vec<&str> = Vec::new();
        while let Some(line) = lines.get(i).filter(|l| **l == ">" || l.starts_with("> ")) {
            quoted.push(line.get(2..).unwrap_or(""));
            i += 1;
        }
        if quoted.is_empty() || lines.get(i).copied() != Some("") {
            return None;
        }
        i += 1;
        contexts.push(decode_quoted_body(&quoted));
    }
    if contexts.is_empty() {
        return None;
    }
    let sentence = lines[i.min(lines.len())..].join("\n");
    let mut next = 1.0;
    let mut valid = true;
    let display = replace_markers(&sentence, |slashes, digits| {
        if !slashes.is_empty() {
            return unescape_marker(slashes, digits);
        }
        let n: f64 = digits.parse().unwrap_or(f64::NAN);
        if n != next || next > contexts.len() as f64 {
            valid = false;
            return None;
        }
        next += 1.0;
        Some(context_token(contexts[n as usize - 1].clone()))
    });
    (valid && next == contexts.len() as f64 + 1.0).then(|| format!("{prefix}{display}"))
}

/// `selectionContextsToDisplay`: the exact inverse of the wire's quote blocks; text that only
/// carries the label gets the typed-marker escape undone.
fn selection_contexts_to_display(text: &str) -> String {
    if !text.contains(LABEL_SUFFIX) {
        return text.to_owned();
    }
    contexts_prompt_to_display(text).unwrap_or_else(|| {
        replace_markers(text, |slashes, digits| unescape_marker(slashes, digits))
    })
}

/// `wireTextToDisplay`: the display text of one wire text block. Selection quote blocks sit in
/// the user text after any skills framing, so they reverse last.
#[cfg(test)]
pub(crate) fn wire_text_to_display(wire: &str) -> String {
    wire_text_to_display_with_skills(wire).0
}

/// [`wire_text_to_display`] and the skills (name, `SKILL.md` path) its framing named.
fn wire_text_to_display_with_skills(wire: &str) -> (String, SkillPaths) {
    let (display, paths) = skills_wire_text_to_display(wire);
    (selection_contexts_to_display(&display), paths)
}

// ----- Files ----------------------------------------------------------------------------------

/// JavaScript's `decodeURI`: escapes decode except those of reserved characters, which stay as
/// written; None where JavaScript throws.
fn decode_uri(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
        let byte = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
        if byte < 0x80 && b";/?:@&=+$,#".contains(&byte) {
            out.extend_from_slice(&bytes[i..i + 3]);
        } else {
            out.push(byte);
        }
        i += 3;
    }
    String::from_utf8(out).ok()
}

/// `fileUrlToPath`: a `file://` URI as a path (`/C:/x` as `C:/x`); None when it does not decode.
fn file_url_to_path(uri: &str) -> Option<String> {
    let Some(rest) = uri.strip_prefix("file://") else {
        return Some(uri.to_owned());
    };
    let path = decode_uri(rest)?;
    let drive = path.as_bytes();
    let has_drive =
        drive.len() >= 3 && drive[0] == b'/' && drive[1].is_ascii_alphabetic() && drive[2] == b':';
    Some(if has_drive {
        path[1..].to_owned()
    } else {
        path
    })
}

/// `unambiguousFilePaths`: the `file://` resource links by name, in first-seen order, for the
/// names that point at exactly one path.
fn unambiguous_file_paths(blocks: &[Value]) -> Vec<(String, String)> {
    let mut by_name: Vec<(String, Vec<String>)> = Vec::new();
    for block in blocks {
        let name = block
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty());
        let uri = block
            .get("uri")
            .and_then(Value::as_str)
            .filter(|uri| uri.starts_with("file://"));
        let (true, Some(name), Some(uri)) = (
            block.get("type").and_then(Value::as_str) == Some("resource_link"),
            name,
            uri,
        ) else {
            continue;
        };
        let Some(path) = file_url_to_path(uri) else {
            continue;
        };
        match by_name.iter_mut().find(|(known, _)| known == name) {
            Some((_, paths)) if !paths.contains(&path) => paths.push(path),
            Some(_) => {}
            None => by_name.push((name.to_owned(), vec![path])),
        }
    }
    by_name
        .into_iter()
        .filter_map(|(name, mut paths)| (paths.len() == 1).then(|| (name, paths.remove(0))))
        .collect()
}

/// `restoreFileTokens`: each `(name)` of a linked file becomes its file pill.
fn restore_file_tokens(text: &str, paths: &[(String, String)]) -> String {
    if paths.is_empty() {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(found) = text[i..].find('(') {
        let open = i + found;
        let hit = paths.iter().find(|(name, _)| {
            text[open + 1..]
                .strip_prefix(name.as_str())
                .is_some_and(|rest| rest.starts_with(')'))
        });
        match hit {
            Some((name, path)) => {
                out.push_str(&text[i..open]);
                out.push_str(
                    &Pill::File {
                        display: name.clone(),
                        abs_path: path.clone(),
                    }
                    .token(),
                );
                i = open + name.len() + 2;
            }
            None => {
                out.push_str(&text[i..=open]);
                i = open + 1;
            }
        }
    }
    out.push_str(&text[i..]);
    out
}

/// `outsideNoteTokens`: `restore` over the text between note and canvas pills only. A note's or
/// canvas's label is the user's text, so a `(README.md)` inside it stays text and the pill stays
/// whole.
fn outside_label_tokens(text: &str, restore: impl Fn(&str) -> String) -> String {
    let outside_canvas = |text: &str| {
        if !text.contains(crate::canvas_mention::TOKEN_START) {
            return restore(text);
        }
        canvas_pieces(text)
            .into_iter()
            .map(|piece| match piece {
                Piece::Token(token) => token,
                Piece::Text(text) => restore(&text),
            })
            .collect()
    };
    if !text.contains(crate::composer::doc::NOTE_START) {
        return outside_canvas(text);
    }
    note_pieces(text)
        .into_iter()
        .map(|piece| match piece {
            Piece::Token(token) => token,
            Piece::Text(text) => outside_canvas(&text),
        })
        .collect()
}

/// The display text of one text block, and the skills its framing carried.
fn block_text_to_display(wire: &str, paths: &[(String, String)]) -> (String, SkillPaths) {
    let (shown, skills) = wire_text_to_display_with_skills(wire);
    let labelled = restore_conversation_labels(&shown);
    // File markers inside a chat title stay title text.
    let display = chat_pieces(&labelled)
        .into_iter()
        .map(|piece| match piece {
            Piece::Token(token) => token,
            Piece::Text(text) => {
                let restored = restore_note_labels(&crate::canvas_mention::restore_labels(&text));
                outside_label_tokens(&restored, |text| {
                    restore_file_tokens(&restore_tool_tokens(text), paths)
                })
            }
        })
        .collect();
    (display, skills)
}

fn is_envelope(block: &Value) -> bool {
    let Some(text) = block
        .get("text")
        .and_then(Value::as_str)
        .filter(|_| block.get("type").and_then(Value::as_str) == Some("text"))
    else {
        return false;
    };
    is_conversation_envelope(text)
        || crate::canvas_mention::is_envelope(text)
        || is_note_envelope(text)
}

/// `wireBlocksToDisplay`: the transcript envelopes of mentioned chats, canvas layers and notes
/// are dropped, and each text block's wire framing reads as the pills the sender's bubble
/// showed. Blocks of other types pass through (a `resource_link` stays an attachment).
#[cfg(test)]
pub(crate) fn wire_blocks_to_display(blocks: Vec<Value>) -> Vec<Value> {
    wire_blocks_to_display_with_skills(blocks).0
}

/// [`wire_blocks_to_display`] and the skills (name, `SKILL.md` path) the prompt's framing named,
/// which the display's skill chips do not carry: a Retry frames its wire with them again.
pub(crate) fn wire_blocks_to_display_with_skills(blocks: Vec<Value>) -> (Vec<Value>, SkillPaths) {
    let paths = unambiguous_file_paths(&blocks);
    let mut skills: SkillPaths = Vec::new();
    let display = blocks
        .into_iter()
        .filter(|block| !is_envelope(block))
        .map(|mut block| {
            let is_text = block.get("type").and_then(Value::as_str) == Some("text");
            let text = block
                .get("text")
                .and_then(Value::as_str)
                .filter(|_| is_text);
            if let Some((display, framed)) = text.map(|text| block_text_to_display(text, &paths)) {
                for (name, path) in framed {
                    if !skills.iter().any(|(known, _)| *known == name) {
                        skills.push((name, path));
                    }
                }
                if Some(display.as_str()) != block.get("text").and_then(Value::as_str) {
                    block["text"] = Value::String(display);
                }
            }
            block
        })
        .collect();
    (display, skills)
}

/// A display override (a handoff's or a send-now's blocks) as the host records it. The record
/// carries no mark that it is display text, and every reader reverses a recorded prompt as wire
/// text, which takes one backslash off a typed `[Context N]` beside the selection label. So the
/// typed marker gets the wire's escape here, and that one reversal gives back the user's text.
pub(crate) fn display_record_blocks(blocks: Vec<Value>) -> Vec<Value> {
    blocks
        .into_iter()
        .map(|mut block| {
            let is_text = block.get("type").and_then(Value::as_str) == Some("text");
            if let Some(text) = block
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| is_text && text.contains(LABEL_SUFFIX))
            {
                block["text"] = Value::String(crate::composer::wire::escape_markers(text));
            }
            block
        })
        .collect()
}

#[cfg(test)]
#[path = "wire_display_props_tests.rs"]
mod props_tests;
