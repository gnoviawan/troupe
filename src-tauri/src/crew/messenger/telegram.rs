//! Telegram, by its public bot interface. The only file, with those under
//! `telegram/`, that knows anything of it.
//!
//! Read in the documentation on 29 December 2026, version 10.5 of 22 November
//! 2026 (core.telegram.org/bots/api): the names of all methods and fields; that
//! an update is given again until one with a higher number is asked for, for 24
//! hours at most; that the numbers begin anew at random after a quiet week;
//! 4,096 characters in a message, 200 in a notice, 512 in a description, 64
//! bytes in a button; 20 MB for a file that comes in and 50 MB for one that
//! goes out. From core.telegram.org/bots/faq: one message a second in a talk.
//! Not in the documentation but in the server's published source
//! (github.com/tdlib/telegram-bot-api, the same day): 50 seconds as the longest
//! wait, the statuses 401, 403 and 409, and the texts of a refusal, which are
//! the only way to tell some of them apart.
//!
//! The address of every request holds the key. So no error of the client is
//! kept or logged, only what kind it was, and no redirect is followed. HTTP/1.1
//! alone is spoken: the library for HTTP/2 can log the address of a request.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::{redirect, Client, RequestBuilder, Response, Url};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{
    random_code, Address, Command, Contact, Courier, Failed, FileOut, FileRef, Key, Limits, Mark,
    MessageRef, News, NotTaken, Out, PersonId, PressId, Reader,
};

#[cfg(all(test, debug_assertions))]
mod beside_tests;
mod came;
mod words;

pub(super) const NAME: &str = "Telegram";
pub(super) const CONTACT_MAKER: &str = "https://t.me/BotFather";

const BASE: &str = "https://api.telegram.org";
/// Where a stand-in on this computer listens, for the journeys in CI
/// (`apps/rune/e2e/fake-messenger.ts`). A release has neither this name nor
/// what reads it.
#[cfg(debug_assertions)]
const STAND_IN: &str = "TROUPE_TELEGRAM_STAND_IN";
const CONNECT_WITHIN: Duration = Duration::from_secs(10);
const ANSWER_WITHIN: Duration = Duration::from_secs(20);
const FILE_WITHIN: Duration = Duration::from_secs(300);
/// The longest a look for news may wait.
const LONGEST_WAIT: Duration = Duration::from_secs(50);
/// Bytes of an answer. News get more room for each message than the longest
/// one takes, since an answer that is never read would come again for ever.
const MAX_ANSWER: u64 = 1024 * 1024;
const MAX_NEWS: u64 = 32 * 1024 * 1024;
const NEWS_AT_ONCE: u32 = 20;
const LIMITS: Limits = Limits {
    file_in: 20 * 1000 * 1000,
    file_out: 50 * 1000 * 1000,
    between: Duration::from_millis(if cfg!(test) { 20 } else { 1_000 }),
};
const MAX_NOTICE: usize = 200;
const MAX_ABOUT: usize = 512;
/// How long to wait when Telegram says "too many" and not until when, and the
/// longest that is believed.
const SOME_TIME: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

/// The key in `pasted`: the number of the contact, a colon, and a long run of
/// letters.
pub(super) fn find_key(pasted: &str) -> Option<Key> {
    let is_key = |word: &&str| {
        let Some((number, rest)) = word.split_once(':') else {
            return false;
        };
        let is_letter = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
        (5..=20).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && (30..=100).contains(&rest.len())
            && rest.bytes().all(is_letter)
    };
    pasted.split_whitespace().find(is_key).map(Key::new)
}

pub(super) struct Telegram {
    http: Client,
    base: Url,
    key: Key,
}

impl Telegram {
    pub(super) fn new(key: Key) -> Result<Self, Failed> {
        #[cfg(debug_assertions)]
        if let Some(base) = std::env::var_os(STAND_IN) {
            return Self::beside(key, &base.to_string_lossy());
        }
        Self::with(key, BASE, Client::builder().https_only(true))
    }

