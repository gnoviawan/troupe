//! What a new user sees first, beside the mockup: the apps of the first run's last step, an AI
//! that is being set up, the hire form's apps, and the "+" of the boxes on Today.

use client::http::HttpError;
use client::ws::{Command, Output};
use model::crew_apps::SHELF;
use model::settings::mcp_install::{Flow, Probe};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::mcp_catalog::CatalogFetch;
use crate::mcp_install::InstallFetch;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1000.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
    found.unwrap_or_else(|| panic!("{key} is on the page"))
}

fn scene(build: fn(&mut State)) -> State {
    let mut s = State::default();
    build(&mut s);
    s
}

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn answer(rt: &mut Runtime<State>, tag: CatalogFetch, result: Result<Value, HttpError>) {
    edit(rt, move |s| s.catalog_fetched(tag, result));
}

/// The answer to the search the page opened with.
fn catalog_answers(rt: &mut Runtime<State>, result: Result<Value, HttpError>) {
    let generation = rt.state.mcp_ui.catalog.search_generation();
    answer(rt, CatalogFetch::Search { generation, query: String::new(), append: false }, result);
    edit(rt, |s| {
        s.crew_apps_tick();
    });
}

fn page_of(items: Vec<Value>) -> Value {
    json!({ "items": items, "nextCursor": null, "total": 1240, "updatedAt": "2026-12-22T10:00:00Z", "sample": false })
}

fn asked(s: &State, path: &str) -> usize {
    s.mcp_ui.posted.iter().filter(|(p, _)| p.starts_with(path)).count()
}

/// The member changes sent so far: the call, who, and their apps.
fn given(s: &State) -> Vec<(u64, Value, Value)> {
    let sent = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { call, kind: WsRequestType::CrewMemberUpsert, payload, .. } => Some((*call, payload)),
        _ => None,
    });
    sent.map(|(call, p)| (call, p["member"]["id"].clone(), p["member"]["mcpServers"].clone())).collect()
}

/// The switches of a page are one size: small beside a mouse, a finger's on a phone.
#[test]
fn the_switches_of_the_hire_form_are_as_big_as_the_others() {
    for (size, want) in [(DESKTOP, (28.0, 16.0)), (PHONE, (36.0, 20.0))] {
        let mut s = State::default();
        crew::hire_apps_scene(&mut s);
        let rt = runtime_with(s, size);
        let switch = rect(&rt, "crew-hire-app-drive-switch");
        assert_eq!((switch[2], switch[3]), want, "{size:?}");
    }
}

#[test]
fn a_sign_in_begun_in_the_hire_form_can_be_cancelled() {
    let mut s = State::default();
    crew::hire_apps_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 1200.0));
    tap(&mut rt, "crew-hire-app-instagram-sign-in");
    assert!(shows(&rt, "Finish in your browser") && !present(&rt, "crew-hire-app-instagram-sign-in"));
    tap(&mut rt, "sign-in-cancel");
    assert!(!shows(&rt, "Finish in your browser") && present(&rt, "crew-hire-app-instagram-sign-in"));
}

