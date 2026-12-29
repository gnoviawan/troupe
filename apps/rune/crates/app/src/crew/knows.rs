//! "Knows what happened in Shop team and Ads team": what a teammate was told, with a message in
//! their own chat, of what they did elsewhere. Each place opens, and the arrow shows what they read.
//! Detailed, and Code, which has no Simple, count: "Knows about: Shop team, 3 since Tuesday", and
//! show the text word for word. On a phone the whole line is the arrow, and the places open from
//! under it. And the line in a group for a teammate who looked in another place.

use model::acp::types::ChatMessage;
use model::crew::CrewMemberView;
use model::crew_knows::{self, news, place_name};
use model::crew_places::Place;
use model::crew_room_words::name_list;
use rune::{El, Span, col, icon, row, text};
use theme::icons as i;
use troupe_protocol::ws::PromptKnowsPlace;
use ui::{Button, ButtonSize, ButtonVariant};

use super::local_time;
use super::talk::Look;
use crate::{Route, State};

/// How many places Simple names. The rest are in the text behind the arrow.
const NAMED: usize = 3;
/// What the line that counts begins with.
const COUNTED: &str = "Knows about:";

/// Where a place is read.
enum Way {
    Group(String),
    Chat(String),
}

/// Which chat of a teammate a place without a group is.
fn apart(place: &PromptKnowsPlace) -> Place<'static> {
    if place.name.is_some() { Place::Teammates } else { Place::Initiative }
}

/// None for a place that is gone, and in a window of the chat alone, which opens nothing else.
fn way(s: &State, member: &CrewMemberView, place: &PromptKnowsPlace) -> Option<Way> {
    if s.route != Route::Workspace || !(s.in_crew() || s.crew.code_rail_visible()) {
        return None;
    }
    if let Some(id) = &place.group_id {
        return s.group_named(id).map(|group| Way::Group(group.id.clone()));
    }
    let of = apart(place);
    let seat = s.crew.chats_of(&member.id).find(|seat| seat.place == of && !seat.ended)?;
    Some(Way::Chat(seat.chat.to_owned()))
}

/// The line for what came with `message`. None when it brought no news, and in Simple also when the
/// row over the talk says all of it.
pub(super) fn line(s: &State, look: Look, member: &CrewMemberView, message: &ChatMessage) -> Option<El> {
    let news = news(message)?;
    let simple = s.in_crew() && !s.crew.detailed;
    let in_row = |at: &PromptKnowsPlace| at.group_id.is_none() && super::apart_row::says(s, member, apart(at));
    let places: Vec<&PromptKnowsPlace> = news.places.iter().filter(|at| !in_row(at)).collect();
    if simple && places.is_empty() {
        return None;
    }
    let key = format!("crew-knows-{}", message.id);
    let open = s.session.chat.reader.is_tool_open(&key);
    let line = match (simple, look.phone) {
        (_, true) => folded(look, member, &key, &OneLine::of(s, member, &places, simple), open),
        (true, false) => named(s, look, member, &key, &places, open),
        (false, false) => counted(s, look, member, &key, &places, open),
    };
    // The line that names no place says already what is told here.
    let is_said = !simple && places.is_empty();
    let told = open.then(|| {
        let words = if simple { crew_knows::told(&news.text) } else { news.text.clone() };
        let exactly = if simple { "" } else { ", word for word" };
        let head = (!is_said).then(|| quiet(look, format!("What {} was told{exactly}:", member.name)).key(format!("{key}-head")).wrap().pl(20.0));
        // Under the words of this line, which begin nearer to the edge than an answer's.
        let body = super::transcript::post_body(look.t, format!("{key}-text"), &words, look.phone).pl(20.0);
        let ways = (look.phone && !places.is_empty()).then(|| ways(s, look, member, &key, &places));
        col().w_full().gap(4.0).children(ways).children(head).child(body)
    });
    Some(col().key(key).w_full().child(line).children(told))
}

/// The height of what one can press in the line.
fn side(look: Look) -> f32 {
    if look.phone { 44.0 } else { 28.0 }
}

fn quiet(look: Look, words: String) -> El {
    text(words).font(look.small(400.0)).color(look.t.colors.muted_foreground)
}

