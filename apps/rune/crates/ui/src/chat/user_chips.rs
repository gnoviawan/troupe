//! A sent message's composer tokens as the chips `UserMessageText` draws in its bubble:
//! `SkillChipLink` (Sparkles, primary) and `CommandChipLink` (TerminalSquare, muted, `/name`)
//! open the skill's `SKILL.md` when the chat's skill index knows it; `FileChip` (File or
//! Folder, muted), `ToolChip` (the tool's icon, muted, on a foreground label),
//! `ConversationChip` (MessageSquare on a primary tint) and `MentionedNoteChip` (the note's
//! colour dot on a faint wash) are static. Bare URLs become link chips.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Color, Pixels};
use theme::Tokens;
use theme::icons as i;

use crate::composer::{Part, Pill, parse_display};
use crate::markdown::{FILE_SCHEME, Hooks, LinkChipView};
use crate::{BubbleChip, BubbleLink, ChipGlyph, ChipLink, ChipPaint};

/// The skill index lookup: a skill's (or skill-backed command's) bare name to its `SKILL.md`.
pub type SkillFile = Rc<dyn Fn(&str) -> Option<String>>;
/// A thread note's colour, by its id (`useNoteColor`).
pub type NoteColorOf = Rc<dyn Fn(&str) -> Option<model::notes::NoteColor>>;

/// What the bubble's chips read from the app. Without it every chip is static and every note
/// wears the neutral dot.
pub struct ChipHooks {
    pub skill_file: SkillFile,
    pub note_color: NoteColorOf,
}

impl Clone for ChipHooks {
    fn clone(&self) -> Self {
        ChipHooks { skill_file: self.skill_file.clone(), note_color: self.note_color.clone() }
    }
}

/// `max-w-[40ch] truncate` on a pill's label.
const PILL_MAX: usize = 40;
/// React caps a link chip's label at about 48 columns.
const LINK_MAX: usize = 48;
/// The prefix some harnesses use when they publish a skill as a command.
const PROMOTED_SKILL_COMMAND_PREFIX: &str = "skill:";

/// A bubble's text with its chips laid out.
pub(super) struct Inline {
    pub text: String,
    pub spans: Vec<rune::Span>,
    pub links: Vec<BubbleLink>,
    pub chips: Vec<BubbleChip>,
}

/// `commandSkillName`: a command's skill, with the `skill:` prefix (any case) dropped.
pub(super) fn command_skill_name(command: &str) -> &str {
    let n = PROMOTED_SKILL_COMMAND_PREFIX.len();
    match command.get(..n) {
        Some(head) if head.eq_ignore_ascii_case(PROMOTED_SKILL_COMMAND_PREFIX) => &command[n..],
        _ => command,
    }
}

fn truncate(label: &str, max: usize) -> String {
    if label.chars().count() <= max {
        return label.to_owned();
    }
    let mut short: String = label.chars().take(max - 1).collect();
    short.push('…');
    short
}

/// `TERMUL_TOOL_ICONS`.
fn tool_glyph(id: &str) -> &'static rune::Icon {
    match id {
        "browser" => &i::GLOBE,
        "canvas" => &i::CANVAS,
        "comu" => &i::MONITOR,
        "automations" => &i::CALENDAR_CLOCK,
        _ => &i::BOT,
    }
}

/// `NOTE_HUE[color].dot`, the hue the note flash and the chip's dot share.
pub(super) fn note_hue(t: &Tokens, color: model::notes::NoteColor) -> Color {
    let c = &t.colors;
    match color {
        model::notes::NoteColor::Amber => c.project_yellow,
        model::notes::NoteColor::Violet => c.project_purple,
        model::notes::NoteColor::Blue => c.project_blue,
        model::notes::NoteColor::Emerald => c.project_green,
        model::notes::NoteColor::Neutral => c.muted_foreground,
    }
}

thread_local! {
    static DOTS: RefCell<HashMap<String, Pixels>> = RefCell::new(HashMap::new());
}

