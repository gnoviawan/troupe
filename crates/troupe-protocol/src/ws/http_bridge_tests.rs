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
        "/mcp-servers/probe",
        "/mcp-servers/icons",
        "/mcp-servers/oauth/start",
        "/mcp-servers/callx",
        "/mcp-servers/call/../probe",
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
