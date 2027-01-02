//! What the composer frames inside the user's text: skills and quoted
//! selections.

use super::commands::Slash;
use super::Chat;

pub(super) const HEADER: &str = "# Agent Skills\n\n";
const SEPARATOR: &str = "\n\n---\n\n";
/// The path the Rune client gives a skill only OpenCode knows.
pub(super) const NATIVE: &str = "opencode-skill:";
/// Folders OpenCode reads skills from.
const FOLDERS: [&str; 5] = [
    "/.agents/skills/",
    "/.claude/skills/",
    "/.opencode/skills/",
    "/.opencode/skill/",
    "/opencode/skills/",
];
/// How the first quote starts: [`leading_quotes`].
pub(super) const QUOTE_START: &str = "Context 1";
const QUOTE: &str = " (selected from the conversation):";

/// The id OpenCode gives the skill in `path`: its folder's name, or the
/// file's own for a single file. `None` for a file OpenCode does not read.
pub(super) fn skill_id(path: &str) -> Option<String> {
    if let Some(id) = path.strip_prefix(NATIVE) {
        return Some(id.to_string()).filter(|id| !id.is_empty());
    }
    let path = path.replace('\\', "/");
    if !FOLDERS.iter().any(|folder| path.contains(folder)) {
        return None;
    }
    let mut parts = path.rsplit('/');
    let file = parts.next()?;
    let id = if file == "SKILL.md" {
        parts.next()?
    } else {
        file.strip_suffix(".md")?
    };
    Some(id.to_string()).filter(|id| !id.is_empty())
}

/// The skills and the user's words of a framed prompt.
fn framed(words: &str) -> Option<(Vec<(&str, &str)>, &str)> {
    let body = words.strip_prefix(HEADER)?;
    let (header, rest) = body.split_once(SEPARATOR).unwrap_or((body, ""));
    if header.contains("\n\n") {
        return None;
    }
    let skills = header
        .lines()
        .map(|line| {
            line.split_once(": ")
                .filter(|(n, p)| !n.is_empty() && !p.is_empty())
        })
        .collect::<Option<Vec<_>>>()?;
    (!skills.is_empty()).then_some((skills, rest.trim()))
}

/// The user's text taken apart.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Framed {
    /// What stays the user's message.
    pub shown: String,
    /// What goes to the model beside it.
    pub context: Vec<String>,
    /// The skill OpenCode loads itself.
    pub native: Option<String>,
}

/// What OpenCode makes of `words`.
pub(super) fn slash(chat: &Chat, words: &str) -> Option<Slash> {
    chat.slash(&serde_json::json!([{ "type": "text", "text": words }]))
}

/// Take skills and quotes out of the user's text where they stand in the
/// way of a command or a native skill. `None` leaves the text as it is.
pub(super) fn unframe(chat: &Chat, words: &str) -> Option<Framed> {
    let words = words.trim();
    let Some((skills, rest)) = framed(words) else {
        let (quotes, rest) = quotes(words)?;
        let command = matches!(slash(chat, &rest)?, Slash::Command(_) | Slash::Compact);
        return command.then(|| Framed {
            shown: rest,
            context: vec![quotes],
            native: None,
        });
    };
    let ids: Vec<Option<String>> = skills
        .iter()
        .map(|(_, path)| skill_id(path).filter(|id| chat.skills.contains(id)))
        .collect();
    let (quoted, bare) = match quotes(rest) {
        Some((quotes, bare)) => (Some(quotes), bare),
        None => (None, rest.to_string()),
    };
    let leads = slash(chat, &bare).is_some();
    let marked = skills.iter().any(|(_, path)| path.starts_with(NATIVE));
    if !leads && !marked && ids.iter().all(Option::is_none) {
        return None;
    }
    let native = if leads {
        None
    } else {
        ids.iter().position(Option::is_some)
    };
    let mut out = Framed::default();
    let mut unknown = Vec::new();
    for (at, ((name, path), id)) in skills.iter().zip(&ids).enumerate() {
        match (id, path.strip_prefix(NATIVE)) {
            (Some(_), _) if native == Some(at) => {}
            (Some(id), _) => out.context.push(further(id)),
            (None, Some(id)) => out.context.push(further(id)),
            (None, None) => unknown.push(format!("{name}: {path}")),
        }
    }
    if !unknown.is_empty() {
        out.context.push(format!("{HEADER}{}", unknown.join("\n")));
    }
    match native.and_then(|at| Some((at, ids[at].clone()?))) {
        Some((at, id)) => {
            let rest = without_marker(rest, skills[at].0);
            out.shown = format!("/{id} {rest}").trim_end().to_string();
            out.native = Some(id);
        }
        None if leads => {
            out.context.extend(quoted);
            out.shown = bare;
        }
        None if rest.is_empty() => {
            out.shown = skills
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" ");
        }
        None => out.shown = rest.to_string(),
    }
    Some(out)
}

/// `words` without the `(name)` the composer wrote for the skill, when that
/// opens or ends them.
fn without_marker(words: &str, name: &str) -> String {
    let marker = format!("({name})");
    if let Some(rest) = words.strip_prefix(&marker) {
        return rest.trim_start().to_string();
    }
    if let Some(rest) = words.strip_suffix(&marker) {
        return rest.trim_end().to_string();
    }
    words.to_string()
}

/// A skill that cannot lead the prompt. The skill tool checks whether the
/// agent may load it.
fn further(id: &str) -> String {
    format!(
        "The user asked you to use the skill `{id}` for this message. Load it with the skill tool."
    )
}

/// The quoted selections of a message and the message without them. The
/// composer writes the quotes first, or after a command it picked.
fn quotes(words: &str) -> Option<(String, String)> {
    if words.starts_with('/') {
        let (command, after) = words.split_once("\n\n")?;
        if command.split_whitespace().count() != 1 {
            return None;
        }
        let (quoted, rest) = leading_quotes(after)?;
        return Some((quoted, format!("{command} {rest}")));
    }
    leading_quotes(words).map(|(quoted, rest)| (quoted, rest.to_string()))
}

fn leading_quotes(words: &str) -> Option<(String, &str)> {
    let mut rest = words;
    let mut n = 1;
    let mut taken = 0;
    loop {
        let label = format!("Context {n}{QUOTE}\n");
        let Some(body) = rest.strip_prefix(&label) else {
            break;
        };
        let mut len = label.len();
        let mut lines = body;
        while lines.starts_with('>') {
            let line = lines.find('\n').map_or(lines.len(), |at| at + 1);
            len += line;
            lines = &lines[line..];
        }
        taken += len;
        rest = lines;
        let gap = rest.len() - rest.trim_start_matches('\n').len();
        taken += gap;
        rest = &rest[gap..];
        n += 1;
    }
    let rest = rest.trim();
    (n > 1 && !rest.is_empty()).then(|| (words[..taken].trim_end().to_string(), rest))
}
