//! The full-window first-run screens, drawn in place of the shell: the setup gate's loading
//! splash, the server setup wizard (`ServerSetupWizard` in setup mode), the restart handoff
//! (`RestartingScreen`), the access token screen (`WebTokenGateScreen`) and the four onboarding
//! steps (`Onboarding`).

use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use model::privacy::StepOutcome;
use model::setup::{self, AuthGate, Submit};
use rune::{El, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use ui::overlay::Select;
use ui::type_::{MONO_SM, MONO_XS, TEXT_BASE, TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TITLE_LG, sans};
use ui::{Button, ButtonSize, ButtonVariant, Segmented, Spinner};

use crate::State;
use crate::first_run::Gate;

pub const HOST_SELECT: &str = "setup-host";
pub const CHANNEL_SELECT: &str = "setup-channel";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The screen first run shows instead of the shell, if any.
pub fn screen(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    let f = &s.first_run;
    // Settings → About → Server hands off to the same restart screen once its save is taken.
    if f.wizard.applied.is_some() {
        return Some(restarting(s, t));
    }
    match f.gate {
        Gate::Checking => return Some(splash(t)),
        Gate::Setup => return Some(wizard(s, t, layer)),
        Gate::Off | Gate::Ok => {}
    }
    // A computer opened from Your computers: its steps, or the code while it asks first.
    if let Some(opening) = crate::opening_view::screen(s, t, phone) {
        return Some(opening);
    }
    if let Some(gate) = crate::device_trust_gate_view::gate_screen(s, t, phone) {
        return Some(gate);
    }
    if f.auth == AuthGate::PolicyOff {
        return Some(crate::policy_off_view::screen(s, t, phone));
    }
    if f.auth == AuthGate::Unauthorized {
        return Some(crate::first_run_fleet::home(s, t, phone, layer).unwrap_or_else(|| token_gate(s, t, phone)));
    }
    let screen = s.onboarding_shown().then(|| onboarding(s, t, phone, layer));
    if screen.is_some() {
        // The agents step's Sign in opens the accounts sign-in dialogs over onboarding.
        crate::settings_accounts_dialogs::dialogs(s, t, layer);
    }
    screen
}

fn page(t: &Tokens, key: &str) -> El {
    col().key(key.to_owned()).w_full().h_full().fill(t.colors.background).items_center().px(24.0).py(40.0)
}

fn splash(t: &Tokens) -> El {
    col()
        .key("setup-checking")
        .w_full()
        .h_full()
        .fill(t.colors.background)
        .center()
        .child(text("Loading...").font(TEXT_SM).color(t.colors.muted_foreground))
}

fn label(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(TEXT_SM_MEDIUM).color(t.colors.foreground)
}

fn hint(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).wrap().w_full()
}

fn error(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(TEXT_XS).color(t.colors.destructive).role("alert").wrap().w_full()
}