/// One pixel of `color`, which the chip rounds into its `size-1.5 rounded-full` dot.
/// The note colour dot as a circle in the pixels themselves, so it is round whether the
/// renderer rounds an inline image (unpainted chips) or not (a pill's image slot). The circle
/// takes 45% of the bitmap: a pill draws its image in the leading icon's slot, 95% of the
/// text size, so the dot lands at React's `size-1.5` (6 px at the bubble's 14 px).
fn dot(color: Color) -> Pixels {
    let hex = color.hex();
    DOTS.with(|dots| {
        dots.borrow_mut()
            .entry(hex.clone())
            .or_insert_with(|| {
                let byte = |at: usize| u8::from_str_radix(hex.get(at..at + 2).unwrap_or("ff"), 16).unwrap_or(255);
                let (r, g, b, a) = (byte(1), byte(3), byte(5), byte(7));
                const SIDE: usize = 20;
                const RADIUS: f32 = 4.5;
                let mid = SIDE as f32 / 2.0;
                let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
                for y in 0..SIDE {
                    for x in 0..SIDE {
                        // 4x supersampling inside each pixel for a round edge at 6 px.
                        let mut covered = 0;
                        for sy in 0..4 {
                            for sx in 0..4 {
                                let px = x as f32 + (sx as f32 + 0.5) / 4.0 - mid;
                                let py = y as f32 + (sy as f32 + 0.5) / 4.0 - mid;
                                if (px * px + py * py).sqrt() <= RADIUS {
                                    covered += 1;
                                }
                            }
                        }
                        let alpha = a as u32 * covered as u32 / 16;
                        rgba.extend_from_slice(&[r, g, b, alpha as u8]);
                    }
                }
                let pixels = Pixels::new();
                pixels.set(SIDE as u32, SIDE as u32, rgba);
                pixels
            })
            .clone()
    })
}

/// The `SKILL.md` a skill or command chip opens, if the chat knows it: a skill's path from the
/// composer wins over the index (`knownPath`).
fn skill_path(chips: Option<&ChipHooks>, name: &str, known: &str) -> Option<String> {
    if !known.is_empty() {
        return Some(known.to_owned());
    }
    chips.and_then(|c| (c.skill_file)(name)).filter(|p| !p.is_empty())
}

/// `OpenableChip`'s button: the file link, its tooltip and its name.
fn opens(skill: &str, path: String) -> ChipLink {
    ChipLink {
        url: format!("{FILE_SCHEME}{}", crate::composer::encode_query(&path)),
        help: format!("Open {skill} SKILL.md"),
        label: format!("Open skill {skill}"),
    }
}

