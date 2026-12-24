//! Crew's reading view. Tool detail is opt-in; a pending approval sits where it was asked
//! (mockup 14), and questions stay in the shared chat dock. Never expose raw transport errors as conversation text.
use crate::State;
use model::acp::types::Role;
use model::crew_posts::{self, Kind, Post};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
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
    let mut hired = false;
    let shown: Vec<_> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let mut item = super::approval_card::chat_item(s, t, session, phone);
    let waiting = item.as_ref().is_some_and(|i| i.asked.is_some());
    for (n, message) in shown.iter().enumerate() {
        let mut steps = Vec::new();
        while let Some(tool) = tools.get(next_tool) {
            if tool_at(tool) > message.timestamp {
                break;
            }
            steps.push(tool);
            next_tool += 1;
        }
        let due = item.take_if(|i| i.at < message.timestamp);
        content = content.children(with_item(s, t, member, phone, tool_steps(s, t, session, &steps), due));
        if let Some(marker) = idea_marker(t, message, phone) {
            content = content.child(marker);
            continue;
        }
        let words = message
            .blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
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
            content = content.child(post_marker(s, t, &post, &message.id, &clock(message.timestamp), phone));
            continue;
        }
        if message.role == Role::User
            && message.blocks.iter().all(|b| b.get("text").is_some())
            && model::crew_intro::hired_marker(&words).is_some()
        {
            // A Retry puts the marker on record again, but they were hired once.
            if !std::mem::replace(&mut hired, true) {
                let words = hired_words(message.timestamp);
                let marker = marker_row(t, &i::USER_PLUS, words, phone);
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
            // An approval that comes next is part of this message (mockup 14).
            let next = shown.get(n + 1).map(|m| m.timestamp);
            let steps_follow = tools.get(next_tool).is_some_and(|tool| next.is_none_or(|at| tool_at(tool) <= at));
            let due = item.take_if(|i| !steps_follow && next.is_none_or(|at| i.at < at));
            let prose = prose.children(due.map(|i| col().w_full().pt(6.0).child(i.el)));
            content = content.child(said(s, t, member, message.timestamp, phone, prose).key(key));
        }
    }
    let steps = tool_steps(s, t, session, &tools[next_tool..].iter().collect::<Vec<_>>());
    content = content.children(with_item(s, t, member, phone, steps, item));
    let busy = s.session
        .chat
        .acp
        .sessions
        .get(session)
        .is_some_and(model::acp::types::Session::turn_busy);
    let asked = s.session.chat.acp.pending_questions.values().any(|q| q.session_id == session);
    // Nothing is being worked on while the card or a question waits for the user.
    if busy && !waiting && !asked {
        content = content.child(working(s, t, member, session, phone));
    }
    if messages.is_empty() && !busy && !waiting {
        content = content.child(super::intro::empty_chat(s, t, member, phone));
    }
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
        .child(content);
    // The waiting card is the last thing here: scrolled up from it, the way back shows.
    let jump = (waiting && s.session.chat.reader.is_away(session))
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

/// The steps before a message, with an approval that belongs after them. An approval with
/// nothing above it to belong to gets its own message header.
fn with_item(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    phone: bool,
    steps: Option<El>,
    item: Option<super::approval_card::ChatItem>,
) -> Option<El> {
    let Some(item) = item else { return steps };
    Some(match (steps, item.asked) {
        (Some(steps), _) => steps.child(col().w_full().pt(6.0).child(item.el)),
        (None, Some(asked)) => said(s, t, member, asked, phone, item.el).key("crew-chat-item"),
        (None, None) => col().key("crew-chat-item").w_full().pl(44.0).child(item.el),
    })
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

/// An idea the person started: a work row with its title in place of the message the host
/// posted, and what the member was sent under it in either reading. That text can be the
/// person's own by then, and it is plain text as on Today.
fn idea_marker(t: &Tokens, message: &model::acp::types::ChatMessage, phone: bool) -> Option<El> {
    if message.role != Role::User {
        return None;
    }
    let words = message.blocks.first()?.get("text").and_then(serde_json::Value::as_str)?;
    let (title, body) = model::crew_initiative::chat_marker(&message.id, words)?;
    let id = &message.id;
    let head = text(format!("Idea · {title} · {}", clock(message.timestamp)))
        .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0))
        .color(t.colors.muted_foreground)
        .wrap()
        .shrink()
        .min_w(0.0);
    let line = row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(&i::LIGHTBULB, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(head);
    let body = (!body.is_empty() && body != title).then(|| {
        text(body.to_owned())
            .key(format!("crew-idea-marker-body-{id}"))
            .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
            .color(t.colors.foreground)
            .wrap()
            .pl(20.0)
    });
    Some(col().key(format!("crew-idea-marker-{id}")).w_full().gap(4.0).child(line).children(body))
}

/// A work row that stands in for a message nobody typed.
fn marker_row(t: &Tokens, glyph: &'static rune::Icon, words: String, phone: bool) -> El {
    row()
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(
            text(words)
                .font(sans(if phone { 13.0 } else { 12.0 }, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

/// The start of a turn the host began, such as a routine's run or a hand-off: a work row in place
/// of the message it posted. Detailed shows what it asked under it.
fn post_marker(s: &State, t: &'static Tokens, post: &Post<'_>, id: &str, time: &str, phone: bool) -> El {
    let slug = match post.kind {
        Kind::Routine => "routine",
        Kind::Group => "group",
        Kind::HandOff => "hand-off",
        Kind::Notice => "notice",
        Kind::SubAgents => "sub-agent",
    };
    // The detailed view names the kind of turn too (mockup 13).
    let lead = post.kind.word().filter(|_| s.crew.detailed).map(|word| format!("{word} · ")).unwrap_or_default();
    let words = format!("{lead}{} · {time}", post.name);
    let mut out = col()
        .key(format!("crew-{slug}-marker-{id}"))
        .w_full()
        .gap(4.0)
        .child(marker_row(t, ui::chat::crew_post::glyph(post.kind), words, phone));
    if s.crew.detailed && !post.body.is_empty() {
        out = out.child(
            text(post.body.to_owned())
                .key(format!("crew-{slug}-marker-body-{id}"))
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.foreground)
                .wrap()
                .pl(20.0),
        );
    }
    out
}

/// The design's typing row: who is working, under the last message.
fn working(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    session: &str,
    phone: bool,
) -> El {
    let words = format!("{} is working…", member.name);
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
