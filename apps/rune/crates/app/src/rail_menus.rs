//! The rail's menus and confirms: the project row's context menu with its "Move to group"
//! submenu, the colour swatches, the Projects header's `+` menu, the group row's menu, the chat
//! row's "More actions" menu, and the delete confirms (`ProjectContextMenuContent`,
//! `ColorPickerPopover`, `AddProjectMenu`, `GroupContextMenuContent`, `RailChatMenu`,
//! `ProjectSidebar`'s `ConfirmDialog`s, `ChatDeleteConfirmDialog`).

use ui::overlay::ModalSurface;
use model::chats::Chat;
use model::prefs::ClientFields;
use model::projects::{Event as ProjectEvent, GroupUpdates, ProjectUpdates};
use rune::{El, Tx, col, el, row, text};
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant, Dialog, DialogKind, Menu, MenuItem, at_anchor, at_point};
use ui::type_::sans;
use ui::{Button, ButtonVariant};

use crate::State;
use crate::rail::*;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// Every rail overlay that is open, pushed onto `layer`.
pub fn build(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    project_menu(s, t, layer);
    group_menu(s, t, layer);
    chat_menu(s, t, layer);
    folder_menu(s, t, layer);
    colour_picker(s, t, layer);
    confirms(s, t, layer);
}

