//! The phone shell (`MobileChatShell`): the header with the drawer button, the title and the
//! project line, New chat and More; the full-screen drawer (`MobileShellDrawer`) with its view
//! tabs, chat search, recents and footer; and the bottom sheets the header and the recents open
//! (`MobileHeaderMoreSheet`, the project sheet, `MobileRecentsActionsSheet`). Each sheet and the
//! drawer is one key on the back stack, so system back closes one per press.

use ui::overlay::FieldMenu as _;
use model::chats::Chat;
use model::phone_shell::{self, Isolation};
use rune::{Drag, El, Phase, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde_json::Value;
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::overlay::ModalSurface;
use ui::overlay::{MobileSheet, SheetDrag};
use ui::type_::{TEXT_BASE, TEXT_BASE_MEDIUM, TEXT_SM, TEXT_XS_SEMIBOLD};

use crate::phone_terminals::Section;
use crate::{DRAWER, State, rail};

/// The header's ⋯ sheet.
pub const MORE: &str = "phone-more";
/// The project sheet the header's project line opens.
pub const PROJECTS: &str = "phone-projects";
/// A recents row's ⋯ sheet.
pub const RECENTS: &str = "phone-recents";

#[derive(Default)]
pub struct PhoneUi {
    pub drag: SheetDrag,
    /// The open drawer's leftward swipe-to-dismiss gesture (`useDrawerSwipeDismiss`).
    pub swipe: DrawerSwipe,
    /// The drawer's chat search.
    pub query: TextEdit,
    /// The chat a recents sheet acts on.
    pub chat: Option<String>,
    /// The Recents row that opened the sheet, as the list rendered it (folded).
    pub chat_row: Option<model::chats::Chat>,
    /// The file a Files row's ⋯ sheet acts on.
    pub file: Option<String>,
    /// What the drawer's list shows.
    pub section: crate::phone_terminals::Section,
    /// The terminal the drawer renames, and its field.
    pub rename: Option<(String, TextEdit)>,
    /// The recents sheet's rename field, while it is open.
    pub chat_rename: Option<TextEdit>,
    /// The terminal actions sheet's rename field and the terminal it renames, while open.
    pub terminal_rename: Option<(String, TextEdit)>,
    /// Numbers the quick chat renames, so only the newest one rolls back.
    pub rename_seq: u64,
    /// Renames in flight: the newest request's number and the title the host last stored.
    pub renaming: std::collections::HashMap<String, (u64, crate::phone_recents::Confirmed)>,
}

pub(crate) fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// What the header and the drawer describe (`useChatIsolationContext`): the chat on screen's
/// own project, worktree and branch once its session is known; otherwise the active project,
/// with the drawer also following the Workspace-switcher pick.
struct Place {
    /// The header's project name (the chat's project, else the active one).
    name: Option<String>,
    isolation: Isolation,
    /// The chat's worktree folder, for the header subtitle.
    worktree_path: Option<String>,
}

fn place(s: &State, drawer: bool) -> Place {
    let active = s.active_project();
    let chat = header_chat(s);
    let session_project = chat
        .as_deref()
        .and_then(|id| s.session.chat.acp.session_project_id(id))
        .map(str::to_owned);
    if let (Some(id), Some(project_id)) = (chat.as_deref(), session_project) {
        let project = s.project_by_id(&project_id);
        let listed = s.session.chats.get(id);
        let field = |key: &str| {
            s.session.chat
                .acp
                .sessions
                .get(id)
                .and_then(|x| x.rest.get(key))
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let path = field("worktreePath").or_else(|| listed.and_then(|c| c.worktree_path.clone()));
        let branch =
            field("worktreeBranch").or_else(|| listed.and_then(|c| c.worktree_branch.clone()));
        let isolation = Isolation::new(
            path.as_deref(),
            branch.as_deref(),
            project.and_then(|p| p.client.git_branch.as_deref()),
            project.is_some_and(|p| p.client.is_git_repo == Some(true)),
        );
        let name = project.or(active).map(|p| p.name.clone());
        return Place {
            name,
            isolation,
            worktree_path: path,
        };
    }
    let Some(project) = active else {
        return Place {
            name: None,
            isolation: Isolation::default(),
            worktree_path: None,
        };
    };
    let pick = s
        .layout
        .record
        .worktree_pick_by_project
        .get(&project.id)
        .map(String::as_str);
    let worktree = if drawer {
        model::worktrees::active_worktree(project, pick)
    } else {
        None
    };
    let isolation = Isolation::new(
        worktree.map(|w| w.path.as_str()),
        worktree.map(|w| w.branch.as_str()),
        project.client.git_branch.as_deref(),
        project.client.is_git_repo == Some(true),
    );
    Place {
        name: Some(project.name.clone()),
        isolation,
        worktree_path: None,
    }
}

/// The phone frame: header, main area, and the drawer when open.
pub fn frame(s: &State, t: &'static Tokens, main: El, width: f32) -> El {
    let c = &t.colors;
    let attention = attention_count(s);
    let folded = attention > 0 && width <= phone_shell::NARROW_WIDTH;
    let header = row()
        .key("phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .px(8.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(menu_button(t, attention, folded))
        .child(mobile::header_title(
            t,
            &header_title(s),
            {
                let (line, label) = header_subtitle(s);
                mobile::header_subtitle(t, &line, &label)
            }
            .key("phone-project-line")
            .on_press(|s: &mut State| s.overlays.open(PROJECTS)),
        ))
        .children((!folded).then(|| attention_pill(t, attention)).flatten())
        .child(new_button(s, t))
        .child(crate::phone_terminal_sheet::more_button(s, t));
    let mut frame = col().w_full().h_full().child(header).child(main);
    if s.overlays.is_open(DRAWER) {
        frame = frame.child(drawer(s, t));
    }
    frame
}

/// The header's subtitle and its label: the project line, or "Quick chat" while the quick
/// chat view (a chat with no project, or its launcher) covers the panes.
fn header_subtitle(s: &State) -> (String, String) {
    if s.new_chat.quick.is_some() && crate::crew::code_page_title(s).is_none() {
        return (
            "Quick chat".to_owned(),
            "Quick chat, no project, switch project".to_owned(),
        );
    }
    let place = place(s, false);
    phone_shell::project_subtitle(
        place.name.as_deref(),
        &place.isolation,
        place.worktree_path.as_deref(),
    )
}

/// `useMobileAttentionCount`: the active project's other chats that need the user.
fn attention_count(s: &State) -> usize {
    let project = s.active_project().map(|p| p.id.as_str());
    phone_shell::attention_count(&s.needs_you_chats(), project, header_chat(s).as_deref())
}

/// ☰. On a narrow phone the attention pill folds into a dot on it, and its name carries the
/// count.
fn menu_button(t: &'static Tokens, attention: usize, folded: bool) -> El {
    let mut button = mobile::icon_button(
        t,
        glyph("Menu"),
        &phone_shell::menu_label(attention, folded),
    )
    .key("phone-menu")
    .on_press(|s: &mut State| s.open_drawer());
    if folded {
        button = button.child(
            el().key("phone-menu-dot")
                .absolute(28.0, 8.0)
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(t.colors.warning)
                .a11y_hidden(),
        );
    }
    button
}

/// The "N other chats need you" pill (`MobileShellHeader`): 28 px tall, 44 px to press; it
/// opens the drawer. Hidden at 0.
fn attention_pill(t: &'static Tokens, attention: usize) -> Option<El> {
    if attention == 0 {
        return None;
    }
    let c = &t.colors;
    let pill = row()
        .h(28.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(14.0)
        .fill(c.warning.alpha(0.2))
        .child(
            el().size(8.0, 8.0)
                .radius(4.0)
                .fill(c.warning)
                .a11y_hidden(),
        )
        .child(
            text(phone_shell::attention_pill_text(attention))
                .font(TEXT_XS_SEMIBOLD)
                .color(c.warning)
                .a11y_hidden(),
        );
    Some(
        row()
            .key("phone-attention")
            .role("button")
            .label(phone_shell::attention_pill_label(attention))
            .h(TOUCH)
            .mx(4.0)
            .items_center()
            .child(pill)
            .on_press(|s: &mut State| s.open_drawer()),
    )
}

/// The header's new button (`MobileShellHeader`): New terminal over a terminal, else New chat,
/// which opens the launcher over the active pane.
fn new_button(s: &State, t: &'static Tokens) -> El {
    let on_terminal = matches!(
        model::workspace::query(&s.session.workspace.store, model::workspace::Query::GetActiveTab),
        model::workspace::Reply::Tab(Some(model::workspace::Tab::Terminal { .. }))
    ) && s.new_chat.quick.is_none()
        && s.session.workspace.tree().agent_launcher_pane_id.is_none();
    if on_terminal {
        return mobile::icon_button(t, glyph("MessageSquarePlus"), "New terminal")
            .key("phone-new-chat")
            .on_press(|s: &mut State| s.new_terminal(None));
    }
    mobile::icon_button(t, glyph("MessageSquarePlus"), "New chat")
        .key("phone-new-chat")
        .on_press(|s: &mut State| s.open_new_chat(None, None, "menu"))
}

/// `MobileChatShell`'s `headerTitle`: a chat shows its own title ("Agent Chat" before it has
/// one), a file its name, and a Git History tab reads "Git History". Everything else still
/// reads "Troupe".
fn header_title(s: &State) -> String {
    if let Some(title) = crate::crew::code_page_title(s) {
        return title.to_owned();
    }
    if let Some(tab) = s.quick_chat_tab() {
        return crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Agent Chat".to_owned());
    }
    if s.new_chat.quick.is_some() {
        return "New chat".to_owned();
    }
    let active = model::workspace::query(&s.session.workspace.store, model::workspace::Query::GetActiveTab);
    match active {
        model::workspace::Reply::Tab(Some(tab @ model::workspace::Tab::AgentChat { .. })) => {
            crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Agent Chat".to_owned())
        }
        model::workspace::Reply::Tab(Some(tab @ model::workspace::Tab::Terminal { .. })) => {
            crate::terminal_view::tab_title(s, &tab).unwrap_or_else(|| "Terminal".to_owned())
        }
        model::workspace::Reply::Tab(Some(model::workspace::Tab::Editor { file_path, .. })) => {
            file_path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&file_path)
                .to_owned()
        }
        model::workspace::Reply::Tab(Some(model::workspace::Tab::Canvas { doc_path, .. })) => {
            doc_path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&doc_path)
                .to_owned()
        }
        model::workspace::Reply::Tab(Some(model::workspace::Tab::GitHistory { .. })) => {
            "Git History".to_owned()
        }
        _ => "Troupe".to_owned(),
    }
}

/// The agent chat the phone header shows, if it shows one.
pub(crate) fn header_chat(s: &State) -> Option<String> {
    let tab = match s.quick_chat_tab() {
        Some(tab) => tab,
        None => {
            match model::workspace::query(&s.session.workspace.store, model::workspace::Query::GetActiveTab)
            {
                model::workspace::Reply::Tab(Some(tab)) => tab,
                _ => return None,
            }
        }
    };
    match tab {
        model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id),
        _ => None,
    }
}

/// The drawer's Git history button. It stays, disabled, when the project has no folder
/// (`MobileShellDrawer`'s `disabled={!activeProject?.path}`).
fn git_history_button(t: &'static Tokens, path: Option<&str>) -> El {
    let button = mobile::icon_button(t, glyph("History"), "Git history").key("drawer-git-history");
    if path.is_some_and(|path| !path.trim().is_empty()) {
        button.on_press(|s: &mut State| s.drawer_open_git_history())
    } else {
        button.disabled(true).opacity(0.5)
    }
}

/// Whether the toasts draw inside the drawer: it is open and on top. A sheet over it keeps
/// them in the overlay layer, above the sheet.
pub(crate) fn toasts_in_drawer(s: &State) -> bool {
    s.overlays.top() == Some(DRAWER)
}

/// Pointer travel before a press becomes a drawer swipe, so a tap on a row stays a tap.
pub const DRAWER_SWIPE_SLOP: f32 = 8.0;
/// A leftward flick this fast (150 pt/s, the 0.15 px/ms of React's hook) dismisses the drawer
/// even when it did not travel past the distance threshold.
pub const DRAWER_DISMISS_VELOCITY: f32 = 150.0;

/// A leftward swipe on the open phone drawer (`useDrawerSwipeDismiss`): locks to the horizontal
/// axis only when it dominates the vertical (so the lists still scroll), tracks the finger 1:1
/// leftward with a rightward pull rubber-banded, and dismisses on release past
/// min(80 pt, 20 % of the drawer) or with a leftward flick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawerSwipe {
    /// Leftward offset while the drawer follows the finger.
    x: f32,
    dragging: bool,
    /// The gesture locked to the vertical axis (or pulled right from rest): it is not ours.
    abandoned: bool,
    /// The drawer's width when the gesture locked, for the distance threshold.
    width: f32,
}

