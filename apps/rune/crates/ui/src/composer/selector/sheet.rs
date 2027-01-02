//! The phone composer's model sheet: the desktop panel's zones at a finger's size, in a sheet
//! of one height. Behind "More options" it also lists the chat's mode, which the phone's
//! composer has no chip for, and ends with the context window.

use std::rc::Rc;

use model::compact::CompactPhase;
use model::settings::accounts::usage_tone;
use rune::{El, Tx, col, el, row, text};
use theme::Tokens;

use super::account::reading_ink;
use super::panel::zones;
use super::rows::{ROW_PX, divider};
use super::{SelectorHooks, SelectorSpec};
use crate::base::diff_stat_counts::tabular;
use crate::type_::TEXT_TOUCH;
use crate::{Button, ButtonSize, ButtonVariant};

/// The prefix of every key the sheet draws.
pub const KEY: &str = "model-sheet";
/// How tall the sheet is where the window has the room, its handle and title included.
pub const HEIGHT: f32 = 640.0;

/// The chat's context window at the end of the options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextUse {
    /// `displayedUsagePercent`, rounded.
    pub percent: u32,
    /// The Compact button, when the agent lists `/compact`.
    pub compact: Option<CompactView>,
    /// The share is from before a compaction.
    pub stale: bool,
}

/// The Context row's Compact button (`CompactControl` and `useCompactRequest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactView {
    pub phase: CompactPhase,
    /// A turn runs, or the chat is not connected.
    pub blocked: bool,
}

/// The sheet's body on a window `width` wide. `spec` is keyed [`KEY`]; `compact` sends `/compact`.
pub fn sheet_body<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    context: Option<ContextUse>,
    width: f32,
    hooks: &SelectorHooks<S>,
    compact: Rc<dyn Fn(&mut S, &mut Tx)>,
    layer: &mut Vec<El>,
) -> El {
    let foot = context.map(|context| context_row(t, context, compact));
    zones(t, spec, width, foot, hooks, layer).grow(1.0)
}

/// The context window: its share in words and as a bar, and Compact.
fn context_row<S: 'static>(t: &'static Tokens, context: ContextUse, on_compact: Rc<dyn Fn(&mut S, &mut Tx)>) -> El {
    let c = &t.colors;
    let ContextUse { percent, compact, stale } = context;
    let ink = if stale { c.muted_foreground } else { reading_ink(t, usage_tone(f64::from(percent))) };
    let share = if stale { format!("{percent}% before compacting") } else { format!("{percent}%") };
    let words = row()
        .gap(8.0)
        .child(text("Context").font(TEXT_TOUCH).color(c.foreground))
        .child(text(share.clone()).font(tabular(TEXT_TOUCH)).color(ink).wrap().min_w(0.0).shrink());
    let bar = row()
        .a11y_hidden()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(c.foreground.alpha(0.1))
        .clip_rounded(3.0)
        .child(el().h(6.0).w_frac(percent.min(100) as f32 / 100.0).radius(3.0).fill(ink));
    let failed = compact.is_some_and(|k| k.phase == CompactPhase::Failed);
    let failed = failed.then(|| text("Compact didn't finish").key(format!("{KEY}-compact-failed")).font(TEXT_TOUCH).color(c.destructive));
    let line = row()
        .key(format!("{KEY}-usage-context"))
        .label(format!("Context, {share}"))
        .w_full()
        .min_h(56.0)
        .px(ROW_PX)
        .gap(12.0)
        .items_center()
        .child(col().grow(1.0).min_w(0.0).gap(6.0).child(words).child(bar).children(failed))
        .children(compact.map(|k| compact_button(t, k, on_compact)));
    col().w_full().child(divider(t)).child(line)
}

/// "Compacting…" while the request is pending; off while a turn runs or the chat is not
/// connected.
fn compact_button<S: 'static>(t: &'static Tokens, compact: CompactView, on_compact: Rc<dyn Fn(&mut S, &mut Tx)>) -> El {
    let pending = compact.phase == CompactPhase::Pending;
    let off = pending || compact.blocked;
    let label = if pending { "Compacting…" } else { "Compact" };
    let button = Button::new(label).variant(ButtonVariant::Secondary).size(ButtonSize::Touch).disabled(off).build(t).key(format!("{KEY}-compact"));
    if off { button } else { button.on_press(move |s: &mut S, tx: &mut Tx| on_compact(s, tx)) }
}
