use super::links::*;

fn found(text: &str) -> Vec<&str> {
    find_paths(text).into_iter().map(|r| &text[r]).collect()
}

#[test]
fn bare_paths_are_found_and_prose_slashes_are_not() {
    assert_eq!(found("built once in src/renderer/App.tsx with it"), ["src/renderer/App.tsx"]);
    assert_eq!(found("see ./a/b.rs:12:3, then"), ["./a/b.rs:12:3"]);
    assert_eq!(found("(src/lib/x.ts)"), ["src/lib/x.ts"]);
    assert_eq!(found("and/or 2.5/3.0 text/text"), Vec::<&str>::new());
    assert_eq!(found("2.5/3.0#L4 and src/a.rs#L4"), ["src/a.rs#L4"], "a line alone does not make a path");
    assert_eq!(found("https://example.com/a/b.html"), Vec::<&str>::new());
    assert_eq!(found("C:\\repo\\main.rs done"), ["C:\\repo\\main.rs"]);
}

#[test]
fn the_rewrite_links_prose_paths_and_leaves_code_and_links_alone() {
    let src = "Open src/a_b.ts and `src/c.ts`.\n```\nsrc/d.ts\n```\n[docs](src/e.md)";
    assert_eq!(
        link_file_paths(src),
        "Open [src/a\\_b.ts](termul-file:src/a_b.ts) and `src/c.ts`.\n```\nsrc/d.ts\n```\n[docs](src/e.md)"
    );
}

#[test]
fn links_classify_as_files_urls_or_fragments() {
    assert_eq!(classify("termul-file:src/a%20b.ts"), LinkTarget::File("src/a b.ts".into()));
    assert_eq!(classify("src/e.md#L12"), LinkTarget::File("src/e.md:12".into()));
    assert_eq!(classify("App.tsx:12"), LinkTarget::File("App.tsx:12".into()));
    assert_eq!(classify("file:///tmp/x.txt"), LinkTarget::File("/tmp/x.txt".into()));
    assert_eq!(classify("https://reactrouter.com/x"), LinkTarget::Url("https://reactrouter.com/x".into()));
    assert_eq!(classify("#usage"), LinkTarget::Fragment("usage".into()));
    for link in ["tel:123", "file://server/share/x.txt", "//host/x.ts"] {
        assert_eq!(classify(link), LinkTarget::Url(link.into()));
    }
}

/// A multi-byte character where a drive letter's `:/` would sit is not sliced through: a
/// terminal row hovered over `a中/foo.rs` used to panic (CodeRabbit on #2539).
#[test]
fn a_wide_character_after_the_first_letter_does_not_panic() {
    assert_eq!(found("see a中/b/foo.rs here"), ["a中/b/foo.rs"]);
    assert_eq!(found("C:/w/app.ts"), ["C:/w/app.ts"], "an ASCII drive path still links");
}

/// `FILE_PATH_LINK_REGEX` never matches across a `:`, so React finds the path after a
/// diagnostic prefix (CodeRabbit on #2539).
#[test]
fn a_path_after_a_diagnostic_prefix_links() {
    assert_eq!(found("error:src/main.rs:12:4"), ["src/main.rs:12:4"]);
    assert_eq!(found("warn:a:./lib/x.ts"), ["./lib/x.ts"]);
    assert_eq!(found("see src/a.rs:12:4 ok"), ["src/a.rs:12:4"], "a line suffix stays on the path");
}

/// A run that goes on past a line suffix resumes at the next character, not the next byte
/// (CodeRabbit on #2539: `src/a.rs:12中` panicked).
#[test]
fn a_wide_character_right_after_a_line_suffix_does_not_panic() {
    assert_eq!(found("src/a.rs:12中 ok"), ["src/a.rs:12"]);
    assert_eq!(found("src/a.rs:12x/b.rs"), ["src/a.rs:12", "x/b.rs"], "as React's pattern matches again after the suffix");
}

/// One long colon-separated run (a `PATH`-like value) is scanned once, not once more after
/// each colon (CodeRabbit on #2539): 60,000 entries take milliseconds, not minutes.
#[test]
fn a_long_colon_separated_run_scans_in_linear_time() {
    let text = format!("{}src/a.rs", "ab:".repeat(60_000));
    let started = std::time::Instant::now();
    assert_eq!(found(&text), ["src/a.rs"]);
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(2), "took {took:?}");
}

/// A slash between words in prose ("Page / board" in a table header) is no path: it linked as
/// `/` and opening it toasted "Path is a directory, not a file: /".
#[test]
fn a_lone_slash_in_prose_is_not_a_path() {
    assert_eq!(found("Page / board"), Vec::<&str>::new());
    assert_eq!(found("Design System / FileField and ~/ or \\ alone"), Vec::<&str>::new());
    assert_eq!(found("see /usr/bin/env and ~/x.rs"), ["/usr/bin/env", "~/x.rs"], "a rooted path with segments still links");
    assert_eq!(link_file_paths("| Page / board | pdf |"), "| Page / board | pdf |");
}

#[test]
fn a_path_opens_without_what_stands_around_it() {
    for (text, path) in [
        ("Cannot find module './src/a.ts'", "./src/a.ts"),
        ("open '/tmp/it's/a.ts'", "/tmp/it's/a.ts"),
        ("run 'cat src/a.ts'", "src/a.ts"),
        ("see ('src/a.ts').", "src/a.ts"),
        ("(see src/a.ts.)", "src/a.ts"),
        ("(src/a.ts for one)", "src/a.ts"),
        ("[app/[slug].tsx]", "app/[slug].tsx"),
        ("((see app/x/(id)))", "app/x/(id)"),
        ("(C:/src/a.ts)", "C:/src/a.ts"),
        ("--out=C:\\src\\a.ts:3", "C:\\src\\a.ts:3"),
        ("fixed:2024/a.md", "2024/a.md"),
        ("(app)/page.tsx", "(app)/page.tsx"),
    ] {
        assert_eq!(found(text), [path], "{text}");
    }
}

#[test]
fn a_command_in_brackets_is_no_path() {
    assert_eq!(found("(/clear) or '/clear', (/) and (./)"), Vec::<&str>::new());
}

/// Counting the brackets anew for each one took minutes.
#[test]
fn a_very_long_run_of_brackets_is_read_in_one_pass() {
    let started = std::time::Instant::now();
    for run in [").", ")'", "(", "'(", "[("] {
        let run = run.repeat(50_000);
        for text in [format!("src/a.ts{run}"), format!("{run}src/a.ts"), format!("{run}src/a.ts{run}")] {
            find_paths(&text);
        }
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
}
