//! An empty chat's start screen (`ChatEmptyState` and `chat-start.tsx`): the same greeting as
//! the launcher, asking about the chat's project (a quick chat names none). On the desktop the
//! greeting and the composer sit centred in the pane as the launcher's do; on the phone the
//! greeting sits in the room above the composer, which stays at the bottom.

use rune::{El, Transition, col, el};
use theme::Tokens;
use ui::composer::view::Place;

use crate::State;
use crate::composer::Host;

/// A chat's place in the first-send morph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Morph {
    /// The start screen shows.
    Start,
    /// The first send left it: the transcript enters on its next draw.
    Entering,
    /// The transcript entered.
    Done,
}

/// Whether the chat shows its start screen: loaded, nothing in its transcript and no turn
/// running (`useChatTimelineEmpty`), no worktree card, and its plain composer showing. A chat
/// that leaves it has its transcript enter after the composer's flight.
pub(crate) fn shown(s: &State, t: &'static Tokens, session_id: &str) -> bool {
    let start = s.session.chat.loaded.contains(session_id)
        && ui::chat::timeline_empty(&s.session.chat.acp, session_id)
        && s.session_worktree_card(t, session_id).is_none()
        && crate::chat_view::composer_shown(s, session_id);
    let mut morph = s.session.chat.start_morph.borrow_mut();
    match (start, morph.get(session_id)) {
        (true, _) => {
            morph.insert(session_id.to_owned(), Morph::Start);
        }
        (false, Some(Morph::Start)) => {
            morph.insert(session_id.to_owned(), Morph::Entering);
        }
        _ => {}
    }
    start
}

/// Whether the chat's start screen showed on its last draw.
pub(crate) fn on_start_screen(s: &State, session_id: &str) -> bool {
    s.session.chat.start_morph.borrow().get(session_id) == Some(&Morph::Start)
}

/// The composer's shared-element id while it can morph (`useComposerMorph`): the start block's
/// composer and the dock's carry the same one, so the first send flies it down.
pub(crate) fn morph_id(s: &State, session_id: &str) -> Option<String> {
    s.session.chat.start_morph.borrow().contains_key(session_id).then(|| format!("composer-start-{session_id}"))
}

/// The hero exits in place on the first send: opacity 1 to 0 and scale to 0.98
/// (`StartScreenPart`). It mounts as it is (`initial={false}`): `identity`, since a `none`
/// insertion would make the removal instant too.
fn exits(e: El) -> El {
    e.transition(Transition::asymmetric(Transition::identity(), Transition::scale(0.98).combined(Transition::opacity())))
}

/// `ChatTimelineStage`: the region above the docked composer, kept across the first send so
/// the start screen can exit in it and the transcript enter. The transcript rises 8 points and
/// fades in 80 ms after the composer moved, once; later draws keep it in place.
pub(crate) fn stage(s: &State, session_id: &str, body: El) -> El {
    let mut morph = s.session.chat.start_morph.borrow_mut();
    let Some(now) = morph.get(session_id).copied() else { return body };
    let timeline = col().key(format!("chat-timeline-{session_id}")).w_full().grow(1.0).min_h(0.0).child(body);
    // No transition otherwise: a `none` here would make the transcript's own exits instant.
    let timeline = if now == Morph::Entering {
        morph.insert(session_id.to_owned(), Morph::Done);
        timeline.transition(Transition::offset(0.0, 8.0).combined(Transition::opacity())).enter_delay(0.08)
    } else {
        timeline
    };
    stage_frame(session_id).child(timeline)
}

/// The stage's own element, the same while the start screen shows and after.
fn stage_frame(session_id: &str) -> El {
    col().key(format!("chat-stage-{session_id}")).w_full().grow(1.0).min_h(0.0)
}

/// `ChatStartHero`'s question: "What should we do in {project}?", or with no project
/// "What should we do?". A chat whose project is unknown here asks about "this folder".
fn hero(s: &State, t: &'static Tokens, session_id: &str) -> El {
    // The live session's record, else the chat list's row (as `file_link_roots` reads them).
    let live = s.session.chat.acp.sessions.get(session_id).map(|x| &x.rest);
    let listed = s.session.chats.get(session_id);
    let kind = live.and_then(|r| r.get("kind")).and_then(serde_json::Value::as_str).or_else(|| listed.and_then(|c| c.kind.as_deref()));
    if kind == Some("quick") {
        return ui::shell::launcher_question(t, "What should we do?".to_owned());
    }
    let project_id = s.session.chat.acp.session_project_id(session_id).or_else(|| listed.and_then(|c| c.project_id.as_deref()));
    let project = project_id.and_then(|id| s.session.projects.store.projects.iter().find(|p| p.id == id));
    ui::shell::launcher_heading(t, project.map_or("this folder", |p| p.name.as_str()))
}

/// The ASCII glow under an empty chat (`ChatStartGlow`). It covers the chat and fades out
/// on the first send. Reduced motion removes it at once.
pub(crate) fn glow(s: &State, t: &'static Tokens, session_id: &str) -> El {
    ui::glow::backdrop(format!("chat-glow-{session_id}"), t.colors.foreground, glow_shows(s))
}

/// What the glow has to show: nothing under Settings, a full-window page that is solid unless the
/// look is glass.
pub(crate) fn glow_shows(s: &State) -> ui::glow::Show {
    if s.settings_window().is_some() && !ui::glass::on() {
        return ui::glow::Show::Hidden;
    }
    ui::glow::uncovered(ui::base::shimmer_text::reduced_motion())
}

/// The start screen in the chat's stage. Phone: the greeting in the middle of the room above
/// the docked composer, 28 points kept under it (`CHAT_START_PHONE_HERO_CLASS`). Desktop: the
/// greeting 24 points over the composer, centred in the free height with a 44-point basis
/// under it, as the launcher lays it out (`composer_view::launcher`). The greeting is the
/// stage's own child, so it exits in place when the first send swaps the transcript in.
pub(crate) fn start_screen(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> El {
    let greeting = exits(col().key(format!("chat-start-{session_id}")).w_full().child(hero(s, t, session_id)));
    let host = Host::Chat(session_id.to_owned());
    // React's `CHAT_GUTTER_X` wraps the empty chat's composer too: 12 points below the
    // 400-point pane breakpoint, 20 at or above it (the phone keeps its 20-point hero gutter).
    let gutter = if phone { 20.0 } else { crate::composer::chat_gutter(s.composer_narrow(&host)) };
    let frame = stage_frame(session_id).items_center().px(gutter);
    if phone {
        return frame.justify_center().pb(28.0).child(greeting);
    }
    frame
        .child(el().key(format!("chat-start-top-{session_id}")).grow(1.0).min_h(0.0))
        .child(greeting.mb(24.0))
        .child(
            col()
                .key(format!("chat-start-composer-{session_id}"))
                .w_full()
                .max_w(680.0)
                .children(crate::chat_docks::prompt_cards(s, t, session_id, false))
                .child(crate::composer_view::composer(s, t, &host, Place::Start)),
        )
        .child(el().key(format!("chat-start-bottom-{session_id}")).grow(1.0).min_h(0.0))
        .child(el().key(format!("chat-start-tabs-{session_id}")).h(44.0))
}
