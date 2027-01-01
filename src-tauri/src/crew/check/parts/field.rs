//! What a field of a call holds, by its name.

use crate::crew::approvals::recipient_key;
use crate::crew::tool_name::{holds, word_parts};

/// Fields for who gets it, whatever else the call says. They are compared as
/// the words of a name, and one more "s" is the same.
const TO: [&str; 11] = [
    "attendee",
    "bcc",
    "cc",
    "guest",
    "invitee",
    "kepada",
    "participant",
    "penerima",
    "recipient",
    "to",
    "tujuan",
];
/// In a field of these alone somebody may stand with no more than their name.
const BY_NAME: [&str; 6] = ["bcc", "cc", "kepada", "penerima", "recipient", "to"];
/// What such a field may say besides.
const WITH_NAME: [&str; 5] = ["address", "addresses", "email", "list", "send"];
/// Fields for somebody. In a call that goes to nobody it is a record of them.
const SOMEBODY: [&str; 9] = [
    "contact", "email", "mail", "member", "msisdn", "nomor", "phone", "user", "whatsapp",
];
/// Fields that hold the id of a talk, and only sometimes an address.
const TALKS: [&str; 5] = ["channel", "chat", "conversation", "group", "jid"];
/// Fields for a talk that never hold an address: in a call with one of these
/// and an address, that is a room somebody booked.
const ROOMS: [&str; 3] = ["room", "space", "stream"];
/// With one of these a field is about the sender, or no address at all:
/// "reply_to", "email_body".
const NOT_TO: [&str; 9] = [
    "body", "from", "name", "reply", "sender", "source", "subject", "template", "type",
];
/// Fields for where answers go.
const REPLY_TO: [&str; 6] = [
    "replyto",
    "replytoaddress",
    "replytoaddresses",
    "replytoemail",
    "replytoemailaddress",
    "replytoemails",
];
/// Fields for a whole mail, with its head: "To: sari@shop.example".
const RAW: [&str; 9] = [
    "eml",
    "messageraw",
    "mime",
    "mimemessage",
    "raw",
    "rawemail",
    "rawmessage",
    "rawmime",
    "rfc822",
];
/// Fields for lines of its head.
const HEADERS: [&str; 5] = [
    "additionalheaders",
    "customheaders",
    "extraheaders",
    "header",
    "headers",
];
/// Fields that tell an app in words what to do, also to whom.
const TOLD: [&str; 3] = ["instruction", "instructions", "prompt"];
/// Fields that say alone where it goes, when that is no person.
const PLACES: [&str; 23] = [
    "audience",
    "board",
    "campaign",
    "card",
    "discussion",
    "guild",
    "issue",
    "list",
    "parent",
    "pr",
    "project",
    "pull",
    "repo",
    "repository",
    "room",
    "segment",
    "space",
    "task",
    "team",
    "thread",
    "ticket",
    "topic",
    "workspace",
];
/// Endings of an id. It says as well where it goes: "message_id" and
/// "issue_number".
const IDS: [&str; 7] = ["id", "iid", "jid", "no", "number", "ts", "urn"];
/// But not where, with one of these.
const NO_PLACE: [&str; 13] = [
    "account",
    "api",
    "attachment",
    "connection",
    "file",
    "from",
    "idempotency",
    "image",
    "media",
    "phone",
    "request",
    "sender",
    "template",
];
/// The address the user signs in with, and ids that look like a mail address.
const PASSED_OVER: [&str; 3] = ["inreplyto", "references", "usergoogleemail"];
/// What holds the address in an object for somebody: `{name, address}`.
const INSIDE_TO: [&str; 7] = [
    "address",
    "addresses",
    "id",
    "ids",
    "number",
    "user",
    "value",
];
/// What an object for somebody says of them besides where they are. What stands
/// in it is no address of theirs.
const ABOUT_THEM: [&str; 18] = [
    "at",
    "caption",
    "comment",
    "content",
    "date",
    "description",
    "html",
    "message",
    "note",
    "order",
    "pesan",
    "status",
    "text",
    "time",
    "timestamp",
    "title",
    "topic",
    "variable",
];

const ACCOUNTS: [&str; 4] = ["iban", "norek", "rek", "rekening"];
/// "account" alone may be what somebody signs in to.
const WITH_ACCOUNT: [&str; 11] = [
    "bank",
    "beneficiary",
    "creditor",
    "destination",
    "no",
    "nr",
    "number",
    "payee",
    "recipient",
    "to",
    "virtual",
];
const AMOUNTS: [&str; 7] = [
    "amount", "harga", "jumlah", "nominal", "price", "subtotal", "total",
];
/// "total_count" is no money.
const NOT_AMOUNTS: [&str; 6] = ["count", "currency", "item", "page", "people", "type"];
const FILES: [&str; 11] = [
    "attachment",
    "attachments",
    "document",
    "file",
    "filename",
    "filenames",
    "filepath",
    "filepaths",
    "files",
    "media",
    "mediapath",
];
/// What a field holds.
#[derive(Clone, Copy)]
pub(super) enum Field {
    To {
        /// Only what has an "@" in it is an address. Other text is an id.
        by_id: bool,
        /// By a name of [`TO`], not only of [`SOMEBODY`].
        is_sure: bool,
        /// A name alone is somebody: "Sari".
        by_name: bool,
    },
    /// In an object for who gets it, under a name that says nothing. An address
    /// there gets it too.
    InsideTo,
    /// Who gets the answers to it.
    ReplyTo,
    Account,
    Amount,
    Files,
    Words,
    /// A whole mail.
    Raw,
    /// Lines of the head of a mail.
    Headers,
    /// What an app is told to do.
    Told,
    /// An id or something else that nobody reads.
    Nothing,
}

