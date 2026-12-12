//! The Changes segment and panel: rows open their file, "Show N more" and "Open in Git" hand
//! off to the Git view, and "Discard all" asks first and waits for the turn.

use std::rc::Rc;

use model::acp::changed_files::{ChangedFile, ChatChangedFiles, FileStatus, Source};
use rune::{Cx, El, Env, Runtime};

use super::{Actions, Mark, Phase, Spec, confirm_text, label, segment};

#[derive(Default)]
struct S {
    open: bool,
    phase: Phase,
    files: usize,
    turn_active: bool,
    git_busy: bool,
    error: Option<String>,
    opened: Vec<String>,
    git: usize,
    discarded: usize,
    retried: usize,
}

fn file(n: usize) -> ChangedFile {
    let status = if n == 1 { FileStatus::Deleted } else { FileStatus::Modified };
    ChangedFile { path: format!("/repo/src/f{n}.rs"), status: Some(status), added: n as u64, removed: 1 }
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let files: Vec<ChangedFile> = (0..s.files).map(file).collect();
    let changes = ChatChangedFiles {
        total_added: files.iter().map(|f| f.added).sum(),
        total_removed: files.iter().map(|f| f.removed).sum(),
        files,
        row_base: "/repo".into(),
        source: Source::Git,
    };
    let spec = Spec {
        key: "changes".into(),
        changes: &changes,
        open: s.open,
        phone: false,
        mark: Some(Mark::New),
        first_read: false,
        skeleton: false,
        error: s.error.as_deref(),
        phase: s.phase,
        turn_active: s.turn_active,
        git_busy: s.git_busy,
        writable: true,
    };
    let actions = Actions {
        open: Rc::new(|s: &mut S, open| s.open = open),
        file: Rc::new(|s: &mut S, path| {
            s.open = false;
            s.opened.push(path);
        }),
        open_git: Some(Rc::new(|s: &mut S| s.git += 1)),
        phase: Rc::new(|s: &mut S, phase| s.phase = phase),
        discard: Rc::new(|s: &mut S| {
            s.discarded += 1;
            s.phase = Phase::Running;
        }),
        retry: Rc::new(|s: &mut S| s.retried += 1),
    };
    let mut layer = Vec::new();
    let chip = segment(t, &spec, &actions, &mut layer);
    let rail = super::super::background::frame(t, "rail", false, vec![chip], layer);
    rune::row().w_full().h_full().justify_end().child(rail)
}

fn runtime(s: S) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (900.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn find(rt: &Runtime<S>, words: &str) -> Option<(f32, f32)> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && (e.label.as_deref() == Some(words) || e.text.as_deref() == Some(words)))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
}

/// The tooltip an element with `words` carries, as the pointer resting on it reads it.
fn help_of(rt: &Runtime<S>, words: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && (e.label.as_deref() == Some(words) || e.text.as_deref() == Some(words)))
        .and_then(|e| e.help)
}

