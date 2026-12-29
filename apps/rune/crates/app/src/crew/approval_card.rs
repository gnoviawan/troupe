//! The approval card (mockups 11, 14, 66): Today's "Needs you N" group and the card in a member's
//! chat or a group. Today opens one request and lists the rest as rows, which stay rows after it
//! resolves until the user presses Look; the talks add the "without asking" switch. An answered
//! request reads as one line. The words are in `model::crew_request_words`, what is in the request
//! in `approval_contents`.

use model::crew_request_words::{Missing, RuleWords, Words, room_words};
use model::crew_requests::{Act, ApprovalRequest, READ_ONLY_COPY, RequestState, Support};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::overlay::FieldMenu as _;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize, Textarea};

use super::approval_contents::{open_chat, view as contents};
use super::approval_finding as finding;
use super::approval_guard::Aim;
use super::approval_picture as picture;
use super::card_places::stands;
use crate::State;

/// The list [`today_group`] stands in, on Today and on Crew's page in Code.
pub(super) const TODAY: &str = "today";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Today,
    /// The member's own chat, which has everything there is to show.
    Chat,
    Group,
}

/// Everything that needs the user: the requests, the first one open, then who asks something
/// else. None when nothing does.
pub(super) fn today_group(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let open = s.crew_today_open();
    let results: Vec<El> = s.crew_today_results().map(|r| result_line(s, t, r, phone, Place::Today)).collect();
    let count = super::today::things_waiting(s);
    if count == 0 && results.is_empty() {
        return None;
    }
    let group = super::today_routines::section(t, "crew-waiting", "Needs you", count, phone).role("region").label("Needs you");
    let group = group.children(open.map(|r| stands(today_card(s, t, r, phone), TODAY, &r.request_id)));
    let mut list = col().w_full().pt(4.0).gap(if phone { 4.0 } else { 0.0 });
    for r in s.crew_requests().filter(|r| open.is_none_or(|o| o.request_id != r.request_id)) {
        list = list.child(compact_row(s, t, r, phone));
    }
    Some(group.child(list.children(super::today_rows::needs_you(s, t, phone)).children(results)))
}

/// What a member chat's transcript shows for its approvals, and where.
pub(super) struct ChatItem {
    /// The request's id. The card and the line that comes after it stand in one row, named by it.
    pub id: String,
    /// [`shape`] of the request.
    pub shape: String,
    /// Host time (ms) it belongs at; a waiting request is always the newest thing, until it is
    /// answered.
    pub at: f64,
    /// When the card needs its own message header.
    pub asked: Option<f64>,
    pub el: El,
}

/// The card that was just answered here, else the chat's waiting one, else its last result line. None when the host has no ledger entry
/// (an older host): the chat keeps its usual prompt.
pub(super) fn chat_item(s: &State, t: &'static Tokens, session: &str, phone: bool) -> Option<ChatItem> {
    let (r, at, asked) = if let Some((r, sent)) = s.crew_chat_answering(session) {
        (r, sent.after, Some(r.created_at as f64))
    } else if let Some(r) = s.crew_chat_request(session) {
        (r, f64::INFINITY, Some(r.created_at as f64))
    } else {
        let r = s.crew_chat_result(session)?;
        let at = r.resolved_at.or(r.answer.as_ref().map(|a| a.at)).unwrap_or(r.created_at);
        (r, at as f64, None)
    };
    Some(ChatItem { id: r.request_id.clone(), shape: shape(s, r), at, asked, el: turn_card(s, t, r, phone, session) })
}

/// Everything about a request that changes how tall it is drawn. A transcript that finds another
/// value than last time lands at once: a card that grew or faded in would cover the words by it.
pub(super) fn shape(s: &State, r: &ApprovalRequest) -> String {
    let (id, ui) = (&r.request_id, &s.crew_ui.approval);
    let parts = [
        r.is_pending(),
        ui.editing.contains(id),
        ui.preview_open.contains(id),
        ui.checks_open.contains(id),
        r.can_check,
        r.looked_again.is_some(),
        s.crew_ui.approvals.errors.contains_key(id),
        s.crew_answer_unsure(id).is_some(),
        s.crew_ui.approvals.view_only,
        // The call shows who gets it, which the ledger does not have.
        s.crew_call(id).is_some(),
        s.crew_ui.approvals.changed(id).is_some(),
        r.unseen.as_ref().is_some_and(|talk| s.talk_on_screen(talk)),
    ];
    let files = (picture::stands_for(s, r), r.changed_after_yes.is_some());
    format!("{id} {parts:?} {} {} {files:?}", r.findings.len(), s.crew_queue(r, false).count())
}

