//! "Set up remote access" view (#2840 spec section 3.2; React `SetupRemoteAccessDialog.tsx` and
//! `setup-steps.tsx`): a modal with the step line "Step N of 3", then Sign in, Name and access,
//! and Open it on your phone. Also the last first-run card, "Open Troupe from your phone"
//! (React `ServerSetupWizard` `PhoneCard`). Every string comes from `model::remote_access`.
//!
//! Design: the chosen option card is `foreground/0.03` with a `foreground/0.12` ring, never blue
//! and never a coloured bar; the flow holds one default button per step.

use model::device_trust::RemotePolicy;
use model::remote_access::{copy, fill};
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use troupe_protocol::ws::DeviceAccess;
use ui::overlay::Dialog;
use ui::settings::{Tone, toned_notice, toned_notice_with};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::remote_access_setup::{Choice, KEY, SignInPhase, Step};
use crate::settings_remote_access_view::{continue_to_github, glyph, link, muted};

/// The QR's side (React `size={128}`).
const QR_SIDE: f32 = 128.0;

fn touch(button: El, phone: bool) -> El {
    if phone { button.min_h(44.0) } else { button }
}

/// A 14 px muted paragraph.
fn body_text(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into()).font(sans(14.0, 400.0, 20.0)).color(t.colors.muted_foreground).wrap().w_full()
}

fn error_line(t: &Tokens, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).role("alert").font(sans(12.0, 400.0, 16.0)).color(t.colors.destructive).wrap().w_full()
}

/// A muted spinner and one line ("Finish signing in…", "Linking HOME…").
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
    let title = match ui.step {
        Step::SignIn => fill("setup.signIn.title", &[("name", &name)]),
        Step::Access => copy("setup.access.title").to_owned(),
        Step::Open => fill("setup.open.title", &[("name", &name)]),
    };
    let dashes = row().gap(4.0).a11y_hidden().children((1..=3u8).map(|i| {
        el().w(16.0).h(2.0).radius(1.0).fill(if i <= n { c.foreground } else { c.foreground.alpha(0.2) })
    }));
    let step_line = row()
        .key("remote-access-setup-step-line")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(text(fill("setup.stepLine", &[("n", &n.to_string())])).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground))
        .child(dashes);
    let body = match ui.step {
        Step::SignIn => sign_in_step(s, t, phone, &name),
        Step::Access => access_step(s, t, phone),
        Step::Open => open_step(s, t, phone, &name),
    };
    let spacer = || el().grow(1.0);
    let not_now = || {
        touch(
            Button::new(copy("setup.notNow")).variant(ButtonVariant::Ghost).build(t).key("remote-access-setup-not-now"),
            phone,
        )
        .on_press(|s: &mut State| s.remote_access_setup_close())
    };
    let mut dialog = Dialog::new(KEY, title).eyebrow(step_line).child(body);
    match ui.step {
        Step::SignIn => dialog = dialog.footer(not_now()).footer(spacer()),
        Step::Access => {
            let busy = ui.saving.is_some() || ui.name.text.trim().is_empty();
            dialog = dialog.footer(not_now()).footer(spacer()).footer(
                touch(Button::new(copy("setup.access.continue")).disabled(busy).build(t).key("remote-access-setup-continue"), phone)
                    .on_press(|s: &mut State| s.remote_access_setup_continue()),
            );
        }
        Step::Open => {
            let done = if s.remote_access_setup_joined().is_some() {
                Button::new(copy("addDevice.done")).build(t).key("remote-access-setup-done")
            } else {
                Button::new(copy("setup.open.later")).variant(ButtonVariant::Ghost).build(t).key("remote-access-setup-later")
            };
            dialog = dialog.footer(spacer()).footer(touch(done, phone).on_press(|s: &mut State| s.remote_access_setup_close()));
        }
    }
    dialog
        .open(s.overlays.is_open(KEY))
        .on_close(|s: &mut State| s.remote_access_setup_close())
        .build(t, layer);
}

// ── Step 1: Sign in ────────────────────────────────────────────────────────

