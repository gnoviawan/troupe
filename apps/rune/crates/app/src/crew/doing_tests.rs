use serde_json::json;

use super::*;

fn tool(value: Value) -> Object {
    serde_json::from_value(value).expect("a tool call")
}

#[test]
fn a_call_that_runs_reads_as_a_colleague_would_say_it() {
    for (call, words) in [
        (json!({"title": "mcp__gmail__search_messages", "kind": "other"}), "reading Gmail"),
        (json!({"title": "mcp__gmail__send_message", "kind": "other"}), "using Gmail"),
        (json!({"title": "mcp__github__list_issues", "kind": "other"}), "reading GitHub"),
        (json!({"title": "Sheets · read Stock!A1:F40", "kind": "read"}), "reading Sheets"),
        (json!({"title": "Skill · tone-of-voice", "kind": "other"}), "working"),
        (json!({"title": "git push --force", "kind": "execute"}), "running a command"),
        (json!({"title": "Something new", "kind": "of a newer host"}), "working"),
        (json!({"title": "mcp__troupe__crew_look_back", "kind": "other"}), "looking through earlier work"),
        (json!({"title": "mcp__troupe__crew_skill_save", "kind": "other"}), "writing down how to do it"),
        (json!({"title": "mcp__troupe__crew_team_propose", "kind": "other"}), "putting a team together"),
        (json!({"title": "mcp__troupe__crew_note_change", "kind": "other"}), "updating notes"),
        // An AI can call the same thing a file.
        (json!({"title": "mcp__troupe__crew_skill_read", "kind": "read"}), "looking up how to do it"),
        (json!({}), "working"),
    ] {
        assert_eq!(call_words(&tool(call.clone())), words, "{call}");
    }
}

#[test]
fn a_step_never_shows_the_name_a_machine_gave_it() {
    for (call, words) in [
        (json!({"title": "mcp__gmail__search_messages", "status": "completed"}), "Gmail · Search messages"),
        (json!({"title": "Label 3 emails as Customers", "status": "completed"}), "Label 3 emails as Customers"),
        (json!({"title": "mcp__troupe__crew_skill_read", "status": "completed"}), "Looked up how to do it"),
        (json!({"title": "mcp__troupe__crew_skill_save", "status": "completed"}), "Wrote down how to do it"),
        (json!({"title": "mcp__troupe__crew_team_propose", "status": "completed"}), "Suggested a team"),
        (json!({"title": "mcp__troupe__crew_note_change", "status": "completed"}), "Updated notes"),
        (json!({"title": "mcp__troupe__subagent_wait", "status": "completed"}), "Waited for helper"),
        (json!({"title": "mcp__troupe__subagent_start", "rawInput": {"title": "Test my sub-agent"}, "status": "completed"}), "Started helper Test my sub-agent"),
        (json!({"status": "completed"}), "Used a tool"),
    ] {
        assert_eq!(step_title(&tool(call.clone())), words, "{call}");
    }
}
