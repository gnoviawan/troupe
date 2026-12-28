//! Crew's reading view. Tool detail is opt-in; a pending approval sits where it was asked
//! (mockup 14), and a question is the last row. Never expose raw transport errors as conversation text.
use super::doing::{self, Doing};
use super::group_runs;
use super::talk::{self, COLUMN, Look, NameLine, Said, Step, Went};
use super::talk_seen::Marks;
use crate::State;
use model::acp::types::{Object, Role};
use model::crew::CrewMemberView;
use model::crew_posts::{self, Kind, Post};
use rune::{El, col, el, icon, row, text};
use std::collections::BTreeMap;
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::chat::attachments::Stands;
use ui::chat::picture::Pictures;
use ui::{Button, ButtonSize, ButtonVariant};

/// The face beside what a teammate said.
pub(super) const FACE: f32 = 32.0;

/// The column of all rows of a talk, in its scroller.
pub(super) fn rows_key(session: &str) -> String {
    format!("crew-chat-rows-{session}")
}

pub fn view(
    s: &State,
    t: &'static Tokens,
    member: &CrewMemberView,
    session: &str,
    phone: bool,
) -> El {
    let look = Look { t, phone };
    let hooks = super::group_transcript::hooks(s, t, session, look.prose());
    let crew: Vec<&CrewMemberView> = s.crew.members.iter().collect();
    // A growth stack, as the Code transcript is: each row's place follows the drawn height of the
    // rows above. In a plain column a streamed line draws at once while the rows below still
    // glide to their new place, so they cover it.
    let mut content = col()
        .key(rows_key(session))
        .w_full()
        .max_w(COLUMN)
        .gap(look.gap())
        .pt(if phone { 14.0 } else { 24.0 })
        .pb(24.0)
        .growth(rune::GrowthSpec::default());
    let messages = s
        .session
        .chat
        .acp
        .messages
        .get(session)
        .map_or(&[][..], Vec::as_slice);
    let tools = s
        .session
        .chat
        .acp
        .tool_calls
        .get(session)
        .map_or(&[][..], Vec::as_slice);
    // Tool calls are placed by their host timestamp, ahead of the next message.
    let mut next_tool = 0;
    let mut handed = super::transcript_hand_offs::HandedOff::of(s, t, member, phone);
    let mut told = super::remembered::Told::of(s, look, session, messages);
    let mut hired = false;
    let shown: Vec<_> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let mut item = super::approval_card::chat_item(s, t, session, phone);
    let mut asks = item.as_ref().map_or_else(String::new, |i| i.shape.clone());
    // How many messages and steps stand over the card.
    let mut over = (0, 0);
    // Whether the last row drawn is the member's own, so that a card under it needs no face.
    let mut theirs = false;
    // What was said in a group is in the group: here one line opens it. Detailed shows all of it.
    let runs = if s.crew.detailed { BTreeMap::new() } else { group_runs::runs(handed.posts, &shown) };
    // The last message of the run that is left out.
    let mut folded: Option<usize> = None;
    let mut marks = Marks::of(s, look, session);
    let busy = s.session.chat.acp.sessions.get(session).is_some_and(model::acp::types::Session::turn_busy);
    // A phone has no pointer to find Copy with, so the last answer shows it.
    let last = shown.iter().rposition(|m| m.role != Role::User).filter(|_| phone && !busy);
    for (n, message) in shown.iter().enumerate() {
        // The steps and the hand-offs before this message are the run's too.
        let after_run = folded.is_some();
        folded = folded.filter(|last| n <= *last);
        let mut steps = Vec::new();
        while let Some(tool) = tools.get(next_tool) {
            if tool_at(tool) > message.timestamp {
                break;
            }
            steps.push(tool);
            next_tool += 1;
        }
        if after_run {
            steps.clear();
        }
        // Steps stand with the words that came after them. Those before the person's next message,
        // or before a card, have no such words.
        let card = item.take_if(|i| i.at < message.timestamp);
        let alone = match &card {
            _ if message.role == Role::User => steps.len(),
            Some(card) => steps.partition_point(|tool| tool_at(tool) <= card.at),
            None => 0,
        };
        let with = steps.split_off(alone);
        if let Some(first) = steps.first() {
            content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &steps));
        }
        if card.is_some() {
            over = (n, next_tool - with.len());
        }
        content = content.children(card.map(|i| asked(s, t, member, phone, i, true)));
        theirs = message.role != Role::User && folded.is_none();
        let mut handed_off = None;
        match message.role {
            Role::User if after_run => handed.skip(crew_posts::turn_id(&message.id)),
            Role::User => content = content.children(handed.next(crew_posts::turn_id(&message.id))),
            _ => handed_off = handed.before(message.timestamp),
        }
        if message.role == Role::User {
            content = content.children(told.next(message, !after_run));
        }
        if folded.is_none() {
            let from = with.first().map_or(message.timestamp, |first| tool_at(first));
            content = content.children(marks.before(from, theirs.then_some(message.timestamp)));
        }
        if let Some(run) = runs.get(&n) {
            folded = Some(run.last);
            content = content.child(group_runs::line(look, &message.id, run));
        }
        if folded.is_some() {
            continue;
        }
        // Under the message it came with, so over the answer.
        let knows = super::knows::line(s, look, member, message).map(|line| line.pl(if phone { 0.0 } else { FACE + 12.0 }));
        let mut words = group_runs::words(message);
        if message.role == Role::User
            && let Some(update) = model::acp::subagent_update::parse(&message.blocks)
        {
            let name = ui::chat::subagent_update::label(update.items.len());
            let body = ui::chat::subagent_update::plain(&update.items);
            let post = Post { kind: Kind::SubAgents, name: &name, body: &body };
            content = content.child(post_marker(s, t, &post, &message.id, &clock(message.timestamp), phone)).children(knows);
            continue;
        }
        if message.role == Role::User
            && let Some(post) = crew_posts::read(&message.id, &words).or_else(|| crew_posts::notice(&message.id, &words))
        {
            let time = clock(message.timestamp);
            let Some(marker) = handed.marker(&post, &message.id, &time) else {
                content = content.child(post_marker(s, t, &post, &message.id, &time, phone)).children(knows);
                continue;
            };
            content = content.child(marker);
            // What a person wrote in a group is their message here too.
            if post.kind != Kind::Group || post.hand_off(|_| true).is_some() || post.body.is_empty() {
                content = content.children(knows);
                continue;
            }
            words = post.body.to_owned();
        }
        if message.role == Role::User
            && message.blocks.iter().all(|b| b.get("text").is_some())
            && model::crew_intro::hired_marker(&words).is_some()
        {
            // A Retry puts the marker on record again, but they were hired once.
            if !std::mem::replace(&mut hired, true) {
                let words = hired_words(message.timestamp);
                let marker = marker_row(look, &i::USER_PLUS, words, false);
                content = content.child(marker.key(format!("crew-hired-marker-{}", message.id)));
            }
            continue;
        }
        let linked = model::crew_mentions::linked(&words, &crew);
        let prose = ui::markdown::prose(
            t,
            &format!("md-{}", message.id),
            &linked,
            message.streaming,
            &hooks.for_message(&message.id),
        );
        let items = model::chat_media::attachments(&message.blocks);
        let media = ui::chat::attachments::media_blocks(
            t,
            &format!("media-{}", message.id),
            &items,
            Pictures::of(&hooks, phone),
            if message.role == Role::User { Stands::Own } else { Stands::Reply },
        );
        let key = format!("crew-message-{}", message.id);
        let own = Said { session, id: &message.id, words: &words };
        let can_copy = !message.streaming && !words.trim().is_empty();
        let copy = (can_copy && !phone).then(|| talk::copy(s, look, own));
        if message.role == Role::User {
            let body = (media.is_none() || !words.trim().is_empty()).then(|| col().w_full().child(prose));
            let written = talk::written(look, COLUMN, media, copy, body);
            content = content.child(talk::held(look, written.key(key), own, false)).children(knows);
            continue;
        }
        let took = with.first().map(|first| (message.timestamp - tool_at(first)) as i64);
        let under = (can_copy && last == Some(n)).then(|| talk::copy(s, look, own));
        let prose = col().w_full().child(prose).children(media);
        let words = talk::held(look, prose.key(key), own, true);
        let parts = tool_steps(s, look, session, &with, took).into_iter().chain(handed_off).chain([words]).chain(under);
        // The steps are here before the words: the row keeps its name when they come.
        let id = with.first().map_or(message.id.as_str(), |first| ui::chat::timeline::tool_id(first));
        content = content.child(said(s, look, member, message.timestamp, copy, parts.collect()).key(format!("crew-said-{id}")));
    }
    let now_in = folded.and_then(|_| runs.values().next_back()).map(|run| run.group.name.as_str());
    let mut later = Vec::new();
    if now_in.is_some() {
        handed.skip(None);
    } else {
        let mut steps: Vec<&Object> = tools[next_tool..].iter().collect();
        // What they did since the answer goes under it.
        let since = item.as_ref().map_or(steps.len(), |i| steps.partition_point(|tool| tool_at(tool) <= i.at));
        later = steps.split_off(since);
        if let Some(first) = steps.first() {
            content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &steps));
            theirs = true;
        }
        content = content.children(handed.next(None));
    }
    content = content.children(handed.rest());
    if item.is_some() {
        asks.push_str(if theirs { " under their words" } else { " under their name" });
        over = (shown.len(), tools.len() - later.len());
    }
    // The waiting card is the last row there is, and the one with an answer on its way until the
    // teammate goes on.
    let waiting = later.is_empty() && item.as_ref().is_some_and(|i| i.asked.is_some());
    content = content.children(item.map(|i| asked(s, t, member, phone, i, theirs)));
    if let Some(first) = later.first() {
        content = content.children(marks.before(tool_at(first), None)).child(steps_alone(s, look, member, session, &later));
        theirs = true;
    }
    if now_in.is_none() {
        content = content.children(told.last());
    }
    let question = s.session.chat.acp.pending_questions.values().any(|q| q.session_id == session) || s.crew_question(session).is_some();
    // Nothing is being worked on while the card or a question waits for the user.
    if busy && !waiting && !question {
        content = content.child(working(s, look, member, session, now_in, theirs));
    }
    if messages.is_empty() && !busy && !waiting && !question {
        let id = session.to_owned();
        let ideas = talk::ideas(look, [member], |idea, _| {
            let id = id.clone();
            move |s: &mut State, tx: &mut rune::Tx| {
                let typed = s.draft_mut(&crate::composer::Host::Chat(id.clone())).edit.text.trim();
                // What somebody typed themselves stays.
                if typed.is_empty() || model::crew_intro::is_idea(typed) {
                    s.seed_composer(&id, idea.words, tx);
                }
            }
        });
        let hello = super::intro::empty_chat(s, t, member, phone).items_center();
        let face = super::member_view::avatar(s, member, 48.0, ui::crew_face::Motion::Still);
        return talk::nothing_yet("crew-chat-nothing-yet", face, [hello].into_iter().chain(ideas));
    }
    // Nothing that holds a card grows or fades: it and the rows by it take their places at once.
    // It stays so while the card waits: it is pressed where it is drawn.
    let swapped = ui::workspace::swapped("crew-chat-asks", format!("{session} {asks} {over:?}"));
    let content = if swapped || s.chat_card_waits(session) { content.instant_changes() } else { content };
    let id = session.to_owned();
    let list = super::card_places::scrolls(col(), session)
        .key(ui::chat::scroll_key(session))
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .px(if phone { 16.0 } else { 24.0 })
        .scroll(rune::ScrollSpec { stick_bottom: true })
        // What is read stays put when something above it grows or arrives.
        .scroll_anchor()
        .on_at_bottom_if(move |s: &mut State, at_end| s.session.chat.reader.set_at_end(&id, at_end))
        .child(super::question::after(s, t, member, session, phone, content))
        .thin_bar(t);
    // The waiting card, or a question, is the last thing here: scrolled up from it, the way back shows.
    let jump = ((waiting || s.crew_question(session).is_some()) && s.session.chat.reader.is_away(session))
        .then(|| ui::chat::latest::scroll_to_latest::<State>(t, session, 1));
    el().key(format!("chat-transcript-{session}")).w_full().grow(1.0).min_h(0.0).child(list).children(jump)
}

