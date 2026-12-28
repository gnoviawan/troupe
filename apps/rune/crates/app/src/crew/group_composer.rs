//! A group's composer: words and member names, no files, no agent and no modes. Names are pills
//! picked from the @ menu; who answers without one is under the field.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_room_words as words;
use model::crew_rooms::{self, MAX_MENTIONS};
use rune::{El, Key, KeyEvent, Mods, col, el, row, text, text_input};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::bubble::BUBBLE_TEXT;
use ui::composer::field::{Trigger, TriggerKind, trigger};
use ui::composer::view::{STOP, card_surface, phone_newline};
use ui::overlay::FieldMenu;
use ui::overlay::menu::{MENU_HIGHLIGHT, PANEL_PAD, PANEL_ROW_PX, PANEL_ROW_RADIUS, panel_label};
use ui::paint::pad;
use ui::pointer::TOUCH_TARGET;
use ui::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_XS, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_transcript::{column, portrait};
use super::rooms::GroupRoom;
use crate::State;

/// The @ menu at the caret.
struct Menu<'a> {
    trigger: Trigger,
    /// Who can be asked, in the group's order.
    inside: Vec<&'a CrewMemberView>,
    /// Crew members a mention does not reach here.
    outside: Vec<&'a CrewMemberView>,
    /// The message names as many people as it may.
    full: bool,
}

fn menu<'a>(s: &'a State, group: &CrewGroupView, room: &GroupRoom) -> Option<Menu<'a>> {
    let trigger = trigger(&room.draft).filter(|t| t.kind == TriggerKind::Mention)?;
    if room.dismissed == Some(trigger.range.start) {
        return None;
    }
    let mut named: Vec<&str> = room.draft.pills().map(|(_, id)| id).collect();
    named.sort_unstable();
    named.dedup();
    if named.len() >= MAX_MENTIONS {
        return Some(Menu { trigger, inside: Vec::new(), outside: Vec::new(), full: true });
    }
    let query = trigger.query.to_lowercase();
    let fits = |m: &&CrewMemberView| m.name.to_lowercase().contains(&query);
    let inside: Vec<_> = s.group_people(group).into_iter().filter(fits).collect();
    let outside: Vec<_> = s.crew.members.iter().filter(|m| !group.members.contains(&m.id)).filter(fits).collect();
    (!inside.is_empty() || !outside.is_empty()).then_some(Menu { trigger, inside, outside, full: false })
}

impl State {
    /// The field changed: the highlight starts over, and an @ that is gone may open again.
    pub(crate) fn group_draft_changed(&mut self, id: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        room.highlight = 0;
        room.error = None;
        let at = trigger(&room.draft).map(|t| t.range.start);
        room.dismissed = room.dismissed.filter(|dismissed| at == Some(*dismissed));
    }

    /// Put a member's name in place of the @ and what follows it.
    pub(crate) fn pick_group_mention(&mut self, group: &str, member: &str) {
        let Some(name) = self.crew.members.iter().find(|m| m.id == member).map(|m| m.name.clone()) else { return };
        let room = self.crew_ui.rooms.group_mut(group);
        let Some(at) = trigger(&room.draft).filter(|t| t.kind == TriggerKind::Mention) else { return };
        room.draft.undo_group(|edit| {
            edit.replace_with_pill(at.range, member.to_owned(), &name);
            edit.insert(" ");
        });
        self.group_draft_changed(group);
    }

    /// The @ menu's keys, before the field's own: move, pick, close.
    fn group_menu_key(&mut self, id: &str, key: &KeyEvent) -> bool {
        let Some(group) = self.shown_group(id) else { return false };
        let Some(room) = self.crew_ui.rooms.group(id) else { return false };
        let Some(menu) = menu(self, &group, room) else { return false };
        let (rows, start) = (menu.inside.len(), menu.trigger.range.start);
        let at = room.highlight.min(rows.saturating_sub(1));
        let picked = menu.inside.get(at).map(|m| m.id.clone());
        match key.key {
            Key::Down if rows > 0 => self.crew_ui.rooms.group_mut(id).highlight = (at + 1) % rows,
            Key::Up if rows > 0 => self.crew_ui.rooms.group_mut(id).highlight = (at + rows - 1) % rows,
            Key::Enter | Key::Tab if key.mods == Mods::default() => {
                let Some(picked) = picked else { return false };
                self.pick_group_mention(id, &picked);
            }
            Key::Escape => self.crew_ui.rooms.group_mut(id).dismissed = Some(start),
            _ => return false,
        }
        true
    }
}

/// Send, and show the end of the conversation, where the message lands.
fn send(s: &mut State, id: &str, tx: &mut rune::Tx) {
    if s.send_group_message(id) {
        tx.scroll_to_bottom(ui::chat::scroll_key(&crew_rooms::scope(id)));
    }
}