fn field(t: &Tokens, edit: &rune::TextEdit, name: &str, mono_font: bool) -> El {
    let c = &t.colors;
    let font = if mono_font { MONO_SM } else { TEXT_SM };
    text_input(edit, font)
        .single_line()
        .align_y(rune::Align::Center)
        .label(name.to_owned())
        .color(c.foreground)
        .w_full()
        .h(36.0)
        .px(12.0)
        .py(8.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.input)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

fn wizard(s: &State, t: &'static Tokens, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let w = &s.first_run.wizard;
    let Some(a) = w.answers.as_ref() else {
        let body = if w.load_error {
            col()
                .gap(16.0)
                .items_center()
                .child(error(t, "Could not load the server settings. Check your connection and try again."))
                .child(
                    Button::new("Try again")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .build(t)
                        .on_press(|s: &mut State| s.load_wizard()),
                )
        } else {
            col().py(32.0).child(text("Loading server settings").font(TEXT_SM).color(c.muted_foreground))
        };
        return page(t, "setup-wizard").justify_center().child(body);
    };
    // The answers passed the dry run: the last card replaces the form (#2840 D15).
    if w.phone_card {
        let card = crate::remote_access_setup_view::first_run_phone_card(s, t);
        return page(t, "setup-wizard").child(col().w_full().grow(1.0).items_center().justify_center().child(card));
    }
    let errs = &w.errors;
    let err = |key: &str| errs.get(key).map(|m| error(t, m));
    let host_index = setup::HOSTS.iter().position(|(v, _)| *v == a.host).unwrap_or(0);
    let host = Select::new(HOST_SELECT, &[setup::HOSTS[0].1, setup::HOSTS[1].1])
        .disabled(!s.remote_controls_allowed())
        .value(Some(host_index))
        .label("Where can Troupe be reached?")
        .width(448.0)
        .open(s.overlays.is_open(HOST_SELECT))
        .on_open(|s: &mut State| s.overlays.open(HOST_SELECT))
        .on_pick(|s: &mut State, i: usize| {
            s.close(HOST_SELECT);
            s.wizard_set_host(setup::HOSTS[i].0);
        })
        .on_close(|s: &mut State| s.close(HOST_SELECT))
        .build(t, layer);
    let channel = a.update_channel.as_deref().unwrap_or("none");
    let channel_index = setup::CHANNELS.iter().position(|(v, ..)| *v == channel).unwrap_or(0);
    let channels = Select::new(CHANNEL_SELECT, &[setup::CHANNELS[0].1, setup::CHANNELS[1].1, setup::CHANNELS[2].1])
        .value(Some(channel_index))
        .label("Updates")
        .width(448.0)
        .open(s.overlays.is_open(CHANNEL_SELECT))
        .on_open(|s: &mut State| s.overlays.open(CHANNEL_SELECT))
        .on_pick(|s: &mut State, i: usize| {
            s.close(CHANNEL_SELECT);
            s.wizard_set_channel(setup::CHANNELS[i].0);
        })
        .on_close(|s: &mut State| s.close(CHANNEL_SELECT))
        .build(t, layer);
    let group = |children: Vec<Option<El>>| col().w_full().min_w(0.0).gap(6.0).children(children.into_iter().flatten());
    let mut form = col()
        .key("setup-form")
        .w_full()
        .max_w(448.0)
        .gap(20.0)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(text("Set up Troupe").font(TITLE_LG).color(c.foreground).role("heading"))
                .child(
                    text("A few questions and you're in — the defaults work for most people.")
                        .font(TEXT_SM)
                        .color(c.muted_foreground),
                ),
        );
    if let Some(problem) = &w.config_error {
        form = form.child(
            row()
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(8.0)
                .radius(6.0)
                .fill(c.warning.alpha(0.1))
                .border(1.0, c.warning.alpha(0.4))
                .child(icon(glyph("AlertTriangle"), 14.0).color(c.warning).mt(2.0))
                .child(
                    text(format!(
                        "A saved server configuration couldn't be used ({problem}). Answer the questions below and Troupe will write a fresh one."
                    ))
                    .font(TEXT_XS)
                    .color(c.warning)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
                ),
        );
    }
    form = form
        .child(group(vec![Some(label(t, "Where can Troupe be reached?")), Some(host), Some(hint(t, if s.remote_policy_message().is_empty() { setup::host_hint(&a.host) } else { s.remote_policy_message() })), err("host")]))
        .child(group(vec![
            Some(label(t, "Port")),
            Some(
                field(t, &w.port, "Port", false)
                    .key("setup-port")
                    .on_edit_menu(|s: &mut State| &mut s.first_run.wizard.port)
                    // A change clears its error; the menu and a click only read the field.
                    .on_input_change(|s: &mut State, _| s.wizard_edited("port"))
                    .on_submit(|s: &mut State, _tx: &mut Tx| s.submit_wizard()),
            ),
            Some(hint(t, "The part after the colon in the address — like :8080. The default works for most people.")),
            err("port"),
        ]));
    form = form.child(group(vec![
        Some(label(t, "Updates")),
        Some(channels),
        Some(hint(t, setup::CHANNELS[channel_index].2)),
        err("updateChannel"),
    ]));
    form = form.child(crate::first_run_privacy::setup_questions(s, t));
    let chevron = if w.advanced { "ChevronUp" } else { "ChevronDown" };
    form = form.child(
        Button::new("Advanced options")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .icon(glyph(chevron))
            .build(t)
            .key("setup-advanced")
            .self_start()
            .ml(-8.0)
            .on_press(|s: &mut State| s.first_run.wizard.advanced = !s.first_run.wizard.advanced),
    );
    if w.advanced {
        let mut advanced = col()
            .w_full()
            .gap(16.0)
            .child(hint(t, "Most people never need these."))
            .child(group(vec![
                Some(label(t, "Folder for terminal data")),
                Some(
                    field(t, &w.sessions_dir, "Folder for terminal data", true)
                        .key("setup-sessions-dir")
                        .on_edit_menu(|s: &mut State| &mut s.first_run.wizard.sessions_dir)
                        // A change clears its error; the menu and a click only read the field.
                        .on_input_change(|s: &mut State, _| s.wizard_edited("sessionsDir")),
                ),
                Some(hint(t, "Where Troupe keeps terminal sessions.")),
                err("sessionsDir"),
            ]))
            .child(group(vec![
                Some(label(t, "Projects list file")),
                Some(
                    field(t, &w.projects_file, "Projects list file", true)
                        .key("setup-projects-file")
                        .on_edit_menu(|s: &mut State| &mut s.first_run.wizard.projects_file)
                        // A change clears its error; the menu and a click only read the field.
                        .on_input_change(|s: &mut State, _| s.wizard_edited("projectsFile")),
                ),
                Some(hint(t, "Where Troupe stores your project list.")),
                err("projectsFile"),
            ]));
        if a.update_channel.is_some() {
            advanced = advanced.child(group(vec![
                Some(label(t, "How often to check for updates")),
                Some(
                    field(t, &w.interval, "How often to check for updates", false)
                        .key("setup-update-interval")
                        .on_edit_menu(|s: &mut State| &mut s.first_run.wizard.interval)
                        // A change clears its error; the menu and a click only read the field.
                        .on_input_change(|s: &mut State, _| s.wizard_edited("updateIntervalSecs")),
                ),
                Some(hint(t, "Seconds between checks — 21600 is every 6 hours.")),
                err("updateIntervalSecs"),
            ]));
        }
        form = form.child(advanced);
    }
    if let Some(problem) = &w.form_error {
        form = form.child(text(problem.clone()).font(TEXT_SM).color(c.destructive).role("alert"));
    }
    form = form.child(
        Button::new(if w.submitting { "Saving…" } else { "Start Troupe" })
            .disabled(w.submitting)
            .build(t)
            .key("setup-start")
            .w_full()
            .on_press(|s: &mut State| s.submit_wizard()),
    );
    page(t, "setup-wizard").child(col().w_full().grow(1.0).items_center().justify_center().child(form)).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t)
}

