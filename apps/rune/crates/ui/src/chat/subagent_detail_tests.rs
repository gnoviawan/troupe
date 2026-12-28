//! The subagent detail's words (Wonder S11 to S14): the agent line, the workspace line and the
//! footer, as the React twin writes them.

use serde_json::json;

use super::subagent_detail::{footer_words, meta_line, workspace_line};
use super::subagents::{Status, reports_back};

fn tool(record: serde_json::Value) -> model::acp::types::Object {
    json!({ "toolCallId": "d1", "subagent": record }).as_object().cloned().expect("an object")
}

#[test]
fn the_agent_line_runs_elapsed_agent_role_model_tools_tokens_each_only_when_present() {
    let full = tool(json!({ "agent": { "name": "Claude Code" }, "role": "Explore", "model": "claude-sonnet-4.5", "usage": { "toolUses": 9, "totalTokens": 21_700 } }));
    assert_eq!(meta_line(&full, 2, Some("1m 18s".into()), Some("Codex")).as_deref(), Some("· 1m 18s · Claude Code · Explore · claude-sonnet-4.5 · 9 tools · 21.7k tok"));
    let bare = tool(json!({}));
    assert_eq!(meta_line(&bare, 0, None, None), None, "nothing to say, no dot");
    assert_eq!(meta_line(&bare, 1, None, Some("Codex")).as_deref(), Some("· Codex · 1 tool"), "a run with no child agent names the chat's");
}

#[test]
fn the_role_is_left_out_when_it_repeats_the_agent() {
    let same = tool(json!({ "agent": { "name": "OpenCode" }, "role": "OpenCode" }));
    assert_eq!(meta_line(&same, 0, Some("44s".into()), None).as_deref(), Some("· 44s · OpenCode"));
    let other = tool(json!({ "agent": { "name": "OpenCode" }, "role": "general" }));
    assert_eq!(meta_line(&other, 0, Some("44s".into()), None).as_deref(), Some("· 44s · OpenCode · general"));
}

#[test]
fn the_workspace_line_reads_a_worktree_a_folder_or_the_chats_own() {
    let (_, line) = workspace_line(Some(&json!({ "mode": "worktree", "branch": "rune-fold", "base": "dev", "path": "~/troupe/.worktrees/rune-fold" })));
    assert_eq!(line, "Worktree rune-fold from dev · ~/troupe/.worktrees/rune-fold");
    let (glyph, own) = workspace_line(Some(&json!({ "mode": "own" })));
    assert_eq!(own, "Runs in the chat's own folder.");
    assert_eq!(glyph.name, theme::icons::FOLDER.name);
    let (glyph, folder) = workspace_line(Some(&json!({ "path": "/w/sub" })));
    assert_eq!((folder.as_str(), glyph.name), ("/w/sub", theme::icons::FOLDER.name), "a plain folder keeps the folder glyph");
    assert_eq!(workspace_line(None).1, "Runs in the chat's own folder.", "no record names none");
    assert_eq!(workspace_line(Some(&json!({ "mode": "worktree", "branch": "b" }))).0.name, theme::icons::GIT_BRANCH.name);
}

#[test]
fn the_footer_says_where_the_result_goes_only_while_a_run_that_reports_here_works() {
    let foreground = tool(json!({ "background": false, "source": "acp-rfd" }));
    let background = tool(json!({ "background": true, "source": "acp-rfd" }));
    let orchestrated = tool(json!({ "background": true, "source": "orchestrated" }));
    let says = "You can't message it. It reports back to this chat when it finishes.";
    assert_eq!(footer_words(&foreground, Status::Running), says);
    assert_eq!(footer_words(&orchestrated, Status::Running), says, "an orchestrated run's settle card lands in the chat");
    assert_eq!(footer_words(&background, Status::Running), "You can't message it.", "a background launch reports to the agent");
    for settled in [Status::Done, Status::Failed, Status::Stopped] {
        assert_eq!(footer_words(&foreground, settled), "You can't message it.");
        assert!(!reports_back(&foreground, settled));
    }
}