/// Something the member did and said: face, name, time, then `parts`.
fn said(s: &State, look: Look, member: &CrewMemberView, at: f64, copy: Option<El>, parts: Vec<El>) -> El {
    let face = super::member_view::avatar(s, member, FACE, ui::crew_face::Motion::Still);
    talk::said(look, face, NameLine { name: member.name.clone(), time: clock(at), so_far: None, after: None, copy }, parts)
}

/// Steps that no words came after yet.
fn steps_alone(s: &State, look: Look, member: &CrewMemberView, session: &str, steps: &[&Object]) -> El {
    let (id, at) = steps.first().map_or(("none", 0.0), |first| (ui::chat::timeline::tool_id(first), tool_at(first)));
    let parts = tool_steps(s, look, session, steps, None).into_iter().collect();
    said(s, look, member, at, None, parts).key(format!("crew-said-{id}"))
}

/// An approval's row, the same one before and after the answer. It is never a part of a message or
/// of the steps: a card that went from one to the other was on screen twice while the first left. A
/// card with nothing of the member's above it has their face over it.
fn asked(
    s: &State,
    t: &'static Tokens,
    member: &CrewMemberView,
    phone: bool,
    item: super::approval_card::ChatItem,
    theirs: bool,
) -> El {
    let row = match item.asked.filter(|_| !theirs) {
        Some(at) => said(s, Look { t, phone }, member, at, None, vec![item.el]),
        None => col().w_full().pl(44.0).child(item.el),
    };
    row.key(format!("crew-approval-place-{}", item.id))
}