fn sign_in_step(s: &State, t: &'static Tokens, phone: bool, name: &str) -> El {
    let c = &t.colors;
    let phase = s.remote_access_setup_sign_in_phase();
    let vars = [("name", name)];
    let mut body = col().key("remote-access-setup-sign-in").w_full().gap(16.0).child(body_text(t, fill("setup.signIn.body", &vars)));
    match phase {
        SignInPhase::SigningIn => {
            let cancel = Button::new(copy("account.cancel"))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .key("remote-access-setup-cancel-sign-in")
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
        SignInPhase::Idle | SignInPhase::Error | SignInPhase::LinkError => {
            if phase == SignInPhase::Error {
                body = body.child(toned_notice(t, "remote-access-setup-sign-in-error", Tone::Danger, copy("account.error")).role("alert"));
            }
            if phase == SignInPhase::LinkError {
                let retry = Button::new(copy("account.tryAgain"))
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("remote-access-setup-retry-link")
                    .on_press(|s: &mut State| s.remote_access_setup_retry_link());
                body = body.child(
                    toned_notice_with(t, "remote-access-setup-link-error", Tone::Danger, &fill("setup.signIn.linkError", &vars), Some(retry)).role("alert"),
                );
            } else {
                body = body.child(
                    touch(Button::new(copy("setup.signIn.action")).icon(glyph("Github")).build(t), phone)
                        .key("remote-access-setup-sign-in-action")
                        .w_full()
                        .on_press(|s: &mut State| s.remote_access_setup_sign_in()),
                );
            }
        }
    }
    if matches!(phase, SignInPhase::Idle | SignInPhase::Error) {
        body = body.child(own_server(s, t, phone));
    }
    body
}

/// "I run my own server" expands the server URL field inline.
fn own_server(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let expanded = s.remote_access_setup.own_server;
    let mut out = col().key("remote-access-setup-own-server").w_full().gap(8.0).child(
        row().child(
            link(t, copy("setup.signIn.ownServer"), "remote-access-setup-own-server-toggle")
                .expanded(expanded)
                .on_press(|s: &mut State| s.remote_access_setup.own_server = !s.remote_access_setup.own_server),
        ),
    );
    if expanded {
        let typed = s.troupe_connect.url_edit.text.trim();
        let unchanged = typed.is_empty() || typed == s.troupe_connect.model.connect_url;
        let field = ui::panel_field(t, &s.troupe_connect.url_edit, copy("advanced.serverUrl"), phone)
            .key("remote-access-setup-server-url")
            .w_full()
            .on_edit(|s: &mut State| {
                s.troupe_connect.url_dirty = true;
                &mut s.troupe_connect.url_edit
            });
        out = out.child(
            row()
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
                    touch(
                        Button::new(copy("advanced.save")).variant(ButtonVariant::Secondary).size(ButtonSize::Xs).disabled(unchanged).build(t),
                        phone,
                    )
                    .key("remote-access-setup-save-server-url")
                    .on_press(|s: &mut State| s.troupe_connect_save_url()),
                ),
        );
    }
    out
}

// ── Step 2: Name and access ────────────────────────────────────────────────

fn option_card(s: &State, t: &'static Tokens, phone: bool, choice: Choice, label: &str, line: &str, disabled: bool) -> El {
    let c = &t.colors;
    let selected = s.remote_access_setup.choice == choice;
    let key = match choice {
        Choice::Changes => "remote-access-setup-changes",
        Choice::View => "remote-access-setup-view-only",
    };
    let chosen = selected && !disabled;
    let dot = row().w(14.0).h(14.0).radius(7.0).border(1.0, if selected { c.foreground } else { c.input }).center().a11y_hidden().child(
        el().w(6.0).h(6.0).radius(3.0).fill(if selected { c.foreground } else { rune::Color::TRANSPARENT }),
    );
    let mut card = row()
        .key(key.to_owned())
        .role("radio")
        .label(label.to_owned())
        .checked(selected)
        .focusable(!disabled)
        .w_full()
        .min_h(if phone { 44.0 } else { 0.0 })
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
                .child(text(line.to_owned()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap()),
        );
    if chosen {
        card = card.fill(c.foreground.alpha(0.03));
    }
    if disabled {
        card = card.disabled(true).opacity(0.8);
    } else {
        card = card.on_press(move |s: &mut State| s.remote_access_setup.choice = choice);
    }
    card
}

