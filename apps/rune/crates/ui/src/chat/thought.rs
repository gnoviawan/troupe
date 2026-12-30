//! `ThoughtGroup` (`components/chat/ThoughtGroup.tsx`): a run of the agent's thoughts as one
//! disclosure, "Thinking…" with its shimmer while it streams at the turn's live tail, then
//! "Thought · N lines". It opens on its own while streaming and folds once something follows,
//! until the reader picks. Open, the thinking shows in a 200-point box that follows its own
//! end while streaming (`useThinkingAutoScroll`), with "Jump to latest thinking" once the
//! reader scrolls it up, and More/Less when it clips.
//!
//! `ThinkingStatus` (`components/chat/ThinkingStatus.tsx`): a status line that shimmers while
//! its state holds and swaps to the next line by lifting the old one out (8 points up, blurred)
//! as the new one rises in.

use rune::{El, ScrollSpec, TextStyle, Transition, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::Ctx;
use super::timeline::message_text;
use crate::markdown;

/// The collapsed box's `max-h-[200px]`.
pub const BOX_MAX_H: f32 = 200.0;
/// `--think-distance`.
const THINK_DISTANCE: f32 = 8.0;
/// `--think-blur`.
const THINK_BLUR: f32 = 2.0;

/// `thoughtTexts`: each thought's text, the empty ones dropped, a blank line between.
pub fn thought_texts<'m>(texts: impl IntoIterator<Item = &'m str>) -> String {
    texts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The non-blank lines the header counts.
pub fn line_count(text: &str) -> usize {
    text.split('\n').filter(|l| !l.trim().is_empty()).count()
}

/// `thoughtMarkdown`: outside fenced code, a line that is only bold (`**Title**`) becomes its
/// own paragraph and every other single newline a hard line break.
pub fn thought_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while !rest.is_empty() {
        // `(```[\s\S]*?```)`: a fence runs to the next three backticks, else it isn't one.
        let fence = rest.find("```").and_then(|start| rest[start + 3..].find("```").map(|end| (start, start + 3 + end + 3)));
        match fence {
            Some((start, end)) => {
                out.push_str(&breaks(&rest[..start]));
                out.push_str(&rest[start..end]);
                rest = &rest[end..];
            }
            None => {
                out.push_str(&breaks(rest));
                rest = "";
            }
        }
    }
    out
}

/// One non-fence part of `thoughtMarkdown`.
fn breaks(part: &str) -> String {
    let lines: Vec<&str> = part.split('\n').collect();
    let title = |line: &str| {
        let body = line.trim_end_matches([' ', '\t']);
        body.len() > 4
            && body.starts_with("**")
            && body.ends_with("**")
            && !body[2..body.len() - 2].contains(['*', '\n'])
    };
    let mut out = String::with_capacity(part.len() + 8);
    for (n, line) in lines.iter().enumerate() {
        out.push_str(line);
        let Some(next) = lines.get(n + 1) else { break };
        if line.is_empty() {
            out.push('\n');
        } else if title(next) {
            out.push_str("\n\n");
        } else if next.is_empty() && n + 2 < lines.len() {
            // `\n(?!\n)`: a blank line follows, so this newline stays a paragraph break.
            out.push('\n');
        } else {
            out.push_str("  \n");
        }
    }
    out
}

/// `ThinkingStatus`: `line` in `font`, shimmering while `shimmer`, else in `settled` ink. A new
/// line keys a new element, so the old one leaves up and blurred while this one rises in.
pub fn thinking_status(t: &Tokens, line: &str, shimmer: bool, font: TextStyle, settled: rune::Color) -> El {
    let label = if shimmer {
        crate::shimmer_text(t, line.to_owned(), font, false)
    } else {
        text(line.to_owned()).font(font).color(settled).single_line()
    };
    // Reduced motion keeps the swap to a plain cross-fade: no travel, no blur.
    let swap = if crate::base::shimmer_text::reduced_motion() {
        Transition::opacity()
    } else {
        Transition::asymmetric(
            Transition::offset(0.0, THINK_DISTANCE).combined(Transition::blur(THINK_BLUR)),
            Transition::offset(0.0, -THINK_DISTANCE).combined(Transition::blur(THINK_BLUR)),
        )
    };
    el().min_w(0.0).child(label.key(format!("think/{line}")).transition(swap))
}

/// The run's key in the reader: its first thought's id.
pub fn key_of(first_id: &str) -> String {
    format!("thought-{first_id}")
}

