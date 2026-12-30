use super::*;

fn shown(id: &str, name: Option<&str>) -> Shown {
    Shown { id: id.into(), name: name.map(str::to_owned), shell: Some("bash".into()), cwd: Some("/w".into()) }
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

#[test]
fn a_rename_keeps_the_entrys_other_fields() {
    let fresh = vec![json!({ "id": "t1", "name": "Terminal 1", "shell": "bash", "cwd": "/w", "scrollback": ["a"], "kind": "agent" })];
    let list = merge(&fresh, &fresh, &[], &[shown("t1", Some("server"))], &none());
    assert_eq!(list, vec![json!({ "id": "t1", "name": "server", "shell": "bash", "cwd": "/w", "scrollback": ["a"], "kind": "agent" })]);
}

#[test]
fn an_entry_react_added_after_runes_read_survives_runes_write() {
    let known = vec![json!({ "id": "t1", "name": "Terminal 1", "shell": "bash", "cwd": "/w" })];
    let fresh = vec![known[0].clone(), json!({ "id": "react-2", "name": "dev server", "shell": "zsh", "transcript": "ok\n" })];
    let list = merge(&fresh, &known, &[], &[shown("t1", Some("api"))], &none());
    let ids: Vec<&str> = list.iter().filter_map(|t| t["id"].as_str()).collect();
    assert_eq!(ids, ["t1", "react-2"]);
    assert_eq!(list[0]["name"], "api");
    assert_eq!(list[1], fresh[1], "React's entry is written back as it is");
}

#[test]
fn newer_output_and_a_react_rename_are_not_rolled_back() {
    let known = vec![json!({ "id": "t1", "name": "Terminal 1", "shell": "bash", "cwd": "/w", "scrollback": ["old"], "transcript": "old" })];
    let fresh = vec![json!({ "id": "t1", "name": "renamed in React", "shell": "bash", "cwd": "/w", "scrollback": ["old", "new"], "transcript": "old new" })];
    let list = merge(&fresh, &known, &[], &[shown("t1", Some("Terminal 1"))], &none());
    assert_eq!(list, fresh, "Rune changed nothing, so the key's newer values stay");
}

#[test]
fn only_terminals_rune_closed_itself_are_dropped() {
    let fresh = vec![json!({ "id": "closed", "name": "a", "shell": "" }), json!({ "id": "gone-pty", "name": "b", "shell": "" })];
    let removed = BTreeSet::from(["closed".to_owned()]);
    let list = merge(&fresh, &fresh, &[], &[], &removed);
    let ids: Vec<&str> = list.iter().filter_map(|t| t["id"].as_str()).collect();
    assert_eq!(ids, ["gone-pty"], "a terminal Rune did not show is kept");
}

#[test]
fn new_terminals_are_added_in_tab_order_and_unknown_ones_left_out() {
    let tab = Shown { id: "t3".into(), ..Shown::default() };
    let list = merge(&[], &[], &[], &[shown("t2", Some("Terminal 2")), tab, shown("t1", Some("one"))], &none());
    let ids: Vec<&str> = list.iter().filter_map(|t| t["id"].as_str()).collect();
    assert_eq!(ids, ["t2", "t1"]);
    assert_eq!(saved_name(&list, "t1").as_deref(), Some("one"));
    assert_eq!(saved_cwd(&list, "t1").as_deref(), Some("/w"));
    assert_eq!(saved_name(&list, "t9"), None);
}

#[test]
fn the_active_terminal_is_runes_else_the_keys_when_listed() {
    let list = vec![json!({ "id": "t1" }), json!({ "id": "t2" })];
    assert_eq!(active(&list, Some("t2"), Some("t1")).as_deref(), Some("t2"));
    assert_eq!(active(&list, None, Some("t1")).as_deref(), Some("t1"));
    assert_eq!(active(&list, Some("t9"), Some("t8")), None);
    assert_eq!(layout(list, Some("t9"), "now".into())["activeTerminalId"], Value::Null);
    assert_eq!(key("p"), "terminals/p");
}

#[test]
fn an_oversized_layout_is_trimmed_oldest_output_first_under_the_cap() {
    let lines: Vec<Value> = (0..20_000).map(|i| json!(format!("line {i:05} {}", "x".repeat(20)))).collect();
    let transcript: String = (0..20_000).map(|i| format!("out {i:05}\n")).collect();
    let big = json!({ "activeTerminalId": "t1", "updatedAt": "now",
        "terminals": [{ "id": "t1", "name": "a", "shell": "bash", "scrollback": lines, "transcript": transcript }] });
    assert!(stored_value_bytes(&big) > STORE_VALUE_MAX_BYTES);
    let trimmed = trim(big, STORE_VALUE_MAX_BYTES);
    let size = stored_value_bytes(&trimmed);
    assert!(size <= STORE_VALUE_MAX_BYTES && size > STORE_VALUE_MAX_BYTES * 9 / 10, "just under the cap: {size}");
    let kept = trimmed["terminals"][0]["scrollback"].as_array().expect("some scrollback stays");
    assert_eq!(kept.last().and_then(Value::as_str), Some(format!("line 19999 {}", "x".repeat(20)).as_str()), "the newest line stays");
    let text = trimmed["terminals"][0]["transcript"].as_str().expect("some transcript stays");
    assert!(text.starts_with("out ") && text.ends_with("out 19999\n"), "whole lines, newest last");
    assert_eq!(trimmed["terminals"][0]["name"], "a");
}

#[test]
fn a_small_layout_is_written_as_it_is() {
    let small = json!({ "activeTerminalId": null, "terminals": [{ "id": "t1", "name": "a", "shell": "" }], "updatedAt": "now" });
    assert_eq!(trim(small.clone(), STORE_VALUE_MAX_BYTES), small);
}

#[test]
fn a_cut_never_splits_a_surrogate_pair_or_a_line() {
    assert_eq!(tail_chars("ab\ncd", 2), "cd");
    assert_eq!(tail_chars("ab\ncd", 3), "cd", "a cut just before a break starts after it");
    assert_eq!(tail_chars("x😀y\nz", 4), "z", "the pair is skipped, then the partial line");
    assert_eq!(tail_chars("abc", 9), "abc");
    assert_eq!(tail_chars("abc", 0), "");
}

#[test]
fn only_transient_failures_are_tried_again() {
    assert!(transient("closed"));
    assert!(transient("STORE_UNAVAILABLE"));
    assert!(!transient("STORE_VALUE_TOO_LARGE"));
    assert!(!transient("STORE_KEY_SCOPE"));
}

#[test]
fn a_react_rename_kept_once_is_not_overwritten_by_runes_old_name_later() {
    let known = vec![json!({ "id": "t1", "name": "server", "shell": "bash", "cwd": "/w" })];
    let fresh = known.clone();
    let prior = [shown("t1", Some("Terminal 1"))];
    let list = merge(&fresh, &known, &prior, &[shown("t1", Some("Terminal 1"))], &none());
    assert_eq!(list[0]["name"], "server", "Rune's name did not change since its last save");
    let list = merge(&fresh, &known, &prior, &[shown("t1", Some("api"))], &none());
    assert_eq!(list[0]["name"], "api", "a real Rune rename still wins");
}

#[test]
fn saved_output_is_the_transcript_else_the_lines() {
    let saved = json!([
        { "id": "a", "scrollback": ["one", "two"], "transcript": "raw" },
        { "id": "b", "scrollback": ["one", "two"], "transcript": "" },
        { "id": "c", "scrollback": [] },
        { "id": "d" },
    ]);
    let of = |id: &str| saved_output(saved.as_array().unwrap(), id);
    assert_eq!(of("a"), Some(Printed::Raw("raw".into())));
    assert_eq!(of("b"), Some(Printed::Lines(vec!["one".into(), "two".into()])));
    assert_eq!((of("c"), of("d"), of("gone")), (None, None, None));
}

#[test]
fn only_the_newest_lines_of_a_shown_terminal_are_saved() {
    let list = vec![json!({ "id": "a", "scrollback": ["old"], "modes": { "altScreen": true } }), json!({ "id": "b", "transcript": "theirs" })];
    let lines: Vec<String> = (0..MAX_LINES + 2).map(|n| n.to_string()).collect();
    let out = with_output(list.clone(), &[("a".to_owned(), lines)].into());
    let kept = out[0]["scrollback"].as_array().unwrap();
    assert_eq!((kept.len(), &kept[0], out[0].get("modes")), (MAX_LINES, &json!("2"), None));
    assert_eq!(out[1], list[1], "a terminal this client doesn't show");
}