/// What the line begins with.
fn lead(look: Look, words: String) -> El {
    row()
        .shrink_by(0.0)
        .min_h(side(look))
        .gap(6.0)
        .items_center()
        .child(icon(&i::HISTORY, 14.0).color(look.t.colors.muted_foreground).a11y_hidden())
        .child(quiet(look, words).single_line())
}

/// Shows and hides the text the teammate got.
fn arrow(look: Look, member: &CrewMemberView, key: &str, open: bool) -> El {
    let press = key.to_owned();
    Button::icon_only(
        if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT },
        format!("What {} was told", member.name),
        ButtonSize::IconXs,
    )
    .variant(ButtonVariant::Ghost)
    .rest_ink(look.t.colors.muted_foreground)
    .side(side(look))
    .build(look.t)
    .shrink_by(0.0)
    .key(format!("{key}-open"))
    .expanded(open)
    .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&press))
}

fn begins(places: &[&PromptKnowsPlace]) -> &'static str {
    if places.iter().all(|at| at.group_id.is_some()) { "Knows what happened in" } else { "Knows about" }
}

/// The words of `named` or `counted` as one text, and what in it is the name of a place.
struct OneLine {
    words: String,
    places: Vec<std::ops::Range<usize>>,
}

impl OneLine {
    fn of(s: &State, member: &CrewMemberView, places: &[&PromptKnowsPlace], simple: bool) -> Self {
        if places.is_empty() {
            return Self { words: format!("What {} was told", member.name), places: Vec::new() };
        }
        let (listed, words) = if simple {
            let mut listed: Vec<String> = places.iter().take(NAMED).map(|at| called(s, member, at)).collect();
            listed.extend((places.len() > NAMED).then(|| format!("{} more", places.len() - NAMED)));
            let names: Vec<&str> = listed.iter().map(String::as_str).collect();
            let words = format!("{} {}", begins(places), name_list(&names));
            (listed, words)
        } else {
            let listed: Vec<String> = places.iter().map(|at| since(s, member, at)).collect();
            // Beside each other they would break anywhere, and a line begin with what parts them.
            let words = format!("{COUNTED} {}", listed.join("\n"));
            (listed, words)
        };
        let mut from = if simple { begins(places).len() } else { COUNTED.len() };
        let found = listed.iter().map(|name| {
            let start = from + words[from..].find(name).unwrap_or_default();
            from = start + name.len();
            start..from
        });
        let places = found.collect();
        Self { words, places }
    }
}

/// The line on a phone: one press for all of it, on as many lines as it needs. A press for each
/// place would be 44 high, and the line taller than the answer under it.
fn folded(look: Look, member: &CrewMemberView, key: &str, line: &OneLine, open: bool) -> El {
    let c = &look.t.colors;
    let words = &line.words;
    let spans: Vec<Span> = line.places.iter().map(|at| Span::new(at.start, at.end).color(c.foreground)).collect();
    let sign = |glyph, side| row().shrink_by(0.0).h(20.0).items_center().child(icon(glyph, side).color(c.muted_foreground).a11y_hidden());
    let press = key.to_owned();
    let label = if line.places.is_empty() { words.clone() } else { format!("{}. Show what {} was told", words.replace('\n', ", "), member.name) };
    pressable(look, row().key(format!("{key}-open")).w_full().min_h(side(look)).py(2.0).items_center())
        .label(label)
        .expanded(open)
        .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&press))
        .child(
            row()
                .min_w(0.0)
                .shrink()
                .gap(6.0)
                .items_start()
                .child(sign(&i::HISTORY, 14.0))
                .child(quiet(look, words.clone()).spans(spans).wrap_anywhere().min_w(0.0).shrink())
                .child(sign(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 16.0)),
        )
}

/// What opens the places of a line that is one press. Underlined, or two beside each other read as
/// one sentence.
fn ways(s: &State, look: Look, member: &CrewMemberView, key: &str, places: &[&PromptKnowsPlace]) -> El {
    let opens = places.iter().enumerate().filter(|(_, at)| way(s, member, at).is_some());
    let rows = opens.map(|(n, at)| {
        let name = called(s, member, at);
        let words = format!("Open {name}");
        let link = Span::new(0, words.len()).underline(look.t.colors.muted_foreground);
        place(s, look, member, format!("{key}-{n}"), at, place_words(look, words).spans(vec![link]), &name)
    });
    // The words begin where those of the line do.
    row().w_full().flex_wrap().gap(8.0).pl(16.0).children(rows.collect::<Vec<_>>())
}

