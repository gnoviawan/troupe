//! The SSH host library (`SSHHostsView`, `SSHHostRow`): search, group sections, tags,
//! the host menu, and "Open another session" when a host already has a session.

use ui::overlay::FieldMenu as _;
use model::ssh::library::{self, HostSection};
use model::ssh::{Profile, Status};
use rune::{El, Key, KeyEvent, PointerPress, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::ssh::{HOST_MENU, HOST_MENU_TRIGGER};
use crate::ssh_view::glyph;

/// The Hosts tab: search, sections, and the empty library.
pub fn hosts_view(s: &State, t: &'static Tokens) -> El {
    if s.ssh.model.profiles.is_empty() {
        return empty_library(t);
    }
    let c = &t.colors;
    let matched: Vec<Profile> = s
        .ssh
        .model
        .profiles
        .iter()
        .filter(|p| library::matches_host_query(p, &s.ssh.query.text))
        .cloned()
        .collect();
    let sections = library::group_hosts(&matched);
    let query = s.ssh.query.text.trim().to_owned();
    let mut list = col().key("ssh-host-list").w_full().gap(24.0);
    if sections.is_empty() {
        list = list.child(
            col()
                .w_full()
                .py(48.0)
                .items_center()
                .gap(8.0)
                .role("status")
                .child(
                    text(format!("No hosts match “{query}”."))
                        .font(sans(14.0, 400.0, 20.0))
                        .color(c.foreground),
                )
                .child(
                    Button::new("Show all hosts")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .key("ssh-show-all-hosts")
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            s.ssh.query = TextEdit::default();
                            tx.focus("ssh-host-search".to_owned(), false);
                        }),
                ),
        );
    }
    for section in &sections {
        list = list.child(section_block(s, t, section));
    }
    let toolbar = search_bar(s, t);
    col()
        .key("ssh-hosts")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(toolbar.w_full().max_w(880.0).px(24.0).py(12.0)),
        )
        .child(
            col()
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .items_center()
                        .child(list.w_full().max_w(880.0).px(16.0).pt(16.0).pb(24.0)),
                ),
        )
}

fn empty_library(t: &'static Tokens) -> El {
    let c = &t.colors;
    col()
        .key("ssh-hosts")
        .grow(1.0)
        .w_full()
        .center()
        .padding(24.0)
        .gap(16.0)
        .child(icon(glyph("Server"), 22.0).color(c.muted_foreground))
        .child(text("No hosts yet").font(sans(16.0, 600.0, 24.0)).color(c.foreground).role("heading"))
        .child(
            text("Add a server to open a terminal on it from Troupe, or import the hosts in your ~/.ssh/config.")
                .font(sans(13.0, 400.0, 20.0))
                .color(c.muted_foreground)
                .w(360.0),
        )
        .child(
            row()
                .gap(8.0)
                .child(Button::new("New host").size(ButtonSize::Sm).icon(glyph("Plus")).build(t).key("ssh-add-host").on_press(|s: &mut State| s.ssh_edit_host(None)))
                .child(
                    Button::new("Import ~/.ssh/config")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .icon(glyph("Download"))
                        .build(t)
                        .key("ssh-import")
                        .on_press(|s: &mut State| s.ssh_import()),
                ),
        )
}

