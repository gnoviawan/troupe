//! The rail's View options (`rail-view-menu.tsx`, `rail-view.ts`): the Projects header's sliders
//! button and its menu (Sort projects, Sort chats, Show only, the folds, Mark all as read, Reset
//! to defaults). The three view options live in the shared sidebar layout (`setView`), so every
//! device lists the same view. Also the order hold: while the pointer is on the rail's lists (and
//! for a second after it leaves) or a drag is in flight, activity does not move rows under it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use model::chat_activity::LiveState;
use model::projects::Project;
use model::sidebar_layout::Op;
use model::sidebar_layout::filter::FilterHit;
use model::sidebar_layout::view_options::{
    self as vo, ChatSort, ChatState, ProjectSort, RailView, Show, ShowChat, SortableProject, View,
};
use rune::{El, col, el, text};
use theme::Tokens;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::rail_live::RailIndex;

/// The View options menu, and its three submenus.
pub const VIEW_MENU: &str = "rail-view-menu";
pub const PROJECT_SORT_MENU: &str = "rail-view-project-sort-menu";
pub const CHAT_SORT_MENU: &str = "rail-view-chat-sort-menu";
pub const SHOW_MENU: &str = "rail-view-show-menu";
/// The key of the Projects header's sliders button.
pub const VIEW_TOGGLE: &str = "rail-view-toggle";

/// How long the order stays held after the pointer leaves the lists (`ORDER_HOLD_RELEASE_MS`).
pub(crate) const HOLD_RELEASE: f64 = 1.0;
/// How long a refused project drag's hint stays.
const HINT_SECS: f64 = 1.6;

pub(crate) const PROJECT_SORTS: [(ProjectSort, &str); 3] =
    [(ProjectSort::Manual, "Manual"), (ProjectSort::Activity, "Recent activity"), (ProjectSort::Name, "Name")];
pub(crate) const CHAT_SORTS: [(ChatSort, &str); 3] =
    [(ChatSort::Activity, "Recent activity"), (ChatSort::Created, "Created"), (ChatSort::Name, "Name")];
pub(crate) const SHOWS: [(Show, &str); 4] =
    [(Show::All, "All"), (Show::NeedsYou, "Needs you"), (Show::Running, "Running"), (Show::Unread, "Unread")];

