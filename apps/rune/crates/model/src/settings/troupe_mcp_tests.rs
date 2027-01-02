use serde_json::json;

use super::*;

fn status(same_computer: bool) -> Status {
    serde_json::from_value(json!({
        "enabled": true,
        "allowApprovals": false,
        "port": 47821,
        "path": "/mcp",
        "local": { "port": 47822, "fellBack": true, "error": null, "helperCommand": "/home/u/.troupe/bin/troupe mcp" },
        "clients": [{
            "id": "client-1", "name": "claude-code", "version": "2.4.1", "transport": "local",
            "address": null, "firstSeenMs": 0, "lastSeenMs": 60000, "active": true,
            "toolCalls": 1, "lastTool": "list_projects"
        }],
        "activity": [
            { "atMs": 60000, "clientId": "client-1", "clientName": "claude-code", "tool": "get_thread_status", "threadId": "chat-1", "ok": false },
            { "atMs": 0, "clientId": "client-1", "clientName": "claude-code", "tool": "list_projects", "threadId": null, "ok": true }
        ],
        "canChange": true,
        "sameComputer": same_computer
    }))
    .expect("the host's status parses")
}

#[test]
fn the_prompt_never_holds_the_token() {
    let local = connect_prompt(&Target::Local("/home/u/.troupe/bin/troupe mcp"));
    assert!(local.starts_with("Connect yourself to my Troupe app with MCP, then check it works.\n\nName:     troupe-app\nCommand:  /home/u/.troupe/bin/troupe mcp\n\n1. Add it"));
    let remote = connect_prompt(&Target::Remote("https://troupe.example/mcp"));
    assert!(remote.contains("Name:     troupe-app\nURL:      https://troupe.example/mcp"));
    assert!(remote.contains("TROUPE_TOKEN env variable"));
}

#[test]
fn the_endpoint_follows_where_this_device_is() {
    let here = status(true);
    assert_eq!(endpoint_url(&here, "https://ignored"), Some("http://127.0.0.1:47822/mcp".to_owned()));
    assert_eq!(endpoint_meta(&here), "Local only · port 47822");
    assert_eq!(listening_words(&here), "Listening on this computer");

    let away = status(false);
    assert_eq!(endpoint_url(&away, "https://troupe.example/"), Some("https://troupe.example/mcp".to_owned()));
    assert_eq!(endpoint_url(&away, ""), None);
    assert_eq!(endpoint_meta(&away), "This server");
    assert_eq!(listening_words(&away), "Listening on this server");

    let mut failed = status(true);
    failed.local.as_mut().expect("local").error = Some("Ports are taken".into());
    assert_eq!(listening_words(&failed), "Not listening");
    failed.enabled = false;
    assert_eq!(listening_words(&failed), "Off");
}

#[test]
fn words_match_the_react_page() {
    let s = status(true);
    assert_eq!(initials("claude-code"), "CC");
    assert_eq!(initials("cursor"), "Cu");
    assert_eq!(initials(""), "?");
    assert_eq!(tool_label("get_thread_status"), "Checked status");
    assert_eq!(tool_label("something_new"), "something_new");
    assert_eq!(calls(1), "1 call");
    assert_eq!(calls(3), "3 calls");
    assert_eq!(clients_summary(&[]), None);
    let mut two = s.clients.clone();
    two.push(Client { id: "c2".into(), active: false, ..s.clients[0].clone() });
    assert_eq!(clients_summary(&two).as_deref(), Some("1 active · 1 idle"));
    assert_eq!(client_where(&s.clients[0], |_| "4:30 AM".into()), "This computer · since 4:30 AM");
    let remote = Client { transport: Transport::Remote, address: Some("10.0.0.2".into()), active: false, ..s.clients[0].clone() };
    assert_eq!(client_where(&remote, |_| "4:31 AM".into()), "Remote · 10.0.0.2 · last seen 4:31 AM");
    assert_eq!(verified_call(&s.activity).map(|a| a.tool.as_str()), Some("list_projects"));
}

#[test]
fn an_older_host_without_the_per_caller_fields_still_parses() {
    let old: Status = serde_json::from_value(json!({
        "enabled": false, "allowApprovals": false, "port": 47821, "path": "/mcp", "local": null
    }))
    .expect("parses");
    assert!(old.can_change && !old.same_computer && old.clients.is_empty());
}
