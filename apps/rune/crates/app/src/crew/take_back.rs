//! Taking the last message of a group back, and what becomes of its words. The host decides:
//! while nobody has read the message it leaves the group everywhere, and else it stays and only
//! the work on it can be stopped. Either way the words are back in the box, or offered over it
//! when something else is being written.
//!
//! The host forgets the text with the message, so it is in this device's store before the host is
//! asked (`group_drafts`). An app that ends in between finds out from the conversation, the next
//! time it is open: the words of a message that is gone are offered.

use model::crew_box_words as words;
use model::crew_group_files::{self as files, ADD_AGAIN};
use model::crew_rooms::Message;
use model::crew_via::split;
use rune::{row, text, El};
use serde_json::{json, Value};
use theme::icons as i;
use theme::Tokens;
use troupe_protocol::ws::WsError;
use ui::composer::Attachment;
use ui::pointer::TOUCH_TARGET;
use ui::type_::{TEXT_TOUCH, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_drafts::{append, fill};
use super::group_outbox::send_payload;
use super::rooms::{unknown, words as refusal, Act, GroupRoom, RoomCall, NOT_ANSWERED};
use super::routine_commands::fingerprint;
use crate::sync::CLOSED;
use crate::State;

const TAKE_BACK: &str = "crew_message_take_back";
const REFUSED: &str = "Could not take it back";

/// The message whose words somebody wants, until the host answers.
pub(super) struct Taking {
    pub(super) id: String,
    pub(super) words: String,
    /// It has files, which the host deletes with it.
    pub(super) files: bool,
    /// A new topic began with it.
    pub(super) new_topic: bool,
    /// What an AI wrote of its words.
    pub(super) from_ai: Option<String>,
    answer: Answer,
}

/// [`Taking`] as the saved draft has it.
pub(super) struct Saved {
    pub(super) id: String,
    pub(super) words: String,
    pub(super) has_files: bool,
    pub(super) new_topic: bool,
    pub(super) from_ai: Option<String>,
}

/// The host's answer about [`Taking`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The host is not asked before the group's saved draft is read, because only then the words
    /// can be saved. `stops` when the press was on "Stop and edit".
    Held { stops: bool },
    Awaited,
    /// The link dropped first. The next page of the conversation tells what became of it.
    Lost,
    /// The app ended first, and it is told in the same way.
    Missed,
}

/// The message that somebody has read, as the host said.
pub(super) struct Kept {
    id: String,
    /// The names of who has it.
    read_by: Vec<String>,
}

/// What the button for the last message does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LastMessage {
    /// Somebody works on it.
    Stop,
    /// Nobody has read it, so it can leave the group.
    TakeBack,
    /// It stays, because these have read it, or nobody when the computer cannot take one back. The
    /// words come back once the work on it stops.
    StopAndEdit(Vec<String>),
}

impl GroupRoom {
    /// Offer `words` over the field, under what is offered there already. A message answers one other,
    /// so what the first one answers stays, and what the next one does not. With `new_topic` they still
    /// begin one when they are put back.
    pub(super) fn offer(&mut self, words: &str, new_topic: bool) {
        self.back_topic |= new_topic;
        if words.is_empty() {
            return;
        }
        let Some(before) = self.back.take() else {
            self.back = Some(words.to_owned());
            return;
        };
        let (reply, first) = split(&before);
        let next = split(words).1;
        let typed = [first, next].into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n");
        self.back = Some(reply.map_or_else(|| typed.clone(), |reply| reply.over(&typed)));
    }

    /// A message is back that is not in the field.
    pub(super) fn has_offer(&self) -> bool {
        self.back.is_some() || !self.back_files.is_empty()
    }

    /// The offered message is not wanted.
    fn leave_out(&mut self) {
        self.back = None;
        self.back_topic = false;
        self.back_files.clear();
        self.note = self.note.filter(|note| *note != ADD_AGAIN);
        self.forget_ai_words();
    }

