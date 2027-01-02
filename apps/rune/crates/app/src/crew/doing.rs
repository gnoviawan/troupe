//! What a teammate does at this moment, as a colleague would say it: "Mia is reading Gmail… · 1 min".

use model::acp::types::{Object, Role};
use model::crew_posts;
use model::crew_room_words::so_far;
use rune::{El, row, text};
use serde_json::Value;
use ui::chat::{tool_call, tool_names};

use super::talk::{Look, spinner};
use crate::State;

/// What goes on in a chat, and since when.
pub(super) struct Doing {
    /// "reading Gmail".
    pub what: String,
    pub since: Option<f64>,
}

impl Doing {
    /// Nothing more is known than that they work.
    pub fn working(since: Option<f64>) -> Self {
        Self { what: "working".to_owned(), since }
    }
}

/// How an app writes its own name.
fn app_name(server: &str) -> String {
    let known = ["GitHub", "WhatsApp", "YouTube", "LinkedIn", "QuickBooks", "HubSpot", "TikTok"];
    if let Some(name) = known.into_iter().find(|name| name.eq_ignore_ascii_case(server)) {
        return name.to_owned();
    }
    let word = |word: &str| {
        let mut chars = word.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
    };
    server.split(['-', '_', ' ']).filter(|part| !part.is_empty()).map(word).collect::<Vec<_>>().join(" ")
}

/// Whether a tool only looks, by the first word of its name.
fn only_looks(tool: &str) -> bool {
    let first = tool.split(['_', '-', ' ', '.']).find(|word| !word.is_empty()).unwrap_or_default().to_lowercase();
    ["read", "get", "list", "search", "find", "fetch", "query", "view", "show", "check", "look"].contains(&first.as_str())
}

fn title(tool: &Object) -> &str {
    let of = |key: &str| tool.get(key).and_then(Value::as_str).map(str::trim).filter(|title| !title.is_empty());
    of("title").or_else(|| of("name")).unwrap_or_default()
}

/// The app a call runs in, and what it does there: "Sheets", "read Stok!A1:F40". An app names its
/// calls that way itself, and a connected one says which it is.
fn in_app(tool: &Object) -> Option<(String, String)> {
    if let Some(server) = tool_names::external_mcp_server(tool) {
        return Some((app_name(&server), tool_names::tool_call_name(tool)?.tool));
    }
    let (app, what) = title(tool).split_once(" · ")?;
    // A skill is how they work, not an app.
    if app.trim().eq_ignore_ascii_case("skill") {
        return None;
    }
    Some((app.trim().to_owned(), what.trim().to_owned()))
}

/// What a call that runs now does. Never the name of a tool or a command.
pub(super) fn call_words(tool: &Object) -> String {
    if let Some((app, what)) = in_app(tool) {
        let verb = if only_looks(&what) { "reading" } else { "using" };
        return format!("{verb} {app}");
    }
    let ours = tool_names::troupe_tool_name(tool);
    match ours.as_deref() {
        Some("crew_hand_off") => return "asking a teammate".to_owned(),
        Some("crew_look_back") => return "looking through earlier work".to_owned(),
        Some("crew_projects") => return "looking at the projects".to_owned(),
        Some("crew_skill_read") => return "looking up how to do it".to_owned(),
        Some("crew_note_change") => return "updating notes".to_owned(),
        Some("crew_skill_save") => return "writing down how to do it".to_owned(),
        Some("crew_team_propose") => return "putting a team together".to_owned(),
        _ => {}
    }
    let file = || tool_call::path(tool).and_then(|path| path.rsplit(['/', '\\']).next()).filter(|name| !name.is_empty());
    let words = match tool.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "read" => return file().map_or_else(|| "reading".to_owned(), |file| format!("reading {file}")),
        "edit" => return file().map_or_else(|| "writing".to_owned(), |file| format!("writing {file}")),
        "delete" | "move" => "tidying up files",
        "search" | "fetch" => "looking something up",
        "execute" => "running a command",
        "think" => "thinking",
        _ => "working",
    };
    words.to_owned()
}

