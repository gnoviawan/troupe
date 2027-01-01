#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which steps count as the same one, by the events of an agent's tools.

use std::cell::Cell;

use serde_json::json;

use super::*;

const CHAT: &str = "chat";

fn event(type_: &'static str, payload: Value) -> AcpEvent {
    AcpEvent {
        sid: Some(CHAT.to_string()),
        type_,
        payload,
    }
}

/// `tool` with every field of `more`.
fn with(mut tool: Value, more: Value) -> Value {
    let fields = tool.as_object_mut().expect("a tool");
    fields.extend(more.as_object().cloned().expect("fields"));
    tool
}

fn text(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

/// A member's chat. Every step has an id of its own.
#[derive(Default)]
struct Turn {
    circles: Circles,
    steps: usize,
    /// A sub-agent of the chat works.
    has_helper: bool,
    /// What the host heard when it stopped the turn last.
    times: Cell<Option<u32>>,
    /// How many times the member was to be told.
    told: Cell<u32>,
}

/// After how many of the same step the turn ends, when it does.
fn stopped_at(again: Option<Again>) -> Option<u32> {
    match again {
        Some(Again::Stop(times)) => Some(times),
        Some(Again::Tell) | None => None,
    }
}

impl Turn {
    fn hears(&self, type_: &'static str, payload: Value) -> bool {
        let event = event(type_, payload);
        let again = self
            .circles
            .hears(CHAT, &event, || true, || self.has_helper);
        if again == Some(Again::Tell) {
            self.told.set(self.told.get() + 1);
        }
        let times = stopped_at(again);
        self.times.set(times.or(self.times.get()));
        times.is_some()
    }

    fn tool(&self, tool: Value) -> bool {
        self.hears(events::EVENT_TOOL_CALL, json!({ "toolCall": tool }))
    }

    fn update(&self, tool: Value) -> bool {
        self.hears(events::EVENT_TOOL_CALL_UPDATE, json!({ "update": tool }))
    }

    fn id(&mut self) -> String {
        self.steps += 1;
        format!("call-{}", self.steps)
    }

    /// One whole step: `begin` when it begins, `end` when it ends.
    fn step(&mut self, begin: Value, end: Value) -> bool {
        let id = json!({ "toolCallId": self.id() });
        let began = self.tool(with(begin, id.clone()));
        assert!(!began, "a step that goes on is no step yet");
        self.update(with(end, id))
    }

    /// Reads `path`, and gets `answer`.
    fn reads(&mut self, path: &str, answer: &str) -> bool {
        self.step(
            json!({ "kind": "read", "title": "Read", "rawInput": { "path": path } }),
            json!({ "status": "completed", "content": text(answer) }),
        )
    }

    /// [`Self::reads`] with the same answer, `times` times. Answers which of
    /// them stop the turn.
    fn reads_same(&mut self, times: u32) -> Vec<u32> {
        let steps = 1..=times;
        steps
            .filter(|_| self.reads("a.txt", "Nothing there."))
            .collect()
    }

    /// The step before counted, and the ones from here on count from one.
    fn begins_anew(&mut self, why: &str) {
        assert_eq!(self.reads_same(WORKED_STEPS), [WORKED_STEPS], "{why}");
    }
}

/// As many steps as such a one may be done, each of which `begin` and `end` tell.
/// Whether they stop the turn.
fn stops(begin: impl Fn(u32) -> Value, end: impl Fn(u32) -> Value) -> bool {
    let mut turn = Turn::default();
    let most = match end(1)["status"].as_str() {
        Some("failed") => FAILED_STEPS,
        _ => WORKED_STEPS,
    };
    let stopped: Vec<u32> = (1..=most)
        .filter(|step| turn.step(begin(*step), end(*step)))
        .collect();
    if stopped.is_empty() {
        return false;
    }
    assert_eq!((stopped, turn.times.get()), (vec![most], Some(most)));
    true
}

#[test]
fn the_same_step_ten_times_in_a_row_stops_the_turn() {
    assert_eq!(Turn::default().reads_same(9), [0_u32; 0]);
    assert_eq!(Turn::default().reads_same(10), [10]);
    // It says so once, and then again only after ten more.
    assert_eq!(Turn::default().reads_same(19), [10]);
}

#[test]
fn one_that_failed_may_come_five_times() {
    assert_eq!((FAILED_STEPS, WORKED_STEPS), (5, 10));
    let fails = || json!({ "status": "failed", "rawOutput": { "error": "No such file" } });
    let reads = || json!({ "kind": "read", "rawInput": { "path": "a.txt" } });
    assert!(stops(|_| reads(), |_| fails()));
    // The same words, and once in between it worked.
    let works = || with(fails(), json!({ "status": "completed" }));
    let mut turn = Turn::default();
    for (most, end) in [(4, fails()), (9, works()), (4, fails()), (9, works())] {
        let stops = (1..=most).any(|_| turn.step(reads(), end.clone()));
        assert!(!stops, "{end}");
    }
}

#[test]
fn another_tool_input_or_answer_is_another_step() {
    let mut turn = Turn::default();
    turn.reads_same(9);
    assert!(!turn.reads("b.txt", "Nothing there."), "another input");
    turn.reads_same(9);
    assert!(!turn.reads("a.txt", "Now there is."), "another answer");
    turn.reads_same(9);
    let looks = turn.step(
        json!({ "kind": "search", "title": "Read", "rawInput": { "path": "a.txt" } }),
        json!({ "status": "completed", "content": text("Nothing there.") }),
    );
    assert!(!looks, "another kind");
    turn.reads_same(9);
    let looks = turn.step(
        json!({ "kind": "read", "title": "Look", "rawInput": { "path": "a.txt" } }),
        json!({ "status": "completed", "content": text("Nothing there.") }),
    );
    assert!(!looks, "another tool");
    turn.begins_anew("each of them was in between");
}

/// Cursor tells the folder of a search only beside the input, and of the answer
/// only how many files there are.
#[test]
fn the_same_search_in_another_folder_is_another_step() {
    let search = |folder: String| {
        json!({ "kind": "search", "title": "Find `*.pdf`", "rawInput": { "pattern": "*.pdf" },
                "locations": [{ "path": folder }] })
    };
    let none = |_| json!({ "status": "completed", "rawOutput": { "totalFiles": 0 } });
    assert!(!stops(|step| search(format!("/home/{step}")), none));
    assert!(stops(|_| search("/home".to_string()), none));
    // It may say so only at the end.
    let ends = |step: u32| {
        with(
            none(step),
            json!({ "locations": [{ "path": format!("/home/{step}") }] }),
        )
    };
    assert!(!stops(|_| search("/home".to_string()), ends));
}

#[test]
fn a_step_without_an_input_or_an_answer_never_counts() {
    let input = json!({ "command": "true", "cwd": "/home" });
    let done = json!({ "status": "completed", "content": text("ok") });
    assert!(!stops(|_| json!({ "kind": "execute" }), |_| done.clone()));
    let nothing = json!({ "kind": "execute", "rawInput": {} });
    assert!(!stops(|_| nothing.clone(), |_| done.clone()));
    let fails = with(done.clone(), json!({ "status": "failed" }));
    assert!(!stops(|_| nothing.clone(), |_| fails.clone()));
    let begin = json!({ "kind": "execute", "rawInput": input });
    for no_answer in [
        json!({}),
        json!({ "content": [] }),
        json!({ "content": text("") }),
        json!({ "rawOutput": null }),
        json!({ "rawOutput": { "success": true } }),
        // It shows a terminal, and tells nothing of what is in it.
        json!({ "content": [{ "type": "terminal", "terminalId": "term-1" }] }),
        // What OpenCode notes is not the answer.
        json!({ "rawOutput": { "metadata": { "shellID": "s", "lines": 3 } } }),
    ] {
        let end = with(json!({ "status": "completed" }), no_answer.clone());
        assert!(!stops(|_| begin.clone(), |_| end.clone()), "{no_answer}");
    }
    assert!(stops(|_| begin.clone(), |_| done.clone()));

    // One without an answer in between begins anew.
    let mut turn = Turn::default();
    turn.reads_same(9);
    turn.step(begin.clone(), json!({ "status": "completed" }));
    turn.begins_anew("in doubt it is another step");
}

#[test]
fn a_step_of_more_than_ten_seconds_waits_for_something() {
    let turn = Turn::default();
    let begin = Instant::now();
    let read = |step: u32, end: Instant| {
        let id = format!("call-{step}");
        let begins = json!({ "toolCallId": id, "kind": "read", "rawInput": { "path": "a" } });
        let ends = json!({ "toolCallId": id, "status": "completed", "content": text("No") });
        let circles = &turn.circles;
        let went_on = circles.hears_tool(CHAT, &begins, true, begin, || false);
        assert_eq!(went_on, None);
        stopped_at(circles.hears_tool(CHAT, &ends, false, end, || false))
    };
    let ten = begin + LONGEST_STEP;
    let more = ten + Duration::from_millis(1);
    assert!((1..=9).all(|step| read(step, ten).is_none()));
    assert_eq!(read(10, more), None);
    let again = (11..=19).all(|step| read(step, ten).is_none());
    assert!(again, "from one again");
    assert_eq!(read(20, ten), Some(10));
}

#[test]
fn a_member_that_waits_for_a_helper_or_a_command_is_left_alone() {
    let mut turn = Turn {
        has_helper: true,
        ..Turn::default()
    };
    assert_eq!(turn.reads_same(11), [0_u32; 0], "a sub-agent of Troupe");
    turn.has_helper = false;
    turn.begins_anew("it is done");

    turn.reads_same(9);
    let theirs = json!({ "claudeCode": { "parentToolUseId": "task" } });
    turn.step(
        json!({ "kind": "read", "rawInput": { "path": "b" }, "_meta": theirs }),
        json!({ "status": "completed", "content": text("No"), "_meta": theirs }),
    );
    turn.begins_anew("a step of the AI's own sub-agent");

    let command = |state| json!({ "commands": [{ "id": "1", "state": state }] });
    turn.reads_same(9);
    turn.hears(events::EVENT_BACKGROUND_COMMANDS, command("running"));
    assert_eq!(turn.reads_same(11), [0_u32; 0], "a command runs on");
    // Into the next turn too.
    turn.hears(events::EVENT_PROMPT_COMPLETE, json!({}));
    assert_eq!(turn.reads_same(11), [0_u32; 0], "it still runs");
    turn.hears(events::EVENT_BACKGROUND_COMMANDS, command("completed"));
    turn.begins_anew("it is over");
}

#[test]
fn a_tool_of_troupe_itself_never_counts() {
    let fails = || json!({ "status": "failed", "content": text("Not there.") });
    for tool in [
        json!({ "title": "mcp__troupe__subagent_status", "rawInput": { "id": "1" },
                "_meta": { "claudeCode": { "toolName": "mcp__troupe__subagent_status" } } }),
        json!({ "title": "Tool", "rawInput": { "server": "troupe", "tool": "subagent_status",
                                               "arguments": { "id": "1" } } }),
        json!({ "title": "mcp__troupe__browser", "rawInput": { "action": "screenshot" },
                "_meta": { "claudeCode": { "toolName": "mcp__troupe__browser" } } }),
    ] {
        assert!(!stops(|_| tool.clone(), |_| fails()), "{tool}");
    }
    let of_an_app = json!({ "title": "Tool", "rawInput": { "server": "mail", "tool": "list",
                                                         "arguments": { "id": "1" } } });
    assert!(stops(|_| of_an_app.clone(), |_| fails()));
}

/// "Next page" answers "ok" each time, and each time it is another page.
#[test]
fn what_worked_counts_only_when_it_looked_at_something() {
    let ok = || json!({ "status": "completed", "content": text("ok") });
    let fails = || json!({ "status": "failed" });
    let of_kind =
        |kind: &str| json!({ "kind": kind, "rawInput": { "to": "next", "cwd": "/home" } });
    for kind in ["read", "search", "fetch", "execute"] {
        assert!(stops(|_| of_kind(kind), |_| ok()), "{kind}");
        assert!(stops(|_| of_kind(kind), |_| fails()), "{kind}");
    }
    for kind in ["other", "edit", "delete", "move", "think", "switch_mode"] {
        assert!(!stops(|_| of_kind(kind), |_| ok()), "{kind}");
        assert!(stops(|_| of_kind(kind), |_| fails()), "{kind}");
    }
    let input = json!({ "server": "mail", "tool": "next_page", "arguments": {} });
    for app in [
        json!({ "title": "mcp__mail__next_page", "rawInput": { "to": "next" } }),
        // Codex says of an app's tool that it is a command.
        json!({ "kind": "execute", "title": "mail: next_page", "rawInput": input }),
    ] {
        assert!(!stops(|_| app.clone(), |_| ok()), "{app}");
        assert!(stops(|_| app.clone(), |_| fails()), "{app}");
    }
    let mut turn = Turn::default();
    turn.reads_same(9);
    turn.step(of_kind("other"), ok());
    turn.begins_anew("it came in between");
}

#[test]
fn steps_at_the_same_time_do_not_count() {
    let mut turn = Turn::default();
    for _ in 0..6 {
        let two = [turn.id(), turn.id()];
        for id in &two {
            let input = json!({ "path": "a.txt" });
            turn.tool(json!({ "toolCallId": id, "kind": "read", "rawInput": input }));
        }
        for id in &two {
            let end = json!({ "toolCallId": id, "status": "completed", "content": text("No") });
            assert!(!turn.update(end));
        }
    }
    turn.begins_anew("one after the other they count");
}

#[test]
fn what_the_member_is_told_and_the_next_turn_begin_anew() {
    let mut turn = Turn::default();
    turn.reads_same(9);
    turn.hears(events::EVENT_PROMPT_COMPLETE, json!({}));
    turn.begins_anew("the turn is over");

    turn.reads_same(9);
    turn.circles.begins_anew(CHAT);
    turn.begins_anew("somebody told it something");

    // What the member itself writes in between is no other step.
    turn.reads_same(9);
    let says = json!({ "role": "agent", "content": { "type": "text", "text": "Hm" } });
    turn.hears(events::EVENT_MESSAGE_CHUNK, says);
    assert_eq!(turn.reads_same(1), [1], "the tenth");
}

/// Once for each run of the same step, long before the turn is stopped.
#[test]
fn the_member_is_told_at_the_third_step_and_not_again() {
    let mut turn = Turn::default();
    turn.reads_same(2);
    assert_eq!(turn.told.get(), 0);
    turn.reads_same(1);
    assert_eq!(turn.told.get(), 1);
    assert_eq!(turn.reads_same(7), [7], "it still ends at the tenth");
    assert_eq!(turn.told.get(), 1);
    turn.reads_same(2);
    turn.reads("b.txt", "Nothing there.");
    turn.reads_same(2);
    assert_eq!(turn.told.get(), 1, "it did something else in between");
    turn.reads_same(1);
    assert_eq!(turn.told.get(), 2);
}

/// Each chat has steps of its own.
#[test]
fn steps_of_two_chats_are_not_taken_together() {
    let circles = Circles::default();
    for step in 1..=9 {
        for chat in ["one", "two"] {
            let id = format!("{chat}-{step}");
            let begins = json!({ "toolCallId": id, "kind": "read", "rawInput": { "path": "a" } });
            let ends = json!({ "toolCallId": id, "status": "completed", "content": text("No") });
            let now = Instant::now();
            for (tool, begins) in [(begins, true), (ends, false)] {
                let times = circles.hears_tool(chat, &tool, begins, now, || false);
                assert_eq!(stopped_at(times), None, "{chat}");
            }
        }
    }
}

#[test]
fn only_a_members_chat_is_followed_and_only_a_tool_asks_whose_it_is() {
    let circles = Circles::default();
    let asked = Cell::new(0);
    let hears = |type_, payload| {
        let is_members = || {
            asked.set(asked.get() + 1);
            false
        };
        let has_helper = || -> bool { panic!("nobody's helper is looked for") };
        circles.hears(CHAT, &event(type_, payload), is_members, has_helper)
    };
    for step in 1..=6 {
        let id = format!("call-{step}");
        let begins = json!({ "toolCallId": id, "rawInput": { "path": "a" } });
        let ends = json!({ "toolCallId": id, "status": "completed", "content": text("No") });
        let began = hears(events::EVENT_TOOL_CALL, json!({ "toolCall": begins }));
        let ended = hears(events::EVENT_TOOL_CALL_UPDATE, json!({ "update": ends }));
        assert_eq!((began, ended), (None, None));
    }
    assert_eq!(asked.replace(0), 12);
    let says = json!({ "role": "agent", "content": { "type": "text", "text": "Hm" } });
    hears(events::EVENT_MESSAGE_CHUNK, says);
    hears(events::EVENT_USAGE_UPDATE, json!({}));
    hears(events::EVENT_PROMPT_COMPLETE, json!({}));
    assert_eq!(asked.get(), 0, "every word of every chat passes here");
    assert!(circles.chats.lock().is_empty(), "nothing is kept of it");
}

/// Claude and Codex tell what a command prints while it runs.
#[test]
fn what_a_command_prints_is_its_answer_however_it_is_cut() {
    let runs = |last: &'static str| {
        let mut turn = Turn::default();
        let mut steps = (1..=FAILED_STEPS).map(|step| {
            let id = turn.id();
            let command = json!({ "command": "ls", "description": "Lists" });
            turn.tool(json!({ "toolCallId": id, "kind": "execute", "rawInput": {} }));
            turn.update(json!({ "toolCallId": id, "rawInput": command }));
            let pieces = match step {
                1 => vec!["no such", " file"],
                2 => vec!["no such file"],
                5 => vec!["no ", last],
                _ => vec!["no ", "such file"],
            };
            for piece in pieces {
                let printed = json!({ "terminal_id": id, "data": piece });
                let printed = json!({ "terminal_output_delta": printed });
                turn.update(json!({ "toolCallId": id, "_meta": printed }));
            }
            let exit = json!({ "terminal_id": id, "exit_code": 1, "signal": null });
            turn.update(json!({ "toolCallId": id, "status": "failed",
                                "content": [{ "type": "terminal", "terminalId": id }],
                                "_meta": { "terminal_exit": exit } }))
        });
        steps.any(|stops| stops)
    };
    assert!(runs("such file"));
    assert!(!runs("such folder"));
}

