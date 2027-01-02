//! A post of the host's in a crew member's chat, as Code draws it: a work row that says where the
//! turn began, with the words under it. Crew's own transcript has its own form of it.

use model::acp::types::{ChatMessage, Role};
use model::crew_posts::{HandOff, Kind, Post};
use rune::{El, Icon, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::Ctx;
use super::rows::{Second, actions};
use super::timeline::message_text;
use crate::type_::{TEXT_TOUCH, TEXT_XS};

#[must_use]
pub fn glyph(post: &Post<'_>) -> &'static Icon {
    match post.kind {
        Kind::Routine => &i::CALENDAR_CLOCK,
        Kind::HandOff if matches!(post.hand_off(|_| false), Some(HandOff::From { .. })) => &i::ARROW_DOWN_LEFT,
        Kind::HandOff => &i::ARROW_RIGHT_LEFT,
        Kind::Group => &i::USERS,
        Kind::Idea => &i::LIGHTBULB,
        Kind::Notice => &i::REFRESH_CW,
        Kind::SubAgents => &i::BOT,
    }
}

/// A work row that stands in for a message nobody typed.
pub(super) fn line(t: &Tokens, mark: &'static Icon, words: String, phone: bool) -> El {
    row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(mark, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(
            text(words)
                .font(if phone { TEXT_TOUCH } else { TEXT_XS })
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

/// The same row for a title a person wrote: it wraps, since its end stands nowhere else.
fn title(t: &Tokens, mark: &'static Icon, words: String, phone: bool) -> El {
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    row()
        .w_full()
        .gap(6.0)
        .items_start()
        .child(row().h(if phone { 24.0 } else { 20.0 }).items_center().child(icon(mark, 14.0).color(t.colors.muted_foreground).a11y_hidden()))
        .child(
            text(words)
                .key("title")
                .font(font)
                .color(t.colors.muted_foreground)
                .wrap_anywhere()
                .py(if phone { 0.0 } else { 2.0 })
                .grow(1.0)
                .min_w(0.0),
        )
}

pub(super) fn view(t: &Tokens, id: &str, post: &Post<'_>, phone: bool) -> El {
    let words = post.kind.word().map_or_else(|| post.name.to_owned(), |word| format!("{word} · {}", post.name));
    let font = if phone { TEXT_TOUCH } else { crate::type_::TEXT_SM };
    let plain = |words: &str| text(words.to_owned()).font(font).color(t.colors.foreground).wrap_anywhere();
    let body = (!post.body.is_empty()).then(|| {
        // What a person wrote in a group can answer a message there.
        let (reply, typed) = if post.kind == Kind::Group { model::crew_via::split(post.body) } else { (None, post.body) };
        let body = match reply {
            Some(reply) => super::via::over(super::via::answered(t, font, &reply), (!typed.trim().is_empty()).then(|| plain(typed))),
            None => plain(typed),
        };
        body.key(format!("crew-post-body-{id}")).pl(20.0)
    });
    col()
        .key(format!("crew-post-{id}"))
        .w_full()
        .py(8.0)
        .gap(4.0)
        .child(title(t, glyph(post), words, phone))
        .children(body)
}

/// The message a crew hire puts on record in place of the prompt it sends.
pub(super) fn is_hired_marker(m: &ChatMessage) -> bool {
    m.role == Role::User && !model::crew_via::is_elsewhere(m) && model::crew_intro::hired_marker(&message_text(m)).is_some()
}

/// What an answer says. A crew member's sign that they have nothing to add to a group's message is not
/// for a person.
pub(super) fn words<S: 'static>(ctx: &Ctx<S>, m: &ChatMessage) -> String {
    let words = readable(ctx, message_text(m), m.streaming);
    // Put on the message before the work, so it is one of the steps.
    let reacted = || model::crew_hearing::said(&message_text(m), m.streaming).reacted;
    if words.is_empty() && ctx.hooks.worker.is_some() { reacted().unwrap_or_default() } else { words }
}

/// `text` without that sign, as a person reads and copies it.
pub(super) fn readable<S: 'static>(ctx: &Ctx<S>, text: String, open: bool) -> String {
    if ctx.hooks.worker.is_some() { model::crew_hearing::said(&text, open).words } else { text }
}

/// The line in place of an answer that is only such a sign.
pub(super) fn passed<S: 'static>(ctx: &Ctx<S>, m: &ChatMessage) -> Option<El> {
    ctx.hooks.worker.as_ref()?;
    let words = model::crew_hearing::said(&message_text(m), m.streaming).passed?;
    Some(col().w_full().py(super::sizes::ROW).child(line(ctx.t, &i::CHECK, words, ctx.phone).key("passed")))
}

/// What the host wrote in a crew member's chat, with Copy as the only action.
pub(super) fn host_post<S: 'static>(ctx: &Ctx<S>, m: &ChatMessage, last: bool) -> Option<El> {
    // A limit notice is in ordinary chats too, and only a member's shows it as a post.
    let members = ctx.hooks.speaker.is_some();
    if !members && !model::crew_posts::by_host(&m.id) {
        return None;
    }
    let words = message_text(m);
    let post = model::crew_posts::read(&m.id, &words).or_else(|| model::crew_posts::notice(&m.id, &words))?;
    let view = view(ctx.t, &m.id, &post, ctx.phone);
    let copy = actions(ctx, &m.id, words.trim().to_owned(), None, Second::None, last, None, None);
    Some(col().w_full().hover_group().child(view).child(copy))
}

/// The line where a new topic begins, drawn as the Crew transcript draws it.
pub(super) fn new_topic(t: &Tokens, key: &str, phone: bool) -> El {
    col().w_full().pb(12.0).child(line(t, &i::MESSAGE_SQUARE_PLUS, crate::composer::skills::TOPIC_LABEL.to_owned(), phone).key(format!("crew-topic-{key}")))
}

/// The hire as a work row, drawn as the Crew transcript draws it.
pub(super) fn hired(t: &Tokens, id: &str, words: String, phone: bool) -> El {
    col().w_full().pb(12.0).child(line(t, &i::USER_PLUS, words, phone).key(format!("crew-hired-marker-{id}")))
}
