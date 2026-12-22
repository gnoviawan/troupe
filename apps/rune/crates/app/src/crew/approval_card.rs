//! The approval card (mockups 11, 14, 66): Today's "Waiting on you N" group and the card in a
//! member chat. One card, two places: Today opens the newest and lists the rest as rows with
//! Look; the chat adds the "without asking" switch. An answered card collapses to one line.

use model::crew_requests::{Act, ApprovalRequest, READ_ONLY_COPY, Support};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::overlay::FieldMenu as _;
use ui::{Button, ButtonSize, ButtonVariant, Switch, Textarea};

use crate::State;

/// The Edit field's key; one field is open at a time.
pub const EDIT_KEY: &str = "crew-approval-edit-field";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Today,
    Chat,
}

/// Today's group, or None when nothing is pending (so the zero states stay as they are).
pub(super) fn today_group(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let a = &s.crew_ui.approvals;
    let pending: Vec<&ApprovalRequest> = a.pending().collect();
    if pending.is_empty() {
        return None;
    }
    let open = s
        .crew_ui
        .approval
        .expanded
        .as_deref()
        .and_then(|id| pending.iter().find(|r| r.request_id == id))
        .copied()
        .unwrap_or(pending[0]);
    let mut group = col().key("crew-waiting").role("region").label("Waiting on you").w_full().gap(10.0);
    if !phone {
        group = group.child(
            row()
                .gap(6.0)
                .items_baseline()
                .child(text("Waiting on you").font(sans(14.0, 500.0, 20.0)).color(t.colors.foreground).role("heading"))
                .child(
                    text(pending.len().to_string())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .key("crew-waiting-count"),
                ),
        );
    }
    group = group.child(card(s, t, open, phone, Place::Today));
    let mut list = col().w_full().gap(if phone { 4.0 } else { 0.0 });
    for r in pending.iter().filter(|r| r.request_id != open.request_id) {
        list = list.child(compact_row(s, t, r, phone));
    }
    for r in a.collapsed() {
        list = list.child(result_line(s, t, r, phone));
    }
    Some(group.child(list))
}

/// The card in a member chat's composer slot, for the chat's pending request. None when the
/// host has no ledger entry for it (an older host): the chat keeps its usual prompt.
pub fn chat_card(s: &State, t: &'static Tokens, session_id: &str, request_id: Option<&str>, tool_call_id: Option<&str>, phone: bool) -> Option<El> {
    let a = &s.crew_ui.approvals;
    if let Some(r) = request_id.and_then(|id| a.for_permission(session_id, id, tool_call_id)) {
        return Some(card(s, t, r, phone, Place::Chat));
    }
    if request_id.is_some() {
        return None;
    }
    a.last_result_in(session_id).map(|r| result_line(s, t, r, phone))
}

fn member<'a>(s: &'a State, r: &ApprovalRequest) -> Option<&'a model::crew::CrewMemberView> {
    s.crew
        .members
        .iter()
        .find(|m| Some(&m.id) == r.member_id.as_ref())
        .or_else(|| s.crew.members.iter().find(|m| m.chat_id.as_deref() == Some(r.session_id.as_str())))
}

fn face(s: &State, t: &Tokens, r: &ApprovalRequest, side: f32) -> El {
    match member(s, r) {
        Some(m) => super::member_view::avatar(s, m, side, ui::crew_face::Motion::Still),
        None => super::today::initials(t, "Crew", side),
    }
}

fn name(s: &State, r: &ApprovalRequest) -> String {
    member(s, r).map_or_else(|| "Your crew".to_owned(), |m| m.name.clone())
}

/// "Gmail · 8 min ago": the app or server, else the member's job, then the age.
fn muted_line(s: &State, r: &ApprovalRequest) -> String {
    let age = model::crew_requests::age(r.created_at, crate::ids::now_ms() as u64);
    let what = r.source().or_else(|| member(s, r).map(|m| m.job.clone()).filter(|j| !j.is_empty()));
    match what {
        Some(what) => format!("{what} · {age}"),
        None => age,
    }
}

