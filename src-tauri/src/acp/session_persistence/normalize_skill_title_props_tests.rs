//! Property tests for titling a chat that opens with skills, from dec9219dd (#1203)
//! (#3012, P1.4l).
//!
//! The composer sends a prompt with skills as `# Agent Skills` framing
//! (`formatPromptWithSkills` in `src/renderer/lib/skills-prompt.ts`), optionally after a
//! `/command `. The chat's title comes from the user's text inside that framing, not from the
//! framing. These properties build prompts the way the composer does and check the title.

use proptest::prelude::*;
use proptest::sample::select;

use super::skills_framing_title;

/// A skill name in the renderer's `SKILL_NAME_RE` (`[\p{L}\p{N}\p{M}_.-]+`): ASCII, other
/// letters, and names with a combining mark, as a macOS (NFD) folder name has.
fn name(with_marks: bool) -> BoxedStrategy<String> {
    let plain = prop_oneof![
        3 => "[a-z][a-z0-9_.-]{0,10}",
        1 => select(&["名前", "écrire", "Skill2"][..]).prop_map(str::to_owned),
    ];
    if with_marks {
        prop_oneof![
            3 => plain,
            1 => select(&["cafe\u{301}", "nai\u{308}ve"][..]).prop_map(str::to_owned),
        ]
        .boxed()
    } else {
        plain.boxed()
    }
}

fn path() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "/[a-z]{1,6}/[a-z]{1,6}/SKILL\\.md",
        1 => Just("C:\\skills\\a: b\\SKILL.md".to_owned()),
    ]
}

/// The user's text, which may be empty, span lines, or carry `(name)` markers.
fn user_text() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        3 => proptest::collection::vec(select(&["fix", "the", "bug", "(review)", "now\nplease", "  "][..]), 1..6)
            .prop_map(|w| w.join(" ")),
    ]
}

/// `formatPromptWithSkills`: trimmed, de-duplicated `name: path` lines under the header,
/// then the trimmed user text after `---` when there is any.
fn format_prompt_with_skills(
    skills: &[(String, String)],
    user_text: &str,
) -> (String, Vec<String>) {
    let user = user_text.trim();
    let mut names: Vec<String> = Vec::new();
    let mut lines = Vec::new();
    for (name, path) in skills {
        let (name, path) = (name.trim(), path.trim());
        if name.is_empty() || path.is_empty() || names.iter().any(|n| n == name) {
            continue;
        }
        names.push(name.to_owned());
        lines.push(format!("{name}: {path}"));
    }
    if lines.is_empty() {
        return (user.to_owned(), names);
    }
    let section = format!("# Agent Skills\n\n{}", lines.join("\n"));
    let wire = if user.is_empty() {
        section
    } else {
        format!("{section}\n\n---\n\n{user}")
    };
    (wire, names)
}

fn check(
    command: Option<&str>,
    skills: &[(String, String)],
    user: &str,
) -> Result<(), TestCaseError> {
    let (framed, names) = format_prompt_with_skills(skills, user);
    let wire = match command {
        Some(c) => format!("/{c} {framed}"),
        None => framed,
    };
    let got = skills_framing_title(&wire);
    if names.is_empty() {
        // No skills: nothing is framed, so there's no skills title.
        prop_assert_eq!(got, None, "{:?}", wire);
        return Ok(());
    }
    let rest = if user.trim().is_empty() {
        names
            .iter()
            .map(|n| format!("({n})"))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        user.trim().to_owned()
    };
    let want = match command {
        Some(c) => format!("/{c} {rest}"),
        None => rest,
    };
    prop_assert_eq!(got, Some(want), "{:?}", wire);
    Ok(())
}

proptest! {
    /// From dec9219dd (#1203): a chat that opens with skills is titled from the user's text
    /// inside the framing, or from the skill names in parentheses when the user typed
    /// nothing, after the `/command` it was sent with. A prompt without skills has no skills
    /// title.
    #[test]
    fn a_skills_prompt_is_titled_from_the_user_text(
        command in proptest::option::of("[a-z][a-z-]{0,8}"),
        skills in proptest::collection::vec((name(false), path()), 0..4),
        user in user_text(),
    ) {
        check(command.as_deref(), &skills, &user)?;
    }

    /// The same for skill names with a combining mark, which the renderer's `SKILL_NAME_RE`
    /// accepts (`\p{M}`) and a macOS folder name carries in NFD form. The host rejects them
    /// today, so such a chat is titled with the raw framing (#3144).
    #[test]
    #[ignore = "#3144: a skill name with a combining mark is not parsed"]
    fn a_skill_name_with_a_combining_mark_is_a_skill_name(
        command in proptest::option::of("[a-z][a-z-]{0,8}"),
        skills in proptest::collection::vec((name(true), path()), 1..4),
        user in user_text(),
    ) {
        check(command.as_deref(), &skills, &user)?;
    }
}
