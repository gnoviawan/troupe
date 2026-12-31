use serde_json::{Value, json};

use super::*;

fn ready(ids: &[&str]) -> Value {
    let sessions: Vec<Value> = ids.iter().map(|id| json!({ "sessionId": id, "title": format!("Chat {id}") })).collect();
    json!({ "status": "ready", "agentId": "agent-1", "sessions": sessions })
}

fn listed(ids: &[&str]) -> ImportChats {
    let mut chats = ImportChats::default();
    let token = chats.open("/w/alpha", "p-a");
    chats.listed(token, Ok(&ready(ids)));
    chats
}

#[test]
fn texts_match_the_dialog() {
    assert_eq!(failure_text(Some("ACP_IMPORT_INCOMPLETE: replay ended early")), "Part of this chat's history could not be read.");
    assert_eq!(failure_text(Some("session/load Timed Out")), "The agent took too long to respond.");
    assert_eq!(failure_text(Some("no answer within 30s")), "The agent took too long to respond.");
    assert_eq!(
        failure_text(Some("ACP_IMPORT_STILL_LOADING: the agent has not finished an earlier load of this session")),
        "The agent is still loading this chat. Try again in a moment."
    );
    assert_eq!(failure_text(None), "This chat could not be imported.");
    assert_eq!(summary_text(Summary { imported: 2, failed: 0, skipped: 0 }), "2 imported");
    assert_eq!(summary_text(Summary { imported: 0, failed: 1, skipped: 3 }), "0 imported, 1 failed, 3 skipped");
    assert_eq!([import_label(0), import_label(1), import_label(4)], ["Import", "Import 1 chat", "Import 4 chats"]);
    assert_eq!([imported_toast(1), imported_toast(3)], ["Imported 1 chat", "Imported 3 chats"]);
    assert_eq!(title(Some("Claude Code")), "Import chats from Claude Code");
    assert_eq!(title(None), "Import chats");
}

#[test]
fn the_agent_is_the_pick_then_claude_then_the_composers_then_the_first() {
    let configs = |ids: &[&str]| ids.iter().map(|id| (id.to_string(), id.to_uppercase())).collect::<Vec<_>>();
    let all = configs(&["codex", CLAUDE_CONFIG_ID, "gemini"]);
    assert_eq!(config_id(&all, Some("gemini"), Some("codex")).as_deref(), Some("gemini"));
    assert_eq!(config_id(&all, Some("gone"), Some("codex")).as_deref(), Some(CLAUDE_CONFIG_ID));
    let no_claude = configs(&["codex", "gemini"]);
    assert_eq!(config_id(&no_claude, None, Some("gemini")).as_deref(), Some("gemini"));
    assert_eq!(config_id(&no_claude, None, None).as_deref(), Some("codex"));
    assert_eq!(config_id(&[], None, None), None);
}

#[test]
fn a_listing_shows_its_phase_and_an_older_answer_is_dropped() {
    let mut chats = ImportChats::default();
    let first = chats.open("/w/alpha", "p-a");
    assert_eq!(chats.phase, Some(Phase::Loading));
    assert_eq!(chats.footer_status(), None);
    let second = chats.pick_config("codex");
    chats.listed(first, Ok(&ready(&["stale"])));
    assert_eq!(chats.phase, Some(Phase::Loading), "the older listing never lands");
    chats.listed(second, Ok(&json!({ "status": "unsupported" })));
    assert_eq!(chats.phase, Some(Phase::Unsupported));
    let third = chats.begin_listing(true);
    chats.listed(third, Err("Error: agent exited"));
    assert_eq!(chats.phase, Some(Phase::Error("agent exited".into())));
    chats.close();
    let token = chats.listing;
    chats.listed(token, Ok(&ready(&["a"])));
    assert_eq!(chats.phase, None, "a closed dialog takes no answer");
}

#[test]
fn selection_toggles_and_select_all_follow_the_list() {
    let mut chats = listed(&["a", "b", "c"]);
    assert_eq!(chats.footer_status().as_deref(), Some("0 selected"));
    assert!(!chats.can_import());
    chats.toggle("b");
    assert_eq!(chats.all_state(), (false, true));
    assert_eq!(chats.primary_label(), "Import 1 chat");
    chats.select_all();
    assert_eq!(chats.all_state(), (true, false));
    assert_eq!(chats.footer_status().as_deref(), Some("3 selected"));
    chats.toggle("a");
    // A relisting keeps only what is still listed.
    let token = chats.begin_listing(false);
    chats.listed(token, Ok(&ready(&["b"])));
    assert_eq!(chats.selected.iter().map(String::as_str).collect::<Vec<_>>(), ["b"]);
    chats.clear_selection();
    assert_eq!(chats.all_state(), (false, false));
}