/// "Press the key" by a command, five times: each of them says only that it went
/// well.
#[test]
fn a_command_that_worked_and_printed_nothing_never_counts() {
    let runs = json!({ "kind": "execute", "rawInput": { "command": "press Tab", "cwd": "/" } });
    let exit = |code: u32| json!({ "terminal_exit": { "terminal_id": "t", "exit_code": code } });
    let shows = json!([{ "type": "terminal", "terminalId": "t" }]);
    let raw = |output: Value| json!({ "status": "completed", "rawOutput": output });
    for nothing in [
        json!({ "status": "completed", "content": shows, "_meta": exit(0) }),
        raw(json!({ "exit_code": 0, "output": "" })),
        raw(json!({ "exitCode": 0, "stdout": "", "stderr": "" })),
        raw(json!({ "output": "(no output, exit code 0)", "metadata": { "exit": 0 } })),
        with(
            json!({ "status": "completed", "content": text("(no output)") }),
            json!({ "_meta": exit(0) }),
        ),
    ] {
        assert!(!stops(|_| runs.clone(), |_| nothing.clone()), "{nothing}");
    }
    let mut turn = Turn::default();
    turn.reads_same(9);
    let nothing = raw(json!({ "exitCode": 0, "stdout": "", "stderr": "" }));
    turn.step(runs.clone(), nothing);
    turn.begins_anew("it came in between");

    // What it printed is an answer, and so is any other code.
    let printed = raw(json!({ "exitCode": 0, "stdout": "a.txt", "stderr": "" }));
    assert!(stops(|_| runs.clone(), |_| printed.clone()));
    let went_wrong = json!({ "status": "failed", "content": shows, "_meta": exit(1) });
    assert!(stops(|_| runs.clone(), |_| went_wrong.clone()));
    let ends = |code: u32| with(went_wrong.clone(), json!({ "_meta": exit(code) }));
    assert!(!stops(|_| runs.clone(), |step| ends(1 + step / 5)));
}

