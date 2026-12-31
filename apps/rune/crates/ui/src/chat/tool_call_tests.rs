use serde_json::{Value, json};

use super::tool_call::{Summary, describe, is_running, readable_output};

fn obj(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}

fn summary(verb: &str, primary: &str, detail: Option<&str>, diff_stat: Option<(usize, usize)>) -> Summary {
    Summary { verb: verb.into(), primary: primary.into(), detail: detail.map(Into::into), diff_stat }
}

#[test]
fn describes_each_kind_as_the_renderer_does() {
    let read = obj(json!({ "toolCallId": "r", "kind": "read", "status": "completed", "rawInput": { "path": "/x/src/App.tsx", "offset": 10, "limit": 5 } }));
    assert_eq!(describe(&read), summary("Read", "App.tsx", Some("L10-15"), None));
    let edit = obj(json!({ "toolCallId": "e", "kind": "edit", "status": "in_progress", "content": [
        { "type": "diff", "path": "/x/a.ts", "oldText": "a\nb\n", "newText": "a\nB\nc\n" }
    ] }));
    assert_eq!(describe(&edit), summary("Editing", "a.ts", Some("+2 \u{2212}1"), Some((2, 1))));
    let restored = obj(json!({ "toolCallId": "e2", "kind": "edit", "status": "completed", "title": "Edit a.ts", "diffStat": { "added": 4, "removed": 0 } }));
    assert_eq!(describe(&restored), summary("Edited", "Edit a.ts", Some("+4"), Some((4, 0))));
    let run = obj(json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "title": "Run tests", "rawInput": { "command": "bun test" } }));
    assert_eq!(describe(&run), summary("Ran", "bun test", None, None));
    let search = obj(json!({ "toolCallId": "s", "kind": "search", "status": "pending", "rawInput": { "pattern": "/c/" } }));
    assert_eq!(describe(&search), summary("Searching", "/c/", None, None));
    let other = obj(json!({ "toolCallId": "o", "status": "completed", "title": "mcp__x__y" }));
    assert_eq!(describe(&other), summary("", "Y", Some("x"), None));
    let dispatch = obj(json!({ "toolCallId": "d", "kind": "think", "subagent": { "title": "Explore" } }));
    assert_eq!(describe(&dispatch), summary("", "Explore", None, None));
}

#[test]
fn readable_output_skips_the_envelope() {
    assert_eq!(readable_output(Some(&json!("  done \n"))), "done");
    assert_eq!(readable_output(Some(&json!({ "metadata": { "id": 1 }, "stdout": "ok" }))), "ok");
    assert_eq!(readable_output(Some(&json!({ "metadata": { "diff": "@@ -1 +1 @@" } }))), "@@ -1 +1 @@");
    assert_eq!(readable_output(Some(&json!({ "fileDiff": { "patch": "p" } }))), "p");
    assert_eq!(readable_output(Some(&json!({ "id": 3 }))), "");
    assert_eq!(readable_output(None), "");
}

#[test]
fn a_run_rolls_up_by_category() {
    let calls: Vec<model::acp::types::Object> = [
        json!({ "toolCallId": "a", "kind": "read" }),
        json!({ "toolCallId": "b", "kind": "edit", "content": [{ "type": "diff", "path": "a", "oldText": "x\n", "newText": "y\n" }] }),
        json!({ "toolCallId": "c", "kind": "execute" }),
        json!({ "toolCallId": "d", "kind": "execute" }),
        json!({ "toolCallId": "e", "kind": "search" }),
        json!({ "toolCallId": "f", "kind": "fetch" }),
    ]
    .into_iter()
    .map(obj)
    .collect();
    let refs: Vec<&model::acp::types::Object> = calls.iter().collect();
    assert_eq!(super::tool_call::summarize(&refs[..5], 0, is_running), Some(("Read 1 file, edited 1 file, ran 2 commands, ran 1 search".into(), 1, 1)));
    assert_eq!(super::tool_call::summarize(&refs, 2, is_running), Some(("Thought 2 times, read 1 file, edited 1 file, ran 2 commands, and 2 more".into(), 1, 1)));
    assert_eq!(super::tool_call::summarize(&[], 0, is_running), None);
}

