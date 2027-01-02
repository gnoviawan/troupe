//! What both adapters do the same way: merge a dispatch tool call into its
//! subagent, show generated media, and send skills as slash commands.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Value};

use super::{note, text, Out, Vendor};

/// A tool call that starts a subagent, held back until the subagent shows.
struct Held {
    session: String,
    call: String,
    frames: Vec<Value>,
    input: Value,
}

/// Both vendors send the tool call that starts a subagent and the subagent's
/// own session. The chat gets one card: the session's. A call that ends
/// without a session is shown as it came. A call id is unique in its session
/// only.
#[derive(Default)]
pub(super) struct Dispatches {
    held: Vec<Held>,
    /// Session and call id.
    merged: HashSet<(String, String)>,
}

const MAX_MERGED: usize = 1024;

impl Dispatches {
    fn at(&self, session: &str, call: &str) -> Option<usize> {
        self.held
            .iter()
            .position(|held| held.session == session && held.call == call)
    }

    pub(super) fn knows(&self, session: &str, call: &str) -> bool {
        self.is_merged(session, call) || self.at(session, call).is_some()
    }

    pub(super) fn hold(&mut self, session: &str, call: &str, frame: Value) {
        if self.is_merged(session, call) {
            return;
        }
        let at = self.at(session, call).unwrap_or_else(|| {
            self.held.push(Held {
                session: session.to_string(),
                call: call.to_string(),
                frames: Vec::new(),
                input: Value::Null,
            });
            self.held.len() - 1
        });
        let held = &mut self.held[at];
        let input = &frame["params"]["update"]["rawInput"];
        if input.is_object() {
            held.input = input.clone();
        }
        held.frames.push(frame);
    }

    pub(super) fn input(&self, session: &str, call: &str) -> Option<&Value> {
        self.at(session, call).map(|at| &self.held[at].input)
    }

    /// The held call of `session` that best fits `description`.
    pub(super) fn find(&self, session: &str, description: Option<&str>) -> Option<String> {
        let own = || self.held.iter().filter(|held| held.session == session);
        own()
            .find(|held| description.is_some() && text(&held.input, "description") == description)
            .or_else(|| own().next())
            .map(|held| held.call.clone())
    }

    /// A subagent took the place of `call`. Returns the call's input.
    pub(super) fn merge(&mut self, session: &str, call: &str) -> Value {
        if self.merged.len() >= MAX_MERGED {
            self.merged.clear();
        }
        self.merged.insert((session.to_string(), call.to_string()));
        match self.at(session, call) {
            Some(at) => self.held.remove(at).input,
            None => Value::Null,
        }
    }

    pub(super) fn is_merged(&self, session: &str, call: &str) -> bool {
        self.merged
            .contains(&(session.to_string(), call.to_string()))
    }

    /// Whether `call` was merged in a session that `within` accepts.
    pub(super) fn merged_within(&self, call: &str, within: impl Fn(&str) -> bool) -> bool {
        self.merged
            .iter()
            .any(|(session, id)| id == call && within(session))
    }

    /// A permission request about a held call. The call stays held, and the
    /// request carries what the host would have read from it.
    pub(super) fn describe(&self, session: &str, call: &mut Value) {
        let id = text(call, "toolCallId").unwrap_or_default();
        let Some(at) = self.at(session, id) else {
            return;
        };
        for frame in self.held[at].frames.iter().rev() {
            for key in ["title", "kind", "rawInput", "locations"] {
                let known = &frame["params"]["update"][key];
                if call[key].is_null() && !known.is_null() {
                    call[key] = known.clone();
                }
            }
        }
    }

    pub(super) fn release(&mut self, out: &mut Out, session: &str, call: &str) {
        if let Some(at) = self.at(session, call) {
            out.host.extend(self.held.remove(at).frames);
        }
    }

    pub(super) fn release_all(&mut self, out: &mut Out, session: &str) {
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|held| held.session == session);
        self.held = later;
        out.host
            .extend(now.into_iter().flat_map(|held| held.frames));
    }
}

pub(super) fn announce(
    out: &mut Out,
    parent: &str,
    child: &str,
    title: &str,
    description: Option<&str>,
    stoppable: bool,
    model: Option<&str>,
) {
    let mut update = json!({
        "sessionUpdate": "subagent_update",
        "sessionId": child,
        "title": title,
        "state": { "state": "running" },
        "capabilities": if stoppable { json!({ "cancel": {} }) } else { json!({}) },
    });
    if let Some(description) = description {
        update["description"] = json!(description);
    }
    out.update(parent, update);
    if let Some(model) = model {
        out.update(
            child,
            json!({ "sessionUpdate": "config_option_update", "configOptions": [
                { "id": "model", "name": "Model", "category": "model", "type": "select",
                  "currentValue": model, "options": [] } ] }),
        );
    }
}

