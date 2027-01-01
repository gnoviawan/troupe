//! The command palette (`CommandPalette.tsx`): a search band over the Pinned, Recent and
//! category groups. The rows are this client's commands; `model::settings::palette` filters
//! and orders them as cmdk does. Running a row saves it to this device's recent commands and
//! a row's pin toggles it in the shared pinned list. Up and Down move the highlight, Return
//! runs it, Escape or a press outside closes the palette.

use model::log_ids::redact_session_id;
use ui::glass::Float as _;
use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use ui::overlay::ModalSurface;
use model::settings::palette::{self, Category, ChatCard, Commands, Event, Heading, QuickChat, Row};
use model::shortcuts::format_key_for_display;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde_json::Value;
use theme::Tokens;
use ui::type_::{TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};

use crate::State;
use crate::keys::Dispatch;
use crate::sync::{Pending, Shared};

pub const KEY: &str = "command-palette";

#[derive(Default)]
pub struct PaletteUi {
    pub query: TextEdit,
    /// The highlighted row and the query it was chosen under: a new query highlights its
    /// first row, as cmdk selects the first item after filtering.
    focus: (usize, String),
    pub lists: Commands,
    /// Opened from the phone shell: the canvas and shortcut menu rows hide, New Project shows.
    phone: bool,
    /// The lists were asked for on this link.
    pub(crate) read: bool,
    /// Each list's read answered on this link; until then a write would replace what
    /// another session saved, so runs and pins wait in `early`.
    recent_ready: bool,
    pins_ready: bool,
    early: Early,
}

/// Runs and pins made before their list's read answered, replayed over what it returns.
#[derive(Default)]
struct Early {
    runs: Vec<String>,
    pins: Vec<String>,
}

impl PaletteUi {
    fn lit(&self, len: usize) -> usize {
        let at = if self.focus.1 == self.query.text { self.focus.0 } else { 0 };
        at.min(len.saturating_sub(1))
    }

    fn set_lit(&mut self, i: usize) {
        self.focus = (i, self.query.text.clone());
    }
}

fn command(id: impl Into<String>, category: Category, label: impl Into<String>, description: impl Into<String>, keywords: &[&str]) -> Row {
    Row {
        id: id.into(),
        category,
        label: label.into(),
        description: Some(description.into()),
        keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
        shortcut: None,
    }
}

impl State {
    /// `getShortcutLabel`: the binding as the Settings page shows it, or None when unbound.
    pub(crate) fn shortcut_label(&self, id: &str) -> Option<String> {
        let shortcut = self.shortcuts.shortcuts.get(id)?;
        let key = shortcut.custom_key.as_deref().unwrap_or(&shortcut.default_key);
        Some(format_key_for_display(key, self.shortcuts.platform)).filter(|l| !l.is_empty())
    }
}

