//! A post of the host's in a crew member's chat, as Code draws it: a work row that says where the
//! turn began, with the words under it. Crew's own transcript has its own form of it.

use model::crew_posts::{HandOff, Kind, Post};
use rune::{El, Icon, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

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
    let body = (!post.body.is_empty()).then(|| {
        text(post.body.to_owned())
            .key(format!("crew-post-body-{id}"))
            .font(if phone { TEXT_TOUCH } else { crate::type_::TEXT_SM })
            .color(t.colors.foreground)
            .wrap_anywhere()
            .pl(20.0)
    });
    col()
        .key(format!("crew-post-{id}"))
        .w_full()
        .py(8.0)
        .gap(4.0)
        .child(title(t, glyph(post), words, phone))
        .children(body)
}