/// What a swipe step asks the drawer to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawerSwipeRelease {
    /// Keep tracking, or nothing happened (a tap).
    None,
    /// The drawer springs back home.
    Settle,
    /// The drawer closes.
    Close,
}

impl DrawerSwipe {
    /// The offset to draw the open drawer at: it follows the finger only while dragging.
    pub fn offset(&self) -> f32 {
        if self.dragging { self.x } else { 0.0 }
    }

    /// Feeds one phase of the gesture. `velocity` is the pointer's, in points per second.
    pub fn step(
        &mut self,
        phase: Phase,
        dx: f32,
        dy: f32,
        velocity: [f32; 2],
        width: f32,
        cancelled: bool,
    ) -> DrawerSwipeRelease {
        match phase {
            Phase::Down => {
                *self = DrawerSwipe::default();
                DrawerSwipeRelease::None
            }
            Phase::Move => {
                if self.abandoned {
                    return DrawerSwipeRelease::None;
                }
                if !self.dragging {
                    if dx.hypot(dy) < DRAWER_SWIPE_SLOP {
                        return DrawerSwipeRelease::None;
                    }
                    // A vertical move belongs to the list, and pulling right at rest belongs
                    // to nothing (React only rubber-bands a rightward pull mid-settle).
                    if dy.abs() >= dx.abs() || dx >= 0.0 {
                        self.abandoned = true;
                        return DrawerSwipeRelease::None;
                    }
                    self.dragging = true;
                    self.width = width;
                }
                self.x = if dx <= 0.0 { dx } else { dx * 0.2 };
                DrawerSwipeRelease::None
            }
            Phase::Up => {
                let was = std::mem::take(self);
                if !was.dragging {
                    return DrawerSwipeRelease::None;
                }
                let threshold = 80.0_f32.min(was.width * 0.2);
                let close = !cancelled
                    && (was.x < -threshold
                        || (velocity[0] < -DRAWER_DISMISS_VELOCITY && was.x < 0.0));
                if close { DrawerSwipeRelease::Close } else { DrawerSwipeRelease::Settle }
            }
        }
    }
}