/// The commands `WorkspaceModals` gives the palette on this client, in its order. The browser
/// tab and SSH rows are desktop-app only (`isTauriContext()`).
pub(crate) fn rows(s: &State, phone: bool) -> Vec<Row> {
    use Category::{Navigation, Projects, Tools, Workspace};
    let mut out = vec![command("new-terminal", Workspace, "New terminal", "Open a new shell in the active pane", &["shell", "console", "pty", "workspace"])];
    if let Some(profiles) = s.settings.get("terminalProfiles").as_array() {
        for p in profiles {
            let field = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let (id, name, shell) = (field("id"), field("name"), field("shell"));
            let args = p.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            let line = std::iter::once(if shell.is_empty() { "Default shell" } else { shell.as_str() }).chain(args).collect::<Vec<_>>().join(" ");
            let mut row = command(format!("terminal-profile-{id}"), Workspace, format!("New terminal: {name}"), line, &["profile", "shell", "terminal"]);
            row.keywords.extend([name, shell]);
            out.push(row);
        }
    }
    if phone {
        out.push(command("new-project", Workspace, "New project", "Create a new project workspace", &["project", "create", "new", "workspace", "folder"]));
    }
    let mut chat = command("new-chat", Workspace, "New chat", "Start a new chat in the active pane", &["agent", "ai", "claude", "codex", "prompt", "chat", "new"]);
    chat.shortcut = s.shortcut_label("newTerminal");
    out.push(chat);
    out.push(command("new-quick-chat", Workspace, "New quick chat", "Start a chat that has no project", &["agent", "ai", "chat", "quick", "scratch", "no project", "new"]));
    out.push(command("launch-agent", Workspace, "Launch agent", "Open a CLI agent's TUI in the active pane", &["agent", "ai", "claude", "codex", "gemini", "cursor", "opencode", "cli"]));
    out.push(command("save-snapshot", Workspace, "Save workspace snapshot", "Capture the current workspace layout", &["snapshot", "checkpoint", "layout", "save"]));
    if !phone {
        out.push(command("open-canvas", Workspace, "Open canvas", "Open the project's .figcraft design document as a canvas tab", &["canvas", "figcraft", "design", "drawing", "vector"]));
    }
    if s.shortcuts.platform.desktop {
        let mut browser = command("new-browser-tab", Workspace, "New browser tab", "Open a browser tab in the active pane", &["web", "url", "workspace"]);
        browser.shortcut = s.shortcut_label("newBrowserTab");
        out.push(browser);
    }
    out.push(command("open-project-settings", Navigation, "Project settings", "Configure the active project workspace", &["settings", "project", "configure", "config"]));
    out.push(command("open-app-preferences", Navigation, "App preferences", "Open global application preferences", &["preferences", "prefs", "settings", "app", "global"]));
    out.push(command(
        "open-comu-preferences",
        Navigation,
        "Computer Use settings",
        "Configure Troupe Comu allowed apps, cursor, and system permissions",
        &["comu", "computer use", "desktop", "permissions", "accessibility"],
    ));
    // An archived project can't be switched to (`switchTo` ignores it), so it isn't offered.
    for (index, p) in s.session.projects.store.projects.iter().enumerate().filter(|(_, p)| p.is_archived != Some(true)) {
        let mut keywords = vec!["project".to_owned(), "switch".to_owned(), p.name.clone()];
        keywords.extend(p.path.clone().filter(|path| !path.is_empty()));
        out.push(Row {
            id: format!("project-{}", p.id),
            category: Projects,
            label: p.name.clone(),
            description: Some(p.path.clone().unwrap_or_else(|| "Switch active workspace project".to_owned())),
            keywords: keywords.into_iter().filter(|k| !k.is_empty()).collect(),
            shortcut: (index < 9).then(|| s.shortcut_label(&format!("project-{}", index + 1))).flatten(),
        });
    }
    if s.active_project().is_some() {
        let mut history = command("open-command-history", Tools, "Command history", "Review and reuse recent terminal commands", &["history", "recent", "terminal", "commands", "shell"]);
        history.shortcut = s.shortcut_label("commandHistory");
        out.push(history);
    }
    let mut themes = command("change-color-theme", Tools, "Change color theme", "Preview and apply a UI color theme", &["theme", "color", "appearance", "palette", "dark", "dracula", "nord"]);
    themes.shortcut = s.shortcut_label("colorThemePicker");
    out.push(themes);
    if !phone {
        out.push(command("open-shortcut-menu", Tools, "Open shortcut menu", "View and edit common keyboard shortcuts", &["keyboard", "shortcuts", "hotkeys", "keys"]));
    }
    out.push(command("report-bug", Tools, "Report a bug", "File a GitHub issue with diagnostics and screenshots", &["bug", "report", "issue", "github", "feedback", "diagnostics"]));
    out.extend(crate::palette_launch::ssh_rows(s));
    out.extend(crate::crew::palette_rows::pages(s));
    if crate::client_switch::OFFERED {
        let (id, label) = (crate::client_switch::PALETTE_ID, crate::client_switch::LABEL);
        out.push(command(id, Navigation, label, "Open the classic client on this device", &["classic", "react", "rune", "switch", "client", "experimental", "old"]));
    }
    out
}

/// The rows in the order the list shows them, with the group each sits in: the crew and the chat
/// groups above the commands, as the palette renders them.
fn shown(s: &State) -> Vec<(Heading, Row)> {
    let rows = rows(s, s.palette.phone);
    let crew = crate::crew::palette_rows::found(s, &s.palette.query.text);
    let mut out: Vec<(Heading, Row)> = crew.into_iter().map(|row| (Heading::Crew, row)).collect();
    out.extend(chat_rows(s));
    out.extend(
        palette::groups(&rows, &s.palette.query.text, &s.palette.lists)
            .into_iter()
            .flat_map(|(heading, rows)| rows.into_iter().map(move |r| (heading, r.clone()))),
    );
    out
}

