//! Staging and unstaging a hunk, or the selected lines of one, against real git (gh-2233).

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use rune_kit::diff::{DiffState, LineRange, parse};

use super::*;

/// A file name with what git writes in its own way: spaces, quotes, backslashes, control
/// characters and letters that aren't ASCII, in folders that look like git's own prefixes.
fn name() -> impl Strategy<Value = String> {
    let folder = prop::sample::select(vec!["", "", "a/", "b/", "my dir/", "é/"]);
    let part = prop::sample::select(vec!["a", "b", "7", " ", "é", "漢", "\"", "\\", "\t", "\u{7}", "\u{1b}", "-", "'", "$", "+"]);
    (folder, prop::collection::vec(part, 0..5), prop::sample::select(vec!["f", "f.txt", " "])).prop_map(
        |(folder, parts, end)| format!("{folder}x{}{end}", parts.concat()),
    )
}

/// Lines that repeat, and that look like parts of a diff.
fn line() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["one", "two", "", "-- a comment", "++ b/x", "@@ -1 +1 @@", "\\ No newline", "é", " x", "cr\r"])
}

/// A file, and what an edit makes of it: per line kept, dropped or changed, with new lines.
fn versions() -> impl Strategy<Value = (String, String)> {
    let kept = || (line(), Just(true), Just(None));
    let edited = (line(), any::<bool>(), prop::option::weighted(0.6, line()));
    let edited = prop_oneof![5 => kept(), 2 => edited];
    (prop::collection::vec(edited, 0..24), any::<bool>(), any::<bool>()).prop_map(|(lines, old_ends, new_ends)| {
        let text = |lines: Vec<&str>, ends: bool| {
            let text = lines.join("\n");
            if ends && !lines.is_empty() { text + "\n" } else { text }
        };
        let old = lines.iter().map(|(line, ..)| *line).collect();
        let new = lines.iter().flat_map(|(line, keep, add)| keep.then_some(*line).into_iter().chain(*add)).collect();
        (text(old, old_ends), text(new, new_ends))
    })
}

struct Repo<'a> {
    dir: &'a Path,
    name: &'a str,
}

impl Repo<'_> {
    fn git(&self, args: &[&str], stdin: &str) -> Result<String, TestCaseError> {
        let mut child = Command::new("git")
            .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
            .args(args)
            .current_dir(self.dir)
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-global-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("git runs");
        // Git may refuse a patch before it has read all of it.
        let _ = child.stdin.take().expect("stdin").write_all(stdin.as_bytes());
        let out = child.wait_with_output().expect("git exits");
        let error = String::from_utf8_lossy(&out.stderr);
        prop_assert!(out.status.success(), "git {args:?}: {error}\n{stdin}");
        Ok(String::from_utf8(out.stdout).expect("text"))
    }

    fn write(&self, text: &str) {
        let path = self.dir.join(self.name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }

    fn index(&self) -> Result<String, TestCaseError> {
        self.git(&["show", &format!(":{}", self.name)], "")
    }

    fn diff(&self, staged: bool) -> Result<String, TestCaseError> {
        let side = if staged { "--cached" } else { "--no-ext-diff" };
        self.git(&["diff", "--no-color", side, "--", &format!(":(literal){}", self.name)], "")
    }

    /// Applies `patch` as the host does: it checks the headers against the path, and writes its
    /// own (`trackers/git_tracker/hunk_patch.rs`).
    fn apply(&self, patch: &str, staged: bool) -> Result<(), TestCaseError> {
        let name = self.name;
        let hunks = patch.strip_prefix(&format!("--- a/{name}\n+++ b/{name}\n"));
        let hunks = hunks.ok_or_else(|| TestCaseError::fail(format!("other headers: {patch}")))?;
        let quoted = |c: char| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c.is_ascii_control() => format!("\\{:03o}", u32::from(c)),
            c => c.to_string(),
        };
        let name: String = name.chars().map(quoted).collect();
        let patch = format!("--- \"a/{name}\"\n+++ \"b/{name}\"\n{hunks}");
        let mut args = vec!["apply", "--cached", "--recount"];
        args.extend(staged.then_some("--reverse"));
        args.push("-");
        self.git(&args, &patch).map(|_| ())
    }
}