/// A sign-in that is open in the browser says so on its row and can be given up, and one that did
/// not work says that.
#[test]
fn a_sign_in_of_the_apps_step_says_where_it_goes_on_and_can_be_cancelled() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::apps_step_scene(&mut s);
        let mut rt = runtime_with(s, size);
        tap(&mut rt, "sign-in");
        assert!(shows(&rt, "Finish in your browser") && !shows(&rt, "Needs sign-in"), "{size:?}");
        assert!(present(&rt, "crew-apps-who-chat"), "who may use it can be picked meanwhile");
        tap(&mut rt, "sign-in-cancel");
        assert!(shows(&rt, "Sign in") && !shows(&rt, "Finish in your browser"), "{size:?}");

        let mut s = State::default();
        crew::apps_waiting_scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(shows(&rt, "Sign-in didn't finish.") && shows(&rt, "Try again"), "{size:?}");
        let (row, who) = (rect(&rt, "crew-apps-chat"), rect(&rt, "crew-apps-who-chat"));
        assert!(who[0] + who[2] <= row[0] + row[2], "the buttons stay in the row: {who:?} in {row:?}");
    }
    // On a phone the state is under the name, whole, and beside no button.
    for size in [PHONE, (320.0, 640.0)] {
        let mut s = State::default();
        crew::apps_step_scene(&mut s);
        let rt = runtime_with(s, size);
        let word = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Needs sign-in")).expect("the state").rect;
        let (row, press) = (rect(&rt, "crew-apps-chat"), rect(&rt, "sign-in"));
        assert!(word[1] + word[3] <= press[1] && word[2] > 80.0, "{word:?} over {press:?} at {size:?}");
        assert!(press[0] > row[0] && word[0] + word[2] <= row[0] + row[2], "{word:?} in {row:?} at {size:?}");
    }
}

/// Bright tiles as people know them, each with a letter they can read.
#[test]
fn the_letter_on_every_known_apps_colour_can_be_read() {
    let t = theme::tokens("termul", true);
    let colors = |name: &str| crew::apps_view::tile_colors(t, model::crew_apps::tint(name));
    for (name, own) in model::crew_apps::KNOWN_TINTS {
        let (fill, ink) = colors(name);
        assert_eq!(fill.hex(), format!("{own}ff"), "{name}");
        assert!(ui::paint::contrast(fill, ink) >= 3.0, "{name}");
    }
    assert_eq!(colors("Google Sheets").1, rune::Color::WHITE);
    assert_eq!(colors("Airtable").1, rune::Color::BLACK, "white can't be read on yellow");
}

/// Not the settings of Troupe, which speak of servers.
#[test]
fn all_apps_leads_from_the_last_step_to_crews_own_page() {
    let cases: [(fn(&mut State), &str); 2] = [(crew::first_apps_offers_scene, "crew-apps-all"), (crew::first_apps_empty_scene, "crew-apps-add")];
    for (first, key) in cases {
        let mut rt = runtime_with(scene(first), DESKTOP);
        tap(&mut rt, key);
        rt.settle_all();
        assert!(present(&rt, "crew-apps-page"), "{key}");
        assert!(rt.state.in_crew() && !rt.state.onboarding_shown(), "{key} ends the first run");
        assert_eq!(rt.state.settings_ui.page, None, "{key}");
    }
}

/// With no app in, the last step offers the ones that suit the people just hired.
#[test]
fn the_apps_step_offers_up_to_four_apps_and_says_for_whom() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::first_apps_offers_scene), size);
        for words in ["Zapier", "For Leo, Bima", "Buffer", "For Raka", "All apps"] {
            assert!(shows(&rt, words), "{words:?} at {size:?}");
        }
        let offers = rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-app-add-"))).count();
        assert_eq!(offers, 4, "{size:?}");
        assert!(!present(&rt, "crew-apps-add"), "one way to all apps");

        let rt = runtime_with(scene(crew::first_apps_offer_scene), size);
        assert!(shows(&rt, "For Leo") && !present(&rt, "crew-app-add-com.buffer/mcp"), "nobody here does Instagram: {size:?}");
    }
}