/// Ten times `git pull` in ten folders, by an AI that does not say where.
#[test]
fn a_command_that_worked_counts_only_when_its_folder_is_known() {
    let same = "Already up to date.";
    let runs = |more: Value| {
        let pull = json!({ "kind": "execute", "rawInput": { "command": "git pull" } });
        with(pull, more)
    };
    let of_input = |name: &str, folder: &str| {
        runs(json!({ "rawInput": { "command": "git pull", (name): folder } }))
    };
    let works = json!({ "status": "completed", "rawOutput": { "exitCode": 0, "stdout": same } });

    // Cursor says nothing of it.
    assert!(!stops(|_| runs(json!({})), |_| works.clone()));
    assert!(!stops(|_| of_input("cwd", ""), |_| works.clone()));
    // Codex and OpenCode name it, and Claude works in one shell.
    assert!(stops(|_| of_input("cwd", "/shop"), |_| works.clone()));
    assert!(stops(|_| of_input("workdir", "/shop"), |_| works.clone()));
    let of_claude = json!({ "_meta": { "claudeCode": { "toolName": "Bash" } } });
    assert!(stops(|_| runs(of_claude.clone()), |_| works.clone()));
    let of_each = |step| of_input("cwd", &format!("/shop-{step}"));
    assert!(!stops(of_each, |_| works.clone()));

    // Cursor says "completed" of every end. The exit code says that it went wrong.
    let wrong = json!({ "status": "completed", "rawOutput": { "exitCode": 1, "stderr": "No" } });
    assert!(stops(|_| runs(json!({})), |_| wrong.clone()));
    let fails = json!({ "status": "failed", "content": text("No") });
    assert!(stops(|_| runs(json!({})), |_| fails.clone()));
}

