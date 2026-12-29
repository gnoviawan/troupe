use super::*;

#[test]
fn a_relative_link_tries_the_chat_folder_then_the_project_root() {
    let got = candidates("./src/a.rs", Some("/w/alpha/.wt/one"), Some("/w/alpha"));
    assert_eq!(got, Ok(vec!["/w/alpha/.wt/one/src/a.rs".to_owned(), "/w/alpha/src/a.rs".to_owned()]));
}

#[test]
fn the_same_folder_twice_is_one_candidate() {
    assert_eq!(candidates("src/a.rs", Some("/w/alpha/"), Some("/w/alpha")), Ok(vec!["/w/alpha/src/a.rs".to_owned()]));
}

#[test]
fn a_line_suffix_or_fragment_is_not_part_of_the_path() {
    let roots = (Some("/w"), None);
    assert_eq!(candidates("a.rs:12:3", roots.0, roots.1), Ok(vec!["/w/a.rs".to_owned()]));
    assert_eq!(candidates("`a.rs:12`", roots.0, roots.1), Ok(vec!["/w/a.rs".to_owned()]));
    assert_eq!(candidates("a.rs#L4C2-L9", roots.0, roots.1), Ok(vec!["/w/a.rs".to_owned()]));
    assert_eq!(extract_candidate("notes#intro"), "notes#intro");
}

#[test]
fn a_link_asks_for_the_line_it_cites() {
    let cited = [("a.rs:12:3", 12), ("`a.rs:12`", 12), ("a.rs#L4C2-L9", 4), ("a.rs#l7", 7), ("a:1:2:3", 2), ("a.rs:5#L3", 3)];
    for (raw, line) in cited {
        assert_eq!(super::line(raw), Some(line), "{raw}");
    }
    for raw in ["a.rs", "a.rs:0", "a.rs#intro", "a.rs#L", "L12", "a.rs:12a", ""] {
        assert_eq!(super::line(raw), None, "{raw}");
    }
}

/// The rows of `localLinkPath` in `chat-markdown-file-links.test.ts`, and more.
#[test]
fn a_markdown_link_names_a_local_file_or_stays_a_link() {
    let files = [
        ("src/e.md#L12", "src/e.md:12"),
        ("src/e.md#L12C3-L20", "src/e.md:12"),
        ("src/e.md:4#L12", "src/e.md:4"),
        ("src/e.md#usage", "src/e.md"),
        ("src/a%20b.ts?raw", "src/a b.ts"),
        ("App.tsx:12", "App.tsx:12"),
        ("App.tsx:12:3", "App.tsx:12:3"),
        ("src/Makefile:12", "src/Makefile:12"),
        ("C:/w/a.ts", "C:/w/a.ts"),
        ("C:%5Cw%5Ca.ts", "C:\\w\\a.ts"),
        ("file:///tmp/x.txt#L3", "/tmp/x.txt:3"),
        ("FILE://LocalHost/tmp/x.txt", "/tmp/x.txt"),
        ("file:/tmp/x.txt", "/tmp/x.txt"),
        ("file:///C:/w/a.ts", "C:/w/a.ts"),
    ];
    for (url, path) in files {
        assert_eq!(local_link_path(url).as_deref(), Some(path), "{url}");
    }
    let links = [
        "https://a.dev/x.ts:12",
        "mailto:a@b.c",
        "tel:123",
        "sms:555:1",
        "#L12",
        "",
        "//host/a.ts",
        "/%2Fhost/a.ts",
        "%5C%5Cserver%5Cshare",
        "file://server/share/x.txt",
        "file:////server/share/x.txt",
        "file:///",
        "file://",
        "file:x.txt",
        "src/%zz.ts",
        "src/%2",
        "src/%ff.ts",
        "src/a%0Ab.ts",
        "?q=1",
    ];
    for url in links {
        assert_eq!(local_link_path(url), None, "{url}");
    }
}

#[test]
fn a_dotdot_escape_is_refused() {
    assert_eq!(candidates("../../../.ssh/config", Some("/home/u/p/.wt/one"), Some("/home/u/p")), Err(Failure::NotFound));
    assert_eq!(candidates("src/../../x", Some("/w/p"), None), Err(Failure::NotFound));
    assert_eq!(candidates("../../../../../../etc/passwd", Some("/w/p"), None), Err(Failure::NotFound));
}