fn access_step(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let setup = &s.remote_access_setup;
    let saving = setup.saving.is_some();
    let blocked = (s.device_trust_policy() == RemotePolicy::ViewOnly).then(|| copy("conflict.adminViewOnly"));
    let name = ui::panel_field(t, &setup.name, copy("setup.access.name"), phone)
        .key("remote-access-setup-name")
        .w_full()
        .disabled(saving)
        .on_edit(|s: &mut State| &mut s.remote_access_setup.name);
    let changes = option_card(
        s,
        t,
        phone,
        Choice::Changes,
        copy("devices.access.makeChanges"),
        blocked.unwrap_or(copy("setup.access.changes.description")),
        saving || blocked.is_some(),
    );
    let view = option_card(s, t, phone, Choice::View, copy("devices.access.viewOnly"), copy("setup.access.viewOnly.description"), saving);
    let mut body = col()
        .key("remote-access-setup-access")
        .w_full()
        .gap(16.0)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text(copy("setup.access.name")).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
                .child(name),
        )
        .child(col().role("radiogroup").label(copy("setup.access.title")).w_full().gap(12.0).child(changes).child(view));
    if blocked.is_none() && !s.full_control_changeable() {
        body = body.child(muted(t, crate::settings_troupe_connect::FULL_CONTROL_HOST_ONLY));
    }
    if let Some(error) = setup.save_error.as_ref().or(s.troupe_connect.full_control_error.as_ref()) {
        body = body.child(error_line(t, "remote-access-setup-error", error.clone()));
    }
    body
}

// ── Step 3: Open it on another device ──────────────────────────────────────

fn open_step(s: &State, t: &'static Tokens, phone: bool, name: &str) -> El {
    let c = &t.colors;
    let login = s.remote_access_login().unwrap_or_default();
    let app = s.remote_access_app_url();
    let app = app.trim_start_matches("https://").trim_start_matches("http://");
    let vars = [("name", name), ("login", login.as_str()), ("app", app)];
    let reachable = s.remote_access_setup_reachable();
    let mut body = col().key("remote-access-setup-open").w_full().gap(16.0);
    let keys = ["setup.open.step1", "setup.open.step2", "setup.open.step3"];
    if let Some(link_url) = s.remote_access_host_link().filter(|_| reachable) {
        let lines = keys.iter().enumerate().map(|(i, key)| {
            row()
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
                .child(text(fill(key, &vars)).font(sans(14.0, 400.0, 20.0)).color(c.foreground).wrap().grow(1.0).min_w(0.0))
        });
        let mut qr_row = row().key("remote-access-setup-qr-row").w_full().gap(16.0).items_center().flex_wrap();
        if let Some((_, qr)) = s.remote_access_setup.qr.as_ref().filter(|(built, _)| *built == link_url) {
            qr_row = qr_row.child(
                row()
                    .padding(8.0)
                    .radius(8.0)
                    .fill(rune::Color::WHITE)
                    .child(el().key("remote-access-setup-qr").role("img").label("QR code").w(QR_SIDE).h(QR_SIDE).pixels(qr)),
            );
        }
        qr_row = qr_row.child(col().role("list").grow(1.0).min_w(0.0).gap(8.0).children(lines));
        let copied = s.remote_access_setup.copied_until.is_some();
        let copy_button = touch(
            Button::icon_only(glyph(if copied { "Check" } else { "Copy" }), copy("addDevice.copy"), ButtonSize::IconXs)
                .variant(ButtonVariant::Ghost)
                .build(t),
            phone,
        )
        .key("remote-access-setup-copy")
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.remote_access_setup_copy_link(tx));
        let shown = link_url.trim_start_matches("https://").trim_start_matches("http://").to_owned();
        body = body.child(qr_row).child(
            row()
                .key("remote-access-setup-link")
                .w_full()
                .px(12.0)
                .py(6.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.border)
                .child(text(shown).font(mono(12.0, 400.0, 16.0)).color(c.foreground).single_line().truncate().grow(1.0).min_w(0.0))
                .child(copy_button),
        );
    }
    if !reachable {
        return body.child(
            col()
                .key("remote-access-setup-connecting")
                .w_full()
                .gap(4.0)
                .child(waiting(t, "remote-access-setup-connecting-line", fill("status.connecting.title", &vars), None))
                .child(muted(t, copy("setup.open.connecting"))),
        );
    }
    let Some(device) = s.remote_access_setup_joined() else {
        return body.child(waiting(t, "remote-access-setup-waiting", copy("setup.open.waiting"), None));
    };
    let access = if device.access == DeviceAccess::FullControl { copy("devices.access.makeChanges") } else { copy("devices.access.viewOnly") };
    let mut card = col()
        .key("remote-access-setup-device")
        .role("status")
        .w_full()
        .radius(8.0)
        .border(1.0, c.border)
        .child(
            row()
                .w_full()
                .min_h(44.0)
                .px(12.0)
                .py(8.0)
                .gap(10.0)
                .items_center()
                .child(
                    row()
                        .w(28.0)
                        .h(28.0)
                        .radius(6.0)
                        .center()
                        .fill(c.foreground.alpha(0.05))
                        .child(icon(glyph("Smartphone"), 14.0).color(c.muted_foreground).a11y_hidden()),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(fill("setup.open.connected", &[("device", &device.name)]))
                                .key("remote-access-setup-connected")
                                .font(sans(14.0, 500.0, 20.0))
                                .color(c.foreground)
                                .wrap(),
                        )
                        .child(muted(t, access)),
                ),
        );
    if s.remote_access_setup_needs_approval(device) {
        card = card.child(approval_row(s, t, phone, device));
    }
    body.child(card)
}

