//! The approval card (mockups 11, 14, 66): Today's "Waiting on you N" group and the card in a
//! member chat's transcript. Today opens one request and lists the rest as rows, which stay
//! rows after it resolves until the user presses Look; the chat adds the "without asking"
//! switch. An answered request reads as one line.

use model::crew_requests::{Act, ApprovalRequest, MAX_EDIT_BYTES, Preview, READ_ONLY_COPY, Support};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::overlay::FieldMenu as _;
use ui::{Button, ButtonSize, ButtonVariant, Switch, Textarea};

use crate::State;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Today,
    Chat,
}

/// Today's group, or None when nothing is pending (so the zero states stay as they are).
pub(super) fn today_group(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let a = &s.crew_ui.approvals;
    let open = s.crew_today_open();
    let results: Vec<El> = s.crew_today_results().map(|r| result_line(s, t, r, phone, Place::Today)).collect();
    let count = a.pending_count();
    if count == 0 && results.is_empty() {
        return None;
    }
    let mut group = col().key("crew-waiting").role("region").label("Waiting on you").w_full().gap(10.0);
    if !phone {
        group = group.child(
            row()
                .gap(6.0)
                .items_baseline()
                .child(text("Waiting on you").font(sans(14.0, 500.0, 20.0)).color(t.colors.foreground).role("heading"))
                .children((count > 0).then(|| {
                    text(count.to_string())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(t.colors.muted_foreground)
                        .key("crew-waiting-count")
                })),
        );
    }
    group = group.children(open.map(|r| today_card(s, t, r, phone)));
    let mut list = col().w_full().gap(if phone { 4.0 } else { 0.0 });
    for r in a.pending().filter(|r| open.is_none_or(|o| o.request_id != r.request_id)) {
        list = list.child(compact_row(s, t, r, phone));
    }
    list = list.children(results);
    Some(group.child(list))
}

/// What a member chat's transcript shows for its approvals, and where.
pub(super) struct ChatItem {
    /// The request's id. The card and the line that comes after it stand in one row, named by it.
    pub id: String,
    /// [`shape`] of the request.
    pub shape: String,
    /// Host time (ms) it belongs at; a waiting request is always the newest thing.
    pub at: f64,
    /// When the card needs its own message header.
    pub asked: Option<f64>,
    pub el: El,
}

/// The chat's waiting card, else its last result line. None when the host has no ledger entry
/// (an older host): the chat keeps its usual prompt.
pub(super) fn chat_item(s: &State, t: &'static Tokens, session: &str, phone: bool) -> Option<ChatItem> {
    let (r, at, asked) = match s.crew_chat_request(session) {
        Some(r) => (r, f64::INFINITY, Some(r.created_at as f64)),
        None => {
            let r = s.crew_chat_result(session)?;
            let at = r.resolved_at.or(r.answer.as_ref().map(|a| a.at)).unwrap_or(r.created_at);
            (r, at as f64, None)
        }
    };
    Some(ChatItem { id: r.request_id.clone(), shape: shape(s, r), at, asked, el: turn_card(s, t, r, phone) })
}

/// Everything about a request that changes how tall it is drawn. A transcript that finds another
/// value than last time lands at once: a card that grew or faded in would cover the words by it.
pub(super) fn shape(s: &State, r: &ApprovalRequest) -> String {
    let (id, ui) = (&r.request_id, &s.crew_ui.approval);
    let parts = [
        r.is_pending(),
        ui.editing.contains(id),
        ui.preview_open.contains(id),
        s.crew_ui.approvals.errors.contains_key(id),
        s.crew_ui.approvals.view_only,
    ];
    format!("{id} {parts:?}")
}

/// [`shape`] of every request that a talk can show.
pub(super) fn shapes(s: &State) -> String {
    let shown = |r: &&ApprovalRequest| r.is_pending() || s.crew_result_shown(&r.request_id);
    s.crew_ui.approvals.requests.iter().filter(shown).map(|r| shape(s, r)).collect::<Vec<_>>().join(", ")
}

/// One request where a group's turn made it: the member chat's card while it waits, then its line.
pub(super) fn turn_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    if r.is_pending() { chat_card(s, t, r, phone) } else { result_line(s, t, r, phone, Place::Chat) }
}

fn face(s: &State, t: &Tokens, r: &ApprovalRequest, side: f32) -> El {
    match s.crew_approval_member(r) {
        Some(m) => super::member_view::avatar(s, m, side, ui::crew_face::Motion::Still),
        None => super::today::initials(t, "Crew", side),
    }
}