/// `UNTITLED_HOST_TITLE`: what a chat the host has not named is called.
const UNTITLED: &str = "Untitled Chat";
/// A chat row's id prefix: `chat:` opens a project chat, `quick-chat:` a quick chat.
const CHAT: &str = "chat:";
const QUICK_CHAT: &str = "quick-chat:";
/// A chat on another computer, `host-chat:{host}|{chat}`: picking it shows that computer
/// with the chat open. A saved chat of an offline one, `saved-chat:{host}|{chat}`, opens read
/// only.
const HOST_CHAT: &str = "host-chat:";
const SAVED_CHAT: &str = "saved-chat:";
/// The most rows the On other computers group shows.
const OTHER_COMPUTERS_LIMIT: usize = 10;

/// The project whose chats the Chats group searches (`chatsProject`): the active one, never on
/// the phone shell.
fn chats_project(s: &State) -> Option<&model::projects::Project> {
    (!s.palette.phone).then(|| s.active_project()).flatten()
}

/// The branch a chat is found by: none outside git, its worktree's branch in a worktree,
/// else its project's branch. A chat with no project known keeps its worktree's branch.
fn chat_branch(project: Option<&model::projects::Project>, chat: &model::chats::Chat) -> String {
    match project {
        Some(p) if p.client.is_git_repo == Some(false) => String::new(),
        Some(p) if chat.worktree_path.is_none() => p.client.git_branch.clone().unwrap_or_default(),
        _ => chat.worktree_branch.clone().unwrap_or_default(),
    }
}

