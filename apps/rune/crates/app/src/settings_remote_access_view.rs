//! Settings → Remote access view (build contract 2026-12-18, mockup `Settings.dc.html`; React
//! `RemoteAccessSettings.tsx`): the hero (status, Connect a device, the Share switch), Devices
//! (`settings_remote_access_devices_view`), Your computers
//! (`settings_remote_access_computers_view`), Account and the collapsed Advanced disclosure, in
//! that order. Every string comes from `model::remote_access`, React's table.
//!
//! Design: semantic tokens only, no coloured left bars, neutral selection; the hero holds the
//! page's single default button (D12).

use model::connect::{DEFAULT_MAX_HOSTS, plan_summary_label};
use model::remote_access::{Card, Lamp, anchor, copy, fill};
use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use serde_json::json;
use theme::Tokens;
use ui::settings::{Tone, card, toned_notice, toned_notice_with};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::settings_remote_access::ADVANCED;

pub(crate) fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// A status lamp (`docs/design/status.md`): a 6 px dot, or a muted spinner while connecting.
pub(crate) fn lamp(t: &Tokens, lamp: Lamp) -> Option<El> {
    let c = &t.colors;
    let dot = |color: rune::Color| el().key("lamp").w(6.0).h(6.0).radius(3.0).fill(color).a11y_hidden();
    match lamp {
        Lamp::Connection => Some(dot(c.connection)),
        Lamp::Warning => Some(dot(c.warning)),
        Lamp::Muted => Some(dot(c.muted_foreground.alpha(0.6))),
        Lamp::Spinner => Some(Spinner::new().size(12.0).decorative().build(c.muted_foreground, false).key("lamp")),
        Lamp::None => None,
    }
}

/// A quiet in-text link (React `InlineLink`): 12 px foreground text, underlined, no padding.
pub(crate) fn link(t: &'static Tokens, label: &str, key: impl Into<String>) -> El {
    let c = &t.colors;
    text(label.to_owned())
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .font(sans(12.0, 400.0, 16.0))
        .color(c.foreground)
        .spans(vec![rune::Span::new(0, label.len()).underline(c.foreground)])
        .single_line()
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .press_on_return()
}

pub(crate) fn small(t: &'static Tokens, label: &str, variant: ButtonVariant, key: impl Into<String>) -> El {
    Button::new(label).variant(variant).size(ButtonSize::Xs).build(t).key(key.into())
}

/// `button` running `press` unless `disabled`: a disabled element still takes presses.
pub(crate) fn pressable<F: Fn(&mut State) + 'static>(button: El, disabled: bool, press: F) -> El {
    if disabled { button } else { button.on_press(press) }
}

/// "Continue to GitHub" while a web poll sign-in waits on a GitHub tab the browser blocked
/// (React `ContinueToGithub`): the tap opens it inside its own gesture.
pub(crate) fn continue_to_github(s: &State, t: &'static Tokens, key: &str) -> Option<El> {
    s.troupe_connect.oauth_poll.as_ref()?;
    s.troupe_connect.oauth_continue_url.as_ref()?;
    Some(
        small(t, copy("account.continueToGithub"), ButtonVariant::Secondary, key.to_owned())
            .on_press(|s: &mut State, tx: &mut Tx| s.troupe_connect_continue_sign_in(tx)),
    )
}

/// A muted 12 px line.
pub(crate) fn muted(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).wrap()
}

/// [`muted`] with each `backtick` span drawn as inline code, a command to run (React
/// `CopyWithCode`).
pub(crate) fn muted_with_code(t: &Tokens, words: &str) -> El {
    let c = &t.colors;
    let mut plain = String::with_capacity(words.len());
    let mut spans = Vec::new();
    for (i, part) in words.split('`').enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if i % 2 == 1 {
            spans.push(rune::Span::new(start, plain.len()).mono().color(c.foreground).bg(c.muted, 2.0));
        }
    }
    muted(t, plain).spans(spans)
}

/// A conflict shown in place (spec section 4): one muted line with the reason and, when another
/// control on this page causes it, a **Change** link that scrolls to it, focuses it and rings it.
pub(crate) fn conflict(t: &'static Tokens, key: &str, reason: &str, cause: Option<&'static str>) -> El {
    let mut line = row().key(format!("{key}-conflict")).gap(6.0).items_center().flex_wrap().child(muted(t, reason));
    if let Some(cause) = cause {
        line = line.child(
            link(t, copy("conflict.change"), format!("{key}-change"))
                .on_press(move |s: &mut State| s.remote_access_focus(cause)),
        );
    }
    line
}

