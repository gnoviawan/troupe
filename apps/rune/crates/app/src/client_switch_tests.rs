use client::ws::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::client_switch::{CLASSIC_URL, PALETTE_ID, went};
use crate::tests::{present, runtime_at, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn settings(size: (f32, f32), page: &'static str) -> Runtime<State> {
    let mut rt = runtime_at(size);
    rt.update_if(move |s, _| {
        s.open_settings(Some(page));
        true
    });
    settle(&mut rt);
    rt
}

fn writes(rt: &Runtime<State>) -> usize {
    rt.state
        .sync
        .sent
        .iter()
        .filter(|c| {
            matches!(
                c,
                Command::Call {
                    kind: WsRequestType::StoreWrite,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn switch_back_in_about_goes_to_the_classic_client() {
    let mut rt = settings((1280.0, 800.0), "about");
    assert!(
        present(&rt, "experimental-notice"),
        "About says this client is experimental"
    );
    let before = writes(&rt);
    tap(&mut rt, "switch-back-button");
    assert_eq!(went(), vec![CLASSIC_URL.to_owned()]);
    assert_eq!(CLASSIC_URL, "/?ui=react");
    assert_eq!(
        writes(&rt),
        before,
        "the choice is a per-device cookie, never a synced setting"
    );
}

#[test]
fn switch_back_in_about_works_on_the_phone() {
    let mut rt = settings((390.0, 844.0), "about");
    tap(&mut rt, "switch-back-button");
    assert_eq!(went(), vec![CLASSIC_URL.to_owned()]);
}

#[test]
fn switch_back_on_the_experimental_page_goes_to_the_classic_client() {
    let mut rt = settings((1280.0, 800.0), "experimental");
    tap(&mut rt, "clients-switch-back-button");
    assert_eq!(went(), vec![CLASSIC_URL.to_owned()]);
}

#[test]
fn switch_back_from_the_palette_goes_to_the_classic_client() {
    let mut rt = runtime_at((1280.0, 800.0));
    tap(&mut rt, "rail-search");
    let recent = rt.state.sync.last_call();
    for call in [recent - 1, recent] {
        let reply = json!({ "value": { "_version": 1, "data": [] }, "revision": 0, "clientInstanceId": null });
        rt.update_if(move |s, _| {
            s.apply(Output::Reply {
                call,
                result: Ok(Some(reply.clone())),
            });
            true
        });
    }
    settle(&mut rt);
    for ch in "classic client".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert!(present(&rt, &format!("cmd-{PALETTE_ID}")));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(went(), vec![CLASSIC_URL.to_owned()]);
}