    /// One that talks to a stand-in on this computer. Any other address is
    /// refused, and Telegram itself is not asked instead: who set the variable
    /// wanted neither.
    #[cfg(debug_assertions)]
    fn beside(key: Key, base: &str) -> Result<Self, Failed> {
        let is_here = Url::parse(base)
            .is_ok_and(|url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1"));
        if !is_here {
            return Err(Failed::NoLine { maybe_done: false });
        }
        Self::at(key, base)
    }

    /// One that talks to a stand-in at `base`. Not in a release: there an
    /// address from outside would be given the key.
    #[cfg(any(test, debug_assertions))]
    pub(super) fn at(key: Key, base: &str) -> Result<Self, Failed> {
        Self::with(key, base, Client::builder().no_proxy())
    }

    fn with(key: Key, base: &str, http: reqwest::ClientBuilder) -> Result<Self, Failed> {
        let http = http
            .http1_only()
            .redirect(redirect::Policy::none())
            .connect_timeout(CONNECT_WITHIN);
        let not_here = Failed::NoLine { maybe_done: false };
        Ok(Self {
            http: http.build().map_err(|_| not_here)?,
            base: Url::parse(base).map_err(|_| not_here)?,
            key,
        })
    }

    /// `<base>/<parts>`, each part made safe for an address.
    fn address(&self, parts: &[&str]) -> Url {
        let mut url = self.base.clone();
        // Only an address like `mailto:` has no segments.
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.clear().extend(parts);
        }
        url
    }

    /// The part of an address with the key in it.
    fn bot(&self) -> String {
        format!("bot{}", self.key.secret())
    }

    fn method(&self, method: &str) -> RequestBuilder {
        self.http
            .post(self.address(&[&self.bot(), method]))
            .timeout(ANSWER_WITHIN)
    }

    async fn call(&self, method: &str, fields: Value) -> Result<Value, Failed> {
        answer(self.method(method).json(&fields), MAX_ANSWER).await
    }

    async fn message(&self, method: &str, fields: Value) -> Result<MessageRef, Failed> {
        let sent = self.call(method, fields).await?;
        message_of(&sent)
    }
}

/// What Telegram answers to every method.
#[derive(Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default)]
    result: Value,
    error_code: Option<u16>,
    #[serde(default)]
    description: String,
    parameters: Option<Parameters>,
}

#[derive(Deserialize)]
struct Parameters {
    retry_after: Option<u64>,
}

/// Sends `request` and answers its result, of at most `most` bytes.
async fn answer(request: RequestBuilder, most: u64) -> Result<Value, Failed> {
    let response = request.send().await.map_err(|error| no_line(&error))?;
    let status = response.status().as_u16();
    let body = body(response, most).await?;
    let Ok(answer) = serde_json::from_slice::<Answer>(&body) else {
        // Something between here and there answered, or it is out of order.
        return Err(match status {
            200 => Failed::NotTaken(NotTaken::Unclear),
            _ => Failed::NoLine { maybe_done: true },
        });
    };
    if answer.ok {
        return Ok(answer.result);
    }
    let status = answer.error_code.unwrap_or(status);
    let wait = answer.parameters.and_then(|more| more.retry_after);
    refusal(status, &answer.description.to_lowercase(), wait)
}

/// Why Telegram refused, or that all is as it was asked for already.
fn refusal(status: u16, why: &str, wait: Option<u64>) -> Result<Value, Failed> {
    let says = |texts: &[&str]| texts.iter().any(|text| why.contains(text));
    Err(match status {
        401 => Failed::KeyRefused,
        // Telegram has no contact with this number, or not this method.
        404 if !says(&["method"]) => Failed::KeyRefused,
        403 => Failed::Blocked,
        409 if says(&["webhook"]) => Failed::ReadElsewhere(Reader::Service),
        409 => Failed::ReadElsewhere(Reader::Computer),
        429 => {
            let wait = wait.map_or(SOME_TIME, Duration::from_secs);
            Failed::TooMany(wait.clamp(Duration::from_secs(1), LONGEST_PAUSE))
        }
        500.. => Failed::NoLine { maybe_done: true },
        413 => Failed::NotTaken(NotTaken::TooBig),
        400 if says(&["message is not modified"]) => return Ok(Value::Null),
        400 if says(&["chat not found", "user not found"]) => Failed::Blocked,
        400 if says(&["file is too big"]) => Failed::NotTaken(NotTaken::TooBig),
        400 if says(&["too long", "too_long"]) => Failed::NotTaken(NotTaken::TooLong),
        400 if says(&[
            "not found",
            "too old",
            "query id is invalid",
            "can't be edited",
        ]) =>
        {
            Failed::NotTaken(NotTaken::Gone)
        }
        400 if says(&["url"]) => Failed::NotTaken(NotTaken::BadLink),
        _ => Failed::NotTaken(NotTaken::Refused(status)),
    })
}

/// The kind of a client's error. The error itself holds the address.
fn no_line(error: &reqwest::Error) -> Failed {
    Failed::NoLine {
        maybe_done: !(error.is_connect() || error.is_builder()),
    }
}