/// Add connects the app without leaving the first run, and Done gives it to those it suits.
#[test]
fn an_app_added_in_the_apps_step_is_given_to_those_it_suits() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::first_apps_offers_scene), size);
        tap_settled(&mut rt, "crew-app-add-com.zapier/mcp");
        let form = json!({ "source": { "kind": "catalog", "name": "com.zapier/mcp", "version": "1.0.0" }, "fields": [] });
        answer(&mut rt, CatalogFetch::Install(InstallFetch::Describe(1)), Ok(json!({ "outcome": "form", "form": form })));
        let plan = json!({
            "planId": "plan-1", "name": "zapier", "launchDigest": "sha256:abc",
            "consentView": {
                "transport": "http", "url": "https://mcp.example.com/zapier", "argv": [], "env": [], "headers": [], "hostMounts": [],
                "warnings": ["sends-data-remote"], "provenance": { "namespace": { "kind": "domain", "domain": "example.com" }, "version": "1.0.0" }
            }
        });
        answer(&mut rt, CatalogFetch::Install(InstallFetch::Plan(1)), Ok(json!({ "outcome": "plan", "plan": plan })));
        rt.settle_all();
        assert!(shows(&rt, "Connect Zapier") && present(&rt, "approve"), "the consent is asked for: {size:?}");
        assert!(present(&rt, "onboarding-apps") && given(&rt.state).is_empty());

        edit(&mut rt, |s| {
            let target = s.mcp_ui.install.flow.target().expect("the app being added").clone();
            let server = json!({
                "id": "zapier", "name": "zapier", "type": "http", "url": "https://mcp.example.com/zapier", "enabled": true,
                "catalog": { "source": "mcp-registry", "name": "com.zapier/mcp", "title": "Zapier" }
            });
            s.session.chat.acp.mcp_servers = vec![server.as_object().expect("a server").clone()];
            s.mcp_ui.install.flow = Flow::Done { target, server, probe: Probe::Connected(3) };
        });
        rt.settle_all();
        assert!(shows(&rt, "Who can use it?"));
        tap_settled(&mut rt, "done");
        let first = given(&rt.state);
        assert_eq!((&first[0].1, &first[0].2), (&json!("leo"), &json!(["zapier"])));
        let crew = json!({ "members": [
            { "id": "leo", "name": "Leo", "title": "Inbox", "mcpServers": ["zapier"] },
            { "id": "mia", "name": "Mia", "title": "Customer chat" },
            { "id": "raka", "name": "Raka", "title": "Instagram" },
            { "id": "bima", "name": "Bima", "title": "Bookkeeping" }
        ] });
        let call = first[0].0;
        edit(&mut rt, move |s| {
            s.apply(Output::Reply { call, result: Ok(Some(crew)) });
            s.crew_apps_tick();
        });
        rt.settle_all();
        assert_eq!(given(&rt.state)[1].1, json!("bima"), "one after the other");
        assert!(present(&rt, "onboarding-apps") && present(&rt, "crew-apps-zapier"), "back on the page, with the app in: {size:?}");
        assert!(present(&rt, "crew-app-add-com.buffer/mcp") && !present(&rt, "crew-app-add-com.zapier/mcp"));
    }
}

/// The rows take the place that was kept for them, so nothing under them moves.
#[test]
fn a_list_of_apps_that_comes_late_moves_nothing() {
    for size in [DESKTOP, PHONE] {
        let open = || {
            let mut s = scene(crew::first_apps_loading_scene);
            // The page opens the way the user gets to it.
            s.crew_step(crew::first_run::Step::Apps);
            runtime_with(s, size)
        };
        let mut rt = open();
        let places = |rt: &Runtime<State>| (rect(rt, "crew-apps-card"), rect(rt, "crew-alerts-card"), rect(rt, "crew-apps-open"));
        let before = places(&rt);
        assert!(present(&rt, "crew-apps-add"), "today's way to the apps meanwhile: {size:?}");
        catalog_answers(&mut rt, Ok(page_of(Vec::new())));
        assert_eq!(asked(&rt.state, "/mcp-catalog/search?query=com.zapier"), 1, "the shelf is looked up on this page");
        assert_eq!(places(&rt), before, "{size:?}");
        for app in &SHELF {
            let row = json!({
                "name": app.listing, "title": app.title, "description": app.line, "version": "1.0.0", "status": "active",
                "state": "installable", "defaultOption": { "kind": "remote", "index": 0 }
            });
            answer(&mut rt, CatalogFetch::Shelf(app.listing.to_owned()), Ok(page_of(vec![row])));
        }
        assert!(present(&rt, "crew-app-add-com.zapier/mcp") && present(&rt, "crew-apps-all"));
        assert_eq!(places(&rt), before, "{size:?}");

        let mut rt = open();
        catalog_answers(&mut rt, Err(HttpError::Network("down".into())));
        assert!(shows(&rt, "Could not load the list of apps.") && present(&rt, "crew-apps-add"));
        assert_eq!(places(&rt), before, "{size:?}");
        let asked_before = asked(&rt.state, "/mcp-catalog/search");
        tap(&mut rt, "crew-apps-catalog-retry");
        assert_eq!(asked(&rt.state, "/mcp-catalog/search"), asked_before + 1);
    }
}

