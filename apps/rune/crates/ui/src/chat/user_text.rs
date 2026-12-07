//! A sent message's text in its bubble (`UserMessageText`): composer tokens as their chips and
//! bare URLs as link chips. Each pill wears its own chip: `SkillChip` (Sparkles, primary),
//! `CommandChip` (`/name`, TerminalSquare, muted), `FileChip` (File or Folder, muted),
//! `ToolChip` (the tool's glyph), `ConversationChip` (MessageSquare on a primary tint),
//! `NoteChip` (on a quiet tint) and `SelectionContextChip` ("Context N" and its preview). A
//! skill or command chip that names a known skill opens its `SKILL.md`
//! (`SkillChipLink`, `CommandChipLink`).

use rune::{Color, Span};
use theme::Tokens;
use theme::icons as i;

use crate::composer::Pill;
use crate::markdown::{Hooks, LinkChipView, file_link};
use crate::{BubbleChip, BubbleLink};

/// `PROMOTED_SKILL_COMMAND_PREFIX`: some harnesses publish a skill as `skill:name`.
const PROMOTED_SKILL_COMMAND_PREFIX: &str = "skill:";

/// `commandSkillName`: a command's skill name, past a `skill:` prefix.
pub fn command_skill_name(command: &str) -> &str {
    let prefix = PROMOTED_SKILL_COMMAND_PREFIX.len();
    if command.len() >= prefix && command.is_char_boundary(prefix) && command[..prefix].eq_ignore_ascii_case(PROMOTED_SKILL_COMMAND_PREFIX) {
        &command[prefix..]
    } else {
        command
    }
}

/// React caps the chip label at about 48 columns; keep the same compact bubble.
fn chip_label(label: &str) -> String {
    const MAX: usize = 48;
    if label.chars().count() <= MAX {
        return label.to_owned();
    }
    let mut short: String = label.chars().take(MAX - 1).collect();
    short.push('…');
    short
}

/// What one pill draws: its label, ink, tint, glyph and glyph ink.
struct Look {
    label: String,
    ink: Color,
    tint: Option<Color>,
    glyph: &'static rune::Icon,
    glyph_ink: Color,
}

fn look(t: &Tokens, pill: &Pill, contexts: &mut usize) -> Look {
    let c = &t.colors;
    match pill {
        Pill::Skill { name, .. } => Look { label: name.clone(), ink: c.primary, tint: None, glyph: &i::SPARKLES, glyph_ink: c.primary },
        Pill::Command { name } => {
            Look { label: format!("/{name}"), ink: c.muted_foreground, tint: None, glyph: &i::TERMINAL_SQUARE, glyph_ink: c.muted_foreground }
        }
        Pill::File { display, abs_path } => Look {
            label: display.clone(),
            ink: c.muted_foreground,
            tint: None,
            glyph: if abs_path.ends_with('/') || display.ends_with('/') { &i::FOLDER } else { &i::FILE },
            glyph_ink: c.muted_foreground,
        },
        Pill::Tool { id } => Look {
            label: pill.label(),
            ink: c.foreground,
            tint: None,
            glyph: crate::composer::view::tool_icon(id),
            glyph_ink: c.muted_foreground,
        },
        Pill::Conversation { .. } => {
            Look { label: pill.label(), ink: c.primary, tint: Some(c.primary.alpha(0.1)), glyph: &i::MESSAGE_SQUARE, glyph_ink: c.primary }
        }
        Pill::Note { .. } => {
            Look { label: pill.label(), ink: c.foreground, tint: Some(c.foreground.alpha(0.04)), glyph: &i::NOTE, glyph_ink: c.muted_foreground }
        }
        Pill::Context { .. } => {
            *contexts += 1;
            Look {
                label: format!("Context {} {}", contexts, pill.label()),
                ink: c.foreground,
                tint: Some(c.muted),
                glyph: &i::BLOCK_QUOTE,
                glyph_ink: c.muted_foreground,
            }
        }
    }
}

/// The skill a pressable chip opens, through the chat's skill index.
fn opens<S>(pill: &Pill, hooks: &Hooks<S>) -> Option<String> {
    let index = hooks.skill_paths.as_ref()?;
    match pill {
        Pill::Skill { name, .. } => index(name, false),
        Pill::Command { name } => index(name, true),
        _ => None,
    }
    .map(|path| file_link(&path))
}

/// The bubble's text with its chips' spans, glyphs and link chips.
pub(super) struct Inline {
    pub text: String,
    pub spans: Vec<Span>,
    pub links: Vec<BubbleLink>,
    pub chips: Vec<BubbleChip>,
}

/// A sent message's composer tokens and bare URLs as their chips (`UserMessageText`).
pub(super) fn user_inline<S>(t: &Tokens, display: &str, hooks: &Hooks<S>) -> Inline {
    let mut out = Inline { text: String::new(), spans: Vec::new(), links: Vec::new(), chips: Vec::new() };
    let mut contexts = 0;
    for part in crate::composer::parse_display(display).parts {
        match part {
            crate::composer::Part::Pill(pill) => {
                let look = look(t, &pill, &mut contexts);
                let start = out.text.len();
                out.text.push_str(&chip_label(&look.label));
                let range = start..out.text.len();
                let mut span = Span::new(range.start, range.end).color(look.ink).weight(500.0);
                if let Some(tint) = look.tint {
                    span = span.bg(tint, 6.0);
                }
                out.spans.push(span);
                out.chips.push(BubbleChip { range, glyph: look.glyph, ink: look.glyph_ink, open: opens(&pill, hooks) });
            }
            crate::composer::Part::Text(text) => {
                for segment in model::link_previews::split_links(&text) {
                    match segment {
                        model::link_previews::LinkSegment::Text(text) => out.text.push_str(&text),
                        model::link_previews::LinkSegment::Link(url) => {
                            let chip = hooks.link_chips.as_ref().and_then(|chips| chips(&url, true));
                            if let Some(LinkChipView { label, icon }) = chip {
                                let label = chip_label(&label);
                                let start = out.text.len();
                                out.text.push_str(&label);
                                out.spans.push(Span::new(start, out.text.len()).color(t.colors.primary).underline(t.colors.primary).weight(500.0));
                                out.links.push(BubbleLink { range: start..out.text.len(), url, icon });
                            } else {
                                out.text.push_str(&url);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "user_text_tests.rs"]
mod tests;
