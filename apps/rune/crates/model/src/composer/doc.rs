//! The composer's document: text and its pill types, and the sentinel-token display
//! string `lib/composer/doc-to-prompt.ts` makes of it (`docToDisplayText`). The display string
//! is what the transcript shows for a sent message and what the wire builder reads.

use serde::{Deserialize, Serialize};

use super::uri::encode_uri_component;

pub const SKILL_START: char = '\u{E000}';
pub const SKILL_END: char = '\u{E001}';
pub const PAD_START: char = '\u{E002}';
pub const PAD_END: char = '\u{E003}';
/// The fixed padding `docToDisplayText` writes after every skill token (`SKILL_PAD_DEFAULT`).
pub const PAD_CHAR: char = '\u{2007}';
pub const CMD_START: char = '\u{E004}';
pub const CMD_END: char = '\u{E005}';
pub const FILE_START: char = '\u{E006}';
pub const FILE_END: char = '\u{E007}';
pub const CONTEXT_START: char = '\u{E008}';
pub const CONTEXT_END: char = '\u{E009}';
pub const CONV_START: char = '\u{E00A}';
pub const CONV_END: char = '\u{E00B}';
pub const TOOL_START: char = '\u{E00C}';
pub const TOOL_END: char = '\u{E00D}';
pub const NOTE_START: char = '\u{E010}';
pub const NOTE_END: char = '\u{E011}';
/// Splits the two fields of a file, context or conversation token.
pub const SEP: char = '\u{001F}';

/// One inline pill. Its fields are the Tiptap node's attributes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Pill {
    /// A skill picked from the slash menu; `path` is its `SKILL.md`, empty when unknown.
    Skill { name: String, path: String },
    /// A slash command, sent as `/name` where it stands.
    Command { name: String },
    /// A file or folder from the mention menu (a folder's path ends in `/`).
    File { display: String, abs_path: String },
    /// Text selected in the transcript; `language` is set (maybe empty) only for code.
    Context { text: String, language: Option<String> },
    /// Another chat, by title and session id.
    Conversation { title: String, session_id: String },
    /// A Troupe tool (`browser`, `canvas`, `automations`, `orchestrate`).
    Tool { id: String },
    /// A thread note, by its display title and id (`termul-note`).
    Note { title: String, note_id: String },
    /// Layers on the project's Troupe Canvas (`canvasPill`): what the pill shows and the node
    /// ids as decimal text, in pick order.
    Canvas { label: String, ids: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Plain text; `\n` starts a paragraph.
    Text(String),
    Pill(Pill),
}

/// The composer's content in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub parts: Vec<Part>,
}

impl Pill {
    /// The pill's sentinel token in the display string.
    pub fn token(&self) -> String {
        match self {
            Pill::Skill { name, .. } => format!("{SKILL_START}{name}{SKILL_END}{PAD_START}{PAD_CHAR}{PAD_END}"),
            Pill::Command { name } => format!("{CMD_START}{name}{CMD_END}"),
            Pill::File { display, abs_path } => format!("{FILE_START}{display}{SEP}{abs_path}{FILE_END}"),
            Pill::Context { text, language } => {
                let head = language.as_ref().map(|l| format!("{l}{SEP}")).unwrap_or_default();
                format!("{CONTEXT_START}{head}{}{CONTEXT_END}", encode_uri_component(text))
            }
            Pill::Conversation { title, session_id } => conversation_token(title, session_id),
            Pill::Tool { id } => format!("{TOOL_START}{id}{TOOL_END}"),
            Pill::Note { title, note_id } => note_token(title, note_id),
            Pill::Canvas { label, ids } => crate::canvas_mention::token(&crate::canvas_mention::CanvasRef { label: label.clone(), ids: ids.clone() }),
        }
    }

    /// What the chip shows.
    pub fn label(&self) -> String {
        match self {
            Pill::Skill { name, .. } => name.clone(),
            Pill::Command { name } => format!("/{name}"),
            Pill::File { display, .. } => display.clone(),
            Pill::Context { text, .. } => context_preview(text, 40),
            Pill::Conversation { title, .. } => {
                let title = conversation_title_text(title);
                if title.is_empty() {
                    "Untitled chat".to_owned()
                } else {
                    title
                }
            }
            Pill::Tool { id } => super::wire::tool(id).map_or_else(|| id.clone(), |t| t.label.to_owned()),
            Pill::Note { title, .. } => title.clone(),
            Pill::Canvas { label, .. } => label.clone(),
        }
    }
}

impl Doc {
    /// `docToDisplayText`: text as typed, each pill as its token.
    pub fn display_text(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.clone(),
                Part::Pill(pill) => pill.token(),
            })
            .collect()
    }

    /// The pills in order.
    pub fn pills(&self) -> impl Iterator<Item = &Pill> {
        self.parts.iter().filter_map(|part| match part {
            Part::Pill(pill) => Some(pill),
            Part::Text(_) => None,
        })
    }

    pub fn is_blank(&self) -> bool {
        self.parts
            .iter()
            .all(|part| matches!(part, Part::Text(t) if t.chars().all(is_js_space)))
    }
}

/// JavaScript's `\s` and `String.prototype.trim` set.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// JavaScript's `trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn is_pill_control(c: char) -> bool {
    ('\u{E000}'..='\u{E011}').contains(&c) || c == SEP
}

