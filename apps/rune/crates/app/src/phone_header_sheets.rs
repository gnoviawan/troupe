//! The sheets the phone header opens: More (`MobileHeaderMoreSheet`) and the projects.

use rune::{El, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::mobile::{self, TOUCH};
use ui::type_::{TEXT_BASE, TEXT_SM};

use crate::phone_header::{header_chat, header_member, header_subtitle};
use crate::phone::{MORE, PROJECTS, glyph, sheet, stack};
use crate::{DRAWER, State, rail};

pub(crate) fn more_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    // A quick chat has no project: no Git, Files, terminal or project settings.
    let project = s.new_chat.quick.is_none();
    let member = header_member(s);
    let under = member.map_or_else(|| header_subtitle(s).0, |m| m.name.clone());
    let mut rows = vec![mobile::sheet_subtitle(t, &under)];
    // A desktop has these on the card over a teammate's chat.
    if let Some(m) = member {
        let (about, id) = (m.id.clone(), m.id.clone());
        rows.push(mobile::sheet_row(t, &i::INFO, &format!("About {}", m.name), false).key("more-about-member").on_press(
            move |s: &mut State| {
                s.close(MORE);
                s.open_about_here(&about);
            },
        ));
        if header_chat(s).is_some_and(|chat| s.crew_home_member(&chat).is_some()) {
            rows.push(mobile::sheet_row(t, &i::ARROW_RIGHT, "Open in Crew", false).key("more-open-in-crew").on_press(
                move |s: &mut State| {
                    s.close(MORE);
                    s.open_in_crew(&id);
                },
            ));
        }
    }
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
    if s.notes_chat().is_some() {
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
        let fork = crate::chat_fork::chat_row(s, t, "more-fork-chat", MORE, &session);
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
        rows.extend(fork);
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

pub(crate) fn projects_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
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