/// "Does {device} show **482 913**?" with Approve and Not now; a code field when this computer
/// has no live code.
fn approval_row(s: &State, t: &'static Tokens, phone: bool, device: &troupe_protocol::ws::DevicePublic) -> El {
    let c = &t.colors;
    let id = device.id.clone();
    let list = &s.device_trust.list;
    let live = list.pending_approval_codes.get(&id).cloned();
    let approving = list.is_busy(&id);
    let line = copy("setup.open.approve");
    let (before, rest) = line.split_once("{device}").unwrap_or((line, ""));
    let (middle, after) = rest.split_once("{code}").unwrap_or((rest, ""));
    let code = match &live {
        Some(code) => text(model::device_changes::format_approval_code(code))
            .key("remote-access-setup-approval-code")
            .font(mono(14.0, 600.0, 20.0))
            .color(c.foreground)
            .single_line(),
        None => text("…").font(sans(14.0, 400.0, 20.0)).color(c.foreground),
    };
    let question = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(0.0)
        .items_center()
        .flex_wrap()
        .child(text(format!("{before}{}{middle}", device.name)).font(sans(14.0, 400.0, 20.0)).color(c.foreground).wrap())
        .child(code)
        .child(text(after.to_owned()).font(sans(14.0, 400.0, 20.0)).color(c.foreground));
    let mut r = row()
        .key("remote-access-setup-approval")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(question);
    if live.is_none() {
        let empty = rune::TextEdit::new("");
        let edit = s.device_trust.manual_codes.get(&id).unwrap_or(&empty);
        let edit_id = id.clone();
        let change_id = id.clone();
        r = r.child(
            text_input(edit, mono(12.0, 400.0, 16.0))
                .single_line()
                .align_y(rune::Align::Center)
                .key("remote-access-setup-manual-code")
                .label(format!("Code shown on {}", device.name))
                .placeholder("6-digit code".to_owned(), c.muted_foreground)
                .color(c.foreground)
                .w(112.0)
                .h(if phone { 44.0 } else { 28.0 })
                .px(8.0)
                .radius(6.0)
                .fill(c.background)
                .border(1.0, c.input)
                .disabled(approving)
                .on_edit(move |s: &mut State| s.manual_code_edit(&edit_id))
                .on_input_change(move |s: &mut State, _| s.sanitize_manual_code(&change_id)),
        );
    }
    let ready = s.effective_approval_code(&id).len() == 6;
    r = r
        .child(
            touch(
                Button::new(copy("devices.request.approve"))
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .disabled(approving || !ready)
                    .build(t),
                phone,
            )
            .key("remote-access-setup-approve")
            .on_press(|s: &mut State| s.remote_access_setup_approve()),
        )
        .child(
            touch(Button::new(copy("setup.notNow")).variant(ButtonVariant::Ghost).size(ButtonSize::Xs).disabled(approving).build(t), phone)
                .key("remote-access-setup-approval-not-now")
                .on_press(|s: &mut State| s.remote_access_setup_dismiss_approval()),
        );
    if let Some((_, message)) = list.action_error.as_ref().filter(|(err_id, _)| *err_id == id) {
        r = r.child(error_line(t, "remote-access-setup-approval-error", *message));
    }
    r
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
