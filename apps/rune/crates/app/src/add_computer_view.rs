//! Add a computer's steps (build contract 2026-12-18, mockup `AddComputer.dc.html`; React
//! `AddComputerSteps.tsx`): three tabs, It has a screen, It's a server and I have a link. Only the
//! steps: the sheet, page or card that mounts [`add_computer_steps`] owns the title and Close,
//! and calls `add_computer_show` / `add_computer_hide`. Every string comes from
//! `model::remote_access`.

use model::remote_access::{Lamp, copy, fill};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::add_computer::Tab;
use crate::settings_remote_access_view::{glyph, lamp, link};

fn touch(button: El, phone: bool) -> El {
    if phone { button.min_h(44.0) } else { button }
}

/// 14 px body text.
fn body(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(TEXT_SM).color(t.colors.foreground).wrap()
}

fn error_line(t: &Tokens, key: &str, words: &str) -> El {
    text(words.to_owned()).key(key.to_owned()).role("alert").font(TEXT_XS).color(t.colors.destructive).wrap().w_full()
}

/// A bordered status line: a spinner or lamp, then words (React's `role="status"` row).
fn status_line(t: &Tokens, key: &str, lead: El, words: String) -> El {
    row()
        .key(key.to_owned())
        .role("status")
        .w_full()
        .min_h(44.0)
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .border(1.0, t.colors.border)
        .child(lead)
        .child(text(words).font(TEXT_SM).color(t.colors.foreground).wrap().grow(1.0).min_w(0.0))
}

/// An ordered list: each item's number, then its content (React `<ol class="list-decimal">`).
fn steps(t: &Tokens, key: &str, items: Vec<El>) -> El {
    col().key(key.to_owned()).role("list").w_full().gap(10.0).children(items.into_iter().enumerate().map(|(i, item)| {
        row()
            .role("listitem")
            .w_full()
            .gap(6.0)
            .items_start()
            .child(text(format!("{}.", i + 1)).font(TEXT_SM).color(t.colors.foreground).w(14.0).a11y_hidden())
            .child(col().grow(1.0).min_w(0.0).gap(8.0).child(item))
    }))
}

/// The three tabs, equal widths, the chosen one a keycap (React `SEGMENTED_TRACK_CLASS`).
fn tabs(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let active = s.add_computer.tab;
    let mut track = row()
        .key("add-computer-tabs")
        .role("tablist")
        .label(copy("addComputer.title"))
        // Arrows, Home and End pick a tab and focus it, and Tab visits only the chosen one
        // (React's roving tabIndex).
        .focus_group()
        .w_full()
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border);
    for tab in Tab::ALL {
        let on = tab == active;
        let label = copy(tab.label_key());
        let mut seg = row()
            .key(format!("add-computer-tab-{}", tab_slug(tab)))
            .role("tab")
            .label(label)
            .checked(on)
            .grow(1.0)
            .min_w(0.0)
            .h(if phone { 44.0 } else { 32.0 })
            .px(8.0)
            .center()
            .radius(6.0)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .hover(c.foreground.alpha(if on { 0.0 } else { 0.03 }))
            .press(c.foreground.alpha(0.06))
            .child(text(label).font(TEXT_XS_MEDIUM).color(if on { c.foreground } else { c.muted_foreground }).single_line())
            .on_press(move |s: &mut State| s.add_computer_pick(tab));
        if on {
            seg = ui::paint::shadows(seg.fill(c.keycap_fill), &t.shadows.keycap_shadow);
        }
        track = track.child(seg);
    }
    track
}

fn tab_slug(tab: Tab) -> &'static str {
    match tab {
        Tab::Screen => "screen",
        Tab::Server => "server",
        Tab::Link => "link",
    }
}

/// The steps for the chosen tab, under the tabs.
pub(crate) fn add_computer_steps(s: &State, t: &'static Tokens, phone: bool) -> El {
    let tab = s.add_computer.tab;
    let login = s.add_computer_login();
    let panel = match (tab, login) {
        (Tab::Link, _) => link_tab(s, t, phone),
        (_, None) => text(copy("popover.open.signedOut")).font(TEXT_SM).color(t.colors.muted_foreground).wrap(),
        (Tab::Screen, Some(login)) => screen_tab(t, &login),
        (Tab::Server, Some(login)) => server_tab(s, t, phone, &login),
    };
    col()
        .key("add-computer-steps")
        .w_full()
        .gap(20.0)
        .child(tabs(s, t, phone))
        .child(col().key(format!("add-computer-panel-{}", tab_slug(tab))).role("tabpanel").w_full().child(panel))
}