#[test]
fn all_apps_leaves_the_first_run_for_them() {
    let mut rt = runtime_with(scene(crew::first_apps_offers_scene), DESKTOP);
    tap(&mut rt, "crew-apps-all");
    assert!(!rt.state.onboarding_shown() && rt.state.overlays.is_open(crate::settings_view::APP));
}

#[test]
fn the_apps_step_draws_in_every_state() {
    let scenes: [(fn(&mut State), &str); 7] = [
        (crew::first_apps_empty_scene, "crew-apps-add"),
        (crew::first_apps_loading_scene, "crew-apps-offers-none"),
        (crew::first_apps_offer_scene, "crew-apps-all"),
        (crew::first_apps_offers_scene, "crew-apps-all"),
        (crew::first_apps_offers_light_scene, "crew-apps-all"),
        (crew::first_apps_connect_scene, "approve"),
        (crew::first_apps_added_scene, "crew-apps-zapier"),
    ];
    for size in [DESKTOP, PHONE] {
        for (build, key) in scenes {
            assert!(present(&runtime_with(scene(build), size), key), "{key} at {size:?}");
        }
    }
}

/// The steps of the AI that is being set up, as the page draws them.
fn steps(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.key.clone()).filter(|key| key.starts_with("step-")).collect()
}

/// "Set up" says which of its steps runs. A tick is only for what the computer has answered.
#[test]
fn setting_up_an_ai_shows_its_steps_and_moves_no_row() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::ai_failed_scene), size);
        assert!(steps(&rt).is_empty(), "nothing is being set up");

        let still = rect(&runtime_with(scene(crew::ai_ready_scene), size), "agent-codex-acp");
        let rt = runtime_with(scene(crew::ai_installing_scene), size);
        assert!(shows(&rt, "Get it") && shows(&rt, "Install"), "{size:?}");
        assert_eq!(steps(&rt), ["step-0-running", "step-1-next", "step-2-next"]);
        assert_eq!(rect(&rt, "agent-codex-acp")[3], still[3], "the rows under it stay: {size:?}");

        let rt = runtime_with(scene(crew::ai_sign_in_scene), size);
        assert_eq!(steps(&rt), ["step-0-done", "step-1-done", "step-2-running"], "{size:?}");
        assert!(!present(&rt, "onboarding-agent-action-claude-acp"), "its sign-in is on the way");
    }
}

#[test]
fn between_the_install_and_the_sign_in_the_ai_is_being_installed() {
    let mut rt = runtime_with(scene(crew::ai_failed_scene), DESKTOP);
    let before = rect(&rt, "agent-gemini")[1];
    tap(&mut rt, "onboarding-agent-action-codex-acp");
    assert_eq!(steps(&rt), ["step-0-running", "step-1-next", "step-2-next"]);
    assert!(rect(&rt, "agent-gemini")[1] <= before, "the reason it failed is gone");
    edit(&mut rt, |s| s.onboarding_installed("codex-acp", Ok(None)));
    assert_eq!(steps(&rt), ["step-0-done", "step-1-running", "step-2-next"]);
}
