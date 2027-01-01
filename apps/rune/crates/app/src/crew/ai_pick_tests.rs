use client::link::Status;
use client::ws::{Command, Output};
use rune::{ElementInfo, Runtime, TextEdit, Tx};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::{NavKey, SelectorAct};

use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::{self, brain_pick_scenes as scenes};
use crate::crew_about_tests::{settle_last_upsert, upserts};
use crate::model_picker::{PickFor, SHEET};
use crate::tests::{present, runtime_with, tap_settled};

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn show(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.016);
    rt
}

fn update(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.settle_all();
    rt.frame(0.016);
}

fn mia() -> PickFor {
    PickFor::Teammate("mia".into())
}

fn act(rt: &mut Runtime<State>, of: &PickFor, act: SelectorAct) {
    update(rt, |s| s.picker_act(of, act, &mut Tx::default()));
}

fn brain_of(s: &State, id: &str) -> Value {
    s.crew.members.iter().find(|m| m.id == id).and_then(|m| m.rest.get("brain")).cloned().expect("a brain")
}

fn with_brain(s: &mut State, brain: Value) {
    s.crew.members.iter_mut().find(|m| m.id == "mia").expect("Mia").rest.insert("brain".into(), brain);
}

/// The brain of every change that went to the computer.
fn sent(rt: &Runtime<State>) -> Vec<Value> {
    upserts(&rt.state).into_iter().map(|payload| payload["member"]["brain"].clone()).collect()
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// A phone writes the model and the sign-in in one text.
fn says_line(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.lines().any(|line| line == words)))
}

/// What the row on Brain is read as.
fn row_label(rt: &Runtime<State>) -> String {
    element(rt, "crew-brain-agent").label.expect("a label")
}

fn starts(s: &State) -> usize {
    s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::SpawnAgent, .. })).count()
}

#[test]
fn one_press_on_the_row_opens_the_composers_picker() {
    let mut rt = show(scenes::mias_brain, DESKTOP);
    assert_eq!(row_label(&rt), "Thinks with Claude. Sonnet 5 · High");
    tap_settled(&mut rt, "crew-brain-agent");
    for key in ["crew-brain-selector-panel", "crew-brain-selector-search", "crew-brain-tab-favorites", "crew-brain-usual", "crew-brain-model-haiku", "crew-brain-opt-thinking"] {
        assert!(present(&rt, key), "{key}");
    }
    assert!(present(&rt, &format!("crew-brain-tab-{CLAUDE}")) && present(&rt, &format!("crew-brain-tab-{CODEX}")));
    assert!(rt.state.crew_ui.editor.is_none(), "no form comes between");
    let (row, panel) = (element(&rt, "crew-brain-agent").rect, element(&rt, "crew-brain-selector-panel").rect);
    assert!(panel[1] >= row[1] + row[3] && panel[0] + panel[2] <= row[0] + row[2] + 1.0, "under the row, at its right end: {panel:?} {row:?}");
    tap_settled(&mut rt, "crew-brain-agent");
    assert!(!present(&rt, "crew-brain-selector-panel"), "another press closes it");
    assert!(sent(&rt).is_empty(), "looking changes nothing");
}

/// The form of a hire stands low in a small window, where the panel fits neither under the field nor
/// over it.
#[test]
fn a_field_with_no_room_under_or_over_it_has_the_panel_beside_it() {
    let rt = show(scenes::hire_scene, (1024.0, 768.0));
    let (field, panel) = (element(&rt, "crew-runs-on").rect, element(&rt, "crew-hire-selector-panel").rect);
    assert!(panel[0] + panel[2] <= field[0] + 1.0, "{panel:?} beside {field:?}");
    assert!(panel[1] >= 8.0 && panel[1] + panel[3] <= 768.0, "the whole of it: {panel:?}");
}

