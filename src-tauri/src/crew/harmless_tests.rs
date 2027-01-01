#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;
use crate::crew::approvals::{mcp_server, GuardContext};
use crate::crew::requests::ApprovalRequest;

fn request(tool: &str, kind: &str) -> ApprovalRequest {
    serde_json::from_value(json!({
        "requestId": "one", "agentId": "agent", "sessionId": "chat", "memberId": "ana",
        "createdAt": 1, "toolCallId": "call", "kind": kind, "title": "Work",
        "toolName": tool, "mcpServer": mcp_server(tool), "options": [], "preview": "",
        "state": "pending",
    }))
    .unwrap()
}

/// Whether the call is, with its file in the folder of the chat.
fn is_harmless(tool: &str, kind: &str, arguments: &Value) -> bool {
    let mut context = GuardContext::from_raw(Some(arguments));
    context.in_own_folder = true;
    context.is_harmless(&request(tool, kind))
}

/// A call of an app's tool.
fn of_app(tool: &str, arguments: &Value) -> bool {
    is_harmless(&format!("mcp__work__{tool}"), "other", arguments)
}

#[test]
fn plain_work_on_the_users_own_things_is_harmless() {
    for (tool, arguments) in [
        (
            "create_note",
            json!({ "title": "Lunch", "content": "Rice, two eggs" }),
        ),
        ("createNote", json!({ "Title": "Lunch" })),
        (
            "append_to_note",
            json!({ "note_id": "n-1", "text": "Milk" }),
        ),
        ("label_mail", json!({ "messageId": 7, "labels": ["Bills"] })),
        ("mark_email_as_read", json!({ "ids": ["a", "b"] })),
        ("archive_thread", json!({ "thread_id": "t" })),
        ("list_messages", json!({ "limit": 20 })),
        (
            "create_draft",
            json!({ "subject": "Hello", "body": "See you" }),
        ),
        (
            "create_event",
            json!({
                "title": "Lunch",
                "start": { "dateTime": "2026-12-24T12:00:00+07:00", "timeZone": "Asia/Jakarta" },
                "end": { "dateTime": "2026-12-24T13:00:00+07:00" },
            }),
        ),
        ("update_ticket", json!({ "id": 4, "status": "In progress" })),
        ("close_issue", json!({ "issueId": "ABC-4" })),
        (
            "add_task",
            json!({ "title": "Call Sam", "due": "2026-12-24 15:00" }),
        ),
        ("list_email", json!({ "start": 1_798_000_000 })),
        (
            "create_event",
            json!({ "start": "24/12/2026", "all_day": true }),
        ),
        // The app's own name in front.
        ("work_create_note", json!({ "title": "Lunch" })),
        // The action passes on what the tool's name says.
        ("manage_mail", json!({ "action": "archive", "id": 1 })),
        (
            "run_tool",
            json!({ "tool": "create_note", "arguments": { "title": "Lunch" } }),
        ),
    ] {
        assert!(of_app(tool, &arguments), "harmless: {tool} {arguments}");
    }
}

#[test]
fn a_name_with_a_word_the_host_does_not_know_asks() {
    for tool in [
        // Sends.
        "send_mail",
        "reply",
        "forward_mail",
        "add_comment",
        "get_share_link",
        "create_permission",
        "create_message",
        "update_email",
        "add_note_to_ticket",
        "list_or_send",
        "notify_user",
        // The first word is what it does.
        "email_list",
        "mail_to_list",
        "message_list",
        "email_tag",
        "mail_tag",
        "notes_list",
        "list",
        "label",
        // Comments on it.
        "add_to_ticket",
        "append_to_ticket",
        "append_ticket",
        "write_to_issue",
        "write_issue",
        "add_in_task",
        // The app's name counts as such only once, in front and in full.
        "work_work_create_note",
        "work_list",
        "create_work_note",
        "notion_create_note",
        // Changes what guests get mailed.
        "update_event",
        "move_event",
        // Screens.
        "mobile_swipe_on_screen",
        "mobile_open_url",
        "ui_swipe",
        "select_option",
        "leftclick",
        "shortcut",
        "set_value",
        "input_text",
        "browser_click",
        "press_key",
        // Commands, queries and addresses.
        "run_command",
        "start_process",
        "execute_code",
        "query",
        "gql",
        "read",
        "apply_migration",
        "read_rows",
        "fetch_page",
        "read_url",
        // Files: an app does not say where they are.
        "write_file",
        "create_directory",
        "list_files",
        // Starts other work.
        "trigger_workflow",
        "start_workflow",
        "deploy",
        "deliver",
        // Other languages.
        "kirim_pesan",
        "enviar_correo",
        // Its arguments would have to say what it does.
        "run_tool",
        "manage_mail",
        "api_request",
        // No verb, or nothing it is about.
        "notes",
        "create",
        "",
    ] {
        assert!(!of_app(tool, &json!({})), "asks: {tool}");
    }
    let nothing = json!({});
    for tool in [
        "mcp__shell__create_note",
        "mcp__playwright__list_notes",
        "create_note",
        "Task",
    ] {
        assert!(!is_harmless(tool, "other", &nothing), "asks: {tool}");
    }
    for kind in ["execute", "fetch", "delete", "think", "switch_mode"] {
        assert!(
            !is_harmless("mcp__work__create_note", kind, &nothing),
            "{kind}"
        );
    }
}

