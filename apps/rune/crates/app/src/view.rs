//! The shell frame. Desktop: rail | main area | side panel | tool strip (`ShellFrame`). Below
//! the phone breakpoint the phone shell (`phone`) replaces it. Every open overlay mounts in one
//! layer above the frame.

use client::link::Status;
use model::shell_layout::{self, Event as LayoutEvent, Tab};
use rune::{Cx, Drag, El, Phase, Tx, col, el, row, text};
use serde_json::json;
use theme::Tokens;
use theme::icons as i;
use ui::shell::{self, COLLAPSED_RAIL, PHONE_MAX_WIDTH, TOOL_STRIP};
use ui::type_::{mono, sans};

use crate::explorer_host;
use crate::{Edge, Route, State};

const ROOT: &str = "troupe-root";
const RAIL_TOGGLE: &str = "Expand or collapse projects";

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = s.tokens();
    s.zoom.apply(cx);
    ui::overlay::history::sync(s.overlays.depth());
    let size = cx.layout_size(ROOT);
    let phone = size.is_some_and(|[w, _]| w <= PHONE_MAX_WIDTH);
    let window = size.map_or((1280.0, 800.0), |[w, h]| (w, h));
    let root = row().key(ROOT).w_full().h_full().fill(t.colors.background);
    let mut layer = Vec::new();
    if let Some(screen) = crate::first_run_view::screen(s, t, phone, &mut layer) {
        // Onboarding's project step opens the new project modal over its screen.
        crate::rail_forms::build(s, t, &mut layer);
        return ui::overlay::root(root.child(screen), layer);
    }
    if let Route::NotFound(path) = &s.route {
        return root.child(not_found(t, path));
    }
    let root = if phone {
        let main = if s.route == Route::Snapshots { crate::snapshots_view::page(s, t, true) } else { workspace_main(s, t, &mut layer) };
        root.child(crate::phone::frame(s, t, main))
    } else {
        root.children(desktop_frame(s, t, cx, &mut layer))
    };
    crate::rail_menus::build(s, t, &mut layer);
    crate::rail_forms::build(s, t, &mut layer);
    crate::phone::sheets(s, t, window, &mut layer);
    crate::theme_picker::build(s, t, phone, &mut layer);
    crate::palette::build(s, t, phone, window, &mut layer);
    crate::chat_view::layer(s, t, &mut layer);
    crate::keys::build(s, t, window.1, &mut layer);
    crate::term_menu::build(s, t, &mut layer);
    crate::command_history::build(s, t, phone, window.1, &mut layer);
    crate::git_view::dialogs(s, t, &mut layer);
    crate::automations_view::dialogs(s, t, &mut layer);
    crate::automation_editor_view::dialogs(s, t, &mut layer);
    crate::settings_view::build(s, t, phone, window, &mut layer);
    crate::snapshots_view::dialogs(s, t, phone, &mut layer);
    crate::ssh_view::dialogs(s, t, &mut layer);
    crate::bug_report::build(s, t, phone, &mut layer);
    s.browser_layer(t, &mut layer);
    ui::canvas::view::unmount_confirms(s, |s: &State| &s.canvases, |s: &mut State| &mut s.canvases, t, &mut layer);
    s.sync_canvas_slots(cx, phone, !layer.is_empty());
    s.sync_browser_panes(cx, phone);
    layer.push(
        row()
            .key("toaster-layer")
            .pin(None, None, Some(16.0), Some(16.0))
            .child(s.toasts.build_with_action(
                t,
                |id| Box::new(move |s: &mut State| s.toasts.dismiss(id)),
                |id| Some(Box::new(move |s: &mut State| s.run_undo(id)) as Box<dyn Fn(&mut State)>),
            )),
    );
    match crate::shell_bar().filter(|_| !phone) {
        Some(bar) => {
            let bar = bar(s, t, &mut layer);
            ui::overlay::root(col().w_full().h_full().child(bar).child(root.grow(1.0).min_h(0.0)), layer)
        }
        None => ui::overlay::root(root, layer),
    }
}

fn workspace(s: &mut State) -> &mut ui::workspace::Workspace {
    &mut s.workspace
}

fn editors(s: &State) -> &ui::editor::Editors {
    &s.editors
}

fn editors_mut(s: &mut State) -> &mut ui::editor::Editors {
    &mut s.editors
}

