//! What Crew adds to the catalog install dialog (mockup 07, `mcp_install_view`): a title that says
//! for whom, the plan's facts in plain words over the full review, and the last step, which
//! switches the app on for that member or asks who can use it.

use model::settings::mcp_install as rules;
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::settings::{Tone, card, toned_notice, toned_notice_with};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use super::apps::Step;
use super::apps_view::{host_of, tile, who_can_use, words};
use crate::State;
use crate::mcp_install::For;

/// The dialog's width in the design.
pub(crate) const WIDTH: f32 = 520.0;
/// True of every app: the host's always-asks list covers these whatever a member may do alone.
const ALWAYS_ASKS: &str = "Your crew asks before paying, deleting, or messaging many people.";

pub(crate) fn title(s: &State, who: &For, app: &str) -> String {
    let member = match who {
        For::Member(id) => s.crew.members.iter().find(|m| &m.id == id),
        _ => None,
    };
    member.map_or_else(|| format!("Connect {app}"), |m| format!("Connect {app} for {}", m.name))
}

/// The design's own header: the app's tile, the title, and one quiet line.
pub(crate) fn header(s: &State, t: &'static Tokens, app: &str, title: &str, line: &str) -> El {
    row()
        .key("header")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(tile(s, t, app, None, 32.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(title.to_owned()).key("title").font(sans(14.0, 500.0, 20.0)).color(t.colors.foreground).wrap())
                .child(text(line.to_owned()).key("line").font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).wrap()),
        )
}

/// Who publishes the app, from the plan.
pub(crate) fn publisher(view: &Value) -> String {
    let namespace = &view["provenance"]["namespace"];
    if namespace.is_object() { format!("Publisher: {}", rules::namespace_label(namespace)) } else { "From the app catalog".into() }
}

/// What the plan does, in words. The review under it has every detail.
pub(crate) fn facts(t: &'static Tokens, view: &Value, phone: bool) -> El {
    let mut lines = Vec::new();
    match view["url"].as_str().filter(|_| view["transport"] != "stdio") {
        Some(url) => lines.push(format!("Connects to {}", host_of(url))),
        None => lines.push("Runs a program on this computer".to_owned()),
    }
    let folders = view["hostMounts"].as_array().map_or(0, Vec::len);
    if folders > 0 {
        lines.push(format!("Uses {folders} {} on this computer", if folders == 1 { "folder" } else { "folders" }));
    }
    for name in [&view["env"], &view["headers"]].into_iter().filter_map(Value::as_array).flatten().filter(|v| v["isSecret"] == true).filter_map(|v| v["name"].as_str()) {
        lines.push(format!("Uses the {name} you typed"));
    }
    let fact = |key: String, glyph: &'static rune::Icon, line: String| {
        row()
            .key(key)
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .items_center()
            .child(icon(glyph, 14.0).color(t.colors.muted_foreground).a11y_hidden())
            .child(text(line).font(words(phone, 400.0)).color(t.colors.foreground).wrap().grow(1.0).min_w(0.0))
    };
    let mut rows: Vec<El> = lines.into_iter().enumerate().map(|(i, line)| fact(format!("crew-app-fact-{i}"), &theme::icons::CHECK, line)).collect();
    rows.push(fact("crew-app-always-asks".into(), &theme::icons::LOCK, ALWAYS_ASKS.into()));
    card(t, "crew-app-facts", rows)
}

/// The sign-in of a new app: waiting on the browser, failed, or not started.
pub(crate) fn sign_in(s: &State, t: &'static Tokens, id: &str, connecting: bool, needed: &str) -> El {
    if connecting {
        return row().key("sign-in-row").w_full().gap(8.0).items_center().child(super::apps_view::waiting(t, false));
    }
    let error = s.mcp_ui.sign_in_errors.get(id);
    let button = Button::new(if error.is_some() { "Try again" } else { "Sign in" })
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xs)
        .build(t)
        .key("sign-in")
        .on_press(|s: &mut State| s.install_sign_in());
    let (tone, line) = error.map_or((Tone::Info, needed), |e| (Tone::Danger, e.as_str()));
    toned_notice_with(t, "probe", tone, line, Some(button))
}

/// The last step: the switch that was asked for, or the question.
pub(crate) fn who_step(s: &State, t: &'static Tokens, who: &For, app: &str, app_name: &str, phone: bool) -> Option<El> {
    match who {
        For::Settings => None,
        For::Member(id) if !s.crew.loaded || s.crew.members.iter().any(|m| &m.id == id) => granted(s, t, id, app),
        // Asked on the Apps page, or for a member who was let go meanwhile.
        For::Crew | For::Member(_) => Some(
            col()
                .key("crew-app-who")
                .w_full()
                .gap(8.0)
                .child(text("Who can use it?").font(sans(14.0, 500.0, 20.0)).color(t.colors.foreground).role("heading"))
                .child(who_can_use(s, t, app, app_name, phone)),
        ),
    }
}

/// Whether the member the app was added for can use it: the host's member list says.
fn granted(s: &State, t: &'static Tokens, member: &str, app: &str) -> Option<El> {
    let m = s.crew.members.iter().find(|m| m.id == member)?;
    if s.app_users(app).iter().any(|user| user.id == member) {
        return Some(toned_notice(t, "crew-app-granted", Tone::Success, &format!("{} can use it now.", m.name)));
    }
    if s.crew_apps.grants.iter().any(|g| g.member == member && g.app == app && g.step != Step::Refused) {
        return Some(
            row()
                .key("crew-app-granting")
                .role("status")
                .gap(8.0)
                .items_center()
                .child(Spinner::new().size(13.0).decorative().build(t.colors.muted_foreground, false))
                .child(text(format!("Switching it on for {}…", m.name)).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground)),
        );
    }
    let reason = s.crew_apps_locked();
    let line = format!("It's installed, but {} can't use it yet.{}", m.name, reason.as_ref().map(|r| format!(" {r}")).unwrap_or_default());
    let (target, server) = (member.to_owned(), app.to_owned());
    let again = Button::new("Try again")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xs)
        .disabled(reason.is_some())
        .build(t)
        .key("crew-app-give")
        .on_press(move |s: &mut State| s.crew_apps_give(&target, &server));
    Some(toned_notice_with(t, "crew-app-not-granted", Tone::Warning, &line, Some(again)))
}
