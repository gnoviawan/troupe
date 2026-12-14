//! `wireTextToDisplay` and `wireBlocksToDisplay` on the cases of React's
//! `lib/skills-wire-reverse.test.ts`: skill framing, file links and selection quotes.

use serde_json::{Value, json};

use super::wire_display::{
    display_record_blocks, wire_blocks_to_display, wire_blocks_to_display_with_skills,
    wire_text_to_display,
};
use crate::composer::doc::{CMD_END, CMD_START, Pill, SKILL_END, SKILL_START};
use crate::composer::wire::{format_with_skills, serialize_contexts, wire_text};

const GIT_PATH: &str = "/home/u/.agents/skills/git-worktree/SKILL.md";
const REL_PATH: &str = "/home/u/.agents/skills/release-version/SKILL.md";
const WIN_PATH: &str = "E:\\open-source\\PecutAPP\\termul\\.agents\\skills\\bmad-build\\SKILL.md";

fn skill(name: &str) -> String {
    format!("{SKILL_START}{name}{SKILL_END}")
}

fn command(name: &str) -> String {
    format!("{CMD_START}{name}{CMD_END}")
}

fn file(display: &str, path: &str) -> String {
    Pill::File {
        display: display.into(),
        abs_path: path.into(),
    }
    .token()
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn link(uri: &str, name: &str) -> Value {
    json!({ "type": "resource_link", "uri": uri, "name": name })
}

#[test]
fn reconstructs_a_single_framed_skill_with_its_inline_marker() {
    let wire =
        format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\nuse this (git-worktree) now");
    assert_eq!(
        wire_text_to_display(&wire),
        format!("use this {} now", skill("git-worktree"))
    );
}

#[test]
fn reconstructs_multiple_skills_keeping_each_marker_and_duplicates() {
    let wire = format!(
        "# Agent Skills\n\ngit-worktree: {GIT_PATH}\nrelease-version: {REL_PATH}\n\n---\n\nfirst (git-worktree) then (git-worktree) and (release-version)"
    );
    assert_eq!(
        wire_text_to_display(&wire),
        format!(
            "first {} then {} and {}",
            skill("git-worktree"),
            skill("git-worktree"),
            skill("release-version")
        )
    );
}

#[test]
fn reconstructs_a_token_only_send_and_a_windows_path() {
    let wire = format!("# Agent Skills\n\nbmad-build: {WIN_PATH}\n\n---\n\n(bmad-build)");
    assert_eq!(wire_text_to_display(&wire), skill("bmad-build"));
}

#[test]
fn reconstructs_a_command_prefixed_turn() {
    let wire = format!(
        "/compact # Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\n(git-worktree) hello"
    );
    assert_eq!(
        wire_text_to_display(&wire),
        format!("{} {} hello", command("compact"), skill("git-worktree"))
    );
}

#[test]
fn reconstructs_chips_for_a_token_free_send() {
    let one = format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}");
    assert_eq!(wire_text_to_display(&one), skill("git-worktree"));
    let two = format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\nrelease-version: {REL_PATH}");
    assert_eq!(
        wire_text_to_display(&two),
        format!("{} {}", skill("git-worktree"), skill("release-version"))
    );
}

#[test]
fn keeps_a_separator_only_fragment_raw() {
    let prefix = format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\n");
    assert_eq!(wire_text_to_display(&prefix), prefix);
}

#[test]
fn passes_through_text_that_is_not_the_framing() {
    let no_marker = format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\nno markers here");
    let extra =
        format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\nextra\n\n---\n\n(git-worktree)");
    let blank_in_header =
        format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n\n\n---\n\n(git-worktree)");
    let empty_path = "# Agent Skills\n\ngit-worktree:\n\n---\n\n(git-worktree)".to_owned();
    let bad_name = format!("# Agent Skills\n\nnot a name: {GIT_PATH}\n\n---\n\n(git-worktree)");
    let empty_header = "# Agent Skills\n\n\n\n---\n\n(git-worktree)".to_owned();
    let no_header = "intro\n\n---\n\n(git-worktree)".to_owned();
    let prose = "The agent framed it as # Agent Skills but there is no separator here".to_owned();
    for text in [
        no_marker,
        extra,
        blank_in_header,
        empty_path,
        bad_name,
        empty_header,
        no_header,
        prose,
        "hello world".to_owned(),
        String::new(),
        "/compact hello".to_owned(),
        "/tmp is full".to_owned(),
        "/help".to_owned(),
        "/compact hi\r\nthere".to_owned(),
    ] {
        assert_eq!(wire_text_to_display(&text), text);
    }
}

#[test]
fn keeps_an_unframed_marker_literal() {
    let wire = format!(
        "# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\nsee (footnote) and (git-worktree)"
    );
    assert_eq!(
        wire_text_to_display(&wire),
        format!("see (footnote) and {}", skill("git-worktree"))
    );
}

