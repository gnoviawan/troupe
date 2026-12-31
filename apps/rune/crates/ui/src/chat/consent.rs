//! `BrowserConsentCard`: the in-chat card for a host browser consent ticket, which asks before
//! the agent's browser opens a site or a file, or sends a password, payment, upload, download or
//! page data. Only the host's ticket fields show; the agent's own words are labelled as its.
//! Each option sends exactly the option the user pressed (`respondBrowserConsent`).

use rune::{El, col, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use super::comu_consent::Place;
use super::prompt_card::{INSET, Ink, Weight, answer, consent_head, fact, facts, footer, panel};

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

fn sensitive(action: &str) -> bool {
    !matches!(action, "navigate" | "local_network")
}

/// `browserConsentTitle`.
pub fn title(action: &str, file: bool) -> &'static str {
    if file {
        return "Allow the agent to open this file?";
    }
    match action {
        "password_submit" => "Allow the agent to submit a password?",
        "payment_submit" => "Allow the agent to submit payment details?",
        "upload" => "Allow the agent to upload a file?",
        "download" => "Allow the agent to keep a download?",
        "tainted_exfil" => "Allow the agent to send page data to another site?",
        _ => "Allow the agent to open this site?",
    }
}

/// `browserConsentSummary`.
pub fn summary(agent: &str, action: &str, origin: &str, file: bool) -> String {
    if file {
        return format!("{agent} wants to open the file {origin} in the agent browser.");
    }
    let phrase = match action {
        "local_network" => "open a local network address at",
        "password_submit" => "submit a password on",
        "payment_submit" => "submit payment details on",
        "upload" => "upload a file to",
        "download" => "download a file from",
        "tainted_exfil" => "send page data to",
        _ => "open",
    };
    format!("{agent} wants to {phrase} {origin} in the agent browser.")
}

/// `browserConsentOptionLabel`: sensitive actions and files are allowed one at a time.
pub fn option_label(option: &str, action: &str, file: bool) -> &'static str {
    let one_at_a_time = sensitive(action) || file;
    match (option, one_at_a_time) {
        ("allow_session", false) => "Allow for this session",
        ("allow_project", false) => "Always allow for this project",
        ("allow_session", true) => "Allow once",
        ("allow_project", true) => "Always allow on this site for this project",
        _ => "Deny",
    }
}

/// The foot of a consent card: a button per option the host offers, `deny` at the right edge.
/// Until `armed` (`useConsentArmed`) they are disabled, and a press on one does nothing.
pub(super) fn answers<S: 'static>(t: &Tokens, ticket: &Value, prefix: &str, name: impl Fn(&str) -> &'static str, phone: bool, armed: bool, send: fn(&mut S, String, String)) -> El {
    let request = s(ticket, "requestId").unwrap_or_default();
    let button = |option: &&str| {
        let weight = match *option {
            "allow_session" => Weight::Primary,
            "deny" => Weight::Refuse,
            _ => Weight::Secondary,
        };
        let glyph = if weight == Weight::Refuse { &i::SHIELD_ALERT } else { &i::SHIELD_CHECK };
        let button = answer(t, name(option), weight, phone).wrap().icon(glyph).disabled(!armed).build(t).key(format!("{prefix}-{option}"));
        // The corner's card sits over an open dialog, whose field keeps the keyboard through a press.
        let button = button.preserve_focus_on_press(true);
        if !armed {
            // Takes the press and does nothing, as a disabled button does, so it never falls
            // through to what is under the card.
            return button.on_press(|_: &mut S| {});
        }
        let (request, option) = (request.to_owned(), (*option).to_owned());
        button.on_press(move |s: &mut S| send(s, request.clone(), option.clone()))
    };
    let options: Vec<&str> = ticket.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let (deny, allow): (Vec<&str>, Vec<&str>) = options.into_iter().partition(|o| *o == "deny");
    footer(t, phone, allow.iter().map(button).collect(), deny.iter().map(button).collect())
}

/// The card for `ticket`, from `agent`; `answer` sends the pressed option.
pub fn card<S: 'static>(t: &'static Tokens, ticket: &Value, agent: &str, phone: bool, place: Place, armed: bool, answer: fn(&mut S, String, String)) -> El {
    let prefix = match place {
        Place::Chat => "browser-consent",
        Place::Corner => "browser-consent-corner",
    };
    let request = s(ticket, "requestId").unwrap_or_default();
    let action = s(ticket, "action").unwrap_or("navigate");
    let file = s(ticket, "targetKind") == Some("file");
    let origin = s(ticket, "origin").unwrap_or_default().to_owned();
    let target_url = s(ticket, "targetUrl").unwrap_or_default();
    let bytes = ticket.get("targetUrlBytes").and_then(Value::as_u64).unwrap_or(target_url.len() as u64);
    let address = if bytes as usize > target_url.chars().count() { format!("{target_url} ({bytes} bytes)") } else { target_url.to_owned() };
    let said = format!("{} You\u{2019}ll watch it work in a visible tab.", summary(agent, action, &origin, file));

    let line = |label: &str, value: String, ink: Ink| fact(t, label, &[(value, ink)], phone);
    let mut lines = vec![if file {
        let name = s(ticket, "fileName").unwrap_or(&origin).to_owned();
        fact(t, "File", &[(name, Ink::Strong), (origin, Ink::Code)], phone)
    } else {
        line("Site", origin, Ink::Strong)
    }];
    lines.push(line("Address", address, Ink::Code));
    if let Some(f) = ticket.get("file") {
        let size = f.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        lines.push(line("File", format!("{} ({size} bytes)", s(f, "name").unwrap_or_default()), Ink::Strong));
    }
    if let Some(said) = s(ticket, "element") {
        lines.push(line("Agent says", format!("\u{201c}{said}\u{201d}"), Ink::Plain));
    }
    let profile = if s(ticket, "profile") == Some("ephemeral") {
        "Ephemeral profile, discarded when the session ends"
    } else {
        "Global agent profile, shared across all projects"
    };
    lines.push(line("Profile", profile.to_owned(), Ink::Plain));

    let body = col()
        .w_full()
        .gap(8.0)
        .px(INSET)
        .pt(14.0)
        .pb(12.0)
        .child(consent_head(t, title(action, file).to_owned(), None, text(said).wrap_anywhere(), phone))
        .child(facts(t, lines));
    let card = col().key(format!("{prefix}-{request}")).role("region").label(title(action, file)).w_full().child(body);
    panel(t, card.child(answers(t, ticket, prefix, |option| option_label(option, action, file), phone, armed, answer)))
}