/// [`shape`] of every request that a talk can show.
pub(super) fn shapes(s: &State) -> String {
    let shown = |r: &&ApprovalRequest| r.is_pending() || s.crew_result_shown(&r.request_id);
    s.crew_ui.approvals.requests.iter().filter(shown).map(|r| shape(s, r)).collect::<Vec<_>>().join(", ")
}

/// One request where a group's turn made it: the member chat's card while it waits, then its line.
/// `talk` is the key of the list it stands in.
pub(super) fn turn_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, talk: &str) -> El {
    if !r.is_pending() {
        return result_line(s, t, r, phone, Place::Chat);
    }
    let in_chat = s.crew_member_for_chat(&r.session_id).is_some() || s.work_on_screen() == Some(r.session_id.as_str());
    let place = if in_chat { Place::Chat } else { Place::Group };
    stands(chat_card(s, t, r, phone, place, talk), talk, &r.request_id)
}

/// The same card over the message box of a teammate's chat that Crew's reading view does not draw.
pub(crate) fn dock_card(s: &State, t: &'static Tokens, session: &str, phone: bool) -> Option<El> {
    // The talk of the same chat scrolls apart from this.
    let dock = format!("crew-approval-dock-{session}");
    s.crew_dock_request(session).map(|r| stands(chat_card(s, t, r, phone, Place::Chat, &dock), &dock, &r.request_id))
}

fn face(s: &State, t: &Tokens, r: &ApprovalRequest, side: f32) -> El {
    match s.crew_approval_member(r) {
        Some(m) => super::member_view::avatar(s, m, side, ui::crew_face::Motion::Still),
        None => super::today::initials(t, "Crew", side),
    }
}

/// The card's words. The member's chat has the call itself while it waits there.
fn words(s: &State, r: &ApprovalRequest) -> Words {
    r.words(&s.crew_approval_name(r), s.crew_call(&r.request_id))
}

fn region(s: &State, t: &Tokens, r: &ApprovalRequest) -> El {
    col()
        .key(format!("crew-approval-{}", r.request_id))
        .role("region")
        .label(format!("{} needs you", s.crew_approval_name(r)))
        .w_full()
        .radius(12.0)
        .fill(t.colors.card)
        .border(1.0, t.colors.border)
}

fn title(t: &Tokens, r: &ApprovalRequest, words: &Words, phone: bool) -> El {
    text(words.title.clone())
        .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
        .color(t.colors.foreground)
        .wrap_anywhere()
        .key(format!("crew-approval-title-{}", r.request_id))
}

fn muted(t: &Tokens, words: String, phone: bool) -> El {
    text(words).font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 })).color(t.colors.muted_foreground).wrap_anywhere()
}

/// The title, the tool it is for and since when, and the mark of a kind that always asks. What
/// looks wrong stands over the buttons and is the reason then, so the mark is not there.
fn head(s: &State, t: &'static Tokens, r: &ApprovalRequest, words: &Words, phone: bool, under: Option<String>) -> El {
    let always = r.always_mark(&s.crew_ui.approvals.always_asks).map(|label| always_chip(t, &r.request_id, &label, phone));
    let said = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title(t, r, words, phone))
        .children(under.map(|under| muted(t, under, phone).key(format!("crew-approval-uses-{}", r.request_id))));
    let head = row().gap(10.0).items_start();
    // On a phone the mark beside the title would break it into three lines.
    if phone {
        return head.child(said.children(always.map(|mark| row().pt(4.0).child(mark))));
    }
    head.child(said).children(always)
}