pub(super) fn ended(status: &str, error: Option<&str>) -> Value {
    match status {
        "completed" => json!({ "state": "idle", "stopReason": "end_turn" }),
        "cancelled" | "canceled" => json!({ "state": "idle", "stopReason": "cancelled" }),
        "failed" | "error" => {
            let mut state = json!({ "state": "idle", "stopReason": "error" });
            if let Some(error) = error {
                state["error"] = json!({ "message": error });
            }
            state
        }
        _ => json!({ "state": "idle" }),
    }
}

pub(super) fn settle(out: &mut Out, parent: &str, child: &str, state: Value) {
    out.update(
        parent,
        json!({ "sessionUpdate": "subagent_update", "sessionId": child, "state": state }),
    );
}

fn media_mime(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            _ => return None,
        },
    )
}

/// A link to a generated picture or video on this machine.
pub(super) fn media(cwd: &Path, path: &str) -> Option<Value> {
    let path = cwd.join(path);
    let mime = media_mime(&path)?;
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let uri = url::Url::from_file_path(&path).ok()?;
    Some(link(
        &path.file_name()?.to_string_lossy(),
        uri.as_str(),
        mime,
    ))
}

fn link(name: &str, uri: &str, mime: &str) -> Value {
    json!({ "type": "content", "content":
        { "type": "resource_link", "name": name, "uri": uri, "mimeType": mime } })
}

pub(super) fn media_update(session: &str, call: &str, content: Value) -> Value {
    note(
        "session/update",
        json!({ "sessionId": session, "update": {
            "sessionUpdate": "tool_call_update", "toolCallId": call, "content": [content] } }),
    )
}

/// The skills and the user's words of a prompt the composer framed as
/// `# Agent Skills\n\nname: path\n\n---\n\nwords`.
pub(super) fn framed_skills(prompt: &str) -> Option<(Vec<(&str, &str)>, &str)> {
    let body = prompt.strip_prefix("# Agent Skills\n\n")?;
    let (header, words) = body.split_once("\n\n---\n\n").unwrap_or((body, ""));
    let skills = header
        .lines()
        .map(|line| line.split_once(": "))
        .collect::<Option<Vec<_>>>()?;
    (!skills.is_empty()).then_some((skills, words.trim()))
}

fn same_file(a: &str, b: &str) -> bool {
    a == b
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

fn cursor_reads(path: &str) -> bool {
    let path = path.replace('\\', "/");
    [".cursor", ".agents", ".claude", ".codex"]
        .iter()
        .any(|dir| path.contains(&format!("/{dir}/skills/")))
}

/// Send the skills of a prompt as the slash commands the agent loads them
/// with. A prompt with a skill the agent does not know stays as it is.
pub(super) fn native_skills(
    vendor: Vendor,
    commands: &HashMap<String, Option<String>>,
    params: &mut Value,
) {
    if vendor == Vendor::OpenCode {
        return;
    }
    let Some(block) = params
        .get_mut("prompt")
        .and_then(Value::as_array_mut)
        .and_then(|blocks| blocks.iter_mut().find(|b| b["type"] == "text"))
    else {
        return;
    };
    let Some((skills, words)) = block["text"].as_str().and_then(framed_skills) else {
        return;
    };
    let mut native = Vec::new();
    for (name, path) in skills {
        let known = match vendor {
            Vendor::OpenCode => None,
            // Grok loads the one skill a prompt starts with, and names its file.
            Vendor::Grok => commands
                .iter()
                .find(|(_, file)| file.as_deref().is_some_and(|file| same_file(file, path)))
                .map(|(command, _)| command.as_str()),
            // Cursor names no file, so only skills from folders it reads count.
            Vendor::Cursor => commands
                .get_key_value(name)
                .filter(|_| cursor_reads(path))
                .map(|(command, _)| command.as_str()),
            // `codex_skills` and `pi_wire` send these agents' own mentions.
            Vendor::Codex | Vendor::Pi => None,
        };
        match known {
            Some(command) => native.push(format!("/{command}")),
            None => return,
        }
    }
    if vendor == Vendor::Grok && native.len() > 1 {
        return;
    }
    log::info!(
        "[acp-vendor] {} loads {} skill(s) natively",
        vendor.label(),
        native.len()
    );
    let prompt = format!("{} {words}", native.join(" "));
    block["text"] = json!(prompt.trim_end());
}