fn project_menu(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let Some(project) = s
        .rail
        .project
        .as_ref()
        .and_then(|id| s.session.projects.store.projects.iter().find(|p| p.id == *id))
    else {
        return;
    };
    if !s.overlays.is_open(PROJECT_MENU) {
        return;
    }
    let id = project.id.clone();

    // `ArchivedProjectContextMenuContent`: an archived row gets Restore and Delete only.
    if project.is_archived == Some(true) {
        let restore_id = id.clone();
        let menu = Menu::new(PROJECT_MENU)
            .width(192.0)
            .at(s.rail.at)
            .placement(ui::overlay::Placement::BottomEnd)
            .open(true)
            .item(MenuItem::new("Restore").icon(glyph("RotateCcw")).on_select(
                move |s: &mut State| {
                    s.close(PROJECT_MENU);
                    s.restore_project(&restore_id);
                },
            ))
            .item(
                MenuItem::new("Delete")
                    .icon(glyph("Trash2"))
                    .destructive()
                    .on_select(|s: &mut State| {
                        s.open_from_menu(PROJECT_MENU, DELETE_PROJECT);
                    }),
            )
            .on_close(|s: &mut State| s.close(PROJECT_MENU));
        let _ = menu.build(t, layer, el());
        return;
    }

    let git = project.client.is_git_repo.unwrap_or(false);
    let groups = &s.session.projects.store.groups;
    let current = groups
        .iter()
        .find(|g| g.project_ids.contains(&id))
        .map(|g| g.id.clone());
    let mut moves = Menu::new(MOVE_MENU)
        .width(192.0)
        .open(s.overlays.is_open(MOVE_MENU))
        // Resting on another row of the project menu closes it (one submenu at a time).
        .on_close(|s: &mut State| s.close(MOVE_MENU))
        .item({
            let id = id.clone();
            MenuItem::new("No group (root)")
                .checked(current.is_none())
                .on_select(move |s: &mut State| {
                    s.group_step(ProjectEvent::MoveProjectToGroup(id.clone(), None, None));
                    s.close(PROJECT_MENU);
                })
        });
    for group in groups {
        let (id, gid) = (id.clone(), group.id.clone());
        moves = moves.item(
            MenuItem::new(group.name.clone())
                .checked(current.as_deref() == Some(&group.id))
                .on_select(move |s: &mut State| {
                    s.group_step(ProjectEvent::MoveProjectToGroup(
                        id.clone(),
                        Some(gid.clone()),
                        None,
                    ));
                    s.close(PROJECT_MENU);
                }),
        );
    }
    let for_project = id.clone();
    moves = moves.separator().item(
        MenuItem::new("Create new group…")
            .icon(glyph("FolderPlus"))
            .on_select(move |s: &mut State| {
                s.rail.group_for = Some(for_project.clone());
                s.open_from_menu(PROJECT_MENU, NEW_GROUP);
            }),
    );
    let (rename_id, colour_id, archive_id, settings_id) =
        (id.clone(), id.clone(), id.clone(), id.clone());
    let (worktree_id, switch_id) = (id.clone(), id.clone());
    let admitted = s.writes_admitted();
    let new_worktree = MenuItem::new(if git {
        "New worktree"
    } else {
        "New worktree (no git repo)"
    })
    .icon(glyph("GitBranch"))
    .disabled(!git || !admitted)
    .on_select(move |s: &mut State| {
        s.close(PROJECT_MENU);
        s.open_new_worktree(&worktree_id);
    });
    // `WriteGate`: on a read-only server the item says why it is off.
    let new_worktree = if git && !admitted { new_worktree.help(ui::base::READ_ONLY_SERVER_REASON) } else { new_worktree };

    // `ProjectContextMenuContent`'s shell radio group: detected shells only, checked when the
    // project's stored shell is the path, the name, or the path's basename.
    let wanted_shell = project.client.default_shell.clone();
    let shells = s.shells();
    let current_shell = wanted_shell.as_deref().and_then(|wanted| {
        shells
            .iter()
            .find(|shell| {
                wanted == shell.path
                    || wanted == shell.name
                    || shell.path.rsplit(['\\', '/']).next() == Some(wanted)
            })
            .map(|shell| shell.path.clone())
    });
    let shell_item = (!shells.is_empty()).then(|| {
        let mut detected = Menu::new(SHELL_MENU)
            .width(192.0)
            .open(s.overlays.is_open(SHELL_MENU))
            .on_close(|s: &mut State| s.close(SHELL_MENU));
        for shell in shells {
            let path = shell.path.clone();
            let project_id = id.clone();
            let label = if shell.display_name.is_empty() { shell.name.clone() } else { shell.display_name.clone() };
            detected = detected.item(
                MenuItem::new(label)
                    .checked(current_shell.as_deref() == Some(shell.path.as_str()))
                    .on_select(move |s: &mut State| {
                        s.close(PROJECT_MENU);
                        s.projects_step(ProjectEvent::UpdateProject(
                            project_id.clone(),
                            ProjectUpdates {
                                client: ClientFields {
                                    default_shell: Some(path.clone()),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        ));
                        s.projects_step(ProjectEvent::PersistProjectPrefs);
                    }),
            );
        }
        MenuItem::new("Default shell")
            .icon(glyph("Terminal"))
            .submenu(detected)
            .on_select(|s: &mut State| s.overlays.open(SHELL_MENU))
    });

    let mut menu =
        Menu::new(PROJECT_MENU)
            .width(224.0)
            .at(s.rail.at)
            // Without a press point it is the row's "More actions" dropdown.
            .placement(ui::overlay::Placement::BottomEnd)
            .open(true)
            .item(MenuItem::new("Settings").icon(glyph("Settings")).on_select(
                move |s: &mut State| {
                    s.close(PROJECT_MENU);
                    s.open_project_settings(Some(&settings_id), None);
                },
            ))
            .item(MenuItem::new("Rename").icon(glyph("Edit")).on_select_tx(
                move |s: &mut State, tx: &mut Tx| {
                    s.close(PROJECT_MENU);
                    s.start_rename(Paint::Project(rename_id.clone()), tx);
                },
            ))
            .item(
                MenuItem::new("Change color")
                    .icon(glyph("Palette"))
                    .on_select(move |s: &mut State| {
                        s.rail.paint = Some(Paint::Project(colour_id.clone()));
                        s.open_from_menu(PROJECT_MENU, COLOUR);
                    }),
            );
    if let Some(shell_item) = shell_item {
        menu = menu.item(shell_item);
    }
    let menu = menu
            .item(
                MenuItem::new("Move to group")
                    .icon(glyph("Folder"))
                    .submenu(moves)
                    .on_select(|s: &mut State| s.overlays.open(MOVE_MENU)),
            );
    // A chat folder lives in the shared sidebar layout: offered once the record is read.
    let menu = if s.session.sidebar.shown().is_some() {
        let folder_project = id.clone();
        menu.item(MenuItem::new("New chat folder").icon(glyph("FolderPlus")).on_select_tx(move |s: &mut State, tx: &mut Tx| {
            s.close(PROJECT_MENU);
            s.create_chat_folder(&folder_project, None, tx);
        }))
    } else {
        menu
    };
    let menu = menu
            .separator()
            .item(
                MenuItem::new("Switch worktree…")
                    .icon(glyph("GitBranch"))
                    .disabled(!git)
                    .on_select(move |s: &mut State| {
                        s.close(PROJECT_MENU);
                        s.open_worktree_switcher(&switch_id);
                    }),
            )
            .item(new_worktree)
            .item(MenuItem::new("Archive").icon(glyph("Archive")).on_select(
                move |s: &mut State| {
                    s.close(PROJECT_MENU);
                    s.archive_project(&archive_id);
                },
            ))
            .item(
                MenuItem::new("Delete")
                    .icon(glyph("Trash2"))
                    .destructive()
                    .on_select(|s: &mut State| {
                        s.open_from_menu(PROJECT_MENU, DELETE_PROJECT);
                    }),
            )
            .on_close(|s: &mut State| s.close(PROJECT_MENU));
    let _ = menu.build(t, layer, el());
}

fn group_menu(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let Some((gid, _)) = s.rail.group.clone() else {
        return;
    };
    if !s.overlays.is_open(GROUP_MENU) {
        return;
    }
    let Some(group) = s.session.projects.store.groups.iter().find(|g| g.id == gid) else {
        return;
    };

    // `GroupContextMenuContent`'s Add project submenu: every non-archived project is a
    // checkbox, and Import project picks a folder straight away.
    let mut add = Menu::new(GROUP_ADD_MENU)
        .width(192.0)
        .open(s.overlays.is_open(GROUP_ADD_MENU))
        .on_close(|s: &mut State| s.close(GROUP_ADD_MENU));
    for project in s.session.projects.store.projects.iter().filter(|p| p.is_archived != Some(true)) {
        let project_id = project.id.clone();
        let target = gid.clone();
        let in_group = group.project_ids.contains(&project.id);
        add = add.item(
            MenuItem::new(project.name.clone())
                .checked(in_group)
                .on_select(move |s: &mut State| {
                    let target = (!in_group).then(|| target.clone());
                    // React keeps the submenu open after a checkbox flip.
                    s.group_step(ProjectEvent::MoveProjectToGroup(project_id.clone(), target, None));
                }),
        );
    }
    let import_group = gid.clone();
    add = add.separator().item(
        MenuItem::new("Import project…")
            .icon(glyph("FolderPlus"))
            .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                s.close(GROUP_MENU);
                s.browse_folder(crate::new_project::PickFor::GroupImport(import_group.clone()), tx);
            }),
    );

    let (rename, colour, keep, all) = (gid.clone(), gid.clone(), gid.clone(), gid.clone());
    let menu = Menu::new(GROUP_MENU)
        .width(224.0)
        .at(s.rail.at)
        .item(
            MenuItem::new("Rename group")
                .icon(glyph("Edit"))
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    s.close(GROUP_MENU);
                    s.start_rename(Paint::Group(rename.clone()), tx);
                }),
        )
        .item(
            MenuItem::new("Change color")
                .icon(glyph("Palette"))
                .on_select(move |s: &mut State| {
                    s.rail.paint = Some(Paint::Group(colour.clone()));
                    s.open_from_menu(GROUP_MENU, COLOUR);
                }),
        )
        .item(
            MenuItem::new("Add project")
                .icon(glyph("Plus"))
                .submenu(add)
                .on_select(|s: &mut State| s.overlays.open(GROUP_ADD_MENU)),
        )
        .separator()
        .item(
            MenuItem::new("Delete group (keep projects)")
                .icon(glyph("Trash2"))
                .on_select(move |s: &mut State| {
                    s.open_from_menu(GROUP_MENU, DELETE_GROUP);
                    s.rail.group = Some((keep.clone(), false));
                }),
        )
        .item(
            MenuItem::new("Delete group and all projects")
                .icon(glyph("Trash2"))
                .destructive()
                .on_select(move |s: &mut State| {
                    s.open_from_menu(GROUP_MENU, DELETE_GROUP);
                    s.rail.group = Some((all.clone(), true));
                    s.rail.group_members = s.group_members(&all);
                }),
        )
        .on_close(|s: &mut State| s.close(GROUP_MENU));
    let _ = menu.build(t, layer, el());
}