/// The index after the changes of `diff` that `picked` accepts, by hunk and line: added to it
/// when staging, taken back when unstaging. `now` is the index, `other` the text it is compared
/// with. `None` when a line without a line break would have another one after it.
fn expected(diff: &FileDiff, now: &str, other: &str, staged: bool, picked: impl Fn(usize, usize) -> bool) -> Option<String> {
    let (now, other): (Vec<&str>, Vec<&str>) = (now.split_inclusive('\n').collect(), other.split_inclusive('\n').collect());
    let (here, there) = if staged { (Side::New, Side::Old) } else { (Side::Old, Side::New) };
    let mut out = Vec::new();
    let mut done = 0;
    for (hunk, lines) in diff.hunks.iter().enumerate() {
        for (at, line) in lines.lines.iter().enumerate() {
            let changed = line.kind != LineKind::Context;
            let picked = changed && picked(hunk, at);
            if let Some(n) = line.number(here) {
                let n = n as usize;
                out.extend(&now[done..n - 1]);
                out.extend((!picked).then_some(now[n - 1]));
                done = n;
            } else if let Some(n) = line.number(there) {
                out.extend(picked.then_some(other[n as usize - 1]));
            }
        }
    }
    out.extend(&now[done..]);
    let last = out.len().saturating_sub(1);
    out[..last].iter().all(|line| line.ends_with('\n')).then(|| out.concat())
}

fn check(
    name: &str,
    (old, new): (String, String),
    staged: bool,
    hunk: prop::sample::Index,
    ends: [prop::sample::Index; 2],
) -> Result<(), TestCaseError> {
    let dir = tempfile::tempdir().expect("a folder");
    let repo = Repo { dir: dir.path(), name };
    repo.git(&["init", "-q"], "")?;
    let add = || repo.git(&["add", "--", &format!(":(literal){name}")], "").map(|_| ());
    repo.write(&old);
    add()?;
    if staged {
        repo.git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "old"], "")?;
    }
    repo.write(&new);
    if staged {
        add()?;
    }
    let (now, other) = if staged { (&new, &old) } else { (&old, &new) };
    let text = repo.diff(staged)?;
    let files = parse(&text);
    let actions = actions(&text, &files, name);
    if old == new {
        prop_assert!(actions.is_empty());
        return Ok(());
    }
    prop_assert_eq!(files.len(), 1);
    let file = files[0].clone();
    prop_assert_eq!(actions.len(), file.hunks.len(), "a hunk without its action: {}", text);
    let action = &actions[hunk.index(actions.len())];

    // Some of its lines, where one end of the selection may be in another hunk.
    let lines: Vec<&Line> = file.hunks.iter().flat_map(|hunk| &hunk.lines).collect();
    let ends = ends.map(|end| end.index(lines.len()));
    let at = |line: &Line| {
        let new = line.new.map(|n| LineRef::new(Side::New, n));
        new.or(line.old.map(|n| LineRef::new(Side::Old, n))).expect("a line number")
    };
    let before: usize = file.hunks[..action.hunk].iter().map(|hunk| hunk.lines.len()).sum();
    let picked = |hunk: usize, line: usize| {
        let line = before + line;
        hunk == action.hunk && line >= ends[0].min(ends[1]) && line <= ends[0].max(ends[1])
    };
    let mut view = DiffState::new(files);
    view.set_selection(Some(LineRange { file: 0, start: at(lines[ends[0]]), end: at(lines[ends[1]]) }));
    let changes = file.hunks[action.hunk].lines.iter().enumerate();
    let count = changes.filter(|(i, line)| line.kind != LineKind::Context && picked(action.hunk, *i)).count();
    let part = selected(&view, action, name, staged);
    prop_assert_eq!(part.as_ref().map_or(0, |part| part.count), count);
    if let Some(part) = part {
        let wanted = expected(&file, now, other, staged, picked);
        prop_assert_eq!(part.patch.is_some(), wanted.is_some(), "{:?} for {:?}", part.patch, wanted);
        if let (Some(patch), Some(wanted)) = (part.patch, wanted) {
            repo.apply(&patch, staged)?;
            prop_assert_eq!(repo.index()?, wanted, "after {}", patch);
            repo.apply(&patch, !staged)?;
        }
    }
    prop_assert_eq!(&repo.index()?, now);

    // The whole hunk.
    repo.apply(&action.patch, staged)?;
    let whole = expected(&file, now, other, staged, |hunk, _| hunk == action.hunk);
    prop_assert_eq!(Some(repo.index()?), whole, "after {}", action.patch);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 192, ..ProptestConfig::default() })]

    /// Every hunk of a changed file has its action, whatever the file is called. Pressing it
    /// changes that hunk in the index and nothing else, and with lines selected, those lines
    /// and nothing else.
    #[test]
    fn an_action_changes_exactly_what_it_shows(
        name in name(),
        versions in versions(),
        staged: bool,
        hunk: prop::sample::Index,
        ends: [prop::sample::Index; 2],
    ) {
        check(&name, versions, staged, hunk, ends)?;
    }
}
