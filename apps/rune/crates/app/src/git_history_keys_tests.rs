//! `GitHistoryView`'s keyboard and double click, and the detail pane's Copy hash, Copy full
//! hash and parent links, driven through the headless runtime.

use model::workspace::Tab;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::git_history::{HistoryFetch, Read};
use crate::tests::{read_reply, runtime_at, tap};

const CWD: &str = "/w/alpha";
const A: &str = "aaaaaaa1aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbb2bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "ccccccc3cccccccccccccccccccccccccccccccc";
/// A parent the log did not load (past the 200-commit window).
const OUTSIDE: &str = "ddddddd4dddddddddddddddddddddddddddddddd";
/// `onSelectCommit`'s toast for a parent the log did not load.
const OUTSIDE_HISTORY: &str = "That commit is outside the loaded history.";

/// The commit list, which owns the list's keys.
fn list_key(tab_id: &str) -> String {
    format!("git-history-rows-{tab_id}")
}

fn row_key(hash: &str) -> String {
    format!("git-commit-{hash}")
}

fn commit(hash: &str, parents: &[&str], author: &str, subject: &str) -> Value {
    json!({ "hash": hash, "shortHash": &hash[..7], "parents": parents, "refs": [], "author": author, "date": "2026-11-25T10:00:00Z", "subject": subject })
}

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

/// A History tab on `/w/alpha` with three loaded commits, the newest selected.
fn history() -> (Runtime<State>, String) {
    let mut rt = runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddGitHistoryTab(CWD.into(), None));
        s.history_tick();
        let at = s.session.history.unsent.iter().position(|(path, _)| path == "/git/log").expect("a log read");
        let (_, tag) = s.session.history.unsent.remove(at);
        let log = json!([commit(A, &[B], "Ada", "link the guide"), commit(B, &[C], "Bo", "add utils"), commit(C, &[OUTSIDE], "Ada", "first")]);
        s.history_replied(tag, Ok(log));
        s.history_tick();
        true
    });
    frames(&mut rt);
    let id = rt
        .state
        .session.workspace
        .root()
        .clone();
    let id = model::workspace::leaves(&id)
        .into_iter()
        .flat_map(|l| l.tabs.iter())
        .find_map(|t| match t {
            Tab::GitHistory { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a history tab");
    (rt, id)
}

fn selected(rt: &Runtime<State>) -> Option<&str> {
    rt.state.session.history.selected.get(CWD).map(String::as_str)
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    frames(rt);
}

fn press(rt: &mut Runtime<State>, k: Key) {
    key(rt, k, Mods::default());
}

fn cmd() -> Mods {
    Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::default() }
}

/// Answers the waiting commit detail read of `hash` with one changed file.
fn answer_detail(rt: &mut Runtime<State>, hash: &str) {
    let at = rt
        .state
        .session.history
        .unsent
        .iter()
        .position(|(_, tag)| matches!(tag, HistoryFetch::Detail { hash: h, .. } if h == hash))
        .expect("a detail read");
    let (_, tag) = rt.state.session.history.unsent.remove(at);
    let detail = json!({ "hash": hash, "authorEmail": "a@x", "message": "m", "files": [{ "path": "src/lib.rs", "status": "M", "added": 1, "removed": 0 }], "filesTruncated": false });
    rt.update_if(|s, _| {
        s.history_replied(tag, Ok(detail));
        true
    });
    frames(rt);
}

fn commit_diff_tabs(rt: &Runtime<State>) -> Vec<String> {
    model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            Tab::CommitDiff { commit, path, .. } => Some(format!("{}:{path}", &commit[..7])),
            _ => None,
        })
        .collect()
}

fn toasts(rt: &Runtime<State>) -> Vec<String> {
    rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn a_click_focuses_the_list_and_the_arrows_move_the_selection() {
    let (mut rt, id) = history();
    assert_eq!(selected(&rt), Some(A), "the newest commit is selected on load");
    tap(&mut rt, &row_key(B));
    assert_eq!(selected(&rt), Some(B));
    assert_eq!(focused(&rt).as_deref(), Some(list_key(&id).as_str()), "a row click focuses the list, not the row");
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(C));
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(C), "Down stops at the last commit");
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(selected(&rt), Some(A), "Up stops at the first commit");
}