fn screen_tab(t: &'static Tokens, login: &str) -> El {
    let c = &t.colors;
    let vars = [("login", login)];
    let download = link(t, copy("addComputer.screen.download"), "add-computer-download")
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.add_computer_open_download(tx));
    let first = row().gap(4.0).items_center().flex_wrap().child(body(t, copy("addComputer.screen.step1"))).child(download);
    col()
        .w_full()
        .gap(16.0)
        .child(steps(
            t,
            "add-computer-screen-steps",
            vec![
                first,
                body(t, fill("addComputer.screen.step2", &vars)),
                body(t, copy("addComputer.screen.step3")),
            ],
        ))
        .child(status_line(
            t,
            "add-computer-watching",
            Spinner::new().size(12.0).decorative().build(c.muted_foreground, false),
            fill("addComputer.screen.watching", &vars),
        ))
}

fn server_tab(s: &State, t: &'static Tokens, phone: bool, login: &str) -> El {
    let c = &t.colors;
    let ui = &s.add_computer;
    let command = fill("addComputer.server.command", &[("login", login)]);
    let copied = ui.copied_until.is_some();
    let copy_button = touch(
        Button::new(copy("addComputer.copy"))
            .icon(glyph(if copied { "Check" } else { "Copy" }))
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .build(t),
        phone,
    )
    .key("add-computer-copy")
    .on_press(|s: &mut State, tx: &mut rune::Tx| s.add_computer_copy_command(tx));
    let command_row = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            row()
                .key("add-computer-command")
                .grow(1.0)
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .fill(c.foreground.alpha(0.03))
                .border(1.0, c.border)
                .child(text(command).font(MONO_XS).color(c.foreground).wrap().w_full()),
        )
        .child(copy_button);
    let busy = s.add_computer_busy();
    let code_label = copy("addComputer.server.step2");
    let input = ui::base::panel_styles::panel_field_h(t, &ui.code, "000 000", phone, if phone { 44.0 } else { 36.0 })
        .label(code_label)
        .w(160.0)
        .key("add-computer-code")
        .on_edit(|s: &mut State| &mut s.add_computer.code)
        .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.add_computer_approve());
    let mut approve = Button::new(copy("addComputer.server.approve")).size(ButtonSize::Sm).disabled(s.add_computer_code().is_none() || busy);
    if busy {
        approve = approve.leading(Spinner::new().size(12.0).decorative().build(c.primary_foreground, false));
    }
    let approve = touch(approve.build(t), phone).key("add-computer-approve").on_press(|s: &mut State| s.add_computer_approve());
    let second = col()
        .w_full()
        .gap(8.0)
        .child(body(t, code_label))
        .child(row().gap(8.0).items_center().child(input).child(approve));
    let mut tab = col().w_full().gap(16.0).child(steps(
        t,
        "add-computer-server-steps",
        vec![col().w_full().gap(8.0).child(body(t, copy("addComputer.server.step1"))).child(command_row), second],
    ));
    if let Some(error) = ui.server_error.clone().or_else(|| s.add_computer_read_error()) {
        tab = tab.child(error_line(t, "add-computer-server-error", &error));
    }
    if let Some(server) = &ui.joined
        && let Some(dot) = lamp(t, Lamp::Connection)
    {
        tab = tab.child(status_line(t, "add-computer-joined", dot, fill("addComputer.server.joined", &[("server", server)])));
    }
    tab
}

fn link_tab(s: &State, t: &'static Tokens, phone: bool) -> El {
    let ui = &s.add_computer;
    let label = copy("addComputer.link.label");
    let input = ui::base::panel_styles::panel_field_h(t, &ui.link, "https://…/#pair=…", phone, if phone { 44.0 } else { 36.0 })
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .key("add-computer-link")
        .on_edit(|s: &mut State| &mut s.add_computer.link)
        .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.add_computer_connect_link());
    let connect = touch(
        Button::new(copy("addComputer.link.connect"))
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .disabled(ui.link.text.trim().is_empty())
            .build(t),
        phone,
    )
    .key("add-computer-connect")
    .on_press(|s: &mut State| s.add_computer_connect_link());
    let mut tab = col()
        .w_full()
        .gap(12.0)
        .child(body(t, label))
        .child(row().w_full().gap(8.0).items_center().child(input).child(connect));
    if let Some(error) = &ui.link_error {
        tab = tab.child(error_line(t, "add-computer-link-error", error));
    }
    tab.child(text(copy("addComputer.link.note")).font(TEXT_XS).color(t.colors.muted_foreground).wrap())
}