fn card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> El {
    let c = &t.colors;
    let a = &s.crew_ui.approvals;
    let ui = &s.crew_ui.approval;
    let id = r.request_id.clone();
    let body = if phone { 15.0 } else { 14.0 };
    let always = r.always_asks(&a.always_asks);
    let mut head = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(face(s, t, r, if phone { 32.0 } else { 28.0 }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(name(s, r)).font(sans(if phone { 15.0 } else { 13.0 }, 500.0, 18.0)).color(c.foreground))
                .child(
                    text(muted_line(s, r))
                        .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        );
    if let Some(label) = &always {
        head = head.child(always_chip(t, &id, label));
    }
    let mut out = col()
        .key(format!("crew-approval-{id}"))
        .role("region")
        .label(format!("{} is waiting on you", name(s, r)))
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(head)
        .child(
            text(r.title.clone())
                .font(sans(body, 400.0, 22.0))
                .color(c.foreground)
                .wrap()
                .key(format!("crew-approval-title-{id}")),
        );
    let editing = ui.editing.as_deref() == Some(id.as_str());
    if editing {
        out = out.child(editor(s, t, r, phone));
    } else if let Some(preview) = r.preview_line() {
        out = out.child(
            col()
                .w_full()
                .px(12.0)
                .py(10.0)
                .radius(8.0)
                .fill(c.muted)
                .child(text(preview).font(sans(body, 400.0, 22.0)).color(c.foreground).wrap()),
        );
    }
    if let Some(error) = a.errors.get(&id) {
        out = out.child(
            text(error.clone())
                .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 18.0))
                .color(c.destructive)
                .wrap()
                .role("alert")
                .key(format!("crew-approval-error-{id}")),
        );
    }
    if editing {
        return out;
    }
    if a.view_only {
        return out.child(
            text(READ_ONLY_COPY)
                .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 18.0))
                .color(c.muted_foreground)
                .key(format!("crew-approval-readonly-{id}")),
        );
    }
    out.child(actions(s, t, r, phone, place))
}