/// Today's open card: who wants to do what, what is in it, the actions.
fn today_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let id = &r.request_id;
    let words = words(s, r);
    let aim = Aim::at(s, TODAY, id);
    let age = model::crew_requests::age(r.created_at, crate::ids::now_ms() as u64);
    let under = match &words.uses {
        Some(uses) => format!("{uses} · {age}"),
        None => age,
    };
    let head = row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(face(s, t, r, if phone { 32.0 } else { 28.0 }))
        .child(head(s, t, r, &words, phone, Some(under)).grow(1.0).min_w(0.0));
    let body = if editing(s, id) { Some(edit_body(s, t, r, phone, 0.0)) } else { contents(s, t, r, &words, phone, true) };
    region(s, t, r)
        .px(16.0)
        .py(16.0)
        .gap(12.0)
        .child(head)
        .children(picture::beside(s, t, r, body, phone, TODAY))
        .children(before_buttons(s, t, r, &words, phone, &aim))
        .children(error_line(s, t, id, phone))
        .children(foot(s, t, r, &words, phone, Place::Today, &aim))
}

/// The card in a talk (mockup 14): what is asked, what is in it, then the actions, a hairline
/// between each. `list` is the one it stands in.
fn chat_card(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place, list: &str) -> El {
    let c = &t.colors;
    let id = &r.request_id;
    let words = words(s, r);
    let aim = Aim::at(s, list, id);
    let read = || contents(s, t, r, &words, phone, place != Place::Chat);
    // The space around a frame is the same while the words are written, so it stays where it is.
    let (body, side, top) = match (editing(s, id), picture::has_frame(r)) {
        (true, false) => (Some(edit_body(s, t, r, phone, 6.0)), 10.0, 10.0),
        (true, true) => (Some(edit_body(s, t, r, phone, 0.0)), 16.0, 14.0),
        (false, _) => (read(), 16.0, 14.0),
    };
    let body = picture::beside(s, t, r, body, phone, list).map(|body| body.px(side).py(top));
    region(s, t, r)
        .child(head(s, t, r, &words, phone, words.uses.clone()).w_full().px(16.0).py(12.0))
        .children(body.map(|b| b.border_sides([0.5, 0.0, 0.0, 0.0], c.border)))
        .child(
            col()
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
                .children(before_buttons(s, t, r, &words, phone, &aim))
                .children(error_line(s, t, id, phone))
                .children(foot(s, t, r, &words, phone, place, &aim))
                .children(after(s, t, r, phone, place)),
        )
}

/// How many more wait in the same talk, which shows one at a time.
fn after(s: &State, t: &Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> Option<El> {
    let more = s.crew_queue(r, place == Place::Group).count().saturating_sub(1);
    let words = format!("{more} more after this");
    (more > 0).then(|| muted(t, words, phone).key(format!("crew-approval-after-{}", r.request_id)))
}

/// The same under the chat's own prompt for request `id`.
pub(crate) fn after_prompt(s: &State, t: &'static Tokens, id: &str, phone: bool) -> Option<El> {
    let r = s.crew_ui.approvals.get(id)?;
    after(s, t, r, phone, Place::Chat).map(|more| more.px(16.0).pt(8.0))
}

/// What to know before the answer, the most pressing first: what looks wrong, what is new about the
/// files, that nobody looks into a command, that it waits for the person to read Telegram's words,
/// and what can follow from a yes.
fn before_buttons(s: &State, t: &'static Tokens, r: &ApprovalRequest, words: &Words, phone: bool, aim: &Aim) -> impl Iterator<Item = El> + use<> {
    let files = picture::lines(s, t, r, phone, &aim.list);
    let follows = [
        finding::command_note(t, r, words, phone),
        finding::unseen_note(s, t, r, phone),
        consequence(s, t, r, phone),
    ];
    finding::view(s, t, r, phone, aim).into_iter().chain(files).chain(follows.into_iter().flatten())
}

/// What can follow from a yes, right over the buttons.
fn consequence(s: &State, t: &Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let words = r.consequence(&s.crew_approval_name(r))?;
    Some(finding::over_buttons(words, phone).color(t.colors.foreground).wrap().key(format!("crew-approval-consequence-{}", r.request_id)))
}

fn editing(s: &State, id: &str) -> bool {
    !s.crew_ui.approvals.view_only && s.crew_ui.approval.editing.contains(id)
}

/// Why the last answer did not go through, or that nobody knows whether it did.
fn error_line(s: &State, t: &Tokens, id: &str, phone: bool) -> Option<El> {
    if let Some(words) = s.crew_answer_unsure(id) {
        return Some(muted(t, words.to_owned(), phone).role("status").key(format!("crew-approval-lost-{id}")));
    }
    let error = s.crew_ui.approvals.errors.get(id)?;
    Some(
        text(error.clone())
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 22.0 } else { 18.0 }))
            .color(t.colors.destructive)
            .wrap()
            .role("alert")
            .key(format!("crew-approval-error-{id}")),
    )
}