/// A chat the user can rename (a host local alias): a project chat or a quick chat. An older
/// (legacy no-project) chat is read-only.
pub(crate) fn can_rename(chat: &Chat) -> bool {
    chat.is_quick() || chat.project().is_some()
}

/// The chat row's menu, opened from its "More actions" button (a dropdown under it) or a
/// secondary press (at the pointer).
fn chat_menu(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let Some(chat) = s.menu_row() else {
        return;
    };
    if !s.overlays.is_open(CHAT_MENU) {
        return;
    }
    let reference = chat_reference(s, &chat);
    let cwd = chat.cwd.clone().filter(|c| !c.is_empty());
    // A quick or older chat has no project pane: no split, no terminal there.
    let project = chat.project().map(str::to_owned);
    // Project and quick chats take a local title (`rename_session`); React's project and quick
    // lists pass `onRename`, the read-only Older list does not.
    let rename = (can_rename(&chat) && !s.chat_archived(&chat.session_id)).then(|| (chat.session_id.clone(), chat.label().to_owned()));
    let (id_copy, id) = (chat.session_id.clone(), chat.session_id.clone());
    let (split_id, reveal_cwd, terminal_cwd, copy_cwd) = (chat.session_id.clone(), cwd.clone(), cwd.clone(), cwd.clone());
    let mut menu = Menu::new(CHAT_MENU)
        .width(224.0)
        .at(s.rail.at)
        .placement(ui::overlay::Placement::BottomEnd)
        .open(true)
        .item({
            // `ReloadChatMenuItem`: disabled with its reason as the hint.
            let blocked = s.session.chat.acp.reload_blocked_reason(&chat.session_id);
            let reload = chat.session_id.clone();
            let item = MenuItem::new("Reload this chat").icon(glyph("RefreshCw")).disabled(blocked.is_some()).on_select(move |s: &mut State| {
                s.close(CHAT_MENU);
                s.reload_chat(&reload);
            });
            match blocked {
                Some(reason) => item.help(reason),
                None => item,
            }
        });
    if project.is_some() {
        menu = menu.item(MenuItem::new("Open in split").icon(glyph("Columns2")).on_select(move |s: &mut State| {
            s.close(CHAT_MENU);
            s.open_chat_in_split(&split_id);
        }));
    }
    if crate::thread_window::supported() {
        let pop = id.clone();
        menu = menu.item(
            MenuItem::new("Open in new window").icon(glyph("PopOut")).on_select(move |s: &mut State| {
                s.close(CHAT_MENU);
                s.pop_out_chat(&pop);
            }),
        );
    }
    // An archived chat offers Unarchive in place of pin and move.
    // The peek omits pin, move and archive, as React passes no `arrange` for a peek row.
    let arrange = (!s.rail.menu_from_peek)
        .then(|| project.as_deref().and_then(|p| s.chat_arrange(p, &chat.session_id)))
        .flatten();
    if arrange.as_ref().is_some_and(|a| a.archived) {
        let id = chat.session_id.clone();
        menu = menu.separator().item(MenuItem::new("Unarchive").icon(glyph("ArchiveRestore")).on_select(move |s: &mut State| {
            s.close(CHAT_MENU);
            s.archive_chat(&id, false);
        }));
    }
    // Pin and move (shared sidebar layout): a project chat once the record is read.
    if let Some(arrange) = arrange.filter(|a| !a.archived) {
        let pid = project.clone().unwrap_or_default();
        let (pin_p, pin_c) = (pid.clone(), chat.session_id.clone());
        let (up_p, up_c) = (pid.clone(), chat.session_id.clone());
        let (down_p, down_c) = (pid.clone(), chat.session_id.clone());
        let (reset_p, reset_c) = (pid, chat.session_id.clone());
        let pinned = arrange.pinned;
        menu = menu
            .separator()
            .item(MenuItem::new(if pinned { "Unpin" } else { "Pin" }).icon(glyph("Pin")).on_select(move |s: &mut State| {
                s.close(CHAT_MENU);
                s.pin_chat(&pin_p, &pin_c, !pinned);
            }))
            .item(MenuItem::new("Move up").icon(glyph("ArrowUp")).disabled(!arrange.can_move_up).on_select(move |s: &mut State| {
                s.close(CHAT_MENU);
                s.move_chat(&up_p, &up_c, -1);
            }))
            .item(MenuItem::new("Move down").icon(glyph("ArrowDown")).disabled(!arrange.can_move_down).on_select(
                move |s: &mut State| {
                    s.close(CHAT_MENU);
                    s.move_chat(&down_p, &down_c, 1);
                },
            ));
        if arrange.placed && !arrange.pinned {
            menu = menu.item(MenuItem::new("Reset position").icon(glyph("RotateCcw")).on_select(move |s: &mut State| {
                s.close(CHAT_MENU);
                s.reset_chat_position(&reset_p, &reset_c);
            }));
        }
        menu = menu.item(move_to_folder(
            s,
            &chat.session_id,
            project.as_deref().unwrap_or_default(),
            &arrange,
        ));
        let archive_c = chat.session_id.clone();
        menu = menu.item(MenuItem::new("Archive").icon(glyph("Archive")).on_select(move |s: &mut State| {
            s.close(CHAT_MENU);
            s.archive_chat(&archive_c, true);
        }));
    }
    menu = menu.separator();
    if let Some(project) = project {
        menu = menu.item(
            MenuItem::new("Open terminal here")
                .icon(glyph("Terminal"))
                .disabled(cwd.is_none())
                .on_select(move |s: &mut State| {
                    s.close(CHAT_MENU);
                    if let Some(cwd) = &terminal_cwd
                        && s.open_terminal_at(&project, cwd.clone()) == crate::worktree_switcher::TerminalOpen::NoPane
                    {
                        s.toast_error("No active pane", "Open a pane first, then try again.");
                    }
                }),
        );
    }
    let menu = menu
        .item(
            MenuItem::new("Open in file explorer")
                .icon(glyph("FolderOpen"))
                .disabled(cwd.is_none())
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    s.close(CHAT_MENU);
                    if let Some(cwd) = &reveal_cwd {
                        s.reveal_in_file_manager(cwd, tx);
                    }
                }),
        )
        .item(
            MenuItem::new("Copy path")
                .icon(glyph("Copy"))
                .disabled(cwd.is_none())
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    s.close(CHAT_MENU);
                    if let Some(cwd) = &copy_cwd {
                        s.copy_path(cwd, tx);
                    }
                }),
        )
        .separator()
        .item(
            MenuItem::new("Copy chat reference")
                .icon(glyph("Copy"))
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(reference.clone());
                    s.close(CHAT_MENU);
                    s.toasts.push(
                        s.now,
                        ui::overlay::ToastKind::Success,
                        "Chat reference copied",
                        Some(&id),
                    );
                }),
        )
        .item(
            MenuItem::new("Copy chat ID")
                .icon(glyph("Hash"))
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(id_copy.clone());
                    s.close(CHAT_MENU);
                    s.toasts.push(
                        s.now,
                        ui::overlay::ToastKind::Success,
                        "Chat ID copied",
                        Some(&id_copy),
                    );
                }),
        )
        .separator();
    let menu = match rename {
        Some((rename, shown)) => menu.item(MenuItem::new("Rename").icon(glyph("Edit")).on_select_tx(move |s: &mut State, tx: &mut Tx| {
            s.close(CHAT_MENU);
            s.start_chat_rename(&rename, &shown, tx);
        })),
        None => menu,
    };
    let menu = menu
        .item(
            MenuItem::new("Delete chat")
                .icon(glyph("Trash2"))
                .destructive()
                .on_select(|s: &mut State| {
                    let (chat, row) = (s.rail.chat.clone(), s.rail.chat_row.clone());
                    s.open_from_menu(CHAT_MENU, DELETE_CHAT);
                    (s.rail.chat, s.rail.chat_row) = (chat, row);
                }),
        )
        .on_close(|s: &mut State| s.close(CHAT_MENU));
    let _ = menu.build(t, layer, el());
}

