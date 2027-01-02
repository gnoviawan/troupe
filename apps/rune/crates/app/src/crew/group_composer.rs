//! A group's message box: words, member names and files (`group_files`), and no `/`. Names are
//! pills picked from the @ menu. The line under the words follows the draft and says who gets it.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use model::crew_box_words as words;
use model::crew_group_files::MAX_FILES;
use model::crew_groups::CrewGroupView;
use model::crew_hearing::Hears;
use model::crew_places::Seat;
use model::crew_rooms::{self, MAX_MENTIONS, Turn, TurnState};
use rune::{El, Key, KeyEvent, Mods, col, el, row, text, text_input};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::base::bubble::BUBBLE_TEXT;
use ui::composer::attach::is_image_mime;
use ui::composer::field::{Trigger, TriggerKind, trigger};
use ui::composer::talk::{MessageBox, RADIUS, Strip, message_box, page_box, plus};
use ui::composer::view::{history_hint, phone_newline};
use ui::composer::guess_mime_type;
use ui::overlay::FieldMenu;
use ui::overlay::menu::{MENU_HIGHLIGHT, PANEL_PAD, PANEL_ROW_PX, PANEL_ROW_RADIUS, panel_label};
use ui::pointer::TOUCH_TARGET;
use ui::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_file_view;
use super::group_transcript::portrait;
use super::group_turn::at_work;
use super::rooms::GroupRoom;
use super::take_back::{self, LastMessage};
use super::talk::Look;
use crate::State;
use crate::chat_docks;
use crate::composer::Host;