/// `ThoughtGroup` for the thoughts at `run` (indexes into the session's messages).
pub(super) fn group<S: 'static>(ctx: &Ctx<S>, s: &S, run: &[usize], live_tail: bool) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let messages = ctx.messages(s);
    let thoughts: Vec<_> = run.iter().filter_map(|&n| messages.get(n)).collect();
    let Some(first) = thoughts.first() else { return el() };
    let key = key_of(&first.id);
    let streaming = live_tail && thoughts.iter().any(|m| m.streaming);
    let texts: Vec<String> = thoughts.iter().map(|m| message_text(m)).collect();
    let words = thought_texts(texts.iter().map(String::as_str));
    let lines = line_count(&words);
    let reader = (ctx.lenses.reader)(s);
    let open = reader.is_thought_open(&key, streaming);
    let expanded = open && reader.is_thought_expanded(&key);
    let overflows = reader.thought_overflows(&key);

    let ink = c.muted_foreground;
    let (height, font, strong) = super::rows::line_size(ctx.phone);
    let status = if streaming { "Thinking…" } else { "Thought" };
    let mut marker = row()
        .min_w(0.0)
        .grow(1.0)
        .gap(6.0)
        .items_center()
        .child(icon(&i::BRAIN, 13.0).color(ink).a11y_hidden())
        .child(thinking_status(t, status, streaming, strong, ink));
    let count = (lines > 0).then(|| format!(" · {lines} line{}", if lines == 1 { "" } else { "s" }));
    if let Some(count) = &count {
        marker = marker.child(text(count.clone()).font(crate::base::diff_stat_counts::tabular(font)).color(ink).single_line());
    }
    let label = format!("{status}{}", count.unwrap_or_default());
    let lenses = ctx.lenses;
    let toggled = key.clone();
    let trigger = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(label)
        .w_full()
        .min_h(height)
        .gap(4.0)
        .items_center()
        .focusable(true)
        .child(marker)
        // A down chevron, not a rotated right one: a rotated icon stops the CPU canvas (pin).
        .child(icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 13.0).color(ink).a11y_hidden())
        .on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_thought(&toggled, streaming));
    let mut frame = col().key(key.clone()).w_full().min_w(0.0).pt(if ctx.phone { 0.0 } else { 8.0 }).child(trigger);
    if !open {
        return frame;
    }

    let measured = key.clone();
    let body = col()
        .key(format!("{key}-text"))
        .w_full()
        .min_w(0.0)
        .child(markdown::thought_prose(t, &format!("md-{key}"), &thought_markdown(&words), streaming, &ctx.hooks, ctx.phone))
        .on_layout_tx(move |s: &mut S, rect, tx| {
            if !(lenses.reader_mut)(s).measure_thought(&measured, rect[3]) {
                tx.live_only();
            }
        });
    let scroll_key = format!("{key}-scroll");
    let watched = key.clone();
    let mut scroller = col()
        .key(scroll_key.clone())
        .w_full()
        .min_w(0.0)
        .scroll(ScrollSpec { stick_bottom: streaming && !expanded })
        .on_at_bottom_if(move |s: &mut S, at_end| (lenses.reader_mut)(s).set_thought_at_end(&watched, at_end))
        .child(body);
    if !expanded {
        scroller = scroller.max_h(BOX_MAX_H);
    }
    let mut boxed = el().w_full().min_w(0.0).child(scroller.thin_bar(t));
    if streaming && !expanded && overflows && reader.is_thought_away(&key) {
        boxed = boxed.child(jump_button::<S>(t, &key, scroll_key));
    }
    let mut content = col().w_full().min_w(0.0).mt(if ctx.phone { 0.0 } else { 6.0 }).pb(8.0).pl(12.0).child(boxed);
    if expanded || overflows {
        let flipped = key.clone();
        let (glyph, word, name) = if expanded {
            (&i::MINIMIZE2, "Less", "Collapse thinking")
        } else {
            (&i::MAXIMIZE2, "More", "Expand all thinking")
        };
        content = content.child(
            row()
                .key(format!("{key}-more"))
                .role("button")
                .label(name)
                .mt(4.0)
                .px(4.0)
                .min_h(height.max(40.0))
                .gap(4.0)
                .items_center()
                .self_start()
                .focusable(true)
                .child(icon(glyph, 12.0).color(ink).a11y_hidden())
                .child(text(word).font(font).color(ink))
                .on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_thought_expanded(&flipped)),
        );
    }
    frame = frame.child(content);
    frame
}

/// "Jump to latest thinking": a round arrow over the box's bottom right.
fn jump_button<S: 'static>(t: &Tokens, key: &str, target: String) -> El {
    let c = &t.colors;
    // `rounded-full border border-border bg-background text-muted-foreground hover:text-foreground`.
    crate::Button::icon_only(&i::ARROW_DOWN, "Jump to latest thinking", crate::ButtonSize::IconLg)
        .variant(crate::ButtonVariant::Outline)
        .round()
        .fill(c.background)
        .rest_ink(c.muted_foreground)
        .glyph(13.0)
        .build(t)
        .border(1.0, c.border)
        .key(format!("{key}-jump"))
        .on_press(move |_s: &mut S, tx: &mut rune::Tx| tx.scroll_to_bottom(target.clone()))
        .pin(None, None, Some(6.0), Some(6.0))
}

#[cfg(test)]
#[path = "thought_tests.rs"]
mod tests;