/// Crew's word for what Code calls a sub-agent.
fn helpers(words: &str) -> String {
    words.replace("sub-agent", "helper")
}

/// "1 update from a helper": what the sub-agents of a teammate reported.
pub(super) fn helper_updates(count: usize) -> String {
    if count == 1 { "1 update from a helper".to_owned() } else { format!("{count} updates from helpers") }
}

/// A step as a row says it: "Gmail · Search messages", or the title it came with.
pub(super) fn step_title(tool: &Object) -> String {
    match tool_names::human_title(tool, tool_call::is_running(tool)) {
        Some(human) => {
            // The verb is ours. Without one the whole phrase is, and with one the rest names something.
            let (verb, primary) =
                if human.verb.is_empty() { (human.verb, helpers(&human.primary)) } else { (helpers(&human.verb), human.primary) };
            let words = [verb, primary].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
            human.detail.map(|server| format!("{} · {words}", app_name(&server))).unwrap_or(words)
        }
        None if title(tool).is_empty() => "Used a tool".to_owned(),
        None => title(tool).to_owned(),
    }
}

/// What the member does in this chat, from its last message on the person's side on. With `turn`
/// only when that is the turn it works on. None for a chat that is not open here.
pub(super) fn in_chat(s: &State, chat: &str, turn: Option<&str>) -> Option<Doing> {
    let acp = &s.session.chat.acp;
    let messages = acp.messages.get(chat)?;
    let asked = messages.iter().rfind(|m| m.role == Role::User);
    if let Some(turn) = turn
        && asked.and_then(|m| crew_posts::turn_id(&m.id)).as_deref() != Some(turn)
    {
        return None;
    }
    let since = asked.map(|m| m.timestamp);
    let tools = acp.tool_calls.get(chat).map_or(&[][..], Vec::as_slice);
    let made = |tool: &&Object| tool.get("timestamp").and_then(Value::as_f64).unwrap_or(0.0) >= since.unwrap_or(0.0);
    if let Some(tool) = tools.iter().rev().filter(made).find(|tool| tool_call::is_running(tool)) {
        return Some(Doing { what: call_words(tool), since });
    }
    let writes = messages.last().is_some_and(|m| m.streaming && !matches!(m.role, Role::User | Role::Thought));
    Some(Doing { what: if writes { "writing" } else { "thinking" }.to_owned(), since })
}

/// Whether the member used a tool in this chat for `turn`, as far as this window has it.
pub(super) fn has_begun(s: &State, chat: &str, turn: &str) -> bool {
    let acp = &s.session.chat.acp;
    let asked = acp.messages.get(chat).and_then(|messages| messages.iter().rfind(|m| m.role == Role::User));
    let Some(asked) = asked.filter(|m| crew_posts::turn_id(&m.id).as_deref() == Some(turn)) else { return false };
    let made = |tool: &Object| tool.get("timestamp").and_then(Value::as_f64).is_some_and(|at| at >= asked.timestamp);
    acp.tool_calls.get(chat).is_some_and(|tools| tools.iter().any(made))
}

/// "Mia is reading Gmail…", and how long it goes on once that is worth a word.
pub(super) fn line(look: Look, key: String, name: &str, doing: &Doing) -> El {
    let c = &look.t.colors;
    let words = format!("{name} is {}…", doing.what);
    // A turn that began in 1970 is a clock nobody set.
    let time = doing.since.and_then(|since| so_far((crate::ids::now_ms() - since) as i64));
    row()
        .key(key)
        .role("status")
        .label(words.clone())
        .gap(8.0)
        .items_center()
        .min_w(0.0)
        .child(spinner(look))
        .child(text(words).font(look.body(400.0)).color(c.muted_foreground).wrap_anywhere().shrink().min_w(0.0))
        .children(time.map(|time| {
            text(format!("· {time}")).font(look.time()).color(c.muted_foreground).single_line().shrink_by(0.0)
        }))
}

#[cfg(test)]
#[path = "doing_tests.rs"]
mod tests;
