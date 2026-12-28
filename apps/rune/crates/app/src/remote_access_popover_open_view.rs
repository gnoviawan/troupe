//! The Remote popover's Open another computer section and the Add a computer sheet (React
//! `RemoteOpenSection.tsx` and `AddComputerDialog.tsx`): your computers with this window marked
//! and why an offline one is offline, the archived ones under their heading, then Add a computer,
//! which opens the shared steps (`add_computer_view`) in a sheet with its title, line, free spots
//! and Close. A saved computer's `…` menu renames it in place, archives or unarchives it, and
//! removes it after the picker's Remove host confirmation.

use model::remote_access::{copy, fill};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, MenuItem};
use ui::type_::{TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host_switcher::DisplayHost;
use crate::remote_access_popover::{ADD_COMPUTER, PopoverModel, open_row_note};
use crate::settings_remote_access_view::{glyph, lamp};

/// What a saved computer's menu item does to it.
type RowAction = fn(&mut State, &str);

/// A saved computer's `…` menu: Rename, Archive or Unarchive, and Remove (React `RowMenu`).
fn row_menu(s: &State, t: &'static Tokens, host: &DisplayHost, layer: &mut Vec<El>) -> El {
    let menu_key = format!("remote-open-menu-{}", host.id);
    let archive = if host.archived { "Unarchive" } else { "Archive" };
    let actions: [(&str, bool, RowAction); 3] = [
        (copy("devices.menu.rename"), false, State::remote_popover_rename_host),
        (archive, false, State::remote_popover_archive_host),
        (copy("devices.menu.remove"), true, State::remote_popover_remove_host),
    ];
    let items = actions
        .into_iter()
        .map(|(label, destructive, act)| {
            let (key, id) = (menu_key.clone(), host.id.clone());
            let item = MenuItem::new(label).on_select(move |s: &mut State| {
                s.close(&key);
                act(s, &id);
            });
            if destructive { item.destructive() } else { item }
        })
        .collect();
    let keys = (menu_key, format!("remote-open-more-{}", host.id));
    crate::settings_remote_access_computers_view::more_menu(s, t, layer, keys, &host.display_name, false, items)
}

fn host_row(s: &State, t: &'static Tokens, host: &DisplayHost, phone: bool, layer: &mut Vec<El>) -> El {
    if s.host_switcher.renaming_id.as_deref() == Some(host.id.as_str()) {
        return crate::host_switcher_view::rename_row(s, t, &host.display_name);
    }
    let c = &t.colors;
    let this_window = host.id == s.host_switcher.active_host_id;
    let (status_lamp, note) = open_row_note(host.status, this_window, host.last_seen_at, s.host_switcher_now_ms());
    let mut content = row()
        .h(if phone { 44.0 } else { 40.0 })
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .children(lamp(t, status_lamp))
        .child(text(host.display_name.clone()).font(TEXT_SM).color(c.foreground).single_line().truncate().min_w(0.0))
        .child(rune::el().grow(1.0));
    if let Some(note) = note {
        content = content.child(text(note).font(TEXT_XS).color(c.muted_foreground).single_line().pl(12.0));
    }
    if this_window {
        return content.key(format!("remote-open-row-{}", host.id)).role("listitem").w_full();
    }
    let id = host.id.clone();
    let open = content
        .key(format!("remote-open-{}", host.id))
        .role("button")
        .label(host.display_name.clone())
        .grow(1.0)
        .min_w(0.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(0.1))
        .on_press(move |s: &mut State| s.remote_popover_open_host(&id));
    let mut item = row().key(format!("remote-open-row-{}", host.id)).role("listitem").w_full().gap(4.0).items_center().child(open);
    if !host.is_local {
        item = item.child(row_menu(s, t, host, layer));
    }
    item
}

/// Open another computer: the rows, the archived ones and Add a computer, or before sign-in one
/// line. Row menus mount on `layer`, which the popover draws above itself.
pub(crate) fn open_section(s: &State, t: &'static Tokens, m: &PopoverModel, phone: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let mut section = col()
        .key("remote-open")
        .role("region")
        .label(copy("popover.open.heading"))
        .w_full()
        .px(16.0)
        .pt(12.0)
        .pb(8.0)
        .gap(4.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
        .child(text(copy("popover.open.heading")).role("heading").font(TEXT_XS_MEDIUM).color(c.muted_foreground).pb(4.0));
    if m.rows.is_empty() {
        return section.child(
            text(copy("popover.open.signedOut"))
                .key("remote-open-signed-out")
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .wrap()
                .pb(8.0),
        );
    }
    // A rename, archive or remove that failed (React `actionError`).
    if let Some(err) = &s.host_switcher.action_error {
        section = section.child(
            row()
                .key("remote-open-error")
                .role("alert")
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(c.destructive.alpha(0.1))
                .border(1.0, c.destructive.alpha(0.3))
                .child(text(err.clone()).font(TEXT_XS).color(c.destructive).wrap()),
        );
    }
    let rows: Vec<El> = m.rows.iter().map(|host| host_row(s, t, host, phone, layer)).collect();
    section = section.child(col().key("remote-open-list").role("list").label(copy("popover.open.heading")).w_full().children(rows));
    if !m.archived.is_empty() {
        let archived: Vec<El> = m.archived.iter().map(|host| host_row(s, t, host, phone, layer)).collect();
        section = section
            .child(
                text("Archived (local only)")
                    .key("remote-open-archived-heading")
                    .font(TEXT_XS_MEDIUM)
                    .color(c.muted_foreground)
                    .px(8.0)
                    .pt(8.0)
                    .pb(4.0),
            )
            .child(col().key("remote-open-archived-list").role("list").label("Archived hosts").w_full().children(archived));
    }
    section.child(
        row()
            .key("remote-add-computer")
            .role("button")
            .label(copy("popover.addComputer"))
            .w_full()
            .h(if phone { 44.0 } else { 40.0 })
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(0.1))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(icon(glyph("Plus"), 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(copy("popover.addComputer")).font(TEXT_SM).color(c.foreground))
            .on_press(|s: &mut State| s.remote_popover_add_computer()),
    )
}

/// "Free plan: {left} of {max} spots left." while signed in on the free plan.
fn spots(s: &State) -> Option<String> {
    let m = &s.troupe_connect.model;
    m.session.as_ref()?;
    let plan = m.entitlement.as_ref().filter(|e| e.plan == "free")?;
    let left = plan.max_hosts.saturating_sub(plan.active_hosts);
    Some(fill("addComputer.spots", &[("left", &left.to_string()), ("max", &plan.max_hosts.to_string())]))
}

/// The Add a computer sheet: title, "Open it from here like {name}.", the free spots, the three
/// tabs and Close.
pub(crate) fn add_computer_sheet(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.overlays.is_open(ADD_COMPUTER) {
        return;
    }
    let mut body = col().key("add-computer-sheet-body").w_full().gap(16.0);
    if let Some(spots) = spots(s) {
        body = body.child(text(spots).key("add-computer-spots").font(TEXT_SM).color(t.colors.muted_foreground).wrap());
    }
    Dialog::new(ADD_COMPUTER, copy("addComputer.title"))
        .description(fill("addComputer.body", &[("name", &s.remote_access_name())]))
        .child(body.child(crate::add_computer_view::add_computer_steps(s, t, phone)))
        .footer(
            Button::new(copy("addComputer.close"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("add-computer-close")
                .on_press(|s: &mut State| s.close(ADD_COMPUTER)),
        )
        .width(448.0)
        .open(true)
        .on_close(|s: &mut State| s.close(ADD_COMPUTER))
        .build(t, layer);
}