fn always_chip(t: &Tokens, id: &str, label: &str) -> El {
    row()
        .key(format!("crew-approval-always-{id}"))
        .label(format!("Always asks: {label}"))
        .help(label.to_owned())
        .h(22.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(11.0)
        .fill(t.colors.warning.alpha(0.16))
        .child(el().size(5.0, 5.0).radius(2.5).fill(t.colors.warning))
        .child(text("Always asks").font(sans(12.0, 500.0, 16.0)).color(t.colors.warning))
}

/// Send / Edit / Don't send, and in a chat the rule switch. Buttons wrap at phone width.
fn actions(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> El {
    let a = &s.crew_ui.approvals;
    let ui = &s.crew_ui.approval;
    let id = r.request_id.clone();
    let busy = ui.busy.contains(&id);
    let offer = r.offer(a.edit == Support::Yes);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let mut buttons: Vec<El> = Vec::new();
    if let Some((_, label)) = &offer.allow {
        let send_id = id.clone();
        let mut b = Button::new(*label).size(size).loading(busy).disabled(busy).build(t).key(format!("crew-approval-send-{id}"));
        if phone {
            b = b.w_full();
        }
        buttons.push(b.on_press(move |s: &mut State| s.crew_approval_act(&send_id, Act::Allow)));
    }
    let mut rest: Vec<El> = Vec::new();
    if offer.edit {
        let edit_id = id.clone();
        rest.push(
            Button::new(if phone { "Change it" } else { "Edit" })
                .variant(ButtonVariant::Secondary)
                .size(size)
                .disabled(busy)
                .build(t)
                .key(format!("crew-approval-edit-{id}"))
                .grow(if phone { 1.0 } else { 0.0 })
                .on_press(move |s: &mut State| s.crew_approval_edit_open(&edit_id)),
        );
    }
    if let Some((_, label)) = &offer.reject {
        let reject_id = id.clone();
        rest.push(
            Button::new(*label)
                .variant(ButtonVariant::Ghost)
                .size(size)
                .disabled(busy)
                .build(t)
                .key(format!("crew-approval-reject-{id}"))
                .grow(if phone { 1.0 } else { 0.0 })
                .on_press(move |s: &mut State| s.crew_approval_act(&reject_id, Act::Reject)),
        );
    }
    let mut out = if phone {
        col().w_full().gap(8.0).children(buttons).child(row().w_full().gap(8.0).children(rest))
    } else {
        row().w_full().gap(8.0).items_center().flex_wrap().children(buttons).children(rest)
    };
    if place == Place::Chat && r.rule_switch(a.rules, &a.always_asks) {
        let on = ui.rule_on.contains(&id);
        let toggle_id = id.clone();
        let label = if r.sends() { "Send replies like this without asking" } else { "Allow this without asking" };
        let switch = row()
            .key(format!("crew-approval-rule-{id}"))
            .gap(8.0)
            .items_center()
            .min_h(if phone { 44.0 } else { 32.0 })
            .child(
                Switch::new(on)
                    .label(label)
                    .disabled(busy)
                    .build(t)
                    .key(format!("crew-approval-rule-switch-{id}"))
                    .on_press(move |s: &mut State| s.crew_approval_rule_toggle(&toggle_id)),
            )
            .child(text(label).font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground).wrap().min_w(0.0));
        out = if phone {
            out.child(switch)
        } else {
            out.child(el().grow(1.0).h(1.0).a11y_hidden()).child(switch)
        };
    }
    out
}

/// The inline Edit field (mockup 14): the text, Send edited, Cancel.
fn editor(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let ui = &s.crew_ui.approval;
    let busy = ui.busy.contains(&r.request_id);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let who = name(s, r);
    col()
        .key(format!("crew-approval-editor-{}", r.request_id))
        .w_full()
        .gap(12.0)
        .child(
            Textarea::new(&ui.edit)
                .label(format!("Your version for {who}"))
                .placeholder("Write the version to send instead")
                .rows(6)
                .coarse(phone)
                .disabled(busy)
                .build(t)
                .key(EDIT_KEY)
                .w_full()
                .max_len(model::crew_requests::MAX_EDIT_BYTES)
                .on_edit_menu(|s: &mut State| &mut s.crew_ui.approval.edit)
                .on_input_key(|s: &mut State, key, _| {
                    if key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd) {
                        s.crew_approval_edit_submit();
                        return true;
                    }
                    if key.key == rune::Key::Escape {
                        s.crew_approval_edit_cancel();
                        return true;
                    }
                    false
                }),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(
                    Button::new("Send edited")
                        .size(size)
                        .loading(busy)
                        .disabled(busy)
                        .build(t)
                        .key("crew-approval-edit-send")
                        .on_press(|s: &mut State| s.crew_approval_edit_submit()),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(size)
                        .disabled(busy)
                        .build(t)
                        .key("crew-approval-edit-cancel")
                        .on_press(|s: &mut State| s.crew_approval_edit_cancel()),
                )
                .child(el().grow(1.0).h(1.0).a11y_hidden())
                .child(
                    text(format!("{who} gets your version as your next message"))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        )
}

/// One of the other pending requests on Today: face, "<Name> <title>", Look.
fn compact_row(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let id = r.request_id.clone();
    let body = if phone { 15.0 } else { 14.0 };
    let look = id.clone();
    row()
        .key(format!("crew-approval-row-{id}"))
        .w_full()
        .min_h(if phone { 52.0 } else { 36.0 })
        .gap(10.0)
        .items_center()
        .child(face(s, t, r, 24.0))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .items_center()
                .child(text(name(s, r)).font(sans(body, 500.0, 20.0)).color(t.colors.foreground))
                .child(text(r.title.clone()).font(sans(body, 400.0, 20.0)).color(t.colors.foreground).single_line().truncate().min_w(0.0)),
        )
        .child(
            Button::new("Look")
                .variant(ButtonVariant::Outline)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                .build(t)
                .key(format!("crew-approval-look-{id}"))
                .on_press(move |s: &mut State| s.crew_ui.approval.expanded = Some(look.clone())),
        )
}

/// An answered card, collapsed: "Sent · from Dina's phone" and what it was.
fn result_line(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let line = s.crew_ui.approvals.result_line(r);
    let size = if phone { 14.0 } else { 12.0 };
    row()
        .key(format!("crew-approval-result-{}", r.request_id))
        .role("status")
        .label(format!("{line}: {}", r.title))
        .w_full()
        .min_h(32.0)
        .gap(8.0)
        .items_center()
        .child(icon(&i::CIRCLE_CHECK, 14.0).color(t.colors.muted_foreground))
        .child(text(line).font(sans(size, 500.0, 16.0)).color(t.colors.foreground))
        .child(
            text(r.title.clone())
                .font(sans(size, 400.0, 16.0))
                .color(t.colors.muted_foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
}
