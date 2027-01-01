//! Thread notes (`lib/thread-notes/note-model.ts`): the per-chat record the React and Rune
//! clients share through `thread-notes/<session>`, plus note titles, source re-anchoring and
//! the retention cap. State and I/O stay in the app crate; this module is pure.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::js_trim;

pub const MAX_EXCERPT_CHARS: usize = 4_000;
pub const MAX_COMMENT_CHARS: usize = 20_000;
pub const MAX_NOTES_PER_CHAT: usize = 200;
const MIN_REANCHOR_CHARS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    Excerpt,
    #[default]
    Freeform,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteColor {
    Amber,
    Violet,
    Blue,
    Emerald,
    #[default]
    Neutral,
}

impl NoteColor {
    pub const EXCERPTS: [Self; 4] = [Self::Amber, Self::Violet, Self::Blue, Self::Emerald];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceOffset {
    pub start: u64,
    pub end: u64,
}

/// One persisted note (`ThreadNote`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadNote {
    pub id: String,
    pub chat_id: String,
    pub kind: NoteKind,
    pub color: NoteColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_code: bool,
    pub comment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_offset: Option<SourceOffset>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_gone: bool,
    pub created_at: f64,
    pub updated_at: f64,
}

impl ThreadNote {
    pub fn body(&self) -> &str {
        if self.kind == NoteKind::Excerpt {
            self.excerpt.as_deref().unwrap_or("")
        } else {
            &self.comment
        }
    }
}

/// JavaScript's `string.length`: UTF-16 code units.
pub fn js_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `clampText`: at most `max` UTF-16 units (React's limit), cut with an ellipsis, never
/// splitting a character.
pub fn clamp_text(text: &str, max: usize) -> String {
    if js_len(text) <= max {
        return text.to_owned();
    }
    let mut cut = String::new();
    let mut units = 0;
    for c in text.chars() {
        units += c.len_utf16();
        if units > max.saturating_sub(1) {
            break;
        }
        cut.push(c);
    }
    cut.push('…');
    cut
}

fn strip_marker(line: &str) -> &str {
    let mut rest = line.trim_start();
    for marker in ["-", "*", "+"] {
        if let Some(next) = rest.strip_prefix(marker).map(str::trim_start) {
            rest = next;
            break;
        }
    }
    for marker in ["[ ]", "[x]", "[X]", "[]"] {
        if let Some(next) = rest.strip_prefix(marker).map(str::trim_start) {
            rest = next;
            break;
        }
    }
    rest.trim()
}

/// `noteTitle`: first non-empty line, list and checkbox markers removed.
pub fn note_title(note: &ThreadNote) -> String {
    let source = if note.kind == NoteKind::Excerpt && note.excerpt.is_some() {
        note.excerpt.as_deref().unwrap_or("")
    } else if !note.comment.is_empty() {
        &note.comment
    } else {
        note.excerpt.as_deref().unwrap_or("")
    };
    source
        .split('\n')
        .map(strip_marker)
        .find(|line| !line.is_empty())
        .unwrap_or("Empty note")
        .to_owned()
}

/// `noteKindLabel`.
pub fn note_kind_label(note: &ThreadNote) -> &'static str {
    if note.kind == NoteKind::Freeform {
        "Note"
    } else if note.is_code {
        "Code excerpt"
    } else {
        "Excerpt"
    }
}

