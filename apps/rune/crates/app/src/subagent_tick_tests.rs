//! Running subagents' timers in the chats on screen (`subagent_tick`): a quiet chat still
//! repaints each turnover; Quick Chat covers the workspace; every split pane's chat counts; a
//! page or launcher that hides the chat stops its tick; an agent with no icon wears `Bot`; and
//! the web's CPU canvas draws every frame of a running turn (#2523).

use client::ws::Output;
use model::acp::Event;
use model::workspace::Tab;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;

fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

fn ask(rt: &mut Runtime<State>, event: Value) {
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value::<Event>(event.clone()).expect("an event"));
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn prompt(session: &str) -> Value {
    json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": session, "turnId": "t1", "blocks": [{ "type": "text", "text": "go" }] }, 19] })
}

/// A live-progress subagent of `session` that started `ago` milliseconds back.
fn running(session: &str, id: &str, ago: f64) -> Value {
    let record = json!({
        "id": id,
        "rootSessionId": session,
        "dispatchToolCallId": format!("call-{id}"),
        "source": "acp-rfd",
        "title": "Explore the router",
        "background": false,
        "startedAt": ui::chat::subagents::now_ms() - ago,
        "caps": { "stop": null, "transcript": "live", "liveProgress": true, "usage": false },
        "activity": "running",
    });
    json!({ "_onToolCall": [{
        "agentId": "agent-1",
        "sessionId": session,
        "toolCall": { "toolCallId": format!("call-{id}"), "title": "Explore", "status": "in_progress", "_meta": { "termul/subagent": record } },
    }, 20] })
}

/// Expands `session`'s agents tray: its rows, and so their timers, are on screen only then.
fn open_tray(rt: &mut Runtime<State>, session: &str) {
    rt.update_if(|s, tx| {
        s.set_tray_open(session, true, tx);
        true
    });
    // The running turn's composer beam rasterizes its sweep over a few frames, one of them for
    // seconds in an unoptimized build; let it pass here so the timing checks below never meet it.
    for dt in [0.1, 0.15, 0.2, 0.2] {
        rt.frame(dt);
    }
}

fn elapsed(rt: &Runtime<State>, id: &str) -> Option<String> {
    let key = format!("subagent-elapsed-call-{id}");
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).and_then(|e| e.text)
}

fn poll(rt: &mut Runtime<State>, now: f64) -> bool {
    rt.update_if(|s, tx| crate::poll(s, now, tx))
}

/// Milliseconds until chat-1's next timer turnover.
fn turnover(rt: &Runtime<State>) -> u64 {
    ui::chat::agents_tray::clock(&rt.state.session.chat.acp, "chat-1", ui::chat::subagents::now_ms(), true).1.expect("a ticking timer") as u64
}

#[test]
fn a_quiet_chat_repaints_its_running_subagents_elapsed_time_each_second() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    open_tray(&mut rt, "chat-1");
    assert_eq!(rt.state.drawn_chats(), ["chat-1"]);
    // Start just past a turnover, so the quiet poll below cannot straddle one.
    std::thread::sleep(std::time::Duration::from_millis(turnover(&rt) + 20));
    poll(&mut rt, 1.0);
    rt.frame(0.2);
    let before = elapsed(&rt, "a").expect("the row shows its elapsed time");
    assert!(!poll(&mut rt, 1.01), "nothing turned over: no repaint");
    let wake = rt.state.subagent_clock_tick(1.02, true).1.expect("a wake at the next turnover");
    assert!(wake > 1.02 && wake <= 2.03, "the wake lands on the next second: {wake}");
    std::thread::sleep(std::time::Duration::from_millis(turnover(&rt) + 20));
    assert!(poll(&mut rt, 2.03), "the elapsed second turned over: the poll reports a change");
    rt.frame(0.3);
    let after = elapsed(&rt, "a").expect("still shown");
    assert_ne!(after, before, "the rebuilt row reads the new second");
}

#[test]
fn quick_chat_covers_the_workspace_chats_timers() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    open_tray(&mut rt, "chat-1");
    assert!(rt.state.subagent_clock_tick(1.0, true).1.is_some(), "the workspace chat's timer ticks");
    rt.update_if(|s, _| {
        s.install_new_chat("chat-q", "agent-1");
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        true
    });
    rt.frame(0.2);
    assert_eq!(rt.state.drawn_chats(), ["chat-q"], "only the quick chat is drawn");
    assert_eq!(rt.state.subagent_clock_tick(2.0, true).1, None, "the covered chat's timer does not wake the app");
}