#[test]
fn a_dotdot_that_stays_inside_its_root_is_kept() {
    assert_eq!(candidates("src/../b.rs", Some("/w/p"), None), Ok(vec!["/w/p/b.rs".to_owned()]));
    // Each root checks its own join: `sub/../a.rs` is inside both.
    let got = candidates("sub/../a.rs", Some("/w/p/.wt/one"), Some("/w/p"));
    assert_eq!(got, Ok(vec!["/w/p/.wt/one/a.rs".to_owned(), "/w/p/a.rs".to_owned()]));
    // A climb out of the worktree is refused even though the project root holds the folder.
    assert_eq!(candidates("../../a.rs", Some("/w/p/.wt/one"), Some("/w/p")), Err(Failure::NotFound));
}

#[test]
fn an_absolute_link_outside_both_roots_is_refused() {
    assert_eq!(candidates("/etc/shadow", Some("/w/p/.wt/one"), Some("/w/p")), Err(Failure::NotFound));
    assert_eq!(candidates("/w/p/../secret", Some("/w/p"), None), Err(Failure::NotFound));
    assert_eq!(candidates("/w/pother/a.rs", Some("/w/p"), None), Err(Failure::NotFound));
}

#[test]
fn an_absolute_link_inside_a_root_opens_as_is() {
    assert_eq!(candidates("/w/p/src/a.rs:3", Some("/w/p/.wt/one"), Some("/w/p")), Ok(vec!["/w/p/src/a.rs".to_owned()]));
}

#[test]
fn no_folder_is_missing_context() {
    assert_eq!(candidates("src/a.rs", None, None), Err(Failure::MissingContext));
    assert_eq!(candidates("src/a.rs", Some(""), None), Err(Failure::MissingContext));
    assert_eq!(candidates("/etc/hosts", None, None), Err(Failure::MissingContext));
}

#[test]
fn a_trailing_slash_is_a_folder() {
    assert_eq!(candidates("src/", Some("/w/p"), None), Err(Failure::NotFile));
}

#[test]
fn windows_roots_compare_without_case() {
    assert_eq!(candidates("C:\\W\\P\\a.rs", Some("c:/w/p"), None), Ok(vec!["C:/W/P/a.rs".to_owned()]));
    assert_eq!(candidates("D:/x.rs", Some("c:/w/p"), None), Err(Failure::NotFound));
}

#[test]
fn the_probe_opens_the_first_candidate_the_host_calls_a_file() {
    let (mut probe, step) = Probe::start(vec!["/a/x".into(), "/b/x".into()]);
    assert_eq!(step, Step::Info("/a/x".into()));
    assert_eq!(probe.answer(Answer::Missing), Step::Info("/b/x".into()));
    assert_eq!(probe.answer(Answer::File), Step::Open("/b/x".into()));
}

#[test]
fn the_probe_reports_a_folder_when_nothing_was_a_file() {
    let (mut probe, _) = Probe::start(vec!["/a/x".into(), "/b/x".into()]);
    assert_eq!(probe.answer(Answer::Folder), Step::Info("/b/x".into()));
    assert_eq!(probe.answer(Answer::Missing), Step::Fail(Failure::NotFile));
    let (mut probe, _) = Probe::start(vec!["/a/x".into()]);
    assert_eq!(probe.answer(Answer::Missing), Step::Fail(Failure::NotFound));
}

#[test]
fn a_forbidden_info_reads_the_file_instead() {
    let (mut probe, _) = Probe::start(vec!["/a/x".into(), "/b/x".into()]);
    assert_eq!(probe.answer(Answer::Forbidden), Step::Read("/a/x".into()));
    assert!(probe.reading());
    assert_eq!(probe.answer(read_failure("No such file or directory (os error 2)")), Step::Info("/b/x".into()));
    assert!(!probe.reading());
    assert_eq!(probe.answer(Answer::Forbidden), Step::Read("/b/x".into()));
    assert_eq!(probe.answer(read_failure("permission denied")), Step::Open("/b/x".into()));
    assert_eq!(read_failure("cannot read a directory as a file"), Answer::ReadFolder);
}

#[test]
fn messages_match_react() {
    assert_eq!(message("a.rs:3", Failure::NotFound), "File not found: a.rs");
    assert_eq!(message("src/", Failure::NotFile), "Path is a directory, not a file: src/");
    assert_eq!(
        message("a.rs", Failure::MissingContext),
        "No project or working directory found; set a project/cwd to open paths: a.rs"
    );
}
