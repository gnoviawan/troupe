//! The phone's frame and its header (`MobileShellHeader`): the drawer button, the title and the
//! project line, the chats that need you, New chat and More.

use model::phone_shell::{self, Isolation};
use rune::{El, col, el, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::mobile::{self, TOUCH};
use ui::type_::{TEXT_XS_SEMIBOLD, sans};

use crate::phone::{PROJECTS, drawer, glyph};
use crate::{DRAWER, State};

/// What the header and the drawer describe (`useChatIsolationContext`): the chat on screen's
/// own project, worktree and branch once its session is known; otherwise the active project,
/// with the drawer also following the Workspace-switcher pick.
pub(crate) struct Place {
    /// The header's project name (the chat's project, else the active one).
    name: Option<String>,
    pub(crate) isolation: Isolation,
    /// The chat's worktree folder, for the header subtitle.
    worktree_path: Option<String>,
}

pub(crate) fn place(s: &State, drawer: bool) -> Place {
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
    // Crew's pages, its groups and a chat apart have a header of their own, with its way back.
    let apart = crate::crew::apart_head(s, t);
    if apart.is_some() || s.code_crew_heads_phone() {
        let drawer = s.overlays.is_open(DRAWER).then(|| drawer(s, t));
        return col().w_full().h_full().children(apart).child(main).children(drawer);
    }
    let attention = attention_count(s);
    let folded = attention > 0 && width <= phone_shell::NARROW_WIDTH;
    // A teammate's chat is about them. Which folder they work in says nothing to the user.
    let member = header_member(s);
    let under = match member {
        Some(m) => text(m.job.clone()).key("phone-member-job").font(sans(15.0, 400.0, 20.0)).color(t.colors.muted_foreground).single_line().truncate(),
        None => {
            let (line, label) = header_subtitle(s);
            mobile::header_subtitle(t, &line, &label).key("phone-project-line").on_press(|s: &mut State| s.overlays.open(PROJECTS))
        }
    };
    let header = row()
        .key("phone-header")
        .w_full()
        .h(mobile::HEADER)
        .items_center()
        .px(12.0)
        .gap(4.0)
        .child(menu_button(t, attention, folded).mr(4.0))
        .children(member.map(|m| crate::crew::avatar(s, m, 28.0, ui::crew_face::Motion::Ambient).key("phone-member-face").mr(4.0)))
        .child(mobile::header_title(t, &header_title(s), under))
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
pub(crate) fn header_subtitle(s: &State) -> (String, String) {
    if s.new_chat.quick.is_some() {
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
pub(crate) fn attention_count(s: &State) -> usize {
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
        .radius(6.0)
        .fill(c.warning.alpha(0.1))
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
    mobile::icon_button(t, glyph("ChatEdit"), "New chat")
        .key("phone-new-chat")
        .on_press(|s: &mut State| s.open_new_chat(None, None, "menu"))
}

/// `MobileChatShell`'s `headerTitle`: a chat shows its own title ("Agent Chat" before it has
/// one), a file its name, a Git History tab "Git History" and the launcher "New chat".
/// Everything else reads "Troupe".
fn header_title(s: &State) -> String {
    if let Some(tab) = s.quick_chat_tab() {
        return crate::chat_view::tab_title(s, &tab).unwrap_or_else(|| "Agent Chat".to_owned());
    }
    let tree = s.session.workspace.tree();
    if s.new_chat.quick.is_some() || s.session.workspace.launcher_pane() == Some(&tree.active_pane_id) {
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
        model::workspace::Reply::Tab(None) if s.active_project().is_some() => "New chat".to_owned(),
        _ => "Troupe".to_owned(),
    }
}

/// The crew member whose chat the header is over, their own or their work elsewhere. The launcher
/// lies over the chat, and nothing opens somebody who left.
pub(crate) fn header_member(s: &State) -> Option<&model::crew::CrewMemberView> {
    let launcher = s.new_chat.quick.is_none()
        && s.session.workspace.launcher_pane() == Some(s.session.workspace.tree().active_pane_id.as_str());
    header_chat(s).filter(|_| !launcher).and_then(|id| s.crew_chat_member(&id).filter(|_| s.crew.past_member(&id).is_none()))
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
