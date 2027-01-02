use super::*;

fn file(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("line number {i} of a long file\n")).collect()
}

fn call(old: Option<&str>, new: &str) -> Value {
    json!({ "locations": [{ "path": "/w/a" }], "content": [{ "type": "diff", "path": "/w/a", "oldText": old, "newText": new }] })
}

#[test]
fn a_small_diff_stays_whole() {
    let mut c = call(Some("a\n"), "b\n");
    let before = c.clone();
    assert_eq!(trim(&mut c), None);
    assert_eq!(c, before);
}

#[test]
fn a_late_change_in_a_large_file_is_kept_with_its_line() {
    let old = file(5000);
    let mut new = old.clone();
    new[3999] = "changed\n".into();
    new.insert(4500, "extra\n".into());
    let mut c = call(Some(&old.concat()), &new.concat());
    assert_eq!(trim(&mut c), None);
    assert_eq!(c["locations"], json!([{ "path": "/w/a", "line": 3997 }, { "path": "/w/a", "line": 4498 }]));
    let first = &c["content"][0];
    assert_eq!(first["oldText"], old[3996..4003].concat());
    assert_eq!(first["newText"], new[3996..4003].concat());
    assert!(c["content"][1]["newText"].as_str().unwrap().contains("extra"));
}

#[test]
fn distant_changes_are_found_past_the_exact_bound() {
    let old = file(6000);
    let mut new = old.clone();
    new[10] = "x\n".into();
    new[5900] = "y\n".into();
    let mut c = call(Some(&old.concat()), &new.concat());
    trim(&mut c);
    assert_eq!(c["locations"], json!([{ "path": "/w/a", "line": 8 }, { "path": "/w/a", "line": 5898 }]));
}

#[test]
fn many_changes_fit_the_locations_the_client_keeps() {
    let old = file(6000);
    let mut new = old.clone();
    for i in (0..6000).step_by(100) {
        new[i] = "x\n".into();
    }
    let mut c = call(Some(&old.concat()), &new.concat());
    trim(&mut c);
    assert_eq!(list(&c, "locations").len(), MAX_HUNKS);
}

#[test]
fn a_huge_new_file_is_cut_and_counted() {
    let mut c = call(None, &file(10_000).concat());
    assert_eq!(trim(&mut c), Some(Cut { added: 10_000, removed: 0 }));
    let diff = &c["content"][0];
    assert!(diff["oldText"].is_null());
    let shown = diff["newText"].as_str().unwrap();
    assert!(shown.len() <= SIDE && shown.ends_with('\n'));
}

#[test]
fn several_files_share_the_room() {
    let body = file(1800).concat();
    let diffs: Vec<Value> = (0..6).map(|i| json!({ "type": "diff", "path": format!("/w/{i}"), "newText": body })).collect();
    let mut c = json!({ "locations": [{ "path": "/w/moved" }], "content": diffs });
    assert!(trim(&mut c).is_some());
    assert!(c["content"].to_string().len() < 200 * 1024);
    assert_eq!(list(&c, "locations").last().unwrap()["path"], "/w/moved");
}

#[test]
fn one_endless_line_is_cut_on_a_character() {
    let (shown, cut) = joined(&["ééé"], 3);
    assert_eq!((shown.as_str(), cut), ("é", true));
}
