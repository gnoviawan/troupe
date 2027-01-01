#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The folders of a member over the socket, in the order a person does it.

use super::*;
use crate::crew::installed_for_test;
use crate::web::ws::tests::{route, test_env, test_outbound};
use crate::web::ws::OutboundReceiver;

fn socket() -> (HandlerEnv, OutboundReceiver) {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &Arc::new(ProjectRegistry::new()), &tx, &subs);
    (env, rx)
}

async fn send(env: &HandlerEnv, kind: &str, payload: Value) -> WsReply {
    let frame = json!({ "id": "r", "type": kind, "payload": payload });
    route(&frame.to_string(), env).await
}

async fn answer(env: &HandlerEnv, kind: &str, payload: Value) -> Value {
    let reply = send(env, kind, payload).await;
    assert!(reply.err.is_none(), "{kind}: {:?}", reply.err);
    reply.payload.unwrap()
}

/// The code and the sentence of a refusal.
async fn refusal(env: &HandlerEnv, kind: &str, payload: Value) -> (String, String) {
    let refused = send(env, kind, payload).await.err.expect("a refusal");
    (refused.code, refused.message)
}

/// An app that knows of no folders hires or saves the member.
async fn save(env: &HandlerEnv, id: &str, name: &str) {
    let member = json!({ "id": id, "name": name, "brain": { "agentId": "claude-acp" } });
    answer(env, "crew_member_upsert", json!({ "member": member })).await;
}

/// The member as every app gets it.
async fn listed(env: &HandlerEnv, id: &str) -> Value {
    let view = answer(env, "crew_list", json!({})).await;
    assert_eq!(view["takesFolders"], true);
    let members = view["members"].as_array().unwrap();
    members.iter().find(|it| it["id"] == id).unwrap().clone()
}

#[tokio::test]
async fn a_person_gives_a_member_folders_and_takes_them_back() {
    installed_for_test();
    let (env, _out) = socket();
    let id = "folders-ws";
    save(&env, id, "Bima").await;
    assert_eq!(listed(&env, id).await.get("folders"), None);
    let dir = tempfile::tempdir().unwrap();
    let mut ids = Vec::new();
    for name in ["Invoices", "Scans"] {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        let add = json!({ "memberId": id, "path": path });
        let given = answer(&env, "crew_folder_add", add).await;
        let folder = given["folders"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(folder["name"], name);
        assert_eq!(folder["id"], given["folderId"]);
        assert!(folder["addedAt"].as_u64().unwrap() > 0);
        assert_eq!(folder.get("missing"), None);
        ids.push(given["folderId"].as_str().unwrap().to_string());
    }
    let folders = listed(&env, id).await["folders"].clone();
    assert_eq!(folders.as_array().unwrap().len(), 2);

    // An older app saves what it knows, and a newer one what it has seen.
    save(&env, id, "Bima B.").await;
    let mut forged = listed(&env, id).await;
    assert_eq!(
        (&forged["name"], &forged["folders"]),
        (&json!("Bima B."), &folders)
    );
    forged["folders"] = json!([{ "id": "x", "path": "/", "name": "x", "addedAt": 1 }]);
    answer(&env, "crew_member_upsert", json!({ "member": forged })).await;
    assert_eq!(listed(&env, id).await["folders"], folders);

    let remove = json!({ "memberId": id, "folderId": ids[0] });
    let left = answer(&env, "crew_folder_remove", remove).await;
    assert_eq!(left["folders"][0], folders[1]);
    assert_eq!(left.get("folderId"), None);
    let undo = json!({ "memberId": id, "folderId": ids[0], "undone": true });
    let back = answer(&env, "crew_folder_remove", undo).await;
    assert_eq!(
        (&back["folders"], &back["folderId"]),
        (&folders, &json!(ids[0]))
    );
    assert_eq!(listed(&env, id).await["folders"], folders);
}

#[tokio::test]
async fn each_refusal_has_its_code_and_its_sentence() {
    installed_for_test();
    let (env, _out) = socket();
    let id = "folders-refused";
    save(&env, id, "Bima").await;
    let dir = tempfile::tempdir().unwrap();
    let add = |path: &std::path::Path| json!({ "memberId": id, "path": path });
    let user = crate::acp::quick_chat::home_dir().unwrap();
    let store = installed_for_test();
    let not_there = dir.path().join("gone");
    for (path, code, says) in [
        (
            user.as_path(),
            "CREW_FOLDER_EVERYTHING",
            "That is everything on this computer. Pick one folder inside it.",
        ),
        (
            store.homes().root(),
            "CREW_FOLDER_CLOSED",
            "This folder belongs to Troupe or holds passwords. Pick another one.",
        ),
        (
            not_there.as_path(),
            "CREW_FOLDER_NOT_THERE",
            "This folder is not there right now.",
        ),
    ] {
        let refused = refusal(&env, "crew_folder_add", add(path)).await;
        assert_eq!(refused, (code.to_string(), says.to_string()));
    }
    for name in ["A", "B", "C", "D", "E", "F"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
    }
    for name in ["A", "B", "C", "D", "E"] {
        answer(&env, "crew_folder_add", add(&dir.path().join(name))).await;
    }
    let (code, says) = refusal(&env, "crew_folder_add", add(&dir.path().join("F"))).await;
    assert_eq!(code, "CREW_FOLDER_LIMIT");
    assert_eq!(says, "A teammate can have 5 folders. Take one away first.");

    for (kind, payload, code) in [
        (
            "crew_folder_add",
            json!({ "memberId": "nobody-here", "path": dir.path() }),
            "not_found",
        ),
        (
            "crew_folder_add",
            json!({ "memberId": id }),
            "VALIDATION_ERROR",
        ),
        (
            "crew_folder_remove",
            json!({ "memberId": id, "folderId": "x", "undone": true }),
            "not_found",
        ),
        (
            "crew_folder_remove",
            json!({ "memberId": id }),
            "VALIDATION_ERROR",
        ),
    ] {
        assert_eq!(refusal(&env, kind, payload).await.0, code);
    }
    assert_eq!(
        listed(&env, id).await["folders"].as_array().unwrap().len(),
        5
    );
}
