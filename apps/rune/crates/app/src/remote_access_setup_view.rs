//! "Set up remote access" view (React `SetupRemoteAccessDialog.tsx` and `setup-steps.tsx`): a
//! modal with the step line "Step N of 2", then Sign in (with this computer's name to edit) and
//! Connect your phone. A device that asks to join turns the same dialog into its approval (Full
//! control or View only, Allow, Deny), then into Done. Also the last first-run card, "Open Troupe
//! from your phone" (React `ServerSetupWizard` `PhoneCard`). Every string comes from
//! `model::remote_access`.
//!
//! Keyboard as React's: Return presses the focused control, and in the name and code fields it
//! signs in and allows; Escape closes; Tab follows the order drawn. A device that asks focuses its
//! picked choice (or its code field), and Done takes focus after Allow.
//!
//! Design: the chosen card is `foreground/0.03` with a `foreground/0.12` ring and a filled dot,
//! never blue and never a coloured bar; each state holds at most one default button.

use model::device_trust::{DeviceDisplayState, RemotePolicy, device_display_state};
use model::remote_access::{copy, fill};
use rune::{El, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};
use ui::overlay::{Dialog, FieldMenu as _};
use ui::settings::{Tone, toned_notice, toned_notice_with};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::remote_access_setup::{KEY, PhoneState, SignInPhase, Step};
use crate::settings_remote_access_view::{continue_to_github, glyph, muted};

/// The QR's side (React `size={144}`).
const QR_SIDE: f32 = 144.0;

fn touch(button: El, phone: bool) -> El {
    if phone { button.min_h(44.0) } else { button }
}

/// A button of this dialog: Return presses it while focused, as a web button does.
fn action(button: El, phone: bool, key: &str) -> El {
    touch(button, phone).key(key.to_owned()).press_on_return()
}

/// Focus `key` when this element mounts (React `autoFocus`).
fn focus_on_mount(e: El, key: &'static str) -> El {
    e.on_mount(move |_: &mut State, tx: &mut Tx| tx.focus(key, false))
}