/// `formatChatReference`: a labeled plain-text block another agent can read the chat from;
/// `chat` is the row the user chose, as its list shows it.
/// The chat menu's "Move to folder" submenu: No folder and the project's folders, checked where
/// the chat is, then New folder (which files it into a new folder and opens its name).
fn move_to_folder(
    s: &State,
    chat_id: &str,
    project_id: &str,
    arrange: &crate::rail_arrange::Arrange,
) -> MenuItem {
    let mut moves = Menu::new(CHAT_FOLDER_MOVE_MENU)
        .width(192.0)
        .open(s.overlays.is_open(CHAT_FOLDER_MOVE_MENU))
        .on_close(|s: &mut State| s.close(CHAT_FOLDER_MOVE_MENU));
    if !arrange.folders.is_empty() {
        let none = chat_id.to_owned();
        moves = moves.item(
            MenuItem::new("No folder")
                .checked(arrange.folder_id.is_none())
                .on_select(move |s: &mut State| {
                    s.close(CHAT_MENU);
                    s.file_chat(&none, None);
                }),
        );
        for (folder, name) in &arrange.folders {
            let (chat, folder_id) = (chat_id.to_owned(), folder.clone());
            moves = moves.item(
                MenuItem::new(name.clone())
                    .checked(arrange.folder_id.as_deref() == Some(folder))
                    .on_select(move |s: &mut State| {
                        s.close(CHAT_MENU);
                        s.file_chat(&chat, Some(&folder_id));
                    }),
            );
        }
        moves = moves.separator();
    }
    let (chat, project) = (chat_id.to_owned(), project_id.to_owned());
    moves = moves.item(
        MenuItem::new("New folder")
            .icon(glyph("FolderPlus"))
            .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                s.close(CHAT_MENU);
                s.create_chat_folder(&project, Some(&chat), tx);
            }),
    );
    MenuItem::new("Move to folder")
        .icon(glyph("Folder"))
        .submenu(moves)
        .on_select(|s: &mut State| s.overlays.open(CHAT_FOLDER_MOVE_MENU))
}

