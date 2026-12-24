//! What a check of one of a member's apps reads: which app and tool, with what, and where in the
//! answer its items are. The host's lists of what can be checked, and what a tool answers now.
//! Nothing here knows what the check is for.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::automations::tool_arguments::{ArgumentField, ArgumentKind, argument_error, argument_fields};
pub use crate::automations::NamedTemplate;

/// The host suggests no key in a list longer than this: it can't keep track of one.
pub const MAX_LISTED: usize = 200;

/// The roots of the host's paths: `{{result.messages}}`, `{{item.id}}`.
pub const RESULT: &str = "result";
pub const ITEM: &str = "item";

/// One check of an app, as the host stores it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AppSource {
    pub server_id: String,
    pub tool: String,
    #[serde(default)]
    pub arguments: Vec<NamedTemplate>,
    /// Where the list is in the answer.
    #[serde(default)]
    pub items: String,
    /// What tells its items apart.
    #[serde(default)]
    pub key: String,
    /// When an item arrived.
    #[serde(default)]
    pub time: Option<String>,
}

impl AppSource {
    /// The source in a stored JSON object, which may hold more than a source.
    #[must_use]
    pub fn parse(stored: &Value) -> Option<AppSource> {
        serde_json::from_value(stored.clone()).ok()
    }