fn label_of<T: PartialEq + Copy>(list: &[(T, &'static str)], value: T) -> &'static str {
    list.iter().find(|(v, _)| *v == value).map_or("", |(_, label)| label)
}

/// `railViewLabel`: the button's name, with what is on when it differs from the defaults.
pub(crate) fn view_label(view: &RailView) -> &'static str {
    if view.is_default() {
        "View options"
    } else if view.show == Show::All {
        "View options (sorted)"
    } else {
        "View options (filtered)"
    }
}

/// `SHOW_EMPTY`: what the list says when Show only matches no chat.
pub(crate) fn empty_words(show: Show) -> &'static str {
    match show {
        Show::NeedsYou => "No chats need you",
        Show::Running => "Nothing running",
        Show::Unread | Show::All => "No unread chats",
    }
}

thread_local! {
    /// The pointer is on the rail's lists. The hover handler sets it without touching the app's
    /// state, so moving over the rail builds no view; `rail_hold_tick` reads it.
    static POINTER_IN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The lists' hover handler: notes the pointer entering or leaving them.
pub(crate) fn pointer_hover(on: bool) {
    POINTER_IN.with(|p| p.set(on));
}

/// The order hold and the refused drag's hint.
#[derive(Default)]
pub struct Hold {
    /// What the last tick saw of the pointer.
    pub(crate) pointer_in: bool,
    /// Holds that ended: the lists' stamp reads it, so they draw the order activity gives again.
    pub(crate) releases: u64,
    /// The pointer left: the hold ends at this time.
    pub(crate) until: Option<f64>,
    /// A project or group drag refused by the project sort: its id and when the hint goes.
    pub(crate) hint: Option<(String, f64)>,
    /// What each list drew last, with the resets it was drawn under (`useHeldOrder`'s ref).
    drawn: RefCell<BTreeMap<String, (u64, Vec<String>)>>,
}

impl State {
    /// The view options, at their defaults until the shared layout is read.
    pub(crate) fn rail_view(&self) -> RailView {
        vo::rail_view(self.session.sidebar.shown())
    }

    /// Set some view options, on every device (`setRailView`).
    pub(crate) fn set_rail_view(&mut self, changes: View) {
        log::info!("[rail] view {changes:?}");
        self.sidebar_apply(Op::SetView { project_sort: changes.project_sort, chat_sort: changes.chat_sort, show: changes.show });
    }

    /// Reset to defaults: Manual, Recent activity, All.
    pub(crate) fn reset_rail_view(&mut self) {
        log::info!("[rail] view reset to defaults");
        self.sidebar_apply(Op::SetView {
            project_sort: Some(ProjectSort::Manual),
            chat_sort: Some(ChatSort::Activity),
            show: Some(Show::All),
        });
    }

    /// The pointer entered (`true`) or left the rail's lists, seen at once (the tick sees it too).
    pub(crate) fn rail_hold_hover(&mut self, on: bool) {
        pointer_hover(on);
        let now = self.now;
        self.rail_hold_tick(now);
    }

    /// Whether activity is kept from reordering the rail's rows now.
    pub(crate) fn rail_order_held(&self) -> bool {
        let hold = &self.rail.hold;
        POINTER_IN.with(std::cell::Cell::get)
            || hold.until.is_some()
            || self.rail.project_drag.is_some()
            || self.session.workspace.dragged_chat().is_some()
    }

    /// Starts the second the hold lasts after the pointer leaves, ends it after that, and ends
    /// the refused drag's hint. Entering holds nothing to draw: only an end changes the view.
    /// Returns whether the view changed and when to run again.
    pub(crate) fn rail_hold_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let inside = POINTER_IN.with(std::cell::Cell::get);
        let hold = &mut self.rail.hold;
        let mut changed = false;
        if inside != hold.pointer_in {
            hold.pointer_in = inside;
            hold.until = if inside { None } else { Some(now + HOLD_RELEASE) };
        }
        if hold.until.is_some_and(|until| until <= now) {
            hold.until = None;
            hold.releases += 1;
            changed = true;
        }
        if hold.hint.as_ref().is_some_and(|(_, until)| *until <= now) {
            hold.hint = None;
            changed = true;
        }
        let next = [hold.until, hold.hint.as_ref().map(|(_, until)| *until)].into_iter().flatten().reduce(f64::min);
        (changed, next)
    }

    /// A drag on a project or group row the project sort refuses: its hint shows on that row.
    pub(crate) fn refuse_reorder(&mut self, id: &str) {
        if self.rail.hold.hint.as_ref().is_some_and(|(hinted, _)| hinted == id) {
            return;
        }
        log::info!("[rail] project drag refused: the project sort is not Manual");
        self.rail.hold.hint = Some((id.to_owned(), self.now + HINT_SECS));
    }

    /// `useHeldOrder`: `ids` as `list` drew them last while the order is held ([`vo::hold_order`]);
    /// a layout change (a user's edit, a view option) draws `ids` as given.
    pub(crate) fn held_order(&self, list: &str, ids: Vec<String>) -> Vec<String> {
        let resets = {
            let mut h = DefaultHasher::new();
            (self.session.sidebar.generation, self.rail_view()).hash(&mut h);
            h.finish()
        };
        let mut drawn = self.rail.hold.drawn.borrow_mut();
        let order = match drawn.get(list) {
            Some((was, previous)) if *was == resets && self.rail_order_held() => vo::hold_order(previous, &ids),
            _ => ids,
        };
        drawn.insert(list.to_owned(), (resets, order.clone()));
        order
    }
}

/// Each project's newest chat activity (epoch ms; none without chats).
pub(crate) fn project_activity(s: &State) -> HashMap<&str, f64> {
    let mut newest: HashMap<&str, f64> = HashMap::new();
    for chat in s.session.chats.list().iter().filter(|c| !c.discovered) {
        if let Some(project) = chat.project_id.as_deref() {
            let at = newest.entry(project).or_insert(0.0);
            *at = at.max(chat.last_activity_at);
        }
    }
    newest
}

/// `sortProjects`: `projects` in the project sort's order.
pub(crate) fn sort_projects<'a>(projects: Vec<&'a Project>, sort: ProjectSort, activity: &HashMap<&str, f64>) -> Vec<&'a Project> {
    if sort == ProjectSort::Manual {
        return projects;
    }
    let read: Vec<SortableProject> = projects
        .iter()
        .map(|p| SortableProject { id: p.id.clone(), name: p.name.clone(), last_activity_at: activity.get(p.id.as_str()).copied().unwrap_or(0.0) })
        .collect();
    vo::sort_project_ids(&read, sort).iter().filter_map(|id| projects.iter().find(|p| p.id == *id).copied()).collect()
}

fn chat_state(state: LiveState) -> ChatState {
    match state {
        LiveState::NeedsYou => ChatState::NeedsYou,
        LiveState::Running => ChatState::Running,
        LiveState::Done => ChatState::Done,
        LiveState::Idle => ChatState::Idle,
    }
}