fn press(rt: &mut Runtime<S>, words: &str) {
    let (x, y) = find(rt, words).unwrap_or_else(|| panic!("{words:?} shows"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_segment_names_its_count_and_mark() {
    assert_eq!(label(1, None), "Changes: 1 changed file");
    assert_eq!(label(3, Some(Mark::New)), "Changes: 3 changed files, new changes");
    assert_eq!(label(2, Some(Mark::Failed)), "Changes: 2 changed files, Git status failed");
    assert_eq!(
        confirm_text(2),
        "Discard changes in 2 files? New files are deleted, and your own edits in these files go too. Whole files are reverted, including edits made outside this chat. You can't undo this."
    );
}

#[test]
fn the_segment_opens_the_list_and_a_row_opens_its_file() {
    let mut rt = runtime(S { files: 3, ..S::default() });
    press(&mut rt, "Changes: 3 changed files, new changes");
    assert!(rt.state.open);
    assert!(find(&rt, "This chat · 3 files, not committed").is_some());
    // A deleted file has nothing to open.
    press(&mut rt, "/repo/src/f1.rs, Deleted");
    assert!(rt.state.opened.is_empty());
    press(&mut rt, "/repo/src/f2.rs, Modified");
    assert_eq!(rt.state.opened, ["/repo/src/f2.rs"]);
    assert!(!rt.state.open, "a row closes the panel");
}

#[test]
fn past_four_rows_show_n_more_opens_git() {
    let mut rt = runtime(S { open: true, files: 6, ..S::default() });
    assert!(find(&rt, "/repo/src/f3.rs, Modified").is_some());
    assert!(find(&rt, "/repo/src/f4.rs, Modified").is_none(), "four rows at most");
    press(&mut rt, "Show 2 more");
    press(&mut rt, "Open in Git");
    assert_eq!(rt.state.git, 2);
}

#[test]
fn discard_all_asks_first() {
    let mut rt = runtime(S { open: true, files: 2, ..S::default() });
    press(&mut rt, "Discard all");
    assert_eq!(rt.state.phase, Phase::Confirm);
    assert!(find(&rt, &confirm_text(2)).is_some());
    press(&mut rt, "Cancel");
    assert_eq!(rt.state.phase, Phase::Idle);
    press(&mut rt, "Discard all");
    press(&mut rt, "Discard 2 files");
    assert_eq!(rt.state.discarded, 1);
    assert!(find(&rt, "Discarding…").is_some());
}

#[test]
fn a_running_turn_holds_the_discard() {
    let mut rt = runtime(S { open: true, files: 2, turn_active: true, ..S::default() });
    press(&mut rt, "Discard all");
    assert_eq!(rt.state.phase, Phase::Idle);
}

#[test]
fn a_git_write_holds_the_discard_and_says_while() {
    let mut rt = runtime(S { open: true, files: 2, git_busy: true, ..S::default() });
    assert_eq!(help_of(&rt, "Discard all").as_deref(), Some("Wait for the Git write to finish"));
    press(&mut rt, "Discard all");
    assert_eq!(rt.state.phase, Phase::Idle, "no confirm while a git write runs");
    rt.update_if(|s, _| {
        s.git_busy = false;
        true
    });
    settle(&mut rt);
    press(&mut rt, "Discard all");
    assert_eq!(rt.state.phase, Phase::Confirm, "the write settles and the ask opens");
}

#[test]
fn a_write_that_starts_under_the_confirm_disables_it_without_a_tooltip() {
    let mut rt = runtime(S { open: true, files: 2, phase: Phase::Confirm, git_busy: true, ..S::default() });
    assert_eq!(help_of(&rt, "Discard 2 files"), None, "React's confirm carries no tooltip (issue #2751)");
    press(&mut rt, "Discard 2 files");
    assert_eq!(rt.state.discarded, 0, "no discard while a git write runs");
    assert_eq!(rt.state.phase, Phase::Confirm, "the confirm waits for the write");
    rt.update_if(|s, _| {
        s.git_busy = false;
        true
    });
    settle(&mut rt);
    press(&mut rt, "Discard 2 files");
    assert_eq!(rt.state.discarded, 1, "the write settles and the confirm discards");
}

#[test]
fn a_turn_that_starts_under_the_confirm_disables_it_without_a_tooltip() {
    let mut rt = runtime(S { open: true, files: 2, phase: Phase::Confirm, turn_active: true, ..S::default() });
    assert_eq!(help_of(&rt, "Discard 2 files"), None, "Rune adds no tooltip the React confirm lacks");
    press(&mut rt, "Discard 2 files");
    assert_eq!(rt.state.discarded, 0, "no discard while the turn runs");
}

#[test]
fn a_git_error_offers_try_again() {
    let mut rt = runtime(S { open: true, files: 2, error: Some("fatal: bad index".into()), ..S::default() });
    assert!(find(&rt, "Could not read Git status.").is_some());
    assert!(find(&rt, "/repo/src/f0.rs, Modified").is_none(), "the rows give way to the error");
    press(&mut rt, "Try again");
    assert_eq!(rt.state.retried, 1);
}

#[test]
fn no_rows_reads_as_nothing_uncommitted() {
    let rt = runtime(S { open: true, files: 0, ..S::default() });
    assert!(find(&rt, "No uncommitted changes from this chat").is_some());
    assert!(find(&rt, "Open in Git").is_some());
}
