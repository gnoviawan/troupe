//! Crew's own dialog for connecting an app of the catalog (mockup 07). The steps, the form and the
//! review are the ones of the MCP page (`mcp_install_view`), said for someone who runs a shop:
//! what the app is for, what it may touch, what always asks, and who gets it. The whole review
//! (the address or the command, every value, the source and the digest) is under Details, one
//! press away, and open by itself when the plain words are not enough to say yes.

use model::crew_apps::{consent_words, failure_words, needs_details, on_shelf, probe_words};
use model::settings::mcp_catalog::sync_state;
use model::settings::mcp_install::{self as rules, Filling, Flow, Probe, Target};
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::Dialog;
use ui::settings::{Tone, card, toned_notice_with, touch_notice};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use super::app_sheet::{details, no_answer, problem};
use super::approval_settings::always_asks_words;
use super::apps::Step;
use super::apps_view::{SIGN_IN_FAILED, button, host_of, member_card, member_row, quiet, tile, waiting, words};
use crate::State;
use crate::mcp_catalog::CatalogStatus;
use crate::mcp_install::For;
use crate::mcp_install_view::{FormKey, KEY, install_form, review, scroller};

/// The dialog's width in the design.
const WIDTH: f32 = 520.0;
const PICK_ONE: &str = "Pick at least one, or do it later.";

/// One step of the dialog.
struct Shown {
    title: String,
    /// The quiet line under the title.
    line: String,
    body: Vec<El>,
    footer: Vec<El>,
}

pub(crate) fn dialog(s: &State, t: &'static Tokens, phone: bool, height: f32, layer: &mut Vec<El>) {
    let flow = &s.mcp_ui.install.flow;
    let Some(target) = flow.target() else { return };
    let mut menus = Vec::new();
    let shown = match flow {
        Flow::Idle => return,
        Flow::Describing(_) => describing(s, t, target, phone),
        Flow::Form { .. } | Flow::Planning(_) => form(s, t, flow, phone, &mut menus),
        Flow::Consent { filling, plan } => consent(s, t, filling, plan, false, phone),
        Flow::Committing { filling, plan } => consent(s, t, filling, plan, true, phone),
        Flow::Probing { server, .. } => done(s, t, target, server, None, phone),
        Flow::Done { server, probe, .. } => done(s, t, target, server, Some(probe), phone),
        Flow::Failed { failure, .. } => failed(s, t, target, failure, phone),
    };
    let head = header(s, t, target, &shown.title, &shown.line, phone);
    let body = col().key("install-body").w_full().gap(16.0).items_stretch().children(shown.body);
    // On a phone the dialog itself scrolls what stands between the header and the buttons.
    let body = if phone { body } else { scroller(t, height, body) };
    let mut out = Dialog::new(KEY, shown.title).header(head).width(WIDTH).stacked(phone).child(body);
    for button in shown.footer {
        out = out.footer(button);
    }
    out.open(true).on_close(|s: &mut State| s.install_dismiss()).build(t, layer);
    layer.extend(menus);
}

fn title(s: &State, app: &str) -> String {
    named(s).map_or_else(|| format!("Connect {app}"), |name| format!("Connect {app} for {name}"))
}

/// The teammate the app is added for.
fn named(s: &State) -> Option<&str> {
    let For::Member(id) = &s.mcp_ui.install.who else { return None };
    s.crew.members.iter().find(|m| &m.id == id).map(|m| m.name.as_str())
}

/// What the app is for: the shelf's line, else the catalog's.
fn purpose(s: &State, target: &Target) -> Option<String> {
    if let Some(app) = on_shelf(&target.name) {
        return Some(app.line.to_owned());
    }
    let row = s.mcp_ui.catalog.listed.get(&target.name)?;
    Some(row.description.clone()).filter(|line| !line.is_empty())
}