/// "Gmail · 8 min ago": the app or server, else the member's job, then the age.
pub(super) fn muted_line(s: &State, r: &ApprovalRequest) -> String {
    let age = model::crew_requests::age(r.created_at, crate::ids::now_ms() as u64);
    let what = r.source().or_else(|| s.crew_approval_member(r).map(|m| m.job.clone()).filter(|j| !j.is_empty()));
    match what {
        Some(what) => format!("{what} · {age}"),
        None => age,
    }
}

fn region(s: &State, t: &Tokens, r: &ApprovalRequest) -> El {
    col()
        .key(format!("crew-approval-{}", r.request_id))
        .role("region")
        .label(format!("{} is waiting on you", s.crew_approval_name(r)))
        .w_full()
        .radius(12.0)
        .fill(t.colors.card)
        .border(1.0, t.colors.border)
}

fn title(t: &Tokens, r: &ApprovalRequest, phone: bool) -> El {
    text(r.title.clone())
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 22.0))
        .color(t.colors.foreground)
        .wrap()
        .key(format!("crew-approval-title-{}", r.request_id))
}

/// Today's open card: who asks, what for, the preview in a well, the actions.
fn today_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let c = &t.colors;
    let id = &r.request_id;
    let mut head = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(face(s, t, r, if phone { 32.0 } else { 28.0 }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(s.crew_approval_name(r)).font(sans(if phone { 15.0 } else { 13.0 }, 500.0, 18.0)).color(c.foreground))
                .child(
                    text(muted_line(s, r))
                        .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        );
    if let Some(label) = r.always_asks(&s.crew_ui.approvals.always_asks) {
        head = head.child(always_chip(t, id, &label));
    }
    let out = region(s, t, r).px(16.0).py(16.0).gap(12.0).child(head).child(title(t, r, phone));
    let editing = editing(s, id);
    let out = if editing {
        out.child(edit_field(s, t, r, phone))
    } else {
        out.children(preview(s, t, r, phone).map(|p| p.px(12.0).py(10.0).radius(8.0).fill(c.muted)))
    };
    out.children(error_line(s, t, id, phone)).child(foot(s, t, r, phone, Place::Today))
}

/// The card in the transcript (mockup 14). The message above it already names the member, so
/// it opens with what is asked, then the words, then the actions, a hairline between each.
fn chat_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let c = &t.colors;
    let id = &r.request_id;
    let head = row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .items_start()
        .child(title(t, r, phone).grow(1.0).min_w(0.0))
        .children(r.always_asks(&s.crew_ui.approvals.always_asks).map(|label| always_chip(t, id, &label)));
    let body = if editing(s, id) {
        Some(col().w_full().px(10.0).py(10.0).gap(8.0).child(edit_field(s, t, r, phone)))
    } else {
        preview(s, t, r, phone).map(|p| p.px(16.0).py(14.0))
    };
    region(s, t, r)
        .child(head)
        .children(body.map(|b| b.border_sides([0.5, 0.0, 0.0, 0.0], c.border)))
        .children(error_line(s, t, id, phone).map(|e| col().w_full().px(16.0).pb(12.0).child(e)))
        .child(
            foot(s, t, r, phone, Place::Chat)
                .px(16.0)
                .py(12.0)
                .border_sides([0.5, 0.0, 0.0, 0.0], c.border),
        )
}

fn editing(s: &State, id: &str) -> bool {
    !s.crew_ui.approvals.view_only && s.crew_ui.approval.editing.contains(id)
}

/// The words, or what the host says about them. A phone clamps them to three lines.
fn preview(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let c = &t.colors;
    let (words, color) = match r.preview_line()? {
        Preview::Text(words) => (words, c.foreground),
        Preview::Shape(words) => (words, c.muted_foreground),
    };
    let id = r.request_id.clone();
    let long = phone && phone_lines(&words) > 3;
    let open = s.crew_ui.approval.preview_open.contains(&id);
    let font = if phone { sans(15.0, 400.0, 24.0) } else { sans(14.0, 400.0, 22.0) };
    let mut line = text(words).font(font).color(color).wrap().w_full().key(format!("crew-approval-preview-{id}"));
    if long && !open {
        line = line.max_lines(3);
    }
    let more = long.then(|| {
        Button::new(if open { "Show less" } else { "Show more" })
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Touch)
            .build(t)
            .key(format!("crew-approval-more-{id}"))
            .on_press(move |s: &mut State| {
                let open = &mut s.crew_ui.approval.preview_open;
                if !open.remove(&id) {
                    open.insert(id.clone());
                }
            })
    });
    Some(col().w_full().gap(4.0).items_start().child(line).children(more))
}

