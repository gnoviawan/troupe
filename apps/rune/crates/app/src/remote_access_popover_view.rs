//! The Remote button and its popover (React `RemoteAccessPopover.tsx`, `RemoteShareSection.tsx`):
//! a 384 px popover to the left of the strip button, aligned to its bottom edge, scrolling when
//! the window is shorter. Every string is the Remote access page's (`model::remote_access`).

use model::device_changes::format_approval_code;
use model::remote_access::{Lamp, copy};
use rune::{Align, El, Side, col, el, row, text};
use theme::Tokens;
use troupe_protocol::ws::DeviceAccess;
use ui::ThinBar as _;
use ui::paint::shadows;
use ui::type_::{TEXT_SM, TEXT_SM_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM, mono};
use ui::{Button, ButtonSize, ButtonVariant, CountBadge, Spinner};

use crate::State;
use crate::remote_access_popover::{BUTTON, JoinRequest, PopoverModel, ShareAction};
use crate::settings_remote_access_view::lamp;

/// The button's 8 px dot; a spinner while connecting (React `ButtonDot`).
fn dot(t: &Tokens, lamp: Lamp) -> El {
    let c = &t.colors;
    let fill = match lamp {
        Lamp::Spinner => return Spinner::new().size(8.0).decorative().build(c.muted_foreground, false),
        Lamp::Connection => c.connection,
        Lamp::Warning => c.warning,
        Lamp::Muted | Lamp::None => c.muted_foreground.alpha(0.5),
    };
    el().w(8.0).h(8.0).radius(4.0).fill(fill).a11y_hidden()
}

/// The tool strip's labelled Remote button (React `RemoteButton`): the status dot over "Remote",
/// as wide as the strip. Devices asking add their count; the name and tooltip read "Remote · 1 asking".
pub(crate) fn strip_button(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let open = s.remote_popover.open;
    let (lamp, label, asking) = s.remote_button_state();
    let ink = if open { c.foreground } else { c.muted_foreground };
    let mut button = col()
        .key(BUTTON)
        .role("button")
        .label(label.clone())
        .w(44.0)
        .py(6.0)
        .gap(4.0)
        .items_center()
        .radius(8.0)
        .fill(if open { c.foreground.alpha(0.06) } else { rune::Color::TRANSPARENT })
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .help(label)
        .child(dot(t, lamp))
        .child(text(copy("remote.button")).font(TEXT_XS).color(ink).single_line().a11y_hidden())
        .on_press(|s: &mut State| s.toggle_remote_popover());
    if asking > 0 {
        button = button.child(
            CountBadge::new(asking as u64)
                .max(9)
                .text_size(12.0)
                .build(t)
                .key("remote-button-asking")
                .h(16.0)
                .min_w(16.0)
                .pin(None, Some(-3.0), Some(-4.0), None),
        );
    }
    button
}

fn heading(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).role("heading").font(TEXT_XS_MEDIUM).color(t.colors.muted_foreground)
}

fn header(t: &Tokens, m: &PopoverModel) -> El {
    let c = &t.colors;
    let mut bar = row()
        .key("remote-popover-header")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(text(copy("popover.title")).key("remote-popover-title").role("heading").font(TEXT_SM_SEMIBOLD).color(c.foreground));
    if let Some(account) = &m.account {
        bar = bar.child(
            text(account.clone()).key("remote-popover-account").font(TEXT_XS).color(c.muted_foreground).single_line().truncate(),
        );
    }
    bar
}

/// "{device} wants to join. It should show {code}." with the name and the code set apart.
fn request_line(t: &Tokens, r: &JoinRequest) -> El {
    let c = &t.colors;
    let line = copy("request.line");
    let (before, rest) = line.split_once("{device}").unwrap_or((line, ""));
    let (middle, after) = rest.split_once("{code}").unwrap_or((rest, ""));
    let plain = |words: &str| text(words.to_owned()).font(TEXT_SM).color(c.foreground);
    row()
        .w_full()
        .items_center()
        .flex_wrap()
        .children((!before.is_empty()).then(|| plain(before)))
        .child(text(r.name.clone()).font(TEXT_SM_SEMIBOLD).color(c.foreground))
        .child(plain(middle))
        .child(
            text(format_approval_code(&r.code))
                .key(format!("remote-request-code-{}", r.device_id))
                .font(mono(14.0, 600.0, 20.0))
                .color(c.foreground)
                .single_line(),
        )
        .child(plain(after))
}

