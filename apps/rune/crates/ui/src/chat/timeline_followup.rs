//! Work OpenCode did outside a turn gets a group of its own, below a quiet divider, so the
//! reply before it stays visible.

use model::acp::types::Object;
use rune::{El, col, el, row, text};
use theme::Tokens;

use super::{Grouper, Item, Row, RowKind, num};
use crate::type_::{TEXT_TOUCH, TEXT_XS};

const KEY: &str = "followup:";
const LABEL: &str = "Follow-up";

impl Grouper<'_> {
    /// Whether `turn` holds work of the agent. Without any, what follows joins the turn.
    pub(super) fn has_work(&self, turn: &[Item]) -> bool {
        turn.iter().any(|item| !matches!(item, Item::Tool(i) if model::acp::tool_extras::is_trace(&self.tools[*i])))
    }
}

pub(super) fn divider(id: &str, tool: usize) -> Row {
    Row { key: format!("{KEY}{id}"), kind: RowKind::Trace(tool) }
}

pub(in crate::chat) fn is_row(key: &str) -> bool {
    key.starts_with(KEY)
}

/// When the follow-up group that comes next began.
pub(super) fn started(out: &[Row], tools: &[Object]) -> Option<f64> {
    let last = out.iter().rev().find(|r| is_row(&r.key) || !matches!(r.kind, RowKind::Trace(_)))?;
    match last.kind {
        RowKind::Trace(i) if is_row(&last.key) => num(tools.get(i)?, "timestamp").filter(|&t| t > 0.0),
        _ => None,
    }
}

pub(in crate::chat) fn view(t: &Tokens, phone: bool, key: &str) -> El {
    let c = &t.colors;
    let small = if phone { TEXT_TOUCH } else { TEXT_XS };
    let rule = || el().h(1.0).grow(1.0).fill(c.border).a11y_hidden();
    col().w_full().py(4.0).child(
        row()
            .key(format!("{key}-divider"))
            .role("status")
            .label(LABEL)
            .w_full()
            .min_h(28.0)
            .gap(12.0)
            .items_center()
            .child(rule())
            .child(text(LABEL).font(small).color(c.muted_foreground).single_line())
            .child(rule()),
    )
}

#[cfg(test)]
#[path = "timeline_followup_tests.rs"]
mod tests;
