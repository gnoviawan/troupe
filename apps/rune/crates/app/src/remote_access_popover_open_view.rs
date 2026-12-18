//! The Remote popover's Open another computer section and the Add a computer sheet (React
//! `RemoteOpenSection.tsx` and the `Dialog` in `RemoteAccessPopover.tsx`): your computers with
//! this window marked and why an offline one is offline, then Add a computer, which opens the
//! shared steps (`add_computer_view`) in a sheet with its title, line, free spots and Close.

use model::remote_access::{copy, fill};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::overlay::Dialog;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host_switcher::DisplayHost;
use crate::remote_access_popover::{ADD_COMPUTER, PopoverModel, open_row_note};
use crate::settings_remote_access_view::{glyph, lamp};

fn host_row(s: &State, t: &Tokens, host: &DisplayHost, phone: bool) -> El {
    let c = &t.colors;
    let this_window = host.id == s.host_switcher.active_host_id;
    let (status_lamp, note) = open_row_note(host.status, this_window, host.last_seen_at, s.host_switcher_now_ms());
    let mut content = row()
        .key(format!("remote-open-row-{}", host.id))
        .role("listitem")
        .w_full()
        .h(if phone { 44.0 } else { 40.0 })
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .children(lamp(t, status_lamp))
        .child(text(host.display_name.clone()).font(sans(14.0, 400.0, 20.0)).color(c.foreground).single_line().truncate().min_w(0.0))
        .child(rune::el().grow(1.0));
    if let Some(note) = note {
        content = content.child(text(note).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().pl(12.0));
    }
    if this_window {
        return content;
    }
    let id = host.id.clone();
    content
        .key(format!("remote-open-{}", host.id))
        .role("button")
        .label(host.display_name.clone())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.foreground.alpha(0.06))
        .on_press(move |s: &mut State| s.remote_popover_open_host(&id))
}

/// Open another computer: the rows and Add a computer, or before sign-in one line.
pub(crate) fn open_section(s: &State, t: &'static Tokens, m: &PopoverModel, phone: bool) -> El {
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
        .child(text(copy("popover.open.heading")).role("heading").font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground).pb(4.0));
    if m.rows.is_empty() {
        return section.child(
            text(copy("popover.open.signedOut"))
                .key("remote-open-signed-out")
                .font(sans(14.0, 400.0, 20.0))
                .color(c.muted_foreground)
                .wrap()
                .pb(8.0),
        );
    }
    section = section.child(
        col()
            .key("remote-open-list")
            .role("list")
            .label(copy("popover.open.heading"))
            .w_full()
            .children(m.rows.iter().map(|host| host_row(s, t, host, phone))),
    );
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
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(icon(glyph("Plus"), 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(copy("popover.addComputer")).font(sans(14.0, 400.0, 20.0)).color(c.foreground))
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
        body = body.child(text(spots).key("add-computer-spots").font(sans(14.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap());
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
