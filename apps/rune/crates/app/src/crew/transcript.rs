//! Crew's reading view. Tool detail is opt-in; pending questions and approvals remain in
//! the shared chat dock. Never expose raw transport errors as conversation text.
use crate::State;
use model::acp::types::Role;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

pub fn view(
    s: &State,
    t: &'static Tokens,
    member: &model::crew::CrewMemberView,
    session: &str,
    phone: bool,
) -> El {
    let hooks = crate::chat_view::hooks(s, Some(session));
    let mut content = col().w_full().max_w(680.0).gap(20.0).py(28.0);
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
    for message in messages {
        if !model::crew::simple_message(&message.role) {
            continue;
        }
        let mut steps = Vec::new();
        while let Some(tool) = tools.get(next_tool) {
            if tool
                .get("timestamp")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
                > message.timestamp
            {
                break;
            }
            steps.push(tool);
            next_tool += 1;
        }
        content = content.children(tool_steps(s, t, session, &steps));
        let words = message
            .blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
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
        if let Some(copy) = hooks.on_copy.clone() {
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
        if message.role == Role::User {
            content = content.child(
                row().w_full().justify_end().child(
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
            let time = crate::crew::transcript::clock(message.timestamp);
            let header = row()
                .items_center()
                .gap(6.0)
                .child(
                    text(member.name.clone())
                        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 20.0))
                        .color(t.colors.foreground),
                )
                .child(
                    text(time)
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground),
                );
            content = content.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_start()
                    .child(super::member_view::avatar(
                        s,
                        member,
                        32.0,
                        ui::crew_face::Motion::Still,
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(header)
                            .child(prose),
                    ),
            );
        }
    }
    content = content.children(tool_steps(
        s,
        t,
        session,
        &tools[next_tool..].iter().collect::<Vec<_>>(),
    ));
    if messages.is_empty() {
        content = content.child(
            text(format!("Message {} to get started.", member.name))
                .font(sans(16.0, 400.0, 24.0))
                .color(t.colors.muted_foreground),
        );
    }
    col()
        .key(format!("chat-rows-{session}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .px(if phone { 16.0 } else { 24.0 })
        .scroll(rune::ScrollSpec { stick_bottom: true })
        .child(content)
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

fn tool_steps(
    s: &State,
    t: &'static Tokens,
    session: &str,
    tools: &[&model::acp::types::Object],
) -> Option<El> {
    if tools.is_empty() {
        return None;
    }
    let key = format!(
        "crew-steps-{session}-{}",
        tools[0]
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("step")
    );
    let open = s.crew.detailed || s.session.chat.reader.is_tool_open(&key);
    let mut list = col().w_full().pl(44.0).gap(4.0);
    if !s.crew.detailed {
        list = list.child(
            ui::Button::new(format!(
                "{} What I did · {} steps",
                if open { "⌄" } else { "›" },
                tools.len()
            ))
            .variant(ui::ButtonVariant::Ghost)
            .build(t)
            .min_h(44.0)
            .key(key.clone())
            .on_press(move |s: &mut State| s.session.chat.reader.toggle_tool(&key)),
        );
    }
    if open {
        for tool in tools {
            let title = tool
                .get("title")
                .or_else(|| tool.get("name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Tool call");
            let elapsed = tool
                .get("durationMs")
                .and_then(serde_json::Value::as_f64)
                .map(|ms| format!("{:.1}s", ms / 1000.0))
                .unwrap_or_else(|| {
                    tool.get("status")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("Working")
                        .to_owned()
                });
            list = list.child(
                row()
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
                    .child(
                        text(elapsed)
                            .font(sans(12.0, 400.0, 20.0))
                            .color(t.colors.muted_foreground),
                    ),
            );
        }
    }
    Some(list)
}
