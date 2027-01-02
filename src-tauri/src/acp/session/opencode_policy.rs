//! How a headless session's allowlist judges an OpenCode tool. OpenCode's
//! kinds say too little: web search and worktree tools are `other`, its
//! sub-agent tool is `think`. So the tool's name decides, and a tool this
//! file does not know is refused.

use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::{ToolCallContent, ToolCallUpdate, ToolKind};
use serde_json::Value;

use super::{below, is_protected, path_permitted, plain_name, resolve, ToolAllowlist};
use crate::acp::vendor::opencode::safety::{reach, Reach};
use crate::acp::vendor::opencode::TOOL_META;

/// [`judge`] when `session` is a headless run of OpenCode.
pub(super) fn judged(
    session: &str,
    allowlist: &ToolAllowlist,
    root: Option<&Path>,
    call: &ToolCallUpdate,
    seen: &[&Path],
) -> Option<(Option<ToolKind>, bool)> {
    reach(session).map(|reach| judge(allowlist, root, call, &reach, seen))
}

/// The name the adapter noted of the tool behind a call.
fn name_of(call: &ToolCallUpdate) -> Option<&str> {
    let name = call.meta.as_ref()?.get(TOOL_META)?.get("name")?.as_str()?;
    (!name.trim().is_empty()).then_some(name)
}

/// The kind the allowlist knows the call by, and whether it is allowed.
pub(super) fn judge(
    allowlist: &ToolAllowlist,
    root: Option<&Path>,
    call: &ToolCallUpdate,
    reach: &Reach,
    seen: &[&Path],
) -> (Option<ToolKind>, bool) {
    let Some(name) = name_of(call) else {
        return (None, false);
    };
    let input = call.fields.raw_input.as_ref().unwrap_or(&Value::Null);
    let home = reach.home.clone().or_else(crate::acp::quick_chat::home_dir);
    let files = |kind: ToolKind, named: Option<Vec<String>>| {
        let allowed = allowlist.allows(kind)
            && root.zip(named).is_some_and(|(root, named)| {
                let mut paths: Vec<PathBuf> = Vec::new();
                for path in &named {
                    let Some(path) = expand(root, home.as_deref(), path) else {
                        return false;
                    };
                    paths.push(path);
                }
                if paths.is_empty() {
                    // Without the input, only what OpenCode reported is left.
                    if seen
                        .iter()
                        .any(|p| p.components().any(|c| c.as_os_str() == "~"))
                    {
                        return false;
                    }
                    paths.extend(seen.iter().map(|p| p.to_path_buf()));
                }
                let diffs = call
                    .fields
                    .content
                    .iter()
                    .flatten()
                    .filter_map(|c| match c {
                        ToolCallContent::Diff(diff) => Some(diff.path.clone()),
                        _ => None,
                    });
                let any = !paths.is_empty();
                paths.extend(diffs);
                any && paths.iter().all(|path| permitted(root, path))
            });
        (Some(kind), allowed)
    };
    let plain = |kind: ToolKind| (Some(kind), allowlist.allows(kind));
    let path = input["path"]
        .as_str()
        .or_else(|| input["filePath"].as_str())
        .filter(|p| !p.is_empty());
    let one = || Some(path.map(str::to_string).into_iter().collect());
    match name {
        "read" => files(ToolKind::Read, one()),
        "edit" | "write" => files(ToolKind::Edit, one()),
        "patch" | "apply_patch" => files(
            ToolKind::Edit,
            patch_paths(input["patchText"].as_str().unwrap_or_default()),
        ),
        "grep" | "glob" => {
            // A search without a path looks in the session's folder.
            let named = input
                .is_object()
                .then(|| vec![path.unwrap_or(".").to_string()]);
            let escapes = name == "glob"
                && input["pattern"].as_str().is_some_and(|pattern| {
                    pattern.starts_with(['/', '\\', '~'])
                        || pattern.contains(':')
                        || pattern.split(['/', '\\', ',', '{', '}']).any(|p| p == "..")
                });
            files(ToolKind::Search, named.filter(|_| !escapes))
        }
        "shell" | "bash" => plain(ToolKind::Execute),
        // In a headless run Code Mode holds only `fetch` and the run's servers.
        "webfetch" | "websearch" | "execute" => plain(ToolKind::Fetch),
        _ => {
            let served = reach
                .servers
                .iter()
                .any(|prefix| !prefix.is_empty() && name.starts_with(prefix.as_str()));
            if served {
                plain(ToolKind::Other)
            } else {
                (None, false)
            }
        }
    }
}

/// `path` with `..` folded by name, as OpenCode folds it.
fn folded(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn permitted(root: &Path, path: &Path) -> bool {
    (!path.components().any(|c| c == Component::ParentDir) || permitted(root, &folded(path)))
        && path_permitted(root, path)
        && !is_protected(below(root, path))
        && !env_file(below(root, path))
        && resolve(root, path)
            .and_then(|real| real.strip_prefix(root).ok().map(|p| !env_file(p)))
            .unwrap_or(false)
}

/// `prod.env` and `prod.env.local`, which OpenCode itself guards.
fn env_file(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(name) => {
            let name = plain_name(name);
            name.ends_with(".env") || name.contains(".env.")
        }
        _ => false,
    })
}

/// `path` as OpenCode resolves it.
fn expand(root: &Path, home: Option<&Path>, path: &str) -> Option<PathBuf> {
    if path.contains("://") {
        return None;
    }
    let rest = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\").filter(|_| cfg!(windows)));
    if path == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = rest {
        return Some(home?.join(rest.trim_start_matches(['/', '\\'])));
    }
    if cfg!(windows) && path.starts_with(['/', '\\']) {
        // OpenCode reads `/c/x` and `/mnt/c/x` as drive paths.
        return None;
    }
    Some(root.join(path))
}

/// Every file a patch names; `None` for a header this reader does not know.
fn patch_paths(patch: &str) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    for line in patch.lines().map(str::trim) {
        let Some(header) = line.strip_prefix("***") else {
            continue;
        };
        let header = header.trim();
        if matches!(header, "Begin Patch" | "End Patch" | "End of File") {
            continue;
        }
        let path = ["Add File:", "Delete File:", "Update File:", "Move to:"]
            .iter()
            .find_map(|kind| header.strip_prefix(kind))?
            .trim();
        if path.is_empty() {
            return None;
        }
        paths.push(path.to_string());
    }
    (!paths.is_empty()).then_some(paths)
}

#[cfg(test)]
#[path = "opencode_policy_tests.rs"]
mod tests;