/// The Chats and Quick chats rows for the query (`CommandPaletteChats`,
/// `CommandPaletteQuickChats`); the description is the meta line under the title.
fn chat_rows(s: &State) -> Vec<(Heading, Row)> {
    let query = &s.palette.query.text;
    let cards: Vec<ChatCard> = chats_project(s)
        .map(|p| {
            s.session.chats
                .of_project(&p.id)
                .map(|c| ChatCard {
                    id: c.session_id.clone(),
                    title: if c.title.is_empty() { UNTITLED.to_owned() } else { c.title.clone() },
                    agent_name: s.shown_agent_name(&crate::composer::Host::Chat(c.session_id.clone())),
                    index_model: c.model_name.clone().filter(|m| !m.is_empty()).or_else(|| c.model_id.clone()),
                    branch: chat_branch(Some(p), c),
                })
                .collect()
        })
        .unwrap_or_default();
    let quick: Vec<QuickChat> = s
        .session.chats
        .list()
        .iter()
        .filter(|c| c.is_quick())
        .map(|c| QuickChat {
            id: c.session_id.clone(),
            title: if c.title.is_empty() { UNTITLED.to_owned() } else { c.title.clone() },
            created_at: c.created_at,
        })
        .collect();
    let (chats, quick) = palette::chat_groups(&cards, &quick, query);
    let row = |id: String, label: &str, meta: &str| Row {
        id,
        category: Category::Workspace,
        label: label.to_owned(),
        description: (!meta.is_empty()).then(|| meta.to_owned()),
        keywords: Vec::new(),
        shortcut: None,
    };
    let meta = |c: &ChatCard| {
        let started_by = s
            .chat_started_by(&c.id)
            .or_else(|| s.session.chats.get(&c.id).and_then(|chat| chat.started_by.as_deref()).and_then(|parent| s.started_by_parent(parent)));
        [c.agent_name.as_deref(), (!c.branch.is_empty()).then_some(c.branch.as_str()), started_by.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let mut out: Vec<(Heading, Row)> = chats.into_iter().map(|c| (Heading::Chats, row(format!("{CHAT}{}", c.id), &c.title, &meta(c)))).collect();
    out.extend(quick.into_iter().map(|q| (Heading::QuickChats, row(format!("{QUICK_CHAT}{}", q.id), &q.title, "Quick chat"))));
    out.extend(other_computer_rows(s, query).into_iter().map(|r| (Heading::OtherComputers, r)));
    out
}

/// The chats on the window's other computers that match the query, in rail order of the
/// computers and best first within each: every chat a reachable computer has loaded, and the
/// chats saved on this device from one that is offline. Nothing without a query.
fn other_computer_rows(s: &State, query: &str) -> Vec<Row> {
    if query.trim().is_empty() || s.fleet.parked.is_empty() {
        return Vec::new();
    }
    let row = |id: String, label: &str, meta: String| Row {
        id,
        category: Category::Workspace,
        label: label.to_owned(),
        description: Some(meta),
        keywords: Vec::new(),
        shortcut: None,
    };
    let mut out = Vec::new();
    for (host, computer) in crate::rail_hosts_view::computers(s) {
        if std::ptr::eq(computer, s) {
            continue;
        }
        let name = crate::rail_hosts_view::computer_label(s, &host);
        if crate::fleet::parked_offline(computer) {
            let cards: Vec<ChatCard> = s
                .offline_chats
                .host_chats(&host)
                .into_iter()
                .map(|c| ChatCard {
                    id: c.chat_id.clone(),
                    title: if c.title.is_empty() { UNTITLED.to_owned() } else { c.title.clone() },
                    agent_name: None,
                    index_model: None,
                    branch: String::new(),
                })
                .collect();
            let (found, _) = palette::chat_groups(&cards, &[], query);
            out.extend(found.into_iter().map(|c| {
                row(format!("{SAVED_CHAT}{host}|{}", c.id), &c.title, format!("{name} · Saved, read only"))
            }));
            continue;
        }
        let chats: Vec<&model::chats::Chat> = computer.session.chats.list().iter().filter(|c| !c.discovered && !c.is_crew()).collect();
        let cards: Vec<ChatCard> = chats
            .iter()
            .map(|c| ChatCard {
                id: c.session_id.clone(),
                title: if c.title.is_empty() { UNTITLED.to_owned() } else { c.title.clone() },
                agent_name: computer.shown_agent_name(&crate::composer::Host::Chat(c.session_id.clone())),
                index_model: c.model_name.clone().filter(|m| !m.is_empty()).or_else(|| c.model_id.clone()),
                branch: chat_branch(c.project_id.as_deref().and_then(|id| computer.project_by_id(id)), c),
            })
            .collect();
        let (found, _) = palette::chat_groups(&cards, &[], query);
        out.extend(found.into_iter().map(|card| {
            let place = chats
                .iter()
                .find(|c| c.session_id == card.id)
                .and_then(|c| c.project_id.as_deref())
                .and_then(|id| computer.project_by_id(id))
                .map_or_else(|| "Quick chat".to_owned(), |p| p.name.clone());
            row(format!("{HOST_CHAT}{host}|{}", card.id), &card.title, format!("{name} · {place}"))
        }));
    }
    out.truncate(OTHER_COMPUTERS_LIMIT);
    out
}

fn glyph(id: &str) -> &'static rune::Icon {
    let name = match id {
        "new-project" => "FolderPlus",
        "new-chat" | "new-quick-chat" | "launch-agent" => "Bot",
        "save-snapshot" => "Save",
        "open-canvas" => "Canvas",
        "new-browser-tab" => "Globe",
        "open-project-settings" => "Settings",
        "open-app-preferences" => "SlidersHorizontal",
        "open-comu-preferences" => "Monitor",
        "open-command-history" => "History",
        "change-color-theme" => "Palette",
        "open-shortcut-menu" => "Keyboard",
        "report-bug" => "Bug",
        "crew-home" => "Users",
        "crew-activity" => "History",
        "crew-schedule" => "CalendarClock",
        "crew-settings" => "SlidersHorizontal",
        "crew-hire" => "UserPlus",
        crate::client_switch::PALETTE_ID => "ArrowRightLeft",
        ssh if ssh.starts_with(crate::palette_launch::SSH) => "Monitor",
        _ => "Terminal",
    };
    theme::icons::named(name).expect("bundled icon")
}

fn item(s: &State, t: &'static Tokens, heading: Heading, r: &Row, index: usize, lit: bool) -> El {
    let c = &t.colors;
    let pinned = s.palette.lists.pinned_command_ids.contains(&r.id);
    let project = r.id.strip_prefix("project-").and_then(|id| s.session.projects.store.projects.iter().find(|p| p.id == id));
    // The three agent commands wear the plain Bot glyph, as React's `CommandPalette` does, not
    // the first agent's own icon.
    let badge = match project {
        Some(p) => crate::project_icons::view(s, t, p, 16.0),
        None => icon(glyph(&r.id), 16.0).color(if lit { c.foreground } else { c.muted_foreground }),
    };
    if matches!(heading, Heading::Crew | Heading::Chats | Heading::QuickChats | Heading::OtherComputers) {
        return chat_item(s, t, r, index, lit);
    }
    let mut words = col().min_w(0.0).shrink().child(text(r.label.clone()).font(TEXT_XS_MEDIUM).color(c.foreground).truncate());
    if let Some(d) = &r.description {
        words = words.child(text(d.clone()).font(TEXT_XS).color(c.muted_foreground).truncate());
    }
    let left = row()
        .min_w(0.0)
        .shrink()
        .gap(10.0)
        .items_center()
        .child(row().size(28.0, 28.0).center().radius(6.0).border(1.0, c.border).fill(c.foreground.alpha(0.03)).a11y_hidden().child(badge))
        .child(words);
    let mut right = row().gap(6.0).items_center();
    if let Some(sc) = &r.shortcut {
        right = right.child(row().a11y_hidden().child(ui::kbd(t, sc.clone())));
    }
    let pin_id = r.id.clone();
    let label = if pinned { format!("Unpin {}", r.label) } else { format!("Pin {}", r.label) };
    let pin_icon = theme::icons::named("Pin").expect("bundled icon");
    // Touch has no hover: the pin shows on every row of the phone palette.
    let show_pin = pinned || lit || s.palette.phone;
    right = right.child(
        row()
            .key("pin")
            .role("button")
            .label(label)
            .size(24.0, 24.0)
            .center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(0.1))
            .opacity(if show_pin { 1.0 } else { 0.0 })
            .child(icon(pin_icon, 13.0).color(if pinned || lit { c.foreground } else { c.muted_foreground }))
            .on_press(move |s: &mut State| s.toggle_pinned(&pin_id)),
    );
    let run_id = r.id.clone();
    let prefix = match heading {
        Heading::Pinned => "pinned:",
        Heading::Recent => "recent:",
        Heading::Crew | Heading::Chats | Heading::QuickChats | Heading::OtherComputers | Heading::Category(_) => "",
    };
    let mut e = row()
        .key(format!("cmd-{prefix}{}", r.id))
        .role("option")
        .focus_selected(lit)
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .radius(8.0)
        .child(left)
        .child(right)
        .on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            if on {
                s.palette.set_lit(index);
            }
        })
        .on_press(move |s: &mut State| {
            s.run_command(&run_id);
        });
    if lit {
        e = e.fill(c.foreground.alpha(0.06));
    }
    e
}