pub(super) fn view(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let c = &t.colors;
    let (message, mentions) = s.group_message(group);
    let blocked = s.group_send_blocked(group, &message, &mentions);
    let field = field(s, t, group, room, phone);
    let end = buttons(s, t, group, room, blocked.as_deref(), phone);
    // The host's refusal, else what keeps a written message from going. The foot already says who
    // may answer.
    let over = blocked.filter(|why| !why.is_empty() && (mentions.len() > MAX_MENTIONS || message.len() > crew_rooms::MAX_TEXT_BYTES));
    let error = room.error.clone().or(over).map(|why| {
        text(why)
            .key("crew-group-send-error")
            .role("alert")
            .font(sans(if phone { 14.0 } else { 12.0 }, 400.0, 18.0))
            .color(c.destructive)
            .wrap()
    });
    let card = if phone {
        col().gap(4.0).pl(16.0).pr(6.0).py(6.0).children(error).child(
            row().w_full().gap(8.0).items_end().child(field.grow(1.0).min_w(0.0).my(6.0)).child(end),
        )
    } else {
        col()
            .child(pad(col().w_full().child(field), [14.0, 16.0, 4.0, 16.0]))
            .children(error.map(|error| pad(row().w_full(), [4.0, 16.0, 4.0, 16.0]).child(error.grow(1.0).min_w(0.0))))
            .child(pad(row().w_full(), [4.0, 8.0, 8.0, 8.0]).child(end))
    };
    let busy = s.running_group_request(&group.id).is_some();
    let card = card_surface(t, s.group_field(&group.id), busy, card.key("crew-group-composer-card").w_full());
    let lead = s.group_lead(group);
    let paused = s.crew.paused_at(crate::ids::now_ms() as u64);
    // A phone has no line to spare for what goes without saying.
    let foot = (!phone || lead.is_none() || paused).then(|| {
        row()
            .key("crew-group-foot")
            .w_full()
            .min_h(if phone { 36.0 } else { 32.0 })
            .px(if phone { 2.0 } else { 6.0 })
            .gap(6.0)
            .items_center()
            .children(lead.filter(|_| !paused).map(|m| super::member_view::avatar(s, m, 16.0, ui::crew_face::Motion::Still)))
            .child(
                text(words::foot(lead.map(|m| m.name.as_str()), paused))
                    .font(if phone { TEXT_TOUCH } else { TEXT_XS })
                    .color(c.muted_foreground)
                    .wrap()
                    .min_w(0.0),
            )
    });
    let stack = col().key("crew-group-composer").w_full().gap(if phone { 4.0 } else { 6.0 }).child(card).children(foot);
    col()
        .w_full()
        .items_center()
        .px(if phone { 12.0 } else { 24.0 })
        .pb(if phone { 12.0 } else { 18.0 })
        .child(col().w_full().max_w(column(s)).children(menu(s, group, room).map(|menu| mention_menu(s, t, group, room, menu, phone))).child(stack))
}

