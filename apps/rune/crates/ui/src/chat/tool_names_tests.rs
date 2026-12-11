//! Replays `tools/parity/vectors/out/tool-call/tool-call.json`, which the renderer's
//! `describeToolCall`, `toolIconName`, `prettyPrintsJson`, `prettyJsonResult`, `askUserAnswer`,
//! `askUserAnswerLine` and `subagentStartRunId` recorded.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::tool_call::{PRETTY_JSON_MAX_ADDED, PRETTY_JSON_MAX_DEPTH, Summary, describe, icon_name, pretty_json, pretty_prints_json};
use super::tool_names::{ToolName, external_mcp_server, human_title, tool_call_name};
use super::tool_results::{AskUserAnswer, ask_user_answer, ask_user_answer_line, subagent_start_run_id};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn vectors() -> Value {
    let path = repo_root().join("tools/parity/vectors/out/tool-call/tool-call.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("tool call vectors")
}

fn obj(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}

#[test]
fn rows_read_as_the_renderer_recorded() {
    let vectors = vectors();
    let calls = vectors["calls"].as_array().expect("calls");
    assert!(calls.len() >= 20, "too few tool call vectors");
    for case in calls {
        let name = case["name"].as_str().unwrap();
        let tool = obj(case["call"].clone());
        let want = &case["summary"];
        let stat = want.get("diffStat").and_then(|s| Some((s.get("added")?.as_u64()? as usize, s.get("removed")?.as_u64()? as usize)));
        let expected = Summary {
            verb: want["verb"].as_str().unwrap().to_owned(),
            primary: want["primary"].as_str().unwrap().to_owned(),
            detail: want["detail"].as_str().map(str::to_owned),
            diff_stat: stat,
        };
        assert_eq!(describe(&tool), expected, "{name}");
        assert_eq!(icon_name(&tool), case["icon"].as_str().unwrap(), "{name}");
        assert_eq!(pretty_prints_json(&tool), case["prettyJson"].as_bool().unwrap(), "{name}");
        let answer = case["answer"].as_object().map(|a| AskUserAnswer {
            answers: a["answers"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
            free_text: a["freeText"].as_str().map(str::to_owned),
            cancelled: a["cancelled"].as_bool().unwrap(),
        });
        assert_eq!(ask_user_answer(&tool), answer, "{name}");
        assert_eq!(ask_user_answer_line(answer.as_ref()).as_deref(), case["answerLine"].as_str(), "{name}");
        assert_eq!(subagent_start_run_id(&tool).as_deref(), case["subagentRun"].as_str(), "{name}");
    }
}

#[test]
fn json_results_print_as_the_renderer_recorded() {
    for case in vectors()["json"].as_array().expect("json") {
        let text = case["text"].as_str().unwrap();
        assert_eq!(pretty_json(text).as_deref(), case["pretty"].as_str(), "{text:?}");
    }
}

#[test]
fn vectors_are_not_older_than_the_renderer() {
    let stale: Vec<String> = vectors()["sources"]
        .as_object()
        .expect("sources")
        .iter()
        .filter(|(path, recorded)| {
            let text = std::fs::read_to_string(repo_root().join(path)).unwrap().replace("\r\n", "\n");
            let hash: String = Sha1::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
            hash != recorded.as_str().unwrap_or_default()
        })
        .map(|(path, _)| path.clone())
        .collect();
    assert!(
        stale.is_empty(),
        "TypeScript changed after the tool call vectors were recorded; rerun \
         `RECORD_VECTORS=1 bun run test tools/parity/vectors` and port the change:\n{}",
        stale.join("\n")
    );
}

#[test]
fn claude_meta_names_the_tool_before_the_title() {
    let tool = obj(json!({ "toolCallId": "t", "title": "mcp__github__x_y", "_meta": { "claudeCode": { "toolName": "mcp__troupe__ask_user" } } }));
    assert_eq!(tool_call_name(&tool), Some(ToolName { server: Some("troupe".into()), tool: "ask_user".into(), loose: false }));
}

#[test]
fn a_kinded_call_keeps_its_kind_title() {
    let read = obj(json!({ "toolCallId": "t", "kind": "read", "title": "mcp__troupe__ask_user", "rawInput": { "path": "a.rs" } }));
    assert_eq!(describe(&read).primary, "a.rs");
    assert!(human_title(&obj(json!({ "toolCallId": "t", "title": "Note: done" })), false).is_none());
}

#[test]
fn deep_and_huge_json_never_panics() {
    // Past `PRETTY_JSON_MAX_DEPTH` the text keeps its own layout; at it, it indents.
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    assert_eq!(pretty_json(&deep), None);
    let at_cap = format!("{}1{}", "[".repeat(PRETTY_JSON_MAX_DEPTH), "]".repeat(PRETTY_JSON_MAX_DEPTH));
    assert_eq!(pretty_json(&at_cap).map(|p| p.lines().count()), Some(PRETTY_JSON_MAX_DEPTH * 2 + 1));
    let wide = format!("[{}1]", "1,".repeat(10_000));
    assert_eq!(pretty_json(&wide).map(|p| p.lines().count()), Some(10_003));
}

#[test]
fn nesting_bombs_stay_bounded_and_fast() {
    // 32,000 characters, under the 32 KiB rawOutput cap; unbounded it indents to ~512 MB.
    let bomb = format!("{}{}", "[".repeat(16_000), "]".repeat(16_000));
    let started = std::time::Instant::now();
    assert_eq!(pretty_json(&bomb), None);
    // Under the depth cap but wide enough that indenting would add past `PRETTY_JSON_MAX_ADDED`.
    let wide = format!("{}{}1{}", "[".repeat(30), "1,".repeat(5_000), "]".repeat(30));
    assert_eq!(pretty_json(&wide), None);
    assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
    // Whatever does print stays within the input plus the cap.
    let fits = format!("{}{}1{}", "[".repeat(20), "1,".repeat(3_000), "]".repeat(20));
    let out = pretty_json(&fits).expect("within both caps");
    assert!(out.len() <= fits.len() + PRETTY_JSON_MAX_ADDED);
}

#[test]
fn an_external_mcp_call_names_its_server_and_troupe_does_not() {
    let wonder = obj_tool(json!({ "toolCallId": "w", "title": "mcp__wonder__get_element_tree" }));
    assert_eq!(external_mcp_server(&wonder).as_deref(), Some("wonder"));
    let troupe = obj_tool(json!({ "toolCallId": "t", "title": "mcp__troupe__ask_user" }));
    assert_eq!(external_mcp_server(&troupe), None);
    let native = obj_tool(json!({ "toolCallId": "n", "kind": "read", "title": "Read file", "rawInput": { "path": "/a" } }));
    assert_eq!(external_mcp_server(&native), None);
}

fn obj_tool(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}