/// About how many lines `words` take in a phone card (about 34 letters a line). A low guess
/// only leaves the text unclamped, so nothing is ever cut without a way to see it.
fn phone_lines(words: &str) -> usize {
    words.split('\n').map(|l| l.chars().count().div_ceil(34).max(1)).sum()
}

fn error_line(s: &State, t: &Tokens, id: &str, phone: bool) -> Option<El> {
    let error = s.crew_ui.approvals.errors.get(id)?;
    Some(
        text(error.clone())
            .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 18.0))
            .color(t.colors.destructive)
            .wrap()
            .role("alert")
            .key(format!("crew-approval-error-{id}")),
    )
}

/// The card's last row: the edit's buttons, the read-only line, or the answers.
fn foot(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> El {
    let id = &r.request_id;
    if s.crew_ui.approvals.view_only {
        return row().w_full().child(
            text(READ_ONLY_COPY)
                .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 18.0))
                .color(t.colors.muted_foreground)
                .key(format!("crew-approval-readonly-{id}")),
        );
    }
    if editing(s, id) {
        return edit_foot(s, t, r, phone);
    }
    if !r.offer(false).answerable() {
        // Nothing here can answer it; the chat's own prompt draws every option.
        let member = s.crew_approval_member(r).map(|m| m.id.clone());
        return row().w_full().children(member.map(|member| {
            Button::new("Open chat")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Default })
                .build(t)
                .key(format!("crew-approval-open-{id}"))
                .on_press(move |s: &mut State| s.open_member_here(&member))
        }));
    }
    actions(s, t, r, phone, place)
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
        let label = if place == Place::Today && *label == "Send" && r.replies() { "Send reply" } else { *label };
        let mut b = Button::new(label).size(size).disabled(busy).build(t).key(format!("crew-approval-send-{id}"));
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
        let text_id = id.clone();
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
            .child(text(label).font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 16.0)).color(t.colors.muted_foreground).wrap().min_w(0.0).a11y_hidden().on_press(move |s: &mut State| {
                if !s.crew_ui.approval.busy.contains(&text_id) {
                    s.crew_approval_rule_toggle(&text_id);
                }
            }));
        out = if phone {
            out.child(switch)
        } else {
            out.child(el().grow(1.0).h(1.0).a11y_hidden()).child(switch)
        };
    }
    out
}

/// The Edit field (mockup 14): the words in place, a ring around them while they have focus.
fn edit_field(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let ui = &s.crew_ui.approval;
    let id = r.request_id.clone();
    let empty = rune::TextEdit::default();
    let edit = ui.edits.get(&id).unwrap_or(&empty);
    let field_id = id.clone();
    Textarea::new(edit)
        .label(format!("Your version for {}", s.crew_approval_name(r)))
        .placeholder("Write the version to send instead")
        .rows(6)
        .coarse(phone)
        .disabled(ui.busy.contains(&id))
        .build(t)
        .key(format!("crew-approval-edit-field-{id}"))
        .w_full()
        .fill(t.colors.background)
        .focus_within_ring(1.5, -1.5, t.colors.foreground)
        .on_edit_menu(move |s: &mut State| s.crew_ui.approval.edits.entry(field_id.clone()).or_default())
        .on_input_key(move |s: &mut State, key, tx: &mut rune::Tx| {
            if key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd) {
                s.crew_approval_edit_submit(&id);
                return true;
            }
            if key.key == rune::Key::Escape {
                close_edit(s, &id, tx);
                return true;
            }
            false
        })
}

/// Cancel, and put focus back on the button that opened the field.
fn close_edit(s: &mut State, id: &str, tx: &mut rune::Tx) {
    s.crew_approval_edit_cancel(id);
    if !s.crew_ui.approval.editing.contains(id) {
        tx.focus_when_shown(format!("crew-approval-edit-{id}"), true);
    }
}