/// A 14 px muted paragraph.
fn body_text(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(sans(14.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap().w_full()
}

/// [`body_text`] for a copy line, each filled value in the foreground ink, `{code}` in mono.
fn filled(t: &Tokens, key: &str, vars: &[(&str, &str)]) -> El {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = copy(key);
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|i| open + i) else { break };
        out.push_str(&rest[..open]);
        let name = &rest[open + 1..close];
        match vars.iter().find(|(k, _)| *k == name) {
            Some((_, value)) => {
                let start = out.len();
                out.push_str(value);
                let span = rune::Span::new(start, out.len()).weight(600.0).color(t.colors.foreground);
                spans.push(if name == "code" { span.mono() } else { span });
            }
            None => out.push_str(&rest[open..=close]),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    body_text(t, out).spans(spans)
}

fn error_line(t: &Tokens, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).role("alert").font(sans(12.0, 400.0, 16.0)).color(t.colors.destructive).wrap().w_full()
}

/// A muted spinner and one line ("Finish signing in…", "Waiting for your phone…").
fn waiting(t: &Tokens, key: &str, words: impl Into<String>, action: Option<El>) -> El {
    let c = &t.colors;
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
        .border(1.0, c.border)
        .child(Spinner::new().size(12.0).decorative().build(c.muted_foreground, false))
        .child(text(words.into()).font(sans(14.0, 400.0, 20.0)).color(c.foreground).wrap().grow(1.0).min_w(0.0))
        .children(action)
}

/// The dialog, while the flow is open.
pub(crate) fn dialog(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let ui = &s.remote_access_setup;
    if !ui.open {
        return;
    }
    let c = &t.colors;
    let name = s.remote_access_name();
    let n = ui.step.number();
    let state = if ui.step == Step::Open { s.remote_access_setup_phone() } else { PhoneState::Waiting };
    let title = match (ui.step, state) {
        (Step::SignIn, _) => fill("setup.signIn.title", &[("name", &name)]),
        (Step::Open, PhoneState::Asking(d)) => fill("approve.title", &[("device", &d.name), ("name", &name)]),
        (Step::Open, PhoneState::Done(d)) => fill("approve.done.title", &[("device", &d.name)]),
        (Step::Open, PhoneState::Waiting) => copy("setup.phone.title").to_owned(),
    };
    let bars = row().gap(4.0).a11y_hidden().children((1..=2u8).map(|i| {
        el().w(16.0).h(2.0).radius(1.0).fill(if i <= n { c.foreground } else { c.foreground.alpha(0.2) })
    }));
    let step_line = row()
        .key("remote-access-setup-step-line")
        .w_full()
        .items_center()
        .gap(12.0)
        .child(bars)
        .child(text(fill("setup.stepLine", &[("n", &n.to_string())])).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    let body = match (ui.step, state) {
        (Step::SignIn, _) => sign_in_step(s, t, phone, &name),
        (Step::Open, PhoneState::Waiting) => phone_step(s, t, phone, &name),
        (Step::Open, PhoneState::Asking(device)) => approve_step(s, t, phone, device),
        (Step::Open, PhoneState::Done(device)) => done_step(s, t, phone, &name, device),
    };
    let mut dialog = Dialog::new(KEY, title).eyebrow(step_line).child(body);
    if let PhoneState::Done(_) = state {
        dialog = dialog.title_icon(
            row()
                .key("remote-access-setup-done-icon")
                .w(20.0)
                .h(20.0)
                .radius(10.0)
                .center()
                .fill(c.success.alpha(0.1))
                .a11y_hidden()
                .child(icon(glyph("Check"), 12.0).color(c.success)),
        );
    }
    dialog.open(s.overlays.is_open(KEY)).on_close(|s: &mut State| s.remote_access_setup_close()).build(t, layer);
}

/// A quiet text button: 12 px foreground, underlined (React `InlineLink`).
fn inline_link(t: &Tokens, words: &str, key: &str) -> El {
    let c = &t.colors;
    text(words.to_owned())
        .key(key.to_owned())
        .role("button")
        .font(sans(12.0, 400.0, 16.0))
        .color(c.foreground)
        .spans(vec![rune::Span::new(0, words.len()).underline(c.foreground)])
        .single_line()
        .focusable(true)
        .focus_ring(2.0, 2.0, c.focus_ring)
        .press_on_return()
}

fn not_now(t: &'static Tokens, phone: bool) -> El {
    action(Button::new(copy("setup.notNow")).variant(ButtonVariant::Ghost).build(t), phone, "remote-access-setup-not-now")
        .on_press(|s: &mut State| s.remote_access_setup_close())
}

// ── Step 1: Sign in ────────────────────────────────────────────────────────

fn sign_in_step(s: &State, t: &'static Tokens, phone: bool, name: &str) -> El {
    let c = &t.colors;
    let phase = s.remote_access_setup_sign_in_phase();
    let typed = s.remote_access_setup.name.text.trim();
    let link_name = if typed.is_empty() { name } else { typed };
    let vars = [("name", link_name)];
    let mut body =
        col().key("remote-access-setup-sign-in").w_full().gap(16.0).child(body_text(t, fill("setup.signIn.body", &[("name", name)])));
    match phase {
        SignInPhase::SigningIn => {
            let cancel = Button::new(copy("account.cancel"))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .key("remote-access-setup-cancel-sign-in")
                .press_on_return()
                .on_press(|s: &mut State| s.remote_access_setup_cancel_sign_in());
            let actions = row()
                .gap(8.0)
                .items_center()
                .children(continue_to_github(s, t, "remote-access-setup-continue-to-github"))
                .child(cancel);
            body = body.child(waiting(t, "remote-access-setup-signing-in", copy("account.signingIn"), Some(actions)));
        }
        SignInPhase::Linking => {
            body = body.child(waiting(t, "remote-access-setup-linking", fill("setup.signIn.linking", &vars), None));
        }
        SignInPhase::Limit => {
            let this_id = s.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.as_str());
            let hosts = s.troupe_connect.model.fleet_hosts.iter().filter(|h| Some(h.host_id.as_str()) != this_id).map(|host| {
                let id = host.host_id.clone();
                let label = format!("{} {}", copy("setup.signIn.disconnect"), host.display_name);
                row()
                    .key(format!("remote-access-setup-limit-{}", host.host_id))
                    .role("listitem")
                    .w_full()
                    .min_h(44.0)
                    .px(12.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_center()
                    .child(icon(glyph("Monitor"), 14.0).color(c.muted_foreground).a11y_hidden())
                    .child(text(host.display_name.clone()).font(sans(14.0, 400.0, 20.0)).color(c.foreground).single_line().truncate().grow(1.0).min_w(0.0))
                    .child(
                        touch(
                            Button::new(copy("setup.signIn.disconnect")).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).build(t),
                            phone,
                        )
                        .key(format!("remote-access-setup-disconnect-{}", host.host_id))
                        .label(label)
                        .press_on_return()
                        .on_press(move |s: &mut State| s.remote_access_setup_disconnect(&id)),
                    )
            });
            body = body.child(
                col()
                    .key("remote-access-setup-limit")
                    .w_full()
                    .gap(8.0)
                    .child(toned_notice(t, "remote-access-setup-limit-notice", Tone::Warning, &fill("setup.signIn.limit", &vars)))
                    .child(col().role("list").w_full().radius(8.0).border(1.0, c.border).children(hosts)),
            );
        }
        SignInPhase::LinkError => {
            let retry = Button::new(copy("account.tryAgain"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .key("remote-access-setup-retry-link")
                .press_on_return()
                .on_press(|s: &mut State| s.remote_access_setup_retry_link());
            body = body.child(
                toned_notice_with(t, "remote-access-setup-link-error", Tone::Danger, &fill("setup.signIn.linkError", &vars), Some(retry)).role("alert"),
            );
        }
        SignInPhase::Error => {
            body = body.child(toned_notice(t, "remote-access-setup-sign-in-error", Tone::Danger, copy("account.error")).role("alert"));
        }
        SignInPhase::Idle => {}
    }
    if !matches!(phase, SignInPhase::Idle | SignInPhase::Error) {
        return body.child(row().w_full().items_center().child(not_now(t, phone)));
    }
    let field = focus_on_mount(
        ui::Input::new(&s.remote_access_setup.name)
            .label(copy("setup.signIn.name"))
            .coarse(phone)
            .build(t)
            .key("remote-access-setup-name")
            .w_full()
            .on_edit_menu(|s: &mut State| &mut s.remote_access_setup.name)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.remote_access_setup_sign_in()),
        "remote-access-setup-name",
    );
    let sign_in = action(Button::new(copy("setup.signIn.action")).icon(glyph("Github")).build(t), phone, "remote-access-setup-sign-in-action")
        .on_press(|s: &mut State| s.remote_access_setup_sign_in());
    let expanded = s.remote_access_setup.own_server;
    let own_server = inline_link(t, copy("setup.signIn.ownServer"), "remote-access-setup-own-server-toggle")
        .expanded(expanded)
        .on_press(|s: &mut State| s.remote_access_setup.own_server = !s.remote_access_setup.own_server);
    body = body
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text(copy("setup.signIn.name")).font(sans(14.0, 500.0, 20.0)).color(c.foreground).a11y_hidden())
                .child(field),
        )
        .child(
            row()
                .key("remote-access-setup-sign-in-actions")
                .w_full()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(sign_in)
                .child(not_now(t, phone))
                .child(el().grow(1.0))
                .child(own_server),
        );
    if expanded {
        body = body.child(own_server_form(s, t, phone));
    }
    body
}