/// A chat folder row's menu, from its "More actions" button or a secondary press: Rename, then
/// Delete folder (its chats go back to the project's list).
fn folder_menu(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let Some(folder) = s.rail.folder.clone() else {
        return;
    };
    if !s.overlays.is_open(CHAT_FOLDER_MENU)
        || s.session
            .sidebar
            .shown()
            .is_none_or(|l| !l.folders.contains_key(&folder))
    {
        return;
    }
    let (rename, remove) = (folder.clone(), folder);
    let menu = Menu::new(CHAT_FOLDER_MENU)
        .width(192.0)
        .at(s.rail.at)
        .placement(ui::overlay::Placement::BottomEnd)
        .open(true)
        .item(MenuItem::new("Rename").icon(glyph("Edit")).on_select_tx(
            move |s: &mut State, tx: &mut Tx| {
                s.close(CHAT_FOLDER_MENU);
                s.start_rename(Paint::Folder(rename.clone()), tx);
            },
        ))
        .separator()
        .item(
            MenuItem::new("Delete folder")
                .icon(glyph("Trash2"))
                .destructive()
                .on_select(move |s: &mut State| {
                    s.close(CHAT_FOLDER_MENU);
                    s.remove_chat_folder(&remove);
                }),
        )
        .on_close(|s: &mut State| s.close(CHAT_FOLDER_MENU));
    let _ = menu.build(t, layer, el());
}