impl Field {
    /// The field `key` of an object that a field `outer` holds.
    pub(super) fn of(key: &str, outer: Self) -> Self {
        let parts = word_parts(key);
        let name = parts.concat();
        let is = |names: &[&str]| names.contains(&name.as_str());
        let has = |words: &[&str]| parts.iter().any(|part| holds(words, part));
        let is_id = parts.last().is_some_and(|last| holds(&["id", "jid"], last));
        let is_sure_outside = matches!(outer, Self::To { is_sure: true, .. } | Self::InsideTo);
        let by_name_outside = matches!(outer, Self::To { by_name: true, .. });
        match outer {
            Self::To { .. } | Self::InsideTo if is(&INSIDE_TO) => {
                let by_id = is_id || is(&["user"]);
                return Self::To {
                    by_id,
                    is_sure: is_sure_outside,
                    by_name: by_name_outside && !by_id,
                };
            }
            Self::Account | Self::Amount if is(&["no", "nr", "number", "value"]) => return outer,
            Self::ReplyTo if !is_id && !has(&NOT_TO) => return outer,
            _ if is(&REPLY_TO) => return Self::ReplyTo,
            _ if is(&RAW) => return Self::Raw,
            _ if is(&HEADERS) => return Self::Headers,
            _ if is(&TOLD) => return Self::Told,
            _ => {}
        }
        let is_talk = has(&TALKS);
        let is_shared = has(&["share", "shared"]) && has(&["with"]);
        let is_to = is_talk || is_shared || has(&TO);
        let is_somebody = is_to || recipient_key(key) || has(&SOMEBODY) || is(&["number"]);
        if is(&PASSED_OVER) || (is_id && !is_somebody) {
            return Self::Nothing;
        }
        let not_to = has(&NOT_TO);
        let is_account = has(&["account", "acct"]) && (parts.len() == 1 || has(&WITH_ACCOUNT));
        if (is_account || has(&ACCOUNTS)) && !is_id && !not_to {
            Self::Account
        } else if is(&FILES) {
            Self::Files
        } else if has(&AMOUNTS) && !has(&NOT_AMOUNTS) {
            Self::Amount
        } else if is_somebody && !not_to {
            let by_id = is_id || is_talk || has(&["member", "user"]);
            // `attendees: [{email}]`
            let is_sure = is_to || is_sure_outside;
            let is_alone = |part: &String| holds(&BY_NAME, part) || holds(&WITH_NAME, part);
            Self::To {
                by_id,
                is_sure,
                by_name: has(&BY_NAME) && parts.iter().all(is_alone),
            }
        } else if is_sure_outside && !not_to && !has(&ABOUT_THEM) {
            Self::InsideTo
        } else {
            Self::Words
        }
    }

    /// The field for the `value` in `{name, value}`, when `name` is a line for
    /// who gets a mail: `{"name": "Bcc", "value": "sari@shop.example"}`.
    pub(super) fn of_line(name: &str) -> Option<Self> {
        let field = Self::of(name, Self::Words);
        let is_to = matches!(field, Self::To { by_name: true, .. }) && name.len() < 4;
        (is_to || matches!(field, Self::ReplyTo)).then_some(field)
    }
}

/// Whether the field `key` is for the id of a talk.
pub(super) fn is_talk(key: &str) -> bool {
    let parts = word_parts(key);
    let mut parts = parts.iter();
    parts.any(|part| holds(&TALKS, part) || holds(&ROOMS, part))
}

/// Whether the field `key` says where a call goes, to nobody in particular: to
/// a thread, or to whoever wrote the message that is answered.
pub(super) fn is_place(key: &str) -> bool {
    let parts = word_parts(key);
    let has = |words: &[&str]| parts.iter().any(|part| holds(words, part));
    let ends = |words: &[&str]| parts.len() > 1 && parts.last().is_some_and(|it| holds(words, it));
    let is_alone = |part: &String| holds(&PLACES, part) || part == "request";
    has(&["webhook"])
        || (has(&PLACES) && (parts.iter().all(is_alone) || ends(&["key", "name", "slug", "url"])))
        || (ends(&IDS) && !has(&NO_PLACE))
}