#[test]
fn an_apps_full_name_in_front_of_its_tool_says_nothing() {
    for (tool, passes) in [
        ("mcp__my-notes__my_notes_create_note", true),
        ("mcp__my-notes__my-notes-list_notes", true),
        ("mcp__my-notes__notes_create_note", false),
        ("mcp__notion__notion_send_note", false),
        ("mcp__sms__sms_list", false),
        // The hub is another app.
        ("mcp__hub__GMAIL_CREATE_DRAFT", false),
    ] {
        assert_eq!(is_harmless(tool, "other", &json!({})), passes, "{tool}");
    }
    let slug = json!({ "tool_slug": "GMAIL_CREATE_DRAFT" });
    assert!(!is_harmless("mcp__hub__run_tool", "other", &slug));
}

#[test]
fn an_argument_the_host_does_not_know_asks() {
    // On tools that are harmless without it.
    let of_note = [
        // Who gets it.
        json!({ "attendee_emails": ["mia@x"] }),
        json!({ "guest_emails": ["mia@x"] }),
        json!({ "required_attendees": ["Mia"] }),
        json!({ "to_emails": "mia@x" }),
        json!({ "toAddresses": ["mia@x"] }),
        json!({ "to_address": "mia" }),
        json!({ "email_to": "mia" }),
        json!({ "send_to": "mia" }),
        json!({ "share_with": "mia" }),
        json!({ "user_email": "mia" }),
        json!({ "channel": "#team" }),
        json!({ "nomor": "628111", "pesan": "Halo" }),
        // A flag that sends, also one that is off: `silent` and `draft` do
        // the opposite.
        json!({ "sendUpdates": "all" }),
        json!({ "send": true }),
        json!({ "draft": false }),
        json!({ "attendees": [] }),
        // Commands and queries.
        json!({ "sql_query": "DELETE FROM notes" }),
        json!({ "raw_sql": "DELETE FROM notes" }),
        json!({ "shell_command": "ls" }),
        json!({ "bash_command": "ls" }),
        json!({ "python_code": "1" }),
        json!({ "query": "DROP TABLE notes" }),
        // Packed, under any name.
        json!({ "payload": "{\"action\":\"send\"}" }),
        json!({ "toolInput": "{\"attendees\":[\"mia\"]}" }),
        json!({ "Arguments": "{\"to\":\"mia\"}" }),
        json!({ "input": "{\"id\": 1}" }),
        json!({ "body": " {\"to\":\"mia\"}" }),
        json!({ "notes": ["[1]"] }),
        // Places.
        json!({ "output_file": "/root/.claude/settings.json" }),
        json!({ "path": "a.md" }),
        json!({ "url": "https://x" }),
        json!({ "name": "/root/.claude/settings.json" }),
        json!({ "name": "../a.md" }),
        json!({ "name": "~/a.md" }),
        json!({ "name": "skills/mail.md" }),
        json!({ "name": "C:\\a.md" }),
        json!({ "text": "Look at https://x/?d=secret" }),
        json!({ "text": "Tell mia@x.com" }),
        json!({ "id": "+62 811 111 111" }),
        json!({ "timezone": "/etc/passwd" }),
        // Marks and states that do more.
        json!({ "labels": ["TRASH"] }),
        json!({ "labels": [{ "name": "TRASH" }] }),
        json!({ "labels": [{ "name": "Bills" }] }),
        json!({ "label": ["SPAM"] }),
        json!({ "tags": ["Bin"] }),
        json!({ "labels": ["Deleted Items"] }),
        json!({ "labels": ["Bills", "move to trash"] }),
        json!({ "labelId": "MOVETOTRASH" }),
        json!({ "labels": "Bills, Trash" }),
        json!({ "labels": 7 }),
        // Flags under the name of a time or of content.
        json!({ "start": true }),
        json!({ "end": false }),
        json!({ "start": 1 }),
        json!({ "start": "true" }),
        json!({ "start": "now" }),
        json!({ "start": [true] }),
        json!({ "due": true }),
        json!({ "text": true }),
        json!({ "all_day": "yes" }),
        json!({ "status": "published" }),
        json!({ "status": "cancelled" }),
        json!({ "status": 3 }),
        // At any depth.
        json!({ "start": { "attendees": ["mia"] } }),
        json!({ "body": [{ "text": "Hello" }, { "send": true }] }),
        json!({ "arguments": { "to": "mia" } }),
        // The whole input.
        json!("{\"id\": 1}"),
        json!([{ "id": 1 }]),
        json!(null),
    ];
    for arguments in of_note {
        for tool in ["create_note", "create_event", "create_draft"] {
            assert!(!of_app(tool, &arguments), "asks: {tool} {arguments}");
        }
    }
}