#[test]
fn is_a_no_op_on_display_text_that_already_has_tokens() {
    let display = format!("use this {} now", skill("git-worktree"));
    assert_eq!(wire_text_to_display(&display), display);
}

#[test]
fn reconstructs_a_non_ascii_skill_name_and_crlf_framing() {
    let wire = "# Agent Skills\n\nCafé-review: /skills/cafe/SKILL.md\n\n---\n\nrun (Café-review)";
    assert_eq!(
        wire_text_to_display(wire),
        format!("run {}", skill("Café-review"))
    );
    let crlf = format!(
        "/compact # Agent Skills\r\n\r\ngit-worktree: {GIT_PATH}\r\n\r\n---\r\n\r\n(git-worktree) hello"
    );
    assert_eq!(
        wire_text_to_display(&crlf),
        format!("{} {} hello", command("compact"), skill("git-worktree"))
    );
}

#[test]
fn round_trips_the_composers_skill_framing() {
    let display = format!(
        "use this {} and {}",
        skill("git-worktree"),
        skill("release-version")
    );
    let wire = format_with_skills(
        &[
            ("git-worktree".into(), GIT_PATH.into()),
            ("release-version".into(), REL_PATH.into()),
        ],
        &display,
    );
    assert_eq!(wire_text_to_display(&wire), display);
}

#[test]
fn blocks_normalize_text_and_keep_other_blocks() {
    let image = json!({ "type": "image", "data": "abc" });
    let blocks = vec![
        text(&format!(
            "# Agent Skills\n\nbmad-build: {WIN_PATH}\n\n---\n\n(bmad-build)"
        )),
        image.clone(),
    ];
    assert_eq!(
        wire_blocks_to_display(blocks),
        vec![text(&skill("bmad-build")), image]
    );
}

#[test]
fn blocks_without_framing_are_unchanged() {
    let plain = vec![text("hello")];
    assert_eq!(wire_blocks_to_display(plain.clone()), plain);
    let no_text = vec![json!({ "type": "text" })];
    assert_eq!(wire_blocks_to_display(no_text.clone()), no_text);
    assert!(wire_blocks_to_display(Vec::new()).is_empty());
}

#[test]
fn rebuilds_file_pills_from_resource_links_and_keeps_each_link() {
    let image = json!({ "type": "image", "data": "abc" });
    let attached = json!({
        "type": "resource_link",
        "uri": "file:///E:/work/my%20app/src/auth.ts",
        "name": "auth.ts",
        "mimeType": "text/plain"
    });
    let blocks = vec![
        text("compare (auth.ts) with (auth.ts) and (notes)"),
        image.clone(),
        attached.clone(),
    ];
    let pill = file("auth.ts", "E:/work/my app/src/auth.ts");
    assert_eq!(
        wire_blocks_to_display(blocks),
        vec![
            text(&format!("compare {pill} with {pill} and (notes)")),
            image,
            attached
        ]
    );
}

#[test]
fn rebuilds_file_pills_inside_a_framed_command_prefixed_prompt() {
    let blocks = vec![
        text(&format!(
            "/review # Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\n(git-worktree) on (auth.ts)"
        )),
        link("file:///home/u/app/auth.ts", "auth.ts"),
    ];
    assert_eq!(
        wire_blocks_to_display(blocks),
        vec![
            text(&format!(
                "{} {} on {}",
                command("review"),
                skill("git-worktree"),
                file("auth.ts", "/home/u/app/auth.ts")
            )),
            link("file:///home/u/app/auth.ts", "auth.ts"),
        ]
    );
}

#[test]
fn keeps_a_marker_as_text_when_same_named_links_point_at_different_files() {
    let blocks = vec![
        text("(index.ts) vs (index.ts) vs (index.ts)"),
        link("file:///a/index.ts", "index.ts"),
        link("file:///b/index.ts", "index.ts"),
    ];
    assert_eq!(wire_blocks_to_display(blocks.clone()), blocks);
}

#[test]
fn keeps_the_marker_of_a_link_with_a_malformed_uri_as_text() {
    let blocks = vec![
        text("(bad.ts) and (auth.ts)"),
        link("file:///%", "bad.ts"),
        link("file:///w/auth.ts", "auth.ts"),
    ];
    let mut expected = blocks.clone();
    expected[0] = text(&format!("(bad.ts) and {}", file("auth.ts", "/w/auth.ts")));
    assert_eq!(wire_blocks_to_display(blocks), expected);
}

#[test]
fn keeps_a_link_with_no_marker_as_an_attachment() {
    let blocks = vec![
        text("see attached"),
        link("file:///a/report.pdf", "report.pdf"),
    ];
    assert_eq!(wire_blocks_to_display(blocks.clone()), blocks);
}

