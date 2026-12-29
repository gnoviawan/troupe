//! What is in a request: the command, who gets it, the words that would go out. When this card
//! can't show a part it says so, and where the part is. It never counts or guesses.

use model::crew_request_words::{Missing, Verb, Words};
use model::crew_requests::ApprovalRequest;
use rune::{col, row, text, El, Span};
use theme::Tokens;
use ui::type_::{sans, MONO_SM, MONO_TOUCH};
use ui::{Button, ButtonSize, ButtonVariant};

use super::talk::flush;
use crate::State;

#[path = "approval_marks.rs"]
mod marks;

/// The space at the sides of what goes out, on its ground.
const TILE_SIDE: f32 = 12.0;
/// The most of a line that "To" and "Goes along (4)" take. A longer one is cut.
const LABELS: f32 = 112.0;

/// How much a folded card shows before "Show more".
struct Fold {
    lines: usize,
    /// Letters on a line, a high guess: a text it takes to be long is surely longer than the fold.
    letters: usize,
    facts: usize,
    fact: usize,
}

const PHONE: Fold = Fold {
    lines: 8,
    letters: 48,
    facts: 6,
    fact: 120,
};
const DESKTOP: Fold = Fold {
    lines: 12,
    letters: 105,
    facts: 10,
    fact: 400,
};

impl Fold {
    fn is_long(&self, words: &str) -> bool {
        let lines: usize = words
            .split('\n')
            .map(|line| line.chars().count().div_ceil(self.letters).max(1))
            .sum();
        lines > self.lines + 1
    }
}

/// The words as they are, or their first lines with the last one fading out.
fn folded(words: El, line: f32, lines: usize, fold: bool) -> El {
    if !fold {
        return words;
    }
    let lines = lines as f32;
    col()
        .w_full()
        .max_h(line * lines)
        .clip_soft(0.0)
        .mask_fade_y(0.0, 1.0 / lines)
        .child(words)
}

/// What goes out stands on a ground of its own, apart from what the card says about it.
fn tile(t: &Tokens, words: El) -> El {
    col()
        .w_full()
        .px(TILE_SIDE)
        .py(10.0)
        .radius(8.0)
        .fill(t.colors.muted)
        .child(words)
}