/// The card's last row: the edit's buttons, the read-only line, or the answers. None while it only
/// says that its answer was lost.
fn foot(s: &State, t: &'static Tokens, r: &ApprovalRequest, words: &Words, phone: bool, place: Place, aim: &Aim) -> Option<El> {
    let id = &r.request_id;
    if s.crew_ui.approvals.view_only {
        let read = (words.missing == Missing::All && place != Place::Chat).then(|| open_chat(s, t, r, phone));
        let line = muted(t, READ_ONLY_COPY.to_owned(), phone).min_w(0.0).shrink();
        let line = line.key(format!("crew-approval-readonly-{id}"));
        return Some(row().w_full().gap(8.0).items_center().flex_wrap().child(line).children(read));
    }
    if editing(s, id) {
        return Some(edit_foot(s, t, r, phone, aim));
    }
    if !r.offer(false).answerable() {
        // Nothing here can answer it; the chat's own prompt draws every option, once it is there.
        if place == Place::Chat {
            if s.crew_answer_unsure(id).is_some() {
                return None;
            }
            let line = format!("The answers that {}'s AI offers are not here yet.", s.crew_approval_name(r));
            return Some(row().w_full().child(muted(t, line, phone).min_w(0.0).shrink().key(format!("crew-approval-no-answers-{id}"))));
        }
        return Some(row().w_full().children((!words.missing.in_part()).then(|| open_chat(s, t, r, phone))));
    }
    Some(actions(s, t, r, words, phone, place, aim))
}

fn always_chip(t: &Tokens, id: &str, label: &str, phone: bool) -> El {
    row()
        .key(format!("crew-approval-always-{id}"))
        .label(format!("Always asks: {label}"))
        .help(label.to_owned())
        .h(if phone { 26.0 } else { 22.0 })
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(13.0)
        .fill(t.colors.warning.alpha(0.16))
        .child(el().size(5.0, 5.0).radius(2.5).fill(t.colors.warning))
        .child(text("Always asks").font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0)).color(t.colors.warning).single_line())
}

