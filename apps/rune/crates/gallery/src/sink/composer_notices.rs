//! What sits in and over the composer: its docked notices, the queue, resuming, and the strips
//! above it. Each name is a state of [`super::composer`].

use std::rc::Rc;

use rune::El;
use theme::Tokens;
use ui::chat::lifecycle::{Stopped, pending_restart_banner, reconcile_notice, stopped_notice, transport_pill};
use ui::chat::notice::{Actions, Spec, error_notice};
use ui::chat::strips::{Strip, strip as session_strip};
use ui::composer::limit_dock::{LimitDock, Menu, MenuRow, MenuTrigger, Next, limit_dock};
use ui::composer::queue::QueueRow;

use crate::State;

pub const STATES: &[&str] = &[
    "stopped",
    "signed out",
    "interrupted",
    "error",
    "error details",
    "error plain",
    "limit",
    "limit no room",
    "limit switching",
    "limit scheduled",
    "limit one account",
    "limit menu",
    "near limit notice",
];

/// The strips and pills over a chat, each drawn alone.
pub const STRIPS: &[&str] = &["reconcile", "waiting", "browser", "computer", "reconnecting", "host offline", "restart"];

const RESETS: &str = "Resets in 2h 40m.";
const LIMIT: &str = "Personal reached its 5-hour limit.";

pub fn queue(count: usize) -> Vec<QueueRow> {
    [("a", "Then run the typecheck"), ("b", "If it passes, update the parity matrix")]
        .iter()
        .take(count)
        .map(|(id, summary)| QueueRow { id: (*id).into(), summary: (*summary).into(), editable: true, left: false })
        .collect()
}

/// The notice the state docks in its card.
pub fn notice(t: &'static Tokens, name: &str, phone: bool) -> Option<El> {
    let stopped = |reason: Option<&str>, action, new_chat| {
        stopped_notice(t, Stopped { key: "n".into(), reason: reason.map(str::to_owned), action, new_chat, phone }, |_: &mut State| {}, |_: &mut State| {})
    };
    let error = |data: Option<&serde_json::Value>, code, open| {
        error_notice(
            t,
            Spec {
                key: "n".into(),
                title: "The last turn did not finish.",
                message: if data.is_some() { "Internal error" } else { "The agent closed the connection." }.into(),
                code,
                data,
                raw: None,
                details_open: open,
                retry: Some("Retry"),
                phone,
            },
            Actions { details: Box::new(|_: &mut State| {}), retry: Box::new(|_: &mut State| {}), dismiss: Box::new(|_: &mut State| {}), fix: None },
        )
    };
    let details = serde_json::json!({ "details": "overloaded_error" });
    let data = Some(&details);
    Some(match name {
        "stopped" => stopped(None, "Resume chat", true),
        "signed out" => stopped(Some("Codex signed out. Sign in again to continue this chat."), "Sign in", false),
        "interrupted" => stopped(Some("Agent connection was interrupted. Wait a moment, then retry."), "Resume chat", true),
        "error" => error(data, Some(-32603.0), false),
        "error details" => error(data, Some(-32603.0), true),
        "error plain" => error(None, None, false),
        _ => limit_dock(t, &limit(t, name, phone)?, &(Rc::new(|_: &mut State, _| {}) as ui::composer::limit_dock::OnLimit<State>)),
    })
}

fn limit(t: &Tokens, name: &str, phone: bool) -> Option<LimitDock> {
    let menu = |trigger, open| Menu {
        trigger,
        rows: vec![
            MenuRow { id: "work".into(), name: "Work".into(), detail: Some("12% used".into()), checked: true },
            MenuRow { id: "team".into(), name: "Team".into(), detail: Some("31% used".into()), checked: false },
        ],
        exhausted: Some(("Personal".into(), "Resets in 2h 40m".into())),
        open,
    };
    let chosen = |open| {
        let trigger = MenuTrigger::Chosen { name: "Work".into(), detail: Some("12% used".into()), tone: t.colors.success };
        Next::Switch { lead: Some("Go on with"), menu: Some(menu(trigger, open)), primary: "Switch and continue".into(), primary_icon: false, target: "work".into() }
    };
    let (title, body, scheduled, next) = match name {
        "limit" => (LIMIT, format!("{RESETS} Your draft is kept."), None, chosen(false)),
        "limit menu" => (LIMIT, format!("{RESETS} Your draft is kept."), None, chosen(true)),
        "limit no room" => (LIMIT, format!("{RESETS} No other account has room left right now."), None, Next::NoRoom { add_account: true, resume: true, passed: false }),
        "limit switching" => (LIMIT, format!("{RESETS} Your draft is kept."), None, Next::Switching("Work".into())),
        "limit scheduled" => (LIMIT, format!("{RESETS} Your draft is kept."), Some(("Continues at 14:05".to_owned(), false)), Next::None),
        "limit one account" => (
            LIMIT,
            format!("{RESETS} Switch to Work (12% used) and continue?"),
            None,
            Next::Switch { lead: None, menu: Some(menu(MenuTrigger::Words("Other account"), false)), primary: "Switch to Work and continue".into(), primary_icon: true, target: "work".into() },
        ),
        "near limit notice" => (
            "Personal has used 86% of its 5-hour limit.",
            RESETS.to_owned(),
            None,
            Next::Warning { switch_to: None, menu: Some(menu(MenuTrigger::Words("Switch account"), false)) },
        ),
        _ => return None,
    };
    Some(LimitDock { key: "n".into(), at_limit: name != "near limit notice", title: title.into(), body: Some(body), scheduled, next, teammate: None, pick_ai: false, phone, dismissible: false })
}

/// One of [`STRIPS`].
pub fn strip(t: &'static Tokens, name: &str) -> El {
    match name {
        "reconcile" => reconcile_notice(t, "r".into(), false, true, None, false, |_: &mut State| {}),
        "waiting" => reconcile_notice(t, "r".into(), false, false, None, false, |_: &mut State| {}),
        "browser" => session_strip(t, Strip::Browser, "s", false, false, false, |_: &mut State, _| {}),
        "computer" => session_strip(t, Strip::Comu, "s", false, false, false, |_: &mut State, _| {}),
        "reconnecting" => transport_pill(t, "p".into(), false, false),
        "host offline" => transport_pill(t, "p".into(), true, false),
        _ => pending_restart_banner(t, "b".into(), "0.20.0", false, false, |_: &mut State| {}),
    }
}