#[test]
fn a_reserved_escape_in_a_file_uri_stays_encoded() {
    let blocks = vec![
        text("(a.ts)"),
        link("file:///w/dir%23one/a%2Fb/a.ts", "a.ts"),
    ];
    assert_eq!(
        wire_blocks_to_display(blocks)[0],
        text(&file("a.ts", "/w/dir%23one/a%2Fb/a.ts"))
    );
}

#[test]
fn emits_the_skill_sentinels_the_bubble_parses() {
    let wire = format!("# Agent Skills\n\ngit-worktree: {GIT_PATH}\n\n---\n\n(git-worktree)");
    let out = wire_blocks_to_display(vec![text(&wire)]);
    let shown = out[0]["text"].as_str().expect("text");
    assert!(shown.contains(SKILL_START) && shown.contains(SKILL_END));
    assert!(!shown.contains("# Agent Skills"));
}

fn context(text: &str, language: Option<&str>) -> String {
    Pill::Context {
        text: text.into(),
        language: language.map(Into::into),
    }
    .token()
}

#[test]
fn restores_context_chips_from_a_plain_prompt() {
    let display = format!(
        "Explain {} please",
        context("call (git-worktree) first", Some("sh"))
    );
    assert_eq!(wire_text_to_display(&serialize_contexts(&display)), display);
}

#[test]
fn restores_context_and_skill_chips_from_a_skill_framed_prompt() {
    let display = format!(
        "Use {} on {}",
        skill("git-worktree"),
        context("call (git-worktree) first", Some("sh"))
    );
    let wire = format_with_skills(
        &[("git-worktree".into(), GIT_PATH.into())],
        &serialize_contexts(&display),
    );
    assert!(wire.starts_with("# Agent Skills"));
    assert_eq!(wire_text_to_display(&wire), display);
}

#[test]
fn restores_prose_contexts_a_command_and_several_quotes() {
    let display = format!(
        "{} look at {} and {}",
        command("review"),
        context("first\nquote", None),
        context("second", Some(""))
    );
    let wire = wire_text(&display, &[], None, None);
    assert!(wire.starts_with("/review\n\nContext 1"));
    assert_eq!(wire_text_to_display(&wire), display);
}

#[test]
fn undoes_the_escape_of_a_typed_marker_and_leaves_other_text() {
    let typed = "see \\[Context 1] here (selected from the conversation):";
    assert_eq!(
        wire_text_to_display(typed),
        "see [Context 1] here (selected from the conversation):"
    );
    let label_only = "Context 1 (selected from the conversation):\nno quote";
    assert_eq!(wire_text_to_display(label_only), label_only);
}

#[test]
fn a_long_backslash_run_beside_the_label_is_read_in_one_pass() {
    let suffix = " (selected from the conversation):";
    let run = "\\".repeat(60_000);
    let text = format!("{run} then{suffix}");
    let started = std::time::Instant::now();
    assert_eq!(wire_text_to_display(&text), text);
    assert!(started.elapsed().as_millis() < 1000, "the run is not rescanned per character");
    // Markers after a run keep their one-backslash unescape.
    let marked = format!("\\\\\\[Context 3] and \\ alone{suffix}");
    assert_eq!(
        wire_text_to_display(&marked),
        format!("\\\\[Context 3] and \\ alone{suffix}")
    );
}

#[test]
fn the_reverse_reports_the_skill_paths_its_framing_named() {
    let wire = format!(
        "# Agent Skills\n\ngit-worktree: {GIT_PATH}\nrelease-version: {REL_PATH}\n\n---\n\n(git-worktree) then (release-version) and (git-worktree)"
    );
    let (display, skills) = wire_blocks_to_display_with_skills(vec![text(&wire)]);
    assert_eq!(
        display[0]["text"],
        json!(format!(
            "{} then {} and {}",
            skill("git-worktree"),
            skill("release-version"),
            skill("git-worktree")
        ))
    );
    assert_eq!(
        skills,
        vec![
            ("git-worktree".to_owned(), GIT_PATH.to_owned()),
            ("release-version".to_owned(), REL_PATH.to_owned())
        ]
    );
    let (_, none) = wire_blocks_to_display_with_skills(vec![text("plain (git-worktree)")]);
    assert!(none.is_empty());
}

#[test]
fn a_recorded_display_override_reads_back_as_the_text_the_user_typed() {
    for typed in [
        "\\[Context 1] (selected from the conversation):",
        "[Context 2] (selected from the conversation): x",
        "plain (selected from the conversation): \\\\[Context 7]",
    ] {
        let recorded = display_record_blocks(vec![text(typed)]);
        assert_eq!(
            wire_blocks_to_display(recorded),
            vec![text(typed)],
            "{typed}"
        );
    }
    // Text without the label, and other blocks, are recorded as they are.
    let other = vec![text("\\[Context 1] alone"), link("file:///a", "a")];
    assert_eq!(display_record_blocks(other.clone()), other);
}