/// Send edited, Cancel, and what sending does; near the host's limit, the byte count.
fn edit_foot(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let ui = &s.crew_ui.approval;
    let id = r.request_id.clone();
    let busy = ui.busy.contains(&id);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let bytes = ui.edits.get(&id).map_or(0, |e| e.text.len());
    let over = bytes > MAX_EDIT_BYTES;
    let (send_id, cancel_id) = (id.clone(), id.clone());
    let (hint, color) = if over {
        (format!("Too long: {bytes} / {MAX_EDIT_BYTES} bytes"), t.colors.destructive)
    } else if bytes * 4 >= MAX_EDIT_BYTES * 3 {
        (format!("{bytes} / {MAX_EDIT_BYTES} bytes"), t.colors.muted_foreground)
    } else {
        (format!("{} gets this as your next message", s.crew_approval_name(r)), t.colors.muted_foreground)
    };
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            Button::new("Send edited")
                .size(size)
                .disabled(busy || over)
                .build(t)
                .key("crew-approval-edit-send")
                .on_press(move |s: &mut State| s.crew_approval_edit_submit(&send_id)),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .size(size)
                .disabled(busy)
                .build(t)
                .key("crew-approval-edit-cancel")
                .on_press(move |s: &mut State, tx: &mut rune::Tx| close_edit(s, &cancel_id, tx)),
        )
        .child(el().grow(1.0).h(1.0).a11y_hidden())
        .child(text(hint).font(sans(12.0, 400.0, 16.0)).color(color).wrap().key("crew-approval-edit-hint"))
}

/// One of the other pending requests on Today: face, "<Name> <title>", Look. On a phone the
/// whole row opens it (mockup 66), which leaves the title its room.
fn compact_row(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let id = r.request_id.clone();
    let who = s.crew_approval_name(r);
    let look = format!("Look at {who}'s request");
    let words = text(format!("{who} {}", r.title))
        .spans(vec![rune::Span::new(0, who.len()).weight(500.0)])
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, if phone { 22.0 } else { 20.0 }))
        .color(t.colors.foreground)
        .wrap()
        .max_lines(2)
        .grow(1.0)
        .min_w(0.0);
    let line = row()
        .key(format!("crew-approval-row-{id}"))
        .w_full()
        .min_h(if phone { 52.0 } else { 36.0 })
        .py(4.0)
        .gap(if phone { 12.0 } else { 10.0 })
        .items_center()
        .child(face(s, t, r, if phone { 32.0 } else { 24.0 }))
        .child(words);
    let open = move |s: &mut State| s.crew_ui.approval.expanded = Some(id.clone());
    if phone {
        return line
            .role("button")
            .label(format!("{look}: {}", r.title))
            .focusable(true)
            .radius(8.0)
            .press(t.colors.row_hover)
            .on_press(open);
    }
    line.child(
        Button::new("Look")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .label(look)
            .key(format!("crew-approval-look-{}", r.request_id))
            .on_press(open),
    )
}

/// An answered request in one line: "Sent · from Dina's phone" and what it was, or why it
/// never reached the member. In the chat it is the mockup's folded row.
fn result_line(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> El {
    let c = &t.colors;
    let id = r.request_id.clone();
    let size = if phone { 14.0 } else { 12.0 };
    let failure = s.crew_ui.approvals.failure(r, &s.crew_approval_name(r));
    let failed = failure.is_some();
    let line = failure.unwrap_or_else(|| s.crew_ui.approvals.result_line(r));
    let mut out = row()
        .key(format!("crew-approval-result-{id}"))
        .role(if failed { "alert" } else { "status" })
        .label(format!("{line}: {}", r.title))
        .w_full()
        .min_h(if place == Place::Chat { 40.0 } else { 32.0 })
        .gap(if place == Place::Chat { 10.0 } else { 8.0 })
        .items_center()
        .child(icon(if failed { &i::X } else { &i::CIRCLE_CHECK }, 14.0).color(if failed { c.destructive } else { c.muted_foreground }));
    if place == Place::Chat {
        out = out.px(14.0).radius(10.0).fill(c.card).border(1.0, c.border);
    }
    if failed {
        let gone = id.clone();
        return out
            .child(text(line).font(sans(size, 500.0, 18.0)).color(c.destructive).wrap().py(6.0).grow(1.0).min_w(0.0))
            .child(
                Button::new("Dismiss")
                    .variant(ButtonVariant::Ghost)
                    .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                    .build(t)
                    .key(format!("crew-approval-dismiss-{id}"))
                    .on_press(move |s: &mut State| s.crew_result_dismiss(&gone)),
            );
    }
    out.child(text(line).font(sans(size, 500.0, 16.0)).color(c.foreground)).child(
        text(r.title.clone())
            .font(sans(size, 400.0, 16.0))
            .color(c.muted_foreground)
            .single_line()
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    )
}
