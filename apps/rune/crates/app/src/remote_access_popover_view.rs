//! The Remote access popover's button and surface (React `RemoteAccessPopover.tsx`): a 320 px
//! popover to the left of the strip button, aligned to its bottom edge. Every string is the
//! Remote access page's (`model::remote_access`).

use model::remote_access::copy;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::overlay::{Placement, at_anchor};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::remote_access_popover::{Action, BUTTON, PopoverModel};
use crate::settings_remote_access_view::{glyph, lamp, link};

const WRITES_SWITCH: &str = "remote-access-popover-writes";

/// The strip button (`ToolStrip.Button` with the Monitor glyph, `text-connection` while online),
/// washed while the popover is open (`data-[state=open]`).
pub(crate) fn strip_button(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let open = s.remote_popover.open;
    let model = s.remote_popover_model();
    let online = model.online;
    let ink = if online {
        c.connection
    } else if open {
        c.foreground
    } else {
        c.muted_foreground
    };
    let label = copy("page.title");
    let button = row()
        .key(BUTTON)
        .role("button")
        .label(label.to_owned())
        .w(32.0)
        .h(32.0)
        .center()
        .radius(8.0)
        .fill(if open { c.row_hover } else { rune::Color::TRANSPARENT })
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .help(label.to_owned())
        .child(icon(glyph("Monitor"), 14.0).color(ink).a11y_hidden())
        .on_press(|s: &mut State| s.toggle_remote_popover());
    // React's `badge={online ? <span className="sr-only">{title}</span> : undefined}`: while
    // online the status line is what a reader hears after the name.
    if online { button.description(model.title) } else { button }
}

fn full_width(t: &'static Tokens, label: &str, variant: ButtonVariant, key: &str) -> El {
    Button::new(label).variant(variant).size(ButtonSize::Sm).build(t).key(key.to_owned()).w_full()
}

/// The status line: lamp, title, the lock while end-to-end encrypted only, and the body (with
/// the limit state's "Your computers" link).
fn status(t: &'static Tokens, m: &PopoverModel) -> El {
    let c = &t.colors;
    let mut title = row().gap(8.0).items_center();
    if let Some(dot) = lamp(t, m.lamp) {
        title = title.child(dot);
    }
    title = title.child(
        text(m.title.clone())
            .key("remote-access-popover-status")
            .role("status")
            .font(sans(14.0, 500.0, 20.0))
            .color(c.foreground)
            .wrap()
            .min_w(0.0),
    );
    if m.e2ee_lock {
        title = title.child(
            icon(glyph("Lock"), 12.0)
                .key("remote-access-popover-lock")
                .label(copy("computers.lock").to_owned())
                .color(c.muted_foreground),
        );
    }
    let mut body = row().gap(4.0).flex_wrap().items_center().child(
        text(m.body.clone()).key("remote-access-popover-body").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap(),
    );
    if m.limit_link {
        body = body.child(
            link(t, copy("status.limit.link"), "remote-access-popover-computers")
                .on_press(|s: &mut State| s.remote_popover_open_computers()),
        );
    }
    col().w_full().px(4.0).gap(2.0).child(title).child(body)
}

/// "Let my devices make changes": the label and its line, with the switch at the right.
fn writes_row(t: &'static Tokens, w: &crate::remote_access_popover::Writes) -> El {
    let c = &t.colors;
    let checked = w.checked;
    let toggle = ui::Switch::new(checked).label(copy("devices.writes")).disabled(w.disabled).build(t).key(WRITES_SWITCH);
    let toggle = if w.disabled { toggle } else { toggle.on_press(move |s: &mut State| s.remote_popover_set_writes(!checked)) };
    row()
        .key("remote-access-popover-writes-row")
        .w_full()
        .px(4.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(copy("devices.writes")).font(sans(14.0, 400.0, 20.0)).color(c.foreground).wrap())
                .child(
                    text(w.description.clone())
                        .key("remote-access-popover-writes-description")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(toggle)
}

fn body(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let m = s.remote_popover_model();
    let mut surface = col().key("remote-access-popover-body-col").w_full().gap(12.0).child(status(t, &m));
    match m.action {
        Some(Action::SetUp) => {
            surface = surface.child(
                full_width(t, copy("status.notSetUp.action"), ButtonVariant::Default, "remote-access-popover-set-up")
                    .on_press(|s: &mut State| s.remote_popover_start_setup()),
            );
        }
        Some(Action::SignIn { loading }) => {
            surface = surface.child(
                full_width(t, copy("status.signedOut.action"), ButtonVariant::Default, "remote-access-popover-sign-in")
                    .disabled(loading)
                    .on_press(|s: &mut State| s.remote_popover_start_setup()),
            );
        }
        Some(Action::LinkAgain { loading }) => {
            surface = surface.child(
                full_width(t, copy("status.linkLost.action"), ButtonVariant::Default, "remote-access-popover-link-again")
                    .disabled(loading)
                    .on_press(|s: &mut State| s.troupe_connect_link()),
            );
        }
        None => {}
    }
    if m.open_on_device {
        surface = surface.child(
            Button::new(copy("status.openOnAnotherDevice"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .icon(glyph("QrCode"))
                .build(t)
                .key("remote-access-popover-open-on-device")
                .w_full()
                .on_press(|s: &mut State| s.remote_popover_open_on_device()),
        );
    }
    if let Some(writes) = &m.writes {
        surface = surface.child(writes_row(t, writes));
    }
    surface.child(
        col()
            .w_full()
            .pt(8.0)
            .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
            .child(
                full_width(t, copy("popover.settings"), ButtonVariant::Ghost, "remote-access-popover-settings")
                    .on_press(|s: &mut State| s.remote_popover_open_settings()),
            ),
    )
}

/// The open popover, anchored to the strip button.
pub(crate) fn overlay(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    if !s.remote_popover.open {
        return;
    }
    let surface = col()
        .key("remote-access-popover")
        .role("dialog")
        .label(copy("page.title").to_owned())
        .w(320.0)
        .padding(12.0)
        .child(body(s, t))
        .radius(6.0)
        .fill(t.colors.popover)
        .border(1.0, t.colors.border)
        .focus_return(BUTTON);
    let surface = ui::paint::shadows(surface, &t.shadows.elevation_md);
    let surface = ui::overlay::modal(surface, true, |s: &mut State| s.close_remote_popover());
    at_anchor(BUTTON, Placement::Left, 4.0, surface, layer);
}
