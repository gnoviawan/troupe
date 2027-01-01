#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;
use crate::crew::test_member;

fn state(chat: &str) -> CrewState {
    let mut raka = test_member("raka");
    raka.chat_id = Some(chat.to_string());
    raka.created_at = 7;
    CrewState {
        members: vec![raka],
        ..CrewState::default()
    }
}

fn options(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    let all = all.iter();
    all.map(|(id, value)| ((*id).to_string(), (*value).to_string()))
        .collect()
}

/// Without the mode, which is decided before every turn, and with an empty
/// model as none.
#[test]
fn what_a_chat_is_given_is_the_model_and_the_options_without_the_mode() {
    let mut raka = test_member("raka");
    raka.brain.model = Some(String::new());
    raka.brain.config_options = options(&[("mode", "plan"), ("effort", "high")]);
    let given = Given::all_of(&raka);
    assert_eq!(given.model, None);
    assert_eq!(given.options, options(&[("effort", "high")]));
}

/// The file outlives the host. What it has of chats and members that are gone
/// is dropped when it opens.
#[test]
fn a_new_host_knows_what_the_chats_were_given() {
    let dir = tempfile::tempdir().unwrap();
    let known = state("own");
    let raka = &known.members[0];
    let first = GivenChats::open(dir.path(), &known);
    let given = Given {
        model: Some("big".into()),
        ..Given::default()
    };
    first.put("own", given.clone());
    first.put("gone", given.clone());
    first.put_sign_in(raka, "own", Provider::Claude, Some("work".into()));

    let second = GivenChats::open(dir.path(), &known);
    let picked = second.sign_in(raka).unwrap();
    assert_eq!(picked.account.as_deref(), Some("work"));
    let own = second.get("own").unwrap();
    assert_eq!((own.model, own.sign_in), (given.model, picked.number));
    assert_eq!(second.get("gone"), None);

    let mut hired_again = raka.clone();
    hired_again.created_at = 8;
    assert_eq!(second.sign_in(&hired_again), None);
}

/// A newer version may have written the file.
#[test]
fn an_entry_that_cannot_be_read_costs_only_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut known = state("own");
    let mut mia = test_member("mia");
    mia.chat_id = Some("hers".to_string());
    mia.created_at = 7;
    known.members.push(mia);
    let file = json!({
        "chats": { "own": { "model": 3 }, "hers": { "model": "big", "signIn": 2 } },
        "signIns": {
            "raka": { "number": 1, "hire": 7, "provider": "claude", "account": "work" },
            "mia": { "number": 2, "hire": 7, "provider": "newer", "account": "work" },
        },
    });
    std::fs::write(dir.path().join(FILE_NAME), file.to_string()).unwrap();

    let chats = GivenChats::open(dir.path(), &known);
    assert_eq!(chats.get("own"), None);
    assert_eq!(chats.get("hers").unwrap().model.as_deref(), Some("big"));
    let [raka, mia] = &known.members[..] else {
        panic!("two members");
    };
    let picked = chats.sign_in(raka).unwrap();
    assert_eq!(picked.account.as_deref(), Some("work"));
    assert_eq!(chats.sign_in(mia), None);
    // The next pick is newer than what her chat has.
    chats.put_sign_in(mia, "elsewhere", Provider::Codex, None);
    assert_eq!(chats.sign_in(mia).unwrap().number, 3);
}

#[test]
fn nothing_is_written_when_nothing_changed() {
    let dir = tempfile::tempdir().unwrap();
    let chats = GivenChats::open(dir.path(), &state("own"));
    chats.put("own", Given::default());
    let file = dir.path().join(FILE_NAME);
    std::fs::remove_file(&file).unwrap();
    chats.put("own", Given::default());
    assert!(!file.exists());
}
