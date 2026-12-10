//! `WorktreeCreationCard` (`components/chat/WorktreeCreationCard.tsx`): the progress row of a
//! `git worktree add`, drawn like a tool-call row (folder icon, title, the branch and percent at
//! the end, a chevron). Open by default; the detail lists the creation steps and the streamed
//! git log in a 160 px well. The New Worktree dialog and a chat launch into a new worktree both
//! show it.

use model::worktrees::{Card, Step};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons::named;

use crate::type_::{MICRO, mono, sans};

fn glyph(name: &str) -> &'static rune::Icon {
    named(name).expect("bundled icon")
}

/// One step row: its state icon (14 px), then the label and its detail.
fn step(t: &Tokens, key: String, label: &str, detail: Option<&str>, state: Step) -> El {
    let c = &t.colors;
    let mark = match state {
        Step::Active => crate::Spinner::new().size(14.0).decorative().build(c.muted_foreground, false),
        Step::Done => icon(glyph("Check"), 14.0).color(c.success),
        Step::Error => icon(glyph("XCircle"), 14.0).color(c.destructive),
        Step::Pending => row().size(14.0, 14.0).radius(7.0).border(1.0, c.muted_foreground.alpha(0.3)),
    };
    let ink = if state == Step::Pending { c.muted_foreground.alpha(0.6) } else { c.muted_foreground };
    let words = match detail {
        Some(d) => format!("{label} {d}"),
        None => label.to_owned(),
    };
    row()
        .key(key)
        .gap(8.0)
        .items_center()
        .child(mark)
        .min_w(0.0)
        // A long branch or path wraps inside the card rather than running past it.
        .child(text(words).font(sans(12.0, 400.0, 16.0)).color(ink).wrap_anywhere().shrink().min_w(0.0))
}

/// The card for `card` with its log `lines`; `open` shows the detail, `toggle` flips it.
pub fn card<S: 'static>(
    t: &'static Tokens,
    key: &str,
    card: &Card,
    lines: &[String],
    open: bool,
    toggle: impl Fn(&mut S) + 'static,
) -> El {
    let c = &t.colors;
    let font = sans(12.0, 400.0, 16.0);
    let title = if card.running {
        crate::shimmer_text(t, card.title.clone(), font, false).min_w(0.0)
    } else {
        text(card.title.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(if card.failed { c.destructive } else { c.foreground })
            .single_line()
            .truncate()
            .min_w(0.0)
    };
    let mut line = row()
        .grow(1.0)
        .min_w(0.0)
        .min_h(28.0)
        .gap(8.0)
        .items_center()
        .child(icon(glyph("FolderGit2"), 13.0).color(if card.failed { c.destructive } else { c.muted_foreground }))
        .child(row().grow(1.0).min_w(0.0).child(title));
    if !card.trailing.is_empty() {
        line = line.child(text(card.trailing.clone()).font(sans(MICRO, 400.0, 18.0)).color(c.muted_foreground));
    }
    // The whole row, chevron included, is the disclosure.
    let mut head = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(card.title.clone())
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_h(28.0)
        .gap(8.0)
        .px(4.0)
        .items_center()
        .child(line)
        .on_press(move |s: &mut S| toggle(s));
    if card.failed {
        head = head.child(icon(glyph("AlertCircle"), 12.0).color(c.destructive));
    }
    head = head.child(
        icon(glyph(if open { "ChevronDown" } else { "ChevronRight" }), 13.0)
            .color(c.muted_foreground)
            .a11y_hidden(),
    );
    let mut body = col().key(key.to_owned()).w_full().child(head);
    if !open {
        return body;
    }
    let mut detail = col()
        .key(format!("{key}-detail"))
        // Stretches to what the inset leaves: `w_full` plus the margin ran 16 pt past the column.
        .min_w(0.0)
        .ml(16.0)
        .gap(6.0)
        .px(8.0)
        .pt(6.0)
        .pb(8.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], c.border.alpha(0.5));
    for (n, (label, d, state)) in card.steps.iter().enumerate() {
        detail = detail.child(step(t, format!("{key}-step-{n}"), label, d.as_deref(), *state));
    }
    if let Some(error) = &card.error {
        detail = detail.child(text(error.clone()).key(format!("{key}-error")).role("alert").font(font).color(c.destructive).wrap().w_full());
    }
    if !lines.is_empty() {
        let log_font = mono(MICRO, 400.0, 19.5);
        let mut log = col().w_full();
        if card.dropped > 0 {
            let s = if card.dropped == 1 { "" } else { "s" };
            log = log.child(text(format!("\u{2026} {} earlier line{s}", card.dropped)).font(log_font).color(c.muted_foreground));
        }
        for line in lines {
            log = log.child(text(line.clone()).font(log_font).color(c.muted_foreground).wrap_anywhere().w_full());
        }
        detail = detail.child(
            col()
                .key(format!("{key}-log"))
                .w_full()
                .max_h(160.0)
                .radius(6.0)
                .fill(c.background.alpha(0.6))
                .px(8.0)
                .py(6.0)
                .scroll(rune::ScrollSpec { stick_bottom: card.running })
                .child(log),
        );
    }
    body = body.child(detail);
    body
}