/// One drag phase of the drawer's swipe, wired to its state and closing it on release.
fn drawer_swipe(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    match s.phone.swipe.step(d.phase, d.dx, d.dy, d.velocity(), d.w, d.cancelled()) {
        DrawerSwipeRelease::Close => {
            log::info!("[phone] drawer swipe closed it");
            s.close(DRAWER);
        }
        // Reduce Motion snaps the drawer back without the spring.
        DrawerSwipeRelease::Settle if !ui::motion::reduced_motion() => tx.animated(),
        DrawerSwipeRelease::Settle => {}
        DrawerSwipeRelease::None => {}
    }
}

/// One of the drawer's swipe surfaces. It claims a horizontal drag that began on a pressable
/// row inside it (React's pointer handler sits on the whole drawer), and yields vertical finger
/// travel to the list under the finger so it pans. The chat search field sits outside every
/// surface: React's hook ignores presses that start on an input.
fn swipe_region(e: El) -> El {
    e.on_drag(drawer_swipe)
        .claims_drag_axis(true)
        .touch_drag_axis(true)
        .drag_threshold(DRAWER_SWIPE_SLOP)
}

/// The full-screen drawer.
fn drawer(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let project = s.active_project();
    let name = project
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Troupe".to_owned());
    let badge = project.map_or_else(el, |p| crate::project_icons::view(s, t, p, 20.0));
    // `DrawerProjectRow`: the isolation detail, none for a non-git project.
    let detail = project.and_then(|_| place(s, true).isolation.detail());
    // `onOpenAutoFocus`: the drawer lands on the row on screen. With none listed it lands on
    // Close (React: the title), so the chat search never takes focus and raises the keyboard
    // (#2525). A search left from an earlier open can filter the row out: then it is not on
    // screen either.
    let shown = {
        let query = s.phone.query.text.trim().to_lowercase();
        move |chat: &Chat| query.is_empty() || chat.label().to_lowercase().contains(&query)
    };
    let row_on_screen = match s.phone.section {
        Section::Chats => header_chat(s).is_some_and(|id| {
            project.is_some_and(|p| s.fold_switched(s.session.chats.of_project(&p.id).collect()).iter().any(|c| c.shows(&id) && shown(c)))
                || s.fold_switched(s.session.chats.quick().collect()).iter().any(|c| c.shows(&id) && shown(c))
        }),
        _ => true,
    };
    let head = row()
        .key("drawer-head")
        .w_full()
        .h(64.0)
        .pl(20.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .child(badge)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(name)
                        .font(TEXT_BASE_MEDIUM)
                        .color(c.foreground)
                        .single_line()
                        .truncate(),
                )
                .children(detail.map(|d| {
                    text(d)
                        .key("drawer-project-detail")
                        .font(TEXT_BASE)
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate()
                })),
        )
        .child(
            mobile::icon_button(t, glyph("ChevronDown"), "Switch project")
                .key("drawer-switch-project")
                .on_press(|s: &mut State| s.overlays.open(PROJECTS)),
        )
        .child(
            crate::phone_recents::focus_on_open(mobile::icon_button(t, glyph("X"), "Close navigation"), !row_on_screen)
                .key("drawer-close")
                .on_press(|s: &mut State| s.close(DRAWER)),
        );
    let section = s.phone.section;
    let terminals = section == Section::Terminals;
    let editors = section == Section::Editors;
    let attention = attention_count(s);
    let tab = |name: &str, label: &str, on: bool| {
        let mut e = row()
            .role("tab")
            .label(label.to_owned())
            .focus_selected(on)
            .grow(1.0)
            .h(44.0)
            .center()
            .radius(22.0)
            .child(icon(glyph(name), 16.0).color(c.foreground));
        if on {
            e = e.fill(c.background);
        }
        e
    };
    let chats_label = if attention == 0 {
        "Chats".to_owned()
    } else {
        let verb = if attention == 1 { "needs" } else { "need" };
        format!("Chats, {attention} {verb} you")
    };
    let mut chats_tab = tab("MessageSquare", &chats_label, section == Section::Chats);
    if attention > 0 {
        chats_tab = chats_tab.child(
            text(phone_shell::attention_pill_text(attention))
                .font(TEXT_XS_SEMIBOLD)
                .color(c.primary_foreground)
                .px(4.0)
                .radius(8.0)
                .fill(c.warning)
                .key("drawer-attention-badge"),
        );
    }
    let tabs = row()
        .key("drawer-tabs")
        .role("tablist")
        .label("Views")
        .mx(8.0)
        .padding(4.0)
        .radius(26.0)
        .fill(c.secondary)
        .child(
            chats_tab
                .key("drawer-tab-chats")
                .on_press(|s: &mut State| s.drawer_section(Section::Chats)),
        )
        .child(
            tab("TerminalSquare", "Terminals", terminals)
                .key("drawer-tab-terminals")
                .on_press(|s: &mut State| s.drawer_section(Section::Terminals)),
        )
        .child(
            tab("FileCode", "Editors", editors)
                .key("drawer-tab-editors")
                .on_press(|s: &mut State| s.drawer_section(Section::Editors)),
        )
        .child(tab("Github", "GitHub", false).on_press(|s: &mut State| {
            s.close(DRAWER);
            s.overlays.open(crate::github::GITHUB_SHEET);
        }));
    let has_query = !s.phone.query.text.trim().is_empty();
    let field = el()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text_input(&s.phone.query, TEXT_BASE)
                .key("phone-chat-search")
                .single_line()
                .align_y(rune::Align::Center)
                .label("Search chats")
                .placeholder("Search chats…".to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w_full()
                .py(10.0)
                .pl(32.0)
                .pr(12.0)
                .radius(22.0)
                .fill(c.secondary)
                .on_edit_menu(|s: &mut State| &mut s.phone.query),
        )
        .child(
            el().absolute(12.0, 15.0)
                .a11y_hidden()
                .child(icon(glyph("Search"), 14.0).color(c.muted_foreground)),
        );
    let mut search = row()
        .key("drawer-search")
        .mx(8.0)
        .mt(12.0)
        .gap(4.0)
        .items_center()
        .child(field);
    if has_query {
        search = search.child(
            mobile::icon_button(t, glyph("X"), "Clear search")
                .key("drawer-clear-search")
                .on_press(|s: &mut State| s.phone.query = rune::TextEdit::new("")),
        );
    }
    let query = s.phone.query.text.trim().to_lowercase();
    let hit = |chat: &&Chat| query.is_empty() || chat.label().to_lowercase().contains(&query);
    let mut list = col()
        .key("drawer-list")
        .role("list")
        .label("Recents")
        .w_full()
        .pt(8.0);
    let catalog = project
        .map(|p| s.session.chats.of_project(&p.id).count())
        .unwrap_or(0)
        + s.session.chats.quick().count();
    // `useChatHistoryEntries` folds each switched conversation before the search filters it.
    let folded = project.map(|p| s.fold_switched(s.session.chats.of_project(&p.id).collect())).unwrap_or_default();
    let recents: Vec<&Chat> = folded.iter().map(|c| &**c).filter(hit).collect();
    let folded_quick = s.fold_switched(s.session.chats.quick().collect());
    let mut quick: Vec<&Chat> = folded_quick.iter().map(|c| &**c).filter(hit).collect();
    quick.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
    // The empty line sits under Recents. It does not replace Quick chats.
    let spaced = !recents.is_empty();
    if recents.is_empty() && quick.is_empty() {
        let words = if catalog == 0 {
            "No chats yet. Start one with the New chat button."
        } else {
            "No chats match this search."
        };
        list = list.child(
            text(words)
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .px(16.0)
                .py(24.0)
                .key("drawer-empty"),
        );
    } else {
        list = list.children(crate::phone_recents::project_groups(s, t, recents));
    }
    // React keeps the heading and its + when no search is set and the group is
    // not already on screen (`!query.trim()` in `MobileRecentsList`). A search
    // that matches no quick chat hides the heading, the same as React.
    if !quick.is_empty() || query.is_empty() {
        let new_quick = mobile::icon_button(t, glyph("Plus"), "New quick chat")
            .key("drawer-new-quick")
            .on_press(|s: &mut State| s.open_new_quick_chat("mobile-drawer-quick"));
        list = list.child(
            mobile::section(t, "Quick chats", Some(new_quick)).mt(if spaced { 12.0 } else { 0.0 }),
        );
        // Newest created first, as the project Recents (`timeKey: 'createdAt'`): reopening a
        // quick chat never moves it.
        for chat in &quick {
            list = list.child(crate::phone_recents::row_view(s, t, chat, false));
        }
    }
    // `ImportChatsButton`: none without a working copy; a read-only server shows it off,
    // with the reason.
    if s.import_target().is_some() {
        let admitted = s.writes_admitted();
        let button = row()
            .key("drawer-import")
            .role("button")
            .label("Import chats")
            .w_full()
            .h(TOUCH + 8.0)
            .px(28.0)
            .gap(16.0)
            .items_center()
            .child(
                icon(glyph("Download"), 16.0)
                    .color(c.foreground)
                    .a11y_hidden(),
            )
            .child(
                text("Import chats")
                    .font(TEXT_BASE_MEDIUM)
                    .color(c.foreground),
            );
        let button = if admitted {
            // The drawer goes first, so the dialog never sits over it.
            button.on_press(|s: &mut State| {
                s.close(crate::DRAWER);
                s.open_import_chats();
            })
        } else {
            button.disabled(true).opacity(0.5)
        };
        list = list.child(ui::write_gate(t, !admitted, button).w_full());
    }
    // The section's primary pill: New chat, New terminal on the Terminals list, Browse files
    // on the Editors list.
    let (pill_key, pill_glyph, pill_label) = match section {
        Section::Terminals => ("drawer-new-terminal", "Plus", "New terminal"),
        Section::Editors => ("drawer-browse-files", "Folder2", "Browse files"),
        Section::Chats => ("drawer-new-chat", "Plus", "New chat"),
    };
    let new_chat = row()
        .h(36.0)
        .px(14.0)
        .gap(8.0)
        .items_center()
        .key(format!("{pill_key}-fill"))
        .radius(6.0)
        // `Button`'s default variant: `bg-primary-fill` (the solid fill white text reads on), not
        // the `primary` text colour.
        .fill(c.primary_fill)
        .child(
            icon(glyph(pill_glyph), 16.0)
                .color(c.primary_foreground)
                .a11y_hidden(),
        )
        .child(
            text(pill_label)
                .font(TEXT_BASE_MEDIUM)
                .color(c.primary_foreground),
        );
    // The pill draws at 36 px; its press area is the 44 px touch floor (React's `::after`
    // hit-slop).
    let new_chat = row()
        .key(pill_key)
        .role("button")
        .label(pill_label)
        .h(TOUCH)
        .items_center()
        .child(new_chat);
    let new_chat = match section {
        Section::Chats => new_chat.on_press(|s: &mut State| s.open_new_chat(None, None, "menu")),
        _ if project.is_none() => new_chat.disabled(true).opacity(0.5),
        Section::Terminals => new_chat.on_press(|s: &mut State| s.drawer_new_terminal()),
        Section::Editors => new_chat.on_press(|s: &mut State| s.drawer_browse_files()),
    };
    let list = match section {
        Section::Terminals => crate::phone_terminals::list(s, t),
        Section::Editors => crate::phone_editors::list(s, t),
        Section::Chats => list,
    };
    let crew_switch = crate::crew::phone_code_switch_row(s, t);
    let footer = row()
        .key("drawer-footer")
        .w_full()
        .h(60.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(
            mobile::icon_button(t, glyph("Settings"), "Settings")
                .key("drawer-settings")
                .on_press(|s: &mut State| {
                    s.close(DRAWER);
                    s.open_settings(None);
                }),
        )
        .child(
            mobile::icon_button(t, glyph("Camera"), "Snapshots")
                .key("drawer-snapshots")
                .on_press(|s: &mut State| s.open_snapshots()),
        )
        .child(git_history_button(
            t,
            project.and_then(|p| p.path.as_deref()),
        ))
        .child(
            mobile::icon_button(t, glyph("CalendarClock"), "Automations")
                .key("drawer-automations")
                .on_press(|s: &mut State| {
                    s.open_automations();
                    s.close(DRAWER);
                }),
        )
        .child(new_chat);
    let host_row = el()
        .w_full()
        .px(8.0)
        .pb(4.0)
        .child(crate::host_switcher_view::row_trigger(s, t, crate::host_switcher::DRAWER_TRIGGER_KEY));
    col()
        .key(DRAWER)
        .role("dialog")
        .label("Navigation")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .offset(s.phone.swipe.offset(), 0.0)
        .fill(c.background)
        .child(swipe_region(head))
        .child(swipe_region(host_row))
        .child(swipe_region(tabs))
        .child(if section == Section::Chats {
            search
        } else {
            el()
        })
        .child(swipe_region(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .children(crate::crew::code_rail_section(s, t, false, true))
                .child(list)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }),
        ))
        .child(swipe_region(crew_switch))
        .child(swipe_region(footer))
        // The drawer is modal, so the toasts (and THIS device's "View only
        // for now" banner under them) draw inside it while it is open.
        .children(
            toasts_in_drawer(s)
                .then(|| crate::device_trust_changes_view::this_device_changes_banner(s, t))
                .flatten(),
        )
        .children(toasts_in_drawer(s).then(|| crate::view::toaster_el(s, t, false)))
        .modal_surface(true, |s: &mut State| s.close(DRAWER))
}