    /// The link was replaced under a press that waits for the saved draft. The person presses
    /// again: nothing goes out by itself on the new link.
    pub(super) fn relink_take_back(&mut self) {
        if let Some(taking) = &mut self.taking
            && matches!(taking.answer, Answer::Held { .. })
        {
            taking.answer = Answer::Lost;
        }
    }

    /// None when nothing waits and nobody works.
    pub(super) fn last_message(&self) -> Option<LastMessage> {
        let request = self.room.running_request()?;
        if let Some(kept) = self.kept.as_ref().filter(|kept| kept.id == request) {
            return Some(LastMessage::StopAndEdit(kept.read_by.clone()));
        }
        Some(match self.room.unread_request() {
            // Nobody typed it, so there is nothing to give back.
            Some(message) if message.routine.is_some() => LastMessage::Stop,
            Some(_) if self.room.can_take_back => LastMessage::TakeBack,
            Some(_) => LastMessage::StopAndEdit(Vec::new()),
            None => LastMessage::Stop,
        })
    }
}

fn payload(group: &str, message: &str) -> Value {
    json!({"groupId": group, "messageId": message})
}

impl State {
    /// The button for the last message was pressed when it said `pressed`. What it is at by now
    /// is for the host to say.
    pub(super) fn press_last_message(&mut self, id: &str, pressed: &LastMessage) {
        let Some(request) = self.running_group_request(id) else {
            return;
        };
        if self.groups_locked().is_some() || self.last_message_busy(id, &request) {
            return;
        }
        if *pressed == LastMessage::Stop {
            self.room_command(
                Act::Stop.kind(),
                json!({"requestId": request}),
                RoomCall::Act(id.to_owned(), Act::Stop),
            );
            return;
        }
        let stops = *pressed != LastMessage::TakeBack;
        let room = self.crew_ui.rooms.group_mut(id);
        let message = room.room.message(&request).cloned();
        let words = message.as_ref().map(|message| self.words_for_box(id, message)).unwrap_or_default();
        let room = self.crew_ui.rooms.group_mut(id);
        let held = message.is_some() && room.saved.reading;
        room.taking = message.map(|message| Taking {
            id: request.clone(),
            words,
            from_ai: message.of_ai().then(|| split(&message.text).1.to_owned()),
            files: !message.files.is_empty(),
            // A message that stays keeps its line.
            new_topic: message.new_topic && !stops,
            answer: if held {
                Answer::Held { stops }
            } else {
                Answer::Awaited
            },
        });
        if !held {
            self.ask_last_message(id, &request, stops);
        }
    }

    /// Save the words, then ask the host for the message or to stop the work on it.
    fn ask_last_message(&mut self, id: &str, request: &str, stops: bool) {
        self.group_draft_save_now(id);
        if stops {
            self.room_command(
                Act::StopAndEdit.kind(),
                json!({"requestId": request}),
                RoomCall::Act(id.to_owned(), Act::StopAndEdit),
            );
        } else {
            let call = RoomCall::TakeBack {
                group: id.to_owned(),
                message: request.to_owned(),
            };
            self.room_command(TAKE_BACK, payload(id, request), call);
        }
    }

    /// The saved draft was asked for and is not on its way any more, so a press that waited for it
    /// goes on. After a lost link it does not: the next page says what became of the message.
    pub(super) fn ask_held_take_back(&mut self, id: &str, closed: bool) {
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else {
            return;
        };
        if room.saved.reading {
            return;
        }
        if closed {
            room.relink_take_back();
            return;
        }
        let Some(taking) = &mut room.taking else {
            return;
        };
        let Answer::Held { stops } = taking.answer else {
            return;
        };
        taking.answer = Answer::Awaited;
        let request = taking.id.clone();
        self.ask_last_message(id, &request, stops);
    }