pub fn chat_reference(s: &State, chat: &Chat) -> String {
    let session_id = chat.session_id.as_str();
    let title = chat
        .label()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut lines = vec![
        format!("Troupe chat: {title}"),
        format!("Chat ID: {session_id}"),
    ];
    if let Some(pid) = chat.project() {
        let name = s.session.projects.store.projects.iter().find(|p| p.id == pid).map(|p| p.name.split_whitespace().collect::<Vec<_>>().join(" "));
        let id = one_line(pid);
        match name.filter(|n| !n.is_empty()) {
            Some(name) => lines.push(format!("Project: {name} (ID {id})")),
            None => lines.push(format!("Project: ID {id}")),
        }
    }
    // `resolveChatReference`: the live session's folder, then the index's.
    let live = s.session.chat.acp.sessions.get(session_id).and_then(|l| l.rest.get("cwd")).and_then(serde_json::Value::as_str);
    let indexed = s.session.chat.acp.session_index.iter().find(|e| e.get("id").and_then(serde_json::Value::as_str) == Some(session_id)).and_then(|e| e.get("cwd")).and_then(serde_json::Value::as_str);
    if let Some(cwd) = [live, indexed, chat.cwd.as_deref()].into_iter().flatten().find(|c| !c.is_empty()) {
        lines.push(format!("Folder: {}", one_line(cwd)));
    }
    lines.push("Read it with the Troupe read_chat tool.".to_owned());
    lines.join("\n")
}

/// `oneLine`: a line break in a folder or id stays on its line, so it never starts a line
/// such as a second `Chat ID:` an agent follows.
fn one_line(value: &str) -> String {
    value.replace('\r', "\\r").replace('\n', "\\n")
}

/// `ColorPickerPopover`: "Select Color" over nine 24 px swatches on a `card` panel, at the
/// context menu's point; the current colour wears a 2 px ring.
fn colour_picker(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let Some(paint) = &s.rail.paint else {
        return;
    };
    if !s.overlays.is_open(COLOUR) {
        return;
    }
    let c = &t.colors;
    let current = match paint {
        Paint::Project(id) => s
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| p.id == *id)
            .map(|p| p.color.clone()),
        Paint::Group(id) => s
            .session.projects
            .store
            .groups
            .iter()
            .find(|g| g.id == *id)
            .and_then(|g| g.color.clone()),
        Paint::Chat(_) | Paint::Folder(_) => None,
    }
    .unwrap_or_else(|| "blue".to_owned());
    let swatches = COLOURS.map(|colour| {
        let fill = ui::shell::project_color(t, colour);
        let mut dot = el()
            .key(format!("swatch-{colour}"))
            .role("button")
            .label(colour)
            .size(24.0, 24.0)
            .radius(12.0)
            .fill(fill);
        if current == colour {
            dot = dot.child(
                el().key("ring")
                    .absolute(-4.0, -4.0)
                    .size(32.0, 32.0)
                    .radius(16.0)
                    .border(2.0, fill)
                    .a11y_hidden(),
            );
        }
        let paint = paint.clone();
        dot.on_press(move |s: &mut State| {
            s.recolour(&paint, colour);
            s.close(COLOUR);
        })
    });
    let panel = col()
        .key("colour-picker-panel")
        .role("dialog")
        .label("Select Color")
        .padding(13.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            text("Select Color")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .mb(8.0),
        )
        .child(row().gap(8.0).children(swatches))
        .modal_surface(true, |s: &mut State| s.close(COLOUR));
    let panel = ui::paint::shadows(panel, &t.shadows.elevation_lg);
    match s.rail.at {
        Some(at) => at_point(COLOUR, at, panel, layer),
        // Opened from the project row's "More actions" dropdown: under that button.
        None => at_anchor(PROJECT_MENU_TRIGGER, ui::overlay::Placement::BottomEnd, 4.0, panel, layer),
    }
}