/// A sheet's rows, flush (the sheet body spaces its children 8 px apart).
fn stack(rows: Vec<El>, gap: f32) -> El {
    col().w_full().gap(gap).items_stretch().children(rows)
}

/// The open phone sheets, bottom-most first.
pub fn sheets(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    for key in s.overlays.keys().iter().map(String::as_str) {
        match key {
            MORE => more_sheet(s, t, window, layer),
            PROJECTS => projects_sheet(s, t, window, layer),
            RECENTS => crate::phone_recents::actions_sheet(s, t, window, layer),
            crate::phone_terminal_sheet::TERMINAL_SHEET => {
                crate::phone_terminal_sheet::actions_sheet(s, t, window, layer)
            }
            crate::composer_sheet::ADD_SHEET => {
                crate::composer_sheet::add_sheet(s, t, window, layer)
            }
            ui::chat::agents_tray_sheet::KEY => crate::chat_agents_tray::agents_sheet(s, t, window, layer),
            crate::model_sheet::MODEL_SHEET => crate::model_sheet::model_sheet(s, t, window, layer),
            ui::explorer::FILES => crate::phone_files::files_sheet(s, t, window, layer),
            crate::phone_files::FILE_ACTIONS => {
                crate::phone_files::actions_sheet(s, t, window, layer)
            }
            crate::chat_select::MESSAGE_SHEET => {
                crate::chat_select::message_sheet(s, t, window, layer)
            }
            crate::github::GITHUB_SHEET => {
                sheet(crate::github::GITHUB_SHEET, "GitHub".to_owned(), s)
                    .child(
                        col()
                            .w_full()
                            .h((window.1 * 0.9 - 72.0).max(320.0))
                            .child(crate::github_view::panel(s, t, true, layer)),
                    )
                    .build(t, window, layer);
            }
            // The desktop draws these two as a popover and a menu.
            crate::github::PICKER if window.0 <= ui::shell::PHONE_MAX_WIDTH => {
                crate::github_view::picker_sheet(s, t, window, layer)
            }
            crate::github::ITEM_MENU if window.0 <= ui::shell::PHONE_MAX_WIDTH => {
                crate::github_item_view::item_sheet(s, t, window, layer)
            }
            crate::notes_view::NOTES_SHEET => {
                // The quick chat view draws over the workspace: its chat is the one shown.
                let chat = match &s.new_chat.quick {
                    Some(crate::new_chat::QuickView::Chat(session_id)) => Some(session_id.clone()),
                    _ => crate::view::active_chat_session(s),
                };
                sheet(crate::notes_view::NOTES_SHEET, "Notes".to_owned(), s)
                    .child(crate::notes_view::panel(s, t, chat.as_deref(), true))
                    .build(t, window, layer)
            }
            crate::git::GIT_SHEET => {
                // React's Git sheet is `h-[calc(90dvh-…)]`: taller than the 85dvh default,
                // with the panel filling it and its file list scrolling. On a short window the
                // header and commit box alone exceed that body, so the sheet keeps its own
                // scroll (and the panel its 90 % height) and Commit stays scrollable.
                let fill = window.1 >= 460.0;
                let height = (window.1 * 0.9).max(320.0);
                let git_sheet = sheet(crate::git::GIT_SHEET, "Git changes".to_owned(), s);
                let git_sheet = if fill { git_sheet.height(height).fill() } else { git_sheet };
                git_sheet
                    .child(crate::git_view::phone_panel(s, t, window, layer, fill))
                    .build(t, window, layer);
            }
            _ => {}
        }
    }
}