/// The design's own header: the app's tile, the title, and one quiet line.
fn header(s: &State, t: &'static Tokens, target: &Target, title: &str, line: &str, phone: bool) -> El {
    let font = if phone { sans(16.0, 500.0, 24.0) } else { sans(14.0, 500.0, 20.0) };
    row()
        .key("header")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(tile(s, t, &target.title, Some(&target.name), 32.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(title.to_owned()).key("title").font(font).color(t.colors.foreground).wrap())
                .child(quiet(t, phone, line).key("line").wrap()),
        )
}

/// A button of the footer: the one that goes on, or a quieter one.
fn act(t: &Tokens, key: &str, label: &str, main: bool, disabled: bool, phone: bool, press: fn(&mut State)) -> El {
    let out = Button::new(label)
        .variant(match (main, phone) {
            (true, _) => ButtonVariant::Default,
            (false, true) => ButtonVariant::Secondary,
            (false, false) => ButtonVariant::Outline,
        })
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
        .disabled(disabled)
        .build(t)
        .key(key.to_owned())
        .min_w(72.0);
    if disabled { out } else { out.on_press(move |s: &mut State| press(s)) }
}

fn busy(t: &Tokens, key: &str, line: String, phone: bool) -> El {
    row()
        .key(key.to_owned())
        .role("status")
        .gap(8.0)
        .items_center()
        .child(Spinner::new().size(13.0).decorative().build(t.colors.muted_foreground, false))
        .child(quiet(t, phone, line))
}

fn from_the_list(s: &State, target: &Target) -> String {
    purpose(s, target).unwrap_or_else(|| "From Troupe's list of apps".to_owned())
}

fn describing(s: &State, t: &'static Tokens, target: &Target, phone: bool) -> Shown {
    Shown {
        title: title(s, &target.title),
        line: from_the_list(s, target),
        body: vec![busy(t, "describing", "Looking at what this app needs…".into(), phone)],
        footer: vec![act(t, "cancel", "Cancel", false, false, phone, State::install_dismiss)],
    }
}

fn form(s: &State, t: &'static Tokens, flow: &Flow, phone: bool, menus: &mut Vec<El>) -> Shown {
    let (filling, error, errors, planning) = match flow {
        Flow::Form { filling, error, field_errors } => (filling, error.as_deref(), field_errors.clone(), false),
        Flow::Planning(filling) => (filling, None, Default::default(), true),
        _ => unreachable!("only the form's own steps draw it"),
    };
    let target = &filling.target;
    let note = quiet(t, phone, "Fill in what this app needs. Nothing is connected before you say so.").wrap();
    let mut body = vec![note, install_form(s, t, &FormKey::Catalog, &filling.fields, &filling.values, &errors, planning, menus)];
    if let Some(raw) = error {
        body.push(problem(s, t, "form", "Something here is not right. Check what you typed.".into(), raw, phone));
    }
    Shown {
        title: title(s, &target.title),
        line: from_the_list(s, target),
        body,
        footer: vec![
            act(t, "cancel", "Cancel", false, false, phone, State::install_dismiss),
            act(t, "review", if planning { "Checking…" } else { "Next" }, true, planning, phone, State::install_submit),
        ],
    }
}

/// Who publishes the app, from the plan.
fn publisher(view: &Value) -> String {
    let namespace = &view["provenance"]["namespace"];
    let field = |key: &str| namespace[key].as_str().filter(|value| !value.is_empty());
    match (field("account"), field("domain")) {
        (Some(account), _) if namespace["kind"] == "github" => format!("From {account} on GitHub"),
        (_, Some(domain)) => format!("From {domain}"),
        _ => "From Troupe's list of apps".to_owned(),
    }
}