/// `useRailShowHits`: what Show only keeps, by project id (the open chat always among them);
/// `None` while it shows all. A project with none is left out.
pub(crate) fn show_hits(ix: &RailIndex, show: Show) -> Option<BTreeMap<String, Vec<String>>> {
    if show == Show::All {
        return None;
    }
    let s = ix.s;
    let open = crate::view::active_chat_session(s);
    let mut hits = BTreeMap::new();
    for project in s.session.projects.store.projects.iter().filter(|p| p.is_archived != Some(true)) {
        let chats = ix.project_chats(project);
        let read: Vec<ShowChat> = chats.iter().map(|c| ShowChat { id: c.session_id.clone(), state: chat_state(ix.live_state(&c.session_id)) }).collect();
        let open_row = open.as_deref().and_then(|open| {
            chats.iter().find(|c| c.session_id == open || c.absorbed.iter().any(|a| a == open)).map(|c| c.session_id.as_str())
        });
        let kept = vo::match_show(show, &read, open_row).unwrap_or_default();
        if !kept.is_empty() {
            hits.insert(project.id.clone(), kept);
        }
    }
    Some(hits)
}

/// `useQuickChatShowHits`: what Show only keeps of the Quick chats, by id (the open quick chat
/// always among them); `None` while it shows all, empty when none matches.
pub(crate) fn quick_show_hits(ix: &RailIndex, show: Show) -> Option<Vec<String>> {
    if show == Show::All {
        return None;
    }
    let s = ix.s;
    let read: Vec<ShowChat> =
        s.session.chats.quick().map(|c| ShowChat { id: c.session_id.clone(), state: chat_state(ix.live_state(&c.session_id)) }).collect();
    let open = match &s.new_chat.quick {
        Some(crate::new_chat::QuickView::Chat(id)) => Some(id.as_str()),
        _ => None,
    };
    vo::match_show(show, &read, open)
}

/// `combineRailHits`: the text filter's hits and Show only's together (both must keep a chat).
pub(crate) fn combine_hits(
    text: Option<BTreeMap<String, FilterHit>>,
    show: Option<BTreeMap<String, Vec<String>>>,
) -> Option<BTreeMap<String, FilterHit>> {
    let Some(show) = show else { return text };
    let mut out = BTreeMap::new();
    for (project, ids) in show {
        let hit = text.as_ref().and_then(|t| t.get(&project));
        if text.is_some() && hit.is_none() {
            continue;
        }
        let chat_ids: Vec<String> = match hit {
            Some(hit) if !hit.all => ids.into_iter().filter(|id| hit.chat_ids.contains(id)).collect(),
            _ => ids,
        };
        if !chat_ids.is_empty() {
            out.insert(project, FilterHit { all: false, chat_ids, folder_ids: Vec::new() });
        }
    }
    Some(out)
}

/// `RailViewEmpty`: Show only matched no chat anywhere (under the Projects header). Show all
/// is a quiet ghost button that hugs its label, at the start of the line.
pub(crate) fn empty_state(t: &Tokens, show: Show) -> El {
    let show_all = Button::new("Show all")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .build(t)
        .key("rail-view-show-all")
        .on_press(|s: &mut State| s.set_rail_view(View { show: Some(Show::All), ..View::default() }));
    col()
        .key("rail-view-empty")
        .role("status")
        .w_full()
        .items_start()
        .px(16.0)
        .pt(4.0)
        .pb(8.0)
        .gap(6.0)
        .child(text(empty_words(show)).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground))
        .child(show_all)
}

/// `ReorderHint`: over the right end of the row whose drag the project sort refused.
pub(crate) fn reorder_hint(t: &Tokens) -> El {
    let c = &t.colors;
    text("Switch to Manual to reorder")
        .key("rail-reorder-hint")
        .role("status")
        .font(sans(12.0, 400.0, 16.0))
        .color(c.popover_foreground)
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .pin(None, Some(4.0), Some(8.0), None)
}

