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
        Pill::Canvas { label: "Hero frame".into(), ids: vec!["12".into()] },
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
            ("Hero frame", "Layers"),
        ]
    );
    let inks: Vec<_> = out.chips.iter().map(|chip| chip.ink).collect();
    assert_eq!(inks[0], c.primary, "a skill is primary");
    assert_eq!(inks[1], c.muted_foreground, "a command is muted");
    assert_eq!(inks[2], c.muted_foreground, "a file is muted");
    assert_eq!(inks[4], c.muted_foreground, "a tool's glyph is muted");
    assert_eq!(inks[5], c.primary, "a conversation is primary");
    assert_eq!(inks[7], c.primary, "a canvas mention is primary");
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
    assert!(out.spans.iter().all(|span| span.bg.is_none()), "no chip's wash is a span tint: the framed chips draw it as their pill");
    assert_eq!(out.chips[0].paint, None, "a skill chip is bare text");
    let paint = out.chips[1].paint.expect("the note chip is framed");
    assert_eq!(paint.bg, t.colors.foreground.alpha(0.04), "the note chip keeps its faint wash");
}

#[test]
fn framed_chips_wear_their_react_ring_and_static_chips_their_tooltip() {
    let t = t();
    let c = &t.colors;
    let shown = display(vec![
        Pill::Note { title: "Todo".into(), note_id: "n-1".into() },
        Pill::Conversation { title: "Earlier chat".into(), session_id: "s-2".into() },
        Pill::Canvas { label: "Hero frame".into(), ids: vec!["12".into()] },
        Pill::File { display: "src/main.rs".into(), abs_path: "/p/src/main.rs".into() },
        Pill::Tool { id: "browser".into() },
        Pill::Skill { name: "review".into(), path: String::new() },
        Pill::Command { name: "compact".into() },
    ]);
    let out = inline(t, &shown, &hooks(&[]));
    // `border-[0.5px] border-note-violet/35` on the note (the index hues n-1 violet).
    let note = out.chips[0].paint.expect("the note chip is framed");
    assert_eq!(note.ring_width, 0.5);
    assert_eq!(note.ring, super::user_chips::note_hue(t, model::notes::NoteColor::Violet).alpha(0.35));
    // `border border-primary/35 bg-primary/10` on the conversation and canvas chips.
    for chip in &out.chips[1..3] {
        let paint = chip.paint.expect("a primary chip is framed");
        assert_eq!((paint.bg, paint.ring, paint.ring_width), (c.primary.alpha(0.10), c.primary.alpha(0.35), 1.0));
    }
    // `title`: the note reads "… (note)", the file its name, the tool its wire text, the
    // static skill and command their labels.
    assert_eq!(out.chips[0].help.as_deref(), Some("Todo (note)"));
    assert_eq!(out.chips[1].help.as_deref(), Some("Earlier chat"));
    assert_eq!(out.chips[2].help.as_deref(), Some("Hero frame (canvas layer)"), "CanvasChip's singular title");
    assert_eq!(out.chips[3].help.as_deref(), Some("src/main.rs"));
    assert_eq!(out.chips[4].help.as_deref(), Some("(Use the browser tool from the troupe MCP server)"));
    assert_eq!(out.chips[5].help.as_deref(), Some("review"));
    assert_eq!(out.chips[6].help.as_deref(), Some("/compact"));

    let shown = display(vec![Pill::Canvas { label: "Hero frame".into(), ids: vec!["12".into(), "13".into()] }]);
    let out = inline(t, &shown, &hooks(&[]));
    assert_eq!(out.chips[0].help.as_deref(), Some("Hero frame (2 canvas layers)"), "two or more layers are counted");
}

#[test]
fn an_openable_chip_drops_its_static_tooltip() {
    let shown = display(vec![Pill::Skill { name: "review".into(), path: String::new() }]);
    let out = inline(t(), &shown, &hooks(&[("review", "/s/review/SKILL.md")]));
    assert_eq!(out.chips[0].help, None, "React drops the static tooltip when the chip opens: the button's own tooltip wins");
}

/// The user bubble (`rows.rs`: tinted, foreground body ink) with one chip, painted on the CPU.
fn painted_bubble(pill: &Pill, _: &mut rune::Cx<Pill>) -> rune::El {
    let t = t();
    let Inline { text, spans, links, chips } = inline(t, &display(vec![pill.clone()]), &Hooks::<()>::default());
    let bubble = crate::Bubble::new(text).spans(spans).links(links).chips(chips).variant(crate::BubbleVariant::Tinted).build(t);
    rune::col().px(20.0).py(20.0).child(bubble.key("bubble"))
}

/// Red channel of every pixel: the termul dark primary (`#3b9eff`) never passes 0x3b, the
/// foreground (`#e5e5e6`) sits at 0xe5.
fn reds(pill: Pill) -> Vec<u8> {
    let mut rt = rune::Runtime::new(pill, painted_bubble, (400.0, 120.0), rune::Env::new(true, 2.0));
    rt.frame(1.0 / 60.0);
    let pixels = rt.capture_subtree_pixels("bubble").expect("the bubble paints on the CPU");
    pixels.rgba().chunks_exact(4).filter(|px| px[3] > 0).map(|px| px[0]).collect()
}

#[test]
fn conversation_and_canvas_chip_icons_paint_in_primary() {
    for pill in [
        Pill::Conversation { title: "Earlier chat".into(), session_id: "s-2".into() },
        Pill::Canvas { label: "Hero frame".into(), ids: vec!["12".into()] },
    ] {
        let name = pill.label();
        let reds = reds(pill);
        assert!(!reds.is_empty(), "{name}: the bubble paints");
        let bright = reds.iter().filter(|r| **r > 0x80).count();
        assert_eq!(bright, 0, "{name}: no pixel in the foreground ink; the chip's label and icon are both text-primary");
    }
}