/// A chat row, or a row of the crew with a face for the glyph: the agent glyph in its box, the title, and the branch or "Quick chat" under it.
/// Picking it opens the chat; it is not a command, so it has no pin and no recent entry.
fn chat_item(s: &State, t: &'static Tokens, r: &Row, index: usize, lit: bool) -> El {
    let c = &t.colors;
    let agent = if let Some(face) = crate::crew::palette_rows::face(s, t, &r.id) {
        face
    } else if let Some((host, session)) = r.id.strip_prefix(HOST_CHAT).and_then(|rest| rest.split_once('|')) {
        // The chat's own computer knows its agents.
        match s.fleet.parked.get(host).and_then(|p| Some((p, p.session.chats.get(session)?))) {
            Some((parked, chat)) => crate::rail_live_view::chat_icon(parked, t, chat, c.popover, 14.0, false),
            None => icon(theme::icons::named("MessageSquare").expect("bundled icon"), 14.0).color(c.muted_foreground),
        }
    } else if r.id.starts_with(SAVED_CHAT) {
        icon(theme::icons::named("MessageSquare").expect("bundled icon"), 14.0).color(c.muted_foreground)
    } else {
        let session = r.id.strip_prefix(CHAT).or_else(|| r.id.strip_prefix(QUICK_CHAT)).unwrap_or_default();
        match s.session.chats.get(session) {
            Some(chat) => crate::rail_live_view::chat_icon(s, t, chat, c.popover, 14.0, false),
            None => {
                let data = crate::agent_icons::chat_data(s, session);
                crate::agent_icons::glyph(s, t, &data, 14.0)
            }
        }
    };
    let mut words = col().min_w(0.0).shrink().child(text(r.label.clone()).font(TEXT_XS_MEDIUM).color(c.foreground).truncate());
    if let Some(d) = &r.description {
        words = words.child(text(d.clone()).font(TEXT_XS).color(c.muted_foreground).truncate());
    }
    let run_id = r.id.clone();
    let mut e = row()
        .key(format!("cmd-{}", r.id))
        .role("option")
        .label(r.label.clone())
        .focus_selected(lit)
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .child(row().size(28.0, 28.0).center().radius(6.0).border(1.0, c.border).fill(c.foreground.alpha(0.03)).a11y_hidden().child(agent))
        .child(words)
        .on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            if on {
                s.palette.set_lit(index);
            }
        })
        .on_press(move |s: &mut State| {
            s.run_command(&run_id);
        });
    if lit {
        e = e.fill(c.foreground.alpha(0.06));
    }
    e
}

