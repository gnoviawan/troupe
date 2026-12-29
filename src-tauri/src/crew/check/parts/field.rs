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
/// Fields for somebody. In a call that goes to nobody it is a record of them.
const SOMEBODY: [&str; 9] = [
    "contact", "email", "mail", "member", "msisdn", "nomor", "phone", "user", "whatsapp",
];
/// Fields that hold the id of a talk, and only sometimes an address.
const TALKS: [&str; 5] = ["channel", "chat", "conversation", "group", "jid"];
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
        match outer {
            Self::To { .. } | Self::InsideTo if is(&INSIDE_TO) => {
                let by_id = is_id || is(&["user"]);
                return Self::To {
                    by_id,
                    is_sure: is_sure_outside,
                };
            }
            Self::Account | Self::Amount if is(&["no", "nr", "number", "value"]) => return outer,
            Self::ReplyTo if !is_id && !has(&NOT_TO) => return outer,
            _ if is(&REPLY_TO) => return Self::ReplyTo,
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
            Self::To { by_id, is_sure }
        } else if is_sure_outside && !not_to && !has(&ABOUT_THEM) {
            Self::InsideTo
        } else {
            Self::Words
        }
    }
}
