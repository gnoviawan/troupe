//! What Telegram tells of what came in, as [`News`].

use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::Value;

use crate::crew::addresses::is_unseen;

use super::super::{
    now, Address, Came, Command, FileCame, FileRef, Forwarded, Mark, MessageRef, News, Person,
    PersonId, Press, PressId, Quiet, Unreadable, What, Written,
};

#[derive(Deserialize)]
struct Update {
    message: Option<Message>,
    edited_message: Option<Message>,
    callback_query: Option<Pressed>,
    my_chat_member: Option<Membership>,
}

#[derive(Deserialize)]
struct Message {
    message_id: i64,
    date: i64,
    edit_date: Option<i64>,
    chat: Chat,
    from: Option<User>,
    text: Option<String>,
    caption: Option<String>,
    forward_origin: Option<Origin>,
    /// Another program wrote it for them, by its name in the field.
    via_bot: Option<User>,
    quote: Option<Quote>,
    reply_to_message: Option<Answered>,
    media_group_id: Option<String>,
    #[serde(default)]
    photo: Vec<Photo>,
    document: Option<Document>,
    audio: Option<Document>,
    voice: Option<IgnoredAny>,
    video: Option<IgnoredAny>,
    video_note: Option<IgnoredAny>,
    animation: Option<IgnoredAny>,
    sticker: Option<IgnoredAny>,
    location: Option<IgnoredAny>,
    contact: Option<IgnoredAny>,
    poll: Option<IgnoredAny>,
    story: Option<IgnoredAny>,
    paid_media: Option<IgnoredAny>,
    rich_message: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

impl Chat {
    fn is_talk(&self) -> bool {
        self.kind == "private"
    }
}

#[derive(Deserialize)]
struct User {
    id: i64,
    is_bot: bool,
    first_name: String,
    last_name: Option<String>,
    username: Option<String>,
}

#[derive(Deserialize)]
struct Origin {
    sender_user: Option<User>,
    sender_user_name: Option<String>,
    sender_chat: Option<Titled>,
    chat: Option<Titled>,
}

#[derive(Deserialize)]
struct Titled {
    title: Option<String>,
}

#[derive(Deserialize)]
struct Quote {
    text: String,
}

#[derive(Deserialize)]
struct Answered {
    message_id: i64,
}

#[derive(Deserialize)]
struct Photo {
    file_id: String,
    width: u32,
    file_size: Option<u64>,
}

#[derive(Deserialize)]
struct Document {
    file_id: String,
    file_name: Option<String>,
    mime_type: Option<String>,
    file_size: Option<u64>,
}

#[derive(Deserialize)]
struct Pressed {
    id: String,
    from: User,
    message: Option<On>,
    data: Option<String>,
}

#[derive(Deserialize)]
struct On {
    message_id: i64,
    chat: Chat,
}

#[derive(Deserialize)]
struct Membership {
    chat: Chat,
    from: User,
    date: i64,
    new_chat_member: Member,
}

#[derive(Deserialize)]
struct Member {
    status: String,
}

/// One that cannot be read counts as seen, or it would come again for ever and
/// nothing behind it would.
pub(super) fn news(updates: Vec<Value>) -> News {
    let mut news = News::default();
    let mut unread = 0;
    for update in updates {
        let Some(mark) = update["update_id"].as_i64().map(Mark) else {
            unread += 1;
            continue;
        };
        news.up_to = Some(mark);
        match serde_json::from_value::<Update>(update) {
            Ok(update) => news.came.extend(update.came(mark)),
            Err(_) => unread += 1,
        }
    }
    if unread > 0 {
        log::warn!("[crew-messenger] {unread} things that came in could not be read");
    }
    news
}

impl Update {
    /// `None` for what is of no use to the crew.
    fn came(self, mark: Mark) -> Option<Came> {
        let (at, chat, from, what) = if let Some(message) = self.message {
            message.came(false)?
        } else if let Some(message) = self.edited_message {
            message.came(true)?
        } else if let Some(press) = self.callback_query {
            press.came()?
        } else {
            self.my_chat_member?.came()?
        };
        Some(Came {
            mark,
            at,
            from,
            talk: Address(chat.to_string()),
            what,
        })
    }
}

type Parts = (i64, i64, Person, What);

fn millis(seconds: i64) -> i64 {
    seconds.saturating_mul(1000)
}

/// `text` without the signs that nobody sees and an AI reads. Those that join letters, or change how
/// an emoji looks, stay.
fn seen(text: &str) -> Quiet {
    let is_joining = |c: char| matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}');
    let is_seen = |c: &char| is_joining(*c) || !is_unseen(*c);
    text.chars().filter(is_seen).collect::<String>().into()
}

impl User {
    fn full_name(&self) -> String {
        match self.last_name.as_deref() {
            Some(last) if !last.is_empty() => format!("{} {last}", self.first_name),
            _ => self.first_name.clone(),
        }
    }

    fn person(self) -> Option<Person> {
        if self.is_bot {
            return None;
        }
        Some(Person {
            id: PersonId(self.id.to_string()),
            name: self.full_name().into(),
            username: self.username.map(Into::into),
        })
    }
}

