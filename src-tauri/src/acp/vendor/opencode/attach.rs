//! Attachments OpenCode would refuse the whole prompt for.
//!
//! OpenCode takes files of up to 20 MiB and rejects a prompt that links a
//! larger one. Such a link becomes the file's path in text. A link whose path
//! holds a raw `#` or `?` is repaired, and an image without data is left out.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::commands::{visible, Slash};
use super::{list, notice, text, Ctx, Kind, Out, Role, Stage};

/// `MAX_ATTACHMENT_BYTES` of OpenCode's `core/session/prompt.ts`.
const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Attach {}

/// The local file a `file:` URL names.
fn path_of(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    (url.scheme() == "file").then(|| url.to_file_path().ok()).flatten()
}

/// `uri` with a raw `#` or `?` escaped, when that names a file that exists.
/// Clients write paths with `encodeURI`, which leaves both as they are.
fn repaired(uri: &str) -> Option<String> {
    if !uri.starts_with("file:") || !uri.contains(['#', '?']) {
        return None;
    }
    let fixed = uri.replace('#', "%23").replace('?', "%3F");
    path_of(&fixed).filter(|path| path.exists()).map(|_| fixed)
}

fn user_only(block: &Value) -> bool {
    let audience = list(&block["annotations"], "audience");
    audience.len() == 1 && audience[0] == "user"
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned()
}

/// The size of a file over the limit.
fn too_large(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() > MAX_BYTES).then_some(meta.len())
}

/// The file link of a block, when OpenCode reads that block from disk.
fn link_of(block: &Value) -> Option<&str> {
    match text(block, "type")? {
        "resource_link" => text(block, "uri"),
        "image" if text(block, "data").is_none() => text(block, "uri"),
        _ => None,
    }
}

fn empty_image(block: &Value) -> bool {
    text(block, "type") == Some("image") && text(block, "data").is_none() && text(block, "uri").is_none()
}

fn guard(ctx: &Ctx, out: &mut Out, session: &str, prompt: &mut Value, steer: bool) {
    let Some(blocks) = prompt.as_array_mut() else {
        return;
    };
    if !blocks.iter().any(|b| link_of(b).is_some() || empty_image(b)) {
        return;
    }
    let words = json!(blocks.iter().filter(|b| b["type"] == "text").collect::<Vec<_>>());
    let slash = ctx.chats.get(session).and_then(|chat| chat.slash(&words));
    if slash == Some(Slash::Compact) {
        return;
    }
    // Plain text after a command would become part of its arguments.
    let apart = slash.is_some() || visible(&words).trim_start().starts_with('/');
    // A steer that OpenCode refuses comes again as a prompt.
    let tell = !steer && ctx.launch.role == Role::Chat;
    blocks.retain_mut(|block| {
        if user_only(block) {
            return true;
        }
        if empty_image(block) {
            log::warn!("[acp-opencode] left out an empty image");
            if tell {
                notice(out, session, Kind::Warning, "Empty image left out", "An attached image had no data.");
            }
            return false;
        }
        let Some(mut uri) = link_of(block).map(str::to_string) else {
            return true;
        };
        if let Some(fixed) = repaired(&uri) {
            log::info!("[acp-opencode] escaped '#' or '?' in a file link");
            block["uri"] = json!(fixed);
            uri = fixed;
        }
        let Some(path) = path_of(&uri) else {
            return true;
        };
        let Some(size) = too_large(&path) else {
            return true;
        };
        let mib = size.div_ceil(1024 * 1024);
        log::info!("[acp-opencode] sent the path of a {mib} MiB file: over the 20 MiB limit");
        let shown = path.to_string_lossy();
        *block = json!({
            "type": "text",
            "text": format!("[File not attached because it is larger than 20 MiB ({mib} MiB). Its path: {shown}]"),
        });
        if apart {
            block["annotations"] = json!({ "audience": ["assistant"] });
        }
        if tell {
            let title = format!("{} was sent as a path", name_of(&path));
            notice(out, session, Kind::Info, &title, "OpenCode attaches files up to 20 MiB. The model got the file's path.");
        }
        true
    });
}

impl Stage for Attach {
    fn host(&mut self, ctx: &mut Ctx, out: &mut Out, method: &str, mut frame: Value) -> Option<Value> {
        if matches!(method, "session/prompt" | "_session/steering") {
            let session = text(&frame["params"], "sessionId").unwrap_or_default().to_string();
            if let Some(prompt) = frame.get_mut("params").and_then(|p| p.get_mut("prompt")) {
                guard(ctx, out, &session, prompt, method != "session/prompt");
            }
        }
        Some(frame)
    }
}

#[cfg(test)]
#[path = "attach_tests.rs"]
mod tests;