fn hint(t: &Tokens, keys: &str, label: &str) -> El {
    row()
        .gap(6.0)
        .items_center()
        .child(ui::kbd(t, keys))
        .child(text(label.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground))
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), layer: &mut Vec<El>) {
    if !s.overlays.is_open(KEY) {
        return;
    }
    let c = &t.colors;
    let shown = shown(s);
    let lit = s.palette.lit(shown.len());
    let search = theme::icons::named("Search").expect("bundled icon");
    // Other computers' chats are searched with or without a project open here.
    let placeholder = if chats_project(s).is_some() || !s.fleet.parked.is_empty() {
        "Search commands, projects, chats, settings…"
    } else {
        "Search commands, projects, settings…"
    };
    let field = text_input(&s.palette.query, TEXT_SM)
        .single_line()
        .align_y(rune::Align::Center)
        .key("palette-input")
        .role("combobox")
        .label("Search commands")
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .grow(1.0)
        .py(12.0)
        .no_focus_ring()
        .autofocus()
        .on_submit(|s: &mut State, _tx: &mut Tx| s.palette_key(None))
        .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            let step = match key.key {
                Key::Up => -1,
                Key::Down => 1,
                _ => return false,
            };
            s.palette_key(Some(step));
            true
        })
        .on_edit_menu(|s: &mut State| &mut s.palette.query);
    // `CommandInput`'s band: its hairline turns `focus-ring` while the field has focus.
    let mut band = vec![icon(search, 16.0).color(c.foreground).opacity(0.5).a11y_hidden(), field];
    if phone {
        let x = theme::icons::named("X").expect("bundled icon");
        band.push(
            ui::Button::icon_only(x, "Close command palette", ui::ButtonSize::IconLg)
                .variant(ui::ButtonVariant::Ghost)
                .rest_ink(c.muted_foreground)
                .glyph(20.0)
                .build(t)
                .key("palette-close")
                .on_press(|s: &mut State| s.close(KEY)),
        );
    }
    let band = ui::base::panel_styles::focus_band(t, "palette-band", 49.0, 12.0, band);
    let mut list = col().key("palette-list").role("listbox").label("Commands").w_full().px(4.0).py(4.0).items_stretch();
    if shown.is_empty() {
        list = list.child(row().key("empty").w_full().py(24.0).center().child(text("No commands found.").font(TEXT_SM).color(c.foreground)));
    }
    let mut heading = None;
    let mut group = col();
    for (i, (h, r)) in shown.iter().enumerate() {
        if heading != Some(*h) {
            if heading.is_some() {
                list = list.child(group);
            }
            heading = Some(*h);
            group = col()
                .key(format!("group-{}", h.label()))
                .role("group")
                .label(h.label())
                .items_stretch()
                .child(row().px(10.0).pt(8.0).pb(4.0).child(text(h.label()).font(TEXT_XS_MEDIUM).color(c.muted_foreground)));
        }
        group = group.child(item(s, t, *h, r, i, i == lit));
    }
    if heading.is_some() {
        list = list.child(group);
    }
    let mut card = col()
        .key("palette-panel")
        .role("dialog")
        .label("Command palette")
        .w_full()
        .radius(12.0)
        .clip_rounded(12.0)
        .float_fill(t, c.popover)
        .border(1.0, c.border)
        .child(band)
        .child(col().key("palette-scroll").w_full().max_h(window.1 * 0.52).child(list).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t));
    if !phone {
        card = card.max_w(576.0).child(
            row()
                .key("palette-hints")
                .w_full()
                .h(36.0)
                .px(14.0)
                .gap(14.0)
                .items_center()
                .justify_end()
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(hint(t, "up+down", "Move"))
                .child(hint(t, "enter", "Run"))
                .child(hint(t, "esc", "Close")),
        );
    }
    let card = ui::paint::shadows(card, &t.shadows.elevation_2xl).modal_surface(true, |s: &mut State| s.close(KEY));
    layer.push(el().key("palette-scrim").absolute(0.0, 0.0).w_full().h_full().fill(c.overlay.alpha(0.4)).backdrop_blur(4.0).a11y_hidden());
    let placed = col().key("palette-layer").absolute(0.0, 0.0).w_full().h_full().items_center();
    layer.push(if phone { placed.justify_end().px(12.0).pb(32.0).child(card) } else { placed.pt((window.1 * 0.07).max(ui::shell::caption_height())).child(card) });
}