/// Some AIs put something into each step that is another one every time.
#[test]
fn what_is_new_each_time_is_left_out_by_its_name() {
    // Codex names the call in its own input, and Claude the terminal after it.
    let mut turn = Turn::default();
    let mut names_itself = (1..=WORKED_STEPS).map(|_| {
        let id = turn.id();
        let input = json!({ "id": id, "query": "coffee" });
        let shows = json!([{ "type": "terminal", "terminalId": id }]);
        turn.tool(json!({ "toolCallId": id, "kind": "search", "rawInput": input }));
        turn.update(json!({ "toolCallId": id, "status": "completed",
                            "content": shows, "rawOutput": { "text": "none", "call": id } }))
    });
    assert!(names_itself.any(|stops| stops));

    let runs = json!({ "kind": "execute", "rawInput": { "command": "ls", "cwd": "/" } });
    let ends = |notes: Value| {
        json!({ "status": "completed", "content": text("a.txt"),
                "rawOutput": { "output": "a.txt", "metadata": notes } })
    };
    for name in NEW_EACH_TIME {
        let new = |step: u32| ends(json!({ (name): format!("new-{step}"), "exit": 0 }));
        assert!(stops(|_| runs.clone(), new), "{name}");
        // Only there. In an answer it is what the member asked for.
        let answer = |step: u32| json!({ "status": "completed", "rawOutput": { (name): format!("new-{step}") } });
        assert!(!stops(|_| runs.clone(), answer), "{name}");
    }
    let exits = |step: u32| ends(json!({ "exit": step }));
    assert!(
        !stops(|_| runs.clone(), exits),
        "a note that says something"
    );
}