pub(crate) fn sheet(key: &'static str, title: String, s: &State) -> MobileSheet {
    MobileSheet::new(key, title)
        .open(true)
        .drag(if s.overlays.top() == Some(key) {
            s.phone.drag
        } else {
            SheetDrag::default()
        })
        .on_drag(
            |s: &mut State| &mut s.phone.drag,
            move |s: &mut State| s.close(key),
        )
        .on_close(move |s: &mut State| s.close(key))
}

fn more_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    // A quick chat has no project: no Git, Files, terminal or project settings.
    let project = s.new_chat.quick.is_none();
    let mut rows = vec![mobile::sheet_subtitle(t, &header_subtitle(s).0)];
    if project {
        rows.push(
            mobile::sheet_row(t, glyph("GitBranch"), "Git changes", false)
                .key("more-git")
                .on_press(|s: &mut State| {
                    s.close(MORE);
                    s.open_git_sheet(None);
                }),
        );
        rows.push(
            mobile::sheet_row(t, glyph("FolderOpen"), "Files", false)
                .key("more-files")
                .on_press(|s: &mut State| {
                    s.close(MORE);
                    s.open_files();
                }),
        );
    }
    if crate::view::active_chat_session(s).is_some() {
        rows.push(
            mobile::sheet_row(t, glyph("Note"), "Notes", false)
                .key("more-notes")
                .on_press(|s: &mut State| {
                    s.overlays.close(MORE);
                    s.overlays.open(crate::notes_view::NOTES_SHEET);
                }),
        );
    }
    rows.push(
        mobile::sheet_row(t, glyph("Search"), "Command palette", false).on_press(
            |s: &mut State| {
                s.close(MORE);
                s.open_palette(true);
            },
        ),
    );
    if project {
        rows.push(
            mobile::sheet_row(t, glyph("TerminalSquare"), "New terminal", false)
                .key("more-terminal")
                .on_press(|s: &mut State| {
                    s.close(MORE);
                    s.new_terminal(None);
                }),
        );
        rows.push(
            mobile::sheet_row(t, glyph("Settings"), "Project settings", false)
                .key("more-project-settings")
                .on_press(|s: &mut State| {
                    s.close(MORE);
                    s.open_project_settings(None, None);
                }),
        );
    }
    if let Some(session) = header_chat(s) {
        // `MobileHeaderMoreSheet`'s Reload: a touch has no hover, so a disabled row says why
        // under its label.
        let blocked = s.session.chat.acp.reload_blocked_reason(&session);
        let mut reload = mobile::sheet_row(t, glyph("RefreshCw"), "Reload this chat", false)
            .key("more-reload-chat");
        reload = match blocked {
            Some(reason) => rune::col()
                .key("more-reload-chat-row")
                .w_full()
                .opacity(0.7)
                .child(reload.disabled(true))
                .child(
                    rune::text(reason)
                        .font(ui::type_::TEXT_TOUCH)
                        .color(t.colors.muted_foreground)
                        .wrap()
                        .px(36.0)
                        .pb(8.0),
                ),
            None => reload.on_press(move |s: &mut State| {
                s.close(MORE);
                s.reload_chat(&session);
            }),
        };
        rows.push(reload);
    }
    rows.push(
        mobile::sheet_row(t, glyph("Bug"), "Report a bug", false).on_press(|s: &mut State| {
            s.close(MORE);
            s.open_bug_report();
        }),
    );
    let mut more = sheet(MORE, "Troupe".to_owned(), s).child(stack(rows, 0.0));
    if let Some(close) = close_row(s, t) {
        more = more
            .child(el().w_full().h(0.5).fill(t.colors.border).my(4.0))
            .child(close);
    }
    more.build(t, window, layer);
}

