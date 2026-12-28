//! Crew's reading view. Tool detail is opt-in; a pending approval sits where it was asked
//! (mockup 14), and a question is the last row. Never expose raw transport errors as conversation text.
use super::group_runs;
use crate::State;
use model::acp::types::Role;
use model::crew_posts::{self, Kind, Post};
use rune::{El, col, el, icon, row, text};
use std::collections::BTreeMap;
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::type_::sans;

pub fn view(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    session: &str,
    phone: bool,
) -> El {
    let hooks = crate::chat_view::hooks(s, Some(session));
    // A growth stack, as the Code transcript is: each row's place follows the drawn height of the
    // rows above. In a plain column a streamed line draws at once while the rows below still
    // glide to their new place, so they cover it.
    let mut content = col()
        .w_full()
        .max_w(680.0)
        .gap(20.0)
        .py(28.0)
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
    let mut hired = false;
    let shown: Vec<_> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let mut item = super::approval_card::chat_item(s, t, session, phone);
    let waiting = item.as_ref().is_some_and(|i| i.asked.is_some());
    let mut asks = item.as_ref().map_or_else(String::new, |i| i.shape.clone());
    // Whether the last row drawn is the member's own, so that a card under it needs no face.
    let mut theirs = false;
    // What was said in a group is in the group: here one line opens it. Detailed shows all of it.
    let runs = if s.crew.detailed { BTreeMap::new() } else { group_runs::runs(&handed, &shown) };
    // The last message of the run that is left out.
    let mut folded: Option<usize> = None;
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
        if !after_run {
            content = content.children(tool_steps(s, t, session, &steps));
        }
        content = content.children(item.take_if(|i| i.at < message.timestamp).map(|i| asked(s, t, member, phone, i, true)));
        theirs = message.role != Role::User && folded.is_none();
        content = content.children(match message.role {
            Role::User if after_run => {
                handed.skip(crew_posts::turn_id(&message.id));
                None
            }
            Role::User => handed.next(crew_posts::turn_id(&message.id)),
            _ => handed.before(message.timestamp),
        });
        if let Some(run) = runs.get(&n) {
            folded = Some(run.last);
            content = content.child(group_runs::line(&handed, &message.id, run));
        }
        if folded.is_some() {
            continue;
        }
        let mut words = group_runs::words(message);
        if message.role == Role::User
            && let Some(update) = model::acp::subagent_update::parse(&message.blocks)
        {
            let name = ui::chat::subagent_update::label(update.items.len());
            let body = ui::chat::subagent_update::plain(&update.items);
            let post = Post { kind: Kind::SubAgents, name: &name, body: &body };
            content = content.child(post_marker(s, t, &post, &message.id, &clock(message.timestamp), phone));
            continue;
        }
        if message.role == Role::User
            && let Some(post) = crew_posts::read(&message.id, &words).or_else(|| crew_posts::notice(&message.id, &words))
        {
            let time = clock(message.timestamp);
            let Some(marker) = handed.marker(&post, &message.id, &time) else {
                content = content.child(post_marker(s, t, &post, &message.id, &time, phone));
                continue;
            };
            content = content.child(marker);
            // What a person wrote in a group is their message here too.
            if post.kind != Kind::Group || post.hand_off(|_| true).is_some() || post.body.is_empty() {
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
                let marker = marker_row(t, &i::USER_PLUS, words, false, phone);
                content = content.child(marker.key(format!("crew-hired-marker-{}", message.id)));
            }
            continue;
        }
        let prose = ui::markdown::prose(
            t,
            &format!("md-{}", message.id),
            &words,
            message.streaming,
            &hooks.for_message(&message.id),
        );
        let items = model::chat_media::attachments(&message.blocks);
        let media = ui::chat::attachments::media_blocks(
            t,
            &format!("media-{}", message.id),
            &items,
            Some(&hooks.images),
            hooks.chat_media.as_ref().map(|m| &m.open),
            hooks.chat_media.as_ref().and_then(|m| m.clips.as_ref()),
        );
        let mut prose = col().w_full().child(prose).children(media);
        // Simple reads like a conversation; Copy rows are a Detailed tool.
        if let Some(copy) = hooks.on_copy.clone().filter(|_| s.crew.detailed) {
            let copied = words.clone();
            let key = format!("copy:message:{session}:{}", message.id);
            prose = prose.child(
                ui::Button::new("Copy")
                    .variant(ui::ButtonVariant::Ghost)
                    .build(t)
                    .min_h(if phone { 44.0 } else { 28.0 })
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        copy(s, &key, copied.clone(), tx)
                    }),
            );
        }
        let key = format!("crew-message-{}", message.id);
        if message.role == Role::User {
            content = content.child(
                row().key(key).w_full().justify_end().child(
                    col()
                        .max_w(if phone { 300.0 } else { 540.0 })
                        .px(14.0)
                        .py(10.0)
                        .radius(18.0)
                        .fill(t.colors.muted)
                        .child(prose),
                ),
            );
        } else {
            content = content.child(said(s, t, member, message.timestamp, phone, prose).key(key));
        }
    }
    let now_in = folded.and_then(|_| runs.values().next_back()).map(|run| run.group.name.as_str());
    if now_in.is_some() {
        handed.skip(None);
    } else {
        let steps = tool_steps(s, t, session, &tools[next_tool..].iter().collect::<Vec<_>>());
        theirs |= steps.is_some();
        content = content.children(steps).children(handed.next(None));
    }
    content = content.children(handed.rest());
    if item.is_some() {
        asks.push_str(if theirs { " under their words" } else { " under their name" });
    }
    // The waiting card is the last row there is.
    content = content.children(item.map(|i| asked(s, t, member, phone, i, theirs)));
    let busy = s.session
        .chat
        .acp
        .sessions
        .get(session)
        .is_some_and(model::acp::types::Session::turn_busy);
    let question = s.session.chat.acp.pending_questions.values().any(|q| q.session_id == session) || s.crew_question(session).is_some();
    // Nothing is being worked on while the card or a question waits for the user.
    if busy && !waiting && !question {
        content = content.child(working(s, t, member, session, now_in, phone));
    }
    if messages.is_empty() && !busy && !waiting {
        content = content.child(super::intro::empty_chat(s, t, member, phone));
    }
    // Nothing that holds a card grows or fades: it and the rows by it take their places at once.
    let content = if ui::workspace::swapped("crew-chat-asks", format!("{session} {asks}")) { content.instant_changes() } else { content };
    let id = session.to_owned();
    let list = col()
        .key(ui::chat::scroll_key(session))
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .px(if phone { 16.0 } else { 24.0 })
        .scroll(rune::ScrollSpec { stick_bottom: true })
        .on_at_bottom_if(move |s: &mut State, at_end| s.session.chat.reader.set_at_end(&id, at_end))
        .child(super::question::after(s, t, member, session, phone, content))
        .thin_bar(t);
    // The waiting card, or a question, is the last thing here: scrolled up from it, the way back shows.
    let jump = ((waiting || s.crew_question(session).is_some()) && s.session.chat.reader.is_away(session))
        .then(|| ui::chat::latest::scroll_to_latest::<State>(t, session, 1));
    el().key(format!("chat-transcript-{session}")).w_full().grow(1.0).min_h(0.0).child(list).children(jump)
}

