//! `ComuConsentCard` (`comu/ComuConsentCardHost.tsx`): the in-chat card for a host Computer Use
//! consent ticket, which asks before the agent operates an app on this machine, brings one to
//! the foreground, or reads the clipboard. Each option sends exactly the option pressed, once
//! the card armed (`useConsentArmed`).

use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::type_::{MONO_TOUCH, MONO_XS, TEXT_BASE_MEDIUM, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_RELAXED};
use crate::{Button, ButtonSize, ButtonVariant};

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
    let request = s(ticket, "requestId").to_owned();
    let action = s(ticket, "action");
    let app_name = s(ticket, "appName");
    let heading = title(action, app_name);
    // Phone text is 15px at least; desktop keeps React's text-2xs / text-xs / text-sm.
    // Facts and the badge are short lines on the ramp; the summary is prose (relaxed on desktop).
    let (small, strong, code, body, heading_font) = if phone {
        (TEXT_TOUCH, TEXT_TOUCH_MEDIUM, MONO_TOUCH, TEXT_TOUCH, TEXT_BASE_MEDIUM)
    } else {
        (TEXT_XS, TEXT_XS_MEDIUM, MONO_XS, TEXT_XS_RELAXED, TEXT_SM_MEDIUM)
    };
    let term = |label: &str| text(label.to_owned()).font(small).color(c.muted_foreground).w(64.0);
    let fact = |label: &str, value: El| row().w_full().gap(8.0).items_start().child(term(label)).child(value.min_w(0.0).grow(1.0));
    let facts = col()
        .w_full()
        .mt(8.0)
        .gap(2.0)
        .child(fact("Target", text(app_name.to_owned()).font(strong).color(c.foreground).single_line().truncate()))
        .child(fact("Identifier", text(s(ticket, "appId").to_owned()).font(code).color(c.muted_foreground).wrap_anywhere()))
        .child(fact("Tool", text(s(ticket, "toolName").to_owned()).font(code).color(c.muted_foreground)));
    let badge = row()
        .min_h(20.0)
        .gap(4.0)
        .items_center()
        .px(8.0)
        .radius(999.0)
        .fill(c.primary.alpha(0.15))
        .child(icon(&i::MONITOR, 11.0).color(c.primary))
        .child(text("Computer Use").font(strong).color(c.primary));
    let head = col()
        .w_full()
        .child(row().w_full().gap(8.0).items_center().child(text(heading.clone()).font(heading_font).color(c.foreground).grow(1.0).min_w(0.0)).child(badge))
        .child(text(summary(agent, action, app_name)).font(body).color(c.muted_foreground).wrap().mt(2.0))
        .child(facts);
    let options: Vec<String> = ticket.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(|o| o.as_str().map(str::to_owned)).collect();
    let buttons = options.iter().map(|option| {
        let deny = option == "deny";
        let b = Button::new(option_label(option, action))
            .icon(if deny { &i::SHIELD_ALERT } else { &i::SHIELD_CHECK })
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm });
        let b = if option == "allow_session" {
            b
        } else if deny {
            b.variant(ButtonVariant::Ghost).ink(c.muted_foreground)
        } else {
            b.variant(ButtonVariant::Outline)
        };
        let button = b.disabled(!armed).build(t).key(format!("{prefix}-{option}"));
        if !armed {
            // Takes the press and does nothing, as a disabled button does, so it never falls
            // through to what is under the card.
            return button.on_press(|_: &mut S| {});
        }
        let (request, option) = (request.clone(), option.clone());
        button.on_press(move |s: &mut S| answer(s, request.clone(), option.clone()))
    });
    let card = col()
        .key(format!("{prefix}-{request}"))
        .role("region")
        .label(heading)
        .w_full()
        .px(if phone { 14.0 } else { 16.0 })
        .py(12.0)
        .radius(8.0)
        .border(1.0, c.border)
        .fill(c.card)
        .child(head)
        .child(row().w_full().mt(10.0).gap(8.0).items_center().flex_wrap().children(buttons.collect::<Vec<_>>()));
    crate::paint::shadows(card, &t.shadows.shadow_control)
}
