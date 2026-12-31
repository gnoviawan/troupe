//! The Projects section grouped by computer: one folding section per computer
//! the window is connected to, This computer first. The shown computer keeps
//! its full rows (chats, actions, drag). A parked computer lists its open
//! projects, and pressing one shows that computer with the project open. An
//! offline computer's section folds; open, it offers a Reconnect row (Pair again
//! when this device holds no key there) and the chats saved on this device, read
//! only.

use client::link::Status;
use model::projects::Project;
use model::remote_cache::{LOCAL_HOST_ID, LOCAL_HOST_LABEL};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::shell;
use ui::type_::{TEXT_XS, TEXT_XS_SEMIBOLD};

use crate::State;
use crate::rail_view::layout;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The words a computer's header shows after its name; none while it is live.
pub(crate) fn status_words(computer: &State) -> Option<&'static str> {
    match computer.session.status {
        Status::Live => None,
        Status::Connecting => Some("connecting"),
        Status::Reconnecting { .. } => Some("reconnecting"),
        _ if computer.active_host_needs_pairing() => Some("needs you"),
        Status::Halted { .. } | Status::HostOffline | Status::Stopped => Some("offline"),
    }
}

/// The name a computer goes by in the rail.
pub(crate) fn computer_label(s: &State, host_id: &str) -> String {
    if host_id == LOCAL_HOST_ID {
        return LOCAL_HOST_LABEL.to_owned();
    }
    s.remote_hosts
        .hosts()
        .into_iter()
        .find(|h| h.id == host_id)
        .map(|h| h.display_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| host_id.to_owned())
}

/// The computers in rail order: This computer, then the rest by name.
pub(crate) fn computers(s: &State) -> Vec<(String, &State)> {
    let mut all: Vec<(String, &State)> = std::iter::once((s.host_switcher.active_host_id.clone(), s))
        .chain(s.fleet.parked.iter().map(|(id, parked)| (id.clone(), &**parked)))
        .collect();
    all.sort_by_key(|(id, _)| (id != LOCAL_HOST_ID, computer_label(s, id).to_lowercase()));
    all
}

/// Puts the shown computer's rows (`shown_rows`) in its section, between the
/// other computers' sections. With no other computer the rows come back as they
/// are, so a window with one computer looks as it did.
pub(crate) fn sections(s: &State, t: &'static Tokens, shown_rows: El, collapsed: bool) -> El {
    if s.fleet.parked.is_empty() {
        return shown_rows;
    }
    let mut shown_rows = Some(shown_rows);
    let mut out = col().w_full().gap(if collapsed { 6.0 } else { 2.0 });
    for (index, (id, state)) in computers(s).into_iter().enumerate() {
        let shown = std::ptr::eq(state, s);
        let folded = s.computer_folded(&id);
        let label = computer_label(s, &id);
        if collapsed {
            if index > 0 {
                out = out.child(shell::section_divider(t));
            }
        } else {
            out = out.child(header(t, &id, &label, status_words(state), folded));
            if folded {
                continue;
            }
        }
        if !shown && crate::fleet::parked_offline(state) {
            if !collapsed {
                out = out.child(offline_rows(s, t, &id, &label, state));
            }
        } else if !shown {
            out = out.child(parked_rows(t, &id, &label, state, collapsed));
        } else if let Some(rows) = shown_rows.take() {
            out = out.child(rows);
        }
    }
    out
}