#[test]
fn return_opens_the_selected_commits_first_file() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(B));
    answer_detail(&mut rt, B);
    press(&mut rt, Key::Enter);
    assert_eq!(commit_diff_tabs(&rt), ["bbbbbbb:src/lib.rs"]);
}

#[test]
fn a_double_click_opens_the_rows_first_file() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(B));
    answer_detail(&mut rt, B);
    assert!(commit_diff_tabs(&rt).is_empty(), "a single click only selects");
    let (x, y) = rt.find(&row_key(B)).expect("the row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert_eq!(commit_diff_tabs(&rt), ["bbbbbbb:src/lib.rs"]);
}

#[test]
fn cmd_c_copies_the_full_hash_and_the_button_says_so() {
    let clipboard = rune::clipboard::memory();
    let (mut rt, _) = history();
    rt.use_clipboard(&clipboard);
    tap(&mut rt, &row_key(B));
    key(&mut rt, Key::Command('c'), cmd());
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(B));
    assert_eq!(rt.state.copy_words(B, "Copy hash").0, "Copied", "the button shows it");
    assert!(toasts(&rt).is_empty(), "{:?}", toasts(&rt));
}

#[test]
fn escape_hides_the_details_and_slash_focuses_the_filter() {
    let (mut rt, id) = history();
    tap(&mut rt, &row_key(A));
    assert!(crate::tests::present(&rt, "git-commit-detail"));
    press(&mut rt, Key::Escape);
    assert!(rt.state.history_filters(CWD).detail_hidden);
    assert!(!crate::tests::present(&rt, "git-commit-detail"));
    press(&mut rt, Key::Down);
    assert!(rt.state.history_filters(CWD).detail_hidden, "moving the selection keeps the details hidden");
    press(&mut rt, Key::Text("/".into()));
    assert_eq!(focused(&rt).as_deref(), Some("git-history-filter"));
    press(&mut rt, Key::Text("ada".into()));
    assert_eq!(rt.state.history_filters(CWD).query.text, "ada", "the filter takes the typing");
    // Escape clears the filter first, then goes back to the list.
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.history_filters(CWD).query.text, "");
    assert_eq!(focused(&rt).as_deref(), Some("git-history-filter"));
    press(&mut rt, Key::Escape);
    assert_eq!(focused(&rt).as_deref(), Some(list_key(&id).as_str()));
}

#[test]
fn down_in_the_filter_selects_the_first_match_when_the_selection_is_filtered_out() {
    let (mut rt, id) = history();
    tap(&mut rt, &row_key(B));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("ada".into()));
    assert_eq!(rt.state.visible_commits(CWD).len(), 2, "Bo's commit is filtered out");
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(A));
    assert_eq!(focused(&rt).as_deref(), Some(list_key(&id).as_str()));
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(C), "the list moves through the matches only");
}

#[test]
fn the_detail_copies_the_hash_from_either_button() {
    let clipboard = rune::clipboard::memory();
    let (mut rt, _) = history();
    rt.use_clipboard(&clipboard);
    tap(&mut rt, &row_key(B));
    tap(&mut rt, "git-copy-hash");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(B));
    clipboard.set_text("");
    tap(&mut rt, "git-copy-full-hash");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(B));
    assert_eq!(rt.state.copy_words(B, "Copy hash").0, "Copied", "the button shows it");
    assert!(toasts(&rt).is_empty(), "{:?}", toasts(&rt));
}

#[test]
fn a_parent_link_selects_a_loaded_parent_or_says_it_is_outside_the_history() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    tap(&mut rt, &format!("git-parent-{B}"));
    assert_eq!(selected(&rt), Some(B), "the loaded parent is selected");
    tap(&mut rt, &format!("git-parent-{C}"));
    assert_eq!(selected(&rt), Some(C));
    tap(&mut rt, &format!("git-parent-{OUTSIDE}"));
    assert_eq!(selected(&rt), Some(C), "a parent outside the log is not selected");
    assert!(toasts(&rt).contains(&OUTSIDE_HISTORY.to_owned()), "{:?}", toasts(&rt));
    assert!(matches!(rt.state.session.history.log.get(CWD), Some(Read::Ready(_))));
}