fn caption(t: &Tokens, words: &str, key: &str) -> El {
    text(words.to_owned()).key(key).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).px(8.0).pt(4.0).pb(6.0)
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The Projects header's View options button with its menu (`RailViewMenu`); `None` before the
/// shared layout is read. Off its defaults the button wears an accent dot and says so.
pub(crate) fn view_menu(s: &State, t: &Tokens, layer: &mut Vec<El>) -> Option<El> {
    let layout = s.session.sidebar.shown()?;
    let focus = layout.focus_mode;
    let view = s.rail_view();
    let open = s.overlays.is_open(VIEW_MENU);
    let label = view_label(&view);
    let button = ui::shell::rail_button(t, glyph("SlidersHorizontal"), label, 20.0, 12.0, open).key(VIEW_TOGGLE);
    let dot = el()
        .key("rail-view-dot")
        .w(6.0)
        .h(6.0)
        .radius(3.0)
        .fill(t.colors.primary)
        .opacity(if view.is_default() { 0.0 } else { 1.0 })
        .a11y_hidden()
        .pin(None, Some(2.0), Some(2.0), None);
    let trigger = button.child(dot).on_press(|s: &mut State| s.overlays.open(VIEW_MENU));

    let mut projects = Menu::new(PROJECT_SORT_MENU).width(208.0).open(s.overlays.is_open(PROJECT_SORT_MENU))
        // Resting on another row of View options closes it: one submenu at a time.
        .on_close(|s: &mut State| s.close(PROJECT_SORT_MENU));
    for (sort, words) in PROJECT_SORTS {
        projects = projects.item(MenuItem::new(words).checked(view.project_sort == sort).on_select(move |s: &mut State| {
            s.close(VIEW_MENU);
            s.set_rail_view(View { project_sort: Some(sort), ..View::default() });
        }));
    }
    if view.project_sort != ProjectSort::Manual {
        projects = projects.custom(caption(t, "Switch to Manual to reorder", "rail-view-project-sort-hint"));
    }
    let mut chats = Menu::new(CHAT_SORT_MENU).width(208.0).open(s.overlays.is_open(CHAT_SORT_MENU))
        // Resting on another row of View options closes it: one submenu at a time.
        .on_close(|s: &mut State| s.close(CHAT_SORT_MENU));
    for (sort, words) in CHAT_SORTS {
        chats = chats.item(MenuItem::new(words).checked(view.chat_sort == sort).on_select(move |s: &mut State| {
            s.close(VIEW_MENU);
            s.set_rail_view(View { chat_sort: Some(sort), ..View::default() });
        }));
    }
    chats = chats.custom(caption(t, "Pinned chats stay on top", "rail-view-chat-sort-hint"));
    let mut shows = Menu::new(SHOW_MENU).width(176.0).open(s.overlays.is_open(SHOW_MENU))
        // Resting on another row of View options closes it: one submenu at a time.
        .on_close(|s: &mut State| s.close(SHOW_MENU));
    for (show, words) in SHOWS {
        shows = shows.item(MenuItem::new(words).checked(view.show == show).on_select(move |s: &mut State| {
            s.close(VIEW_MENU);
            s.set_rail_view(View { show: Some(show), ..View::default() });
        }));
    }
    // At least 208 (`min-w-52`) and as wide as its widest row, so "Sort projects · Recent
    // activity" is never cut (React's menu is sized the same way).
    let menu = Menu::new(VIEW_MENU)
        .min_width(208.0)
        .placement(ui::overlay::Placement::BottomEnd)
        .open(open)
        .item(
            MenuItem::new("Sort projects")
                .icon(glyph("Layers"))
                .badge(label_of(&PROJECT_SORTS, view.project_sort))
                .submenu(projects)
                .on_select(|s: &mut State| s.overlays.open(PROJECT_SORT_MENU)),
        )
        .item(
            MenuItem::new("Sort chats")
                .icon(glyph("MessageSquare"))
                .badge(label_of(&CHAT_SORTS, view.chat_sort))
                .submenu(chats)
                .on_select(|s: &mut State| s.overlays.open(CHAT_SORT_MENU)),
        )
        .item(
            MenuItem::new("Show only")
                .icon(glyph("ListChecks"))
                .badge(label_of(&SHOWS, view.show))
                .submenu(shows)
                .on_select(|s: &mut State| s.overlays.open(SHOW_MENU)),
        )
        .separator()
        .item(MenuItem::new("Collapse all").icon(glyph("ChevronsDownUp")).on_select(|s: &mut State| {
            s.close(VIEW_MENU);
            s.fold_all_projects(true);
        }))
        .item(MenuItem::new("Expand all").icon(glyph("Eye")).on_select(|s: &mut State| {
            s.close(VIEW_MENU);
            s.fold_all_projects(false);
        }))
        .item(MenuItem::new("Focus mode").checked(focus).on_select(move |s: &mut State| {
            s.close(VIEW_MENU);
            s.set_focus_mode(!focus);
        }))
        .item(MenuItem::new("Mark all as read").icon(glyph("CheckCircle2")).disabled(!(s.any_unread_chat() || s.any_unread_group())).on_select(|s: &mut State| {
            s.close(VIEW_MENU);
            s.mark_all_chats_read();
            s.mark_all_groups_read();
        }))
        .separator()
        .item(MenuItem::new("Reset to defaults").icon(glyph("RotateCcw")).disabled(view.is_default()).on_select(|s: &mut State| {
            s.close(VIEW_MENU);
            s.reset_rail_view();
        }));
    Some(menu.on_close(|s: &mut State| s.close(VIEW_MENU)).build(t, layer, trigger))
}

#[cfg(test)]
#[path = "rail_view_options_tests.rs"]
mod tests;