/// "I run my own server" expands the server URL field inline.
fn own_server_form(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let typed = s.troupe_connect.url_edit.text.trim();
    let unchanged = typed.is_empty() || typed == s.troupe_connect.model.connect_url;
    let field = ui::panel_field(t, &s.troupe_connect.url_edit, copy("advanced.serverUrl"), phone)
        .key("remote-access-setup-server-url")
        .w_full()
        .on_edit(|s: &mut State| {
            s.troupe_connect.url_dirty = true;
            &mut s.troupe_connect.url_edit
        });
    row()
        .key("remote-access-setup-own-server")
        .w_full()
        .gap(8.0)
        .items_end()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(copy("advanced.serverUrl")).font(sans(12.0, 500.0, 16.0)).color(c.foreground))
                .child(field),
        )
        .child(
            touch(Button::new(copy("advanced.save")).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).disabled(unchanged).build(t), phone)
                .key("remote-access-setup-save-server-url")
                .press_on_return()
                .on_press(|s: &mut State| s.troupe_connect_save_url()),
        )
}

// ── Step 2: Connect your phone ─────────────────────────────────────────────

fn phone_step(s: &State, t: &'static Tokens, phone: bool, name: &str) -> El {
    let c = &t.colors;
    let login = s.remote_access_login().unwrap_or_default();
    let app = s.remote_access_app_url();
    let app = app.trim_start_matches("https://").trim_start_matches("http://");
    let vars = [("name", name), ("login", login.as_str()), ("app", app)];
    let mut body = col().key("remote-access-setup-open").w_full().gap(16.0);
    let link_url = s.remote_access_host_link().filter(|_| s.remote_access_setup_reachable());
    if link_url.is_some() {
        let keys = ["setup.phone.step1", "setup.phone.step2", "setup.phone.step3"];
        let lines = keys.iter().enumerate().map(|(i, key)| {
            row()
                .role("listitem")
                .w_full()
                .gap(8.0)
                .items_start()
                .child(
                    row()
                        .w(20.0)
                        .h(20.0)
                        .radius(10.0)
                        .center()
                        .fill(c.foreground.alpha(0.08))
                        .a11y_hidden()
                        .child(text((i + 1).to_string()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground)),
                )
                .child(col().grow(1.0).min_w(0.0).child(filled(t, key, &vars)))
        });
        let mut qr_row = row().key("remote-access-setup-qr-row").w_full().gap(24.0).items_center().flex_wrap();
        if let Some((_, qr)) = s.remote_access_setup.qr.as_ref().filter(|(built, _)| Some(built) == link_url.as_ref()) {
            qr_row = qr_row.child(
                row()
                    .padding(8.0)
                    .radius(12.0)
                    .fill(rune::Color::WHITE)
                    .child(el().key("remote-access-setup-qr").role("img").label("QR code").w(QR_SIDE).h(QR_SIDE).pixels(qr)),
            );
        }
        qr_row = qr_row.child(col().role("list").grow(1.0).min_w(0.0).gap(10.0).children(lines));
        body = body
            .child(qr_row)
            .child(waiting(t, "remote-access-setup-waiting", copy("setup.phone.waiting"), None))
            .child(muted(t, fill("setup.phone.keepAwake", &[("name", name)])).key("remote-access-setup-keep-awake"));
    } else {
        body = body.child(
            col()
                .key("remote-access-setup-connecting")
                .w_full()
                .gap(4.0)
                .child(waiting(t, "remote-access-setup-connecting-line", fill("status.connecting.title", &vars), None))
                .child(muted(t, copy("status.connecting.body"))),
        );
    }
    if let Some(error) = &s.troupe_connect.full_control_error {
        let retry = Button::new(copy("account.tryAgain"))
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key("remote-access-setup-retry")
            .press_on_return()
            .on_press(|s: &mut State| s.remote_access_setup_prepare());
        body = body.child(toned_notice_with(t, "remote-access-setup-prepare-error", Tone::Danger, error, Some(retry)).role("alert"));
    }
    let mut actions = row().key("remote-access-setup-phone-actions").w_full().gap(8.0).items_center();
    if link_url.is_some() {
        let copied = s.remote_access_setup.copied_until.is_some();
        actions = actions.child(
            action(
                Button::new(copy("setup.phone.copyLink")).icon(glyph(if copied { "Check" } else { "Copy" })).variant(ButtonVariant::Ghost).build(t),
                phone,
                "remote-access-setup-copy-link",
            )
            .on_press(|s: &mut State, tx: &mut Tx| s.remote_access_setup_copy_link(tx)),
        );
    }
    let later = action(Button::new(copy("setup.phone.later")).variant(ButtonVariant::Ghost).build(t), phone, "remote-access-setup-later")
        .on_press(|s: &mut State| s.remote_access_setup_close());
    body.child(actions.child(el().grow(1.0)).child(later))
}

