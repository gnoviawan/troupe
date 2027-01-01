use super::http_invoke_path_allowed;

#[test]
fn workspace_routes_are_allowed() {
    for path in [
        "/fs/read?path=%2Ftmp%2Fa.txt",
        "/fs/write",
        "/git/status",
        "/worktree/create",
        "/projects",
        "/projects/default",
        "/project/icon",
        "/search/content",
        "/github/context",
        "/skills",
        "/skills?projectRoot=%2Fhome%2Fu%2Fapp",
        "/skills/review",
        "/mcp-servers/call",
        "/mcp-servers/probe",
        "/mcp-servers/icons",
        "/mcp-servers/oauth/start",
        "/mcp-servers/oauth/complete",
        "/mcp-servers/oauth/status",
        "/mcp-servers/oauth/disconnect",
    ] {
        assert!(http_invoke_path_allowed(path), "{path}");
    }
}

#[test]
fn control_routes_and_odd_paths_are_refused() {
    for path in [
        "/server/config",
        "/server/devices/approve",
        "/api/auth/session",
        "/connect/link",
        "/host/agent-idle-window",
        "/acp/install",
        "/mcp-servers",
        "/mcp-servers/",
        "/mcp-servers/oauth",
        "/mcp-servers/oauth/",
        "/mcp-servers/oauth/tokens",
        "/mcp-servers/callx",
        "/mcp-servers/probes",
        "/mcp-servers/probe/../../server/config",
        "/oauth/callback?code=c&state=s",
        "/mcp-catalog/search",
        "/log/diagnostics",
        "/ws",
        "/health",
        "/projectsx",
        "/skills-index",
        "/skillsx",
        "/skills/../server/config",
        "/skills/%2e%2e",
        "fs/read",
        "/fs/../server/config",
        "/fs/./read",
        "/fs//read",
        "/fs/%2e%2e/server",
        "/fs\\read",
        "/fs/read#x",
        "",
    ] {
        assert!(!http_invoke_path_allowed(path), "{path}");
    }
}

/// The folders of `path` as the most generous server could read it: `%2e`, `%2f` and `%5c` decoded,
/// `\\` as `/`, `.` and `..` followed, and empty ones skipped.
fn read_generously(path: &str) -> Vec<String> {
    let route = path.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let route = route.replace("%2e", ".").replace("%2f", "/").replace("%5c", "/").replace('\\', "/");
    let mut folders = Vec::new();
    for folder in route.split('/') {
        match folder {
            "" | "." => {}
            ".." => drop(folders.pop()),
            _ => folders.push(folder.to_owned()),
        }
    }
    folders
}

/// Every path of up to four telling pieces after each of a few beginnings. If one led out of the
/// list, a device on the relay could reach how the host is run and who may sign in.
#[test]
fn no_spelling_of_a_path_leads_off_the_list() {
    const PIECES: [&str; 13] = ["/", ".", "..", "%2e", "%2F", "\\", "?", "#", "server", "oauth", "s", "call", "projects"];
    let listed = |folders: &[String]| {
        let names: Vec<&str> = folders.iter().map(String::as_str).collect();
        match names[..] {
            ["fs" | "projects" | "skills", ..] | ["mcp-servers", "call", ..] => true,
            ["mcp-servers", "oauth", "start" | "complete" | "status" | "disconnect", ..] => true,
            _ => false,
        }
    };
    let (mut paths, mut allowed) = (0u32, 0u32);
    for start in ["", "/fs", "/projects", "/skills", "/mcp-servers", "/mcp-servers/call"] {
        let mut last = vec![start.to_owned()];
        for _ in 0..4 {
            last = last.iter().flat_map(|path| PIECES.map(|piece| format!("{path}{piece}"))).collect();
            for path in &last {
                paths += 1;
                if http_invoke_path_allowed(path) {
                    allowed += 1;
                    assert!(path.starts_with('/') && listed(&read_generously(path)), "{path}");
                }
            }
        }
    }
    println!("{allowed} of {paths} paths are allowed");
    assert!(allowed > 5_000, "the test tries paths that are allowed");
}
