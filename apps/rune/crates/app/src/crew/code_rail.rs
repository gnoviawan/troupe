//! Code's Crew section reuses the authoritative watch, member rows and open attempt.
use crate::State;
use model::crew::{MemberChat, WorkspaceMode};
use rune::{El, col, icon, row, text};
use theme::{Tokens, icons as i};
use ui::type_::sans;

impl State {
    pub fn toggle_code_crew(&mut self) {
        // The Crew watch can arrive before this device's place. Never replace that
        // unseen record with defaults for a collapse-only interaction.
        if !self.crew_ui.place_loaded || self.crew_ui.collapse_pending {
            return;
        }
        let previous = self.crew.code_rail_collapsed;
        self.crew.code_rail_collapsed = !previous;
        log::info!(
            "[crew] Code section collapsed={}",
            self.crew.code_rail_collapsed
        );
        self.crew_ui.collapse_pending = true;
        self.write(
            model::crew::KEY,
            serde_json::to_value(self.crew.record()).expect("crew record"),
            crate::sync::Pending::Crew(super::members::Call::Collapse(previous)),
        );
    }

    /// Use the same host home-chat request as Crew, then the normal Code rail tab path.
    pub fn open_code_crew_member(&mut self, id: &str) {
        if self.crew.mode != WorkspaceMode::Code
            || !self.crew.code_rail_visible()
            || !self.crew.members.iter().any(|m| m.id == id)
        {
            return;
        }
        self.request_crew_member_chat(id);
        self.crew_ui.code_open = Some((id.into(), self.crew.open_attempt));
    }
}

/// Member rows the Code rail shows before its Crew band scrolls.
const MAX_ROWS: f32 = 5.0;

/// The phone drawer and desktop rail share the same controls and states.
pub fn section(s: &State, t: &'static Tokens, narrow: bool, phone: bool) -> Option<El> {
    if !s.crew.code_rail_visible() {
        return None;
    }
    let collapsed = s.crew.code_rail_collapsed;
    let size = if phone { 44.0 } else { 28.0 };
    let toggle = row()
        .key("code-crew-toggle")
        .role("button")
        .label(if collapsed {
            "Expand Crew"
        } else {
            "Collapse Crew"
        })
        .focusable(true)
        .disabled(!s.crew_ui.place_loaded || s.crew_ui.collapse_pending)
        .grow(1.0)
        .min_h(size)
        .items_center()
        .gap(6.0)
        .radius(6.0)
        .hover(t.colors.row_hover)
        .child(
            icon(
                if collapsed {
                    &i::CHEVRON_RIGHT
                } else {
                    &i::CHEVRON_DOWN
                },
                14.0,
            )
            .color(t.colors.muted_foreground),
        )
        .children((!narrow).then(|| {
            text("Crew")
                .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 20.0))
                .color(t.colors.muted_foreground)
        }))
        .on_press(|s: &mut State| s.toggle_code_crew());
    let open = ui::shell::rail_button(t, &i::ARROW_RIGHT, "Open Crew workspace", size, 14.0, false)
        .key("code-crew-workspace")
        .on_press(|s: &mut State| s.switch_workspace(WorkspaceMode::Crew));
    let mut section = col()
        .key("code-crew-section")
        .w_full()
        .px(if narrow { 0.0 } else { 8.0 })
        .child(
            row()
                .w_full()
                .items_center()
                .child(toggle)
                .children((!narrow).then_some(open)),
        );
    if collapsed {
        return Some(section);
    }
    if s.crew.members.is_empty() && !narrow {
        section = section.child(
            text("No teammates yet")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .px(8.0),
        );
    }
    // A long crew scrolls inside its own band, so Projects below always keeps its room.
    let mut rows = col()
        .key("code-crew-rows")
        .w_full()
        .max_h(if phone {
            MAX_ROWS * 64.0
        } else {
            MAX_ROWS * 44.0
        })
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    for member in &s.crew.members {
        let id = member.id.clone();
        let selected = member.chat_id.as_ref().is_some_and(|chat| {
            s.active_code_tab_id().as_deref() == Some(format!("chat-{chat}").as_str())
        });
        rows = rows.child(super::rail::member_row(
            s,
            t,
            member,
            selected,
            narrow,
            phone,
            move |s: &mut State| s.open_code_crew_member(&id),
        ));
    }
    section = section.child(rows);
    match &s.crew.member_chat {
        MemberChat::Opening { .. } => {
            section = section.child(
                text("Opening home chat…")
                    .key("code-crew-opening")
                    .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                    .color(t.colors.muted_foreground)
                    .wrap(),
            );
        }
        MemberChat::Error { member_id, message } => {
            let id = member_id.clone();
            section = section
                .child(
                    text(message.clone())
                        .key("code-crew-error")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.destructive)
                        .wrap(),
                )
                .child(
                    ui::Button::new("Try again")
                        .variant(ui::ButtonVariant::Ghost)
                        .build(t)
                        .min_h(size)
                        .key("code-crew-retry")
                        .on_press(move |s: &mut State| s.open_code_crew_member(&id)),
                );
        }
        _ => {}
    }
    Some(section)
}