    /// The host is asked about the last message, or will be, and has not answered yet.
    pub(super) fn last_message_busy(&self, id: &str, request: &str) -> bool {
        let rooms = &self.crew_ui.rooms;
        let taking = rooms.group(id).and_then(|room| room.taking.as_ref());
        let held = |taking: &Taking| {
            taking.id == request && matches!(taking.answer, Answer::Held { .. })
        };
        taking.is_some_and(held)
            || rooms.busy(Act::Stop.kind(), &json!({"requestId": request}))
            || rooms.busy(TAKE_BACK, &payload(id, request))
    }

    /// The host's answer about `message`.
    pub(super) fn take_back_answered(
        &mut self,
        id: &str,
        message: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        let room = self.crew_ui.rooms.group_mut(id);
        match result {
            Ok(value) => {
                let value = value.unwrap_or_default();
                if value.get("takenBack").and_then(Value::as_bool) == Some(true) {
                    let gone = room.room.taken_back(message);
                    self.messages_gone(id, gone.into_iter().collect());
                    self.give_words_back(id);
                    return;
                }
                let read_by = self.readers(&value);
                let room = self.crew_ui.rooms.group_mut(id);
                room.taking = None;
                room.kept = Some(Kept {
                    id: message.to_owned(),
                    read_by,
                });
            }
            Err(e) if e.code == CLOSED => {
                if let Some(taking) = &mut room.taking {
                    taking.answer = Answer::Lost;
                }
            }
            Err(e) => {
                room.taking = None;
                room.room.can_take_back &= !unknown(&e);
                self.note_view_only(&e);
                self.toast_error(REFUSED, &refusal(&e));
            }
        }
    }