/// Lays out a sent message's display text (`UserMessageText`).
pub(super) fn inline<S>(t: &Tokens, display: &str, hooks: &Hooks<S>) -> Inline {
    let c = &t.colors;
    let chips_hooks = hooks.chips.as_ref();
    let mut out = Inline { text: String::new(), spans: Vec::new(), links: Vec::new(), chips: Vec::new() };
    for part in parse_display(display).parts {
        let pill = match part {
            Part::Pill(pill) => pill,
            Part::Text(text) => {
                text_with_links(t, &text, hooks, &mut out);
                continue;
            }
        };
        let start = out.text.len();
        // (label, glyph, label ink, glyph ink, framed wash and ring, tooltip, link)
        let (label, glyph, ink, glyph_ink, paint, help, link) = match &pill {
            Pill::Skill { name, path } => {
                let link = skill_path(chips_hooks, name, path).map(|p| opens(name, p));
                // `title={onOpen ? undefined : name}`: only the static chip carries it.
                let help = link.is_none().then(|| name.clone());
                (name.clone(), ChipGlyph::Icon(&i::SPARKLES), c.primary, c.primary, None, help, link)
            }
            Pill::Command { name } => {
                let skill = command_skill_name(name);
                let link = skill_path(chips_hooks, skill, "").map(|p| opens(skill, p));
                let help = link.is_none().then(|| format!("/{name}"));
                (format!("/{name}"), ChipGlyph::Icon(&i::TERMINAL_SQUARE), c.muted_foreground, c.muted_foreground, None, help, link)
            }
            Pill::File { display, abs_path } => {
                let glyph = if abs_path.ends_with('/') { &i::FOLDER } else { &i::FILE };
                (display.clone(), ChipGlyph::Icon(glyph), c.muted_foreground, c.muted_foreground, None, Some(display.clone()), None)
            }
            Pill::Tool { id } => {
                let wire = crate::composer::wire::tool(id).map(|tool| tool.wire.to_owned());
                (pill.label(), ChipGlyph::Icon(tool_glyph(id)), c.foreground, c.muted_foreground, None, wire, None)
            }
            Pill::Canvas { label, ids } => {
                let paint = ChipPaint { bg: c.primary.alpha(0.10), ring: c.primary.alpha(0.35), ring_width: 1.0 };
                // `title`: `${label} (${count} canvas layers)`, singular without the count.
                let help = if ids.len() > 1 { format!("{label} ({} canvas layers)", ids.len()) } else { format!("{label} (canvas layer)") };
                (label.clone(), ChipGlyph::Icon(&i::LAYERS), c.primary, c.primary, Some(paint), Some(help), None)
            }
            Pill::Conversation { .. } => {
                let paint = ChipPaint { bg: c.primary.alpha(0.10), ring: c.primary.alpha(0.35), ring_width: 1.0 };
                let label = pill.label();
                (label.clone(), ChipGlyph::Icon(&i::MESSAGE_SQUARE), c.primary, c.primary, Some(paint), Some(label), None)
            }
            Pill::Note { title, note_id } => {
                let color = chips_hooks.and_then(|h| (h.note_color)(note_id)).unwrap_or(model::notes::NoteColor::Neutral);
                // `border-[0.5px] border-note-<color>/35 bg-foreground/[0.04]`, `${label} (note)`.
                let paint = ChipPaint { bg: c.foreground.alpha(0.04), ring: note_hue(t, color).alpha(0.35), ring_width: 0.5 };
                (title.clone(), ChipGlyph::Dot(dot(note_hue(t, color))), c.foreground, c.foreground, Some(paint), Some(format!("{title} (note)")), None)
            }
            // `SelectionContextChip` keeps its own card; the bubble shows its preview.
            Pill::Context { .. } => {
                out.text.push_str(&pill.label());
                out.spans.push(rune::Span::new(start, out.text.len()).bg(c.muted, 3.0).color(c.foreground).weight(500.0));
                continue;
            }
        };
        out.text.push_str(&truncate(&label, PILL_MAX));
        // The framed chips' wash and ring are the pill's (`rounded-md`); a bare chip keeps
        // its ink on the span alone.
        let span = rune::Span::new(start, out.text.len()).color(ink).weight(500.0);
        out.spans.push(span);
        out.chips.push(BubbleChip { range: start..out.text.len(), glyph, ink: glyph_ink, link, paint, help });
    }
    out
}

/// Plain text, its bare URLs as link chips.
fn text_with_links<S>(t: &Tokens, text: &str, hooks: &Hooks<S>, out: &mut Inline) {
    for segment in model::link_previews::split_links(text) {
        match segment {
            model::link_previews::LinkSegment::Text(text) => out.text.push_str(&text),
            model::link_previews::LinkSegment::Link(url) => {
                let chip = hooks.link_chips.as_ref().and_then(|chips| chips(&url, true));
                if let Some(LinkChipView { label, icon }) = chip {
                    let start = out.text.len();
                    out.text.push_str(&truncate(&label, LINK_MAX));
                    out.spans.push(rune::Span::new(start, out.text.len()).color(t.colors.primary).underline(t.colors.primary).weight(500.0));
                    out.links.push(BubbleLink { range: start..out.text.len(), url, icon });
                } else {
                    out.text.push_str(&url);
                }
            }
        }
    }
}
