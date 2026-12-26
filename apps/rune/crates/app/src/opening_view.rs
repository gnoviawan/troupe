//! The Opening screen's view (`opening.rs`; React `OpeningScreen.tsx`): the title, three steps
//! with a check, a spinner or an empty ring, the chats this client already has, and Back to
//! your computers. While the computer has not allowed this device: the code to check there.

use model::remote_access::{Lamp, copy, fill};
use model::remote_cache::format_relative_time_ms;
use rune::{El, ScrollSpec, col, el, icon, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::type_::{TITLE_LG, mono};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::first_run_fleet::{sm, xs};
use crate::opening::{OpeningPhase, opening_phase};
use crate::settings_remote_access_view::{glyph, lamp};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepState {
    Done,
    Active,
    Todo,
}

impl StepState {
    const fn name(self) -> &'static str {
        match self {
            StepState::Done => "done",
            StepState::Active => "active",
            StepState::Todo => "todo",
        }
    }
}

fn step(t: &Tokens, phone: bool, n: usize, label: String, state: StepState) -> El {
    let c = &t.colors;
    let mark = match state {
        StepState::Done => row()
            .w(20.0)
            .h(20.0)
            .radius(10.0)
            .fill(c.success.alpha(0.15))
            .center()
            .child(icon(glyph("Check"), 12.0).color(c.success)),
        StepState::Active => row().w(20.0).h(20.0).center().child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false)),
        StepState::Todo => el().w(20.0).h(20.0).radius(10.0).border(1.0, c.border),
    };
    row()
        .key(format!("opening-step-{n}-{}", state.name()))
        .role("listitem")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(mark.a11y_hidden())
        .child(
            text(label)
                .font(sm(phone, 400.0))
                .color(if state == StepState::Todo { c.muted_foreground } else { c.foreground })
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn steps(s: &State, t: &'static Tokens, phone: bool, host_id: &str, name: &str, loading: bool) -> Vec<El> {
    let c = &t.colors;
    let states = if loading {
        [StepState::Done, StepState::Done, StepState::Active]
    } else {
        [StepState::Active, StepState::Todo, StepState::Todo]
    };
    let labels = [fill("opening.reached", &[("name", name)]), copy("opening.allowed").to_owned(), copy("opening.loading").to_owned()];
    let list = col()
        .key("opening-steps")
        .role("list")
        .w_full()
        .gap(12.0)
        .children(labels.into_iter().zip(states).enumerate().map(|(n, (label, state))| step(t, phone, n + 1, label, state)));
    let mut out = vec![
        text(fill("opening.title", &[("name", name)])).font(TITLE_LG).color(c.foreground).role("heading"),
        list,
    ];
    let chats = s.opening_cached_chats(host_id);
    if !chats.is_empty() {
        let now_ms = s.host_switcher_now_ms();
        out.push(col().key("opening-cached-chats").role("list").w_full().gap(8.0).children(chats.into_iter().map(|chat| {
            let mut card = col()
                .key(format!("opening-chat-{}", chat.chat_id))
                .role("listitem")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(2.0)
                .radius(8.0)
                .fill(c.card)
                .border(1.0, c.border)
                .child(text(chat.title).font(sm(phone, 400.0)).color(c.foreground).single_line().truncate());
            if let Some(at) = chat.updated_at {
                card = card.child(text(format_relative_time_ms(at, now_ms)).font(xs(phone)).color(c.muted_foreground));
            }
            card
        })));
    }
    out
}

fn waiting(t: &'static Tokens, phone: bool, name: &str, code: Option<&str>) -> Vec<El> {
    let c = &t.colors;
    let mut out = vec![
        col()
            .w_full()
            .gap(8.0)
            .child(text(fill("opening.waiting.title", &[("name", name)])).font(TITLE_LG).color(c.foreground).role("heading"))
            .child(
                text(fill("opening.waiting.body", &[("name", name), ("device", &client::device::device_name())]))
                    .font(sm(phone, 400.0))
                    .color(c.muted_foreground)
                    .wrap(),
            ),
    ];
    if let Some(code) = code {
        out.push(
            row().w_full().justify_center().child(
                row()
                    .key("opening-approval-code")
                    .px(24.0)
                    .py(12.0)
                    .radius(8.0)
                    .fill(c.card)
                    .border(1.0, c.border)
                    .child(text(code.to_owned()).font(mono(24.0, 600.0, 32.0)).color(c.foreground)),
            ),
        );
    }
    let mut status = row().key("opening-waiting-status").role("status").w_full().gap(8.0).items_center().justify_center();
    if let Some(dot) = lamp(t, Lamp::Warning) {
        status = status.child(dot);
    }
    out.push(status.child(text(fill("opening.waiting.status", &[("name", name)])).font(sm(phone, 400.0)).color(c.muted_foreground)));
    out
}

/// Opening {name}, in place of everything else while [`State::opening_host`].
pub(crate) fn screen(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let host_id = s.opening_host()?.to_owned();
    let c = &t.colors;
    let name = s.opening_name(&host_id);
    let body = match opening_phase(&s.session.status, &s.device_trust.gate) {
        OpeningPhase::Waiting { code } => waiting(t, phone, &name, code.as_deref()),
        OpeningPhase::Reaching => steps(s, t, phone, &host_id, &name, false),
        OpeningPhase::Loading => steps(s, t, phone, &host_id, &name, true),
    };
    let back = Button::new(copy("opening.back"))
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Default })
        .build(t)
        .key("opening-back")
        .w_full()
        .on_press(|s: &mut State| s.opening_back());
    Some(
        col()
            .key("opening-screen")
            .w_full()
            .h_full()
            .fill(c.background)
            .px(24.0)
            .py(24.0)
            .items_center()
            .justify_center()
            .child(col().w_full().max_w(384.0).gap(24.0).children(body).child(back))
            .scroll(ScrollSpec { stick_bottom: false }).thin_bar(t),
    )
}