/// The More sheet's last row: Close chat over a chat (a quick chat's view closes, a chat
/// tab goes), else Close tab over any other non-terminal tab, through its guarded close.
fn close_row(s: &State, t: &'static Tokens) -> Option<El> {
    if matches!(s.new_chat.quick, Some(crate::new_chat::QuickView::Chat(_))) {
        return Some(
            mobile::sheet_row(t, glyph("X"), "Close chat", true)
                .key("more-close-chat")
                .on_press(|s: &mut State| {
                    s.close(MORE);
                    s.leave_quick_view("MobileChatShell.closeChat");
                }),
        );
    }
    if s.new_chat.quick.is_some() {
        return None;
    }
    let model::workspace::Reply::Tab(Some(tab)) =
        model::workspace::query(&s.session.workspace.store, model::workspace::Query::GetActiveTab)
    else {
        return None;
    };
    let (label, key) = match tab {
        model::workspace::Tab::AgentChat { .. } => ("Close chat", "more-close-chat"),
        model::workspace::Tab::Terminal { .. } => return None,
        _ => ("Close tab", "more-close-tab"),
    };
    let id = tab.id().to_owned();
    Some(
        mobile::sheet_row(t, glyph("X"), label, true)
            .key(key)
            .on_press(move |s: &mut State| {
                s.close(MORE);
                s.session.workspace.close(&id);
            }),
    )
}