/// A call still running counts apart from the settled ones, in the present.
#[test]
fn a_running_call_reads_in_the_present() {
    let call = |kind: &str, status: &str| obj(json!({ "toolCallId": "x", "kind": kind, "status": status }));
    let words = |calls: &[model::acp::types::Object]| super::tool_call::summarize(&calls.iter().collect::<Vec<_>>(), 0, is_running).unwrap().0;
    assert_eq!(words(&[call("execute", "in_progress")]), "Running 1 command");
    assert_eq!(words(&[call("execute", "completed"), call("execute", "failed"), call("execute", "pending")]), "Ran 2 commands, running 1 command");
    assert_eq!(words(&[call("read", "in_progress"), call("read", "in_progress")]), "Reading 2 files");
    assert_eq!(words(&[call("switch_mode", "in_progress")]), "Switching mode");
}

/// `formatDuration`.
#[test]
fn a_settled_call_reads_its_duration_as_react_does() {
    use super::tool_call::format_duration;
    assert_eq!(format_duration(840.4), "840ms");
    assert_eq!(format_duration(-3.0), "0ms");
    assert_eq!(format_duration(2_449.0), "2.4s");
    assert_eq!(format_duration(75_400.0), "75s");
}

/// `endedAt` is stamped only on a settle the view saw; a call first seen settled gets none.
#[test]
fn the_settle_stamp_is_taken_only_on_an_observed_settle() {
    let reader = super::Reader::default();
    assert_eq!(reader.tool_settled_at("tool-h", true, 5.0), None, "loaded settled: no duration");
    assert_eq!(reader.tool_settled_at("tool-h", true, 9.0), None);
    assert_eq!(reader.tool_settled_at("tool-l", false, 5.0), None, "running: none yet");
    assert_eq!(reader.tool_settled_at("tool-l", true, 7_000.0), Some(7_000.0), "seen to settle");
    assert_eq!(reader.tool_settled_at("tool-l", true, 9_000.0), Some(7_000.0), "the stamp holds");
}

/// `chatMediaFromBlock` for an image block: inline base64 under its MIME type, or a data URL.
#[test]
fn an_image_block_becomes_a_data_source() {
    use super::tool_call::image_source;
    assert_eq!(image_source(&json!({ "type": "image", "data": "QUJD", "mimeType": "image/jpeg" })).as_deref(), Some("data:image/jpeg;base64,QUJD"));
    assert_eq!(image_source(&json!({ "type": "image", "data": "data:image/gif;base64,R0" })).as_deref(), Some("data:image/gif;base64,R0"));
    assert_eq!(image_source(&json!({ "type": "image", "data": "QUJD" })).as_deref(), Some("data:image/png;base64,QUJD"));
    assert_eq!(image_source(&json!({ "type": "image", "uri": "https://x/y.png" })), None);
}

/// `BackgroundCommandElapsed` ticks while the command runs: the chat clock that ticks subagent
/// timers counts it, and stops once it ended.
#[test]
fn a_running_background_command_ticks_the_chat_clock() {
    let held = |state: &str| json!({ "agentId": "a1", "commands": [{ "toolCallId": "x", "title": "Dev", "state": state, "startedAtMs": 1_000.0, "endedAtMs": 3_000.0 }] });
    let mut acp = model::acp::State::default();
    let session = |state: &str| serde_json::from_value(json!({ "id": "c1", "agentId": "a1", "cwd": "/w", "status": "active", "activeTurn": false, "backgroundCommands": held(state) })).unwrap();
    acp.sessions.insert("c1".into(), session("running"));
    assert_eq!(super::agents_tray::clock(&acp, "c1", 43_400.0, false), (vec![42], Some(600.0)));
    let unstamped = json!({ "agentId": "a1", "commands": [{ "toolCallId": "x", "title": "Dev", "state": "running" }] });
    acp.sessions.insert("c1".into(), serde_json::from_value(json!({ "id": "c1", "agentId": "a1", "cwd": "/w", "status": "active", "activeTurn": false, "backgroundCommands": unstamped })).unwrap());
    assert_eq!(super::agents_tray::clock(&acp, "c1", 43_400.0, false), (Vec::new(), None), "no start stamp, no tick");
    acp.sessions.insert("c1".into(), session("ended"));
    assert_eq!(super::agents_tray::clock(&acp, "c1", 43_400.0, false), (Vec::new(), None));
}

mod drawn {
    use std::rc::Rc;

    use rune::{Cx, El, Env, Runtime};
    use serde_json::{Value, json};