    /// Who has read the message, by the name they have now.
    fn readers(&self, value: &Value) -> Vec<String> {
        let rows = value
            .get("readBy")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        rows.filter_map(|row| {
            let id = row.get("memberId").and_then(Value::as_str)?;
            let member = self
                .crew
                .members
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.name.clone());
            member.or_else(|| Some(row.get("memberName")?.as_str()?.to_owned()))
        })
        .collect()
    }

    /// The host did what was asked, so the words are free to be changed.
    pub(super) fn give_words_back(&mut self, id: &str) {
        if let Some(taking) = self.crew_ui.rooms.group_mut(id).taking.take() {
            self.put_group_message_back(id, &taking);
        }
    }

    /// These messages left the group, taken back here or on another device. The words of the one
    /// that was asked back here return.
    pub(super) fn messages_gone(&mut self, id: &str, gone: Vec<Message>) {
        for message in gone {
            log::info!("[crew.rooms] a message of group {id} was taken back");
            let files: Vec<String> = message.files.iter().map(|file| file.id.clone()).collect();
            // The same words again are a new message, also when the first send was never answered. The
            // host can have posted one that was to begin a topic without the mark.
            for new_topic in [false, true] {
                let sent = send_payload(id, &message.text, &message.mentions, &files, new_topic, message.of_ai());
                self.crew_ui.rooms.commands.remove(&fingerprint("crew_group_send", &sent));
            }
            let room = self.crew_ui.rooms.group_mut(id);
            if room.outbox.forget(&files) {
                room.stop_sending(words::TAKEN_ELSEWHERE.to_owned());
            }
            if let Some(taking) = room.taking.take_if(|taking| taking.id == message.id) {
                self.put_group_message_back(id, &taking);
            }
        }
    }

    /// The conversation was read again after the link dropped or the app ended. A message that was
    /// asked back and is still there was not taken back, and has its words. Those of any other are
    /// offered.
    pub(super) fn settle_take_back(&mut self, id: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        let Some(taking) = room
            .taking
            .take_if(|taking| matches!(taking.answer, Answer::Lost | Answer::Missed))
        else {
            return;
        };
        if room.room.message(&taking.id).is_none() {
            self.offer_message(id, &taking);
        } else if taking.answer == Answer::Lost {
            self.toast_error(REFUSED, NOT_ANSWERED);
        }
    }

    /// The saved draft has the words of `message`, which was asked back when the app ended.
    pub(super) fn take_back_missed(&mut self, id: &str, saved: Saved) {
        let Saved { id: message, words, has_files, new_topic, from_ai } = saved;
        let room = self.crew_ui.rooms.group_mut(id);
        if let Some(taking) = &room.taking {
            // Another message was asked back since. The older words have no other place.
            if taking.id != message && room.room.message(&message).is_none() {
                room.from_ai.extend(from_ai);
                room.offer(&words, new_topic);
                if has_files {
                    room.note = Some(ADD_AGAIN);
                }
            }
            return;
        }
        room.taking = Some(Taking {
            id: message,
            words,
            files: has_files,
            new_topic,
            from_ai,
            answer: Answer::Missed,
        });
        if room.fresh {
            self.settle_take_back(id);
        }
    }

    /// Words as the field shows them, with the names of who is in the group as pills.
    fn with_names(
        &self,
        id: &str,
        words: &str,
    ) -> Option<(String, Vec<(std::ops::Range<usize>, String)>)> {
        let group = self.shown_group(id)?;
        let (text, names) = model::crew_mentions::shown(words, &self.group_people(&group));
        Some((
            text,
            names
                .into_iter()
                .map(|(at, m)| (at, m.id.clone()))
                .collect(),
        ))
    }

    /// Words that a card sent and the host refused come back as those of a message do. An AI wrote
    /// `from_ai` of them.
    pub(super) fn give_press_back(&mut self, id: &str, words: String, from_ai: String) {
        let taking = Taking { id: String::new(), words, files: false, new_topic: false, from_ai: Some(from_ai), answer: Answer::Awaited };
        self.put_group_message_back(id, &taking);
    }

    /// The words and files of the last message return to an empty box, with what it answers and the
    /// new topic that it began. Over another message that is being made they are offered, and so they
    /// are while nobody knows what is saved for the field.
    fn put_group_message_back(&mut self, id: &str, taking: &Taking) {
        let (reply, typed) = self.split_group_reply(id, &taking.words);
        let Some((text, names)) = self.with_names(id, typed) else {
            return;
        };
        let has_files = !self.group_attachments(id).is_empty();
        let room = self.crew_ui.rooms.group_mut(id);
        if has_files || !room.draft.text.trim().is_empty() || room.reply.is_some() || !room.draft_is_read() {
            self.offer_message(id, taking);
            return;
        }
        fill(&mut room.draft, &text, &names);
        room.from_ai.extend(taking.from_ai.clone());
        room.reply = reply;
        room.new_topic |= taking.new_topic;
        self.group_draft_changed(id);
        let files = self.files_of_taken(id, taking);
        self.put_group_files_back(id, files);
    }

    /// Offer a message over the field, its files with its words.
    fn offer_message(&mut self, id: &str, taking: &Taking) {
        let files = self.files_of_taken(id, taking);
        let room = self.crew_ui.rooms.group_mut(id);
        room.from_ai.extend(taking.from_ai.clone());
        room.offer(&taking.words, taking.new_topic);
        room.back_files.extend(files);
    }

    /// The files of a message that is back. The line under the box asks for them again when they
    /// are not on this device.
    fn files_of_taken(&mut self, id: &str, taking: &Taking) -> Vec<Attachment> {
        if !taking.files {
            return Vec::new();
        }
        let room = self.crew_ui.rooms.group_mut(id);
        let last = room.outbox.last.take_if(|last| last.0 == taking.id);
        if last.is_none() {
            room.note = Some(ADD_AGAIN);
        }
        last.map(|(_, files)| files).unwrap_or_default()
    }

    /// Put the offered words under what is written, and the offered files into the box.
    pub(super) fn add_words_back(&mut self, id: &str) {
        let room = self.crew_ui.rooms.group_mut(id);
        let (words, files) = (room.back.take(), std::mem::take(&mut room.back_files));
        room.new_topic |= std::mem::take(&mut room.back_topic);
        let asks = room.note.filter(|note| *note == ADD_AGAIN);
        let words = words.unwrap_or_default();
        let (reply, typed) = self.split_group_reply(id, &words);
        if let Some((text, names)) = self.with_names(id, typed) {
            let room = self.crew_ui.rooms.group_mut(id);
            // What the box answers already stays.
            room.reply = room.reply.take().or(reply);
            let draft = &mut room.draft;
            if draft.text.trim().is_empty() {
                fill(draft, &text, &names);
            } else if !text.is_empty() {
                append(draft, &text, &names);
            }
        }
        self.group_draft_changed(id);
        self.crew_ui.rooms.group_mut(id).note = asks;
        self.put_group_files_back(id, files);
    }
}

