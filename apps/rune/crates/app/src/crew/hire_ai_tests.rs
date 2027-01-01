use client::ws::Command;
use model::settings::accounts::Provider;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::crew;
use crate::tests::{present, runtime_with, tap, tap_settled};

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
/// Tall enough to hold the whole hire form.
const SIZES: [(f32, f32); 2] = [(1440.0, 1800.0), (390.0, 2400.0)];

/// A line on screen is these words: a phone writes the model and the sign-in in one text.
fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.lines().any(|line| line == words)))
}

fn agents() -> Value {
    json!([{ "id": CLAUDE, "name": "Claude Agent" }, { "id": CODEX, "name": "Codex" }])
}

/// Crew with Claude and ChatGPT set up, in that order.
fn two_ais() -> State {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.agents_loaded(Some(agents()));
    s
}

fn thinks_with(s: &State) -> &str {
    &s.crew_ui.editor.as_ref().expect("the form").agent
}

#[test]
fn somebody_new_starts_on_the_ai_used_last() {
    let mut s = two_ais();
    s.edit_crew_member(None);
    assert_eq!(thinks_with(&s), CLAUDE, "nobody picked one yet");

    s.session.composer.picked = Some(CODEX.into());
    s.edit_crew_member(None);
    assert_eq!(thinks_with(&s), CODEX);
    s.crew_job("Writer");
    assert_eq!(thinks_with(&s), CODEX);
    assert_eq!(s.new_hire_agent().map(|a| a.id.as_str()), Some(CODEX), "first run hires on the same one");

    s.session.composer.picked = Some("gone".into());
    s.edit_crew_member(None);
    assert_eq!(thinks_with(&s), CLAUDE, "one that is not set up any more is passed over");
}

#[test]
fn the_last_pick_read_after_the_form_opened_still_counts_unless_the_person_chose() {
    let read = |s: &mut State| s.last_agent_loaded(Some(json!({ "agentId": CODEX, "mode": "acp" })));
    let mut s = two_ais();
    s.edit_crew_member(None);
    read(&mut s);
    assert_eq!(thinks_with(&s), CODEX);

    let mut s = two_ais();
    s.edit_crew_member(None);
    s.crew_job("Writer");
    let mut rt = runtime_with(s, SIZES[0]);
    tap_settled(&mut rt, "crew-runs-on");
    tap(&mut rt, "crew-hire-usual");
    rt.update(|s, _| read(s));
    assert_eq!(thinks_with(&rt.state), CLAUDE, "they pressed Claude");
}

fn account(s: &mut State, signed_in: Value) {
    let group = s.account_group_mut(Provider::Claude);
    group.snapshot = Some(json!({ "defaultAccountId": "a1", "accounts": [{ "id": "a1", "name": "Home", "signedIn": signed_in }] }));
}

#[test]
fn the_form_and_brain_say_what_is_known_about_the_sign_in() {
    const USES: &str = "Uses the Claude sign-in on your computer";
    const OUT: &str = "Claude isn't signed in on your computer";
    for size in SIZES {
        for (signed_in, uses, out) in [(json!(true), true, false), (json!(false), false, true), (Value::Null, false, false)] {
            let mut s = State::default();
            crew::hire_signed_out_scene(&mut s);
            account(&mut s, signed_in.clone());
            let rt = runtime_with(s, size);
            assert_eq!((says(&rt, &format!("{USES}.")), says(&rt, &format!("{OUT}."))), (uses, out), "form, {signed_in}, {size:?}");
            assert_eq!(present(&rt, "crew-hire-sign-in"), out);

            let mut s = State::default();
            crew::about_brain_signed_out_scene(&mut s);
            account(&mut s, signed_in.clone());
            let rt = runtime_with(s, size);
            assert_eq!((says(&rt, USES), says(&rt, OUT)), (uses, out), "Brain, {signed_in}, {size:?}");
            assert_eq!(present(&rt, "crew-brain-signed-out"), out);
        }
    }
}

#[test]
fn sign_in_opens_over_the_form_and_over_brain() {
    for (scene, key) in [
        (crew::hire_signed_out_scene as fn(&mut State), "crew-hire-sign-in"),
        (crew::about_brain_signed_out_scene, "crew-brain-signed-out-sign-in"),
    ] {
        for size in SIZES {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            tap(&mut rt, key);
            let add = rt.state.accounts_ui.add.as_ref().expect("the sign-in");
            assert_eq!(add.account.as_ref().map(|a| a.id.as_str()), Some("a1"));
            assert!(present(&rt, "add-flow"), "{key} at {size:?}: it is on screen");
        }
    }
}

#[test]
fn an_open_form_asks_once_for_the_accounts_of_its_ai() {
    let asked = |s: &State| {
        let lists = s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::ListClaudeAccounts, .. }));
        lists.count()
    };
    let mut s = two_ais();
    s.crew_code_tick();
    assert_eq!(asked(&s), 0, "nothing shows it");
    s.edit_crew_member(None);
    s.crew_code_tick();
    s.crew_code_tick();
    assert_eq!(asked(&s), 1);
}

#[test]
fn another_job_leaves_a_job_line_that_was_typed() {
    let mut s = two_ais();
    s.edit_crew_member(None);
    let title = |s: &State| s.crew_ui.editor.as_ref().expect("the form").title.text.clone();
    s.crew_job("Writer");
    s.crew_job("Orders");
    assert_eq!(title(&s), "Orders", "nobody typed one");
    s.crew_ui.editor.as_mut().expect("the form").title = TextEdit::new("Packs the orders");
    s.crew_job("Writer");
    s.crew_job("Custom");
    assert_eq!(title(&s), "Packs the orders");
    s.crew_ui.editor.as_mut().expect("the form").title = TextEdit::new("");
    s.crew_job("Writer");
    assert_eq!(title(&s), "Writer", "an emptied line is filled again");
}

#[test]
fn a_name_that_is_taken_is_said_in_the_form() {
    let upserts = |s: &State| {
        let sent = s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::CrewMemberUpsert, .. }));
        sent.count()
    };
    let error = |s: &State| s.crew_ui.editor.as_ref().and_then(|e| e.error.clone());
    let named = |s: &mut State, name: &str| {
        s.crew_ui.editor.as_mut().expect("the form").name = TextEdit::new(name);
        s.save_crew_member(false);
    };
    let mut s = State::default();
    crew::hire_scene(&mut s);
    named(&mut s, " leo ");
    assert_eq!(error(&s).as_deref(), Some("You already have a Leo. Pick another name."));
    assert_eq!(upserts(&s), 0);

    let mut s = State::default();
    crew::edit_name_scene(&mut s);
    named(&mut s, "Leo");
    assert!(error(&s).is_some(), "a rename makes two of them as well");
    named(&mut s, "Mia");
    assert_eq!((error(&s), upserts(&s)), (None, 1), "their own name is free to keep");
}