#[test]
fn a_phone_opens_the_composers_sheet() {
    let mut rt = show(scenes::mias_brain, PHONE);
    assert!(says_line(&rt, "Sonnet 5 · High"), "under the name of the AI");
    tap_settled(&mut rt, "crew-brain-agent");
    assert!(rt.state.overlays.is_open(SHEET) && says(&rt, "What Mia thinks with"));
    for key in ["model-sheet-usual", "model-sheet-model-opus"] {
        assert!(element(&rt, key).rect[3] >= 43.5, "{key}");
    }
    tap_settled(&mut rt, "model-sheet-model-opus");
    assert_eq!(sent(&rt), [json!({"agentId": CLAUDE, "model": "opus", "mode": null, "configOptions": {"effort": "high"}})]);
    // A press over the sheet closes it.
    rt.pointer_down(195.0, 60.0);
    rt.pointer_up(195.0, 60.0);
    update(&mut rt, |_| {});
    assert!(!rt.state.overlays.is_open(SHEET) && rt.state.model_picker.open.is_none());
    assert!(says_line(&rt, "Opus 5 · High"), "the row has it before the computer answers");
}

#[test]
fn a_pick_saves_the_ai_the_model_and_how_long_it_thinks_in_one_change() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    tap_settled(&mut rt, "crew-brain-model-opus");
    let opus = |effort: &str| json!({"agentId": CLAUDE, "model": "opus", "mode": null, "configOptions": {"effort": effort}});
    assert_eq!(sent(&rt), [opus("high")]);
    assert!(present(&rt, "crew-brain-selector-panel"), "it stays open, as the composer's does");
    update(&mut rt, settle_last_upsert);
    tap_settled(&mut rt, "crew-brain-opt-thinking/0");
    assert_eq!(sent(&rt)[1..], [opus("low")]);
    assert_eq!(row_label(&rt), "Thinks with Claude. Opus 5 · Low");
}

#[test]
fn another_ai_comes_with_its_model_and_without_what_was_set_on_the_last_one() {
    let mut s = State::default();
    scenes::open_scene(&mut s);
    with_brain(&mut s, json!({"agentId": CLAUDE, "model": "sonnet", "mode": "plan", "configOptions": {"effort": "high"}}));
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.016);
    tap_settled(&mut rt, &format!("crew-brain-tab-{CODEX}"));
    assert!(sent(&rt).is_empty(), "its tile only shows its models");
    tap_settled(&mut rt, "crew-brain-other-small");
    assert_eq!(sent(&rt), [json!({"agentId": CODEX, "model": "small", "mode": null, "configOptions": {}})]);
    assert!(row_label(&rt).starts_with("Thinks with ChatGPT. GPT small"), "{}", row_label(&rt));
}

#[test]
fn the_usual_model_is_the_first_row_of_every_ai() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    tap_settled(&mut rt, "crew-brain-usual");
    assert_eq!(sent(&rt), [json!({"agentId": CLAUDE, "model": null, "mode": null, "configOptions": {"effort": "high"}})]);
    update(&mut rt, settle_last_upsert);
    update(&mut rt, |s| { s.model_picker_tick(); });
    tap_settled(&mut rt, &format!("crew-brain-tab-{CODEX}"));
    tap_settled(&mut rt, "crew-brain-usual");
    assert_eq!(sent(&rt)[1..], [json!({"agentId": CODEX, "model": null, "mode": null, "configOptions": {}})]);
}

/// The About page sends one change at a time, and a second press came to nothing.
#[test]
fn a_pick_during_a_save_shows_at_once_and_goes_out_after_it() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    for model in ["opus", "haiku"] {
        tap_settled(&mut rt, &format!("crew-brain-model-{model}"));
    }
    assert_eq!(sent(&rt).len(), 1);
    assert_eq!(row_label(&rt), "Thinks with Claude. Haiku 5 · High");
    update(&mut rt, settle_last_upsert);
    update(&mut rt, |s| { s.model_picker_tick(); });
    assert_eq!(sent(&rt).iter().map(|brain| &brain["model"]).collect::<Vec<_>>(), ["opus", "haiku"]);
    update(&mut rt, settle_last_upsert);
    update(&mut rt, |s| { s.model_picker_tick(); });
    assert_eq!((sent(&rt).len(), brain_of(&rt.state, "mia")["model"].clone()), (2, json!("haiku")));
    assert!(rt.state.model_picker.brains.is_empty(), "nothing is left to send");
}

#[test]
fn a_pick_the_computer_refuses_goes_back_to_what_it_has_and_says_so() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    tap_settled(&mut rt, "crew-brain-model-opus");
    update(&mut rt, |s| {
        let call = s.session.sync.last_call();
        let error = WsError { code: "CREW_SAVE_FAILED".into(), message: "no".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        s.model_picker_tick();
    });
    assert_eq!(row_label(&rt), "Thinks with Claude. Sonnet 5 · High");
    assert!(!rt.state.toasts.visible().is_empty());
    update(&mut rt, |s| { s.model_picker_tick(); });
    assert_eq!(sent(&rt).len(), 1, "it is not sent by itself again");
}