/// A tool call's host timestamp.
fn tool_at(tool: &Object) -> f64 {
    tool.get("timestamp").and_then(serde_json::Value::as_f64).unwrap_or(0.0)
}

fn clock(ms: f64) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::DateTime::from_timestamp_millis(ms as i64)
            .map(|date| {
                date.with_timezone(&chrono::Local)
                    .format("%H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
        format!("{:02}:{:02}", date.get_hours(), date.get_minutes())
    }
}

/// "Hired today", or "Hired 17 Dec" on a later day. `at` is host time in ms.
pub(crate) fn hired_words(at: f64) -> String {
    let at = at as i64;
    if super::local_time::days_from(at, crate::ids::now_ms() as i64) == 0 {
        "Hired today".to_owned()
    } else {
        format!("Hired {}", super::local_time::day_date(at))
    }
}

/// A work row that stands in for a message nobody typed. `whole` breaks its words over lines.
pub(super) fn marker_row(look: Look, glyph: &'static rune::Icon, words: String, whole: bool) -> El {
    let c = &look.t.colors;
    let words = text(words).font(look.small(400.0)).color(c.muted_foreground).shrink().min_w(0.0);
    let words = if whole { words.wrap_anywhere() } else { words.single_line().truncate() };
    row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(words)
}

/// The start of a turn the host began, such as a routine's run or a hand-off: a work row in place
/// of the message it posted. Detailed shows what it asked under it. An idea shows that in either
/// reading, unless its title says it all: the person started it, perhaps in their own words.
fn post_marker(s: &State, t: &'static Tokens, post: &Post<'_>, id: &str, time: &str, phone: bool) -> El {
    let look = Look { t, phone };
    let slug = match post.kind {
        Kind::Routine => "routine",
        Kind::Group => "group",
        Kind::HandOff => "hand-off",
        Kind::Idea => "idea",
        Kind::Notice => "notice",
        Kind::SubAgents => "sub-agent",
    };
    let idea = post.kind == Kind::Idea;
    let words = match post.kind {
        Kind::Routine => format!("Started by the routine “{}” · {time}", post.name),
        // The detailed view names the kind of turn too (mockup 13).
        kind => {
            let lead = kind.word().filter(|_| s.crew.detailed || idea).map(|word| format!("{word} · ")).unwrap_or_default();
            format!("{lead}{} · {time}", post.name)
        }
    };
    let out = col()
        .key(format!("crew-{slug}-marker-{id}"))
        .w_full()
        .gap(4.0)
        .child(marker_row(look, ui::chat::crew_post::glyph(post), words, idea));
    let body = format!("crew-{slug}-marker-body-{id}");
    if post.kind == Kind::Routine {
        return out.children(s.crew.detailed.then(|| instructions(s, look, post, id, &body)).flatten());
    }
    let shows = if idea { post.body != post.name } else { s.crew.detailed };
    out.children((shows && !post.body.is_empty()).then(|| post_body(t, body, post.body, phone)))
}

/// What a routine asks for and what came in, each behind a press. What the host adds for the
/// teammate stays in the chat's record: a person has no use for it.
fn instructions(s: &State, look: Look, post: &Post<'_>, id: &str, body: &str) -> Option<El> {
    let (task, arrived) = post.task();
    let open = |key: &str| s.session.chat.reader.is_tool_open(key);
    let press = |key: String, words: String, open: bool| {
        Button::new(words)
            .variant(ButtonVariant::Ghost)
            .size(if look.phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(look.t)
            .key(format!("{key}-open"))
            .expanded(open)
            .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&key))
    };
    let (came, came_open) = (format!("crew-routine-came-{id}"), open(&format!("crew-routine-came-{id}")));
    let shown = open(body);
    let mut ways = Vec::new();
    let mut under = Vec::new();
    if !task.is_empty() {
        let words = if shown { "Hide the instructions" } else { "Show the instructions" };
        ways.push(press(body.to_owned(), words.to_owned(), shown));
        under.extend(shown.then(|| post_body(look.t, body.to_owned(), task, look.phone)));
    }
    if let Some(arrived) = arrived.filter(|arrived| arrived.count > 0) {
        if arrived.titles.is_empty() {
            ways.push(text(arrived.words()).font(look.small(400.0)).color(look.t.colors.muted_foreground));
        } else {
            ways.push(press(came.clone(), arrived.words(), came_open));
            under.extend(came_open.then(|| post_body(look.t, came, &arrived.titles.join("\n"), look.phone)));
        }
    }
    (!ways.is_empty()).then(|| {
        let ways = row().w_full().pl(12.0).gap(4.0).items_center().flex_wrap().children(ways);
        col().w_full().gap(4.0).child(ways).children(under)
    })
}