impl State {
    pub fn open_palette(&mut self, phone: bool) {
        self.palette.query = TextEdit::new("");
        self.palette.focus = (0, String::new());
        self.palette.phone = phone;
        self.read_palette_lists();
        self.overlays.open(KEY);
    }

    /// Up or Down moves the highlight; Return runs the highlighted row.
    pub(crate) fn palette_key(&mut self, step: Option<isize>) {
        let shown = shown(self);
        if shown.is_empty() {
            return;
        }
        let at = self.palette.lit(shown.len());
        match step {
            Some(d) => self.palette.set_lit((at as isize + d).clamp(0, shown.len() as isize - 1) as usize),
            None => {
                let id = shown[at].1.id.clone();
                self.run_command(&id);
            }
        }
    }

    /// `executeCommand`: remember it, close the palette, then run it.
    pub(crate) fn run_command(&mut self, id: &str) -> Dispatch {
        if let Some((host, chat)) = id.strip_prefix(HOST_CHAT).and_then(|rest| rest.split_once('|')) {
            log::info!("[palette] open chat {chat} on {host}", chat = redact_session_id(&chat));
            self.close(KEY);
            self.open_chat_on(host, chat);
            return Dispatch::Handled;
        }
        if let Some((host, chat)) = id.strip_prefix(SAVED_CHAT).and_then(|rest| rest.split_once('|')) {
            log::info!("[palette] read saved chat {chat} from {host}", chat = redact_session_id(&chat));
            self.close(KEY);
            self.read_saved_chat(host, chat);
            return Dispatch::Handled;
        }
        if let Some(chat) = id.strip_prefix(CHAT).or_else(|| id.strip_prefix(QUICK_CHAT)) {
            log::info!("[palette] open chat {chat}", chat = redact_session_id(&chat));
            self.close(KEY);
            self.open_chat(chat);
            return Dispatch::Handled;
        }
        // Nobody pins a teammate or runs them again as a command.
        if crate::crew::palette_rows::is_found(id) {
            log::info!("[palette] open {id}");
            self.close(KEY);
            self.run_crew_row(id);
            return Dispatch::Handled;
        }
        log::info!("[palette] run {id}");
        self.palette.lists.step(Event::AddRecentCommand(id.to_owned()));
        if self.palette.recent_ready {
            self.write_recent();
        } else {
            self.palette.early.runs.push(id.to_owned());
        }
        if id == crate::client_switch::PALETTE_ID {
            // The page is leaving. Closing the palette pops its history entry, and that
            // traversal would cancel the navigation.
            self.switch_to_classic();
            return Dispatch::Handled;
        }
        self.close(KEY);
        match id {
            "new-terminal" => self.new_terminal(None),
            "new-chat" => self.open_new_chat(None, None, "command-palette"),
            "new-quick-chat" => self.open_new_quick_chat("command-palette-quick"),
            "new-project" => self.overlays.open(crate::rail::NEW_PROJECT),
            "open-app-preferences" => self.open_settings(None),
            "open-comu-preferences" => self.open_settings(Some(crate::settings_comu::PAGE)),
            "open-project-settings" => self.open_project_settings(None, None),
            "open-command-history" => self.open_command_history(),
            "change-color-theme" => self.open_theme_picker(),
            "open-shortcut-menu" => self.overlays.open(crate::keys::MENU),
            "save-snapshot" => self.open_create_snapshot(),
            "open-canvas" => self.open_project_canvas(),
            "new-browser-tab" => self.open_browser_tab(None, None),
            "report-bug" => self.open_bug_report(),
            _ => {
                if let Some(project) = id.strip_prefix("project-") {
                    self.select_project(project);
                } else if !self.run_crew_row(id) && !self.run_launch_command(id) {
                    log::warn!("[palette] command {id} has no handler");
                    return Dispatch::Unhandled;
                }
            }
        }
        Dispatch::Handled
    }

