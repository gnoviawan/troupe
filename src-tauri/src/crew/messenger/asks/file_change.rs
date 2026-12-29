//! A teammate wants to change a file: what of that leaves this computer. Its
//! name and how many lines, and never the old or the new text or the folder.

use serde_json::{Map, Value};
use troupe_crew_words::request_words::{Missing, Verb, Words as CardWords};

use super::Card;

/// What an AI and its apps call the file, the text that goes, the text that
/// comes and the whole change, in small letters and without signs between.
const FILE: [&str; 8] = [
    "absolutepath",
    "file",
    "filename",
    "filepath",
    "notebookpath",
    "path",
    "relativepath",
    "targetfile",
];
const OLD: [&str; 3] = ["oldstr", "oldstring", "oldtext"];
const NEW: [&str; 9] = [
    "codeedit",
    "content",
    "contents",
    "filecontent",
    "filetext",
    "newsource",
    "newstr",
    "newstring",
    "newtext",
];
const WHOLE: [&str; 4] = ["changes", "diff", "edits", "patch"];
/// The tools of an AI that change a file, whatever kind it says they are.
const TOOLS: [&str; 4] = ["Edit", "MultiEdit", "NotebookEdit", "Write"];
/// So many files are named.
const MOST_FILES: usize = 5;
/// Nobody reads more of a name, in characters.
const LONGEST_NAME: usize = 100;

/// One file and how many lines of it change. `None` when nobody can tell.
struct Changed {
    path: String,
    lines: Option<usize>,
    is_new: bool,
}

/// What is told instead of the words of the card when `card` is to change a
/// file. `None` for everything else, also for a command: that is told whole.
pub(super) fn told_of(card: &Card, name: &str, call: &Map<String, Value>) -> Option<CardWords> {
    let raw = call.get("rawInput").and_then(Value::as_object);
    let is_of_app = card
        .mcp_server
        .as_deref()
        .is_some_and(|app| !app.is_empty());
    let tool = card.tool_name.as_deref().unwrap_or_default();
    let mut files = in_content(call);
    let is_file_work =
        !is_of_app && (card.kind.as_deref() == Some("edit") || TOOLS.contains(&tool));
    let has_text = || {
        let sends = matches!(card.verb(), Verb::Send | Verb::Post | Verb::Pay);
        !sends && raw.is_some_and(holds_text_of_file)
    };
    if card.is_command() || (files.is_empty() && !is_file_work && !has_text()) {
        return None;
    }
    if files.is_empty() {
        files.extend(raw.and_then(in_arguments));
    }
    // How often the old text is there stands nowhere.
    let is_so = |all: &Value| all != &Value::Bool(false);
    if raw.is_some_and(|raw| field(raw, &["replaceall"]).is_some_and(is_so)) {
        files.iter_mut().for_each(|file| file.lines = None);
    }
    let is_new = tool == "Write" || (!files.is_empty() && files.iter().all(|file| file.is_new));
    let does = if is_new { "write" } else { "change" };
    let what = match files.len() {
        0 | 1 => "a file".to_string(),
        count => format!("{count} files"),
    };
    let more = files.len().saturating_sub(MOST_FILES);
    let named = files.iter().take(MOST_FILES).map(Changed::fact);
    let more = (more > 0).then(|| ("More files".to_string(), more.to_string()));
    Some(CardWords {
        title: format!("{name} wants to {does} {what}"),
        uses: card.uses().filter(|_| is_of_app),
        facts: named.chain(more).collect(),
        // Its text stays here.
        missing: Missing::Rest,
        hides: true,
        ..CardWords::default()
    })
}

impl Changed {
    fn new(path: &str, old: Option<&str>, new: Option<&str>) -> Self {
        Self {
            path: path.to_string(),
            lines: lines_changed(old, new),
            is_new: old.is_none(),
        }
    }

    fn fact(&self) -> (String, String) {
        let name = name_of(&self.path);
        let says = match self.lines {
            Some(1) => format!("{name}, 1 line"),
            Some(count) => format!("{name}, {count} lines"),
            None => name,
        };
        ("File".to_string(), says)
    }
}

/// The changes that an AI shows beside its call, each file once.
fn in_content(call: &Map<String, Value>) -> Vec<Changed> {
    let content = call.get("content").and_then(Value::as_array);
    let mut files: Vec<Changed> = Vec::new();
    for one in content.into_iter().flatten() {
        if one["type"] != "diff" {
            continue;
        }
        let path = one["path"].as_str().unwrap_or_default();
        let change = Changed::new(path, one["oldText"].as_str(), one["newText"].as_str());
        match files.iter_mut().find(|file| file.path == path) {
            Some(file) => {
                file.lines = file.lines.zip(change.lines).map(|(one, two)| one + two);
                file.is_new &= change.is_new;
            }
            None => files.push(change),
        }
    }
    files
}

/// The file that the arguments of a call name.
fn in_arguments(raw: &Map<String, Value>) -> Option<Changed> {
    let path = field(raw, &FILE)?.as_str()?;
    let text = |raw: &Map<String, Value>, names: &[&str]| {
        let text = field(raw, names).and_then(Value::as_str);
        text.map(str::to_string)
    };
    let (old, new) = (text(raw, &OLD), text(raw, &NEW));
    let mut changed = Changed::new(path, old.as_deref(), new.as_deref());
    if let Some(whole) = field(raw, &WHOLE) {
        changed.is_new = false;
        let of_edit = |edit: &Value| {
            let edit = edit.as_object()?;
            lines_changed(text(edit, &OLD).as_deref(), text(edit, &NEW).as_deref())
        };
        let edits = whole.as_array().map(Vec::as_slice);
        changed.lines = edits.and_then(|edits| edits.iter().map(of_edit).sum());
    }
    Some(changed)
}

/// Whether the text of a file stands in `raw`, whatever the call is.
fn holds_text_of_file(raw: &Map<String, Value>) -> bool {
    let has = |names: &[&str]| field(raw, names).is_some();
    has(&OLD) || has(&["diff", "patch"]) || (has(&FILE) && (has(&NEW) || has(&WHOLE)))
}

fn field<'a>(raw: &'a Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    let is_it = |key: &str| {
        let letters = key.chars().filter(|c| c.is_alphanumeric());
        let key = letters.collect::<String>().to_lowercase();
        names.contains(&key.as_str())
    };
    let mut fields = raw.iter().filter(|(_, value)| !value.is_null());
    fields.find(|(key, _)| is_it(key)).map(|(_, value)| value)
}

/// The last part of `path`.
fn name_of(path: &str) -> String {
    let mut parts = path.rsplit(['/', '\\']).map(str::trim);
    let name = parts.find(|part| !part.is_empty());
    let name = name.unwrap_or("a file without a name");
    name.chars().take(LONGEST_NAME).collect()
}

/// How many lines are different, without the same ones around them. `None`
/// when neither text is there.
fn lines_changed(old: Option<&str>, new: Option<&str>) -> Option<usize> {
    new.or(old)?;
    let lines = |text: Option<&str>| -> Vec<String> {
        let lines = text.unwrap_or_default().lines();
        lines.map(str::to_string).collect()
    };
    let (mut old, mut new) = (lines(old), lines(new));
    while !old.is_empty() && old.last() == new.last() {
        old.pop();
        new.pop();
    }
    let both = old.iter().zip(&new);
    let same = both.take_while(|(old, new)| old == new).count();
    Some(old.len().max(new.len()) - same)
}

#[cfg(test)]
#[path = "file_change_tests.rs"]
mod tests;