#[test]
fn who_may_only_look_opens_nothing() {
    let mut rt = show(scenes::read_only_scene, DESKTOP);
    assert!(element(&rt, "crew-brain-agent").disabled);
    tap_settled(&mut rt, "crew-brain-agent");
    act(&mut rt, &mia(), SelectorAct::Open(true));
    assert!(rt.state.model_picker.open.is_none());
}

#[test]
fn the_keys_of_the_composer_pick_here_too() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    update(&mut rt, |s| s.model_picker.search = TextEdit::new("GPT sm"));
    act(&mut rt, &mia(), SelectorAct::SearchChanged);
    act(&mut rt, &mia(), SelectorAct::SearchKey(NavKey::Enter));
    assert_eq!(sent(&rt), [json!({"agentId": CODEX, "model": "small", "mode": null, "configOptions": {}})]);
    assert!(rt.state.model_picker.open.is_none(), "Enter closes it");

    let mut rt = show(scenes::open_scene, DESKTOP);
    act(&mut rt, &mia(), SelectorAct::SearchKey(NavKey::LessEffort));
    assert_eq!(sent(&rt)[0]["configOptions"], json!({"effort": "medium"}));
}

#[test]
fn a_favorite_brings_how_long_it_thinks() {
    let mut rt = show(scenes::favorites_scene, DESKTOP);
    let options = Some([("effort".to_owned(), "high".to_owned())].into());
    act(&mut rt, &mia(), SelectorAct::PickModel { config_id: Some(CODEX.into()), model_id: "large".into(), values: options });
    assert_eq!(sent(&rt), [json!({"agentId": CODEX, "model": "large", "mode": null, "configOptions": {"effort": "high"}})]);
}

/// Claude lists its permissions as an option. Who asks first is "Before Mia acts".
#[test]
fn what_decides_when_it_asks_is_not_among_the_options() {
    let rt = show(scenes::open_scene, DESKTOP);
    let ctx = rt.state.teammate_ctx(&mia()).expect("the picker");
    let ids: Vec<&str> = ctx.options.iter().filter_map(|option| option["id"].as_str()).collect();
    assert_eq!(ids, ["effort"]);
}

#[test]
fn an_ai_that_is_gone_is_said_and_another_can_be_picked() {
    let mut rt = show(scenes::gone_scene, DESKTOP);
    assert_eq!(row_label(&rt), "No AI picked. The one Mia had is no longer on your computer.");
    assert!(says(&rt, "No AI picked") && !says(&rt, "old"), "the model went with it");
    assert!(present(&rt, "crew-brain-other-opus"), "it starts on the AI somebody new would get");
    tap_settled(&mut rt, "crew-brain-other-opus");
    assert_eq!(sent(&rt), [json!({"agentId": CLAUDE, "model": "opus", "mode": null, "configOptions": {}})]);
}

#[test]
fn the_picker_goes_with_the_page_it_is_on() {
    let mut rt = show(scenes::open_scene, DESKTOP);
    update(&mut rt, |s| {
        s.select_about_tab(AboutTab::Job);
        s.model_picker_tick();
    });
    assert!(rt.state.model_picker.open.is_none() && !present(&rt, "crew-brain-selector-panel"));
}

/// Mia's picker on Gemini, which this computer can start and nobody has used.
fn gemini() -> State {
    let mut s = State::default();
    scenes::loading_scene(&mut s);
    let agents = s.session.composer.agents.iter().map(|a| json!({"id": a.id, "name": a.name, "command": "agent"})).collect();
    s.agents_loaded(Some(Value::Array(agents)));
    s.session.composer.selector.catalogs.reading.clear();
    s.session.status = Status::Live;
    s
}

#[test]
fn an_ai_nobody_has_used_is_started_once_to_list_its_models() {
    let mut s = gemini();
    for _ in 0..3 {
        s.model_picker_tick();
    }
    assert_eq!(starts(&s), 1);
    let cwd = s.listing_place().0;
    assert!(s.session.chat.acp.listing_models("acp-registry:gemini", &cwd));
}