/// Something the member said: face, name, time, then `body`.
fn said(s: &State, t: &'static Tokens, member: &model::crew::CrewMemberView, at: f64, phone: bool, body: El) -> El {
    let size = if phone { 15.0 } else { 12.0 };
    let header = row()
        .items_center()
        .gap(6.0)
        .child(text(member.name.clone()).font(sans(size, 500.0, 20.0)).color(t.colors.foreground))
        .child(text(clock(at)).font(sans(size, 400.0, 20.0)).color(t.colors.muted_foreground));
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(super::member_view::avatar(s, member, 32.0, ui::crew_face::Motion::Still))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(header).child(body))
}

/// An approval's row, the same one before and after the answer. It is never a part of a message or
/// of the steps: a card that went from one to the other was on screen twice while the first left. A
/// card with nothing of the member's above it has their face over it.
fn asked(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    phone: bool,
    item: super::approval_card::ChatItem,
    theirs: bool,
) -> El {
    let row = match item.asked.filter(|_| !theirs) {
        Some(at) => said(s, t, member, at, phone, item.el),
        None => col().w_full().pl(44.0).child(item.el),
    };
    row.key(format!("crew-approval-place-{}", item.id))
}

/// A tool call's host timestamp.
fn tool_at(tool: &model::acp::types::Object) -> f64 {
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
fn marker_row(t: &Tokens, glyph: &'static rune::Icon, words: String, whole: bool, phone: bool) -> El {
    let words = text(words)
        .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0))
        .color(t.colors.muted_foreground)
        .shrink()
        .min_w(0.0);
    let words = if whole { words.wrap_anywhere() } else { words.single_line().truncate() };
    row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(words)
}

/// The start of a turn the host began, such as a routine's run or a hand-off: a work row in place
/// of the message it posted. Detailed shows what it asked under it. An idea shows that in either
/// reading, unless its title says it all: the person started it, perhaps in their own words.
fn post_marker(s: &State, t: &'static Tokens, post: &Post<'_>, id: &str, time: &str, phone: bool) -> El {
    let slug = match post.kind {
        Kind::Routine => "routine",
        Kind::Group => "group",
        Kind::HandOff => "hand-off",
        Kind::Idea => "idea",
        Kind::Notice => "notice",
        Kind::SubAgents => "sub-agent",
    };
    let idea = post.kind == Kind::Idea;
    // The detailed view names the kind of turn too (mockup 13).
    let lead = post.kind.word().filter(|_| s.crew.detailed || idea).map(|word| format!("{word} · ")).unwrap_or_default();
    let words = format!("{lead}{} · {time}", post.name);
    let mut out = col()
        .key(format!("crew-{slug}-marker-{id}"))
        .w_full()
        .gap(4.0)
        .child(marker_row(t, ui::chat::crew_post::glyph(post), words, idea, phone));
    let body = if idea { post.body != post.name } else { s.crew.detailed };
    if body && !post.body.is_empty() {
        out = out.child(post_body(t, format!("crew-{slug}-marker-body-{id}"), post.body, phone));
    }
    out
}