/// The words under a work row that stands for a post.
pub(super) fn post_body(t: &'static Tokens, key: String, words: &str, phone: bool) -> El {
    text(words.to_owned()).key(key).font(Look { t, phone }.body(400.0)).color(t.colors.foreground).wrap_anywhere().pl(20.0)
}

/// What the member does now, under the last message. `group` is where, when that is not this chat's
/// own work: then the group says what. Under their own words the row needs no face.
fn working(s: &State, look: Look, member: &CrewMemberView, session: &str, group: Option<&str>, theirs: bool) -> El {
    let now = doing::in_chat(s, session, None);
    let now = match group {
        Some(name) => Doing { what: format!("working in {name}"), since: now.and_then(|now| now.since) },
        None => now.unwrap_or_else(|| Doing::working(None)),
    };
    let line = doing::line(look, format!("crew-working-{session}"), &member.name, &now);
    let face = (!theirs).then(|| super::member_view::avatar(s, member, FACE, ui::crew_face::Motion::Ambient));
    row().w_full().gap(12.0).items_center().pl(if theirs { FACE + 12.0 } else { 0.0 }).children(face).child(line)
}

/// What the member did, folded in Simple: "What I did · 2 steps · 1 min". `took` is the time from
/// the first step to the words that came after them.
fn tool_steps(s: &State, look: Look, session: &str, tools: &[&Object], took: Option<i64>) -> Option<El> {
    let c = &look.t.colors;
    let first = tools.first()?;
    let key = format!("crew-steps-{session}-{}", ui::chat::timeline::tool_id(first));
    let open = s.crew.detailed || s.session.chat.reader.is_tool_open(&key);
    let count = if tools.len() == 1 { "1 step".to_owned() } else { format!("{} steps", tools.len()) };
    let time = took.filter(|ms| *ms >= 1000).map(|ms| format!(" · {}", model::crew_room_words::duration(ms)));
    let fold = (!s.crew.detailed).then(|| {
        row()
            .key(key.clone())
            .role("button")
            .label(format!("What I did, {count}"))
            .expanded(open)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .min_h(if look.phone { 44.0 } else { 28.0 })
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .hover(c.row_hover)
            .child(icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 14.0).color(c.muted_foreground))
            .child(text(format!("What I did · {count}{}", time.unwrap_or_default())).font(look.body(400.0)).color(c.muted_foreground))
            .on_press({
                let key = key.clone();
                move |s: &mut State| s.session.chat.reader.toggle_tool(&key)
            })
    });
    // Every call is watched, open or not, so one that settles while folded still has a time.
    let now = ui::chat::subagents::now_ms();
    let rows: Vec<El> = tools.iter().map(|tool| step(s, look, session, tool, now)).collect();
    Some(col().key(format!("crew-work-{key}")).w_full().items_start().children(fold).children(open.then_some(rows).into_iter().flatten()))
}

/// One step. It is timed as the Code transcript times it: from its host timestamp to the frame that
/// saw it settle. A call loaded already settled has no time to show.
fn step(s: &State, look: Look, session: &str, tool: &Object, now: f64) -> El {
    let id = ui::chat::timeline::tool_id(tool);
    let status = tool.get("status").and_then(serde_json::Value::as_str);
    let settled = matches!(status, Some("completed" | "failed"));
    let seen = s.session.chat.reader.tool_settled_at(&format!("{session}/crew-step-{id}"), settled, now);
    let went = match status {
        Some("failed") => Went::Failed,
        _ if !settled => Went::Working,
        _ => Went::Done(seen.map(|at| (at - tool_at(tool)) as i64)),
    };
    let glyph = ui::chat::tool_call::glyph(tool);
    talk::step_row(look, Step { key: format!("crew-step-{session}-{id}"), glyph, title: doing::step_title(tool), went })
}