fn restarting(s: &State, t: &Tokens) -> El {
    let c = &t.colors;
    let w = &s.first_run.wizard;
    let Some(applied) = &w.applied else { return splash(t) };
    let origin = setup::restart_origin(&applied.host, applied.port, "");
    let mut body = col()
        .w_full()
        .max_w(384.0)
        .gap(16.0)
        .items_center()
        .child(ui::Spinner::new().size(24.0).build(c.muted_foreground, false))
        .child(
            col()
                .gap(6.0)
                .items_center()
                .child(text("Restarting Troupe").font(TITLE_LG).color(c.foreground).role("heading"))
                .child(
                    text("The server is coming back on its new address. You'll be taken there automatically — this usually takes a few seconds.")
                        .font(TEXT_SM)
                        .color(c.muted_foreground)
                        .align(rune::Align::Center)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(text(origin).font(MONO_XS).color(c.muted_foreground));
    if w.slow {
        body = body.child(
            text("This is taking longer than usual. You can open the new address yourself — this page keeps trying too.")
                .font(TEXT_SM)
                .color(c.muted_foreground)
                .align(rune::Align::Center)
                .wrap()
                .w_full(),
        );
    }
    col().key("setup-restarting").w_full().h_full().fill(c.background).px(24.0).center().child(body)
}

fn token_gate(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let f = &s.first_run;
    let input = text_input(&f.token, if phone { TEXT_BASE } else { TEXT_SM })
        .single_line()
        .align_y(rune::Align::Center)
        .secure()
        .key("access-token")
        .label("Access token")
        .placeholder("Paste token".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .h(36.0)
        .px(12.0)
        .py(8.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.input)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .autofocus()
        .on_edit_menu(|s: &mut State| &mut s.first_run.token)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.submit_token());
    // A server opened directly gets a card for this computer; signed in elsewhere, Your
    // computers takes the whole screen (`first_run_fleet::home`).
    let connect_card = if s.first_run_is_direct() {
        crate::first_run_direct::card(s, t, phone, f.submitting)
    } else {
        sign_in_card(s, t, f.submitting, phone)
    };
    let mut form = col()
        .key("token-form")
        .role("form")
        .label("Server access token")
        .w_full()
        .max_w(384.0)
        .gap(16.0)
        .children(refused_key_notice(s, t, phone))
        .child(connect_card);
    // One line for either failure, as the React screen's single `error` state.
    let problem = f.token_error.map(|p| p.message().to_owned()).or_else(|| s.first_run_sign_in_error());
    let problem = problem.map(|p| text(p).key("token-error").font(TEXT_SM).color(c.destructive).role("alert").wrap().w_full());
    // Troupe Connect's web app has no server of its own: it only signs in (React `hosted`).
    if s.first_run_is_hosted() {
        return col().key("token-gate").w_full().h_full().fill(c.background).px(24.0).center().child(form.children(problem));
    }
    let rule = || rune::el().h(0.5).grow(1.0).fill(c.border);
    form = form
        .child(
            row()
                .key("token-or")
                .a11y_hidden()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(rule())
                .child(text("or").font(TEXT_XS).color(c.muted_foreground))
                .child(rule()),
        )
        .child(
            col()
                .gap(6.0)
                .items_center()
                .child(text("Server access token required").font(TITLE_LG).color(c.foreground).role("heading"))
                .child(
                    text("This Troupe server requires a token. Paste the token from your bootstrap link or server console.")
                        .font(TEXT_SM)
                        .color(c.muted_foreground)
                        .align(rune::Align::Center)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(input)
        .children(problem);
    let _ = Submit::Empty;
    form = form.child(
        Button::new(if f.submitting { "Verifying…" } else { "Continue" })
            .variant(ButtonVariant::Secondary)
            .disabled(f.submitting)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
            .build(t)
            .key("token-continue")
            .w_full()
            .on_press(|s: &mut State| s.submit_token()),
    );
    col().key("token-gate").w_full().h_full().fill(c.background).px(24.0).center().child(form)
}

/// Why the token screen came back after a live link: the computer refused this device's key
/// for good and the key is gone. A computer on the signed-in Connect account pairs again with a
/// fresh grant; any other needs a new pairing link or the server token below.
pub(crate) fn refused_key_notice(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let (host_id, name) = crate::first_run_direct::refused_key_host(s)?;
    let mut notice = col().key("token-refused-key").w_full().gap(8.0).child(ui::settings::toned_notice(
        t,
        "token-refused-key-line",
        ui::settings::Tone::Warning,
        &model::remote_access::fill("hosts.needsPairing", &[("host", &name)]),
    ));
    let in_fleet = s.troupe_connect.model.session.is_some()
        && host_id.as_ref().is_some_and(|id| s.troupe_connect.model.fleet_hosts.iter().any(|h| &h.host_id == id));
    if let Some(id) = host_id.filter(|_| in_fleet) {
        notice = notice.child(
            Button::new(model::remote_access::copy("devices.legacy.pairAgain"))
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("token-pair-again")
                .w_full()
                .on_press(move |s: &mut State| s.pair_again_host(&id)),
        );
    }
    Some(notice)
}

fn sign_in_card(s: &State, t: &'static Tokens, submitting: bool, phone: bool) -> El {
    let c = &t.colors;
    // A poll sign-in is out (React `WebTokenGateScreen`): "Signing in…", and a status line
    // with "Continue to GitHub" (the tab was blocked) and Cancel.
    let polling = s.troupe_connect.oauth_poll.is_some();
    let status = polling.then(|| signing_in_status(s, t));
    let mut sign_in = Button::new(if polling { "Signing in…" } else { "Sign in with GitHub" }).disabled(submitting || polling);
    if polling {
        sign_in = sign_in.leading(Spinner::new().size(16.0).decorative().build(c.primary_foreground, false));
    }
    col()
        .key("token-connect-card")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(
            col()
                .gap(4.0)
                .child(
                    text("Sign in to Troupe Connect")
                        .font(TEXT_SM_MEDIUM)
                        .color(c.foreground),
                )
                .child(
                    text("Open your linked computers and GitHub repositories without pasting a server token.")
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(
            sign_in
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("token-connect-signin")
                .w_full()
                .on_press(|s: &mut State| s.first_run_sign_in()),
        )
        .children(status)
}

/// The poll sign-in's status line: "Finish signing in in your browser…", "Continue to GitHub"
/// (the tab was blocked) and Cancel.
pub(crate) fn signing_in_status(s: &State, t: &'static Tokens) -> El {
    let c = &t.colors;
    row()
        .key("token-connect-signing-in")
        .role("status")
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            text(model::remote_access::copy("account.signingIn"))
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(crate::settings_remote_access_view::continue_to_github(s, t, "token-connect-continue-to-github"))
        .child(
            Button::new(model::remote_access::copy("account.cancel"))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .key("token-connect-cancel")
                .on_press(|s: &mut State| s.remote_access_cancel_sign_in()),
        )
}

fn step_dots(t: &Tokens, index: usize) -> El {
    let c = &t.colors;
    let mut dots = row().gap(6.0).items_center().a11y_hidden();
    for i in 0..setup::STEPS.len() {
        let (w, fill) = if i == index {
            (16.0, c.foreground)
        } else if i < index {
            (6.0, c.foreground.alpha(0.5))
        } else {
            (6.0, c.foreground.alpha(0.15))
        };
        dots = dots.child(row().w(w).h(6.0).radius(3.0).fill(fill));
    }
    row()
        .gap(12.0)
        .items_center()
        .child(dots)
        .child(text(format!("Step {} of {}", index + 1, setup::STEPS.len())).font(TEXT_XS).color(c.muted_foreground))
}

/// `ONBOARDING_TITLE_CLASS`: 24/28 with -0.015em tracking.
const ONBOARDING_TITLE: rune::TextStyle = rune::TextStyle { tracking: -0.36, ..sans(24.0, 400.0, 28.0) };

fn title(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(ONBOARDING_TITLE).wrap().color(t.colors.foreground).role("heading")
}

pub(crate) fn touch(button: El, phone: bool) -> El {
    if phone { button.min_h(44.0) } else { button }
}

fn onboarding(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    let body = match s.first_run.step {
        0 => welcome(s, t, phone),
        setup::AGENTS_STEP => crate::first_run_agents::step(s, t, phone),
        setup::PRIVACY_STEP => crate::first_run_privacy::step(s, t, phone, layer),
        _ => project(s, t, phone),
    };
    col()
        .key("onboarding")
        .w_full()
        .h_full()
        .fill(t.colors.background)
        .child(col().w_full().grow(1.0).min_h(0.0).px(24.0).py(40.0).items_center().justify_center().child(body))
        .scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t)
}

fn welcome(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let mut outline = col().w_full().radius(8.0).clip_rounded(8.0).border(1.0, c.border).fill(c.card);
    for (i, item) in setup::OUTLINE.iter().enumerate() {
        let mut line = row()
            .w_full()
            .min_h(40.0)
            .px(12.0)
            .py(8.0)
            .gap(12.0)
            .items_center()
            .child(
                // `center()` places children, not a text's own glyphs, so the badge is a box.
                row()
                    .key(format!("onboarding-outline-{}", i + 1))
                    .size(20.0, 20.0)
                    .radius(10.0)
                    .fill(c.muted)
                    .center()
                    .child(text(format!("{}", i + 1)).font(TEXT_XS).color(c.muted_foreground)),
            )
            .child(text((*item).to_owned()).font(TEXT_XS).color(c.foreground).wrap().grow(1.0).min_w(0.0));
        if i > 0 {
            line = line.border_sides([1.0, 0.0, 0.0, 0.0], c.border);
        }
        outline = outline.child(line);
    }
    let mut track = Segmented::new("Appearance", &["Dark", "Light"], usize::from(!s.dark)).options(&[true, true]);
    if phone {
        track = track.touch(TEXT_TOUCH_MEDIUM);
    }
    let track = track.build(t, "onboarding-appearance", false, |s: &mut State, i: usize| {
        s.set_setting("appearanceMode", serde_json::json!(if i == 0 { "dark" } else { "light" }));
    });
    // An options track fills its parent, so the parent sets its width.
    let track = row().w(if phone { 148.0 } else { 120.0 }).child(track);
    col()
        .key("onboarding-welcome")
        .w_full()
        .max_w(420.0)
        .gap(32.0)
        .items_center()
        .child(
            col()
                .gap(20.0)
                .items_center()
                .child(icon(&ui::shell::TROUPE_MARK, 56.0).color(c.secondary_foreground))
                .child(
                    col()
                        .gap(8.0)
                        .items_center()
                        .child(title(t, "Welcome to Troupe"))
                        .child(
                            text("Run Claude Code, Codex and other coding agents side by side, in your own projects. Setup takes about a minute.")
                                .font(TEXT_SM)
                                .color(c.muted_foreground)
                                .align(rune::Align::Center)
                                .wrap()
                                .w_full(),
                        ),
                ),
        )
        .child(outline)
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(12.0)
                .items_center()
                .justify_between()
                .child(row().gap(12.0).items_center().child(text("Appearance").font(TEXT_XS).color(c.muted_foreground)).child(track))
                .child(touch(
                    Button::new("Get started").size(ButtonSize::Sm).build(t).key("onboarding-start").on_press(|s: &mut State| s.leave_onboarding_step(StepOutcome::Completed)),
                    phone,
                )),
        )
}

pub(crate) fn frame(t: &Tokens, index: usize, heading: &str, body: &str, wide: bool, content: El, footer: El) -> El {
    col()
        .key(format!("onboarding-{}", setup::STEPS[index]))
        .w_full()
        .max_w(if wide { 560.0 } else { 480.0 })
        .gap(24.0)
        .child(step_dots(t, index))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(title(t, heading))
                .child(text(body.to_owned()).font(TEXT_SM).color(t.colors.muted_foreground).wrap().w_full()),
        )
        .child(content)
        .child(row().w_full().flex_wrap().gap(8.0).pt(8.0).items_center().justify_between().child(footer))
}

pub(crate) fn back(t: &Tokens, to: usize, phone: bool) -> El {
    back_unless(t, to, phone, false)
}

/// Back, off while `busy` (`ProjectStep`'s `disabled={busy}` while landing).
fn back_unless(t: &Tokens, to: usize, phone: bool, busy: bool) -> El {
    touch(
        Button::new("Back")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .icon(glyph("ArrowLeft"))
            .disabled(busy)
            .build(t)
            .key("onboarding-back")
            .on_press(move |s: &mut State| {
                // A disabled button still takes the press: the landing guards it here.
                if !s.first_run.landing {
                    s.onboarding_step(to);
                }
            }),
        phone,
    )
}

fn project(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let choice = |key: &str, name: &str, title: &str, detail: &str| {
        col()
            .key(key.to_owned())
            .role("button")
            .label(title.to_owned())
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .padding(12.0)
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.border)
            .hover(c.foreground.alpha(0.03))
            .child(row().size(32.0, 32.0).radius(8.0).fill(c.muted).center().child(icon(glyph(name), 16.0).color(c.foreground.alpha(0.8))))
            .child(
                col()
                    .w_full()
                    .min_w(0.0)
                    .child(text(title.to_owned()).font(TEXT_XS_MEDIUM).color(c.foreground).wrap().w_full())
                    .child(text(detail.to_owned()).key("detail").font(TEXT_XS).color(c.muted_foreground).wrap().w_full()),
            )
    };
    // A project created from this step is the pick (`PickedProject`); Continue lands in it.
    let picked = s.first_run.project.as_ref().and_then(|id| s.session.projects.store.projects.iter().find(|p| &p.id == id));
    let choices = match picked {
        Some(project) => row()
            .key("onboarding-picked")
            .w_full()
            .min_h(56.0)
            .px(12.0)
            .gap(12.0)
            .items_center()
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.border)
            .child(row().size(32.0, 32.0).radius(8.0).fill(c.muted).center().child(icon(glyph("Folder"), 16.0).color(c.foreground.alpha(0.8))))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(project.name.clone()).font(TEXT_XS_MEDIUM).color(c.foreground))
                    .child(text(project.path.clone().unwrap_or_default()).font(MONO_XS).color(c.muted_foreground).single_line().truncate()),
            )
            .child(
                Button::new("Change")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("onboarding-change")
                    .on_press(|s: &mut State| s.first_run.project = None),
            ),
        None => if phone { col().w_full().gap(8.0) } else { row().w_full().gap(8.0) }
            .child(
                choice("onboarding-open", "FolderOpen", "Open a folder", "A project already on this computer")
                    .on_press(|s: &mut State| s.onboarding_new_project()),
            )
            .child(
                choice("onboarding-create", "FolderPlus", "Create a new project", "An empty folder or a template, with Git")
                    .on_press(|s: &mut State| s.onboarding_new_project()),
            ),
    };
    let landing = s.first_run.landing;
    let skip = if s.first_run.agent.is_some() { "Skip, chat without a project" } else { "Skip for now" };
    let end = row()
        .gap(8.0)
        .items_center()
        .child(touch(
            Button::new(skip)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .disabled(landing)
                .build(t)
                .key("onboarding-skip")
                .on_press(|s: &mut State| s.finish_onboarding(None)),
            phone,
        ))
        .child(touch(
            Button::new("Continue")
                .size(ButtonSize::Sm)
                .disabled(picked.is_none() || landing)
                .build(t)
                .key("onboarding-finish")
                .on_press(|s: &mut State| {
                    let project = s.first_run.project.clone();
                    if project.is_some() {
                        s.finish_onboarding(project);
                    }
                }),
            phone,
        ));
    let footer = row().w_full().justify_between().items_center().child(back_unless(t, setup::PRIVACY_STEP, phone, landing)).child(end);
    frame(t, setup::PROJECT_STEP, "Where should agents work?", "Pick a folder. Agents start in it, and every chat shows what changed.", false, choices, footer)
}
