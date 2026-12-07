//! An empty chat's start screen (`ChatEmptyState` and `chat-start.tsx`): the same greeting as
//! the launcher, asking about the chat's project (a quick chat names none). On the desktop the
//! greeting and the composer sit centred in the pane as the launcher's do; on the phone the
//! greeting sits in the room above the composer, which stays at the bottom.

use rune::{El, col, el};
use theme::Tokens;
use ui::composer::view::Place;

use crate::State;
use crate::composer::Host;

/// Whether the chat shows its start screen: loaded, nothing in its transcript and no turn
/// running (`useChatTimelineEmpty`), no worktree card, and its plain composer showing.
pub(crate) fn shown(s: &State, t: &'static Tokens, session_id: &str) -> bool {
    s.chat.loaded.contains(session_id)
        && ui::chat::timeline_empty(&s.chat.acp, session_id)
        && s.session_worktree_card(t, session_id).is_none()
        && crate::chat_view::composer_shown(s, session_id)
}

/// `ChatStartHero`'s question: "What should we do in {project}?", or with no project
/// "What should we do?". A chat whose project is unknown here asks about "this folder".
fn hero(s: &State, t: &'static Tokens, session_id: &str) -> El {
    // The live session's record, else the chat list's row (as `file_link_roots` reads them).
    let live = s.chat.acp.sessions.get(session_id).map(|x| &x.rest);
    let listed = s.chats.get(session_id);
    let kind = live.and_then(|r| r.get("kind")).and_then(serde_json::Value::as_str).or_else(|| listed.and_then(|c| c.kind.as_deref()));
    if kind == Some("quick") {
        return ui::shell::launcher_question(t, "What should we do?".to_owned());
    }
    let project_id = s.chat.acp.session_project_id(session_id).or_else(|| listed.and_then(|c| c.project_id.as_deref()));
    let project = project_id.and_then(|id| s.projects.store.projects.iter().find(|p| p.id == id));
    ui::shell::launcher_heading(t, project.map_or("this folder", |p| p.name.as_str()))
}

/// The phone start screen's body: the greeting in the middle of the room above the composer,
/// 28 points kept under it (`CHAT_START_PHONE_HERO_CLASS`).
pub(crate) fn phone_body(s: &State, t: &'static Tokens, session_id: &str) -> El {
    col()
        .key(format!("chat-start-{session_id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .px(20.0)
        .pb(28.0)
        .child(hero(s, t, session_id))
}

/// The desktop start block: the greeting 24 points over the composer, centred in the free
/// height with a 44-point basis under it, as the launcher lays it out (`composer_view::launcher`).
pub(crate) fn desktop_body(s: &State, t: &'static Tokens, session_id: &str) -> El {
    let host = Host::Chat(session_id.to_owned());
    col()
        .key(format!("chat-start-{session_id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .px(20.0)
        .child(el().grow(1.0).min_h(0.0))
        .child(hero(s, t, session_id).mb(24.0))
        .child(col().w_full().max_w(680.0).child(crate::composer_view::composer(s, t, &host, Place::Start)))
        .child(el().grow(1.0).min_h(0.0))
        .child(el().h(44.0))
}