/// How many chats besides their own a teammate works in at once (`who_first` on the host).
const MOST_AT_ONCE: usize = 2;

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
    let trigger = trigger(&room.draft, false).filter(|t| t.kind == TriggerKind::Mention)?;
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
        room.note = None;
        room.end_stale_browse();
        // The saved draft is not here yet: it does not come back over this one.
        room.saved.touched |= room.saved.reading || room.saved.unread;
        let at = trigger(&room.draft, false).map(|t| t.range.start);
        room.dismissed = room.dismissed.filter(|dismissed| at == Some(*dismissed));
    }

    /// Put a member's name in place of the @ and what follows it.
    pub(crate) fn pick_group_mention(&mut self, group: &str, member: &str) {
        let Some(name) = self.crew.members.iter().find(|m| m.id == member).map(|m| m.name.clone()) else { return };
        let room = self.crew_ui.rooms.group_mut(group);
        let Some(at) = trigger(&room.draft, false).filter(|t| t.kind == TriggerKind::Mention) else { return };
        room.draft.undo_group(|edit| {
            edit.replace_with_pill(at.range, member.to_owned(), &name);
            edit.insert(" ");
        });
        self.group_draft_changed(group);
    }

    pub(super) fn group_menu_open(&self, id: &str) -> bool {
        let shown = self.shown_group(id).zip(self.crew_ui.rooms.group(id));
        shown.is_some_and(|(group, room)| menu(self, &group, room).is_some())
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

/// Whether these words are the name or the path of one picture and nothing else.
fn is_picture_name(words: &str) -> bool {
    let words = words.trim();
    let name = words.rsplit(['/', '\\']).next().unwrap_or(words);
    !words.contains('\n') && is_image_mime(guess_mime_type(name))
}

/// Whether a paste is a file and not words. A copied table brings a picture of itself along: its words
/// are what is wanted. A copied picture can bring its file name along, which is not.
pub(super) fn brings_only_a_file(content: &rune::ClipboardContent) -> bool {
    let words = content.text();
    let is_picture = content.image().is_some() && (words.trim().is_empty() || is_picture_name(words));
    !content.files().is_empty() || is_picture
}

/// Send, and show the end of the conversation, where the message lands.
fn send(s: &mut State, id: &str, tx: &mut rune::Tx) {
    if !s.group_send_was_stop(id) && s.send_group_message(id) {
        tx.scroll_to_bottom_instant(ui::chat::scroll_key(&crew_rooms::scope(id)));
    }
}

pub(super) fn view(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let (message, mentions) = s.group_letter(group);
    let blocked = s.group_send_blocked(group, &message, &mentions);
    let host = Host::Group(group.id.clone());
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    let nothing = room.draft.text.trim().is_empty() && s.group_attachments(&group.id).is_empty();
    let (files, mut layer) = group_file_view::staged(s, t, room, &host, phone);
    let look = Look::of(s, t, phone);
    // A desktop in Code has the box of its other chats, and a phone the tray of Crew.
    let on_page = look.code && !phone;
    let parts = MessageBox {
        key: "crew-group-composer".to_owned(),
        field_key: s.group_field(&group.id),
        phone,
        one_row: (phone || on_page && !look.narrow) && room.draft.text.is_empty() && !room.has_offer() && files.is_none(),
        busy: room.last_message() == Some(LastMessage::Stop),
        files,
        above: above(s, t, group, room, phone),
        field: field(s, t, group, room, phone),
        start: Some(add(s, t, group, phone, &mut layer)),
        end: buttons(s, t, group, room, blocked.as_deref(), nothing, phone),
        strip: strip(s, group, room, (message.as_str(), mentions.as_slice()), blocked, phone),
    };
    let (boxed, corner) = if on_page { (page_box(t, parts, look.narrow), ui::composer::view::RADIUS) } else { (message_box(t, parts), RADIUS) };
    let boxed = group_file_view::drop_target(s, t, room.room.takes_files, &host, boxed, corner, layer);
    let (over, under) = match phone {
        _ if on_page => chat_docks::EDGES,
        true => (0.0, 12.0),
        false => (0.0, 18.0),
    };
    let menu = menu(s, group, room).map(|menu| mention_menu(s, t, group, room, menu, phone));
    col()
        .w_full()
        .items_center()
        .px(look.box_side())
        .pt(over)
        .pb(under)
        .child(col().w_full().max_w(look.column()).children(menu).child(boxed))
}

/// Which earlier message shows, or else the words that are offered, whether the message begins a new
/// topic, and what it answers.
fn above(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> Option<El> {
    let earlier = room.history_position().map(|at| history_hint(t, "crew-group", at));
    let first = earlier.or_else(|| room.has_offer().then(|| take_back::offered(t, &group.id, room, phone)));
    match (first, super::new_topic::strips(s, t, &Host::Group(group.id.clone()), phone)) {
        (Some(first), Some(strips)) => Some(col().w_full().child(first).child(strips)),
        (first, strips) => first.or(strips),
    }
}

/// Who gets the draft as it is now, or what keeps it from going.
fn strip(s: &State, group: &CrewGroupView, room: &GroupRoom, (message, mentions): (&str, &[String]), blocked: Option<String>, phone: bool) -> Strip {
    let line = |words: String, failed: bool| Strip { key: "crew-group-foot".to_owned(), words, failed, ..Strip::default() };
    let fit = |strip: Strip, short: String| if phone { strip.on_phone(short, super::message_box::phone_width()) } else { strip };
    if let Some(why) = &room.error {
        return line(why.clone(), true);
    }
    if let Some(files) = room.sending_files() {
        return line(files, false);
    }
    let is_refused = blocked.as_deref() == Some(words::ONLY_WORDS);
    let too_many = s.group_files_for_next(&group.id) > MAX_FILES;
    let over = is_refused || too_many || mentions.len() > MAX_MENTIONS || message.len() > crew_rooms::MAX_TEXT_BYTES;
    if let Some(why) = blocked.filter(|_| over) {
        return line(why, true);
    }
    if let Some(note) = room.note {
        return line(note.to_owned(), false);
    }
    if let Some(LastMessage::StopAndEdit(read_by)) = room.last_message() {
        let read_by: Vec<&str> = read_by.iter().map(String::as_str).collect();
        return fit(line(words::stays(&read_by), false), words::stays_short(&read_by));
    }
    let named: Vec<&CrewMemberView> = mentions.iter().filter_map(|id| s.crew.members.iter().find(|m| m.id == *id)).collect();
    let lead = s.group_lead(group);
    let hears = Hears::of(group, lead.map(|m| m.name.as_str()));
    let paused = s.crew.paused_at(crate::ids::now_ms() as u64);
    let to_all = named.is_empty() && hears == Hears::Everyone && !paused;
    let who: Vec<&CrewMemberView> = match hears {
        _ if !named.is_empty() => named.clone(),
        Hears::Everyone if to_all => group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id)).collect(),
        Hears::Everyone | Hears::Lead(_) | Hears::Nobody => lead.into_iter().collect(),
    };
    // Who only reads the last message has done so by the time that the next one goes.
    let (reads, runs): (Vec<&Turn>, Vec<&Turn>) =
        room.room.turns().filter(|turn| turn.state == TurnState::Running).partition(|turn| at_work::only_reads(s, room, turn));
    let reads: Vec<&str> = reads.iter().filter_map(|turn| turn.chat_id.as_deref()).collect();
    let works = |m: &CrewMemberView| runs.iter().any(|turn| turn.member_id == m.id) || takes_no_more(s, m, &reads);
    let names = |of: &[&CrewMemberView]| of.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let busy: Vec<&CrewMemberView> = who.iter().copied().filter(|m| works(m) || to_all && m.paused).collect();
    let (named, busy) = (names(&named), names(&busy));
    let named: Vec<&str> = named.iter().map(String::as_str).collect();
    let busy: Vec<&str> = busy.iter().map(String::as_str).collect();
    let strip = Strip {
        faces: who.iter().take(3).map(|m| super::member_view::avatar(s, m, 16.0, ui::crew_face::Motion::Still)).collect(),
        ..line(words::group(&named, hears, &busy, paused), false)
    };
    fit(strip, words::group_short(&named, hears, &busy, paused))
}