    /// Put the source in `stored`, and leave everything else in it alone.
    pub fn write(&self, stored: &mut Map<String, Value>) {
        for (name, value) in [
            ("server_id", json!(self.server_id)),
            ("tool", json!(self.tool)),
            ("arguments", json!(self.arguments)),
            ("items", json!(self.items)),
            ("key", json!(self.key)),
        ] {
            stored.insert(name.to_owned(), value);
        }
        match &self.time {
            Some(time) => stored.insert("time".to_owned(), json!(time)),
            None => stored.shift_remove("time"),
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppStatus {
    Ready,
    SignInNeeded,
    /// It did not answer, or says something this client does not know.
    #[serde(other)]
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckableApp {
    pub server_id: String,
    pub name: String,
    pub status: AppStatus,
    #[serde(default)]
    pub tools: Vec<CheckableTool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckableTool {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// None when the host left it out for its size.
    #[serde(default)]
    pub input_schema: Option<Value>,
}

/// What a tool wants to be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Details {
    Fields(Vec<ArgumentField>),
    /// It says it takes nothing.
    Nothing,
    /// It does not say: names and values, typed by hand.
    Unknown,
}

impl CheckableTool {
    #[must_use]
    pub fn details(&self) -> Details {
        let Some(schema) = &self.input_schema else { return Details::Unknown };
        match argument_fields(schema) {
            Some(fields) => Details::Fields(fields),
            None if schema.get("properties").and_then(Value::as_object).is_some_and(Map::is_empty) => Details::Nothing,
            None => Details::Unknown,
        }
    }
}

/// The apps of a `crew_app_checks` reply. One this client cannot read is left out rather than
/// hiding the rest.
#[must_use]
pub fn parse_apps(value: &Value) -> Vec<CheckableApp> {
    let apps = value.get("apps").and_then(Value::as_array).into_iter().flatten();
    apps.filter_map(|app| serde_json::from_value(app.clone()).ok()).collect()
}

/// A list in what a tool answered, and the paths that read it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct SampleList {
    pub items: String,
    pub count: usize,
    /// What tells its items apart, the best first.
    #[serde(default)]
    pub keys: Vec<String>,
    /// When they arrived, the likeliest first.
    #[serde(default)]
    pub times: Vec<String>,
    #[serde(default)]
    pub preview: Vec<PreviewItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PreviewItem {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub at: Option<i64>,
}

impl SampleList {
    /// Whether these paths read this list.
    #[must_use]
    pub fn reads(&self, source: &AppSource) -> bool {
        self.items == source.items
            && self.keys.contains(&source.key)
            && source.time.as_ref().is_none_or(|time| self.times.contains(time))
    }
}

/// The lists of a `crew_app_sample` reply, the host's best first.
#[must_use]
pub fn parse_lists(value: &Value) -> Vec<SampleList> {
    value.get("lists").cloned().and_then(|lists| serde_json::from_value(lists).ok()).unwrap_or_default()
}

/// The list to start with: the host's best among those whose items can be told apart.
#[must_use]
pub fn best(lists: &[SampleList]) -> Option<&SampleList> {
    lists.iter().find(|list| !list.keys.is_empty()).or_else(|| lists.first())
}

/// A tool's or a field's name as words: `search_mail` and `searchMail` are "Search mail".
#[must_use]
pub fn readable(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (n, c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        let before = n.checked_sub(1).map(|n| chars[n]);
        let starts = c.is_uppercase()
            && before.is_some_and(|b| {
                b.is_lowercase()
                    || b.is_numeric()
                    || b.is_uppercase() && chars.get(n + 1).is_some_and(|after| after.is_lowercase())
            });
        if starts && !out.ends_with(' ') {
            out.push(' ');
        }
        if out.is_empty() { out.extend(c.to_uppercase()) } else { out.extend(c.to_lowercase()) }
    }
    let out = out.trim_end();
    if out.is_empty() { name.to_owned() } else { out.to_owned() }
}

/// A path without its braces and root, as a person reads and types it: `{{item.id}}` is "id".
/// One that would not read back the same stays as it is.
#[must_use]
pub fn short_path(root: &str, path: &str) -> String {
    let inner = path.strip_prefix("{{").and_then(|p| p.strip_suffix("}}")).map(str::trim);
    let short = inner.map(|p| p.strip_prefix(root).and_then(|p| p.strip_prefix('.')).unwrap_or(p));
    short.filter(|short| full_path(root, short) == path).unwrap_or(path).to_owned()
}

/// The host's form of what [`short_path`] shows. Nothing typed is no path.
#[must_use]
pub fn full_path(root: &str, typed: &str) -> String {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains("{{") {
        typed.to_owned()
    } else if typed == root {
        format!("{{{{{root}}}}}")
    } else {
        // Written with its root, as the host's own errors name it.
        let typed = typed.strip_prefix(root).and_then(|rest| rest.strip_prefix('.')).unwrap_or(typed);
        format!("{{{{{root}.{typed}}}}}")
    }
}

/// An app's own words with nothing in them that moves or hides the words around them.
#[must_use]
pub fn plain(words: &str) -> String {
    let turns = |c: char| {
        matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    words.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// What is wrong with a value for one of a tool's fields. A template is the host's to check.
#[must_use]
pub fn detail_error(field: &ArgumentField, value: &str) -> Option<String> {
    let label = readable(&field.name);
    let typed = value.trim();
    if typed.is_empty() {
        return field.required.then(|| format!("Fill in {label}."));
    }
    if typed.contains("{{") {
        return None;
    }
    match field.kind {
        ArgumentKind::Number => {
            let number = typed.parse::<f64>().is_ok_and(f64::is_finite);
            (!number).then(|| format!("{label} needs a number."))
        }
        ArgumentKind::Integer => typed.parse::<i64>().is_err().then(|| format!("{label} needs a whole number.")),
        ArgumentKind::Boolean => {
            (!matches!(typed, "true" | "false")).then(|| format!("{label} is either on or off."))
        }
        ArgumentKind::Enum => argument_error(field, value).map(|_| format!("Pick one of the choices for {label}.")),
        // Text is one of the shapes it takes, so anything may be meant as text.
        ArgumentKind::Json if field.types.iter().any(|t| t == "string") => None,
        ArgumentKind::Json => {
            serde_json::from_str::<Value>(typed).is_err().then(|| format!("{label} isn't valid JSON."))
        }
        ArgumentKind::String => None,
    }
}

#[cfg(test)]
#[path = "crew_app_source_tests.rs"]
mod tests;