    use super::super::background::Command;
    use super::super::picture::Pictures;
    use super::super::tool_call::{Actions, Shown, card};

    struct S {
        tool: model::acp::types::Object,
        open: bool,
        duration_ms: Option<f64>,
        background: Option<Command>,
        seen: Rc<std::cell::RefCell<Vec<String>>>,
        ring: Option<u64>,
        opens_files: bool,
    }

    fn view(s: &S, _cx: &mut Cx<S>) -> El {
        let seen = s.seen.clone();
        let images: crate::markdown::Images = Rc::new(move |src: &str| {
            seen.borrow_mut().push(src.to_owned());
            None
        });
        let expanded = |_| false;
        let shown = Shown {
            open: s.open,
            expanded: &expanded,
            duration_ms: s.duration_ms,
            background: s.background.as_ref(),
            now: 70_000.0,
            pictures: Pictures { images: Some(&images), open: None, again: None, clips: None, phone: false },
            mcp_server: None,
            mcp_image: None,
            ring: s.ring,
        };
        let actions = Actions { toggle: Box::new(|s: &mut S| s.open = !s.open), expand_diff: Rc::new(|_, _| {}), open_file: s.opens_files.then(|| -> super::super::tool_call::OpenFile<S> { Rc::new(|_, _, _| {}) }), open_image: None };
        card(theme::tokens("termul", true), "tool-x", &s.tool, shown, actions)
    }