/// All of a body, or that it is bigger than `most` bytes.
async fn body(mut response: Response, most: u64) -> Result<Vec<u8>, Failed> {
    let too_big = Failed::NotTaken(NotTaken::TooBig);
    if response.content_length().is_some_and(|long| long > most) {
        return Err(too_big);
    }
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|error| no_line(&error))? {
        if (body.len() + part.len()) as u64 > most {
            return Err(too_big);
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

/// Whether `result` failed only because it was so already.
fn unless_gone(result: Result<Value, Failed>) -> Result<(), Failed> {
    match result {
        Ok(_) | Err(Failed::NotTaken(NotTaken::Gone)) => Ok(()),
        Err(failed) => Err(failed),
    }
}

fn message_of(sent: &Value) -> Result<MessageRef, Failed> {
    let id = sent["message_id"].as_i64();
    id.map(|id| MessageRef(id.to_string()))
        // It was sent, and nobody can say under which number.
        .ok_or(Failed::NotTaken(NotTaken::Unclear))
}

/// An id of ours as the number it is there.
fn number(id: &str) -> Result<i64, Failed> {
    id.parse().map_err(|_| Failed::NotTaken(NotTaken::Gone))
}

/// The fields every sending has: to whom, as an answer to what, how loud.
fn sending(
    to: &Address,
    answers: Option<&MessageRef>,
    silent: bool,
) -> Result<Map<String, Value>, Failed> {
    let mut fields = Map::new();
    fields.insert("chat_id".to_string(), json!(number(&to.0)?));
    fields.insert("disable_notification".to_string(), json!(silent));
    if let Some(message) = answers {
        let reply = json!({
            "message_id": number(&message.0)?,
            "allow_sending_without_reply": true,
        });
        fields.insert("reply_parameters".to_string(), reply);
    }
    Ok(fields)
}

fn command_word(command: Command) -> &'static str {
    match command {
        Command::Stop => "stop",
        Command::Crew => "crew",
    }
}

#[async_trait]
impl Courier for Telegram {
    fn limits(&self) -> Limits {
        LIMITS
    }

    async fn check_key(&self) -> Result<(Contact, Option<Reader>), Failed> {
        #[derive(Deserialize)]
        struct Me {
            id: i64,
            first_name: String,
            username: String,
        }
        let me = self.call("getMe", json!({})).await?;
        let me: Me = serde_json::from_value(me).map_err(|_| Failed::NotTaken(NotTaken::Unclear))?;
        let hook = self.call("getWebhookInfo", json!({})).await?;
        let is_told = hook["url"].as_str().is_some_and(|url| !url.is_empty());
        let contact = Contact {
            id: PersonId(me.id.to_string()),
            name: me.first_name.into(),
            username: me.username.into(),
        };
        Ok((contact, is_told.then_some(Reader::Service)))
    }

    fn hello_link(&self, contact: &Contact, code: &str) -> String {
        format!("https://t.me/{}?start={code}", &*contact.username)
    }

    async fn introduce(&self, about: &str, menu: &[(Command, &str)]) -> Result<(), Failed> {
        if about.chars().count() > MAX_ABOUT {
            return Err(Failed::NotTaken(NotTaken::TooLong));
        }
        self.call("setMyDescription", json!({ "description": about }))
            .await?;
        let entry = |(command, words): &(Command, &str)| json!({ "command": command_word(*command), "description": words });
        let menu: Vec<_> = menu.iter().map(entry).collect();
        self.call("setMyCommands", json!({ "commands": menu }))
            .await?;
        Ok(())
    }

    async fn receive(&self, after: Option<Mark>, wait: Duration) -> Result<News, Failed> {
        let wait = wait.min(LONGEST_WAIT);
        let mut fields = json!({
            "limit": NEWS_AT_ONCE,
            "timeout": wait.as_secs(),
            "allowed_updates": ["message", "edited_message", "callback_query", "my_chat_member"],
        });
        if let Some(Mark(after)) = after {
            fields["offset"] = json!(after.saturating_add(1));
        }
        let request = self.method("getUpdates").json(&fields);
        let found = answer(request.timeout(wait + ANSWER_WITHIN), MAX_NEWS).await?;
        let Value::Array(updates) = found else {
            return Err(Failed::NotTaken(NotTaken::Unclear));
        };
        Ok(came::news(updates))
    }

    fn fits(&self, out: &Out) -> Result<(), NotTaken> {
        words::content(out).map(|_| ())
    }

    async fn send(&self, to: &Address, out: &Out) -> Result<MessageRef, Failed> {
        let mut fields = words::content(out).map_err(Failed::NotTaken)?;
        if out.buttons.is_empty() {
            // Only a change has buttons to take away.
            fields.remove("reply_markup");
        }
        let method = if fields.contains_key("rich_message") {
            "sendRichMessage"
        } else {
            "sendMessage"
        };
        fields.extend(sending(to, out.answers.as_ref(), out.silent)?);
        self.message(method, Value::Object(fields)).await
    }

    async fn change(&self, at: &Address, message: &MessageRef, out: &Out) -> Result<(), Failed> {
        let mut fields = words::content(out).map_err(Failed::NotTaken)?;
        fields.insert("chat_id".to_string(), json!(number(&at.0)?));
        fields.insert("message_id".to_string(), json!(number(&message.0)?));
        self.call("editMessageText", Value::Object(fields)).await?;
        Ok(())
    }

    async fn answer_press(&self, press: &PressId, words: Option<&str>) -> Result<(), Failed> {
        let mut fields = json!({ "callback_query_id": press.0 });
        if let Some(words) = words {
            if words.chars().count() > MAX_NOTICE {
                return Err(Failed::NotTaken(NotTaken::TooLong));
            }
            fields["text"] = json!(words);
        }
        unless_gone(self.call("answerCallbackQuery", fields).await)
    }

    async fn busy(&self, at: &Address) -> Result<(), Failed> {
        let fields = json!({ "chat_id": number(&at.0)?, "action": "typing" });
        self.call("sendChatAction", fields).await?;
        Ok(())
    }

    async fn send_file(&self, to: &Address, file: FileOut<'_>) -> Result<MessageRef, Failed> {
        if file.bytes.len() as u64 > LIMITS.file_out {
            return Err(Failed::NotTaken(NotTaken::TooBig));
        }
        let fields = sending(to, file.answers, file.silent)?;
        let Some(border) = random_code(32) else {
            return Err(Failed::NoLine { maybe_done: false });
        };
        let request = self
            .method("sendDocument")
            .timeout(FILE_WITHIN)
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={border}"),
            )
            .body(form(&fields, &file, &border));
        message_of(&answer(request, MAX_ANSWER).await?)
    }

    async fn fetch_file(&self, file: &FileRef, up_to: u64) -> Result<Vec<u8>, Failed> {
        let up_to = up_to.min(LIMITS.file_in);
        let found = self.call("getFile", json!({ "file_id": file.0 })).await?;
        if found["file_size"].as_u64().is_some_and(|size| size > up_to) {
            return Err(Failed::NotTaken(NotTaken::TooBig));
        }
        let Some(path) = found["file_path"].as_str() else {
            return Err(Failed::NotTaken(NotTaken::Gone));
        };
        let bot = self.bot();
        // `..` in it is left out by the address, not followed.
        let parts: Vec<&str> = ["file", bot.as_str()]
            .into_iter()
            .chain(path.split('/'))
            .collect();
        let request = self.http.get(self.address(&parts)).timeout(FILE_WITHIN);
        let response = request.send().await.map_err(|error| no_line(&error))?;
        match response.status().as_u16() {
            200 => body(response, up_to).await,
            // The path is good for an hour.
            400 | 404 => Err(Failed::NotTaken(NotTaken::Gone)),
            401 => Err(Failed::KeyRefused),
            _ => Err(Failed::NoLine { maybe_done: true }),
        }
    }

    async fn leave(&self, group: &Address) -> Result<(), Failed> {
        let fields = json!({ "chat_id": number(&group.0)? });
        match self.call("leaveChat", fields).await {
            Err(Failed::Blocked) => Ok(()),
            result => unless_gone(result),
        }
    }
}

/// The body of a sending with a file in it (RFC 7578).
fn form(fields: &Map<String, Value>, file: &FileOut<'_>, border: &str) -> Vec<u8> {
    let mut head = String::new();
    for (name, value) in fields {
        // Telegram reads an object in a field as JSON.
        head.push_str(&format!(
            "--{border}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    let is_safe = |c: &char| !c.is_control() && !matches!(c, '"' | '\\' | '/');
    let name: String = file.name.chars().filter(is_safe).collect();
    let name = if name.is_empty() { "file" } else { &name };
    head.push_str(&format!(
        "--{border}\r\nContent-Disposition: form-data; name=\"document\"; \
         filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    ));
    let mut form = head.into_bytes();
    form.extend_from_slice(file.bytes);
    form.extend_from_slice(format!("\r\n--{border}--\r\n").as_bytes());
    form
}

#[cfg(test)]
#[path = "telegram_tests.rs"]
mod tests;
