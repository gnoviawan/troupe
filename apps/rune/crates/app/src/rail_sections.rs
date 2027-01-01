//! Folding rail sections (`useRailSectionFold`, `RailSectionHeader` with `fold`): the Groups,
//! Projects, Quick chats and SSH headers fold their whole list. The fold is kept in the shared
//! sidebar layout's `sections` under the section's id (`SetCollapsed` on a section), and on
//! this device until the record is read. The collapsed rail shows every section (its headers
//! are dividers), and while the filter is open every section shows its matches and a press
//! saves nothing. A folded header keeps its row count, the live-work spinner and the needs-you
//! pill; on a narrow rail the count and the spinner give way, never the pill, so folding never
//! hides an agent waiting on the user.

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
pub(crate) const SSH: &str = "ssh";
/// Crew's section. Its fold is in this device's Crew record, not in the shared layout.
const CREW: &str = "crew";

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
        self.rail.reopen_sections.clear();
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

impl State {
    /// Whether the groups have a section of their own. With more than one computer they are
    /// listed in the shown computer's section, under Projects.
    pub(crate) fn rail_has_groups_section(&self) -> bool {
        !self.session.projects.store.groups.is_empty() && self.fleet.parked.is_empty()
    }

    /// The sections the expanded rail has a header for, top to bottom.
    fn rail_sections(&self) -> Vec<&'static str> {
        let shown = [
            (CREW, self.crew.code_rail_visible() && self.crew_ui.place_loaded),
            (GROUPS, self.rail_has_groups_section()),
            (PROJECTS, true),
            (QUICK_CHATS, true),
            (SSH, self.ssh_available()),
        ];
        shown.into_iter().filter(|(_, shown)| *shown).map(|(id, _)| id).collect()
    }

    fn folded(&self, id: &str) -> bool {
        if id == CREW { self.crew.code_rail_collapsed } else { self.rail_section_folded(id) }
    }

    fn set_open(&mut self, id: &str, open: bool) {
        if id != CREW {
            self.set_rail_section_open(id, open);
        } else if self.crew.code_rail_collapsed == open {
            self.toggle_code_crew();
        }
    }

    pub(crate) fn all_rail_sections_folded(&self) -> bool {
        self.rail_sections().iter().all(|id| self.folded(id))
    }

    /// The footer's Collapse all: fold every open section, or with none open, open the ones the
    /// last press folded (every section when that is not known, as after a restart). Projects'
    /// chat lists keep their own folds. Nothing while the filter holds the sections open, or while
    /// Crew's last fold is being saved, which would leave Crew behind.
    pub(crate) fn toggle_all_rail_sections(&mut self) {
        if self.rail.filter.is_some() || self.crew_ui.collapse_pending {
            return;
        }
        let sections = self.rail_sections();
        let open: Vec<&'static str> = sections.iter().copied().filter(|id| !self.folded(id)).collect();
        if !open.is_empty() {
            log::info!("[rail] collapse all sections ({})", open.len());
            // A section can open again without its header: a failed save, or another device.
            let before = std::mem::take(&mut self.rail.reopen_sections);
            for id in &open {
                self.set_open(id, false);
            }
            self.rail.reopen_sections = sections.into_iter().filter(|id| open.contains(id) || before.contains(id)).collect();
            return;
        }
        let mut reopen = std::mem::take(&mut self.rail.reopen_sections);
        reopen.retain(|id| sections.contains(id));
        if reopen.is_empty() {
            reopen = sections;
        }
        log::info!("[rail] show sections again ({})", reopen.len());
        for id in reopen {
            self.set_open(id, true);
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
    /// SSH hosts with a live session.
    pub connected: usize,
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

/// `flex-shrink` of the box holding a folded header's count and of the one holding its spinner
/// (`COUNT_SHRINK_CLASS`, `ACTIVITY_SHRINK_CLASS`). Overflow splits by shrink x width, so against
/// the title's 1 these give way in turn: the count's box empties before the spinner's loses a
/// thousandth of a point, and the spinner's before the title loses one.
const COUNT_SHRINK: f32 = 10_000_000_000.0;
const ACTIVITY_SHRINK: f32 = 1_000_000.0;
/// The spinner's box is this much wider than its 18 px mark (and gives it back as a negative
/// margin, so the header does not move): the share of the overflow it takes while the count's
/// box empties is far below it, and the mark wraps away only once the box itself gives way.
/// Browsers snap that share away (layout units are 1/64 px); Rune's wrap test is exact.
const ACTIVITY_SLACK: f32 = 0.5;

/// One soft mark of a folded header (`SoftMark`) in a one-line box that wraps and clips its
/// second line, after a 0 px spacer, so the mark drops out whole instead of showing cut once the
/// box is narrower than it. The 6 px lead is inside the box, so a mark that gave way leaves no
/// gap.
fn soft_mark(key: String, shrink: f32, mark: El) -> El {
    row()
        .key(key)
        .h(20.0)
        .min_w(0.0)
        .shrink_by(shrink)
        .flex_wrap()
        .items_center()
        .clip_y()
        .child(el().w(0.0).h(20.0))
        .child(row().h(20.0).pl(6.0).items_center().child(mark))
}

/// A folded header's marks after its title (`RailSectionMarks`): the row count, the spinner,
/// the connected SSH hosts, then the needs-you pill. The pill never gives way: folding must not hide an agent waiting on
/// the user. On a narrow header the count drops out first, then the spinner (each whole, see
/// [`soft_mark`]), and only then does the title truncate. The default 248 px rail shows the
/// title and all three; the 180 px minimum keeps the pill and the header's buttons, the title
/// cut with "…".
fn marks_view(t: &'static Tokens, id: &str, count: usize, marks: Marks) -> Vec<El> {
    let mut out = Vec::new();
    if count > 0 {
        let count = text(count.to_string())
            .key(format!("rail-section-count-{id}"))
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .single_line();
        out.push(soft_mark(format!("rail-section-count-box-{id}"), COUNT_SHRINK, count));
    }
    if marks.activity {
        let spinner = shell::running_mark(t, "Section activity", "Activity");
        let boxed = soft_mark(format!("rail-section-activity-box-{id}"), ACTIVITY_SHRINK, spinner)
            // The 6 px lead and the 12 px spinner.
            .flex_basis(6.0 + 12.0 + ACTIVITY_SLACK)
            .mr(-ACTIVITY_SLACK);
        out.push(boxed);
    }
    if marks.connected > 0 {
        let words = format!("{} connected", marks.connected);
        let dot = el().size(6.0, 6.0).radius(3.0).fill(t.colors.success).a11y_hidden();
        let count = text(marks.connected.to_string())
            .font(sans(12.0, 400.0, 16.0))
            .color(t.colors.muted_foreground)
            .single_line()
            .a11y_hidden();
        let connected = row().key(format!("rail-section-connected-{id}")).role("img").label(words.clone()).help(words);
        out.push(connected.h(20.0).pl(6.0).gap(4.0).items_center().child(dot).child(count));
    }
    if let Some(pill) = shell::needs_you_pill(t, marks.attention) {
        let first = marks.first;
        let pill = pill.key(format!("rail-section-needs-you-{id}")).on_press(move |s: &mut State| match &first {
            Some((Some(project), chat)) => s.open_needs_you(project, chat.as_deref()),
            Some((None, Some(chat))) => s.open_chat(chat),
            _ => {}
        });
        // Never shrinks; nothing clips it, so its focus ring shows whole.
        out.push(row().key(format!("rail-section-marks-{id}")).h(20.0).pl(6.0).items_center().child(pill));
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
    // No gap: each mark brings its own 6 px lead, so a mark that gave way leaves no space.
    let mut lead = row().items_center().min_w(0.0).child(toggle);
    if !open {
        lead = lead.children(marks_view(t, id, count, marks()));
    }
    shell::section_fold_header(lead, action).key(format!("rail-section-{id}"))
}

#[cfg(test)]
#[path = "rail_sections_tests.rs"]
mod tests;