/// Of a group nothing is told, not even who wrote there: a message there may
/// come from nobody at all.
fn in_a_group(chat: &Chat, at: i64) -> Parts {
    let nobody = Person {
        id: PersonId(String::new()),
        name: "".into(),
        username: None,
    };
    (at, chat.id, nobody, What::InAGroup)
}

impl Message {
    fn came(self, is_changed: bool) -> Option<Parts> {
        let at = millis(self.edit_date.filter(|_| is_changed).unwrap_or(self.date));
        if !self.chat.is_talk() {
            return Some(in_a_group(&self.chat, at));
        }
        let chat = self.chat.id;
        let unreadable = self.unreadable();
        let from = self.from?.person()?;
        let own_words = self
            .text
            .as_deref()
            .filter(|_| self.forward_origin.is_none() && self.via_bot.is_none());
        let message = MessageRef(self.message_id.to_string());
        if let Some(what) = own_words.and_then(|text| command(text, &message)) {
            // A command that is changed is none any more, and does nothing.
            return (!is_changed).then_some((at, chat, from, what));
        }
        let mut files: Vec<FileCame> = Vec::new();
        // The same picture in several sizes.
        let biggest = self.photo.into_iter().max_by_key(|photo| photo.width);
        files.extend(biggest.map(|photo| FileCame {
            file: FileRef(photo.file_id),
            name: None,
            claimed_type: None,
            bytes: photo.file_size,
        }));
        // An animation comes as a document too.
        let document = self.document.filter(|_| self.animation.is_none());
        files.extend(document.or(self.audio).map(|document| FileCame {
            file: FileRef(document.file_id),
            name: Some(document.file_name.unwrap_or_default().into()),
            claimed_type: document.mime_type,
            bytes: document.file_size,
        }));
        let text = seen(&self.text.or(self.caption).unwrap_or_default());
        if text.is_empty() && files.is_empty() && unreadable.is_none() {
            // A note of Telegram's own, such as that a message was pinned.
            return None;
        }
        if is_changed && text.is_empty() && files.is_empty() {
            // Such as a place that is shared while they move. That nobody can
            // read it was said of the first one.
            return None;
        }
        let by_other = self.via_bot.map(|bot| Forwarded {
            from: Some(seen(&bot.full_name())),
        });
        let written = Written {
            message,
            text,
            forwarded: self.forward_origin.map(Origin::forwarded).or(by_other),
            quoted: self
                .quote
                .map(|quote| seen(&quote.text))
                .filter(|quote| !quote.is_empty()),
            answers: self
                .reply_to_message
                .map(|answered| MessageRef(answered.message_id.to_string())),
            files,
            album: self.media_group_id.map(Into::into),
            unreadable,
        };
        let what = if is_changed {
            What::Changed(written)
        } else {
            What::Message(written)
        };
        Some((at, chat, from, what))
    }

    fn unreadable(&self) -> Option<Unreadable> {
        let others = [
            &self.animation,
            &self.sticker,
            &self.location,
            &self.contact,
            &self.poll,
            &self.story,
            &self.paid_media,
            &self.rich_message,
        ];
        if self.voice.is_some() {
            Some(Unreadable::Voice)
        } else if self.video.is_some() || self.video_note.is_some() {
            Some(Unreadable::Video)
        } else {
            others
                .iter()
                .any(|part| part.is_some())
                .then_some(Unreadable::Other)
        }
    }
}

/// `/word`, `/word more` and `/word@contact`.
fn command(text: &str, message: &MessageRef) -> Option<What> {
    let (word, more) = match text.split_once(char::is_whitespace) {
        Some((word, more)) => (word, more.trim()),
        None => (text, ""),
    };
    let word = word.strip_prefix('/')?;
    match word.split('@').next().unwrap_or(word) {
        "start" => Some(What::Hello((!more.is_empty()).then(|| more.into()))),
        "stop" => Some(What::Command(Command::Stop, message.clone())),
        "crew" => Some(What::Command(Command::Crew, message.clone())),
        _ => None,
    }
}

impl Origin {
    fn forwarded(self) -> Forwarded {
        let by = self.sender_user.map(|user| user.full_name());
        let of = self.sender_chat.or(self.chat).and_then(|chat| chat.title);
        Forwarded {
            from: by.or(self.sender_user_name).or(of).map(|name| seen(&name)),
        }
    }
}

impl Pressed {
    fn came(self) -> Option<Parts> {
        let on = self.message?;
        let at = now();
        if !on.chat.is_talk() {
            return Some(in_a_group(&on.chat, at));
        }
        let press = Press {
            press: PressId(self.id),
            code: self.data?.into(),
            on: Some(MessageRef(on.message_id.to_string())),
        };
        Some((at, on.chat.id, self.from.person()?, What::Pressed(press)))
    }
}

impl Membership {
    fn came(self) -> Option<Parts> {
        let at = millis(self.date);
        let is_in = !matches!(self.new_chat_member.status.as_str(), "left" | "kicked");
        if !self.chat.is_talk() {
            return is_in.then(|| in_a_group(&self.chat, at));
        }
        let what = if is_in {
            What::Unblocked
        } else {
            What::Blocked
        };
        Some((at, self.chat.id, self.from.person()?, what))
    }
}