// ── A device asks to join ──────────────────────────────────────────────────

/// "Full control" or "View only": a card that shows which one is picked.
fn choice(s: &State, t: &'static Tokens, device_id: &str, access: DeviceAccess, blocked: Option<&str>) -> El {
    let c = &t.colors;
    let (key, label, line) = match access {
        DeviceAccess::FullControl => ("remote-access-setup-full", copy("approve.full"), copy("approve.full.description")),
        DeviceAccess::ViewOnly => ("remote-access-setup-view-only", copy("approve.view"), copy("approve.view.description")),
    };
    let selected = s.remote_access_setup_access(device_id) == access;
    let busy = s.device_trust.list.is_busy(device_id);
    let disabled = busy || blocked.is_some();
    let chosen = selected && blocked.is_none();
    let dot = row().w(14.0).h(14.0).radius(7.0).border(1.0, if selected { c.foreground } else { c.input }).center().a11y_hidden().child(
        el().w(6.0).h(6.0).radius(3.0).fill(if selected { c.foreground } else { rune::Color::TRANSPARENT }),
    );
    let mut card = row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .checked(selected)
        .focusable(!disabled)
        .grow(1.0)
        .min_w(0.0)
        .min_h(44.0)
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .items_start()
        .radius(8.0)
        .border(1.0, if chosen { c.foreground.alpha(0.12) } else { c.border })
        .child(dot.mt(3.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(label.to_owned()).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                .child(text(blocked.unwrap_or(line).to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap()),
        );
    if chosen {
        card = card.fill(c.foreground.alpha(0.03));
    }
    if disabled {
        return card.disabled(true).opacity(if blocked.is_some() { 0.8 } else { 1.0 });
    }
    let id = device_id.to_owned();
    card.press_on_return().on_press(move |s: &mut State| s.remote_access_setup_pick(&id, access))
}

fn approve_step(s: &State, t: &'static Tokens, phone: bool, device: &DevicePublic) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let list = &s.device_trust.list;
    let live = list.pending_approval_codes.get(&id).map(|code| model::device_changes::format_approval_code(code));
    let busy = list.is_busy(&id);
    let blocked = (s.device_trust_policy() == RemotePolicy::ViewOnly).then(|| copy("conflict.adminViewOnly"));
    let mut body = col()
        .key("remote-access-setup-approve")
        .w_full()
        .gap(16.0)
        .child(filled(t, "approve.body", &[("code", live.as_deref().unwrap_or("…"))]).key("remote-access-setup-approve-body"));
    // Once approved (Full control still out) the code is checked: no field to type it.
    if live.is_none() && device_display_state(device) == DeviceDisplayState::Pending {
        let empty = rune::TextEdit::new("");
        let edit = s.device_trust.manual_codes.get(&id).unwrap_or(&empty);
        let edit_id = id.clone();
        let change_id = id.clone();
        body = body.child(focus_on_mount(
            text_input(edit, ui::type_::mono(14.0, 400.0, 20.0))
                .single_line()
                .align_y(rune::Align::Center)
                .key("remote-access-setup-manual-code")
                .label(format!("Code shown on {}", device.name))
                .placeholder("6-digit code".to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w(144.0)
                .h(if phone { 44.0 } else { 36.0 })
                .px(12.0)
                .radius(8.0)
                .fill(c.background)
                .border(1.0, c.input)
                .disabled(busy)
                .on_edit_menu(move |s: &mut State| s.manual_code_edit(&edit_id))
                .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&change_id))
                .on_submit(|s: &mut State, _tx: &mut Tx| s.remote_access_setup_allow()),
            "remote-access-setup-manual-code",
        ));
    }
    let full = choice(s, t, &id, DeviceAccess::FullControl, blocked);
    let view = choice(s, t, &id, DeviceAccess::ViewOnly, None);
    let picked = s.remote_access_setup_access(&id);
    let (full, view) = if live.is_none() {
        (full, view)
    } else if picked == DeviceAccess::FullControl {
        (focus_on_mount(full, "remote-access-setup-full"), view)
    } else {
        (full, focus_on_mount(view, "remote-access-setup-view-only"))
    };
    body = body.child(row().key("remote-access-setup-choices").w_full().gap(12.0).items_stretch().child(full).child(view));
    if let Some((_, message)) = list.action_error.as_ref().filter(|(err_id, _)| *err_id == id) {
        body = body.child(error_line(t, "remote-access-setup-approve-error", *message));
    }
    let ready = !busy && s.effective_approval_code(&id).len() == 6;
    body.child(
        row()
            .key("remote-access-setup-approve-actions")
            .w_full()
            .gap(8.0)
            .items_center()
            .child(
                action(Button::new(copy("approve.allow")).disabled(!ready).build(t), phone, "remote-access-setup-allow")
                    .on_press(|s: &mut State| s.remote_access_setup_allow()),
            )
            .child(
                action(Button::new(copy("approve.deny")).variant(ButtonVariant::Ghost).disabled(busy).build(t), phone, "remote-access-setup-deny")
                    .on_press(|s: &mut State| s.remote_access_setup_deny()),
            ),
    )
}

// ── The device is in ───────────────────────────────────────────────────────

fn done_step(s: &State, t: &'static Tokens, phone: bool, name: &str, device: &DevicePublic) -> El {
    let key = if device.access == DeviceAccess::FullControl { "approve.done.bodyFull" } else { "approve.done.bodyView" };
    let mut body = col().key("remote-access-setup-done-step").w_full().gap(16.0).child(body_text(t, fill(key, &[("name", name)])));
    if let Some((_, message)) = s.device_trust.list.action_error.as_ref().filter(|(err_id, _)| *err_id == device.id) {
        body = body.child(error_line(t, "remote-access-setup-done-error", *message));
    }
    let done = focus_on_mount(
        action(Button::new(copy("approve.done.action")).build(t), phone, "remote-access-setup-done").on_press(|s: &mut State| s.remote_access_setup_close()),
        "remote-access-setup-done",
    );
    let another = action(Button::new(copy("approve.done.another")).variant(ButtonVariant::Secondary).build(t), phone, "remote-access-setup-another")
        .on_press(|s: &mut State| s.remote_access_setup_another());
    body.child(row().key("remote-access-setup-done-actions").w_full().gap(8.0).items_center().child(done).child(another))
}

// ── First run: Open Troupe from your phone ─────────────────────────────────

/// The last first-run card (#2840 spec section 3.1, D15), in place of the "Let other devices
/// make changes" switch: **Set up** or **Not now**.
pub(crate) fn first_run_phone_card(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    let w = &s.first_run.wizard;
    let busy = w.submitting;
    let mut card = col()
        .key("first-run-phone-card")
        .role("region")
        .label(copy("firstRun.phone.title"))
        .w_full()
        .max_w(448.0)
        .padding(20.0)
        .gap(16.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(
                    row()
                        .w(36.0)
                        .h(36.0)
                        .radius(8.0)
                        .center()
                        .fill(c.foreground.alpha(0.05))
                        .child(icon(glyph("Smartphone"), 16.0).color(c.muted_foreground).a11y_hidden()),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(copy("firstRun.phone.title")).font(sans(16.0, 600.0, 24.0)).color(c.foreground).role("heading"))
                        .child(body_text(t, copy("firstRun.phone.body"))),
                ),
        );
    if let Some(problem) = &w.form_error {
        card = card.child(text(problem.clone()).role("alert").font(sans(14.0, 400.0, 20.0)).color(c.destructive).wrap().w_full());
    }
    let mut set_up = Button::new(copy("firstRun.phone.setUp")).disabled(busy);
    if busy {
        set_up = set_up.leading(Spinner::new().size(14.0).decorative().build(c.primary_foreground, false));
    }
    card.child(
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new(copy("firstRun.phone.notNow"))
                    .variant(ButtonVariant::Ghost)
                    .disabled(busy)
                    .build(t)
                    .key("first-run-phone-not-now")
                    .on_press(|s: &mut State| s.first_run_finish(false)),
            )
            .child(set_up.build(t).key("first-run-phone-set-up").on_press(|s: &mut State| s.first_run_finish(true))),
    )
}