    /// The pin on a row: toggles it in the shared pinned list.
    pub(crate) fn toggle_pinned(&mut self, id: &str) {
        log::info!("[palette] pin {id}");
        self.palette.lists.step(Event::TogglePinned(id.to_owned()));
        if self.palette.pins_ready {
            self.write_pins();
        } else {
            self.palette.early.pins.push(id.to_owned());
        }
    }

    fn write_recent(&mut self) {
        let ids = Value::from(self.palette.lists.recent_command_ids.clone());
        let key = self.device_key(palette::RECENT_KEY);
        self.write(palette::RECENT_KEY, ids, Pending::Write(key));
    }

    fn write_pins(&mut self) {
        let ids = Value::from(self.palette.lists.pinned_command_ids.clone());
        self.write_shared(Shared::PinnedCommands, ids);
    }

    /// A new link: the lists are read again the next time the palette opens.
    pub(crate) fn palette_link_reset(&mut self) {
        self.palette.read = false;
        self.palette.recent_ready = false;
        self.palette.pins_ready = false;
    }

    /// `settings/recent-commands` was read (None when it is empty): the saved list, with the
    /// runs made before the read added on top and written back.
    pub(crate) fn recent_commands_loaded(&mut self, value: Option<Value>) {
        let saved = value.and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default();
        self.palette.lists.step(Event::SetRecentCommands(saved));
        let early = std::mem::take(&mut self.palette.early.runs);
        for id in &early {
            self.palette.lists.step(Event::AddRecentCommand(id.clone()));
        }
        self.palette.recent_ready = true;
        if !early.is_empty() {
            self.write_recent();
        }
    }

    /// The recent list could not be read: runs stay on this screen and nothing is written,
    /// so the saved list survives.
    pub(crate) fn recent_commands_unread(&mut self, code: &str) {
        log::warn!("[palette] reading the recent commands failed: {code}; runs are not saved on this link");
        self.palette.early.runs.clear();
    }

    /// `settings/pinned-commands` was read (None when it is empty): the saved list, with the
    /// pins toggled before the read replayed on top and written back.
    pub(crate) fn pinned_commands_loaded(&mut self, value: Option<Value>) {
        let saved = value.and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default();
        self.palette.lists.step(Event::SetPinned(saved));
        let early = std::mem::take(&mut self.palette.early.pins);
        for id in &early {
            self.palette.lists.step(Event::TogglePinned(id.clone()));
        }
        self.palette.pins_ready = true;
        if !early.is_empty() {
            self.write_pins();
        }
    }

    /// The pinned list could not be read: it is never written on this link.
    pub(crate) fn pinned_commands_unread(&mut self, code: &str) {
        log::warn!("[palette] reading the pinned commands failed: {code}; pins are not saved on this link");
        self.palette.early.pins.clear();
    }

    /// Another device changed the pinned list, or the host merged our write with its change
    /// (`useSharedKeySync`): anything but a list of ids is ignored. A change seen while this
    /// client's own write is out waits for that write's reply, which carries the merge.
    pub(crate) fn pinned_commands_changed(&mut self, value: Value) {
        if !self.palette.pins_ready {
            return;
        }
        if let Ok(ids) = serde_json::from_value::<Vec<String>>(value) {
            self.palette.lists.step(Event::SetPinned(ids));
        }
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "palette_computers_tests.rs"]
mod computers_tests;
