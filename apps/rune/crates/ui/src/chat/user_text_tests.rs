use std::rc::Rc;

use crate::composer::Pill;
use crate::markdown::{FILE_SCHEME, Hooks, LinkChipView, LinkTarget, classify};

use super::{command_skill_name, user_inline};

fn tokens() -> &'static theme::Tokens {
    theme::tokens("termul", true)
}

#[test]
fn urls_inside_composer_pill_labels_are_not_link_chips() {
    let pill = Pill::File { display: "https://inside-pill.dev/file".into(), abs_path: "/tmp/file".into() };
    let display = format!("{} https://outside.dev/ok", pill.token());
    let mut hooks = Hooks::<()>::default();
    hooks.link_chips = Some(Rc::new(|url, _| Some(LinkChipView { label: format!("chip {url}"), icon: None })));
    let inline = user_inline(tokens(), &display, &hooks);
    assert_eq!(inline.text, "https://inside-pill.dev/file chip https://outside.dev/ok");
    assert_eq!(inline.links.len(), 1);
    assert_eq!(inline.links[0].url, "https://outside.dev/ok");
}

#[test]
fn user_bubble_chip_labels_truncate_near_reacts_48_columns() {
    let long = "a".repeat(80);
    let mut hooks = Hooks::<()>::default();
    hooks.link_chips = Some(Rc::new(move |_, _| Some(LinkChipView { label: long.clone(), icon: None })));
    let inline = user_inline(tokens(), "https://outside.dev/ok", &hooks);
    assert_eq!(inline.text, format!("{}…", "a".repeat(47)));
    assert_eq!(inline.text.chars().count(), 48);
    assert_eq!(inline.links.len(), 1);
    assert_eq!(inline.links[0].range.end, inline.text.len());
}

/// Each pill kind wears its React chip's glyph and ink (`SkillChip`, `CommandChip`, `FileChip`,
/// `ToolChip`, `ConversationChip`, `NoteChip`, `SelectionContextChip`).
#[test]
fn every_pill_kind_draws_its_chip_glyph_and_ink() {
    let t = tokens();
    let c = &t.colors;
    let pills = [
        Pill::Skill { name: "review".into(), path: String::new() },
        Pill::Command { name: "compact".into() },
        Pill::File { display: "src/main.rs".into(), abs_path: "/w/src/main.rs".into() },
        Pill::File { display: "src/".into(), abs_path: "/w/src/".into() },
        Pill::Tool { id: "browser".into() },
        Pill::Conversation { title: "Fix login".into(), session_id: "s-1".into() },
        Pill::Note { title: "Retry backs off".into(), note_id: "note-1".into() },
        Pill::Context { text: "let x = 1;".into(), language: None },
    ];
    let display = pills.iter().map(Pill::token).collect::<Vec<_>>().join(" ");
    let inline = user_inline(t, &display, &Hooks::<()>::default());
    assert_eq!(inline.chips.len(), pills.len(), "one chip per pill");
    let label = |n: usize| inline.text[inline.chips[n].range.clone()].to_owned();
    assert_eq!(label(0), "review");
    assert_eq!(label(1), "/compact", "`CommandChip` shows `/name`");
    assert_eq!(label(2), "src/main.rs");
    assert!(label(7).starts_with("Context 1 "), "`SelectionContextChip` reads `Context N` then the preview: {}", label(7));
    let glyphs: Vec<*const rune::Icon> = inline.chips.iter().map(|chip| chip.glyph as *const rune::Icon).collect();
    let expected: Vec<*const rune::Icon> = [
        &theme::icons::SPARKLES,
        &theme::icons::TERMINAL_SQUARE,
        &theme::icons::FILE,
        &theme::icons::FOLDER,
        &theme::icons::GLOBE,
        &theme::icons::MESSAGE_SQUARE,
        &theme::icons::NOTE,
        &theme::icons::BLOCK_QUOTE,
    ]
    .into_iter()
    .map(|icon| icon as *const rune::Icon)
    .collect();
    assert_eq!(glyphs, expected);
    assert_eq!(inline.chips[0].ink, c.primary, "skills are primary");
    assert_eq!(inline.chips[1].ink, c.muted_foreground, "commands are muted");
    assert_eq!(inline.chips[5].ink, c.primary, "conversations are primary");
    assert!(inline.chips.iter().all(|chip| chip.open.is_none()), "with no skill index every chip is static");
}

/// `SkillChipLink` and `CommandChipLink`: a chip naming a known skill opens its `SKILL.md`,
/// a command through its bare name or a `skill:` prefix; other chips stay static.
#[test]
fn a_known_skill_chip_opens_its_skill_file() {
    let mut hooks = Hooks::<()>::default();
    hooks.skill_paths = Some(Rc::new(|name: &str, command: bool| {
        let name = if command { command_skill_name(name) } else { name };
        (name.trim().to_lowercase() == "review").then(|| "/home/me/.agents/skills/review (copy)/SKILL.md".to_owned())
    }));
    let display = [
        Pill::Skill { name: "Review".into(), path: String::new() },
        Pill::Command { name: "skill:review".into() },
        Pill::Command { name: "compact".into() },
        Pill::File { display: "a.rs".into(), abs_path: "/w/a.rs".into() },
    ]
    .iter()
    .map(Pill::token)
    .collect::<Vec<_>>()
    .join(" ");
    let inline = user_inline(tokens(), &display, &hooks);
    let open: Vec<Option<&str>> = inline.chips.iter().map(|c| c.open.as_deref()).collect();
    assert!(open[0].is_some_and(|url| url.starts_with(FILE_SCHEME)));
    assert_eq!(open[0], open[1], "the skill: command opens the same file");
    assert_eq!(open[2], None, "an unknown command stays static");
    assert_eq!(open[3], None, "file chips never open");
    assert_eq!(classify(open[0].unwrap()), LinkTarget::File("/home/me/.agents/skills/review (copy)/SKILL.md".into()), "the path survives the link");
}

#[test]
fn command_skill_name_strips_the_promoted_prefix() {
    assert_eq!(command_skill_name("skill:review"), "review");
    assert_eq!(command_skill_name("SKILL:review"), "review");
    assert_eq!(command_skill_name("review"), "review");
    assert_eq!(command_skill_name("ski"), "ski");
}