fn search_bar(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let query = s.ssh.query.text.clone();
    let input = text_input(&s.ssh.query, sans(13.0, 400.0, 20.0))
        .single_line()
        .align_y(rune::Align::Center)
        .key("ssh-host-search")
        .role("searchbox")
        .label("Search hosts")
        .placeholder(
            "Search by name, address, group or tag".to_owned(),
            c.muted_foreground,
        )
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(36.0)
        .on_edit_menu(|s: &mut State| &mut s.ssh.query)
        .on_input_key(|s: &mut State, key, tx| match key.key {
            Key::Escape if !s.ssh.query.text.is_empty() => {
                s.ssh.query = TextEdit::default();
                true
            }
            Key::Down => {
                if let Some(id) = visible_host_ids(s).into_iter().next() {
                    tx.focus(format!("ssh-connect-{id}"), false);
                }
                true
            }
            _ => false,
        });
    let trailing = if query.is_empty() {
        ui::kbd(t, "/").help("Press / to search")
    } else {
        ui::quiet_icon_button(t, glyph("X"), "Clear search", 24.0, 12.0)
            .key("ssh-search-clear")
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.ssh.query = TextEdit::default();
                tx.focus("ssh-host-search".to_owned(), false);
            })
    };
    let addresses = Button::new(if s.ssh.model.show_addresses {
        "Hide addresses"
    } else {
        "Show addresses"
    })
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .icon(glyph(if s.ssh.model.show_addresses {
        "EyeOff"
    } else {
        "Eye"
    }))
    .build(t)
    .key("ssh-toggle-addresses")
    .on_press(|s: &mut State| s.ssh.model.toggle_show_addresses());
    row()
        .key("ssh-hosts-toolbar")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            row()
                .grow(1.0)
                .min_w(192.0)
                .h(36.0)
                .px(12.0)
                .gap(8.0)
                .items_center()
                .radius(8.0)
                .border(1.0, c.border)
                .fill(c.background)
                .child(
                    icon(glyph("Search"), 14.0)
                        .color(c.muted_foreground)
                        .a11y_hidden(),
                )
                .child(input)
                .child(trailing),
        )
        .child(addresses)
        .child(
            Button::new("Import")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .icon(glyph("Download"))
                .build(t)
                .key("ssh-import")
                .on_press(|s: &mut State| s.ssh_import()),
        )
        .child(
            Button::new("New host")
                .size(ButtonSize::Sm)
                .icon(glyph("Plus"))
                .build(t)
                .key("ssh-add-host")
                .on_press(|s: &mut State| s.ssh_edit_host(None)),
        )
}

fn section_block(s: &State, t: &'static Tokens, section: &HostSection) -> El {
    let c = &t.colors;
    let count = section.hosts.len();
    let heading = format!("{} {count}", section.title);
    let mut rows = col()
        .w_full()
        .gap(2.0)
        .role("list")
        .label(section.title.clone());
    for profile in &section.hosts {
        rows = rows.child(host_row(s, t, profile));
    }
    col()
        .key(format!("ssh-section-{}", section.key))
        .w_full()
        .gap(8.0)
        .role("region")
        .label(heading.clone())
        .child(
            row()
                .key(format!("ssh-section-heading-{}", section.key))
                .role("heading")
                .label(heading)
                .gap(6.0)
                .px(10.0)
                .items_center()
                .child(
                    text(section.title.clone())
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.muted_foreground),
                )
                .child(
                    text(count.to_string())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground),
                ),
        )
        .child(rows)
}

/// The button label when this host already has a session (`SSHHostRow`).
pub(crate) fn connect_label(count: usize) -> &'static str {
    if count > 0 {
        "Open another session"
    } else {
        "Connect"
    }
}

fn session_count(s: &State, id: &str) -> usize {
    s.ssh.model.sessions_of(id).count()
}

fn host_word(s: &State, id: &str) -> Option<(String, bool)> {
    let statuses: Vec<Status> = s
        .ssh
        .model
        .sessions_of(id)
        .map(|session| session.status)
        .collect();
    let count = statuses.len();
    let best = statuses.into_iter().min_by_key(status_rank)?;
    let word = status_word(best);
    let label = if count > 1 {
        format!("{word} · {count} sessions")
    } else {
        word.to_owned()
    };
    Some((label, best == Status::Failed))
}

fn status_rank(status: &Status) -> u8 {
    match status {
        Status::AwaitingInput => 0,
        Status::Connected => 1,
        Status::Connecting => 2,
        Status::Failed => 3,
        Status::Disconnected => 4,
    }
}

fn status_word(status: Status) -> &'static str {
    match status {
        Status::AwaitingInput => "Needs input",
        Status::Connected => "Connected",
        Status::Connecting => "Connecting",
        Status::Failed => "Failed",
        Status::Disconnected => "Disconnected",
    }
}

fn visible_host_ids(s: &State) -> Vec<String> {
    let matched: Vec<Profile> = s
        .ssh
        .model
        .profiles
        .iter()
        .filter(|p| library::matches_host_query(p, &s.ssh.query.text))
        .cloned()
        .collect();
    library::group_hosts(&matched)
        .into_iter()
        .flat_map(|section| section.hosts.into_iter().map(|profile| profile.id))
        .collect()
}

