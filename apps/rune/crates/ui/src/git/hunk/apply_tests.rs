//! Partial patches applied by real `git apply --cached --recount [--reverse]`, as the host's
//! stage-hunk and unstage-hunk routes run it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use rune_kit::diff::{DiffState, LineRange, parse};

use super::*;

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    /// `f.txt` holding `head` in HEAD, `index` in the index and `work` in the working tree.
    fn new(name: &str, head: &str, index: &str, work: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("rune-hunk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp repo dir");
        let repo = Repo(dir);
        repo.git(&["init", "-q"], None);
        repo.write(head);
        repo.git(&["add", "f.txt"], None);
        repo.git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "head"], None);
        repo.write(index);
        repo.git(&["add", "f.txt"], None);
        repo.write(work);
        repo
    }

    fn write(&self, text: &str) {
        std::fs::write(self.0.join("f.txt"), text).expect("write f.txt");
    }

    fn git(&self, args: &[&str], stdin: Option<&str>) -> String {
        let mut child = Command::new("git")
            .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
            .args(args)
            .current_dir(&self.0)
            .env("GIT_CONFIG_GLOBAL", self.0.join("no-global-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("git runs");
        if let Some(input) = stdin {
            child.stdin.take().expect("stdin").write_all(input.as_bytes()).expect("patch written");
        }
        drop(child.stdin.take());
        let out = child.wait_with_output().expect("git exits");
        assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).expect("utf-8 output")
    }

    fn index(&self) -> String {
        self.git(&["show", ":f.txt"], None)
    }

    /// Select `start..=end` in the shown diff (staged or unstaged side) and press its
    /// selected-lines action. `None` when the action offers no patch.
    fn apply_selected(&self, staged: bool, start: LineRef, end: LineRef) -> Option<String> {
        let diff = if staged { self.git(&["diff", "--no-color", "--cached", "--", "f.txt"], None) } else { self.git(&["diff", "--no-color", "--", "f.txt"], None) };
        let files = parse(&diff);
        let action = actions(&diff, &files, "f.txt").remove(0);
        let mut view = DiffState::new(files);
        view.set_selection(Some(LineRange { file: 0, start, end }));
        let patch = selected(&view, &action, "f.txt", staged)?.patch?;
        let args: &[&str] = if staged { &["apply", "--cached", "--recount", "--reverse", "-"] } else { &["apply", "--cached", "--recount", "-"] };
        self.git(args, Some(&patch));
        Some(self.index())
    }
}

fn old(line: u32) -> LineRef {
    LineRef::new(Side::Old, line)
}

fn new(line: u32) -> LineRef {
    LineRef::new(Side::New, line)
}

#[test]
fn staging_one_added_line_stages_only_that_line() {
    let repo = Repo::new("stage", "one\ntwo\n", "one\ntwo\n", "one\nTWO\nthree\n");
    assert_eq!(repo.apply_selected(false, new(3), new(3)).as_deref(), Some("one\ntwo\nthree\n"));
}

#[test]
fn unstaging_one_removed_line_restores_only_that_line() {
    let repo = Repo::new("unstage", "one\ntwo\n", "one\nTWO\n", "one\nTWO\n");
    assert_eq!(repo.apply_selected(true, old(2), old(2)).as_deref(), Some("one\ntwo\nTWO\n"));
}

#[test]
fn unstaging_a_removal_without_newline_offers_no_patch_and_keeps_the_index() {
    let repo = Repo::new("no-eol-removal", "x", "x\ny", "x\ny");
    assert_eq!(repo.apply_selected(true, old(1), old(1)), None);
    assert_eq!(repo.index(), "x\ny");
}

#[test]
fn unstaging_a_final_addition_without_newline_keeps_the_rest() {
    let repo = Repo::new("no-eol-addition", "x", "x\ny", "x\ny");
    assert_eq!(repo.apply_selected(true, new(2), new(2)).as_deref(), Some("x\n"));
}

#[test]
fn staging_a_crlf_line_keeps_its_carriage_return() {
    let repo = Repo::new("crlf", "a\r\nb\r\n", "a\r\nb\r\n", "a\r\nB\r\nc\r\n");
    assert_eq!(repo.apply_selected(false, new(3), new(3)).as_deref(), Some("a\r\nb\r\nc\r\n"));
}

/// Git writes `-two`, `+one`, `+two`. The view shows the new `one` first, so that `two` stands
/// beside `two`.
#[test]
fn a_selected_line_is_staged_where_the_view_shows_it() {
    let repo = || Repo::new("shown-order", "one\ntwo\n", "one\ntwo\n", "one\none\nTwo\n");
    assert_eq!(repo().apply_selected(false, new(2), new(2)).as_deref(), Some("one\none\ntwo\n"));
    assert_eq!(repo().apply_selected(false, old(2), old(2)).as_deref(), Some("one\n"));
}
