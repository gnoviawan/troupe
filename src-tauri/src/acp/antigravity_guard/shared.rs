//! The other two rule lists `/permissions` of the Antigravity CLI edits: the
//! rules shared with the Antigravity app (`<gemini dir>/config/config.json`)
//! and those of the CLI's default project (`config/projects/<id>.json`).
//! `agy acp` merges both with the rules of `settings.json`.

use std::path::Path;

use serde_json::Value;

use super::{read_file, Refusal, Rules, BOM};

const DEFAULT_PROJECT: &str = "default-cli-project";

/// Add the shared rules and those of the default project to `rules`.
/// `cli` is the folder of `settings.json`.
pub(super) fn add_rules(gemini: &Path, cli: &Path, rules: &mut Rules) -> Result<(), Refusal> {
    let config = gemini.join("config");
    if let Some(shared) = read_json(&config.join("config.json"))? {
        for settings in fields(&shared, "userSettings", "user_settings") {
            for grants in fields(
                settings,
                "globalPermissionGrants",
                "global_permission_grants",
            ) {
                add(grants, rules);
            }
        }
    }
    let cached = read_file(&cli.join("cache").join("default_project_id.txt"))?
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|id| id.trim().to_string())
        .filter(|id| is_plain_name(id));
    let project = cached.as_deref().unwrap_or(DEFAULT_PROJECT);
    let file = config.join("projects").join(format!("{project}.json"));
    if let Some(project) = read_json(&file)? {
        for outer in fields(&project, "permissionGrants", "permission_grants") {
            for grants in fields(outer, "permissionGrants", "permission_grants") {
                add(grants, rules);
            }
        }
    }
    Ok(())
}

fn is_plain_name(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A file the CLI itself ignores when it is no JSON.
fn read_json(path: &Path) -> Result<Option<Value>, Refusal> {
    let Some(bytes) = read_file(path)? else {
        return Ok(None);
    };
    let bytes = bytes.strip_prefix(BOM).unwrap_or(&bytes);
    let parsed = serde_json::from_slice(bytes).ok();
    if parsed.is_none() && !bytes.iter().all(u8::is_ascii_whitespace) {
        log::info!("[acp-antigravity] skipped a shared settings file that is not JSON");
    }
    Ok(parsed)
}

/// A protobuf JSON field under either of its spellings.
fn fields<'a>(value: &'a Value, camel: &str, snake: &str) -> impl Iterator<Item = &'a Value> {
    [value.get(camel), value.get(snake)].into_iter().flatten()
}

fn add(grants: &Value, rules: &mut Rules) {
    let list = |key: &str| {
        grants
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
    };
    rules.allow.extend(list("allow"));
    rules.over.extend(list("ask").chain(list("deny")));
}