fn host_arrow(s: &State, id: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
    let dir = match key.key {
        Key::Down => 1,
        Key::Up => -1,
        _ => return false,
    };
    if key.mods != rune::Mods::default() {
        return false;
    }
    let ids = visible_host_ids(s);
    let Some(index) = ids.iter().position(|item| item == id) else {
        return true;
    };
    if dir < 0 && index == 0 {
        tx.focus("ssh-host-search".to_owned(), false);
        return true;
    }
    let next = index as isize + dir;
    if let Some(next_id) = usize::try_from(next).ok().and_then(|i| ids.get(i)) {
        tx.focus(format!("ssh-connect-{next_id}"), false);
    }
    true
}

fn host_row(s: &State, t: &'static Tokens, profile: &Profile) -> El {
    let c = &t.colors;
    let id = profile.id.clone();
    let selected = s.ssh.model.selected_profile_id.as_deref() == Some(profile.id.as_str());
    let count = session_count(s, &profile.id);
    let mut names = col().min_w(0.0).grow(1.0).gap(2.0);
    let mut title = row().gap(6.0).items_center().child(
        text(profile.name.clone())
            .font(sans(14.0, 500.0, 20.0))
            .color(c.foreground)
            .single_line()
            .truncate()
            .shrink(),
    );
    if profile.favorite {
        title = title.child(
            icon(glyph("Pin"), 11.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        );
    }
    names = names.child(title);
    if s.ssh.model.show_addresses {
        names = names.child(
            text(model::ssh::messages::address_label(profile))
                .font(mono(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );
    } else {
        names = names.child(
            text(model::ssh::messages::auth_method_label(&profile.auth_method).to_owned())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    }
    if let Some(tags) = profile.tags.as_ref().filter(|tags| !tags.is_empty()) {
        let mut chips = row().gap(4.0).min_w(0.0);
        for tag in tags {
            chips = chips.child(
                text(tag.clone())
                    .font(sans(10.0, 400.0, 14.0))
                    .color(c.muted_foreground)
                    .px(6.0)
                    .py(1.0)
                    .radius(4.0)
                    .fill(c.foreground.alpha(0.06)),
            );
        }
        names = names.child(chips);
    }
    let (connect, edit, menu_id, arrow_id) = (id.clone(), id.clone(), id.clone(), id.clone());
    let dropdown = s.overlays.is_open(HOST_MENU)
        && s.ssh
            .host_menu
            .as_ref()
            .is_some_and(|menu| menu.id == profile.id && menu.at.is_none() && !menu.rail);
    let more_key = if dropdown {
        HOST_MENU_TRIGGER.to_owned()
    } else {
        format!("ssh-more-{id}")
    };
    let mut line = row()
        .key(format!("ssh-host-{id}"))
        .role("listitem")
        .label(profile.name.clone())
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(12.0)
        .items_center()
        .radius(8.0)
        .border(1.0, if selected { c.focus_ring } else { c.border })
        .fill(c.card)
        .focusable(true)
        .child(
            icon(glyph("Server"), 18.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        );
    if let Some(status) = crate::ssh_view::host_status(s, &profile.id) {
        line = line.child(crate::ssh_view::dot(crate::ssh_view::status_color(
            t, status,
        )));
    }
    if let Some((word, failed)) = host_word(s, &profile.id) {
        line = line.child(
            text(word)
                .font(sans(10.0, 400.0, 14.0))
                .color(if failed {
                    c.destructive
                } else {
                    c.muted_foreground
                })
                .single_line(),
        );
    }
    line.child(names)
        .child(
            ui::quiet_icon_button(
                t,
                glyph("Edit"),
                format!("Edit {}", profile.name),
                28.0,
                13.0,
            )
            .key(format!("ssh-edit-{id}"))
            .on_press(move |s: &mut State| s.ssh_edit_host(Some(&edit))),
        )
        .child(
            ui::quiet_icon_button(
                t,
                glyph("MoreHorizontal"),
                format!("More actions for {}", profile.name),
                28.0,
                14.0,
            )
            .key(more_key)
            .on_press(move |s: &mut State| s.ssh_open_host_menu(&menu_id, None, false)),
        )
        .child(
            Button::new(connect_label(count))
                .size(ButtonSize::Sm)
                .build(t)
                .key(format!("ssh-connect-{id}"))
                .on_press(move |s: &mut State| s.ssh_connect(&connect))
                .on_key(move |s: &mut State, key, tx| host_arrow(s, &arrow_id, key, tx)),
        )
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
            s.ssh_open_host_menu(&id, Some(at), false)
        })
}

/// The open host menu, for the library row and the rail row.
pub fn host_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(open) = s.ssh.host_menu.as_ref() else {
        return;
    };
    if !s.overlays.is_open(HOST_MENU) {
        return;
    }
    let Some(profile) = s.ssh.model.profile(&open.id).cloned() else {
        return;
    };
    let rail = open.rail;
    let at = open.at;
    let count = session_count(s, &profile.id);
    let (connect_id, edit_id, copy_id, star_id, delete_id) = (
        profile.id.clone(),
        profile.id.clone(),
        profile.id.clone(),
        profile.id.clone(),
        profile.id.clone(),
    );
    let favorite = if profile.favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let mut menu =
        Menu::new(HOST_MENU)
            .width(if rail { 192.0 } else { 208.0 })
            .at(at)
            .placement(Placement::BottomEnd)
            .open(true)
            .name(profile.name.clone())
            .item(
                MenuItem::new(connect_label(count))
                    .icon(glyph("Terminal"))
                    .on_select(move |s: &mut State| {
                        s.close(HOST_MENU);
                        s.ssh_connect(&connect_id);
                    }),
            )
            .item(
                MenuItem::new("Edit")
                    .icon(glyph("Edit"))
                    .on_select(move |s: &mut State| {
                        s.close(HOST_MENU);
                        s.ssh_edit_host(Some(&edit_id));
                    }),
            )
            .item(MenuItem::new("Duplicate").icon(glyph("Copy")).on_select(
                move |s: &mut State| {
                    s.close(HOST_MENU);
                    s.ssh_duplicate(&copy_id);
                },
            ));
    if !rail {
        menu = menu.item(MenuItem::new(favorite).icon(glyph("Pin")).on_select(
            move |s: &mut State| {
                s.close(HOST_MENU);
                s.ssh_toggle_favorite(&star_id);
            },
        ));
    }
    let menu = menu
        .separator()
        .item(
            MenuItem::new("Delete")
                .icon(glyph("Trash2"))
                .destructive()
                .on_select(move |s: &mut State| {
                    s.close(HOST_MENU);
                    s.ssh_request_delete(&delete_id);
                }),
        )
        .on_close(|s: &mut State| s.close(HOST_MENU));
    let _ = menu.build(t, layer, rune::el());
}

impl State {
    /// Opens the host menu at a secondary press, or under More when `at` is none.
    /// `rail` is the sidebar menu, which omits the favorite row.
    pub(crate) fn ssh_open_host_menu(&mut self, id: &str, at: Option<PointerPress>, rail: bool) {
        log::info!("[ssh] opened the menu for host {id}");
        self.ssh.host_menu = Some(crate::ssh::HostMenu {
            id: id.to_owned(),
            at,
            rail,
        });
        self.overlays.open(HOST_MENU);
    }

    /// `/` focuses host search while the Hosts tab is on screen (`SSHHostsView`).
    pub(crate) fn ssh_search_slash(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.top().is_some() {
            return false;
        }
        let model = &self.ssh.model;
        if !model.workspace_open
            || model.active_tab != model::ssh::HOSTS_TAB
            || model.profiles.is_empty()
        {
            return false;
        }
        let mods = key.mods;
        if mods.ctrl || mods.cmd || mods.alt || mods.shift {
            return false;
        }
        if !matches!(&key.key, Key::Text(text) if text == "/") {
            return false;
        }
        log::info!("[ssh] focused host search");
        tx.focus("ssh-host-search".to_owned(), false);
        true
    }
}

#[cfg(test)]
#[path = "ssh_hosts_tests.rs"]
mod tests;