fn finite(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn parse_color(value: &Value) -> Option<NoteColor> {
    Some(match value.as_str()? {
        "amber" => NoteColor::Amber,
        "violet" => NoteColor::Violet,
        "blue" => NoteColor::Blue,
        "emerald" => NoteColor::Emerald,
        "neutral" => NoteColor::Neutral,
        _ => return None,
    })
}

fn parse_kind(value: &Value) -> Option<NoteKind> {
    Some(match value.as_str()? {
        "excerpt" => NoteKind::Excerpt,
        "freeform" => NoteKind::Freeform,
        _ => return None,
    })
}

fn parse_offset(value: Option<&Value>) -> Option<SourceOffset> {
    let v = value?;
    let start = v.get("start").and_then(Value::as_u64)?;
    let end = v.get("end").and_then(Value::as_u64)?;
    (end >= start).then_some(SourceOffset { start, end })
}

fn parse_note(raw: &Value, chat_id: &str) -> Option<ThreadNote> {
    let id = raw.get("id")?.as_str()?;
    if id.is_empty() || raw.get("chatId").and_then(Value::as_str) != Some(chat_id) {
        return None;
    }
    let kind = parse_kind(raw.get("kind")?)?;
    let color = parse_color(raw.get("color")?)?;
    let comment = raw.get("comment")?.as_str()?;
    let created_at = finite(raw.get("createdAt"))?;
    let updated_at = finite(raw.get("updatedAt"))?;
    let string = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut note = ThreadNote {
        id: id.to_owned(),
        chat_id: chat_id.to_owned(),
        kind,
        color,
        comment: clamp_text(comment, MAX_COMMENT_CHARS),
        created_at,
        updated_at,
        ..ThreadNote::default()
    };
    if kind == NoteKind::Excerpt {
        let excerpt = raw.get("excerpt")?.as_str()?;
        if js_trim(excerpt).is_empty() {
            return None;
        }
        note.excerpt = Some(clamp_text(excerpt, MAX_EXCERPT_CHARS));
        note.is_code = raw.get("isCode") == Some(&Value::Bool(true));
        note.source_message_id = string("sourceMessageId");
        note.source_role = string("sourceRole").filter(|r| r == "user" || r == "agent");
        note.source_author = string("sourceAuthor");
        note.source_offset = parse_offset(raw.get("sourceOffset"));
        note.source_gone = raw.get("sourceGone") == Some(&Value::Bool(true));
    }
    Some(note)
}

/// `retainNewestNotes`: keep panel order; evict oldest by creation time, ties from the bottom.
pub fn retain_newest(notes: &[ThreadNote], max: usize) -> Vec<ThreadNote> {
    if notes.len() <= max {
        return notes.to_vec();
    }
    let excess = notes.len() - max;
    let mut order: Vec<(usize, f64)> = notes.iter().enumerate().map(|(i, n)| (i, n.created_at)).collect();
    order.sort_by(|(ai, ac), (bi, bc)| ac.total_cmp(bc).then(bi.cmp(ai)));
    let evicted: std::collections::BTreeSet<usize> = order.into_iter().take(excess).map(|(i, _)| i).collect();
    notes.iter().enumerate().filter(|(i, _)| !evicted.contains(i)).map(|(_, n)| n.clone()).collect()
}

/// `sanitizeThreadNotes` of the persisted `{version: 1, notes}` object.
pub fn sanitize_notes(value: &Value, chat_id: &str) -> Vec<ThreadNote> {
    let Some(raw) = value.get("notes").and_then(Value::as_array) else { return Vec::new() };
    let mut seen = std::collections::BTreeSet::new();
    let notes: Vec<ThreadNote> = raw
        .iter()
        .filter_map(|entry| parse_note(entry, chat_id))
        .filter(|note| seen.insert(note.id.clone()))
        .collect();
    retain_newest(&notes, MAX_NOTES_PER_CHAT)
}

/// `nextExcerptColor`: after the newest excerpt's colour; freeform notes are always neutral.
pub fn next_excerpt_color(notes: &[ThreadNote]) -> NoteColor {
    let latest = notes
        .iter()
        .filter(|n| n.kind == NoteKind::Excerpt)
        .max_by(|a, b| a.created_at.total_cmp(&b.created_at));
    let Some(latest) = latest else { return NoteColor::EXCERPTS[0] };
    let at = NoteColor::EXCERPTS.iter().position(|c| *c == latest.color).unwrap_or(0);
    NoteColor::EXCERPTS[(at + 1) % NoteColor::EXCERPTS.len()]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteSource {
    Live { message_id: String },
    Unloaded,
    Gone,
    None,
}

fn match_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// `mergeStoredNotes`: `live` over the record as another window left it. `known` are the ids the
/// record held when this window last read or wrote it: one it holds beyond those was added
/// elsewhere and goes on top, one it lacks was deleted elsewhere. Of two texts the later edit wins.
#[must_use]
pub fn merge_stored(live: &[ThreadNote], stored: &[ThreadNote], known: &std::collections::BTreeSet<String>) -> Vec<ThreadNote> {
    let added = stored.iter().filter(|n| !known.contains(&n.id) && find_note(live, &n.id).is_none());
    let kept = live.iter().filter_map(|note| match find_note(stored, &note.id) {
        Some(theirs) if theirs.updated_at > note.updated_at => Some(theirs),
        None if known.contains(&note.id) => None,
        _ => Some(note),
    });
    added.chain(kept).cloned().collect()
}

/// `resolveNoteSource`: id first, then exact alphanumeric text match against loaded messages,
/// newest first. `history_complete` decides missing versus unloaded. `shown_in` is the chat the
/// messages are of: after an agent switch not always the note's own, and then only a copy made
/// from the note's chat can be its source.
pub fn resolve_source(
    note: &ThreadNote,
    messages: &[crate::acp::types::ChatMessage],
    history_complete: bool,
    shown_in: &str,
) -> NoteSource {
    use crate::acp::splice::SPLICE_PREFIX;
    use crate::acp::types::Role;
    let own = note.chat_id == shown_in;
    // The source was a copy itself: its id names one message in every later chat.
    let of_copy = note.source_message_id.as_ref().is_some_and(|id| id.starts_with(SPLICE_PREFIX));
    if note.kind != NoteKind::Excerpt || (note.source_message_id.is_none() && note.excerpt.is_none()) {
        return NoteSource::None;
    }
    if messages.is_empty() {
        return if note.source_gone { NoteSource::Gone } else { NoteSource::Unloaded };
    }
    if let Some(id) = &note.source_message_id {
        // An agent switch copies the message into the next chat under a spliced id.
        let spliced = |m: &&crate::acp::types::ChatMessage| crate::acp::splice::is_splice_of(&m.id, &note.chat_id, id);
        if let Some(m) = messages.iter().find(|m| (own || of_copy) && &m.id == id).or_else(|| messages.iter().find(spliced)) {
            return NoteSource::Live { message_id: m.id.clone() };
        }
    }
    let key = match_key(note.excerpt.as_deref().unwrap_or(""));
    if key.chars().count() >= MIN_REANCHOR_CHARS {
        let chat = format!("{SPLICE_PREFIX}{}:", note.chat_id);
        for message in messages.iter().rev() {
            let copy = message.id.contains(&chat) || (of_copy && message.id.starts_with(SPLICE_PREFIX));
            if message.role == Role::Thought || !(own || copy) {
                continue;
            }
            let role = match message.role {
                Role::User => "user",
                Role::Agent => "agent",
                Role::Thought => "thought",
            };
            if note.source_role.as_deref().is_some_and(|expected| expected != role) {
                continue;
            }
            let text: String = message
                .blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect();
            if match_key(&text).contains(&key) {
                return NoteSource::Live { message_id: message.id.clone() };
            }
        }
    }
    if note.source_gone || history_complete { NoteSource::Gone } else { NoteSource::Unloaded }
}

/// The colour each message's live excerpt note tints it with (`useThreadNoteHighlights`), by
/// message id. Resolved once per transcript so a row only looks its message up; the first
/// note on a message wins.
pub fn note_marks(
    notes: &[ThreadNote],
    messages: &[crate::acp::types::ChatMessage],
    history_complete: bool,
    shown_in: &str,
) -> std::collections::HashMap<String, NoteColor> {
    let mut marks = std::collections::HashMap::new();
    for note in notes.iter().filter(|n| n.excerpt.as_deref().is_some_and(|e| !e.is_empty())) {
        if let NoteSource::Live { message_id } = resolve_source(note, messages, history_complete, shown_in) {
            marks.entry(message_id).or_insert(note.color);
        }
    }
    marks
}

pub fn valid_comment(text: &str) -> bool {
    !js_trim(text).is_empty() && js_len(text) <= MAX_COMMENT_CHARS
}

pub fn find_note<'a>(notes: &'a [ThreadNote], id: &str) -> Option<&'a ThreadNote> {
    notes.iter().find(|n| n.id == id)
}

