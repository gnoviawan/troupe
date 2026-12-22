//! `ComuConsentCard` (`comu/ComuConsentCardHost.tsx`): the in-chat card for a host Computer Use
//! consent ticket, which asks before the agent operates an app on this machine, brings one to
//! the foreground, or reads the clipboard. Each option sends exactly the option pressed, once
//! the card armed (`useConsentArmed`).

use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::consent::answers;
use super::prompt_card::{INSET, Ink, fact, facts, panel, tag};
use crate::type_::{TEXT_BASE_MEDIUM, TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// `comuConsentTitle`.
#[must_use]
pub fn title(action: &str, app_name: &str) -> String {
    match action {
        "clipboard_read" => "Allow clipboard text read?".into(),
        "foreground_desktop" => "Allow foreground desktop control?".into(),
        _ => format!("Allow Computer Use in {app_name}?"),
    }
}

/// `comuConsentSummary`.
#[must_use]
pub fn summary(agent: Option<&str>, action: &str, app_name: &str) -> String {
    let who = agent.filter(|a| !a.is_empty()).unwrap_or("The agent");
    match action {
        "clipboard_read" => format!("{who} wants to read plain text from your system clipboard."),
        "foreground_desktop" => format!("{who} wants to bring {app_name} to the foreground or inspect the full desktop."),
        _ => format!("{who} wants to inspect and operate {app_name} on this machine."),
    }
}

/// `comuOptionLabel`.
#[must_use]
pub fn option_label(option: &str, action: &str) -> &'static str {
    match option {
        "deny" => "Deny",
        "allow_project" => "Always allow in this project",
        _ if action == "clipboard_read" => "Allow once",
        _ => "Allow for this chat",
    }
}

/// Where a card is drawn: its chat, or the root corner host (`ComuConsentCardHost`). The keys
/// differ so a chat's card and the corner's copy of it never share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chat,
    Corner,
}

/// The card for `ticket`, from `agent`; `answer` sends the pressed option. Until `armed` the
/// answers are disabled and a press on one does nothing.
pub fn card<S: 'static>(t: &'static Tokens, ticket: &Value, agent: Option<&str>, phone: bool, place: Place, armed: bool, answer: fn(&mut S, String, String)) -> El {
    let prefix = match place {
        Place::Chat => "comu-consent",
        Place::Corner => "comu-consent-corner",
    };
    let c = &t.colors;
    let action = s(ticket, "action");
    let app_name = s(ticket, "appName");
    let heading = title(action, app_name);
    let line = |label: &str, value: &str, ink: Ink| fact(t, label, &[(value.to_owned(), ink)], phone);
    let lines = vec![line("Target", app_name, Ink::Strong), line("Identifier", s(ticket, "appId"), Ink::Code), line("Tool", s(ticket, "toolName"), Ink::Code)];
    let badge = tag(t, Some(&i::MONITOR), "Computer Use");
    let (heading_font, body_font) = if phone { (TEXT_BASE_MEDIUM, TEXT_TOUCH) } else { (TEXT_SM_MEDIUM, TEXT_SM) };
    let body = col()
        .w_full()
        .gap(6.0)
        .px(INSET)
        .pt(16.0)
        .pb(12.0)
        .child(row().w_full().gap(8.0).items_start().child(text(heading.clone()).font(heading_font).color(c.foreground).wrap().grow(1.0).min_w(0.0)).child(badge))
        .child(text(summary(agent, action, app_name)).font(body_font).color(c.muted_foreground).wrap())
        .child(facts(t, lines).mt(4.0));
    let card = col().key(format!("{prefix}-{}", s(ticket, "requestId"))).role("region").label(heading).w_full().child(body);
    panel(t, card.child(answers(t, ticket, prefix, |option| option_label(option, action), phone, armed, answer)))
}