/// Yes, Edit and no, and in a talk the "without asking" switch under them. What the card can't
/// show is read in the chat first, so there "Open chat" leads and the yes steps back. It does so too
/// where something looks wrong or a file can't be shown, in its own place.
fn actions(s: &State, t: &'static Tokens, r: &ApprovalRequest, words: &Words, phone: bool, place: Place, aim: &Aim) -> El {
    let a = &s.crew_ui.approvals;
    let id = r.request_id.clone();
    let busy = s.crew_answer_out(&id);
    let offer = r.offer(a.edit == Support::Yes);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let unseen = words.missing == Missing::All;
    let hides_a_file = picture::hides_a_file(s, r);
    let read = (unseen && place != Place::Chat).then(|| open_chat(s, t, r, phone));
    let rule = (place != Place::Today && r.rule_switch(a.rules, &a.always_asks)).then(|| rule_switch(s, t, r, phone, aim)).flatten();
    // Today has no switch, so its yes is for this once, whatever the switch in the chat says.
    let allow = if rule.is_some() && s.crew_ui.approval.rule_on.contains(&id) { Act::AllowAndRule } else { Act::Allow };
    let button = |label: &str, variant: ButtonVariant, name: &str| {
        Button::new(label).variant(variant).size(size).disabled(busy).settling(aim.settles).build(t).key(format!("crew-approval-{name}-{id}"))
    };

    let yes = offer.allow.as_ref().map(|(_, label)| {
        let variant = match (&read, unseen) {
            (Some(_), _) => ButtonVariant::Ghost,
            (None, true) => ButtonVariant::Secondary,
            (None, false) if r.looks_wrong() || hides_a_file => ButtonVariant::Secondary,
            (None, false) => ButtonVariant::Default,
        };
        let press = id.clone();
        let label = if hides_a_file { r.anyway() } else { *label };
        let yes = button(label, variant, "send").on_press(aim.press(move |s| s.crew_approval_act(&press, allow)));
        // Those beside it stay where they are when it gets another name.
        match picture::yes_width(r) {
            Some(width) if !phone => yes.min_w(width),
            _ => yes,
        }
    });
    let edit = offer.edit.then(|| {
        let press = id.clone();
        let variant = if read.is_some() { ButtonVariant::Ghost } else { ButtonVariant::Secondary };
        button("Edit", variant, "edit").on_press(aim.press(move |s| s.crew_approval_edit_open(&press)))
    });
    let no = offer.reject.as_ref().map(|(_, label)| {
        let press = id.clone();
        button(label, ButtonVariant::Ghost, "reject").on_press(aim.press(move |s| s.crew_approval_act(&press, Act::Reject)))
    });

    let buttons = if phone {
        let (first, rest) = match read {
            Some(read) => (Some(read), vec![yes, edit, no]),
            None => (yes, vec![edit, no]),
        };
        let rest = rest.into_iter().flatten().map(|b| b.grow(1.0));
        col().w_full().gap(8.0).children(first.map(|b| b.w_full())).child(row().w_full().gap(8.0).flex_wrap().children(rest))
    } else {
        row().w_full().gap(8.0).items_center().flex_wrap().children(read).children(yes).children(edit).children(no)
    };
    col().w_full().gap(12.0).child(buttons).children(rule)
}

/// "Let Mia send with Gmail without asking", and under it all that it covers. On a phone that is
/// two lines, so that what one says yes to has the room.
fn rule_switch(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, aim: &Aim) -> Option<El> {
    let c = &t.colors;
    let id = r.request_id.clone();
    let ui = &s.crew_ui.approval;
    let busy = s.crew_answer_out(&id);
    let RuleWords { switch: label, covers, brief } = r.rule_words(&s.crew_approval_name(r))?;
    let (toggle_id, text_id) = (id.clone(), id.clone());
    let toggle = Switch::new(ui.rule_on.contains(&id))
        .label(format!("{label}. {covers}"))
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .disabled(busy)
        .build(t)
        .key(format!("crew-approval-rule-switch-{id}"))
        .on_press(aim.press(move |s| s.crew_approval_rule_toggle(&toggle_id)));
    // The small one stands in the middle of the label's first line, which is 20 high.
    let toggle = if phone { toggle } else { col().pt(2.0).child(toggle) };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .a11y_hidden()
        .child(text(label).font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0)).color(c.foreground).wrap())
        .child(muted(t, if phone { brief } else { covers }, phone).key(format!("crew-approval-rule-covers-{id}")))
        .on_press(aim.press(move |s| {
            if !s.crew_answer_out(&text_id) {
                s.crew_approval_rule_toggle(&text_id);
            }
        }));
    Some(row().key(format!("crew-approval-rule-{id}")).opacity(aim.opacity()).w_full().gap(10.0).items_start().min_h(if phone { 44.0 } else { 32.0 }).child(toggle).child(words))
}