#[test]
fn a_full_run_closes_the_dialog() {
    let mut chats = listed(&["a", "b", "c"]);
    chats.toggle("a");
    chats.toggle("c");
    let (agent, chosen) = chats.start_import().expect("a run");
    assert_eq!(agent, "agent-1");
    assert_eq!(chosen.iter().map(session_id).collect::<Vec<_>>(), ["a", "c"]);
    assert_eq!(chats.footer_status().as_deref(), Some("Importing 1 of 2…"));
    assert_eq!([chats.row_run("a"), chats.row_run("b"), chats.row_run("c")], [RowRun::InFlight, RowRun::Outside, RowRun::Queued]);
    chats.toggle("b");
    assert!(!chats.selected.contains("b"), "the selection is locked while importing");
    chats.progressed(1, &json!({ "sessionId": "a", "status": "imported" }));
    assert_eq!(chats.footer_status().as_deref(), Some("Importing 2 of 2…"));
    assert_eq!([chats.row_run("a"), chats.row_run("c")], [RowRun::Done, RowRun::InFlight]);
    chats.progressed(2, &json!({ "sessionId": "c", "status": "duplicate" }));
    let done = chats.finish(Some(&json!([{ "sessionId": "a", "status": "imported" }, { "sessionId": "c", "status": "duplicate" }])));
    assert_eq!(done, Finished { imported: 1, close: true, relist: false, failures: vec![] });
    assert!(!chats.importing);
}

#[test]
fn a_run_with_failures_keeps_them_listed_with_their_reason() {
    let mut chats = listed(&["a", "b"]);
    chats.select_all();
    chats.start_import();
    chats.progressed(1, &json!({ "sessionId": "a", "status": "imported" }));
    chats.progressed(2, &json!({ "sessionId": "b", "status": "failed", "message": "ACP_IMPORT_INCOMPLETE: x" }));
    let done = chats.finish(Some(&json!([])));
    assert_eq!(done.imported, 1);
    assert!(!done.close && done.relist);
    assert_eq!(done.failures, vec![("b".to_owned(), "ACP_IMPORT_INCOMPLETE: x".to_owned())]);
    assert_eq!(chats.sessions().iter().map(session_id).collect::<Vec<_>>(), ["b"], "the imported chat leaves the list");
    assert_eq!(chats.row_errors.get("b").map(String::as_str), Some("Part of this chat's history could not be read."));
    assert_eq!(chats.footer_status().as_deref(), Some("1 imported, 1 failed"));
    assert_eq!(chats.primary_label(), "Try again");
}

#[test]
fn a_stopped_run_counts_the_rest_as_skipped() {
    let mut chats = listed(&["a", "b", "c"]);
    chats.select_all();
    chats.start_import();
    chats.request_stop();
    assert_eq!(chats.footer_status().as_deref(), Some("Stopping after this chat…"));
    chats.progressed(1, &json!({ "sessionId": "a", "status": "imported" }));
    let done = chats.finish(Some(&json!([{ "sessionId": "a", "status": "imported" }])));
    assert!(done.relist);
    assert_eq!(chats.summary, Some(Summary { imported: 1, failed: 0, skipped: 2 }));
    assert!(!chats.stopping);
}

#[test]
fn a_run_that_failed_whole_fails_every_unfinished_chat() {
    let mut chats = listed(&["a", "b"]);
    chats.select_all();
    chats.start_import();
    chats.finish(None);
    assert_eq!(chats.summary, Some(Summary { imported: 0, failed: 2, skipped: 0 }));
    assert_eq!(chats.row_errors.get("a").map(String::as_str), Some("This chat could not be imported."));
}

#[test]
fn times_read_like_the_chat_rows() {
    // 2026-12-01 15:30 UTC.
    let now = 1_796_139_000_000.0;
    let hour = 3_600_000.0;
    assert_eq!(short_time(Some(now - 20_000.0), now, 0), "Just now");
    assert_eq!(short_time(Some(now - 9.0 * 60_000.0), now, 0), "9m ago");
    assert_eq!(short_time(Some(now - 3.0 * hour), now, 0), "3h ago");
    assert_eq!(short_time(Some(now - 20.0 * hour), now, 0), "Yesterday");
    assert_eq!(short_time(Some(now - 30.0 * 24.0 * hour), now, 0), "Nov 1");
    assert_eq!(short_time(Some(now - 400.0 * 24.0 * hour), now, 0), "Oct 27, 2025");
    assert_eq!(short_time(None, now, 0), "");
    assert_eq!(full_time(Some(now - hour), now, 0), "Today, 2:30 PM");
    assert_eq!(full_time(Some(now - 20.0 * hour), now, 0), "Yesterday, 7:30 PM");
    assert_eq!(full_time(Some(now - 30.0 * 24.0 * hour), now, 0), "Nov 1, 3:30 PM");
    // Seven hours east, 15:30 UTC is 22:30 local, and 20 hours back is 02:30 the same day.
    assert_eq!(full_time(Some(now - 20.0 * hour), now, 420), "Today, 2:30 AM");
    let untitled = json!({ "sessionId": "a", "updatedAt": "2026-12-01T14:30:00Z" });
    assert_eq!(row_time(&untitled, now, 0), "Today, 2:30 PM");
    let titled = json!({ "sessionId": "a", "title": " Fix it ", "updatedAt": "2026-12-01T14:30:00Z" });
    assert_eq!(row_time(&titled, now, 0), "1h ago");
    assert_eq!(session_title(&titled).as_deref(), Some("Fix it"));
}