fn header(t: &'static Tokens, id: &str, label: &str, words: Option<&'static str>, folded: bool) -> El {
    let c = &t.colors;
    let fold_id = id.to_owned();
    let dot = match words {
        None => el().size(6.0, 6.0).radius(3.0).fill(c.success),
        Some(_) => el().size(6.0, 6.0).radius(3.0).border(1.0, c.muted_foreground),
    };
    let mut header = row()
        .key(format!("rail-computer-{id}"))
        .role("button")
        .label(match words {
            None => label.to_owned(),
            Some(words) => format!("{label}, {words}"),
        })
        .expanded(!folded)
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            icon(glyph(if folded { "ChevronRight" } else { "ChevronDown" }), 12.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            icon(glyph(if id == LOCAL_HOST_ID { "Monitor" } else { "Server" }), 13.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text(label.to_owned())
                .font(TEXT_XS_SEMIBOLD)
                .color(ui::shell::row_ink(t, false))
                .group_color(ui::shell::row_ink(t, true))
                .single_line(),
        )
        .child(row().grow(1.0));
    if let Some(words) = words {
        header = header.child(
            text(words.to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .single_line(),
        );
    }
    let header = header
        .child(dot.a11y_hidden())
        .on_press(move |s: &mut State| s.toggle_computer_fold(&fold_id));
    // The project rows' 8 px inset, so the header's hover lines up with theirs.
    row().w_full().px(8.0).child(header)
}

fn parked_rows(t: &'static Tokens, host_id: &str, label: &str, parked: &State, collapsed: bool) -> El {
    let store = &parked.session.projects.store;
    let (groups, ungrouped) = layout(&store.projects, &store.groups);
    let projects = groups.into_iter().flat_map(|(_, members)| members).chain(ungrouped);
    col()
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0)
        .role("list")
        .label(format!("Projects on {label}"))
        .children(projects.map(|project| parked_row(t, host_id, parked, project, collapsed)))
}

fn parked_row(t: &'static Tokens, host_id: &str, parked: &State, project: &Project, collapsed: bool) -> El {
    let host = host_id.to_owned();
    let id = project.id.clone();
    let lead = crate::project_icons::view(parked, t, project, 16.0);
    shell::project_row(t, &project.name, lead, false, collapsed, None, None, None, |_: &mut State| {})
        .key(format!("computer-{host_id}-project-{}", project.id))
        .on_press(move |s: &mut State| s.show_project_on(&host, &id))
}

/// An offline computer's open section: Reconnect, then its saved chats.
fn offline_rows(s: &State, t: &'static Tokens, host_id: &str, label: &str, parked: &State) -> El {
    let reconnecting = matches!(parked.session.status, Status::Connecting | Status::Reconnecting { .. });
    let needs_pairing = parked.active_host_needs_pairing();
    let host = host_id.to_owned();
    let mut reconnect = shell::nav_row(
        t,
        glyph(if needs_pairing { "KeyRound" } else { "RefreshCw" }),
        if reconnecting {
            "Reconnecting…"
        } else if needs_pairing {
            model::remote_access::copy("devices.legacy.pairAgain")
        } else {
            "Reconnect"
        },
        false,
        reconnecting,
    )
    .key(format!("computer-{host_id}-reconnect"));
    if !reconnecting {
        reconnect = reconnect.on_press(move |s: &mut State| {
            if needs_pairing {
                s.pair_again_host(&host);
            } else {
                s.reconnect_parked(&host);
            }
        });
    }
    let chats = s.offline_chats.host_chats(host_id);
    let mut rows = col()
        .w_full()
        .px(8.0)
        .gap(1.0)
        .role("list")
        .label(format!("Saved chats from {label}"))
        .child(reconnect);
    if chats.is_empty() {
        rows = rows.child(
            text("No chats saved on this device.")
                .key(format!("computer-{host_id}-no-saved"))
                .font(TEXT_XS)
                .color(t.colors.muted_foreground)
                .px(8.0)
                .py(6.0)
                .wrap(),
        );
    }
    rows.children(chats.into_iter().map(|chat| {
        let host = host_id.to_owned();
        let chat_id = chat.chat_id.clone();
        shell::nav_row(t, glyph("MessageSquare"), &chat.title, false, false)
            .key(format!("computer-{host_id}-saved-{}", chat.chat_id))
            .label(format!("{}, saved chat, read only", chat.title))
            .on_press(move |s: &mut State| s.read_saved_chat(&host, &chat_id))
    }))
}
