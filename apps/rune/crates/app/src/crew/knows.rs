//! "Knows about: Shop team, 3 new since Tuesday": what a teammate was told, with a message in
//! their own chat, of what they did elsewhere. Each place opens, and the arrow shows what they read,
//! word for word. And the line in a group for a teammate who looked in another place.

use model::acp::types::ChatMessage;
use model::crew::CrewMemberView;
use model::crew_knows::{news, place_words};
use model::crew_places::Place;
use rune::{El, col, icon, row, text};
use theme::icons as i;
use troupe_protocol::ws::PromptKnowsPlace;
use ui::{Button, ButtonSize, ButtonVariant};

use super::local_time;
use super::talk::Look;
use crate::{Route, State};

/// Where a place is read.
enum Way {
    Group(String),
    Chat(String),
}

/// None for a place that is gone, and in a window of the chat alone, which opens nothing else.
fn way(s: &State, member: &CrewMemberView, place: &PromptKnowsPlace) -> Option<Way> {
    if s.route != Route::Workspace || !(s.in_crew() || s.crew.code_rail_visible()) {
        return None;
    }
    if let Some(id) = &place.group_id {
        return s.group_named(id).map(|group| Way::Group(group.id.clone()));
    }
    let of = if place.name.is_some() { Place::Teammates } else { Place::Initiative };
    let seat = s.crew.chats_of(&member.id).find(|seat| seat.place == of && !seat.ended)?;
    Some(Way::Chat(seat.chat.to_owned()))
}

/// The line for what came with `message`. None when it brought no news.
pub(super) fn line(s: &State, look: Look, member: &CrewMemberView, message: &ChatMessage) -> Option<El> {
    let c = &look.t.colors;
    let news = news(message)?;
    let key = format!("crew-knows-{}", message.id);
    let open = s.session.chat.reader.is_tool_open(&key);
    let side = if look.phone { 44.0 } else { 28.0 };
    let lead = row()
        .shrink_by(0.0)
        .min_h(side)
        .gap(6.0)
        .items_center()
        .child(icon(&i::HISTORY, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text("Knows about:").font(look.small(400.0)).color(c.muted_foreground).single_line());
    let rows: Vec<El> = news.places.iter().enumerate().map(|(n, at)| place(s, look, member, format!("{key}-{n}"), at)).collect();
    let places = if look.phone { col().items_start() } else { row().gap(4.0).flex_wrap().items_center() };
    let press = key.clone();
    let arrow = Button::icon_only(
        if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT },
        format!("What {} was told", member.name),
        ButtonSize::IconXs,
    )
    .variant(ButtonVariant::Ghost)
    .rest_ink(c.muted_foreground)
    .build(look.t)
    .min_w(side)
    .min_h(side)
    .shrink_by(0.0)
    .key(format!("{key}-open"))
    .expanded(open)
    .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&press));
    let line = row().w_full().gap(2.0).items_start().child(lead).child(places.min_w(0.0).shrink().children(rows)).child(arrow);
    let told = open.then(|| super::transcript::post_body(look.t, format!("{key}-text"), &news.text, look.phone));
    Some(col().key(key).w_full().child(line).children(told))
}

/// "Shop team, 3 new since Tuesday", which opens Shop team.
fn place(s: &State, look: Look, member: &CrewMemberView, key: String, place: &PromptKnowsPlace) -> El {
    let c = &look.t.colors;
    let now = crate::ids::now_ms() as i64;
    let group = place.group_id.as_deref().and_then(|id| s.group_named(id));
    let since = local_time::since(place.since as i64, now);
    let words = place_words(place, group.map(|group| group.name.as_str()), &since);
    let out = row().key(key).min_h(if look.phone { 44.0 } else { 28.0 }).min_w(0.0).shrink().px(4.0).items_center();
    let label = |ink| text(words.clone()).font(look.small(400.0)).color(ink).wrap_anywhere().shrink().min_w(0.0);
    let Some(way) = way(s, member, place) else { return out.child(label(c.muted_foreground)) };
    out.role("button")
        .label(format!("Open {words}"))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .radius(6.0)
        .hover(c.row_hover)
        .child(label(c.foreground))
        .on_press(move |s: &mut State| match &way {
            Way::Group(id) => s.open_group_here(id),
            Way::Chat(chat) => s.open_work(chat, None),
        })
}

/// "Raka looked in Ads team", over what Raka said in this group.
pub(super) fn looked(look: Look, words: String) -> El {
    super::transcript::marker_row(look, &i::HISTORY, words, true).key("looked")
}