/// The words under a work row that stands for a post.
pub(super) fn post_body(t: &Tokens, key: String, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .key(key)
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
        .color(t.colors.foreground)
        .wrap_anywhere()
        .pl(20.0)
}

/// The design's typing row: who is working, under the last message, and in which group when that is
/// not this chat's own work.
fn working(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    session: &str,
    group: Option<&str>,
    phone: bool,
) -> El {
    let place = group.map(|name| format!(" in {name}")).unwrap_or_default();
    let words = format!("{} is working{place}…", member.name);
    row()
        .key(format!("crew-working-{session}"))
        .role("status")
        .label(words.clone())
        .w_full()
        .gap(12.0)
        .items_center()
        .child(super::member_view::avatar(
            s,
            member,
            32.0,
            ui::crew_face::Motion::Ambient,
        ))
        .child(
            ui::Spinner::new()
                .size(14.0)
                .decorative()
                .build(t.colors.muted_foreground, false),
        )
        .child(
            text(words)
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        )
}

fn steps_count(steps: usize) -> String {
    format!("{steps} {}", if steps == 1 { "step" } else { "steps" })
}

fn tool_steps(
    s: &State,
    t: &'static Tokens,
    session: &str,
    tools: &[&model::acp::types::Object],
) -> Option<El> {
    let first = tools.first()?;
    let key = format!(
        "crew-steps-{session}-{}",
        ui::chat::timeline::tool_id(first)
    );
    let open = s.crew.detailed || s.session.chat.reader.is_tool_open(&key);
    let count = steps_count(tools.len());
    let mut list = col().key(format!("crew-work-{key}")).w_full().pl(44.0).gap(4.0);
    if !s.crew.detailed {
        list = list.child(
            row()
                .key(key.clone())
                .role("button")
                .label(format!("What I did, {count}"))
                .expanded(open)
                .focusable(true)
                .min_h(32.0)
                .gap(6.0)
                .items_center()
                .radius(6.0)
                .hover(t.colors.row_hover)
                .child(
                    icon(
                        if open {
                            &i::CHEVRON_DOWN
                        } else {
                            &i::CHEVRON_RIGHT
                        },
                        14.0,
                    )
                    .color(t.colors.muted_foreground),
                )
                .child(
                    text(format!("What I did · {count}"))
                        .font(sans(13.0, 400.0, 18.0))
                        .color(t.colors.muted_foreground),
                )
                .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&key)),
        );
    }
    // Every call is watched, open or not, so one that settles while folded still has a time.
    let now = ui::chat::subagents::now_ms();
    let times: Vec<_> = tools
        .iter()
        .map(|tool| step_time(s, session, tool, now))
        .collect();
    if open {
        for (tool, time) in tools.iter().zip(times) {
            let id = ui::chat::timeline::tool_id(tool);
            let title = tool
                .get("title")
                .or_else(|| tool.get("name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Tool call");
            list = list.child(
                row()
                    .key(format!("crew-step-{session}-{id}"))
                    .w_full()
                    .items_center()
                    .gap(12.0)
                    .py(4.0)
                    .child(
                        text(title.to_owned())
                            .font(sans(15.0, 400.0, 20.0))
                            .color(t.colors.foreground)
                            .grow(1.0)
                            .wrap(),
                    )
                    .children(time.map(|time| {
                        text(time)
                            .key(format!("crew-step-time-{session}-{id}"))
                            .font(sans(12.0, 400.0, 20.0))
                            .color(t.colors.muted_foreground)
                    })),
            );
        }
    }
    Some(list)
}

/// How long a call took, timed as the Code transcript times it: from its host timestamp
/// to the frame that saw it settle. A call loaded already settled has no time to show.
fn step_time(
    s: &State,
    session: &str,
    tool: &model::acp::types::Object,
    now: f64,
) -> Option<String> {
    let settled = matches!(
        tool.get("status").and_then(serde_json::Value::as_str),
        Some("completed" | "failed")
    );
    let key = format!("{session}/crew-step-{}", ui::chat::timeline::tool_id(tool));
    let seen = s.session.chat.reader.tool_settled_at(&key, settled, now);
    if !settled {
        return Some("Working".to_owned());
    }
    let settled = seen?;
    let started = tool.get("timestamp").and_then(serde_json::Value::as_f64)?;
    Some(ui::chat::tool_call::format_duration(settled - started))
}
