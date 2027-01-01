//! The crew in the command palette: teammates and groups in a group of their own over the
//! commands, and Crew's pages among the commands. Each opens in the workspace on screen, and a page
//! that Code does not have says that it is in Crew.

use model::crew::{CrewPage, WorkspaceMode};
use model::settings::palette::{Category, Row};
use model::workspace::CrewTab;
use rune::El;
use theme::Tokens;
use ui::crew_face::Motion;

use super::code_hire::Start;
use super::{group_faces, member_view};
use crate::{Route, State};

const MEMBER: &str = "crew-teammate:";
const GROUP: &str = "crew-group:";
/// The most rows the group has.
const LIMIT: usize = 8;
const FACE: f32 = 20.0;

/// Whether this window shows a crew at all.
fn offered(s: &State) -> bool {
    s.crew.loaded
        && s.crew.unavailable.is_none()
        && (s.crew.mode == WorkspaceMode::Crew || s.crew.code_rail_visible())
}

fn row(id: String, category: Category, label: &str, about: &str) -> Row {
    Row {
        id,
        category,
        label: label.to_owned(),
        description: Some(about.to_owned()).filter(|about| !about.is_empty()),
        keywords: Vec::new(),
        shortcut: None,
    }
}

/// The teammates and groups `query` finds, by name, job or "archived". None without one.
pub(crate) fn found(s: &State, query: &str) -> Vec<Row> {
    let query = query.trim();
    if query.is_empty() || !offered(s) {
        return Vec::new();
    }
    let mut out: Vec<Row> = Vec::new();
    for m in &s.crew.members {
        if model::crew_activity::matches(query, &[&m.name, &m.job]) {
            let id = format!("{MEMBER}{}", m.id);
            out.push(row(id, Category::Workspace, &m.name, &m.job));
        }
    }
    let groups = s.crew.groups.iter().filter_map(|g| s.shown_group(&g.id));
    for group in groups {
        let archived = if group.archived { "Archived" } else { "" };
        if model::crew_activity::matches(query, &[&group.name, archived]) {
            let id = format!("{GROUP}{}", group.id);
            let about = if group.archived {
                "Archived group".to_owned()
            } else {
                group.summary(&s.crew.members)
            };
            out.push(row(id, Category::Workspace, &group.name, &about));
        }
    }
    // A name that starts with the words goes before a job that has them.
    let words = query.to_lowercase();
    out.sort_by_key(|row| !row.label.to_lowercase().starts_with(&words));
    out.truncate(LIMIT);
    out
}

/// Whether `id` is a row of [`found`].
pub(crate) fn is_found(id: &str) -> bool {
    id.starts_with(MEMBER) || id.starts_with(GROUP)
}

/// Crew's pages, as commands.
pub(crate) fn pages(s: &State) -> Vec<Row> {
    if !offered(s) {
        return Vec::new();
    }
    let code = s.crew.mode == WorkspaceMode::Code;
    let page = |id: &str, here: &str, in_code: &str, about: &str| {
        let label = if code { in_code } else { here };
        let mut row = row(id.to_owned(), Category::Navigation, label, about);
        row.keywords.push("crew".to_owned());
        row
    };
    let mut out = vec![
        page(
            "crew-home",
            "Today",
            "Crew",
            "Who is on your crew and what needs you",
        ),
        page(
            "crew-activity",
            "Crew activity",
            "Crew activity",
            "What your crew did this week",
        ),
        page(
            "crew-schedule",
            "Schedule",
            "Schedule in Crew",
            "When your crew's routines run",
        ),
        page(
            "crew-settings",
            "Crew settings",
            "Settings in Crew",
            "What your crew may do, and its apps",
        ),
    ];
    if s.crew.hire_blocked().is_none() && !s.crew_ui.mutation_pending {
        out.push(page(
            "crew-hire",
            "Hire someone",
            "Hire someone",
            "Add a teammate to your crew",
        ));
    }
    out
}

/// The face of a teammate or of a group's members.
pub(crate) fn face(s: &State, t: &Tokens, id: &str) -> Option<El> {
    if let Some(id) = id.strip_prefix(MEMBER) {
        let m = s.crew.members.iter().find(|m| m.id == id)?;
        return Some(member_view::avatar(s, m, FACE, Motion::Still));
    }
    let group = s.shown_group(id.strip_prefix(GROUP)?)?;
    Some(group_faces::faces(s, &group, FACE, t.colors.popover))
}

impl State {
    /// Open the teammate, group or page of Crew behind the row `id`. False when it is another row.
    pub(crate) fn run_crew_row(&mut self, id: &str) -> bool {
        let code = self.crew.mode == WorkspaceMode::Code;
        if let Some(member) = id.strip_prefix(MEMBER) {
            self.open_member_here(member);
        } else if let Some(group) = id.strip_prefix(GROUP) {
            self.open_group_here(group);
        } else {
            match id {
                "crew-home" if code => self.open_crew_home(),
                "crew-home" => self.open_crew_page(CrewPage::Today),
                "crew-activity" if code => self.open_code_page(CrewTab::Activity),
                "crew-activity" => self.open_crew_page(CrewPage::Activity),
                "crew-hire" if code => self.open_code_hire(Start::Job),
                "crew-hire" => self.edit_crew_member(None),
                "crew-schedule" if code => self.leave_code_for(CrewPage::Schedule),
                "crew-schedule" => self.open_crew_page(CrewPage::Schedule),
                "crew-settings" if code => self.leave_code_for(CrewPage::Settings),
                "crew-settings" => self.open_crew_page(CrewPage::Settings),
                _ => return false,
            }
        }
        self.route = Route::Workspace;
        true
    }
}