/// The contents, or None when the title says everything. `away` is a card outside the member's
/// own chat, where the chat can show more.
pub(super) fn view(
    s: &State,
    t: &'static Tokens,
    r: &ApprovalRequest,
    words: &Words,
    phone: bool,
    away: bool,
) -> Option<El> {
    let c = &t.colors;
    let id = r.request_id.clone();
    let fold = if phone { PHONE } else { DESKTOP };
    let open = s.crew_ui.approval.preview_open.contains(&id);
    let mut long = false;
    let mut goes_on = false;
    let mut parts: Vec<El> = Vec::new();

    if let Some(command) = &words.command {
        let cut = fold.is_long(command);
        long |= cut;
        let font = if phone { MONO_TOUCH } else { MONO_SM };
        let line = text(command.clone())
            .font(font)
            .color(c.foreground)
            .wrap_anywhere()
            .w_full()
            .key(format!("crew-approval-command-{id}"));
        let line = folded(
            line,
            if phone { 24.0 } else { 20.0 },
            fold.lines,
            cut && !open,
        );
        parts.push(tile(t, line));
    }
    if !words.facts.is_empty() {
        long |= words.facts.len() > fold.facts
            || words
                .facts
                .iter()
                .any(|(_, value)| value.chars().count() > fold.fact);
        let shown = if open { words.facts.len() } else { fold.facts };
        let size = if phone { 15.0 } else { 14.0 };
        let font = sans(size, 400.0, 22.0);
        // Of all of them, so that "Show all" moves none.
        let widths = words.facts.iter().map(|(label, _)| rune::text::measure(label, &[], font, None).0.ceil());
        let labels = widths.fold(0.0, f32::max).min(LABELS);
        let facts = words.facts.iter().take(shown).enumerate().map(|(at, (label, value))| {
            let value = match value.char_indices().nth(fold.fact) {
                Some((at, _)) if !open => format!("{}…", &value[..at]),
                _ => value.clone(),
            };
            let name = text(label.clone())
                .key(format!("crew-approval-fact-{id}-{at}"))
                .font(font)
                .color(c.muted_foreground);
            let value = text(value)
                .font(font)
                .color(c.foreground)
                .wrap_anywhere()
                .min_w(0.0);
            // An address next to its label breaks inside a word on a phone.
            if phone {
                return col().w_full().child(name.wrap()).child(value.w_full());
            }
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(name.single_line().help(label.clone()).w(labels).shrink_by(0.0))
                .child(value.grow(1.0))
        });
        parts.push(
            col()
                .key(format!("crew-approval-facts-{id}"))
                .w_full()
                .gap(if phone { 8.0 } else { 4.0 })
                .children(facts),
        );
    }
    if let Some(said) = &words.text {
        let cut = fold.is_long(said);
        long |= cut;
        let line = if phone { 24.0 } else { 22.0 };
        let font = if phone {
            sans(15.0, 400.0, line)
        } else {
            sans(14.0, 400.0, line)
        };
        let changed = s.crew_ui.approvals.changed(&id);
        let mut drawn = text(said.clone())
            .font(font)
            .color(c.secondary_foreground)
            .wrap_anywhere()
            .selectable(true)
            .w_full()
            .key(format!("crew-approval-preview-{id}"));
        if let Some(changed) = changed {
            drawn = marks::marked(t, drawn, said, changed);
            let width = s.crew_ui.approval.text_width.get(&id).copied();
            goes_on = cut && !open && marks::go_on_below(said, changed, font, width, fold.lines);
        }
        let letter = tile(t, folded(drawn, line, fold.lines, cut && !open))
            .key(format!("crew-approval-letter-{id}"));
        parts.push(match changed {
            Some(changed) => col()
                .w_full()
                .gap(6.0)
                .child(marks::lines(t, r, changed, phone))
                .child(measured(letter, id.clone())),
            None => letter,
        });
    }
    if long {
        let id = id.clone();
        let label = match (open, goes_on) {
            (true, _) => "Show less",
            (false, true) => "Show more · new words",
            (false, false) => "Show more",
        };
        let more = Button::new(label)
            .variant(ButtonVariant::Ghost)
            .size(if phone {
                ButtonSize::Touch
            } else {
                ButtonSize::Xs
            })
            .build(t)
            .key(format!("crew-approval-more-{id}"))
            .on_press(move |s: &mut State| {
                let open = &mut s.crew_ui.approval.preview_open;
                if !open.remove(&id) {
                    open.insert(id.clone());
                }
            });
        parts.push(row().child(flush(more, phone)));
    }
    if let Some(said) = missing(s, r, words, away) {
        let font = if phone {
            sans(15.0, 400.0, 22.0)
        } else {
            sans(14.0, 400.0, 20.0)
        };
        let leads = said.find(". ").filter(|_| away && words.missing.in_part());
        // The link stays in one piece: its last word alone on a line says nothing.
        let drawn = match leads {
            Some(at) => format!("{}{}", &said[..at + 2], said[at + 2..].replace(' ', "\u{a0}")),
            None => said.clone(),
        };
        let end = drawn.len();
        let note = text(drawn)
            .font(font)
            .color(c.muted_foreground)
            .wrap()
            .min_w(0.0)
            .shrink()
            .key(format!("crew-approval-missing-{id}"));
        parts.push(match leads {
            Some(at) => read_on(s, t, r, note, said, at + 2..end, phone),
            None => note,
        });
    }
    (!parts.is_empty()).then(|| col().w_full().gap(10.0).items_start().children(parts))
}

/// `letter`, which tells how wide its words are, so that the card knows which of them are folded away.
fn measured(letter: El, id: String) -> El {
    letter.on_layout_tx(move |s: &mut State, [_, _, width, _], tx| {
        let width = width - 2.0 * TILE_SIDE;
        let known = s.crew_ui.approval.text_width.insert(id.clone(), width);
        if known.is_some_and(|known| (known - width).abs() < 0.5) {
            tx.live_only();
        }
    })
}