/// An editor tab's body: the code editor for its file.
fn editor_body(s: &State, t: &'static Tokens, tab: &model::workspace::Tab) -> Option<El> {
    let model::workspace::Tab::Editor { file_path, .. } = tab else {
        return None;
    };
    ui::viewers::view(s, |s: &State| &s.viewers, |s: &mut State| &mut s.viewers, t, file_path)
        .or_else(|| ui::editor::view(s, editors, editors_mut, t, file_path))
}

fn desktop_frame(
    s: &State,
    t: &'static Tokens,
    cx: &Cx<State>,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let expanded = s.layout.record.rail_expanded;
    let mut parts = vec![rail(s, t, !expanded, s.width(Edge::Rail) as f32, layer)];
    let mut shell_row = row()
        .key("shell-row")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(main_area(s, t, !expanded, cx, layer));
    if s.layout.record.side_panel_visible && s.active_project().is_some() {
        shell_row = shell_row.child(side_panel(s, t, layer));
    }
    parts.push(shell_row.child(tool_strip(s, t)));
    s.measure_panes(cx);
    parts
}

fn rail_toggle(t: &Tokens, expanded: bool) -> El {
    let glyph = if expanded {
        &i::PANEL_LEFT_COLLAPSE
    } else {
        &i::PANEL_LEFT_EXPAND
    };
    shell::rail_button(t, glyph, RAIL_TOGGLE, 28.0, 14.0, false)
        .key("rail-toggle")
        .on_press(move |s: &mut State| {
            s.layout_step(LayoutEvent::SetRailExpanded(json!(!expanded)))
        })
}

/// A drag on a resizable edge: `sign` is +1 when moving right grows the part.
fn resize(edge: Edge, sign: f32) -> impl Fn(&mut State, &mut Drag, &mut Tx) + 'static {
    move |s: &mut State, d: &mut Drag, _tx: &mut Tx| match d.phase {
        Phase::Down => d.data = s.width(edge) as f32,
        Phase::Move => {
            let bounds = match edge {
                Edge::Rail => shell_layout::RAIL_WIDTH,
                Edge::SidePanel => shell_layout::SIDE_PANEL_WIDTH,
            };
            let width = f64::from(d.data + sign * d.dx).clamp(bounds.min, bounds.max);
            s.drag_width = Some((edge, width));
        }
        Phase::Up => {
            let width = s.drag_width.take().map(|(_, w)| w);
            if let Some(width) = width.filter(|_| !d.cancelled()) {
                let event = match edge {
                    Edge::Rail => LayoutEvent::SetRailWidth(json!(width)),
                    Edge::SidePanel => LayoutEvent::SetSidePanelWidth(json!(width)),
                };
                s.layout_step(event);
            }
        }
    }
}

fn rail(s: &State, t: &'static Tokens, collapsed: bool, width: f32, layer: &mut Vec<El>) -> El {
    let width = if collapsed { COLLAPSED_RAIL } else { width };
    let mut nav = col()
        .key("shell-rail")
        .role("navigation")
        .label("Projects")
        .w(width)
        .h_full()
        .clip_rounded(0.0)
        .fill(t.colors.background)
        .child(crate::rail_view::body(s, t, collapsed, (!collapsed).then(|| rail_toggle(t, true)), layer));
    if !collapsed {
        nav = nav.child(
            shell::resize_handle(t, "Resize projects rail")
                .key("rail-resize")
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .on_drag(resize(Edge::Rail, 1.0)),
        );
    }
    nav
}

fn new_tab_button(t: &Tokens) -> El {
    shell::rail_button(t, &i::PLUS, "New tab", 28.0, 14.0, false).key("new-tab")
}