/// The Edit field, and under it what a new text does not change. `inset` is how far that line goes in
/// to stand under the field's words.
fn edit_body(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, inset: f32) -> El {
    let note = finding::edit_note(t, r, phone).map(|note| note.px(inset));
    col().w_full().gap(8.0).child(edit_field(s, t, r, phone)).children(note)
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
        .placeholder("Write it the way you want it")
        .rows(6)
        .coarse(phone)
        .disabled(s.crew_answer_out(&id))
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

/// "Use my version", Cancel, and what the first does: the member gets the words, and nobody else.
/// Near the host's limit, how much room there is.
fn edit_foot(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, aim: &Aim) -> El {
    let ui = &s.crew_ui.approval;
    let id = r.request_id.clone();
    let busy = s.crew_answer_out(&id);
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Default };
    let (send_id, cancel_id) = (id.clone(), id.clone());
    let room = ui.edits.get(&id).and_then(|e| room_words(&e.text));
    let over = room.as_ref().is_some_and(|(_, over)| *over);
    let hint = room.map_or_else(
        || format!("Nothing goes out yet. {} gets this as your next message.", s.crew_approval_name(r)),
        |(words, _)| words,
    );
    let hint = muted(t, hint, phone).min_w(0.0).shrink();
    let hint = if over { hint.color(t.colors.destructive) } else { hint };
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            Button::new("Use my version")
                .size(size)
                .disabled(busy || over)
                .settling(aim.settles)
                .build(t)
                .key("crew-approval-edit-send")
                .on_press(aim.press(move |s| s.crew_approval_edit_submit(&send_id))),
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
        .child(hint.key("crew-approval-edit-hint"))
}