fn request_card(s: &State, t: &'static Tokens, m: &PopoverModel, r: &JoinRequest) -> El {
    let c = &t.colors;
    let busy = s.device_trust.list.is_busy(&r.device_id);
    let button = |label: &str, variant: ButtonVariant, slug: &str, disabled: bool| {
        Button::new(label).variant(variant).size(ButtonSize::Sm).build(t).key(format!("remote-request-{slug}-{}", r.device_id)).disabled(disabled)
    };
    let (full_id, view_id, deny_id) = (r.device_id.clone(), r.device_id.clone(), r.device_id.clone());
    let full_off = busy || !m.full_control_allowed;
    let mut full = button(copy("request.allowFull"), ButtonVariant::Default, "full", full_off).grow(1.0);
    if !full_off {
        full = full.on_press(move |s: &mut State| s.remote_popover_allow(&full_id, DeviceAccess::FullControl));
    }
    let mut view = button(copy("request.allowView"), ButtonVariant::Secondary, "view", busy).grow(1.0);
    let mut deny = button(copy("request.deny"), ButtonVariant::Ghost, "deny", busy);
    if !busy {
        view = view.on_press(move |s: &mut State| s.remote_popover_allow(&view_id, DeviceAccess::ViewOnly));
        deny = deny.on_press(move |s: &mut State| s.remote_popover_deny(&deny_id));
    }
    let mut card = col()
        .key(format!("remote-request-{}", r.device_id))
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(8.0)
        .fill(c.warning.alpha(0.1))
        .border(1.0, c.warning.alpha(0.3))
        .child(request_line(t, r))
        .child(row().w_full().gap(8.0).items_center().child(full).child(view).child(deny));
    if let Some((id, message)) = &s.device_trust.list.action_error
        && *id == r.device_id
    {
        card = card.child(
            text((*message).to_owned())
                .key(format!("remote-request-error-{}", r.device_id))
                .role("alert")
                .font(TEXT_XS)
                .color(c.destructive)
                .wrap(),
        );
    }
    card
}

/// Share this computer: the status line, the Share switch, devices asking and the one action.
fn share_section(s: &State, t: &'static Tokens, m: &PopoverModel) -> El {
    let c = &t.colors;
    let mut title = row().gap(8.0).items_center();
    if let Some(dot) = lamp(t, m.line.lamp) {
        title = title.child(dot);
    }
    title = title.child(
        text(m.line.title.clone())
            .key("remote-share-status")
            .role("status")
            .font(TEXT_SM_SEMIBOLD)
            .color(c.foreground)
            .wrap()
            .min_w(0.0),
    );
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(title);
    if let Some(body) = &m.line.body {
        words = words.child(text(body.clone()).key("remote-share-body").font(TEXT_XS).color(c.muted_foreground).wrap());
    }
    let mut status = row().w_full().gap(12.0).items_center().justify_between().child(words);
    if let Some(on) = m.share_switch {
        let busy = s.troupe_connect.model.loading || s.troupe_connect.model.linking_host;
        let toggle = ui::Switch::new(on).label(copy("popover.share.toggle")).disabled(busy).build(t).key("remote-share-switch");
        status = status.child(if busy { toggle } else { toggle.on_press(move |s: &mut State| s.remote_popover_set_shared(!on)) });
    }
    let mut section = col()
        .key("remote-share")
        .role("region")
        .label(copy("popover.share.heading"))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .child(heading(t, copy("popover.share.heading")))
        .child(status);
    if let Some((action, label)) = m.line.action {
        let variant = if action == ShareAction::Limit { ButtonVariant::Secondary } else { ButtonVariant::Default };
        let button = Button::new(label).variant(variant).size(ButtonSize::Sm).build(t).key("remote-share-action").w_full().disabled(m.action_disabled);
        section = section.child(if m.action_disabled { button } else { button.on_press(move |s: &mut State| s.remote_popover_act(action)) });
    }
    for request in &m.requests {
        section = section.child(request_card(s, t, m, request));
    }
    if m.connect_device {
        section = section.child(
            Button::new(copy("popover.connectDevice"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("remote-connect-device")
                .w_full()
                .on_press(|s: &mut State| s.remote_popover_connect_device()),
        );
    }
    section
}

fn footer(t: &'static Tokens) -> El {
    col().w_full().px(8.0).py(6.0).border_sides([0.5, 0.0, 0.0, 0.0], t.colors.border).child(
        Button::new(copy("popover.settings"))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .build(t)
            .key("remote-popover-settings")
            .w_full()
            .justify_start()
            .on_press(|s: &mut State| s.remote_popover_open_page("settings")),
    )
}

/// The open popover, anchored to the strip button, at most the window's height.
pub(crate) fn overlay(s: &State, t: &'static Tokens, phone: bool, window_h: f32, layer: &mut Vec<El>) {
    if !s.remote_popover.open {
        return;
    }
    let m = s.remote_popover_model();
    // Row menus draw above the popover, so they mount after it.
    let mut menus = Vec::new();
    let body = col()
        .key("remote-popover-scroll")
        .w_full()
        .max_h((window_h - 16.0).max(160.0))
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(header(t, &m))
        .child(share_section(s, t, &m))
        .child(crate::remote_access_popover_open_view::open_section(s, t, &m, phone, &mut menus))
        .child(footer(t))
        .thin_bar(t);
    let surface = col()
        .key("remote-popover")
        .role("dialog")
        .label(copy("popover.title"))
        .w(384.0)
        .child(body)
        .radius(8.0)
        .fill(t.colors.popover)
        .border(1.0, t.colors.border)
        .focus_return(BUTTON);
    let surface = ui::overlay::modal(shadows(surface, &t.shadows.elevation_md), true, |s: &mut State| s.close_remote_popover());
    // Radix's `sideOffset` of 4 beside the strip button.
    let surface = surface.anchored(BUTTON, Side::Left, Align::End, 4.0).anchored_round();
    let corner = ui::overlay::OverlayMotion::Popper { anchor: rune::Vec2::new(1.0, 1.0) };
    layer.push(ui::overlay::animate(surface, corner, t));
    layer.extend(menus);
}