    fn draw(tool: Value, duration_ms: Option<f64>, background: Option<Command>, open: bool) -> (Runtime<S>, Rc<std::cell::RefCell<Vec<String>>>) {
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let s = S { tool: serde_json::from_value(tool).unwrap(), open, duration_ms, background, seen: seen.clone(), ring: None, opens_files: false };
        let mut rt = Runtime::new(s, view, (360.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        (rt, seen)
    }

    fn texts(rt: &Runtime<S>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    const LONG: &str = "cargo test -p model -p ui -p troupe-app --target-dir /tmp/somewhere/quite/long/indeed -- --nocapture";

    #[test]
    fn the_row_carries_its_whole_label_as_hover_text_and_its_duration() {
        let (rt, _) = draw(json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "rawInput": { "command": LONG } }), Some(2_449.0), None, false);
        let help: Vec<String> = rt.elements().into_iter().filter_map(|e| e.help).collect();
        assert!(help.contains(&format!("Ran {LONG}")), "hover text: {help:?}");
        assert!(texts(&rt).contains(&"2.4s".to_owned()), "duration: {:?}", texts(&rt));
    }

    #[test]
    fn a_multi_line_command_keeps_its_row_one_line_tall() {
        let command = "cd /tmp/x && python3 - <<'EOF'\nprint(1)\nprint(2)\nprint(3)\nprint(4)\nprint(5)\nprint(6)\nprint(7)\nEOF";
        let (rt, _) = draw(json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "rawInput": { "command": command } }), Some(900.0), None, false);
        let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x-label")).expect("the row label").rect;
        assert!(label[3] <= 28.0, "a heredoc command must not grow the collapsed row, got {label:?}");
        let help: Vec<String> = rt.elements().into_iter().filter_map(|e| e.help).collect();
        assert!(help.contains(&format!("Ran {command}")), "hover keeps the whole command: {help:?}");
    }

    /// Every drawn text that carries `needle` ends inside the 360 pt column.
    fn stays_in_the_column(rt: &Runtime<S>, needle: &str) {
        let drawn: Vec<_> = rt.elements().into_iter().filter(|e| e.text.as_deref().is_some_and(|t| t.contains(needle))).collect();
        assert!(!drawn.is_empty(), "the text draws");
        for e in drawn {
            assert!(e.rect[0] + e.rect[2] <= 360.5, "{:?} overflows the column: {:?}", e.text, e.rect);
        }
    }

    /// A running command's shimmering label cuts with "…" inside its row, as a settled one does,
    /// instead of running past the chat column to the window's edge.
    #[test]
    fn a_running_command_truncates_inside_the_column() {
        let (rt, _) = draw(json!({ "toolCallId": "x", "kind": "execute", "status": "in_progress", "rawInput": { "command": LONG } }), None, None, false);
        let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x-label")).expect("the row label").rect;
        assert!(label[0] + label[2] <= 360.5, "the label row stays in the column: {label:?}");
        let want = format!("Running {LONG}\u{2026}");
        let copies: Vec<_> = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(want.as_str())).collect();
        assert_eq!(copies.len(), 2, "the dim label and its bright copy");
        for e in &copies {
            assert!(e.rect[2] <= label[2] + 0.5, "{:?} is wider than its row ({label:?})", e.rect);
        }
        assert!((copies[0].rect[2] - copies[1].rect[2]).abs() < 0.5, "the copy cuts where the label does");
        let help: Vec<String> = rt.elements().into_iter().filter_map(|e| e.help).collect();
        assert!(help.contains(&format!("Running {LONG}")), "hover keeps the whole command: {help:?}");
    }

    /// A result holding one long unbroken token (a path, a hash, base64) breaks inside the
    /// token rather than widening the card.
    #[test]
    fn an_open_result_with_a_long_token_stays_in_the_column() {
        let token = "/Users/someone/dev/a-project-with-a-long-name/node_modules/.pnpm/some-package@1.2.3/dist/index.cjs";
        let output = format!("{token}{token}");
        let tool = json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "rawInput": { "command": "ls" }, "rawOutput": output });
        let (rt, _) = draw(tool, None, None, true);
        stays_in_the_column(&rt, token);
        let mcp = json!({ "toolCallId": "x", "kind": "other", "title": "mcp__x__y", "status": "completed", "content": [
            { "type": "content", "content": { "type": "text", "text": output } }
        ] });
        let (rt, _) = draw(mcp, None, None, true);
        stays_in_the_column(&rt, token);
    }

    /// An edit whose line is one long token (minified code, a data URL) and whose file name is
    /// long keeps its diff card inside the column.
    #[test]
    fn an_edit_with_a_long_line_and_name_stays_in_the_column() {
        let token = "const%20DATA%3D%22aGVsbG8gd29ybGQgdGhpcyBpcyBhIHZlcnkgbG9uZyB0b2tlbg%3D%3DaGVsbG8gd29ybGQgdGhpcyBpcyBh%22";
        let name = "a-really-quite-long-component-file-name-that-will-not-fit.generated.tsx";
        let tool = json!({ "toolCallId": "x", "kind": "edit", "status": "completed", "content": [
            { "type": "diff", "path": format!("/w/{name}"), "oldText": "a\n", "newText": format!("a\n{token}\n") }
        ] });
        let (rt, _) = draw(tool, None, None, false);
        stays_in_the_column(&rt, token);
        stays_in_the_column(&rt, name);
    }

    #[test]
    fn a_call_loaded_settled_shows_no_duration() {
        let (rt, _) = draw(json!({ "toolCallId": "x", "kind": "read", "status": "completed", "rawInput": { "path": "/a/b.rs" } }), None, None, false);
        assert!(!texts(&rt).iter().any(|t| t.ends_with('s') && t.chars().next().is_some_and(|c| c.is_ascii_digit())), "{:?}", texts(&rt));
    }

    #[test]
    fn a_command_left_running_reads_running_in_background_with_its_elapsed_time() {
        let bg = Command { tool_call_id: "x".into(), title: "Dev server".into(), command: Some("bun dev".into()), running: true, started_ms: 5_000.0, ended_ms: None };
        let tool = json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "rawInput": { "command": "bun dev &" } });
        let (rt, _) = draw(tool.clone(), Some(900.0), Some(bg.clone()), false);
        let shown = texts(&rt);
        assert!(shown.contains(&"Running in background".to_owned()) && shown.contains(&"bun dev".to_owned()), "{shown:?}");
        assert!(shown.contains(&"1m 05s".to_owned()), "background elapsed, not the call's duration: {shown:?}");
        let help: Vec<String> = rt.elements().into_iter().filter_map(|e| e.help).collect();
        assert!(help.contains(&"bun dev".to_owned()), "{help:?}");
        let spinner = rt.presented_pose("tool-x-spinner").expect("the background row draws the shared spinner");
        assert!(spinner.moving(), "the spinner turns on a repeating loop, not a still loader glyph");
        let ended = Command { running: false, ended_ms: Some(17_000.0), ..bg };
        let (rt, _) = draw(tool, Some(900.0), Some(ended), false);
        let shown = texts(&rt);
        assert!(shown.contains(&"Ran bun dev &".to_owned()) && shown.contains(&"12s".to_owned()), "an ended command keeps its total: {shown:?}");
    }

    /// Wonder S15, `Background Tool Card`: a filled card at radius 12 with a 40-point header, and
    /// the output on the page's `background` under a hairline once open.
    #[test]
    fn a_command_left_running_is_a_filled_card_with_its_output_under_a_hairline() {
        let t = theme::tokens("termul", true);
        let bg = Command { tool_call_id: "x".into(), title: "Dev server".into(), command: Some("bun run dev".into()), running: true, started_ms: 5_000.0, ended_ms: None };
        let tool = json!({ "toolCallId": "x", "kind": "execute", "status": "completed", "rawInput": { "command": "bun run dev &" }, "terminalOutput": "$ bun run dev\nVITE v6.2.1 ready in 812 ms\nLocal: http://localhost:5173/" });
        let (rt, _) = draw(tool.clone(), None, Some(bg.clone()), false);
        let find = |rt: &Runtime<S>, key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
        let card = find(&rt, "tool-x").expect("the card");
        assert_eq!((card.radius, card.fill), (12.0, t.colors.card), "a filled card at radius 12");
        assert!(!card.clips, "a clip on the card itself cuts the reveal glow");
        let layer = rt.elements().into_iter().find(|e| e.path == format!("{}/#0", card.path)).expect("what the card holds");
        assert!(layer.clips && layer.rect[2] == card.rect[2], "the output's corners follow the card's");
        assert_eq!(find(&rt, "tool-x-toggle").expect("the header").rect[3], 40.0, "h-10");
        assert!(find(&rt, "tool-x-output").is_none(), "closed: the header alone");
        let (rt, _) = draw(tool.clone(), None, Some(bg.clone()), true);
        let output = find(&rt, "tool-x-output").expect("open: the output");
        assert_eq!(output.fill, t.colors.background, "on the page's ground");
        assert_eq!(output.border_color, Some(t.colors.border), "under a hairline");
        let shown = texts(&rt);
        let ink = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).and_then(|e| e.text_color);
        assert_eq!((ink("$ bun run dev"), ink("VITE v6.2.1 ready in 812 ms")), (Some(t.colors.muted_foreground), Some(t.colors.foreground)), "the echoed command is muted, what it printed is not");
        for want in ["$ bun run dev", "VITE v6.2.1 ready in 812 ms", "Local: http://localhost:5173/"] {
            assert!(shown.contains(&want.to_owned()), "{want}: {shown:?}");
        }
        let header = find(&rt, "tool-x-toggle").expect("the header").rect;
        assert!((output.rect[1] - (header[1] + header[3])).abs() < 0.5, "the output starts where the header ends");
        // An ended command is a plain row again.
        let ended = Command { running: false, ended_ms: Some(17_000.0), ..bg };
        let (rt, _) = draw(tool, Some(900.0), Some(ended), false);
        assert_eq!(find(&rt, "tool-x").expect("the row").fill, rune::Color::TRANSPARENT, "no card once it has ended");
    }

    #[test]
    fn an_image_result_draws_a_tile_from_the_chat_image_cache() {
        let tool = json!({ "toolCallId": "x", "kind": "other", "title": "screenshot", "status": "completed", "content": [
            { "type": "content", "content": { "type": "image", "data": "QUJD", "mimeType": "image/png" } }
        ] });
        let (rt, seen) = draw(tool, None, None, true);
        assert_eq!(seen.borrow().as_slice(), ["data:image/png;base64,QUJD"]);
        let tile = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Image")).expect("an image tile");
        assert_eq!((tile.rect[2], tile.rect[3]), (96.0, 96.0));
    }

    #[test]
    fn an_answered_ask_user_keeps_its_question_and_answers_on_the_row() {
        let ask = |status: &str, output: Value| json!({ "toolCallId": "x", "kind": "other", "title": "mcp__troupe__ask_user", "status": status, "rawInput": { "question": "Which branch?" }, "rawOutput": output });
        let answered = json!([{ "type": "text", "text": "{\"answers\":[\"main\"],\"free_text\":\"and dev\",\"cancelled\":false}" }]);
        let (rt, _) = draw(ask("completed", answered), None, None, false);
        let shown = texts(&rt);
        assert!(shown.contains(&"Asked Which branch?".to_owned()), "{shown:?}");
        assert!(shown.contains(&"Answered main, and dev".to_owned()), "{shown:?}");
        let (rt, _) = draw(ask("in_progress", Value::Null), None, None, false);
        assert!(!texts(&rt).iter().any(|t| t.starts_with("Answered") || t == "Dismissed"), "{:?}", texts(&rt));
        let (rt, _) = draw(ask("completed", json!("{\"answers\":[],\"free_text\":null,\"cancelled\":true}")), None, None, false);
        assert!(texts(&rt).contains(&"Dismissed".to_owned()), "{:?}", texts(&rt));
    }

    /// #2473: the drawn card, not just the helpers, prints an MCP tool's JSON result indented
    /// once it opens, and a closed card draws no result at all, so nothing is formatted.
    #[test]
    fn an_open_mcp_card_draws_its_json_result_indented() {
        let tool = |content: Value| json!({ "toolCallId": "x", "kind": "other", "title": "mcp__troupe__subagent_list_agents", "status": "completed", "content": content });
        let text = json!([{ "type": "content", "content": { "type": "text", "text": "{\"agents\":[{\"id\":\"codex\"}]}" } }]);
        let pretty = "{\n  \"agents\": [\n    {\n      \"id\": \"codex\"\n    }\n  ]\n}";
        let (rt, _) = draw(tool(text.clone()), None, None, true);
        let shown = texts(&rt);
        assert!(shown.iter().any(|t| t == pretty), "the open card draws the indented JSON: {shown:?}");
        let (rt, _) = draw(tool(text), None, None, false);
        assert!(!texts(&rt).iter().any(|t| t.contains("codex")), "a closed card draws no result: {:?}", texts(&rt));
        let raw = json!({ "toolCallId": "x", "kind": "other", "title": "mcp__troupe__subagent_list_agents", "status": "completed", "rawOutput": "{\"ok\":true}" });
        let (rt, _) = draw(raw, None, None, true);
        assert!(texts(&rt).iter().any(|t| t == "{\n  \"ok\": true\n}"), "a raw output result too: {:?}", texts(&rt));
    }

    fn ringed(still: bool) -> Runtime<S> {
        crate::base::shimmer_text::sync_reduced_motion(still);
        let tool = json!({ "toolCallId": "x", "kind": "execute", "status": "in_progress", "rawInput": { "command": "bun run dev" } });
        let s = S { tool: serde_json::from_value(tool).unwrap(), open: false, duration_ms: None, background: None, seen: Rc::default(), ring: Some(7), opens_files: false };
        let mut rt = Runtime::new(s, view, (360.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn ring_opacity(rt: &Runtime<S>) -> Option<f32> {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x-ring-7")).map(|e| e.opacity)
    }

    /// S15: a primary outline over the card's bounds, in the card's own rect, taking no room.
    #[test]
    fn a_revealed_card_wears_a_primary_ring_over_its_bounds() {
        let rt = ringed(false);
        let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x")).expect("the card").rect;
        let ring = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x-ring-7")).expect("the ring");
        assert_eq!(ring.rect, card, "the ring covers the card and no more");
        assert_eq!(ring.radius, 12.0);
        let (plain, _) = draw(json!({ "toolCallId": "x", "kind": "execute", "status": "in_progress", "rawInput": { "command": "bun run dev" } }), None, None, false);
        assert!(plain.elements().iter().all(|e| !e.key.as_deref().is_some_and(|k| k.contains("-ring-"))), "an unrevealed card has no ring");
        assert_eq!(plain.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x")).expect("the card").rect, card, "the ring takes no room");
    }

    /// The glow stays round the card: a blurred shadow of this overlay would tint the text under it.
    #[test]
    fn the_rings_glow_leaves_the_card_clear() {
        let mut rt = ringed(true);
        let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tool-x")).expect("the card").rect;
        rt.frame(0.0);
        let blurred = rt.instances().iter().filter(|i| i.params[2] > 0.0 && i.rect[0] <= card[0] && i.rect[1] <= card[1]).count();
        assert_eq!(blurred, 0, "no blurred shadow over the card");
        let outside = rt.instances().iter().filter(|i| i.rect[0] < card[0] && i.clip[0] < card[0]).count();
        assert!(outside >= 4, "the glow is drawn outside the card and not cut: {outside}");
    }

    /// 150 ms in, a 1.2 s hold at full opacity, 400 ms out.
    #[test]
    fn the_ring_fades_in_holds_and_fades_out() {
        let mut rt = ringed(false);
        assert!(ring_opacity(&rt).expect("the ring") < 0.05, "it starts clear");
        rt.frame(0.15);
        assert!(ring_opacity(&rt).expect("the ring") > 0.99, "full after 150 ms");
        rt.frame(0.6);
        assert!(ring_opacity(&rt).expect("the ring") > 0.99, "level through the hold");
        rt.frame(0.5);
        assert!(ring_opacity(&rt).expect("the ring") > 0.99, "level at 1.25 s");
        rt.frame(0.2);
        let fading = ring_opacity(&rt).expect("the ring");
        assert!(fading > 0.01 && fading < 0.99, "fading out at 1.45 s: {fading}");
        rt.frame(0.4);
        assert!(ring_opacity(&rt).expect("the ring") < 0.01, "gone after the 400 ms out");
    }

    /// Reduced motion: on at once at full opacity, no fades.
    #[test]
    fn under_reduced_motion_the_ring_shows_at_once_and_does_not_fade() {
        let mut rt = ringed(true);
        assert!(ring_opacity(&rt).expect("the ring") > 0.99, "on at once");
        rt.frame(1.0);
        assert!(ring_opacity(&rt).expect("the ring") > 0.99, "and level for the hold");
        crate::base::shimmer_text::sync_reduced_motion(false);
    }
    /// Open file is the one control at the row's end: what comes and goes before it (the time, the alert, the chevron)
    /// must not move it from there.
    #[test]
    fn open_file_is_the_last_thing_on_a_tool_row() {
        let tool = json!({ "toolCallId": "x", "kind": "read", "status": "failed", "rawInput": { "path": "/w/a.rs" }, "locations": [{ "path": "/w/a.rs" }],
            "content": [{ "type": "content", "content": { "type": "text", "text": "no such file" } }] });
        let (mut rt, _) = draw(tool, Some(2_449.0), None, false);
        rt.state.opens_files = true;
        rt.invalidate();
        rt.frame(0.1);
        let elements = rt.elements();
        let open = elements.iter().find(|e| e.key.as_deref() == Some("tool-x-open")).expect("Open file").rect;
        let row = elements.iter().find(|e| e.key.as_deref() == Some("tool-x-toggle")).expect("the row");
        let time = elements.iter().find(|e| e.key.as_deref() == Some("tool-x-elapsed")).expect("the time").rect;
        assert!(row.rect[0] + row.rect[2] <= time[0] + 0.5 && time[0] + time[2] <= open[0] + 0.5, "the time, then Open file: {time:?} {open:?}");
        // The alert and the chevron have no key: everything else on the line ends before Open file starts.
        let line = |e: &rune::ElementInfo| e.rect[1] < open[1] + open[3] && e.rect[1] + e.rect[3] > open[1] && e.rect[2] > 0.0 && e.rect[2] < 100.0;
        let after: Vec<_> = elements.iter().filter(|e| line(e) && e.rect[0] >= open[0] + open[2] - 0.5).map(|e| (&e.path, e.rect)).collect();
        assert!(after.is_empty(), "after Open file: {after:?}");
        let middle = |e: &rune::ElementInfo| e.rect[0] + e.rect[2] / 2.0;
        let between = elements.iter().filter(|e| line(e) && middle(e) > time[0] + time[2] && middle(e) < open[0]).count();
        assert_eq!(between, 2, "the alert and the chevron stand between the time and Open file");
    }

    /// Agents send kinds of results this app does not know yet. What reads as text shows; a bare "[resource]" would only
    /// puzzle the reader.
    #[test]
    fn a_result_of_an_unknown_kind_shows_its_text_or_nothing() {
        let items = json!([
            { "type": "hologram", "text": "readable words" },
            { "type": "hologram", "message": { "text": "words one level down" } },
            { "type": "hologram", "blob": "AAAA" },
            { "type": "content" },
            { "blob": "BBBB" },
        ]);
        let (rt, _) = draw(json!({ "toolCallId": "x", "kind": "other", "title": "Look", "status": "completed", "content": items }), None, None, true);
        let shown = texts(&rt);
        for words in ["readable words", "words one level down"] {
            assert!(shown.contains(&words.to_owned()), "{words}: {shown:?}");
        }
        for word in ["hologram", "[", "AAAA", "BBBB", "content"] {
            assert!(!shown.iter().any(|t| t.contains(word)), "{word} shows: {shown:?}");
        }
    }
}