fn confirms(s: &State, t: &Tokens, layer: &mut Vec<El>) {
    let project = s
        .rail
        .project
        .as_ref()
        .and_then(|id| s.session.projects.store.projects.iter().find(|p| p.id == *id));
    if let Some(project) = project.filter(|_| s.overlays.is_open(DELETE_PROJECT)) {
        let id = project.id.clone();
        ConfirmDialog::new(
            DELETE_PROJECT,
            "Delete project",
            format!(
                "Delete \"{}\"? This action cannot be undone.",
                project.name
            ),
        )
        .variant(ConfirmVariant::Danger)
        .confirm_label("Delete")
        .open(true)
        .on_cancel(|s: &mut State| s.close(DELETE_PROJECT))
        .on_confirm(move |s: &mut State| {
            s.close(DELETE_PROJECT);
            // The prefs go once the host has dropped it: a busy refusal keeps the project.
            s.delete_project(&id);
        })
        .build(t, layer);
    }
    let group =
        s.rail.group.as_ref().and_then(|(id, all)| {
            Some((s.session.projects.store.groups.iter().find(|g| g.id == *id)?, *all))
        });
    if let Some((group, all)) = group.filter(|_| s.overlays.is_open(DELETE_GROUP)) {
        let message = if all {
            // The projects by name, so a swap for another one (the same count) shows too.
            let names: Vec<&str> = s
                .rail
                .group_members
                .iter()
                .filter_map(|id| s.session.projects.store.projects.iter().find(|p| p.id == *id).map(|p| p.name.as_str()))
                .collect();
            format!(
                "Delete the group folder \"{}\" and {}? This action cannot be undone.",
                group.name,
                group_projects_phrase(&names)
            )
        } else {
            format!(
                "Delete the group folder \"{}\"? Projects inside this group will be moved to the root folder list.",
                group.name
            )
        };
        let id = group.id.clone();
        ConfirmDialog::new(DELETE_GROUP, "Delete group folder", message)
            .variant(ConfirmVariant::Danger)
            .confirm_label("Delete")
            .open(true)
            .on_cancel(|s: &mut State| s.close(DELETE_GROUP))
            .on_confirm(move |s: &mut State| {
                let now = s.group_members(&id);
                if all && now != s.rail.group_members {
                    // The group changed since the confirm opened: show its projects now, ask again.
                    log::info!("[rail] group {id} changed while its delete was open; asking again");
                    s.rail.group_members = now;
                    return;
                }
                s.close(DELETE_GROUP);
                s.group_step(ProjectEvent::RemoveGroup(id.clone(), all));
            })
            .build(t, layer);
    }
    let chat = s.menu_row();
    if let Some(chat) = chat.as_deref().filter(|_| s.overlays.is_open(DELETE_CHAT)) {
        let id = chat.session_id.clone();
        let scope = crate::rail_delete::delete_scope(chat, s.rail.delete_from_recents);
        let (title, message) = crate::rail_delete::delete_copy(chat, scope);
        let cancel = Button::new("Cancel")
            .variant(ButtonVariant::Outline)
            .build(t)
            .key("cancel")
            .on_press(|s: &mut State| s.close(DELETE_CHAT));
        let delete = Button::new("Delete")
            .variant(ButtonVariant::Destructive)
            .build(t)
            .key("confirm")
            .on_press(move |s: &mut State| {
                s.close(DELETE_CHAT);
                s.delete_chat(&id, scope);
            });
        Dialog::new(DELETE_CHAT, title)
            .kind(DialogKind::Alert)
            .description(message)
            .footer(cancel)
            .footer(delete)
            .open(true)
            .on_close(|s: &mut State| s.close(DELETE_CHAT))
            .build(t, layer);
    }
}

/// The Projects header's fold menu (`RailFoldMenu`): Collapse all, Expand all and Focus mode,
/// on the shared sidebar layout; `None` before that record is read.
pub fn fold_menu(s: &State, t: &Tokens, layer: &mut Vec<El>, trigger: El) -> Option<El> {
    let focus = s.session.sidebar.shown()?.focus_mode;
    let menu = Menu::new(crate::rail::FOLD_MENU)
        .width(160.0)
        .placement(ui::overlay::Placement::BottomEnd)
        .open(s.overlays.is_open(crate::rail::FOLD_MENU))
        .item(MenuItem::new("Collapse all").icon(glyph("ChevronsDownUp")).on_select(|s: &mut State| {
            s.close(crate::rail::FOLD_MENU);
            s.fold_all_projects(true);
        }))
        .item(MenuItem::new("Expand all").icon(glyph("Eye")).on_select(|s: &mut State| {
            s.close(crate::rail::FOLD_MENU);
            s.fold_all_projects(false);
        }))
        .separator()
        .item(MenuItem::new("Focus mode").checked(focus).on_select(move |s: &mut State| {
            s.close(crate::rail::FOLD_MENU);
            s.set_focus_mode(!focus);
        }));
    Some(menu.on_close(|s: &mut State| s.close(crate::rail::FOLD_MENU)).build(
        t,
        layer,
        trigger.on_press(|s: &mut State| s.overlays.open(crate::rail::FOLD_MENU)),
    ))
}