/// The line that says what is left out, all of it one press that opens the chat. The words at
/// `link` say what the press does.
fn read_on(
    s: &State,
    t: &'static Tokens,
    r: &ApprovalRequest,
    note: El,
    said: String,
    link: std::ops::Range<usize>,
    phone: bool,
) -> El {
    let c = &t.colors;
    let link = Span::new(link.start, link.end)
        .color(c.foreground)
        .underline(c.muted_foreground);
    row()
        .key(format!("crew-approval-open-{}", r.request_id))
        .min_w(0.0)
        .min_h(if phone { 44.0 } else { 20.0 })
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .role("button")
        .label(said)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .on_press(opens(s, r))
        .child(note.spans(vec![link]))
}

/// What the card leaves out, in one line, and what to do about it.
fn missing(s: &State, r: &ApprovalRequest, words: &Words, away: bool) -> Option<String> {
    let command = r.is_command();
    let message = r.verb() == Verb::Send;
    let doubt = || {
        let name = s.crew_approval_name(r);
        if !r.offer(false).answerable() {
            return format!("If you aren't sure, ask {name}.");
        }
        let no = r.verb().no();
        format!("If you aren't sure, press \"{no}\" and ask {name}.")
    };
    Some(match (words.missing, away) {
        (Missing::Nothing, _) => return None,
        (Missing::All, true) if command => {
            "Troupe can't show the command here. Open the chat to read it first.".to_owned()
        }
        (Missing::All, true) => {
            "Troupe can't show the content here. Open the chat to read it first.".to_owned()
        }
        (Missing::All, false) if command => format!("Troupe can't show the command. {}", doubt()),
        (Missing::All, false) => format!("Troupe can't show what's in it. {}", doubt()),
        (Missing::Rest, true) if command => {
            "This is only part of the command. Read all of it".to_owned()
        }
        (Missing::Rest | Missing::More(_), true) if message && words.facts.is_empty() => {
            "This is only the text. See the rest, such as who gets it".to_owned()
        }
        (Missing::Rest, true) => "This is not all of it. See the rest".to_owned(),
        (Missing::Maybe, true) => {
            "This may not be all of it. See the rest".to_owned()
        }
        (Missing::More(1), true) => {
            "One more thing is not shown here. See it".to_owned()
        }
        (Missing::More(others), true) => {
            format!("{others} more things are not shown here. See them")
        }
        (Missing::Rest | Missing::More(_), false) if message && words.facts.is_empty() => {
            format!(
                "This is only the text. Troupe can't show the rest, such as who gets it. {}",
                doubt()
            )
        }
        (Missing::Rest, false) => format!(
            "This is not all of it, and Troupe can't show the rest. {}",
            doubt()
        ),
        (Missing::Maybe, false) => {
            format!(
                "This may not be all of it, and Troupe can't tell. {}",
                doubt()
            )
        }
        (Missing::More(1), false) => {
            format!(
                "There is one more thing that Troupe can't show. {}",
                doubt()
            )
        }
        (Missing::More(others), false) => {
            format!(
                "There are {others} more things that Troupe can't show. {}",
                doubt()
            )
        }
    })
}

/// Opens the chat that holds the call: what the teammate did for a group, their own chat, or by
/// itself the own chat of somebody who left.
fn opens(s: &State, r: &ApprovalRequest) -> impl Fn(&mut State) + use<> {
    let read = s.crew.only_to_read(&r.session_id);
    let member = s.crew_approval_member(r).map(|m| m.id.clone());
    let chat = r.session_id.clone();
    move |s: &mut State| match &member {
        Some(member) if !read => s.open_member_here(member),
        _ => s.open_work(&chat, None),
    }
}

/// "Open chat", for a card that has nothing to show.
pub(super) fn open_chat(
    s: &State,
    t: &'static Tokens,
    r: &ApprovalRequest,
    phone: bool,
) -> El {
    Button::new("Open chat")
        .variant(ButtonVariant::Secondary)
        .size(if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Default
        })
        .build(t)
        .key(format!("crew-approval-open-{}", r.request_id))
        .on_press(opens(s, r))
}