/// Whether the host lets `m` start nothing more in a group now. Their own chat holds that up only
/// for who does one thing at a time, and so does a chat that waits for the user. On an older host
/// that is everybody. In the chats of `reads` they only read a message.
fn takes_no_more(s: &State, m: &CrewMemberView, reads: &[&str]) -> bool {
    let one = m.one_at_a_time() != Some(false);
    let works = |seat: &Seat<'_>| {
        s.chat_turn_busy(seat.chat) && (one || !(seat.is_personal() || s.chat_needs_you(seat.chat, false)))
    };
    let its = s.crew.seats().filter(|seat| seat.member.is_some_and(|member| member.id == m.id) && !reads.contains(&seat.chat));
    its.filter(works).count() >= if one { 1 } else { MOST_AT_ONCE }
}

/// "+", as in a teammate's box.
fn add(s: &State, t: &'static Tokens, group: &CrewGroupView, phone: bool, layer: &mut Vec<El>) -> El {
    let id = group.id.clone();
    let open = s.draft(&Host::Group(id.clone())).is_some_and(|draft| draft.add_open);
    let skills = s.box_skills(&Host::Group(id.clone()));
    let label = if skills.any { "Add to chat" } else { "Add files or photos" };
    let button = plus(t, label, phone, open).build(t).key("crew-group-add");
    if skills.any && !phone {
        return s.group_add_menu(t, &id, &skills, button, layer);
    }
    button.on_press(move |s: &mut State, tx: &mut rune::Tx| s.add_group_files(&id, phone, tx))
}

fn field(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, phone: bool) -> El {
    let c = &t.colors;
    let faces: BTreeMap<String, rune::Pixels> =
        s.crew.members.iter().filter_map(|m| Some((m.id.clone(), portrait(s, m)?))).collect();
    let style = ui::mention_pill(t);
    let placeholder =
        if phone { format!("Message {}", group.name) } else { format!("Message {} · @ to ask someone", group.name) };
    let id = || group.id.clone();
    let (edited, changed, keys, submit, pasted) = (id(), id(), id(), id(), id());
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
        .on_input_paste(move |s: &mut State, content: &rune::ClipboardContent, _: &mut rune::Tx| {
            let only_file = brings_only_a_file(content);
            if only_file {
                s.composer_paste(&Host::Group(pasted.clone()), content);
            }
            only_file
        })
        .on_input_key(move |s: &mut State, key: &KeyEvent, tx: &mut rune::Tx| {
            // A phone's keyboard has no arrows.
            if !phone && s.group_history_key(&keys, key, tx) {
                return true;
            }
            if s.group_menu_key(&keys, key) || s.strips_escape(&Host::Group(keys.clone()), key) {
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
    // An empty field keeps its hint on one line. A word longer than the line, a link say, breaks.
    let input = if room.draft.text.is_empty() { input.nowrap() } else { input.wrap_anywhere() };
    let input = rune::auto_grow(input, 1, 8).min_h(24.0).max_h(if phone { 120.0 } else { 22.75 * 6.0 });
    // A press anywhere around the words types.
    let focus = s.group_field(&group.id);
    row()
        .key("crew-group-words")
        .w_full()
        .cursor(rune::Cursor::Text)
        .child(col().grow(1.0).min_w(0.0).child(input))
        .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.focus(focus.clone(), false))
}

/// What can be done with the last message while it waits or is worked on, and Send. With nothing
/// written, the first is alone. While files go out there is only Stop, for those.
fn buttons(s: &State, t: &'static Tokens, group: &CrewGroupView, room: &GroupRoom, blocked: Option<&str>, nothing: bool, phone: bool) -> El {
    let (side, reach) = if phone { (36.0, TOUCH_TARGET) } else { (32.0, 32.0) };
    if room.can_stop_sending() {
        let id = group.id.clone();
        let stop = Button::icon_only(&ui::composer::view::STOP, model::crew_group_files::STOP, ButtonSize::IconSm)
            .variant(ButtonVariant::Composer)
            .side(side)
            .reach(reach)
            .glyph(12.0)
            .build(t)
            .key("crew-group-stop-files")
            .on_press(move |s: &mut State| s.stop_group_files(&id));
        return row().key("crew-group-buttons").gap(8.0).items_center().child(stop);
    }
    let stop = room.last_message().map(|does| take_back::button(s, t, &group.id, does, nothing, phone));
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
    row().key("crew-group-buttons").gap(8.0).items_center().children(stop).children(send_it)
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
