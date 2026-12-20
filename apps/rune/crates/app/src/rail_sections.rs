//! Folding rail sections (`useRailSectionFold`, `RailSectionHeader` with `fold`): the Groups,
//! Projects and Quick chats headers fold their whole list. The fold is kept in the shared
//! sidebar layout's `sections` under the section's id (`SetCollapsed` on a section), and on
//! this device until the record is read. The collapsed rail shows every section (its headers
//! are dividers), and while the filter is open every section shows its matches and a press
//! saves nothing. A folded header keeps its row count, the live-work spinner and the needs-you
//! pill, so folding never hides an agent waiting on the user.

use model::chat_activity::LiveState;
use model::projects::Project;
use model::sidebar_layout::Op;
use model::sidebar_layout::ops::FoldTarget;
use rune::{El, KeyEvent, Tx, el, row, text};
use theme::Tokens;
use ui::shell;
use ui::type_::sans;

use crate::State;
use crate::rail_keys::{RowKey, row_key};
use crate::rail_live::RailIndex;

/// The section ids, also their keys in the shared layout's `sections`.
pub(crate) const GROUPS: &str = "groups";
pub(crate) const PROJECTS: &str = "projects";
pub(crate) const QUICK_CHATS: &str = "quick-chats";

impl State {
    /// Whether the user folded the section: the shared layout's fold, else this device's.
    pub(crate) fn rail_section_folded(&self, id: &str) -> bool {
        let shared = self.session.sidebar.shown().and_then(|l| l.sections.get(id)).and_then(|e| e.collapsed);
        shared.unwrap_or_else(|| self.rail.folded_sections.contains(id))
    }

    /// Whether the section's list shows: not folded, or held open by the collapsed rail or the
    /// open filter.
    pub(crate) fn rail_section_open(&self, id: &str, collapsed: bool) -> bool {
        collapsed || self.rail.filter.is_some() || !self.rail_section_folded(id)
    }

    /// Fold (`false`) or unfold (`true`) a section (`setRailSectionFolded`). Nothing while the
    /// filter holds it open: the fold would show only once the filter clears.
    pub(crate) fn set_rail_section_open(&mut self, id: &str, open: bool) {
        if self.rail.filter.is_some() {
            return;
        }
        log::info!("[rail] {} section {id}", if open { "expand" } else { "collapse" });
        let shared = self.sidebar_apply(Op::SetCollapsed { target: FoldTarget::Section, id: id.to_owned(), collapsed: !open });
        // Kept here too, so a record that never set the fold keeps this device's choice.
        if open {
            self.rail.folded_sections.remove(id);
        } else {
            self.rail.folded_sections.insert(id.to_owned());
        }
        if !shared {
            log::info!("[rail] section {id} fold kept on this device (no shared layout)");
        }
    }
}

/// What a folded section still shows of its rows (`RailSectionMarks`).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    /// Any row works now.
    pub activity: bool,
    /// Every needs-you request of the rows.
    pub attention: usize,
    /// What the pill opens: the project and its first needs-you chat, or a chat of no project.
    pub first: Option<(Option<String>, Option<String>)>,
}

/// `projectsSectionMarks`: the projects' statuses summed, the first with a request to open.
pub(crate) fn project_marks(ix: &RailIndex, projects: &[&Project]) -> Marks {
    let mut marks = Marks::default();
    for project in projects {
        let status = ix.project_status(&project.id);
        marks.activity |= status.activity;
        if status.attention > 0 {
            marks.attention += status.attention;
            if marks.first.is_none() {
                marks.first = Some((Some(project.id.clone()), status.first.clone()));
            }
        }
    }
    marks
}

/// A chat section's marks (`ChatsSectionMarks`): a working chat, and the chats waiting. Read
/// apart, as React reads them: a chat waiting on a permission is mid-turn too, so it shows the
/// spinner as well as its request.
pub(crate) fn chat_marks<'a>(ix: &RailIndex, ids: impl IntoIterator<Item = &'a str>) -> Marks {
    let mut marks = Marks::default();
    for id in ids {
        if ix.live_state(id) == LiveState::NeedsYou {
            marks.attention += 1;
            if marks.first.is_none() {
                marks.first = Some((None, Some(id.to_owned())));
            }
        }
        marks.activity |= ix.chat_busy(id);
    }
    marks
}