/// The button for the last message.
pub(super) fn button(
    s: &State,
    t: &'static Tokens,
    id: &str,
    does: LastMessage,
    alone: bool,
    phone: bool,
) -> El {
    let worded = |label: &str| {
        let size = if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Xs
        };
        Button::new(label).variant(ButtonVariant::Ghost).size(size)
    };
    let button = match &does {
        LastMessage::Stop => {
            let (side, reach) = if phone {
                (36.0, TOUCH_TARGET)
            } else {
                (32.0, 32.0)
            };
            Button::icon_only(
                &ui::composer::view::STOP,
                "Stop what they are doing",
                ButtonSize::IconSm,
            )
            .variant(if alone {
                ButtonVariant::Composer
            } else {
                ButtonVariant::Secondary
            })
            .side(side)
            .reach(reach)
            .glyph(12.0)
        }
        LastMessage::TakeBack => worded(words::TAKE_BACK),
        LastMessage::StopAndEdit(_) => worded(words::STOP_AND_EDIT),
    };
    let busy = s
        .running_group_request(id)
        .is_some_and(|request| s.last_message_busy(id, &request));
    let id = id.to_owned();
    let button = button.disabled(busy).build(t);
    // A finger has the 44 of the words, and the box is as high as with Stop, which is 36 and
    // brings its own reach.
    let button = if phone && does != LastMessage::Stop {
        button.my((36.0 - TOUCH_TARGET) / 2.0)
    } else {
        button
    };
    button
        .key("crew-group-stop-all")
        .on_press(move |s: &mut State| s.press_last_message(&id, &does))
}

/// A message that is back, over a field that has another in it: its words, and how many files it has.
pub(super) fn offered(t: &'static Tokens, id: &str, room: &GroupRoom, phone: bool) -> El {
    let c = &t.colors;
    let font = if phone { TEXT_TOUCH } else { TEXT_XS };
    let (add, leave) = (id.to_owned(), id.to_owned());
    let words = match split(room.back.as_deref().unwrap_or_default()) {
        (Some(reply), "") => format!("{}: {}", reply.name, reply.words),
        (_, typed) => typed.split_whitespace().collect::<Vec<_>>().join(" "),
    };
    let count = files::count(room.back_files.len());
    row()
        .key("crew-group-offered")
        .w_full()
        .pl(16.0)
        .pr(if phone { 4.0 } else { 8.0 })
        .pt(6.0)
        .gap(4.0)
        .items_center()
        .child(
            text(words)
                .key("crew-group-back-words")
                .font(font)
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(count.map(|count| text(count).font(font).color(c.muted_foreground).single_line().shrink_by(0.0)))
        .child(
            Button::new(words::ADD_BACK)
                .variant(ButtonVariant::Ghost)
                .size(if phone {
                    ButtonSize::Touch
                } else {
                    ButtonSize::Xs
                })
                .build(t)
                .key("crew-group-back-add")
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.add_words_back(&add);
                    tx.focus(s.group_field(&add), false);
                }),
        )
        .child(
            Button::icon_only(&i::X, words::LEAVE_OUT, ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .side(if phone { 36.0 } else { 24.0 })
                .reach(if phone { TOUCH_TARGET } else { 32.0 })
                .glyph(14.0)
                .rest_ink(c.muted_foreground)
                .build(t)
                .key("crew-group-back-leave")
                .on_press(move |s: &mut State| s.crew_ui.rooms.group_mut(&leave).leave_out()),
        )
}
