//! Permission requests and questions. The request itself stays as OpenCode
//! sent it, so the host's own policies read what they always read. What the
//! card needs goes into `_meta["troupe/opencodeTool"]`.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Value};

use super::tools::{canonical, code, direct, lighten, put_meta, servers, words, CHILD_META};
use super::{list, reply, text, Ctx, Out, Stage};

#[path = "asks_form.rs"]
mod form;

const MAX_OPEN: usize = 256;

#[derive(Default)]
pub(super) struct Asks {
    /// Forms on screen, by request id.
    forms: HashMap<String, form::Form>,
}

fn inside(cwd: &Path, path: &str) -> bool {
    cwd.as_os_str().is_empty() || Path::new(path).starts_with(cwd)
}

/// `path` below `cwd`, or whole.
fn shown(cwd: &Path, path: &str) -> String {
    match Path::new(path).strip_prefix(cwd) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

fn site(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    (!host.is_empty() && !host.contains('@')).then_some(host)
}

/// What a request asks for.
struct Ask {
    verb: &'static str,
    subject: String,
    /// What "Always allow" covers, as the end of that label.
    always: String,
}

fn ask(verb: &'static str, subject: impl Into<String>, always: impl Into<String>) -> Ask {
    Ask { verb, subject: subject.into(), always: always.into() }
}

const UNSAID: &str = "this kind of action";

fn describe(name: &str, call: &Value, cwd: &Path, servers: &[String]) -> Ask {
    let input = &call["rawInput"];
    let mark = &call["_meta"][CHILD_META];
    let child = text(mark, "title");
    let mut title = text(call, "title").unwrap_or(name);
    if let Some(child) = child {
        title = title.strip_prefix(child).and_then(|t| t.strip_prefix(": ")).unwrap_or(title);
        if title == child {
            title = name;
        }
    }
    let paths: Vec<&str> = list(call, "locations").iter().filter_map(|l| text(l, "path")).collect();
    let diffs: Vec<&Value> = list(call, "content").iter().filter(|i| text(i, "type") == Some("diff")).collect();
    let file = || match (diffs.len(), paths.first()) {
        (2.., _) => format!("{} files", diffs.len()),
        (1, _) => shown(cwd, text(diffs[0], "path").unwrap_or(title)),
        (_, Some(path)) => shown(cwd, path),
        _ => title.to_string(),
    };
    // Outside the project OpenCode may ask for the folder first, under the
    // same tool. Then the scope is not known.
    let outside = paths.iter().any(|p| !inside(cwd, p)) || title.starts_with('~');
    let files = |scope: &str| if outside && diffs.is_empty() { UNSAID.to_string() } else { scope.to_string() };
    let field = |key: &str| text(input, key).unwrap_or(title).to_string();
    match canonical(name).as_str() {
        "read" => ask("read", file(), files("reading all files")),
        "edit" | "write" | "patch" => {
            let created = |d: &&Value| d["oldText"].is_null();
            let deleted = |d: &&Value| !d["oldText"].is_null() && d["newText"] == "";
            let verb = match canonical(name).as_str() {
                _ if !diffs.is_empty() && diffs.iter().all(created) => "create",
                _ if !diffs.is_empty() && diffs.iter().all(deleted) => "delete",
                "write" => "write",
                _ => "edit",
            };
            ask(verb, file(), files("editing all files"))
        }
        "shell" => ask("run", field("command"), if outside { UNSAID } else { "similar commands" }),
        "grep" => ask("search for", field("pattern"), files("all file searches")),
        "glob" => ask("find files matching", field("pattern"), files("all file name searches")),
        "websearch" => ask("search the web for", field("query"), "all web searches"),
        "webfetch" => {
            let url = field("url");
            let scope = site(&url).map_or_else(|| "this address".to_string(), |s| format!("all of {s}"));
            ask("fetch", url, scope)
        }
        "skill" => ask("use the skill", field("id"), "this skill"),
        "subagent" => {
            let agent = text(input, "agent").unwrap_or("subagent");
            ask("start the subagent", agent, format!("{agent} subagents"))
        }
        "question" => ask("ask", "a question", "questions"),
        "todowrite" => ask("update", "the todo list", "todo updates"),
        "external_directory" => ask("access", file(), "this folder"),
        "execute" => {
            let named = code::named(text(input, "code").unwrap_or_default());
            if named.is_empty() {
                ask("run", "a script", "this action")
            } else {
                ask("run a script that uses", code::names(&named), "this action")
            }
        }
        _ => {
            let subject = match direct(name, servers) {
                Some(tool) => match tool.split_once('.') {
                    Some(("troupe", tool)) => words(tool),
                    Some((server, tool)) => format!("{} ({server})", words(tool)),
                    None => tool,
                },
                None if title == name => words(name),
                None => title.to_string(),
            };
            let scope = if direct(name, servers).is_some() { "this tool" } else { UNSAID };
            let verb = match text(call, "kind") {
                Some("read") => "read",
                Some("edit") => "edit",
                Some("delete") => "delete",
                Some("search") => "search for",
                Some("fetch") => "fetch",
                Some("execute") => "run",
                _ => "use",
            };
            ask(verb, subject, scope)
        }
    }
}

fn permission(ctx: &Ctx, params: &mut Value) {
    let session = text(params, "sessionId").unwrap_or_default().to_string();
    if super::launch::strict(&ctx.launch.agent_id) {
        // Who asks here asks each time, so no answer is kept for the next one.
        if let Some(options) = params.get_mut("options").and_then(Value::as_array_mut) {
            options.retain(|option| text(option, "kind") != Some("allow_always"));
        }
    }
    let offers = |kind: &str| list(params, "options").iter().any(|o| text(o, "kind") == Some(kind));
    let always = offers("allow_always");
    let Some(call) = params.get_mut("toolCall").filter(|c| c.is_object()) else {
        return;
    };
    let mark = call["_meta"][CHILD_META].clone();
    // A request with no tool behind it has the action as its title.
    let tool = text(call, "name").map(str::to_string);
    let name = tool.clone().or_else(|| text(call, "title").map(str::to_string)).unwrap_or_else(|| "tool".into());
    let mut meta = json!({ "name": name });
    if !ctx.headless() {
        let cwd = ctx.chats.get(&ctx.root(&session)).map(|c| c.cwd.clone()).unwrap_or_default();
        let asked = describe(&name, call, &cwd, &servers(ctx, &session));
        meta["verb"] = json!(asked.verb);
        meta["subject"] = json!(code::short(&asked.subject));
        // Inside a script a refusal is an error the script reports.
        meta["stops"] = json!(canonical(&name) != "execute");
        if always {
            meta["always"] = json!(format!("Always allow {}", asked.always));
        }
        if mark.is_object() {
            meta["child"] = json!(text(&mark, "title").unwrap_or("Subagent"));
        }
        lighten(call, &mut meta);
    }
    put_meta(call, meta);
}

impl Stage for Asks {
    fn request(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, mut frame: Value) -> Option<Value> {
        match method {
            "session/request_permission" => permission(ctx, &mut frame["params"]),
            "elicitation/create" => {
                // Only OpenCode's own requests: an earlier stage may ask too.
                let id = frame["id"].clone();
                let own = id.as_str().is_some_and(|id| id.starts_with("troupe-"));
                if own || text(&frame["params"], "mode") != Some("form") {
                    return Some(frame);
                }
                if ctx.headless() {
                    // A dismissal ends the turn. No answer lets it go on.
                    log::info!("[acp-opencode] left a question unanswered in a headless run");
                    out.agent.push(reply(id, json!({ "action": "accept", "content": {} })));
                    return None;
                }
                if let Some(form) = form::Form::adapt(&mut frame["params"]) {
                    if self.forms.len() >= MAX_OPEN {
                        self.forms.clear();
                    }
                    self.forms.insert(id.to_string(), form);
                }
            }
            _ => {}
        }
        Some(frame)
    }

    fn answered(&mut self, _ctx: &mut Ctx, _out: &mut Out, mut frame: Value) -> Option<Value> {
        if let Some(form) = self.forms.remove(&frame["id"].to_string()) {
            if let Some(content) = frame.pointer_mut("/result/content") {
                form.restore(content);
            }
        }
        Some(frame)
    }
}

#[cfg(test)]
#[path = "asks_tests.rs"]
mod tests;
