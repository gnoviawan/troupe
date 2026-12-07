//! `UserMessageText`'s chips: each token draws its own glyph and ink, and only skill and
//! skill-backed command chips open a `SKILL.md`.

use std::rc::Rc;

use super::user_chips::{ChipHooks, Inline, command_skill_name, inline};
use crate::composer::{Doc, Part, Pill};
use crate::markdown::{FILE_SCHEME, Hooks};
use crate::{BubbleChip, ChipGlyph};

fn t() -> &'static theme::Tokens {
    theme::tokens("termul", true)
}

fn display(pills: Vec<Pill>) -> String {
    let mut parts = Vec::new();
    for pill in pills {
        parts.push(Part::Pill(pill));
        parts.push(Part::Text(" ".into()));
    }
    Doc { parts }.display_text()
}

fn hooks(skills: &[(&str, &str)]) -> Hooks<()> {
    let skills: Vec<(String, String)> = skills.iter().map(|(n, p)| ((*n).to_lowercase(), (*p).to_owned())).collect();
    Hooks {
        chips: Some(ChipHooks {
            skill_file: Rc::new(move |name: &str| skills.iter().find(|(n, _)| *n == name.trim().to_lowercase()).map(|(_, p)| p.clone())),
            note_color: Rc::new(|id: &str| (id == "n-1").then_some(model::notes::NoteColor::Violet)),
        }),
        ..Hooks::default()
    }
}

fn glyph(chip: &BubbleChip) -> &'static str {
    match &chip.glyph {
        ChipGlyph::Icon(icon) => icon.name,
        ChipGlyph::Dot(_) => "dot",
    }
}

fn label<'a>(out: &'a Inline, chip: &BubbleChip) -> &'a str {
    &out.text[chip.range.clone()]
}

#[test]
fn each_chip_wears_its_react_glyph_and_ink() {
    let t = t();
    let c = &t.colors;
    let shown = display(vec![
        Pill::Skill { name: "review".into(), path: String::new() },
        Pill::Command { name: "compact".into() },
        Pill::File { display: "src/main.rs".into(), abs_path: "/p/src/main.rs".into() },
        Pill::File { display: "src/".into(), abs_path: "/p/src/".into() },
        Pill::Tool { id: "browser".into() },
        Pill::Conversation { title: "Earlier chat".into(), session_id: "s-2".into() },
        Pill::Note { title: "Todo".into(), note_id: "n-1".into() },
    ]);
    let out = inline(t, &shown, &Hooks::<()>::default());
    let seen: Vec<(&str, &str)> = out.chips.iter().map(|chip| (label(&out, chip), glyph(chip))).collect();
    assert_eq!(
        seen,
        vec![
            ("review", "Sparkles"),
            ("/compact", "TerminalSquare"),
            ("src/main.rs", "File"),
            ("src/", "Folder"),
            ("Browser", "Globe"),
            ("Earlier chat", "MessageSquare"),
            ("Todo", "dot"),
        ]
    );
    let inks: Vec<_> = out.chips.iter().map(|chip| chip.ink).collect();
    assert_eq!(inks[0], c.primary, "a skill is primary");
    assert_eq!(inks[1], c.muted_foreground, "a command is muted");
    assert_eq!(inks[2], c.muted_foreground, "a file is muted");
    assert_eq!(inks[4], c.muted_foreground, "a tool's glyph is muted");
    assert_eq!(inks[5], c.primary, "a conversation is primary");
    assert!(out.chips.iter().all(|chip| chip.link.is_none()), "without the skill index every chip is static");
}

#[test]
fn a_skill_chip_opens_its_skill_md_from_the_index() {
    let shown = display(vec![Pill::Skill { name: "Review".into(), path: String::new() }]);
    let out = inline(t(), &shown, &hooks(&[("review", "/home/u/.agents/skills/review/SKILL.md")]));
    let link = out.chips[0].link.clone().expect("a known skill is a button");
    assert_eq!(link.help, "Open Review SKILL.md");
    assert_eq!(link.label, "Open skill Review");
    assert_eq!(
        crate::markdown::classify(&link.url),
        crate::markdown::LinkTarget::File("/home/u/.agents/skills/review/SKILL.md".into()),
        "the press opens the file"
    );
    assert!(link.url.starts_with(FILE_SCHEME));
}

#[test]
fn a_skill_chip_prefers_the_path_the_composer_picked() {
    let shown = display(vec![Pill::Skill { name: "review".into(), path: "/picked/SKILL.md".into() }]);
    let out = inline(t(), &shown, &hooks(&[("review", "/indexed/SKILL.md")]));
    let link = out.chips[0].link.clone().expect("button");
    assert_eq!(crate::markdown::classify(&link.url), crate::markdown::LinkTarget::File("/picked/SKILL.md".into()));
}

#[test]
fn a_command_chip_opens_the_skill_it_publishes() {
    let shown = display(vec![Pill::Command { name: "skill:review".into() }, Pill::Command { name: "compact".into() }]);
    let out = inline(t(), &shown, &hooks(&[("review", "/s/review/SKILL.md")]));
    assert_eq!(label(&out, &out.chips[0]), "/skill:review");
    let link = out.chips[0].link.clone().expect("a skill-backed command is a button");
    assert_eq!(link.help, "Open review SKILL.md");
    assert!(out.chips[1].link.is_none(), "a plain command stays static");
}

#[test]
fn the_skill_prefix_drops_in_any_case() {
    assert_eq!(command_skill_name("skill:review"), "review");
    assert_eq!(command_skill_name("SKILL:Review"), "Review");
    assert_eq!(command_skill_name("review"), "review");
    assert_eq!(command_skill_name("sk"), "sk");
}

#[test]
fn a_long_label_truncates_at_forty_columns() {
    let name = "a".repeat(60);
    let shown = display(vec![Pill::File { display: name.clone(), abs_path: format!("/p/{name}") }]);
    let out = inline(t(), &shown, &Hooks::<()>::default());
    let shown = label(&out, &out.chips[0]);
    assert_eq!(shown.chars().count(), 40);
    assert!(shown.ends_with('…'));
}

#[test]
fn chips_carry_no_muted_tint() {
    let t = t();
    let shown = display(vec![Pill::Skill { name: "review".into(), path: String::new() }, Pill::Note { title: "Todo".into(), note_id: "n-1".into() }]);
    let out = inline(t, &shown, &hooks(&[]));
    // `SkillChip` is coloured text only; a note chip sits on `bg-foreground/[0.04]`.
    assert_eq!(out.spans[0].bg, None, "no wash behind a skill chip");
    assert_eq!(out.spans[1].bg, Some(t.colors.foreground.alpha(0.04)), "the note chip keeps its faint wash");
}
