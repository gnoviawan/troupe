//! The MCP servers of a new or resumed session, as v2 wants them. An agent
//! refuses the whole session for one server it cannot take, so such a server
//! stays out.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use super::Agent;

/// The program a bare command name stands for, as the agent would find it. The
/// second argument is the `PATH` the server sets for itself.
pub(crate) type FindProgram = Arc<dyn Fn(&str, Option<&str>) -> Option<PathBuf> + Send + Sync>;

pub(super) fn servers_to_v2(params: &mut Value, agent: Agent, find: &FindProgram) {
    let cwd = params["cwd"].as_str().unwrap_or_default().to_owned();
    let servers = params.as_object_mut();
    let servers = servers.and_then(|params| params.get_mut("mcpServers"));
    let Some(servers) = servers.and_then(Value::as_array_mut) else {
        return;
    };
    let mut names = HashSet::new();
    servers.retain_mut(|server| {
        let name = server["name"].as_str().unwrap_or_default().to_owned();
        let problem = match server["type"].as_str() {
            None | Some("stdio") if agent.takes_stdio_mcp => {
                server["type"] = json!("stdio");
                name_program(server, &cwd, find).err()
            }
            Some("http") if agent.takes_http_mcp => None,
            _ => Some("the agent does not take its transport"),
        };
        let problem =
            problem.or_else(|| (!names.insert(name.clone())).then_some("another one has its name"));
        if let Some(problem) = problem {
            log::warn!("[acp-v2] MCP server {name:?} left out: {problem}");
        }
        problem.is_none()
    });
}

/// v2 takes only the full path of a stdio server's program.
fn name_program(server: &mut Value, cwd: &str, find: &FindProgram) -> Result<(), &'static str> {
    let command = server["command"].as_str().unwrap_or_default();
    let found = if command.contains(std::path::is_separator) {
        Some(Path::new(cwd).join(command))
    } else {
        let env = server["env"].as_array().into_iter().flatten();
        let path = env
            .filter(|entry| is_path(&entry["name"]))
            .find_map(|entry| entry["value"].as_str());
        find(command, path)
    };
    let found = found.filter(|path| path.has_root());
    let found = found.ok_or("its program was not found")?;
    server["command"] = json!(found.to_string_lossy());
    Ok(())
}

fn is_path(name: &Value) -> bool {
    name.as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("PATH"))
}
