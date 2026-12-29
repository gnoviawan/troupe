//! A made-up crew with what it knows, for the tests of this folder.

use std::path::Path;

use serde_json::{json, Value};

use super::known::Known;
use super::words::addresses_in;
use super::{Address, AddressKind};
use crate::acp::events;
use crate::crew::model::CrewState;
use crate::crew::private::Groups;
use crate::web::sink::AcpEvent;

/// A crew with these chats, each for a group or for nobody else, and these
/// groups, each with whether it keeps to itself.
pub(super) fn crew(chats: &[(&str, Option<&str>)], groups: &[(&str, bool)]) -> CrewState {
    let chat = |(id, group): &(&str, Option<&str>)| {
        let place = match group {
            Some(group) => json!({ "kind": "group", "id": group }),
            None => json!({ "kind": "personal" }),
        };
        json!({ "chatId": id, "memberId": "mia", "hire": 1, "place": place })
    };
    let group =
        |(id, keeps): &(&str, bool)| json!({ "id": id, "name": id, "keepsToItself": keeps });
    serde_json::from_value(json!({
        "version": 1,
        "placeChats": chats.iter().map(chat).collect::<Vec<_>>(),
        "groups": groups.iter().map(group).collect::<Vec<_>>(),
    }))
    .unwrap()
}

/// What a start of the host finds in `dir`.
pub(super) fn open(dir: &Path, crew: &CrewState) -> Known {
    let mut groups = Groups::default();
    groups.follow(crew);
    Known::open(dir, crew, &groups, true, false)
}

/// The first address of `kind` in `text`.
pub(super) fn address(kind: AddressKind, text: &str) -> Address {
    let mut found = addresses_in(text).into_iter();
    found
        .find(|address| address.kind == kind)
        .expect("an address")
}

pub(super) fn mail(text: &str) -> Address {
    address(AddressKind::Mail, text)
}

pub(super) fn site(text: &str) -> Address {
    address(AddressKind::Site, text)
}

/// A tool of an app gives `answer` in `chat`.
pub(super) fn app_gives(known: &Known, chat: &str, tool: &str, answer: &Value) {
    let call = json!({
        "toolCallId": "t1",
        "kind": "other",
        "title": tool,
        "status": "completed",
        "rawOutput": answer,
    });
    tool_gives(known, chat, call);
}

/// The agent in `chat` says that the call `tool` is over, and what it gave is
/// heard.
pub(super) fn tool_gives(known: &Known, chat: &str, tool: Value) {
    tool_ends(known, chat, tool);
    known.catch_up();
}

/// The same, but nobody read yet what it gave.
pub(super) fn tool_ends(known: &Known, chat: &str, tool: Value) {
    let event = AcpEvent {
        sid: Some(chat.to_string()),
        type_: events::EVENT_TOOL_CALL,
        payload: json!({ "toolCall": tool }),
    };
    known.hears(chat, &event, || true);
}