fn main_area(
    s: &State,
    t: &'static Tokens,
    rail_collapsed: bool,
    cx: &Cx<State>,
    layer: &mut Vec<El>,
) -> El {
    if s.route == Route::Snapshots {
        return crate::snapshots_view::page(s, t, false);
    }
    if s.ssh.model.workspace_open && s.ssh_available() {
        return crate::ssh_view::workspace(s, t);
    }
    let start = if rail_collapsed {
        vec![rail_toggle(t, false)]
    } else {
        Vec::new()
    };
    let main = col()
        .key("shell-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border);
    if s.new_chat.quick.is_some() {
        return main
            .child(shell::top_row(t, start, Vec::new()))
            .child(quick_main(s, t, false));
    }
    let shown = s.active_project().filter(|p| s.workspace.project() == Some(p.id.as_str()));
    if let Some(project) = shown {
        let (id, name) = (project.id.clone(), project.name.clone());
        let (launcher_id, launcher_name) = (id.clone(), name.clone());
        let empty = move || crate::composer_view::launcher(s, t, &id, &name);
        let launcher = move || crate::composer_view::launcher(s, t, &launcher_id, &launcher_name);
        let leading = start
            .into_iter()
            .map(|toggle| row().pl(8.0).pr(4.0).h_full().items_center().child(toggle))
            .collect();
        let menus = std::cell::RefCell::new(Vec::new());
        let tab = |tab: &model::workspace::Tab| {
            crate::terminal_view::tab_body(s, t, tab, false)
                .or_else(|| crate::git_history_view::tab_body(s, t, tab, &mut menus.borrow_mut()))
                .or_else(|| crate::chat_view::tab_body(s, t, tab, ui::composer::view::Place::Chat))
                .or_else(|| crate::git_diff::tab_body(s, t, tab))
                .or_else(|| crate::github_item_view::tab_body(s, t, tab, false, &mut menus.borrow_mut()))
                .or_else(|| editor_body(s, t, tab))
                .or_else(|| crate::automations_view::tab_body(s, t, tab, false))
                .or_else(|| s.canvas_tab_body(t, tab, false))
                .or_else(|| s.browser_tab_body(t, tab, false, &mut menus.borrow_mut()))
        };
        let slots = ui::workspace::Slots {
            leading,
            empty: &empty,
            launcher: &launcher,
            new_tab: s.new_tab_spec(),
            tab: &tab,
            title: &|tab: &model::workspace::Tab| {
                crate::terminal_view::tab_title(s, tab)
                    .or_else(|| crate::chat_view::tab_title(s, tab))
                    .or_else(|| s.browser_tab_title(tab))
            },
            badge: &|tab: &model::workspace::Tab| match tab {
                model::workspace::Tab::Git { cwd, .. } => model::git::changed_file_count(&s.git.cache, cwd),
                _ => 0,
            },
            glyph: &|tab: &model::workspace::Tab| match tab {
                model::workspace::Tab::AgentChat { session_id, .. } => {
                    let data = crate::agent_icons::chat_data(s, session_id);
                    Some(crate::agent_icons::view(s, t, &data, 12.0))
                }
                _ => None,
            },
            dark: true,
        };
        let view = ui::workspace::view(&s.workspace, workspace, t, cx, slots, layer);
        layer.extend(menus.into_inner());
        return main.child(view);
    }
    col()
        .key("shell-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .child(shell::top_row(t, start, vec![new_tab_button(t).on_press(|s: &mut State| s.open_new_chat(None, None, "menu"))]))
        .child(
            col()
                .key("workspace-main")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .center()
                .child(main_body(s, t)),
        )
}

/// The web client's `NotFound` page, which replaces the whole shell.
fn not_found(t: &'static Tokens, path: &str) -> El {
    col()
        .key("not-found")
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .child(
            text("404")
                .font(mono(60.0, 700.0, 60.0))
                .color(t.colors.primary)
                .role("heading")
                .mb(16.0),
        )
        .child(
            text("Page not found")
                .font(sans(20.0, 400.0, 28.0))
                .color(t.colors.foreground)
                .mb(8.0),
        )
        .child(
            text(path.to_owned())
                .font(mono(14.0, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .mb(24.0),
        )
        .child(
            ui::Button::new("Return to Workspace")
                .size(ui::ButtonSize::Sm)
                .build(t)
                .key("return-to-workspace")
                .on_press(|s: &mut State| s.route = Route::Workspace),
        )
}

/// The main area's content: the launcher greeting for the active project, or what stands in
/// for it while the link is not up.
fn main_body(s: &State, t: &'static Tokens) -> El {
    let note = |line: String| {
        text(line)
            .font(sans(13.0, 400.0, 20.0))
            .color(t.colors.muted_foreground)
    };
    if let Some(project) = s.active_project() {
        return crate::composer_view::launcher(s, t, &project.id, &project.name);
    }
    match &s.status {
        Status::Halted { code, message } => note(format!(
            "The server refused this client ({code}): {message}"
        )),
        _ if s.server.is_empty() => note("No server: set TROUPE_SERVER_URL".to_owned()),
        Status::Live if s.projects.store.is_loaded => note("No projects yet".to_owned()),
        Status::Reconnecting { .. } => note(format!("Reconnecting to {}", s.server)),
        _ => note(format!("Connecting to {}", s.server)),
    }
}

fn close_panel(s: &mut State) {
    s.layout_step(LayoutEvent::SetSidePanelVisible(json!(false)));
}

fn side_panel(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let project = s
        .active_project()
        .map(|p| p.id.as_str())
        .unwrap_or_default();
    let tab = s.layout.tab(project);
    let close = shell::rail_button(t, &i::X, "Close panel", 28.0, 13.0, false)
        .key("close-panel")
        .on_press(close_panel);
    let (mut actions, body) = match tab {
        Tab::Explorer => {
            let actions = ui::explorer::header_actions(s, explorer_host::get, explorer_host::lens, t, layer);
            ui::explorer::layer(s, explorer_host::get, explorer_host::lens, t, explorer_host::hooks(), layer);
            (actions, ui::explorer::view(s, explorer_host::get, explorer_host::lens, t, explorer_host::hooks()))
        }
        Tab::Changes => (crate::git_view::header_actions(s, t, layer), crate::git_view::changes_panel(s, t, false)),
        Tab::Github => (Vec::new(), crate::github_view::panel(s, t, false, layer)),
    };
    actions.push(close);
    col()
        .key("side-panel")
        .role("complementary")
        .label("Side panel")
        .w(s.width(Edge::SidePanel) as f32)
        .h_full()
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .child(shell::panel_header(t, tab.label(), actions))
        .child(body)
        .child(
            shell::resize_handle(t, "Resize side panel")
                .key("side-panel-resize")
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .on_drag(resize(Edge::SidePanel, -1.0)),
        )
}

/// `handleView`: a strip button opens its view, or hides the panel when that view is open.
fn toggle_view(s: &mut State, tab: Tab) {
    let Some(project) = s.active_project().map(|p| p.id.clone()) else {
        return;
    };
    let visible = s.layout.record.side_panel_visible;
    let open = visible && s.layout.tab(&project) == tab;
    if !open {
        s.layout_step(LayoutEvent::SetLastColumnTab(project, json!(tab)));
    }
    if open || !visible {
        s.layout_step(LayoutEvent::SetSidePanelVisible(json!(!open)));
    }
}

/// The Changes button's count of changed files (`ToolStrip`'s git badge).
fn changes_badge(s: &State, tab: Tab) -> Option<u64> {
    let cwd = s.git_cwd().filter(|_| tab == Tab::Changes)?;
    let count = model::git::changed_file_count(&s.git.cache, &cwd) as u64;
    (count > 0).then_some(count)
}

fn tool_strip(s: &State, t: &'static Tokens) -> El {
    let project = s.active_project();
    let has_path = project.is_some_and(|p| p.path.is_some());
    let visible = s.layout.record.side_panel_visible;
    let selected = project.map(|p| s.layout.tab(&p.id));
    let glyph = |tab: Tab| match tab {
        Tab::Explorer => &i::FOLDER2,
        Tab::Changes => &i::GIT_BRANCH,
        Tab::Github => &i::GITHUB,
    };
    let views = Tab::ALL.map(|tab| {
        shell::tool_button(
            t,
            glyph(tab),
            tab.label(),
            visible && selected == Some(tab),
            !has_path,
            changes_badge(s, tab),
        )
        .key(format!("tool-strip-{}", tab.label().to_lowercase()))
        .on_press(move |s: &mut State| toggle_view(s, tab))
    });
    col()
        .key("tool-strip")
        .role("toolbar")
        .label("Tools")
        .w(TOOL_STRIP)
        .h_full()
        .items_center()
        .pt(6.0)
        .pb(8.0)
        .gap(4.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .children(views)
        .child(el().grow(1.0).w_full().window_drag())
        .child(
            shell::tool_button(t, &i::TERMINAL, "New terminal", false, project.is_none() || s.terms.host.is_none(), None)
                .key("tool-strip-terminal")
                .on_press(|s: &mut State| s.new_terminal(None)),
        )
        .child(shell::connection_lamp(t, s.status == Status::Live))
}

/// The quick chat view (`QuickChatMain`): the launcher of a new quick chat, or the quick chat
/// it started.
fn quick_main(s: &State, t: &'static Tokens, phone: bool) -> El {
    let main = col().key("quick-chat-main").grow(1.0).w_full().min_h(0.0);
    if let Some(tab) = s.quick_chat_tab() {
        let place = if phone { ui::composer::view::Place::Phone } else { ui::composer::view::Place::Chat };
        return main.children(crate::chat_view::tab_body(s, t, &tab, place));
    }
    if phone {
        main.child(crate::composer_view::launcher_phone(s, t, crate::new_chat::QUICK, ""))
    } else {
        main.child(crate::composer_view::launcher(s, t, crate::new_chat::QUICK, ""))
    }
}

/// The phone launcher over the active pane's tab (New chat), with its close control.
fn phone_launcher_overlay(s: &State, t: &'static Tokens, project: &model::projects::Project) -> El {
    let pane = s.workspace.tree().active_pane_id.clone();
    let close = ui::mobile::icon_button(t, &theme::icons::X, "Close agent launcher")
        .key(format!("agent-launcher-close-{pane}"))
        .pin(None, Some(8.0), Some(8.0), None)
        .on_press(|s: &mut State| {
            s.workspace.hide_launcher();
        });
    col()
        .key(ui::workspace::launcher_key(&pane))
        .role("dialog")
        .label("Agent launcher")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(crate::composer_view::launcher_phone(s, t, &project.id, &project.name))
        .child(close)
}

/// The main area under the phone header.
/// The phone's main area shows the active pane's chat when its active tab is one (a chat the
/// launcher just started, say); otherwise the launcher.
fn active_chat_tab(s: &State) -> Option<&model::workspace::Tab> {
    active_phone_tab(s).filter(|tab| matches!(tab, model::workspace::Tab::AgentChat { .. }))
}

/// The visible project's active pane's active tab.
fn active_phone_tab(s: &State) -> Option<&model::workspace::Tab> {
    s.workspace.record()?;
    if s.workspace.project() != s.active_project().map(|p| p.id.as_str()) {
        return None;
    }
    let pane = &s.workspace.tree().active_pane_id;
    let leaf = model::workspace::leaves(s.workspace.root()).into_iter().find(|l| &l.id == pane)?;
    leaf.tabs
        .iter()
        .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
}

fn workspace_main(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    if s.new_chat.quick.is_some() {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(quick_main(s, t, true));
    }
    if let Some(project) = s.active_project()
        && s.workspace.launcher_pane().is_some_and(|pane| *pane == s.workspace.tree().active_pane_id)
        && active_phone_tab(s).is_some()
    {
        return col()
            .key("workspace-main")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(phone_launcher_overlay(s, t, project));
    }
    // An issue or PR the GitHub sheet opened.
    if let Some(tab @ model::workspace::Tab::GithubItem { .. }) = active_phone_tab(s)
        && let Some(body) = crate::github_item_view::tab_body(s, t, tab, true, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Terminal { terminal_id, .. }) = active_phone_tab(s)
        && let Some(body) = crate::terminal_view::tab_body(s, t, tab, true)
    {
        // `MobileChatShell`: the key bar shows under a terminal this client runs.
        let mut main = col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
        if s.terms.sessions.get(terminal_id).is_some() {
            main = main.child(crate::term_keys::bar(s, t, terminal_id));
        }
        return main;
    }
    // A file the Files sheet opened.
    if let Some(tab @ model::workspace::Tab::Editor { .. }) = active_phone_tab(s)
        && let Some(body) = editor_body(s, t, tab)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Automations { .. }) = active_phone_tab(s)
        && let Some(body) = crate::automations_view::tab_body(s, t, tab, true)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Canvas { .. }) = active_phone_tab(s)
        && let Some(body) = s.canvas_tab_body(t, tab, true)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab @ model::workspace::Tab::Browser { .. }) = active_phone_tab(s)
        && let Some(body) = s.browser_tab_body(t, tab, true, layer)
    {
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).child(body);
    }
    if let Some(tab) = active_chat_tab(s) {
        let body = crate::chat_view::tab_body(s, t, tab, ui::composer::view::Place::Phone);
        return col().key("workspace-main").grow(1.0).w_full().min_h(0.0).children(body);
    }
    if let Some(project) = s.active_project() {
        return col()
            .key("workspace-main")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(crate::composer_view::launcher_phone(s, t, &project.id, &project.name));
    }
    col().key("workspace-main").grow(1.0).w_full().min_h(0.0).center().child(main_body(s, t))
}