/// A folded header's marks after its title (`RailSectionMarks`): the row count, the spinner,
/// then the needs-you pill. The title never shrinks: on a narrow header the marks give way, each
/// whole, the count and the spinner first, then the pill. Each group sits in a one-line box that
/// wraps and clips its second line, after a 0 px spacer, so a mark that does not fit drops out
/// instead of showing cut; the count and spinner box's 999 shrink empties it before the pill's
/// box shrinks.
fn marks_view(t: &'static Tokens, id: &str, count: usize, marks: Marks) -> Vec<El> {
    let mut out = Vec::new();
    if count > 0 || marks.activity {
        let mut soft = row()
            .key(format!("rail-section-soft-marks-{id}"))
            .h(20.0)
            .min_w(0.0)
            .shrink_by(999.0)
            .flex_wrap()
            .items_center()
            .clip_y()
            .child(el().w(0.0).h(20.0));
        if count > 0 {
            soft = soft.child(
                row().h(20.0).items_center().child(
                    text(count.to_string())
                        .key(format!("rail-section-count-{id}"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .single_line(),
                ),
            );
        }
        if marks.activity {
            let pad = if count > 0 { 6.0 } else { 0.0 };
            soft = soft.child(row().h(20.0).pl(pad).items_center().child(shell::running_mark(t, "Section activity", "Activity")));
        }
        out.push(soft);
    }
    if let Some(pill) = shell::needs_you_pill(t, marks.attention) {
        let first = marks.first;
        let pill = pill.key(format!("rail-section-needs-you-{id}")).on_press(move |s: &mut State| match &first {
            Some((Some(project), chat)) => s.open_needs_you(project, chat.as_deref()),
            Some((None, Some(chat))) => s.open_chat(chat),
            _ => {}
        });
        // 2 px above and below the 20 px line keep the pill's focus ring inside the clip; the
        // 4 px gap puts a wrapped pill wholly below it.
        out.push(
            row()
                .key(format!("rail-section-marks-{id}"))
                .my(-2.0)
                .h(24.0)
                .py(2.0)
                .min_w(0.0)
                .shrink()
                .gap(4.0)
                .flex_wrap()
                .items_center()
                .clip_y()
                .child(el().w(0.0).h(20.0))
                .child(pill),
        );
    }
    out
}

/// A folding section's header on the expanded rail: the title as a disclosure button (press,
/// Enter or Space toggles; Left folds and Right unfolds, as on a rail row), then, folded, the
/// row count and `marks`; `action` stays on the right and is not part of the toggle. Like a
/// row's own controls the toggle is a Tab stop, not one of the rows Up and Down move through.
pub(crate) fn header(
    t: &'static Tokens,
    id: &'static str,
    title: &str,
    open: bool,
    count: usize,
    marks: impl FnOnce() -> Marks,
    action: Option<El>,
) -> El {
    let toggle = shell::section_toggle(t, &format!("rail-section-toggle-{id}"), title, open)
        .on_key(move |s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            let unfold = match row_key(key) {
                Some(RowKey::Fold) => false,
                Some(RowKey::Unfold) => true,
                _ => return false,
            };
            if unfold != open {
                s.set_rail_section_open(id, unfold);
            }
            true
        })
        .on_press(move |s: &mut State| s.set_rail_section_open(id, !open));
    let mut lead = row().gap(6.0).items_center().min_w(0.0).child(toggle);
    if !open {
        lead = lead.children(marks_view(t, id, count, marks()));
    }
    shell::section_fold_header(lead, action).key(format!("rail-section-{id}"))
}

#[cfg(test)]
#[path = "rail_sections_tests.rs"]
mod tests;