#[test]
fn an_ai_that_lists_nothing_says_so_and_can_be_asked_again() {
    let mut s = gemini();
    s.model_picker.asked.insert("acp-registry:gemini".into());
    let mut rt = runtime_with(s, DESKTOP);
    rt.settle_all();
    rt.frame(0.016);
    assert!(says(&rt, "Gemini didn't list any models."));
    assert!(present(&rt, "crew-brain-usual"), "it can be picked all the same");
    tap_settled(&mut rt, "crew-brain-retry");
    assert_eq!(starts(&rt.state), 1);
    assert!(!says(&rt, "Gemini didn't list any models."));

    let rt = show(scenes::unlisted_scene, DESKTOP);
    assert!(says(&rt, "The models of Gemini show here after its first chat."));
    assert!(!present(&rt, "crew-brain-retry"), "there is no folder to start it in");
}

#[test]
fn a_hire_thinks_with_what_was_picked_in_the_form() {
    for size in [(1440.0, 1800.0), (390.0, 2400.0)] {
        let mut s = State::default();
        crew::hire_scene(&mut s);
        scenes::three_ais(&mut s);
        s.crew_ui.editor.as_mut().expect("the form").pick_agent(CLAUDE);
        let mut rt = runtime_with(s, size);
        let key = if size.0 > 1000.0 { "crew-hire" } else { "model-sheet" };
        tap_settled(&mut rt, "crew-runs-on");
        tap_settled(&mut rt, &format!("{key}-model-opus"));
        tap_settled(&mut rt, &format!("{key}-opt-thinking/2"));
        assert!(sent(&rt).is_empty(), "nobody is hired yet");
        update(&mut rt, State::picker_close);
        assert!(rt.elements().iter().any(|e| e.path.contains("crew-runs-on") && e.text.as_deref() == Some("Claude") && e.rect[2] > 20.0), "its name has room");
        assert_eq!(element(&rt, "crew-runs-on").label.as_deref(), Some("Thinks with Claude. Opus 5 · High"), "{size:?}");
        update(&mut rt, |s| s.save_crew_member(false));
        let brain = &sent(&rt)[0];
        assert_eq!((&brain["agentId"], &brain["model"], &brain["configOptions"]), (&json!(CLAUDE), &json!("opus"), &json!({"effort": "high"})));
    }
}

#[test]
fn a_hire_without_any_ai_is_told_so_in_the_picker() {
    let mut rt = show(crew::hire_no_agent_scene, (1440.0, 900.0));
    act(&mut rt, &PickFor::Hire, SelectorAct::Open(true));
    assert!(says(&rt, "No AI yet.") && says(&rt, "No AI picked"));
}

#[test]
fn who_looks_around_picks_a_model_of_the_ai_in_use() {
    let rt = show(scenes::looks_scene, (1440.0, 1800.0));
    assert!(present(&rt, "crew-looks-usual") && present(&rt, "crew-looks-model-haiku"));
    assert!(!present(&rt, &format!("crew-looks-tab-{CODEX}")), "the AI is picked on Brain");
    assert!(!present(&rt, "crew-looks-opt-thinking"), "and so is how long it thinks");
}

/// Crew says AI, and a name where a pronoun would be a guess.
#[test]
fn the_panel_and_the_sheet_speak_as_crew_does() {
    let never = ["agent", "agents", "provider", "providers", "server", "they", "their", "them"];
    let all: [fn(&mut State); 8] = [
        scenes::open_scene, scenes::usual_scene, scenes::other_scene, scenes::search_scene, scenes::favorites_scene,
        scenes::loading_scene, scenes::failed_scene, scenes::unlisted_scene,
    ];
    for (n, scene) in all.into_iter().enumerate() {
        for size in [DESKTOP, PHONE] {
            let rt = show(scene, size);
            let of_picker = |e: &&ElementInfo| !e.exiting && ["crew-brain-selector", "model-sheet"].iter().any(|key| e.path.contains(key));
            assert!(rt.elements().iter().any(|e| of_picker(&e) && e.text.is_some()), "scene {n} at {size:?} is open");
            for e in rt.elements().iter().filter(of_picker) {
                for said in [&e.text, &e.label].into_iter().flatten() {
                    let words = said.to_lowercase();
                    let found = words.split(|c: char| !c.is_alphanumeric()).find(|word| never.contains(word));
                    assert!(found.is_none(), "scene {n} at {size:?}: {said}");
                }
            }
        }
    }
}