fn field(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let c = &t.colors;
    let faces: BTreeMap<String, rune::Pixels> =
        s.crew.members.iter().filter_map(|m| Some((m.id.clone(), portrait(s, m)?))).collect();
    let style = ui::mention_pill(t);
    let placeholder =
        if phone { format!("Message {}", group.name) } else { format!("Message {} · @ to ask someone", group.name) };
    let id = || group.id.clone();
    let (edited, changed, keys, submit) = (id(), id(), id(), id());
    let input = text_input(&room.draft, if phone { TEXT_BASE } else { BUBBLE_TEXT })
        .key(s.group_field(&group.id))
        .label(format!("Message {}", group.name))
        .placeholder(placeholder, c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .pill_style(move |_| style)
        .pill_image(move |id| faces.get(id).cloned())
        .on_edit_menu(move |s: &mut State| s.group_draft(&edited))
        .on_input_change(move |s: &mut State, _: &mut rune::Tx| s.group_draft_changed(&changed))
        .on_input_key(move |s: &mut State, key: &KeyEvent, _: &mut rune::Tx| {
            if s.group_menu_key(&keys, key) {
                return true;
            }
            if phone && phone_newline(key) {
                // A soft keyboard has no Shift+Return, so only Send sends.
                let shifted = KeyEvent { key: Key::Enter, mods: Mods { shift: true, ..key.mods } };
                s.group_draft(&keys).key_in(&shifted, None);
                s.group_draft_changed(&keys);
                return true;
            }
            false
        })
        .on_submit(move |s: &mut State, tx: &mut rune::Tx| send(s, &submit, tx));
    // An empty field keeps its hint on one line.
    let input = if room.draft.text.is_empty() { input.nowrap() } else { input };
    rune::auto_grow(input, 1, 8).min_h(24.0).max_h(if phone { 120.0 } else { 22.75 * 6.0 })
}

/// Stop while the last message is worked on, and Send. With nothing written, Stop is alone.
fn buttons(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, blocked: Option<&str>, phone: bool) -> El {
    let (side, reach) = if phone { (36.0, TOUCH_TARGET) } else { (32.0, 32.0) };
    let running = s.running_group_request(&group.id);
    let nothing = room.draft.text.trim().is_empty();
    let stop = running.as_ref().map(|request| {
        let id = group.id.clone();
        Button::icon_only(&STOP, "Stop what they are doing", ButtonSize::IconSm)
            .variant(if nothing { ButtonVariant::Composer } else { ButtonVariant::Secondary })
            .disabled(s.stopping_group_request(request))
            .side(side)
            .reach(reach)
            .glyph(12.0)
            .build(t)
            .key("crew-group-stop-all")
            .on_press(move |s: &mut State| s.stop_group_request(&id))
    });
    let send_it = (stop.is_none() || !nothing).then(|| {
        let id = group.id.clone();
        let button = Button::icon_only(&i::ARROW_UP, "Send message", ButtonSize::IconSm)
            .variant(ButtonVariant::Composer)
            .disabled(blocked.is_some() || room.is_sending())
            .side(side)
            .reach(reach)
            .glyph(if phone { 20.0 } else { 18.0 })
            .build(t)
            .key("crew-group-send")
            .on_press(move |s: &mut State, tx: &mut rune::Tx| send(s, &id, tx));
        match blocked.filter(|why| !why.is_empty()) {
            Some(why) => button.help(why.to_owned()),
            None => button,
        }
    });
    let row = row().key("crew-group-buttons").gap(8.0).items_center().justify_end().children(stop).children(send_it);
    if phone { row } else { row.w_full() }
}

/// The group's members with their jobs, then the rest of the crew, who a mention does not reach.
fn mention_menu(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, menu: Menu<'_>, phone: bool) -> El {
    let c = &t.colors;
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let line = |m: &CrewMemberView, side: String| {
        row()
            .key(format!("crew-group-mention-member-{}", m.id))
            .role("option")
            .w_full()
            .min_h(if phone { 44.0 } else { 32.0 })
            .px(PANEL_ROW_PX)
            .gap(10.0)
            .items_center()
            .radius(PANEL_ROW_RADIUS)
            .child(super::member_view::avatar(s, m, 20.0, ui::crew_face::Motion::Still))
            .child(text(m.name.clone()).font(font).color(c.foreground).single_line().truncate().shrink().min_w(0.0))
            .child(el().grow(1.0))
            .child(text(side).font(font).color(c.muted_foreground).single_line().truncate().min_w(0.0))
    };
    let at = room.highlight.min(menu.inside.len().saturating_sub(1));
    let mut list = col()
        .key("crew-group-mention-list")
        .w_full()
        .max_h(256.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(panel_label(t, "Crew".to_owned(), phone));
    if menu.full {
        let words = format!("A message can mention {MAX_MENTIONS} people.");
        list = list.child(
            text(words).key("crew-group-mention-full").role("status").font(font).color(c.muted_foreground).wrap().px(PANEL_ROW_PX).py(6.0),
        );
    }
    for (n, m) in menu.inside.iter().enumerate() {
        let (field, group, member) = (s.group_field(&group.id), group.id.clone(), m.id.clone());
        let row = line(m, m.job.clone())
            .label(m.name.clone())
            .a11y_selected(n == at)
            .hover(c.foreground.alpha(MENU_HIGHLIGHT))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                s.pick_group_mention(&group, &member);
                tx.focus(field.clone(), false);
            });
        list = list.child(if n == at { row.fill(c.foreground.alpha(MENU_HIGHLIGHT)) } else { row });
    }
    for m in &menu.outside {
        let side = if m.job.is_empty() { "not in this group".to_owned() } else { format!("{} · not in this group", m.job) };
        list = list.child(line(m, side).label(format!("{}, not in this group", m.name)).disabled(true).opacity(0.5));
    }
    let surface = ui::overlay::popover_surface(
        t,
        col().key("crew-group-mention-menu").role("listbox").label("Who to ask").padding(PANEL_PAD).child(list.thin_bar(t)),
        12.0,
    );
    let surface = if phone {
        surface.pin(Some(0.0), None, Some(0.0), Some(12.0))
    } else {
        surface.w(280.0).pin(Some(0.0), None, None, Some(12.0))
    };
    // A row of no height over the card, so the menu covers the conversation and moves nothing.
    row().key("crew-group-mention-anchor").w_full().h(0.0).child(surface)
}