/// The `+` in the Projects header and its menu (`AddProjectMenu`), anchored under it.
pub fn add_menu(s: &State, t: &Tokens, layer: &mut Vec<El>, trigger: El) -> El {
    let import = s.import_target().is_some();
    let mut menu = Menu::new(ADD_MENU)
        .width(145.0)
        .placement(ui::overlay::Placement::BottomEnd)
        .open(s.overlays.is_open(ADD_MENU))
        .item(
            MenuItem::new("New project")
                .icon(glyph("Plus"))
                .on_select(|s: &mut State| s.open_from_menu(ADD_MENU, NEW_PROJECT)),
        )
        .item(
            MenuItem::new("New folder group")
                .icon(glyph("FolderPlus"))
                .on_select(|s: &mut State| s.open_from_menu(ADD_MENU, NEW_GROUP)),
        );
    if import {
        // `WriteGate`: importing writes to the host, so a read-only server shows the item off
        // with the reason.
        let admitted = s.writes_admitted();
        let item = MenuItem::new("Import chats")
            .icon(glyph("Download"))
            .disabled(!admitted)
            .on_select(|s: &mut State| {
                s.close(ADD_MENU);
                s.open_import_chats();
            });
        let item = if admitted { item } else { item.help(ui::base::READ_ONLY_SERVER_REASON) };
        menu = menu.separator().item(item);
    }
    menu.on_close(|s: &mut State| s.close(ADD_MENU)).build(
        t,
        layer,
        trigger.on_press(|s: &mut State| s.overlays.open(ADD_MENU)),
    )
}

impl State {
    fn recolour(&mut self, paint: &Paint, colour: &str) {
        match paint {
            Paint::Project(id) => self.projects_step(ProjectEvent::UpdateProject(
                id.clone(),
                model::projects::ProjectUpdates {
                    color: Some(colour.to_owned()),
                    ..Default::default()
                },
            )),
            Paint::Group(id) => self.group_step(ProjectEvent::UpdateGroup(
                id.clone(),
                GroupUpdates {
                    color: Some(colour.to_owned()),
                    ..Default::default()
                },
            )),
            Paint::Chat(_) | Paint::Folder(_) => {}
        }
    }

    /// Opens a project row's context menu at the pointer.
    pub fn open_project_menu(&mut self, id: &str, at: rune::PointerPress) {
        self.rail.project = Some(id.to_owned());
        self.rail.at = Some(at);
        self.overlays.open(PROJECT_MENU);
    }

    /// Opens a project row's menu under its "More actions" button.
    pub fn open_project_dropdown(&mut self, id: &str) {
        self.rail.project = Some(id.to_owned());
        self.rail.at = None;
        self.overlays.open(PROJECT_MENU);
    }

    pub fn open_group_menu(&mut self, id: &str, at: rune::PointerPress) {
        self.rail.group = Some((id.to_owned(), false));
        self.rail.at = Some(at);
        self.overlays.open(GROUP_MENU);
    }

    /// Opens a chat row's menu under its "More actions" button; `row` is the row as its list
    /// rendered it. `from_peek` is a row of the collapsed rail's chat peek.
    pub fn open_chat_dropdown(&mut self, row: &Chat, from_peek: bool) {
        self.rail.chat = Some(row.session_id.clone());
        self.rail.chat_row = Some(row.clone());
        self.rail.menu_from_peek = from_peek;
        self.rail.at = None;
        self.overlays.open(CHAT_MENU);
    }

    /// Opens a chat folder row's menu at a secondary press, or under its "More actions" button.
    pub fn open_folder_menu(&mut self, id: &str, at: Option<rune::PointerPress>) {
        self.rail.folder = Some(id.to_owned());
        self.rail.at = at;
        self.overlays.open(CHAT_FOLDER_MENU);
    }

    /// Opens a chat row's menu at a secondary press.
    pub fn open_chat_menu(&mut self, row: &Chat, at: rune::PointerPress, from_peek: bool) {
        self.rail.chat = Some(row.session_id.clone());
        self.rail.chat_row = Some(row.clone());
        self.rail.menu_from_peek = from_peek;
        self.rail.at = Some(at);
        self.overlays.open(CHAT_MENU);
    }
}

#[cfg(test)]
#[path = "rail_menus_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rail_submenus_tests.rs"]
mod submenu_tests;

impl State {
    /// A group's projects, in its order (empty when the group is gone).
    pub(crate) fn group_members(&self, group: &str) -> Vec<String> {
        self.session.projects.store.groups.iter().find(|g| g.id == group).map(|g| g.project_ids.clone()).unwrap_or_default()
    }
}

/// `groupProjectsPhrase`: "its project Alpha", "its 2 projects (Alpha, Beta)", or "no projects".
pub(crate) fn group_projects_phrase(names: &[&str]) -> String {
    match names {
        [] => "no projects".to_owned(),
        [one] => format!("its project {one}"),
        many => format!("its {} projects ({})", many.len(), many.join(", ")),
    }
}