#[test]
fn a_parent_the_filter_hides_still_shows_its_details() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("link".into()));
    assert_eq!(rt.state.visible_commits(CWD).len(), 1, "only `link the guide` matches");
    tap(&mut rt, &format!("git-parent-{B}"));
    assert_eq!(selected(&rt), Some(B));
    assert!(crate::tests::present(&rt, "git-commit-detail"), "the parent's details show though the filter hides its row");
    assert_eq!(rt.state.visible_commits(CWD).len(), 1, "the filtered list is unchanged");
}

/// The 28 px filter centres its line (`panel_field_h`): 6 px above and below the 16 px line,
/// as an `<input>` centres it, where `panel_field(..).h(28.0)` sat it 2 px low (8 above, 4 below).
#[test]
fn the_filter_centres_its_line_in_its_28_px_field() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    press(&mut rt, Key::Text("/".into()));
    assert_eq!(focused(&rt).as_deref(), Some("git-history-filter"));
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("git-history-filter")).expect("the filter");
    let (f, c) = (e.rect, e.caret.expect("the focused filter's caret"));
    assert_eq!(f[3], 28.0, "{f:?}");
    assert_eq!((c[1] - f[1], f[1] + f[3] - (c[1] + c[3])), (6.0, 6.0), "centred: {f:?} {c:?}");
}

#[test]
fn the_toolbar_toggle_hides_and_shows_the_details() {
    use crate::tests::present;
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    assert!(present(&rt, "git-commit-detail"));
    tap(&mut rt, "git-history-details");
    assert!(rt.state.history_filters(CWD).detail_hidden);
    assert!(!present(&rt, "git-commit-detail"), "the pane closes");
    tap(&mut rt, "git-history-details");
    assert!(!rt.state.history_filters(CWD).detail_hidden);
    assert!(present(&rt, "git-commit-detail"), "the pane comes back");
}

/// React's `PANEL_ICON_BUTTON_CLASS` plus `text-foreground` while open: the same quiet 28 px
/// button in both states, no fill where Rune used to add a 3% one.
#[test]
fn the_details_toggle_is_a_plain_panel_icon_button_in_both_states() {
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    let fill = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("git-history-details") && !e.exiting)
            .map(|e| e.fill)
            .expect("the details toggle")
    };
    assert_eq!(fill(&rt), rune::Color::TRANSPARENT, "no fill while the pane shows");
    tap(&mut rt, "git-history-details");
    assert_eq!(fill(&rt), rune::Color::TRANSPARENT, "no fill while the pane is closed");
}

#[test]
fn a_click_keeps_the_details_hidden_after_escape() {
    use crate::tests::present;
    let (mut rt, _) = history();
    tap(&mut rt, &row_key(A));
    press(&mut rt, Key::Escape);
    assert!(rt.state.history_filters(CWD).detail_hidden);
    tap(&mut rt, &row_key(B));
    assert!(rt.state.history_filters(CWD).detail_hidden, "a click does not reopen the pane");
    assert!(!present(&rt, "git-commit-detail"));
}

#[test]
fn retry_reads_a_commits_failed_diff_again() {
    let (mut rt, _) = history();
    let diff_read = |rt: &Runtime<State>| {
        rt.state.session.history.unsent.iter().find_map(|(_, tag)| match tag {
            HistoryFetch::FileDiff { tab } => Some(tab.clone()),
            _ => None,
        })
    };
    rt.update_if(|s, _| {
        let file = crate::git_history::CommitFile { path: "src/lib.rs".into(), old_path: None, status: "M".into(), added: Some(1), removed: Some(0) };
        s.open_commit_file(CWD, A, &file);
        s.history_tick();
        true
    });
    let tab = diff_read(&rt).expect("the patch is read");
    rt.update_if(|s, _| {
        s.session.history.unsent.clear();
        s.session.history.diffs.insert(tab.clone(), crate::git_history::Read::Failed("bad object".into()));
        true
    });
    frames(&mut rt);
    crate::tests::tap(&mut rt, &format!("diff-retry-{tab}"));
    rt.update_if(|s, _| {
        s.history_tick();
        true
    });
    assert_eq!(diff_read(&rt), Some(tab));
}