/// Dots closer than this (a fraction of the thread) count as one spot (`STACK_FRACTION`).
pub const RAIL_STACK_FRACTION: f32 = 0.01;

/// One minimap rail dot (`RailDot`): its note, message, place in the thread (0 top, 1
/// bottom) and how many dots above it share its spot.
#[derive(Clone, Debug, PartialEq)]
pub struct RailDot {
    pub note_id: String,
    pub message_id: String,
    pub fraction: f32,
    pub stack: usize,
}

/// `noteRailDots`: one dot per live excerpt note whose message is loaded, placed at its
/// message's index among `message_ids`, top to bottom, with colliding dots stacked. `live`
/// pairs each note with its resolved source message.
#[must_use]
pub fn rail_dots(message_ids: &[&str], live: &[(&ThreadNote, String)]) -> Vec<RailDot> {
    let total = message_ids.len().max(1) as f32;
    let mut placed: Vec<RailDot> = live
        .iter()
        .filter(|(note, _)| note.kind == NoteKind::Excerpt)
        .filter_map(|(note, message_id)| {
            let index = message_ids.iter().position(|id| *id == message_id)?;
            let fraction = ((index as f32 + 0.5) / total).clamp(0.0, 1.0);
            Some(RailDot { note_id: note.id.clone(), message_id: message_id.clone(), fraction, stack: 0 })
        })
        .collect();
    placed.sort_by(|a, b| a.fraction.total_cmp(&b.fraction));
    let mut anchor: Option<(String, f32)> = None;
    let mut stack = 0;
    for dot in &mut placed {
        let collides = anchor.as_ref().is_some_and(|(id, f)| *id == dot.message_id || dot.fraction - f < RAIL_STACK_FRACTION);
        if collides {
            stack += 1;
        } else {
            anchor = Some((dot.message_id.clone(), dot.fraction));
            stack = 0;
        }
        dot.stack = stack;
    }
    placed
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;