fn projects_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let c = &t.colors;
    let active = s.active_project().map(|p| p.id.clone());
    let mut rows = Vec::new();
    if s.session.projects.store.projects.is_empty() {
        rows.push(
            text("No projects available. Add one to get started.")
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .wrap()
                .w_full()
                .px(12.0)
                .py(16.0)
                .key("sheet-projects-empty"),
        );
    }
    for project in &s.session.projects.store.projects {
        let archived = project.is_archived == Some(true);
        let current = active.as_deref() == Some(project.id.as_str());
        let default = project.is_default == Some(true);
        let ink = if archived {
            c.disabled_foreground
        } else {
            c.foreground
        };
        let mut line = row()
            .key(format!("sheet-project-{}", project.id))
            .role("button")
            .label(project.name.clone())
            .grow(1.0)
            .min_w(0.0)
            .min_h(TOUCH)
            .px(12.0)
            .gap(10.0)
            .items_center()
            .radius(8.0)
            .child(crate::project_icons::view(s, t, project, 16.0))
            .child(
                text(project.name.clone())
                    .font(TEXT_BASE)
                    .color(ink)
                    .grow(1.0)
                    .truncate(),
            );
        if default {
            line = line
                .child(
                    icon(glyph("Home"), 14.0)
                        .color(c.muted_foreground)
                        .a11y_hidden(),
                )
                .child(
                    text("Default")
                        .font(TEXT_BASE)
                        .color(c.muted_foreground),
                );
        }
        if current {
            line = line.fill(c.muted).child(
                text("Current")
                    .font(TEXT_BASE)
                    .color(c.muted_foreground),
            );
        }
        let id = project.id.clone();
        if archived || current {
            line = line.disabled(true);
        } else {
            line = line.on_press(move |s: &mut State| {
                s.close(PROJECTS);
                s.select_project(&id);
            });
        }
        let mut actions = row().gap(4.0).items_center();
        // Project settings act on the active project only, so the gear sits on its row.
        if current {
            let target = project.id.clone();
            actions = actions.child(
                mobile::icon_button(
                    t,
                    glyph("Settings"),
                    &format!("\"{}\" project settings", project.name),
                )
                .on_press(move |s: &mut State| {
                    s.close(PROJECTS);
                    s.open_project_settings(Some(&target), None);
                }),
            );
        }
        // Set as host default: hidden on the default and on a project with no folder (the
        // host would refuse it).
        if !archived && !default && project.path.as_deref().is_some_and(|p| !p.is_empty()) {
            let target = project.id.clone();
            let busy = s.session.sync.defaulting.is_some();
            let setting = s.session.sync.defaulting.as_deref() == Some(project.id.as_str());
            let mut button = mobile::icon_button(
                t,
                glyph("Home"),
                &format!("Set \"{}\" as host default", project.name),
            );
            if setting {
                button = button
                    .disabled(true)
                    .description("Setting as host default…");
            } else if busy {
                button = button.disabled(true).opacity(0.5);
            } else {
                button = button.on_press(move |s: &mut State| s.set_default_project(&target));
            }
            actions = actions.child(button);
        }
        rows.push(
            row()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(line)
                .child(actions),
        );
    }
    sheet(PROJECTS, "Projects".to_owned(), s)
        .child(stack(rows, 2.0))
        .child(el().w_full().h(0.5).fill(c.border).my(4.0))
        .child(
            mobile::sheet_row(t, glyph("Plus"), "Add project", false)
                .key("sheet-add-project")
                .on_press(|s: &mut State| {
                    s.close(PROJECTS);
                    s.close(DRAWER);
                    s.overlays.open(rail::NEW_PROJECT);
                }),
        )
        .build(t, window, layer);
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