/// The yes: what the app is for and may touch, what always asks, every warning, and the whole
/// review under Details.
fn consent(s: &State, t: &'static Tokens, filling: &Filling, plan: &Value, committing: bool, phone: bool) -> Shown {
    let view = &plan["consentView"];
    let warnings: Vec<&str> = view["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut body = vec![facts(s, t, filling, view, &warnings, phone)];
    for (danger, key, tone) in [(true, "danger", Tone::Danger), (false, "caution", Tone::Warning)] {
        let lines: Vec<&str> = warnings
            .iter()
            .filter(|warning| rules::is_danger(warning) == danger && !said_by_the_facts(warning, view))
            .map(|warning| consent_words(warning))
            .collect();
        if !lines.is_empty() {
            body.push(told(t, &format!("crew-app-{key}"), tone, &lines.join("\n"), None, phone));
        }
    }
    let digest = plan["launchDigest"].as_str().unwrap_or_default();
    let of = format!("plan {}", plan["planId"].as_str().unwrap_or_default());
    let open = warnings.iter().any(|warning| needs_details(warning));
    body.push(details(s, t, &of, "Details for whoever helps you", open, review(t, view, digest), phone));
    let old_list = matches!(&s.mcp_ui.catalog.status, CatalogStatus::Ready { catalog, .. } if sync_state(catalog) == "disabled");
    if old_list {
        let on = button(t, "turn-on-sync", "Turn updates on", ButtonVariant::Outline, false, phone).on_press(|s: &mut State| s.catalog_set_sync(true));
        body.push(told(t, "sync-off", Tone::Info, "Troupe does not update its list of apps now, so this one can be old.", Some(on), phone));
    }
    Shown {
        title: title(s, &filling.target.title),
        line: publisher(view),
        body,
        footer: vec![
            act(t, "cancel", "Cancel", false, committing, phone, State::install_dismiss),
            act(t, "approve", if committing { "Connecting…" } else { "Connect" }, true, committing, phone, State::install_approve),
        ],
    }
}

fn is_remote(view: &Value) -> bool {
    view["transport"] != "stdio" && view["url"].is_string()
}

fn folders(view: &Value) -> Vec<&str> {
    view["hostMounts"].as_array().into_iter().flatten().filter_map(|mount| mount["hostPath"].as_str()).collect()
}

/// The warnings that are a line of [`facts`]. Every other one is in a notice.
fn said_by_the_facts(warning: &str, view: &Value) -> bool {
    match warning {
        "sends-data-remote" => is_remote(view),
        "runs-local-code" => !is_remote(view),
        "mounts-host-path" => !folders(view).is_empty(),
        _ => false,
    }
}

/// What the plan does, in words.
fn facts(s: &State, t: &'static Tokens, filling: &Filling, view: &Value, warnings: &[&str], phone: bool) -> El {
    let who = named(s).unwrap_or("your crew");
    let mut lines: Vec<(&'static rune::Icon, String)> = Vec::new();
    lines.extend(purpose(s, &filling.target).map(|line| (&i::CHECK, line)));
    if is_remote(view) {
        let host = host_of(view["url"].as_str().unwrap_or_default());
        let sends = warnings.contains(&"sends-data-remote");
        let line = if sends { format!("What {who} does with it goes over the internet to {host}") } else { format!("Connects to {host}") };
        lines.push((&i::GLOBE, line));
    } else {
        lines.push((&i::TERMINAL, "Runs a program on your computer, which can do what you can do there".to_owned()));
    }
    lines.extend(folders(view).into_iter().map(|path| (&i::FOLDER, format!("Can read and change the folder {path}"))));
    let typed = |id: &str| filling.values.get(id).is_some_and(|value| !value.is_empty());
    let secrets = filling.fields.iter().filter(|field| field.is_secret && typed(&field.id));
    lines.extend(secrets.map(|field| (&i::KEY_ROUND, format!("Uses the {} you typed", field.label))));
    let fact = |key: String, glyph: &'static rune::Icon, line: String| {
        row()
            .key(key)
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .items_center()
            .child(icon(glyph, 14.0).color(t.colors.muted_foreground).a11y_hidden())
            .child(text(line).font(words(phone, 400.0)).color(t.colors.foreground).wrap_anywhere().grow(1.0).min_w(0.0))
    };
    let mut rows: Vec<El> = lines.into_iter().enumerate().map(|(n, (glyph, line))| fact(format!("crew-app-fact-{n}"), glyph, line)).collect();
    rows.push(fact("crew-app-always-asks".into(), &i::LOCK, always_asks_words(s).into()));
    card(t, "crew-app-facts", rows)
}

/// The app is in: how the first check went, and who gets it.
fn done(s: &State, t: &'static Tokens, target: &Target, server: &Value, probe: Option<&Probe>, phone: bool) -> Shown {
    let app = target.title.as_str();
    let id = server["id"].as_str().unwrap_or_default();
    let who = named(s).unwrap_or("Your crew");
    let acp = &s.session.chat.acp;
    let signed_in = s.mcp_flag(&acp.mcp_oauth_connected, id);
    let (title, mut body) = match probe {
        None => (format!("Checking {app}"), vec![busy(t, "probing", format!("Asking {app} if it works…"), phone)]),
        Some(Probe::SignInRequired) if signed_in => (format!("{app} is connected"), vec![told(t, "probe", Tone::Success, "Signed in.", None, phone)]),
        Some(probe @ Probe::SignInRequired) => {
            let connecting = s.mcp_flag(&acp.mcp_oauth_connecting, id);
            (format!("Sign in to {app}"), sign_in(s, t, id, connecting, &probe_words(probe, app, who), phone))
        }
        Some(probe @ Probe::Connected(_)) => {
            (format!("{app} is connected"), vec![told(t, "probe", Tone::Success, &probe_words(probe, app, who), None, phone)])
        }
        Some(probe @ Probe::Disconnected(raw)) => {
            let again = button(t, "probe-again", "Try again", ButtonVariant::Outline, false, phone).on_press(State::install_probe_again);
            let line = no_answer(s, id, app).unwrap_or_else(|| probe_words(probe, app, who));
            let mut body = vec![told(t, "probe", Tone::Warning, &line, Some(again), phone)];
            if let Some(raw) = raw.as_deref().filter(|raw| !raw.is_empty()) {
                let raw = quiet(t, phone, raw).wrap_anywhere().key("crew-app-raw");
                body.push(details(s, t, &format!("probe {id}"), "Details", false, raw, phone));
            }
            (format!("{app} is in your apps"), body)
        }
    };
    let asks = match &s.mcp_ui.install.who {
        For::Member(member) if !s.crew.loaded || s.crew.members.iter().any(|m| &m.id == member) => {
            body.extend(granted(s, t, member, id, phone));
            false
        }
        // Asked on the Apps page, or for a teammate who was let go meanwhile.
        _ => {
            body.push(who_picks(s, t, app, phone));
            !s.crew.members.is_empty() && s.crew_apps_locked().is_none()
        }
    };
    let footer = if asks {
        let nobody = s.crew_apps_picks().is_empty();
        vec![
            act(t, "later", "Do it later", false, false, phone, State::install_dismiss),
            act(t, "done", "Done", true, nobody, phone, State::crew_apps_done),
        ]
    } else {
        vec![act(t, "done", "Done", true, false, phone, State::install_dismiss)]
    };
    Shown { title, line: from_the_list(s, target), body, footer }
}

/// A banner, with the button that resolves it.
fn told(t: &Tokens, key: &str, tone: Tone, words: &str, action: Option<El>, phone: bool) -> El {
    if phone { touch_notice(t, key, tone, words, action) } else { toned_notice_with(t, key, tone, words, action) }
}

/// The sign-in of a new app: waiting on the browser, failed, or not started.
fn sign_in(s: &State, t: &'static Tokens, id: &str, connecting: bool, needed: &str, phone: bool) -> Vec<El> {
    if connecting {
        return vec![row().key("sign-in-row").w_full().gap(8.0).items_center().child(waiting(t, phone))];
    }
    let error = s.mcp_ui.sign_in_errors.get(id);
    let button = button(t, "sign-in", if error.is_some() { "Try again" } else { "Sign in" }, ButtonVariant::Outline, false, phone)
        .on_press(|s: &mut State| s.install_sign_in());
    let Some(raw) = error else { return vec![told(t, "probe", Tone::Info, needed, Some(button), phone)] };
    let raw = quiet(t, phone, raw.as_str()).wrap_anywhere().key("crew-app-raw");
    vec![
        told(t, "probe", Tone::Danger, SIGN_IN_FAILED, Some(button), phone),
        details(s, t, &format!("problem {id}"), "Details", false, raw, phone),
    ]
}

/// "Who can use it?" with a switch per teammate. Done switches the app on for those who are on.
fn who_picks(s: &State, t: &'static Tokens, app: &str, phone: bool) -> El {
    let locked = s.crew_apps_locked();
    let picks = s.crew_apps_picks();
    let rows: Vec<El> = s
        .crew
        .members
        .iter()
        .map(|m| {
            let id = m.id.clone();
            member_row(s, t, m, app, (picks.contains(&m.id), locked.is_some()), phone, move |s| s.crew_apps_pick(&id))
        })
        .collect();
    let nobody = picks.is_empty() && !rows.is_empty() && locked.is_none();
    let font = if phone { sans(16.0, 500.0, 24.0) } else { sans(14.0, 500.0, 20.0) };
    col()
        .key("crew-app-who")
        .w_full()
        .gap(8.0)
        .child(text("Who can use it?").font(font).color(t.colors.foreground).role("heading"))
        .child(member_card(t, rows, locked, phone))
        .children(nobody.then(|| quiet(t, phone, PICK_ONE).key("crew-app-pick-one").wrap()))
}

fn failed(s: &State, t: &'static Tokens, target: &Target, failure: &rules::Failure, phone: bool) -> Shown {
    let raw = format!("{} ({})", failure.text(), failure.code());
    let mut footer = vec![act(t, "close", "Close", false, false, phone, State::install_dismiss)];
    if failure.can_start_over() {
        footer.push(act(t, "start-over", "Start over", true, false, phone, State::install_start_over));
    }
    Shown {
        title: format!("{} is not connected", target.title),
        line: "Nothing was saved.".to_owned(),
        body: vec![problem(s, t, &format!("failure {}", target.name), failure_words(failure).to_owned(), &raw, phone).key("failure")],
        footer,
    }
}

/// Whether the teammate the app was added for can use it: the host's member list says.
fn granted(s: &State, t: &'static Tokens, member: &str, app: &str, phone: bool) -> Option<El> {
    let m = s.crew.members.iter().find(|m| m.id == member)?;
    if s.app_users(app).iter().any(|user| user.id == member) {
        return Some(told(t, "crew-app-granted", Tone::Success, &format!("{} can use it now.", m.name), None, phone));
    }
    if s.crew_apps.grants.iter().any(|g| g.member == member && g.app == app && g.step != Step::Refused) {
        return Some(
            row()
                .key("crew-app-granting")
                .role("status")
                .gap(8.0)
                .items_center()
                .child(Spinner::new().size(13.0).decorative().build(t.colors.muted_foreground, false))
                .child(quiet(t, phone, format!("Switching it on for {}…", m.name))),
        );
    }
    let reason = s.crew_apps_locked();
    let line = format!("It's installed, but {} can't use it yet.{}", m.name, reason.as_ref().map(|r| format!(" {r}")).unwrap_or_default());
    let (target, server) = (member.to_owned(), app.to_owned());
    let again = button(t, "crew-app-give", "Try again", ButtonVariant::Outline, reason.is_some(), phone)
        .on_press(move |s: &mut State| s.crew_apps_give(&target, &server));
    Some(told(t, "crew-app-not-granted", Tone::Warning, &line, Some(again), phone))
}

#[cfg(test)]
#[path = "apps_away_tests.rs"]
mod tests;