/// "Knows what happened in Shop team, Ads team, Launch and 2 more". The last words open the text.
fn named(s: &State, look: Look, member: &CrewMemberView, key: &str, places: &[&PromptKnowsPlace], open: bool) -> El {
    let shown = places.len().min(NAMED);
    let more = places.len() - shown;
    let mut out = row().w_full().flex_wrap().items_center().child(lead(look, begins(places).to_owned()));
    for (n, at) in places.iter().take(shown).enumerate() {
        let name = called(s, member, at);
        // The one before "and" has no comma.
        let next_is_and = n + 2 == shown + usize::from(more > 0);
        let is_last = n + 1 == shown && more == 0;
        let words = if next_is_and || is_last { name.clone() } else { format!("{name},") };
        out = out.child(place(s, look, member, format!("{key}-{n}"), at, place_words(look, words), &name));
        if next_is_and && more == 0 {
            out = out.child(quiet(look, "and".to_owned()).single_line());
        }
    }
    if more > 0 {
        let press = key.to_owned();
        let rest = pressable(look, row().key(format!("{key}-more")).min_h(side(look)).px(4.0).items_center())
            .label(format!("and {more} more. Show what {} was told", member.name))
            .expanded(open)
            .child(text(format!("and {more} more")).font(look.small(400.0)).color(look.t.colors.foreground).single_line())
            .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&press));
        out = out.child(rest);
    }
    out.child(arrow(look, member, key, open))
}

/// "Shop team, 3 since Tuesday".
fn since(s: &State, member: &CrewMemberView, at: &PromptKnowsPlace) -> String {
    let now = crate::ids::now_ms() as i64;
    format!("{}, {} since {}", called(s, member, at), at.count, local_time::since(at.since as i64, now))
}

/// "Knows about: Shop team, 3 since Tuesday", with every place.
fn counted(s: &State, look: Look, member: &CrewMemberView, key: &str, places: &[&PromptKnowsPlace], open: bool) -> El {
    let rows: Vec<El> = places
        .iter()
        .enumerate()
        .map(|(n, at)| {
            let words = since(s, member, at);
            place(s, look, member, format!("{key}-{n}"), at, place_words(look, words.clone()), &words)
        })
        .collect();
    let begins = if rows.is_empty() { format!("What {} was told", member.name) } else { COUNTED.to_owned() };
    row()
        .w_full()
        .gap(2.0)
        .items_start()
        .child(lead(look, begins))
        .child(row().gap(4.0).flex_wrap().items_center().min_w(0.0).shrink().children(rows))
        .child(arrow(look, member, key, open))
}

fn called(s: &State, member: &CrewMemberView, place: &PromptKnowsPlace) -> String {
    let group = place.group_id.as_deref().and_then(|id| s.group_named(id));
    place_name(place, &member.name, group.map(|group| group.name.as_str()))
}

fn pressable(look: Look, out: El) -> El {
    let c = &look.t.colors;
    out.role("button").focusable(true).focus_ring(2.0, 0.0, c.focus_ring).radius(6.0).hover(c.row_hover)
}

fn place_words(look: Look, words: String) -> El {
    text(words).font(look.small(400.0)).wrap_anywhere().shrink().min_w(0.0)
}

/// One place as `words`, which opens it. `name` says to a screen reader what opens.
fn place(s: &State, look: Look, member: &CrewMemberView, key: String, place: &PromptKnowsPlace, words: El, name: &str) -> El {
    let c = &look.t.colors;
    let out = row().key(key).min_h(side(look)).min_w(0.0).shrink().px(4.0).items_center();
    let Some(way) = way(s, member, place) else { return out.child(words.color(c.muted_foreground)) };
    pressable(look, out).label(format!("Open {name}")).child(words.color(c.foreground)).on_press(move |s: &mut State| match &way {
        Way::Group(id) => s.open_group_here(id),
        Way::Chat(chat) => s.open_work(chat, None),
    })
}

/// "Raka looked in Ads team", over what Raka said in this group.
pub(super) fn looked(look: Look, words: String) -> El {
    super::transcript::marker_row(look, &i::HISTORY, words, true).key("looked")
}