/// `conversationTitleText`: no sentinels, whitespace runs as one space, trimmed.
pub fn conversation_title_text(title: &str) -> String {
    let clean: String = title.chars().filter(|c| !is_pill_control(*c)).collect();
    let mut out = String::with_capacity(clean.len());
    let mut space = false;
    for c in clean.chars() {
        if is_js_space(c) {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// `conversationToken`.
pub fn conversation_token(title: &str, session_id: &str) -> String {
    let title = conversation_title_text(title);
    let title = if title.is_empty() { "Untitled chat" } else { &title };
    let id: String = session_id.chars().filter(|c| !is_pill_control(*c)).collect();
    format!("{CONV_START}{title}{SEP}{id}{CONV_END}")
}

/// `noteLabelText`: one line, no sentinels, separators or brackets, capped at 40 chars.
pub fn note_label_text(label: &str) -> String {
    let clean: String = label
        .chars()
        .filter(|c| !is_pill_control(*c) && !matches!(c, '[' | ']'))
        .collect();
    let mut out = String::new();
    let mut space = false;
    for c in clean.chars() {
        if is_js_space(c) {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    let mut chars = out.chars();
    let capped: String = chars.by_ref().take(40).collect();
    if chars.next().is_some() {
        capped.chars().take(39).chain(std::iter::once('…')).collect()
    } else {
        capped
    }
}

/// `isNoteId`: letters, digits, underscore and hyphen, at most 64 chars.
pub fn is_note_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// `noteToken`: `\uE010<label>\u001F<noteId>\uE011`; the body never rides in the token.
pub fn note_token(title: &str, note_id: &str) -> String {
    let title = note_label_text(title);
    let title = if title.is_empty() { "Note" } else { &title };
    let id: String = note_id.chars().filter(|c| !is_pill_control(*c)).collect();
    format!("{NOTE_START}{title}{SEP}{id}{NOTE_END}")
}


/// `selectionContextPreview`: whitespace collapsed, cut to `max` characters with an ellipsis.
pub fn context_preview(text: &str, max: usize) -> String {
    let flat = text
        .split(is_js_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() > max {
        chars[..max.saturating_sub(1)].iter().chain(std::iter::once(&'…')).collect()
    } else {
        flat
    }
}

fn after(value: &str, from: usize, c: char) -> Option<usize> {
    value.get(from..)?.find(c).map(|i| i + from)
}

/// The pill a well-formed token at the start of `rest` makes, and the token's length (the
/// inverse of [`Pill::token`]; a skill's padding block is consumed with it). Malformed tokens
/// make none and read as text, as `parseSkillSegments` and its siblings treat them.
fn token_at(rest: &str) -> Option<(Pill, usize)> {
    let start = rest.chars().next()?;
    let (end_char, body_at) = match start {
        SKILL_START => (SKILL_END, SKILL_START.len_utf8()),
        CMD_START => (CMD_END, CMD_START.len_utf8()),
        FILE_START => (FILE_END, FILE_START.len_utf8()),
        CONTEXT_START => (CONTEXT_END, CONTEXT_START.len_utf8()),
        CONV_START => (CONV_END, CONV_START.len_utf8()),
        TOOL_START => (TOOL_END, TOOL_START.len_utf8()),
        NOTE_START => (NOTE_END, NOTE_START.len_utf8()),
        crate::canvas_mention::TOKEN_START => (crate::canvas_mention::TOKEN_END, crate::canvas_mention::TOKEN_START.len_utf8()),
        _ => return None,
    };
    let end = after(rest, body_at, end_char)?;
    let inner = &rest[body_at..end];
    let mut len = end + end_char.len_utf8();
    let pill = match start {
        SKILL_START if !inner.is_empty() => {
            if rest[len..].starts_with(PAD_START)
                && let Some(pad_end) = after(rest, len, PAD_END)
            {
                len = pad_end + PAD_END.len_utf8();
            }
            Pill::Skill {
                name: inner.to_owned(),
                path: String::new(),
            }
        }
        CMD_START if !inner.is_empty() => Pill::Command { name: inner.to_owned() },
        FILE_START => match inner.split_once(SEP) {
            Some((d, p)) if !d.is_empty() && !p.is_empty() => Pill::File {
                display: d.into(),
                abs_path: p.into(),
            },
            _ => return None,
        },
        CONTEXT_START => {
            let (language, payload) = match inner.split_once(SEP) {
                Some((l, p)) => (Some(l.to_owned()), p),
                None => (None, inner),
            };
            let text = super::uri::decode_uri_component(payload).filter(|t| !t.is_empty())?;
            Pill::Context { text, language }
        }
        CONV_START => match inner.split_once(SEP) {
            Some((t, id)) if !t.is_empty() && !id.is_empty() => Pill::Conversation {
                title: t.into(),
                session_id: id.into(),
            },
            _ => return None,
        },
        TOOL_START if super::wire::tool(inner).is_some() => Pill::Tool { id: inner.to_owned() },
        NOTE_START => match inner.rsplit_once(SEP) {
            Some((title, id)) if !title.is_empty() && is_note_id(id) => Pill::Note { title: title.into(), note_id: id.into() },
            _ => return None,
        },
        crate::canvas_mention::TOKEN_START => {
            let r = crate::canvas_mention::decode(inner)?;
            Pill::Canvas { label: r.label, ids: r.ids }
        }
        _ => return None,
    };
    Some((pill, len))
}

/// The document a display string holds: what a sent message's bubble shows as pills.
pub fn parse_display(value: &str) -> Doc {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while let Some(c) = value[i..].chars().next() {
        match token_at(&value[i..]) {
            Some((pill, len)) => {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(Part::Pill(pill));
                i += len;
            }
            None => {
                text.push(c);
                i += c.len_utf8();
            }
        }
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    Doc { parts }
}
