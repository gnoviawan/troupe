//! What is said of an app whose check did not get to the computer.

use client::http::HttpError;
use model::acp::Effect;
use model::settings::mcp_install::Flow;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::crew::{apps_away_scene, apps_sheet_scene};
use crate::crew_groups_tests::{says, update};
use crate::tests::{present, runtime_with, tap_settled};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];

/// The check of `app` comes back with `result`.
fn checked(rt: &mut Runtime<State>, app: &str, result: Result<Value, HttpError>) {
    let acp = &rt.state.session.chat.acp;
    let server = acp.mcp_servers.iter().find(|server| server["id"] == app).expect("the app").clone();
    let effect = Effect::ProbeMcpServer { config: Default::default(), server, deletions: acp.mcp_deletions(app) };
    update(rt, |s| s.mcp_fetched(effect, result));
    rt.settle_all();
}

fn no_way() -> Result<Value, HttpError> {
    Err(HttpError::Network("failed to fetch".into()))
}

fn refused() -> Result<Value, HttpError> {
    Err(HttpError::Refused { status: 500, code: "INTERNAL".into(), message: "npx is not there".into() })
}

#[test]
fn a_new_app_is_not_blamed_for_a_computer_that_is_away() {
    const AWAY: &str = "Your computer did not answer, so Stripe is not checked.";
    const NO_ANSWER: &str = "Stripe does not answer yet.";
    for size in SIZES {
        let mut s = State::default();
        apps_away_scene(&mut s);
        // The page has checked all of its apps, and does not begin again when an answer comes.
        s.mcp_ui.probed = Some("gmail|whatsapp|sheets|instagram|calendar|stripe".into());
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, AWAY) && !says(&rt, NO_ANSWER), "{size:?}");

        tap_settled(&mut rt, "probe-again");
        assert!(matches!(rt.state.mcp_ui.install.flow, Flow::Probing { .. }));
        checked(&mut rt, "stripe", no_way());
        assert!(says(&rt, AWAY) && present(&rt, "probe-again"), "{size:?}: still away");

        tap_settled(&mut rt, "probe-again");
        checked(&mut rt, "stripe", refused());
        assert!(says(&rt, NO_ANSWER) && !says(&rt, AWAY), "{size:?}: the computer is back and could not start it");

        tap_settled(&mut rt, "probe-again");
        checked(&mut rt, "stripe", Ok(json!({ "status": "connected", "tools": [{ "name": "read" }] })));
        assert!(says(&rt, "Stripe is connected") && !says(&rt, NO_ANSWER));
    }
}

#[test]
fn the_sheet_of_an_app_says_which_of_the_two_did_not_answer() {
    for size in SIZES {
        let mut s = State::default();
        apps_sheet_scene(&mut s);
        let mut rt = runtime_with(s, size);
        checked(&mut rt, "gmail", no_way());
        assert!(says(&rt, "Your computer did not answer, so Gmail is not checked."), "{size:?}");
        checked(&mut rt, "gmail", refused());
        assert!(says(&rt, "Gmail does not answer."), "{size:?}");
    }
}