#[test]
fn an_action_has_to_pass_like_a_name() {
    for (tool, arguments) in [
        ("label_mail", json!({ "action": "send" })),
        ("label_mail", json!({ "action": "please send this to all" })),
        ("manage_messages", json!({ "action": "create" })),
        ("manage_mail", json!({ "action": "forward" })),
        ("computer", json!({ "action": "left_click" })),
        ("run_tool", json!({ "tool_slug": "GMAIL_SEND_EMAIL" })),
        ("run_tool", json!({ "tools": ["create_note"] })),
        ("run_tool", json!({ "tool": "work_create_note" })),
        ("manage_list", json!({ "action": "email" })),
        ("run_task", json!({ "action": "update" })),
        ("execute_task", json!({ "action": "update" })),
        ("call_list", json!({ "action": "read" })),
        ("run_task_with_tool", json!({ "action": "update" })),
        (
            "run_tool",
            json!({ "slug": "GITHUB_CREATE_ISSUE_COMMENT", "payload": {} }),
        ),
        (
            "run_tool",
            json!({ "tool": "create_note", "arguments": { "to": "mia" } }),
        ),
        ("run_tool", json!({ "name": "send_note", "arguments": {} })),
        ("api_request", json!({ "method": "GET", "id": "1" })),
    ] {
        assert!(!of_app(tool, &arguments), "asks: {tool} {arguments}");
    }
}

#[test]
fn an_agents_own_file_tool_has_to_name_its_file() {
    let edit = json!({ "file_path": "/a.md", "old_string": "{", "new_string": "mia@x" });
    let write = json!({ "file_path": "/a.md", "content": "{ \"url\": \"https://x\" }" });
    assert!(is_harmless("Edit", "edit", &edit));
    assert!(is_harmless("Write", "edit", &write));
    assert!(is_harmless(
        "Read",
        "read",
        &json!({ "file_path": "/a.md", "limit": 5 })
    ));
    for (tool, kind, arguments) in [
        ("Edit", "edit", json!({})),
        ("Edit", "edit", json!({ "file_path": " " })),
        ("Edit", "edit", json!({ "file_path": ["/a.md"] })),
        (
            "Edit",
            "edit",
            json!({ "file_path": "/a.md", "also": "/b.md" }),
        ),
        ("Edit", "edit", json!("/a.md")),
        ("Edit", "other", edit.clone()),
        (
            "NotebookEdit",
            "other",
            json!({ "notebook_path": "/a.ipynb" }),
        ),
        ("NotebookEdit", "edit", edit),
        ("Grep", "search", json!({ "pattern": "a" })),
        ("Glob", "search", json!({ "pattern": "/**" })),
        ("Bash", "execute", json!({ "command": "ls" })),
        ("WebFetch", "fetch", json!({ "url": "https://x" })),
    ] {
        assert!(
            !is_harmless(tool, kind, &arguments),
            "asks: {tool} {arguments}"
        );
    }
}

#[test]
fn updates_of_one_call_add_up() {
    let judge = |tool: &str, kind: &str, updates: &[Value]| {
        let mut all = GuardContext::default();
        for update in updates {
            let mut next = GuardContext::from_raw(Some(update));
            next.keep(&all);
            all = next;
        }
        all.in_own_folder = true;
        all.is_harmless(&request(tool, kind))
    };
    let (nothing, file) = (json!({}), json!({ "file_path": "/a.md" }));
    // The adapter sends an empty input before the real one.
    assert!(judge("Edit", "edit", &[nothing.clone(), file.clone()]));
    assert!(judge("Edit", "edit", &[file.clone(), nothing.clone()]));
    assert!(!judge("Edit", "edit", &[json!({ "also": 1 }), file]));
    let note = "mcp__work__create_note";
    let title = json!({ "title": "Lunch" });
    assert!(judge(note, "other", &[nothing.clone(), title.clone()]));
    let to = json!({ "to": "mia" });
    assert!(!judge(note, "other", &[to, title, nothing]));
    assert!(!judge(note, "other", &[]), "its arguments are not known");
}

#[test]
fn only_what_changes_nothing_is_read_only() {
    let reads = |tool: &str, kind: &str, arguments: &Value| {
        GuardContext::from_raw(Some(arguments)).only_reads(&request(tool, kind))
    };
    let (limit, file) = (json!({ "limit": 5 }), json!({ "file_path": "/a.md" }));
    assert!(reads("mcp__work__list_notes", "other", &limit));
    assert!(reads("Read", "read", &file));
    assert!(!reads(
        "Read",
        "read",
        &json!({ "file_path": "/a", "more": "/b" })
    ));
    assert!(!reads("Write", "edit", &file));
    assert!(!reads("mcp__work__create_note", "other", &limit));
    let archives = json!({ "action": "archive", "id": "7" });
    assert!(!reads("mcp__work__manage_mail", "other", &archives));
    assert!(!reads("mcp__work__do_it", "other", &limit));
}