#[test]
fn every_split_panes_chat_ticks_not_only_the_active_panes() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    open_tray(&mut rt, "chat-1");
    rt.update_if(|s, _| {
        s.install_new_chat("chat-2", "agent-1");
        let pane = s.session.workspace.tree().active_pane_id.clone();
        let tab = Tab::AgentChat { id: "chat-chat-2".into(), session_id: "chat-2".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(pane, model::workspace::Direction::Horizontal, tab, None, None));
        true
    });
    rt.frame(0.2);
    let active = rt.state.session.workspace.tree().active_pane_id.clone();
    let shows_two = model::workspace::find_leaf(rt.state.session.workspace.root(), &active)
        .and_then(|leaf| leaf.active_tab_id.clone())
        .is_some_and(|tab| tab == "chat-chat-2");
    assert!(shows_two, "the new pane, showing chat-2, is active");
    let mut drawn = rt.state.drawn_chats();
    drawn.sort();
    assert_eq!(drawn, ["chat-1", "chat-2"], "the inactive pane's chat is drawn too");
    assert!(rt.state.subagent_clock_tick(1.0, true).1.is_some(), "so its running subagent's timer ticks");
}

#[test]
fn a_subagent_whose_agent_has_no_icon_wears_bot_not_a_letter() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    open_tray(&mut rt, "chat-1");
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("subagent-row-call-a"))
        .expect("the subagent row");
    let [x, y, w, h] = row.rect;
    let letters: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[0] >= x && e.rect[1] >= y && e.rect[0] + e.rect[2] <= x + w && e.rect[1] + e.rect[3] <= y + h)
        .filter_map(|e| e.text)
        .filter(|t| t.chars().count() == 1)
        .collect();
    assert!(letters.is_empty(), "no letter tile for the unknown agent-1: {letters:?}");
}

/// A running subagent in the workspace's chat-1 and in an open Quick Chat chat-q.
fn quick_chat_running(rt: &mut Runtime<State>) {
    ask(rt, prompt("chat-1"));
    ask(rt, running("chat-1", "a", 2_000.0));
    rt.update_if(|s, _| {
        s.install_new_chat("chat-q", "agent-1");
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        true
    });
    rt.frame(0.2);
    ask(rt, prompt("chat-q"));
    ask(rt, running("chat-q", "q", 3_000.0));
    open_tray(rt, "chat-q");
    assert_eq!(rt.state.drawn_chats(), ["chat-q"], "the quick chat is drawn");
    assert!(rt.state.subagent_clock_tick(1.0, true).1.is_some(), "and its timer ticks");
}

#[test]
fn snapshots_over_a_quick_chat_stop_its_tick() {
    let mut rt = chat_at((1280.0, 800.0));
    quick_chat_running(&mut rt);
    rt.update_if(|s, _| {
        s.open_snapshots();
        true
    });
    rt.frame(0.3);
    assert!(rt.state.new_chat.quick.is_some(), "Snapshots keeps the quick view behind it");
    assert_eq!(rt.state.drawn_chats(), Vec::<String>::new(), "no chat is drawn under Snapshots");
    assert_eq!(rt.state.subagent_clock_tick(2.0, true).1, None, "the hidden quick chat does not wake the app");
}

#[test]
fn the_ssh_workspace_over_a_quick_chat_stops_its_tick() {
    let mut rt = chat_at((1280.0, 800.0));
    quick_chat_running(&mut rt);
    rt.update_if(|s, _| {
        s.first_run.config = Some(client::Config {
            base_url: "http://localhost".into(),
            token: None,
            device_id: "device".into(),
            client_instance_id: "client".into(),
            seed: 0,
            expected_host_id: None,
            host_local: Some(client::HostLocalCredential::new(|| None)),
            device: None,
        });
        s.ssh.model.workspace_open = true;
        true
    });
    rt.frame(0.3);
    assert!(crate::tests::present(&rt, "ssh-workspace"), "the SSH workspace owns the main area");
    assert_eq!(rt.state.drawn_chats(), Vec::<String>::new(), "no chat is drawn under it");
    assert_eq!(rt.state.subagent_clock_tick(2.0, true).1, None, "the hidden quick chat does not wake the app");
}

#[test]
fn the_phone_launcher_over_a_running_chat_stops_its_tick() {
    let mut rt = chat_at((390.0, 844.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    // The phone's sheet shows the rows (and their timers) while it is open.
    rt.update_if(|s, _| {
        s.open_agents_sheet("chat-1");
        true
    });
    rt.frame(0.1);
    assert_eq!(rt.state.drawn_chats(), ["chat-1"], "the phone shows the chat");
    assert!(rt.state.subagent_clock_tick(1.0, true).1.is_some(), "and its timer ticks");
    rt.update_if(|s, _| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::ShowAgentLauncher(pane));
        true
    });
    rt.frame(0.3);
    assert!(rt.state.session.workspace.launcher_pane().is_some(), "the pane's New chat launcher is open");
    assert_eq!(rt.state.drawn_chats(), Vec::<String>::new(), "it covers the chat");
    assert_eq!(rt.state.subagent_clock_tick(2.0, true).1, None, "the hidden chat does not wake the app");
}

