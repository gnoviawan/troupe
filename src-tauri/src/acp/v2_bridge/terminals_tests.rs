#![allow(clippy::unwrap_used, clippy::expect_used)]
use base64::Engine as _;
use serde_json::{json, Value};

use super::terminals::Terminals;

fn data(bytes: &[u8]) -> Value {
    json!(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn chunk(terminals: &mut Terminals, bytes: &[u8]) -> String {
    let update = json!({ "terminalId": "t", "data": data(bytes) });
    text(terminals.append(update.as_object().unwrap()))
}

fn snapshot(terminals: &mut Terminals, bytes: &[u8]) -> String {
    let update = json!({ "terminalId": "t", "output": { "data": data(bytes) } });
    text(terminals.update(update.as_object().unwrap()))
}

fn text(told: Option<(String, super::Object)>) -> String {
    told.map(|(_, meta)| {
        meta["terminal_output_delta"]["data"]
            .as_str()
            .unwrap()
            .to_owned()
    })
    .unwrap_or_default()
}

fn shown() -> Terminals {
    let mut terminals = Terminals::default();
    let (info, output) = terminals.show("t", "call").expect("the first time");
    assert_eq!(info["terminal_info"], json!({ "terminal_id": "t" }));
    assert_eq!(output, None);
    assert!(terminals.show("t", "call").is_none());
    terminals
}

#[test]
fn a_character_cut_between_chunks_arrives_whole() {
    let mut terminals = shown();
    let bytes = "a€\r\nb".as_bytes();
    let parts: String = bytes
        .iter()
        .map(|byte| chunk(&mut terminals, &[*byte]))
        .collect();
    assert_eq!(parts, "a€\nb");
}

#[test]
fn broken_bytes_do_not_hold_back_what_follows() {
    let mut terminals = shown();
    assert_eq!(chunk(&mut terminals, b"a\xffb\xe2\x82"), "a\u{fffd}b");
    assert_eq!(chunk(&mut terminals, b"\xac!"), "€!");
}

#[test]
fn a_progress_bar_keeps_its_carriage_returns() {
    let mut terminals = shown();
    assert_eq!(chunk(&mut terminals, b"10%\r"), "10%");
    assert_eq!(chunk(&mut terminals, b"20%"), "\r20%");
}

#[test]
fn a_longer_snapshot_adds_only_what_is_new() {
    let mut terminals = shown();
    assert_eq!(chunk(&mut terminals, b"one\n"), "one\n");
    assert_eq!(snapshot(&mut terminals, b"one\ntwo\n"), "two\n");
    assert_eq!(snapshot(&mut terminals, b"one\ntwo\n"), "");
    assert_eq!(snapshot(&mut terminals, b"three\n"), "\nthree\n");
    assert_eq!(chunk(&mut terminals, b"four\n"), "four\n");
}

#[test]
fn a_snapshot_longer_than_what_is_kept_still_adds_its_end() {
    let mut terminals = shown();
    let mut output = vec![b'x'; 100_000];
    assert_eq!(snapshot(&mut terminals, &output).len(), 100_000);
    output.extend(b"end");
    assert_eq!(snapshot(&mut terminals, &output), "end");
}

/// Claude sends the last 8 KiB of a command that writes fast, and the whole
/// output once it is over.
#[test]
fn output_shown_from_its_end_is_not_shown_again() {
    let lines: String = (0..4000).map(|line| format!("line {line}\n")).collect();
    let (start, rest) = lines.split_at(100);
    let (middle, end) = rest.split_at(20_000);
    let tail = &middle[middle.len() - 8192..];
    for cut in ["", "\u{fffd}"] {
        let mut terminals = shown();
        assert_eq!(chunk(&mut terminals, start.as_bytes()), start);
        let shown = format!("{cut}{tail}");
        assert_eq!(
            snapshot(&mut terminals, shown.as_bytes()),
            format!("\n{shown}")
        );
        assert_eq!(chunk(&mut terminals, &end.as_bytes()[..50]), end[..50]);
        assert_eq!(snapshot(&mut terminals, lines.as_bytes()), end[50..]);
        let longer = format!("{lines}more");
        assert_eq!(snapshot(&mut terminals, longer.as_bytes()), "more");
    }
}

#[test]
fn repeated_lines_after_the_end_that_was_shown_are_not_lost() {
    let mut terminals = shown();
    let shown = "yes\n".repeat(2048);
    assert_eq!(snapshot(&mut terminals, shown.as_bytes()), shown);
    let whole = format!("go\n{}", "yes\n".repeat(3000));
    assert_eq!(
        snapshot(&mut terminals, whole.as_bytes()),
        "yes\n".repeat(952)
    );
}

/// Claude reports the terminal before the tool call that shows it.
#[test]
fn what_came_before_the_tool_call_follows_it() {
    let mut terminals = Terminals::default();
    let update = json!({
        "terminalId": "t", "cwd": "/work",
        "output": { "data": data(b"hi\n") }, "exitStatus": { "exitCode": 3 },
    });
    assert_eq!(terminals.update(update.as_object().unwrap()), None);
    let (info, after) = terminals.show("t", "call").expect("the first time");
    assert_eq!(
        info["terminal_info"],
        json!({ "terminal_id": "t", "cwd": "/work" })
    );
    assert_eq!(
        Value::Object(after.expect("its output")),
        json!({
            "terminal_output_delta": { "terminal_id": "t", "data": "hi\n" },
            "terminal_exit": { "terminal_id": "t", "exit_code": 3, "signal": null },
        })
    );
}

#[test]
fn an_exit_is_told_once() {
    let mut terminals = shown();
    let exit = json!({ "terminalId": "t", "exitStatus": { "signal": "SIGTERM" } });
    let (call, meta) = terminals
        .update(exit.as_object().unwrap())
        .expect("an exit");
    assert_eq!(call, "call");
    assert_eq!(
        meta["terminal_exit"],
        json!({ "terminal_id": "t", "exit_code": null, "signal": "SIGTERM" })
    );
    assert_eq!(terminals.update(exit.as_object().unwrap()), None);
}

#[test]
fn another_output_after_the_exit_is_shown() {
    let mut terminals = shown();
    let old = "old\n".repeat(2000);
    let new = "new\n".repeat(2000);
    let end = json!({
        "terminalId": "t", "output": { "data": data(old.as_bytes()) }, "exitStatus": { "exitCode": 0 },
    });
    assert_eq!(text(terminals.update(end.as_object().unwrap())), old);
    assert_eq!(snapshot(&mut terminals, old.as_bytes()), "");
    assert_eq!(snapshot(&mut terminals, new.as_bytes()), format!("\n{new}"));
}