/// An AI may send the whole input late, and tell an end twice.
#[test]
fn a_step_counts_once_with_the_input_it_had_in_the_end() {
    let mut turn = Turn::default();
    let mut read = |path: &str| {
        let id = turn.id();
        turn.tool(json!({ "toolCallId": id, "kind": "read", "rawInput": { "path": "" } }));
        turn.update(json!({ "toolCallId": id, "rawInput": { "path": path } }));
        let end = json!({ "toolCallId": id, "status": "completed", "content": text("No") });
        let stops = turn.update(end.clone());
        assert!(!turn.update(end), "told twice");
        stops
    };
    assert!((1..=9).all(|_| !read("a")));
    assert!(!read("b"));
    assert!((1..=9).all(|_| !read("a")));
    assert!(read("a"));
}

#[test]
fn an_end_says_that_it_was_this() {
    let of = |code: &str| json!({ "error": { "message": "x", "providerCode": code, "times": 10 } });
    assert_eq!(ended_so(&of("went_in_circles")), Some(10));
    assert_eq!(ended_so(&of("provider_session_limit")), None);
    assert_eq!(ended_so(&json!({ "stopReason": "end_turn" })), None);
}

/// An AI that never tells how its steps end fills no memory.
#[test]
fn steps_that_never_end_are_not_kept_for_ever() {
    let mut turn = Turn::default();
    for _ in 0..(MAX_OPEN * 3) {
        let id = turn.id();
        turn.tool(json!({ "toolCallId": id, "rawInput": { "path": "a" } }));
    }
    let open = turn.circles.chats.lock()[CHAT].open.len();
    assert!(open <= MAX_OPEN);
}
