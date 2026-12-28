//! The live parts of rail rows (`ProjectStatusMarks`, `RailProjectChatRow`): a project row's
//! marks and its needs-you open, and a chat row's agent icon or stack, trail, tooltip and
//! accessible name. The phone drawer's recents rows reuse the chat parts.

use model::chat_activity::{LiveState, chat_row_label, tooltip_detail};
use model::chats::Chat;
use model::projects::Project;
use rune::{El, row};
use theme::Tokens;
use ui::shell;

use crate::rail_arrange::ListRow;
use crate::rail_live::{ProjectStatus, RailIndex};
use crate::{State, ids};

/// A project row's status for the rail: the full count when its list is folded or it lists no
/// row, else only the requests its drawn rows do not show (`attentionOutsideRows`). `rows` is
/// the list as `chat_list` draws it: folder rows take places under the limit, and a folded
/// folder's chats have no row, so both stay in the count. `filtered`: the filter draws every row.
/// `archived` are the chats of the Archived shelf, whose rows show while it is open.
pub(crate) fn row_status(ix: &RailIndex, project: &Project, rows: &[ListRow<'_>], archived: &[&Chat], filtered: bool, hidden: bool) -> ProjectStatus {
    let mut status = ix.project_status(&project.id);
    let s = ix.s;
    let shelf = if s.archived_shelf_open(&project.id) { archived } else { &[] };
    if hidden || (rows.is_empty() && shelf.is_empty()) {
        return status;
    }
    let pinned = crate::rail_view::open_row(s, rows);
    let all = filtered || s.chats_shown_all(&project.id);
    // A folder row covers no chat: its empty id matches no needs-you session.
    let ids: Vec<&str> = rows
        .iter()
        .map(|r| match r {
            ListRow::Chat(c) => c.session_id.as_str(),
            ListRow::Folder { .. } => "",
        })
        .chain(shelf.iter().map(|c| c.session_id.as_str()))
        .collect();
    let (count, first) = model::chat_activity::attention_outside_rows(&project.id, ix.needs_you(), &ids, |i| {
        i >= rows.len() || crate::rail_view::row_shown(i, pinned, all)
    });
    status.attention = count;
    status.first = first;
    status
}

/// `ProjectStatusMarks`, in their fixed order: live work, needs you, crashed. None when the
/// row has none. The spinner yields to the rename field (the caller draws no marks then).
pub(crate) fn status_marks(t: &'static Tokens, project: &Project, status: &ProjectStatus) -> Option<El> {
    let mut marks = row().key(format!("project-marks-{}", project.id)).gap(8.0).shrink().items_center();
    let mut any = false;
    if status.activity {
        marks = marks.child(shell::running_mark(t, "Project activity", "Activity"));
        any = true;
    }
    if let Some(pill) = shell::needs_you_pill(t, status.attention) {
        let (id, first) = (project.id.clone(), status.first.clone());
        marks = marks.child(
            pill.key(format!("project-needs-you-{}", project.id))
                .on_press(move |s: &mut State| s.open_needs_you(&id, first.as_deref())),
        );
        any = true;
    }
    if status.crashed {
        marks = marks.child(shell::crash_mark(t));
        any = true;
    }
    any.then_some(marks)
}

/// The project row's accessible name (`ProjectItem`): "Project: <name>", "(active)", and the
/// crash for keyboard users.
pub(crate) fn project_label(project: &Project, active: bool, crashed: bool) -> String {
    format!(
        "Project: {}{}{}",
        project.name,
        if active { " (active)" } else { "" },
        if crashed { ", terminal crashed" } else { "" }
    )
}

/// A chat row's 14 px icon box (`RailChatIcon`, `RailChatAgents`): the one agent's 12 px glyph,
/// or the stack of a chat that ran with two or more. `cutout` is the row's surface; `phone`
/// draws the stack's "+N" at the phone's 15 px.
pub(crate) fn chat_icon(s: &State, t: &'static Tokens, chat: &Chat, cutout: impl Into<ui::shell::Cutout>, size: f32, phone: bool) -> El {
    icon_box(s, t, chat, &s.row_agents(chat), cutout, size, phone, false)
}

/// [`chat_icon`] in a rail build; `collapsed` (the collapsed rail) drops a big stack's "+N".
pub(crate) fn chat_icon_in(ix: &RailIndex, t: &'static Tokens, chat: &Chat, cutout: impl Into<ui::shell::Cutout>, size: f32, collapsed: bool) -> El {
    icon_box(ix.s, t, chat, &ix.row_agents(chat), cutout, size, false, collapsed)
}

#[allow(clippy::too_many_arguments)]
fn icon_box(s: &State, t: &'static Tokens, chat: &Chat, agents: &[String], cutout: impl Into<ui::shell::Cutout>, size: f32, phone: bool, collapsed: bool) -> El {
    if agents.len() < 2 {
        let data = crate::agent_icons::chat_data(s, &chat.session_id);
        // `RailChatIcon` is an `AgentGlyph`: lucide `Bot` when the agent has no icon, never a
        // letter tile.
        return row().size(14.0, 14.0).shrink().center().child(crate::agent_icons::glyph(s, t, &data, size));
    }
    shell::agent_stack(t, agents.len(), collapsed, if phone { 15.0 } else { 12.0 }, cutout, |i, px| {
        let data = crate::agent_icons::agent_ref_data(s, &agents[i], None);
        crate::agent_icons::glyph(s, t, &data, px)
    })
}

/// What a chat row says about itself: its live state, started-by label, agent count and age.
pub(crate) struct ChatFacts {
    pub state: LiveState,
    pub started_by: Option<String>,
    pub agents: usize,
    pub age: String,
}

pub(crate) fn chat_facts(s: &State, chat: &Chat) -> ChatFacts {
    ChatFacts {
        state: s.chat_live_state(&chat.session_id),
        started_by: chat.absorbed.iter().chain([&chat.session_id]).find_map(|id| s.chat_started_by(id)),
        agents: s.row_agents(chat).len(),
        age: ids::age(ids::now_ms(), chat.last_activity_at),
    }
}

/// [`chat_facts`] in a rail build.
pub(crate) fn chat_facts_in(ix: &RailIndex, chat: &Chat) -> ChatFacts {
    ChatFacts {
        state: ix.live_state(&chat.session_id),
        started_by: chat.absorbed.iter().chain([&chat.session_id]).find_map(|id| ix.started_by(id)),
        agents: ix.row_agents(chat).len(),
        age: ids::age(ids::now_ms(), chat.last_activity_at),
    }
}

/// The rail row's accessible name: title, "N agents", started-by, live word.
pub(crate) fn chat_label(chat: &Chat, f: &ChatFacts) -> String {
    chat_row_label(chat.label(), f.agents, f.started_by.as_deref(), f.state.rail_word())
}

/// `RailChatTooltip`: the title, then the live word, or for an idle chat who started it and
/// when. Drawn to the row's right.
pub(crate) fn with_tooltip(e: El, chat: &Chat, f: &ChatFacts) -> El {
    let second = match f.state.rail_word() {
        Some(word) => word.to_owned(),
        None => tooltip_detail(f.started_by.as_deref(), &f.age),
    };
    let e = e.help(chat.label().to_owned());
    let e = if second.is_empty() { e } else { e.help_row(second) };
    e.help_side(rune::Side::Right)
}

/// The phone recents row's accessible name (`rowAriaLabel`): title, started-by, status word,
/// and the time.
pub(crate) fn phone_label(chat: &Chat, f: &ChatFacts, time: &str) -> String {
    let created = (!time.is_empty()).then(|| format!("created {time}"));
    [Some(chat.label()), f.started_by.as_deref(), f.state.status_word(), created.as_deref()]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