#[test]
fn a_hidden_window_stops_the_tick_until_it_shows_again() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    open_tray(&mut rt, "chat-1");
    poll(&mut rt, 1.0);
    rt.frame(0.2);
    rt.set_live_visible(false);
    assert_eq!(rt.state.drawn_chats(), ["chat-1"], "a hidden window keeps the last frame's chat");
    // Past a turnover: a visible window would repaint and wake again.
    std::thread::sleep(std::time::Duration::from_millis(turnover(&rt) + 20));
    let (changed, wake) = {
        let mut seen = (true, Some(0.0));
        rt.update_if(|s, tx| {
            assert!(!tx.window_visible(), "the poll reads the window hidden");
            seen = s.subagent_clock_tick(2.0, tx.window_visible());
            false
        });
        seen
    };
    assert!(!changed, "hidden: no change");
    assert_eq!(wake, None, "hidden: no subagent wake");
    assert!(!poll(&mut rt, 2.01), "nor does the whole poll report one");
    rt.set_live_visible(true);
    assert!(poll(&mut rt, 2.02), "the visibility wake's poll reads the turned-over timer");
    assert!(rt.state.subagent_clock_tick(2.03, true).1.is_some(), "and the tick resumes");
}

/// The web client's CPU canvas refuses a frame only the GPU draws and leaves the last one up
/// (`rune::render::cpu_boot::Scene::needs_gpu`). A turn that runs subagents shows the composer's
/// beam, the rows' spinners and timers and the status pill for as long as they run: one frame it
/// refused froze the page on the frame before Send until they all ended (#2523).
#[test]
fn the_cpu_canvas_draws_a_chat_while_its_subagents_run() {
    let mut rt = chat_at((1280.0, 800.0));
    rt.set_srgb_blend(true);
    ask(&mut rt, prompt("chat-1"));
    ask(&mut rt, running("chat-1", "a", 2_000.0));
    ask(&mut rt, running("chat-1", "b", 1_000.0));
    open_tray(&mut rt, "chat-1");
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(elapsed(&rt, "a").is_some(), "the running row is on screen");
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-beam"))),
        "the running turn's composer shows its beam"
    );
    // The web build keeps the chevrons upright and swaps their glyphs (`ui::chat::turn::TURNS`);
    // natively they turn in a turned layer. Count those as the web draws them.
    let mut instances = rt.instances.clone();
    if ui::chat::turn::TURNS {
        for i in instances.iter_mut().filter(|i| i.kind() == Some(rune::render::Kind::Layer)) {
            i.border[1] = 0.0;
        }
    }
    let refused = rune::render::cpu_boot::Scene::new(&instances, &rt.text.atlas, &rt.images, (1280, 800), rt.clear_color())
        .srgb_blend(rt.srgb_blend())
        .fade_stops(rt.fade_stops())
        .needs_gpu();
    assert_eq!(refused, None, "the CPU canvas would leave the frame before Send up");
}

/// #2951: an OpenCode retry counting down on the "Working…" line wakes the app at each second
/// turnover until the retry time, then stops.
#[test]
fn an_opencode_retry_countdown_wakes_each_second_until_the_retry() {
    let mut rt = chat_at((1280.0, 800.0));
    ask(&mut rt, prompt("chat-1"));
    rt.frame(0.2);
    assert_eq!(rt.state.drawn_chats(), ["chat-1"]);
    assert_eq!(rt.state.subagent_clock_tick(1.0, true).1, None, "no countdown, no wake");

    let at = ui::chat::subagents::now_ms() + 3_500.0;
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat's session");
        session.opencode_notice = Some(model::acp::types::OpencodeNotice {
            retry_attempt: Some(1.0),
            retry_at: Some(at),
            ..Default::default()
        });
        true
    });
    let (changed, wake) = rt.state.subagent_clock_tick(1.0, true);
    assert!(changed, "the countdown appeared: the view rebuilds");
    let wake = wake.expect("a wake at the next turnover");
    assert!(wake > 1.0 && wake <= 2.01, "the wake lands within the next second: {wake}");
    assert!(!rt.state.subagent_clock_tick(1.0, true).0, "the same second: no rebuild");

    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat's session");
        session.opencode_notice = Some(model::acp::types::OpencodeNotice { retry_attempt: Some(1.0), retry_at: Some(1.0), ..Default::default() });
        true
    });
    assert_eq!(rt.state.subagent_clock_tick(2.0, true).1, None, "a past retry time does not wake the app");
}
