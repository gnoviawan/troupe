//! Scenes of "Ask Mia to tidy up" for the snapshot runner: the button in Memory, what it says while
//! Mia is at work, and the answer with what changed.

use model::crew::MemoryNote;
use serde_json::json;
use ui::overlay::ToastKind;

use super::about_state::MemoryStatus;
use super::remembered_scenes::change;
use crate::State;

/// How many notes Mia has. From 60 on the computer offers it.
const MANY: usize = 62;

/// `--scene crew-about-memory-tidy`: so many notes that Mia can be asked to tidy up.
pub fn tidy_scene(s: &mut State) {
    super::about_memory_scene(s);
    let MemoryStatus::Ready(view) = &mut s.crew_ui.memory.status else { return };
    let more = (view.notes.len()..MANY).map(|n| MemoryNote {
        id: format!("note-{n}"),
        text: format!("Customer {n} pays by bank transfer."),
        ..MemoryNote::default()
    });
    view.notes.extend(more);
    view.can_tidy = true;
}

/// `--scene crew-about-memory-tidy-light`: the same in the light theme.
pub fn tidy_light_scene(s: &mut State) {
    tidy_scene(s);
    s.dark = false;
}

/// `--scene crew-about-memory-tidy-busy`: the button was pressed while Mia was at work.
pub fn tidy_busy_scene(s: &mut State) {
    tidy_scene(s);
    s.toasts.push(s.now, ToastKind::Error, "Mia is at work", Some("Ask again when Mia is done."));
}

/// `--scene crew-chat-tidied`: Raka was asked, and the list of what changed is open. Three notes were put
/// into one, so that one changed twice.
pub fn tidied_scene(s: &mut State) {
    super::chat_knows_scene(s);
    let now = crate::ids::now_ms() as i64;
    let said = [
        ("turn:notes-tidy-1", "user", "Tidy up your notes.", 60_000),
        ("a3", "agent", "I put together what said the same about posting times and photos, and dropped five notes that were double or over.", 20_000),
    ]
    .map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        serde_json::from_value(json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago})).expect("scene message")
    });
    s.session.chat.acp.messages.get_mut("crew-raka").expect("the chat").extend(said);
    let changed = [
        ("Post at 10:00, and on Saturday at 9:00", "Post at 10:00"),
        ("Post at 10:00, on Saturday at 9:00 and never on Sunday", "Post at 10:00, and on Saturday at 9:00"),
        ("The shop's photos are on the shared drive, by month", "The shop's photos are on the shared drive"),
        ("Bima checks every price before it is posted", "Ask Bima about prices"),
    ]
    .map(|(text, before)| json!({"kind": "changed", "text": text, "before": before}));
    let forgot = [
        "On Saturday post at 9:00",
        "Do not post on Sunday",
        "Photos are sorted by month",
        "The September offer ends on the 30th",
        "The shop is closed on 17 August",
    ]
    .map(|text| json!({"kind": "removed", "text": text}));
    let rows: Vec<_> = changed.into_iter().chain(forgot).enumerate().collect();
    let rows: Vec<_> = rows.iter().map(|(n, fields)| change(&format!("t{n}"), *n as u64 + 1, "crew-raka", "notes-tidy-1", fields)).collect();
    s.crew_remembered_watched(&json!({"changes": rows}), false);
    s.session.chat.reader.toggle_tool("crew-remembered-crew-raka-notes-tidy-1");
}

/// `--scene crew-chat-tidied-light`: the same in the light theme.
pub fn tidied_light_scene(s: &mut State) {
    tidied_scene(s);
    s.dark = false;
}