/// One of the other pending requests on Today: face, "Raka wants to post on Instagram", Look. On a
/// phone the whole row opens it (mockup 66), which leaves the title its room. What to check in it
/// stands behind the title, on a phone under it.
fn compact_row(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> El {
    let id = r.request_id.clone();
    let who = s.crew_approval_name(r);
    let look = format!("Look at {who}'s request");
    let asked = words(s, r);
    let title = match &asked.command {
        Some(command) => format!("{}: {command}", asked.title),
        None => asked.title,
    };
    let words = text(title.clone())
        .spans(vec![rune::Span::new(0, who.len()).weight(500.0)])
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, if phone { 22.0 } else { 20.0 }))
        .color(t.colors.foreground)
        .wrap()
        // Two lines of a small phone end before what it is for.
        .max_lines(if phone { 3 } else { 2 })
        .min_w(0.0);
    let check = r.check_short().map(|check| {
        let font = sans(if phone { 15.0 } else { 14.0 }, 400.0, if phone { 22.0 } else { 20.0 });
        text(check).font(font).color(t.colors.warning).single_line().key(format!("crew-approval-row-check-{id}"))
    });
    let said = match check {
        None => words.grow(1.0),
        Some(check) if phone => col().grow(1.0).min_w(0.0).child(words.w_full()).child(check),
        Some(check) => row().grow(1.0).min_w(0.0).gap(10.0).items_center().child(words.shrink()).child(check),
    };
    let line = row()
        .key(format!("crew-approval-row-{id}"))
        .w_full()
        .min_h(if phone { 52.0 } else { 36.0 })
        .py(4.0)
        .gap(if phone { 12.0 } else { 10.0 })
        .items_center()
        .child(face(s, t, r, if phone { 32.0 } else { 24.0 }))
        .child(said);
    let open = move |s: &mut State| s.crew_ui.approval.expanded = Some(id.clone());
    if phone {
        let chevron = icon(&i::CHEVRON_RIGHT, 16.0).color(t.colors.muted_foreground).a11y_hidden();
        return line
            .child(chevron)
            .role("button")
            .label(match r.check_short() {
                Some(check) => format!("{look}: {title}. {check}"),
                None => format!("{look}: {title}"),
            })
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

/// Where the words went that were being written when the request ended.
fn kept_words(s: &State, r: &ApprovalRequest, name: &str, place: Place) -> String {
    let group = s.chat_group(&r.session_id).filter(|_| s.crew.only_to_read(&r.session_id)).map(|group| &group.name);
    match (group, place) {
        (Some(group), _) => format!("Your version is in the message box of {group}"),
        (None, Place::Today) => format!("Your version is in the message box of {name}'s chat"),
        (None, _) => "Your version is in the message box".to_owned(),
    }
}

/// An answered request in one line: "Allowed to send · from your phone" and what it was, or why
/// it never reached the member. In a talk it is the mockup's folded row. A phone has two lines.
/// Under it, that a file was changed after the yes.
fn result_line(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, place: Place) -> El {
    let c = &t.colors;
    let id = r.request_id.clone();
    let name = s.crew_approval_name(r);
    let font = |weight: f32| sans(if phone { 15.0 } else { 12.0 }, weight, if phone { 20.0 } else { 16.0 });
    let failure = s.crew_ui.approvals.failure(r, &name);
    let failed = failure.is_some();
    let changed = r.changed_after_yes.as_ref().filter(|_| !failed);
    let went = !failed && (r.allowed() || r.state == RequestState::AutoAllowed);
    let line = failure.unwrap_or_else(|| r.outcome(&name, Some(s.crew_own_device())));
    // Whose version was still being written finds the words again.
    let line = if s.crew_ui.approval.kept.contains(&id) {
        format!("{}. {}", line.trim_end_matches('.'), kept_words(s, r, &name, place))
    } else {
        line
    };
    let asked = words(s, r).asked(&name);
    let asked = if place == Place::Today { format!("{name}: {asked}") } else { asked };
    let gap = if place == Place::Today { 8.0 } else { 10.0 };
    let mark = icon(if went { &i::CIRCLE_CHECK } else { &i::X }, 14.0).color(if failed { c.destructive } else { c.muted_foreground });
    let mut out = row()
        .key(format!("crew-approval-result-{id}"))
        .role(if failed || changed.is_some() { "alert" } else { "status" })
        .label(format!("{line}{} {asked}{}", if line.ends_with('.') { "" } else { ":" }, changed.map(|says| format!(". {says}")).unwrap_or_default()))
        .w_full()
        .min_h(if place == Place::Today { 32.0 } else { 40.0 })
        .py(6.0)
        .gap(gap)
        .items_center();
    if place != Place::Today {
        out = out.px(14.0).radius(10.0).fill(c.card).border(1.0, c.border);
    }
    let dismiss = || {
        let gone = id.clone();
        Button::new("Dismiss")
            .variant(ButtonVariant::Ghost)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .key(format!("crew-approval-dismiss-{id}"))
            .on_press(move |s: &mut State| s.crew_result_dismiss(&gone))
    };
    if failed {
        let (out, dismiss) = (out.child(mark), dismiss());
        let line = text(line).font(font(500.0)).color(c.destructive).wrap();
        return match super::approval_check::again(s, t, r, phone) {
            // Beside two buttons a phone leaves the words no room.
            Some(again) if phone => {
                let buttons = row().gap(8.0).child(again).child(dismiss);
                out.child(col().grow(1.0).min_w(0.0).gap(8.0).child(line.w_full()).child(buttons))
            }
            again => out.child(line.grow(1.0).min_w(0.0)).children(again).child(dismiss),
        };
    }
    let line = text(line).font(font(500.0)).color(c.foreground);
    let asked = text(asked).font(font(400.0)).color(c.muted_foreground).single_line().truncate();
    if let Some(says) = changed {
        let says = text(says.clone()).font(font(400.0)).color(c.warning).wrap().key(format!("crew-approval-changed-after-{id}"));
        let lines = col().grow(1.0).min_w(0.0).gap(2.0);
        if phone {
            // Beside "Dismiss" it would be a narrow column.
            let lines = lines.child(line.wrap()).child(asked.w_full());
            let head = row().w_full().gap(gap).items_center().child(mark).child(lines).child(dismiss().shrink_by(0.0));
            return out.child(col().grow(1.0).min_w(0.0).gap(2.0).child(head).child(says.w_full()));
        }
        return out.child(mark).child(lines.child(line.single_line().truncate()).child(asked.w_full()).child(says)).child(dismiss());
    }
    let out = out.child(mark);
    if phone {
        return out.child(col().grow(1.0).min_w(0.0).child(line.wrap()).child(asked.w_full()));
    }
    out.child(line.single_line()).child(asked.grow(1.0).min_w(0.0))
}