/// A row in a card: label, description, extra lines under them, and the control at the right.
/// The row a "Change" link focused carries a 1.5 s neutral ring.
pub(crate) fn row_with(
    s: &State,
    t: &'static Tokens,
    key: &'static str,
    label: &str,
    lead: Option<El>,
    lines: Vec<El>,
    control: Option<El>,
) -> El {
    let c = &t.colors;
    let mut title = row().gap(8.0).items_center();
    if let Some(lead) = lead {
        title = title.child(lead);
    }
    title = title.child(text(label.to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground));
    let words = col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(title).children(lines);
    let mut r = row()
        .key(key)
        .role("group")
        .label(label.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(24.0)
        .flex_wrap()
        .items_center()
        .child(words)
        .children(control.map(|control| row().key("control").gap(8.0).items_center().child(control)));
    if s.remote_access_pulsing(key) {
        r = r.radius(8.0).border(1.0, c.foreground.alpha(0.12)).fill(c.foreground.alpha(0.02));
    }
    r
}

pub(crate) fn field(t: &'static Tokens, edit: &TextEdit, label: &str, phone: bool) -> El {
    ui::panel_field(t, edit, label, phone).h(if phone { 44.0 } else { 28.0 }).grow(1.0).min_w(0.0)
}

/// The Share switch, with its words: this computer linked to the account. Its row keeps the
/// old Reachable anchor, so search and "Change" links still land on it. Off while a link or
/// unlink is out, before this computer's state is read, and at the computer limit.
fn share_switch(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let linked = m.host_status.as_ref().is_some_and(|h| h.linked);
    let at_limit = !linked && s.remote_access_limit().is_some();
    let disabled = m.linking_host || m.host_status.is_none() || at_limit || (!linked && m.session.is_none());
    let words = copy("popover.share.toggle");
    let toggle = ui::Switch::new(linked).label(words).disabled(disabled).build(t).key("remote-access-reachable-switch");
    let toggle = if disabled {
        toggle
    } else {
        toggle.on_press(move |s: &mut State| if linked { s.troupe_connect_unlink() } else { s.troupe_connect_link() })
    };
    let mut r = row()
        .key(anchor::REACHABLE)
        .role("group")
        .label(words)
        .px(6.0)
        .py(4.0)
        .gap(8.0)
        .items_center()
        .child(text(words).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line())
        .child(toggle);
    if s.remote_access_pulsing(anchor::REACHABLE) {
        r = r.radius(8.0).border(1.0, c.foreground.alpha(0.12)).fill(c.foreground.alpha(0.02));
    }
    r
}

/// The hero: this computer's status in one line, a line under it, and its one action (the
/// contract's status table). Shared, it offers Connect a device and the Share switch.
fn hero(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let state = s.remote_access_card();
    let name = s.remote_access_name();
    let vars = [("name", name.as_str())];
    let shares = m.session.is_some() || m.host_status.as_ref().is_some_and(|h| h.linked);
    let (title, body) = match &state {
        Card::AdminOff => (copy("status.adminOff.title").to_owned(), Some(copy("status.adminOff.action").to_owned())),
        Card::SignedOut => (copy("status.signedOut.title").to_owned(), None),
        Card::LinkLost => (fill("status.linkLost.title", &vars), Some(copy("status.linkLost.body").to_owned())),
        Card::Limit { n, max } => (fill("status.limit.title", &[("n", &n.to_string()), ("max", &max.to_string())]), None),
        Card::NotSetUp => (copy("status.notSetUp.title").to_owned(), Some(fill("popover.share.off.body", &vars))),
        Card::Connecting => (fill("status.connecting.title", &vars), Some(copy("status.connecting.body").to_owned())),
        Card::Online | Card::OnlineViewOnly | Card::OnlineChanges => (fill("popover.share.online.title", &vars), Some(s.remote_access_shared_body())),
        Card::OnlineWebOnly { url } => (fill("popover.share.online.title", &vars), Some(fill("status.onlineWebOnly.body", &[("url", url)]))),
    };
    // A phone's buttons are 44 px tall.
    let tall = |button: El| if phone { button.h(44.0) } else { button };
    let mut actions = Vec::new();
    match &state {
        Card::SignedOut => {
            let busy = s.troupe_connect.oauth_poll.is_some();
            let button = Button::new(copy("status.signedOut.action")).size(ButtonSize::Sm).disabled(busy).build(t).key("remote-access-status-sign-in");
            actions.push(tall(pressable(button, busy, |s: &mut State| s.troupe_connect_sign_in_oauth())));
        }
        Card::LinkLost => {
            let button = Button::new(copy("status.linkLost.action")).size(ButtonSize::Sm).disabled(m.linking_host).build(t).key("remote-access-status-link-again");
            actions.push(tall(pressable(button, m.linking_host, |s: &mut State| s.troupe_connect_link())));
        }
        Card::Limit { .. } => actions.push(tall(
            Button::new(copy("status.limit.action"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .build(t)
                .key("remote-access-status-computers-link")
                .on_press(|s: &mut State| s.remote_access_focus(anchor::COMPUTERS)),
        )),
        Card::NotSetUp => {
            let busy = m.loading || m.linking_host || s.troupe_connect.oauth_poll.is_some();
            let button = Button::new(copy("popover.share.off.action")).size(ButtonSize::Sm).disabled(busy).build(t).key("remote-access-set-up");
            // Set up stands in for the Share switch a "Change" link points at (React gives the
            // button the Reachable anchor).
            let mut set_up = row().key(anchor::REACHABLE).radius(8.0).child(tall(pressable(button, busy, |s: &mut State| s.remote_access_set_up())));
            if s.remote_access_pulsing(anchor::REACHABLE) {
                set_up = set_up.border(1.0, c.foreground.alpha(0.12)).fill(c.foreground.alpha(0.02));
            }
            actions.push(set_up);
        }
        Card::Connecting => actions.extend(shares.then(|| share_switch(s, t))),
        Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. } => {
            actions.push(tall(
                Button::new(copy("popover.connectDevice"))
                    .size(ButtonSize::Sm)
                    .icon(glyph("QrCode"))
                    .build(t)
                    .key(anchor::ADD_DEVICE)
                    .on_press(|s: &mut State| s.remote_access_open_sheet()),
            ));
            actions.extend(shares.then(|| share_switch(s, t)));
        }
        Card::AdminOff => {}
    }
    let mut head = row().gap(8.0).items_center();
    if let Some(lamp) = lamp(t, state.lamp()) {
        head = head.child(lamp);
    }
    head = head.child(text(title).key("remote-access-status-title").font(sans(14.0, 500.0, 20.0)).color(c.foreground).wrap());
    let mut words = col().grow(1.0).min_w(0.0).gap(4.0).child(head);
    if let Some(body) = body {
        words = words.child(text(body).key("remote-access-status-body").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap());
    }
    if matches!(state, Card::Online | Card::OnlineViewOnly | Card::OnlineChanges | Card::OnlineWebOnly { .. }) {
        words = words.child(
            text(copy("hero.shared.lifetime"))
                .key("remote-access-status-lifetime")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    let r = row()
        .key(anchor::STATUS)
        .role("status")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(16.0)
        .flex_wrap()
        .items_center()
        .child(words)
        .child(row().key("remote-access-status-actions").gap(12.0).flex_wrap().items_center().children(actions));
    card(t, "remote-access-status-card", vec![r])
}

/// The account's error while it holds this computer (signed in or linked), under the hero.
fn account_error(s: &State, t: &'static Tokens) -> Option<El> {
    let m = &s.troupe_connect.model;
    let linked = m.host_status.as_ref().is_some_and(|h| h.linked);
    let error = m.error.as_ref().filter(|_| m.session.is_some() || linked)?;
    Some(toned_notice(t, "remote-access-error", Tone::Danger, error))
}

/// The plan's computer cap.
pub(crate) fn max_hosts(s: &State) -> u32 {
    let m = &s.troupe_connect.model;
    m.entitlement
        .as_ref()
        .map(|e| e.max_hosts)
        .or_else(|| m.meta.as_ref().map(|meta| meta.default_max_hosts))
        .unwrap_or(DEFAULT_MAX_HOSTS)
}

/// Account: sign in, signing in, or the signed-in login with its plan and Sign out.
fn account(s: &State, t: &'static Tokens) -> El {
    let m = &s.troupe_connect.model;
    let max = max_hosts(s);
    let mut content = Vec::new();
    let r = if s.troupe_connect.oauth_poll.is_some() {
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            copy("account.signingIn"),
            Some(Spinner::new().size(12.0).decorative().build(t.colors.muted_foreground, false)),
            vec![],
            Some(
                row()
                    .gap(8.0)
                    .items_center()
                    .children(continue_to_github(s, t, "remote-access-continue-to-github"))
                    .child(small(t, copy("account.cancel"), ButtonVariant::Ghost, "remote-access-cancel-sign-in").on_press(|s: &mut State| s.remote_access_cancel_sign_in())),
            ),
        )
    } else if let Some(session) = &m.session {
        let login = session.user.as_ref().map_or("github", |u| u.github_login.as_str());
        let active = m.entitlement.as_ref().map_or(m.fleet_hosts.len() as u32, |e| e.active_hosts);
        let plan = m.entitlement.as_ref().map_or("free", |e| e.plan.as_str());
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            &fill("account.login", &[("login", login)]),
            Some(icon(glyph("Github"), 14.0).color(t.colors.muted_foreground).a11y_hidden()),
            vec![muted(t, plan_summary_label(plan, active, max))],
            Some(
                small(t, copy("account.signOut"), ButtonVariant::Ghost, "remote-access-sign-out")
                    .disabled(m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_out()),
            ),
        )
    } else {
        row_with(
            s,
            t,
            anchor::ACCOUNT,
            copy("account.signIn"),
            Some(icon(glyph("Github"), 14.0).color(t.colors.muted_foreground).a11y_hidden()),
            vec![muted(t, fill("account.signIn.description", &[("max", &max.to_string())]))],
            Some(
                small(t, copy("account.signIn"), ButtonVariant::Secondary, "remote-access-sign-in")
                    .disabled(m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth()),
            ),
        )
    };
    content.push(card(t, "remote-access-account-card", vec![r]));
    if m.session.is_none() && m.error.is_some() && s.troupe_connect.oauth_poll.is_none() && m.host_status.as_ref().is_none_or(|h| !h.linked) {
        let retry = small(t, copy("account.tryAgain"), ButtonVariant::Secondary, "remote-access-sign-in-retry")
            .on_press(|s: &mut State| s.troupe_connect_sign_in_oauth());
        content.push(toned_notice_with(t, "remote-access-account-error", Tone::Danger, copy("account.error"), Some(retry)));
    }
    stacked(t, "remote-access-account-group", copy("account.title"), "", content)
}

/// A neutral tag (`This computer`, `This device`).
pub(crate) fn tag(t: &Tokens, key: impl Into<String>, words: &str) -> El {
    let c = &t.colors;
    row()
        .key(key.into())
        .px(6.0)
        .py(1.0)
        .radius(4.0)
        .fill(c.foreground.alpha(0.08))
        .child(text(words.to_owned()).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line())
}

/// The 32 px rounded tile a device or computer row leads with.
pub(crate) fn icon_tile(t: &Tokens, name: &str) -> El {
    let c = &t.colors;
    row()
        .w(32.0)
        .h(32.0)
        .radius(6.0)
        .fill(c.foreground.alpha(0.05))
        .center()
        .a11y_hidden()
        .child(icon(glyph(name), 14.0).color(c.muted_foreground))
}

/// Advanced, collapsed: Web address, Same Wi-Fi and End-to-end encrypted only, your own Troupe
/// Connect server, token sign-in, the downloaded repositories folder and "Let my devices make
/// changes", then a note on when to change them. Its rows build only while it is open.
fn advanced(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let summary = copy("advanced.summary");
    if !s.settings_ui.open.contains(&ADVANCED) {
        return advanced_card(s, t, summary, vec![]);
    }
    let m = &s.troupe_connect.model;
    let name = s.remote_access_name();
    let mut rows = crate::settings_remote_access_connection_view::rows(s, t, phone, layer);
    let url = row()
        .gap(8.0)
        .items_center()
        .w(if phone { 200.0 } else { 280.0 })
        .child(
            field(t, &s.troupe_connect.url_edit, copy("advanced.serverUrl"), phone)
                .key("remote-access-server-url-input")
                .on_edit(|s: &mut State| {
                    s.troupe_connect.url_dirty = true;
                    &mut s.troupe_connect.url_edit
                }),
        )
        .child(small(t, copy("advanced.save"), ButtonVariant::Secondary, "remote-access-save-server-url").on_press(|s: &mut State| s.troupe_connect_save_url()));
    rows.push(row_with(s, t, anchor::SERVER_URL, copy("advanced.serverUrl"), None, vec![muted(t, copy("advanced.serverUrl.description"))], Some(url)));
    if m.session.is_none() {
        let empty = s.troupe_connect.token_edit.text.trim().is_empty();
        let token = row()
            .gap(8.0)
            .items_center()
            .w(if phone { 200.0 } else { 280.0 })
            .child(
                field(t, &s.troupe_connect.token_edit, copy("advanced.token"), phone)
                    .key("remote-access-token-input")
                    .on_edit(|s: &mut State| &mut s.troupe_connect.token_edit),
            )
            .child(
                small(t, copy("advanced.token.action"), ButtonVariant::Secondary, "remote-access-token-sign-in-button")
                    .disabled(empty || m.loading)
                    .on_press(|s: &mut State| s.troupe_connect_sign_in_token()),
            );
        rows.push(row_with(s, t, anchor::TOKEN_SIGN_IN, copy("advanced.token"), None, vec![muted(t, copy("advanced.token.description"))], Some(token)));
    }
    if m.host_status.is_some() {
        let folder = row()
            .gap(8.0)
            .items_center()
            .w(if phone { 200.0 } else { 280.0 })
            .child(
                field(t, &s.troupe_connect.workspace_edit, copy("advanced.workspace"), phone)
                    .key("remote-access-workspace-input")
                    .on_edit(|s: &mut State| &mut s.troupe_connect.workspace_edit),
            )
            .child(small(t, copy("advanced.save"), ButtonVariant::Secondary, "remote-access-save-workspace").on_press(|s: &mut State| {
                let root = s.troupe_connect.workspace_edit.text.trim().to_owned();
                s.troupe_connect_update_settings(json!({ "workspaceRoot": root }));
            }));
        rows.push(row_with(
            s,
            t,
            anchor::WORKSPACE_FOLDER,
            copy("advanced.workspace"),
            None,
            vec![muted(t, fill("advanced.workspace.description", &[("name", &name)]))],
            Some(folder),
        ));
    }
    rows.push(crate::settings_remote_access_devices_view::writes_row(s, t));
    rows.push(col().key("remote-access-advanced-note").w_full().px(16.0).py(12.0).child(muted(t, copy("advanced.connection.note"))));
    advanced_card(s, t, summary, rows)
}

/// The Advanced disclosure as one full-width card with its title inside, as React's
/// `layout="stacked"` draws it: built as on a narrow column, so it never splits.
fn advanced_card(s: &State, t: &'static Tokens, summary: &str, rows: Vec<El>) -> El {
    ui::settings::page(0.0, || crate::settings_pages::disclosure(s, t, ADVANCED, copy("advanced.title"), "", summary, rows))
}

/// A group of this page: its heading above its content, as React's `layout="stacked"` and the
/// mockup draw it, never in the split heading column.
pub(crate) fn stacked(t: &Tokens, key: &str, title: &str, meta: &str, content: Vec<El>) -> El {
    let heading = ui::settings::Heading { title, meta, ..Default::default() };
    ui::settings::section(t, key, heading, ui::settings::Layout::Stacked, vec![], content)
}

/// The page, top to bottom: the hero, Devices, Your computers, Account and Advanced.
pub fn page(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let mut out = vec![hero(s, t, phone)];
    out.extend(account_error(s, t));
    ui::settings::after_lead();
    out.push(crate::settings_remote_access_devices_view::devices(s, t, phone, layer));
    out.extend(crate::settings_remote_access_computers_view::computers(s, t, phone, layer));
    out.push(account(s, t));
    out.push(advanced(s, t, phone, layer));
    crate::settings_remote_access_computers_view::add_computer_dialog(s, t, phone, layer);
    out
}

/// The mono URL line with its Copy button (Web address, Add a device).
/// A URL with its Copy button; `label` is the button's words (React uses a key per place).
pub(crate) fn url_line(
    t: &'static Tokens,
    key: &str,
    url: &str,
    label: &'static str,
    on_copy: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(url.to_owned()).font(mono(12.0, 400.0, 16.0)).color(c.foreground).wrap_anywhere().grow(1.0).min_w(0.0))
        .child(
            Button::new(label)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .icon(glyph("Copy"))
                .build(t)
                .key(format!("{key}-copy"))
                .on_press(on_copy),
        )
}
