//! A wrong address, link or amount in what a member wants to send is seen
//! before it goes out: strange is what goes out, minus what is known. The host
//! only compares. No AI looks, and nothing here opens an address.
//!
//! A finding can only make a request ask. Nothing may read "no finding" as a
//! reason to let one pass, and nothing says that a request was checked.
//!
//! No value of a type in here may reach a log, and none a file but the one of
//! [`known`]. So those that hold one can only be printed in tests, and
//! [`Finding`] prints its kind alone.
//!
//! What goes out is read once ([`parts`]), what is known is looked up
//! ([`known`]), and only then is anything compared. No step reads the text of
//! another again, and none goes through all that is known.
//!
//! ```text
//! alike.rs      what a site is, and what looks like a known one
//!   fn site(host: &str) -> String
//!       What somebody registers: "shop.co.id" for "mail.shop.co.id". Lower
//!       case and readable, so an "xn--" name and its letters are the same.
//!   fn shown_host(host: &str) -> String
//!       The "xn--" form when its letters are of two scripts, else `host`.
//!   fn is_public_mail(site: &str) -> bool
//!   fn is_short_link(site: &str) -> bool
//!   struct Sites            what the user knows, found by hash
//!   fn Sites::add(&mut self, address: &Address)
//!   fn Sites::remove(&mut self, address: &Address)
//!       Mail and Site; others are passed over. As often removed as added. An
//!       address at a misspelt public service does not make its site known.
//!   fn Sites::knows(&self, host: &str) -> bool
//!   fn Sites::almost(&self, address: &Address) -> Option<Almost>
//!       `None` for a site that is known, except for [`Likeness::Name`].
//!
//! amounts.rs    numbers, and those that are money
//!   fn read(text: &str) -> Vec<Amount>
//!       Every number in `text`, in its order, also those that are no money.
//!   fn of_field(value: &Value) -> Option<Amount>
//!       What an amount field holds, a number or a text. It is money.
//!   fn counts_in_cents(tool_name: &str) -> bool
//!   fn slips(parts: &Parts, figures: &Figures) -> Vec<Slip>
//!       At most one for each amount of the request, in their order.
//!
//! parts.rs      what is in a request
//!   fn of(tool_name: Option<&str>, arguments: &Value) -> Option<Parts>
//!       `None` for a call that goes to nobody.
//!   fn shows_who(arguments: &Map<String, Value>) -> bool
//!   fn has_more_than_words(arguments: &Map<String, Value>) -> bool
//!       What a person sees who has only the words of a call, as on a phone.
//!
//! known.rs      what the user wrote and where things went, in a file
//!   struct Known            one for the crew, a field of `CrewStore`
//!   fn Known::heard(&self, chat: &str, address: &Address) -> Heard
//!   fn Known::almost(&self, chat: &str, address: &Address) -> Option<Almost>
//!       `Sites::almost`, with `may_name` as the place of `chat` has it. Also
//!       of one that is known, until something went there.
//!   fn Known::catch_up(&self)
//!       Reads what tools gave until now. A request is looked into after that.
//!   fn Known::talk(&self, chat: &str) -> Talk
//!   fn Known::asks_for(&self, chat: &str, to: &[Address])
//!       A request of the running answer goes to these, so they are no longer
//!       in `Talk::named`. Whatever the user answers to it.
//!   fn Known::went(&self, chat: &str, addresses: &[Address], sources: &[Source])
//!       A request was let through. `addresses` is all that it went to or that
//!       a line of it named, and `sources` where those came from that were
//!       shown as new. That is one yes for each source.
//!   fn CrewStore::known_addresses(&self, query: &str, after: Option<&str>)
//!   fn CrewStore::forget_address(&self, address: &str, undone: bool)
//!       The list in the settings.
//!
//! heard.rs      what tools gave, in memory for each chat
//! words.rs      the addresses in the words that are heard
//! saved_talks.rs
//!               what the user wrote before the first start with all this
//!
//! look.rs       from a request to what is strange in it, and from its answer
//!               to what is known
//! says.rs       the sentence of each strange thing
//! again.rs      what a member is asked to look at again
//! around.rs     what a call has besides its words, to compare it with another
//! ```
//!
//! `Known::heard`, `almost` and `talk` read memory only, and take no lock that
//! is held while a file is written.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::requests::{Before, Files};

mod again;
mod alike;
mod amounts;
mod around;
mod heard;
mod known;
mod look;
mod parts;
mod saved_talks;
mod says;
mod words;

pub(super) use again::{Again, OPENS as CHECK_OPENS};
pub(super) use alike::sounds_like_troupe;
pub(super) use around::Around;
pub(super) use known::Known;
pub(super) use look::Looks;
pub(super) use parts::{has_more_than_words, has_plain_labels, ids_in, shows_who, Ids};
pub(super) use saved_talks::is_of_person;
pub use saved_talks::read_saved_talks;

/// Whether a call of `tool_name` sends or posts something, or lets somebody in.
pub(super) fn goes_to_somebody(tool_name: &str, arguments: &Value) -> bool {
    parts::of(Some(tool_name), arguments).is_some()
}

/// The amounts of money in `text`: how each stands there, and every way to read
/// it in hundredths. For the price on a web page.
pub(crate) fn money_in(text: &str) -> Vec<(String, Vec<u64>)> {
    let found = amounts::read(text).into_iter();
    let money = found.filter(|amount| amount.is_money);
    money.map(|amount| (amount.shown, amount.readings)).collect()
}

/// Where something can go.
#[derive(Clone, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(Debug))]
struct Address {
    kind: AddressKind,
    /// What is compared. Two addresses are the same when kind and key are, but
    /// see [`AddressKind::Phone`].
    key: String,
    /// What a person reads: as it was written, without signs nobody sees, and
    /// a host as `alike::shown_host` has it. Never cut.
    shown: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum AddressKind {
    /// "anna@shop.example", as `addresses` in `crew/addresses.rs` finds it.
    Mail,
    /// Only digits, without a leading "+" and zeros. Two are the same when one
    /// ends with the other, which has at least 8 digits, and is at most 3
    /// longer: "81211112222" and "6281211112222".
    Phone,
    /// Of a bank: only digits, or an IBAN in capitals without spaces.
    Account,
    /// The host of a link, "shop.example", as `addresses` finds it. It is known
    /// when its site is. Of a short link the key is the whole address without
    /// what begins every web address, because its site says nothing.
    Site,
}

/// What a call would send, and to whom. Each thing is in it once, but for
/// `amounts`.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Parts {
    /// Who gets it, in the order of the call. Ids of channels and chats are
    /// left out.
    to: Vec<Address>,
    /// What the call says of where it goes and that is no address: a channel, a
    /// thread, the message that is answered, or a name nobody can read.
    places: Vec<String>,
    /// How many get it. `None` when that cannot be counted.
    people: Option<usize>,
    /// Bank accounts, of fields and of words.
    accounts: Vec<Address>,
    links: Vec<Link>,
    /// Mail addresses and phone numbers in the words, which it does not go to.
    /// Only one that is almost a known one is strange.
    mentioned: Vec<Address>,
    /// Every number in fields and words, in the order of the call and as often
    /// as it is there. Those that are no money may explain one that is: 20 and
    /// 175.000 make 3.500.000.
    amounts: Vec<Amount>,
    /// The call moves money out: it pays, transfers or refunds.
    pays: bool,
    /// The app counts in hundredths: `amounts::counts_in_cents`.
    in_cents: bool,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Link {
    /// Where it goes: a site, the phone number of a "wa.me" link, or the mail
    /// address that answers go to.
    goes_to: Address,
    /// `goes_to` is a short link (`alike::is_short_link`).
    is_short: bool,
    /// The address its words show, only when that is of another site than
    /// `goes_to`.
    says: Option<String>,
}

/// A number as it was written.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Amount {
    /// With its currency and money word, if it has them: "Rp 3,5 jt".
    shown: String,
    /// Every way to read it, in hundredths and never empty: "$3,500" is 350000
    /// and 350. One that fits is enough to stay quiet.
    readings: Vec<u64>,
    /// It has a currency or a money word, or stood in an amount field.
    is_money: bool,
}

/// Where an address was heard before, the best of all places.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
enum Heard {
    /// The user wrote it in Troupe, or something was let through to it. Of a
    /// site also when another address there is known.
    Known,
    /// A tool gave it at a place for people, such as the "From:" of a mail.
    /// Never the answer for an [`AddressKind::Account`].
    Party,
    /// It only stood in words that a tool gave.
    Stood {
        source: Source,
        /// The user said yes to new addresses of this source twice, so another
        /// one is not strange for being new. It says nothing for an account.
        is_quiet: bool,
    },
    /// The user typed it on their phone, in this chat ([`known::on_phone`]).
    OnPhone,
    /// In nothing the user wrote and nothing the member read.
    Nowhere,
    /// Not heard, and the host has not heard all: it started after the chat did
    /// or still reads the saved talks. A sentence says no more than "New here".
    CannotTell,
}

/// What a tool gave. `id` is the same for the same sender or site.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(Debug))]
struct Source {
    place: SourcePlace,
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SourcePlace {
    /// "in a mail Mia read"
    Mail,
    /// "on a page Mia read"
    Page,
    /// "in something Mia read"
    Other,
}

/// What a new address looks like.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Almost {
    /// The known site, or for [`Likeness::Name`] the known mail address.
    like: String,
    /// `like` is a big mail service, which nobody needs to have used.
    is_public: bool,
    likeness: Likeness,
    /// `like` may be named in this chat. `Sites` always says yes.
    may_name: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Likeness {
    /// The same after letters that look alike are folded.
    Letters,
    /// One letter more, less or other, or two swapped.
    OneLetter,
    /// The known name and a word: "roaster-pay".
    Word,
    /// The known name with another ending.
    Ending,
    /// The known site is only the front part: "roaster.example.evil.example".
    Front,
    /// The same site, and one letter off before the "@". No sign of anything
    /// when the address is a [`Heard::Party`]: two customers may be called so.
    Name,
}

/// What the running answer of a chat is about.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Talk {
    /// The mail addresses the user wrote for this answer. Empty once a request
    /// of it went to one of them.
    named: Vec<Address>,
    /// The same of a button that an AI drew and the user pressed. It is in no
    /// other list: what a button says makes nothing known.
    pressed: Vec<Address>,
    figures: Figures,
}

/// The numbers a chat knows, for `amounts::slips`. Each value once, and those
/// under 100 are left out of all but `wrote`.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Figures {
    /// The user wrote them for the running answer.
    wrote: Vec<Amount>,
    /// A button that an AI drew said them, and the user pressed it. They explain
    /// nothing.
    pressed: Vec<Amount>,
    /// Tools gave them during the running answer.
    read: Vec<Amount>,
    /// Older ones of the chat, by both, the newest 200.
    before: Vec<Amount>,
    /// The host heard all of the chat. Without it no amount is
    /// [`SlipKind::Nowhere`].
    heard_all: bool,
}

/// An amount of a request that does not fit.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Slip {
    /// As the request has it.
    shown: String,
    kind: SlipKind,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
enum SlipKind {
    /// 10, 100 or 1000 times `than`.
    Times { factor: u16, than: Figure },
    /// `than` is 10, 100 or 1000 times it.
    PartOf { factor: u16, than: Figure },
    /// `than` with two digits swapped.
    Swapped { than: Figure },
    /// The call pays, and the user wrote only this other amount, or pressed a
    /// button that said only this one.
    Other { than: Figure },
    /// The call pays, and the amount stands nowhere.
    Nowhere,
}

/// What an amount was compared with, as it was written there.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
struct Figure {
    shown: String,
    by: By,
}

/// Where a [`Figure`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// "you wrote"
    User,
    /// "the button said": an AI drew it, and the user pressed it.
    Button,
    /// "Mia read"
    Member,
}

/// One strange thing, with all that its sentence says ([`says`]).
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
enum Strange {
    Alike {
        address: Address,
        almost: Almost,
        about: FindingAbout,
    },
    Elsewhere {
        address: Address,
        named: Address,
        /// A button that an AI drew said `named`. Otherwise the user wrote it.
        by_button: bool,
    },
    Link {
        says: String,
        goes_to: Address,
    },
    Account {
        address: Address,
        from: Heard,
        about: FindingAbout,
    },
    Amount(Slip),
    New {
        address: Address,
        from: Heard,
        about: FindingAbout,
    },
    Short {
        address: Address,
    },
}

/// What a person is told of one strange thing.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub kind: FindingKind,
    pub about: FindingAbout,
    /// The address, link or amount as it stands in the request, so that a
    /// screen can keep it in one piece. It stands in `says` too. `None` when
    /// there are several, or when it may be a secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The whole sentence. A screen shows it as it is, also of a kind it does
    /// not know.
    pub says: String,
}

/// In the order in which they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    /// Almost a known address.
    Alike,
    /// Not where the user said.
    Elsewhere,
    /// The words of a link show another site than it goes to.
    Link,
    /// A bank account nothing went to yet.
    Account,
    Amount,
    /// An address nobody named.
    New,
    /// A short link.
    Short,
    /// The host does not have what the call was asked with.
    Unread,
}

/// What of the request to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingAbout {
    /// Who gets it.
    To,
    /// A link, an address or an account in the words.
    Words,
    Amount,
    /// Nothing the host could name.
    All,
}

/// Never the address, the amount or the sentence.
impl std::fmt::Debug for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[finding: {:?}]", self.kind)
    }
}

/// What was found in a request that waits. In memory only, and gone with the
/// answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// At most [`MAX_FINDINGS`], the most important first.
    pub findings: Vec<Finding>,
    /// How many had no room in `findings`.
    pub more: usize,
    /// How many people get it, when the host could count them.
    pub people: Option<usize>,
    taught: Arc<Taught>,
    /// What of it the member did not look at again yet.
    again: Again,
    /// Said instead of the button when it did look at all of it.
    looked_again: Option<String>,
    /// The files it names, whose copies go with the answer too.
    pub(super) files: Files,
    /// `None` for a call that goes to nobody.
    pub(super) around: Option<Around>,
    /// What the person had before them of this message already.
    pub(super) before: Option<Before>,
}

/// What a yes to a request makes known.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Taught {
    /// Who got it, the accounts, where its links go, and what was shown as
    /// almost a known one. What only stood in the words is not here: nobody was
    /// told of it.
    addresses: Vec<Address>,
    /// Where those came from that were shown as new.
    sources: Vec<Source>,
}

/// Never an address.
impl std::fmt::Debug for Taught {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{} addresses]", self.addresses.len())
    }
}

pub const MAX_FINDINGS: usize = 8;

impl Found {
    /// For a request that the host cannot look into, because what the call was
    /// asked with is gone. A yes to it makes nothing known.
    #[must_use]
    pub fn unread() -> Self {
        Self {
            findings: vec![says::unread()],
            ..Self::default()
        }
    }

    /// A yes counts only where the whole card is seen, not from a notification
    /// or a messenger.
    #[must_use]
    pub fn needs_screen(&self) -> bool {
        !self.findings.is_empty() || self.files.needs_screen()
    }

    pub(super) fn taught(&self) -> Arc<Taught> {
        Arc::clone(&self.taught)
    }

    /// Empty when there is nothing to ask the member for.
    pub(super) fn again(&self) -> &Again {
        &self.again
    }

    /// Adds to what clients get of a request. A field that says nothing is left
    /// out.
    pub(super) fn add_to(&self, view: &mut Map<String, Value>) {
        if !self.findings.is_empty() {
            view.insert("findings".into(), json!(self.findings));
        }
        if self.needs_screen() {
            view.insert("needsScreen".into(), Value::Bool(true));
        }
        self.files.add_to(view);
        if let Some(before) = &self.before {
            before.add_to(view);
        }
        if self.more > 0 {
            view.insert("moreFindings".into(), json!(self.more));
        }
        if let Some(says) = &self.looked_again {
            view.insert("lookedAgain".into(), json!(says));
        }
        if let Some(people) = self.people {
            view.insert("people".into(), json!(people));
        }
    }
}

/// What is found when one address is almost a known one.
#[cfg(test)]
pub(crate) fn one_finding() -> Found {
    Found {
        findings: vec![Finding {
            kind: FindingKind::Alike,
            about: FindingAbout::To,
            value: Some("orders@roaster-pay.example".into()),
            says: "New here: orders@roaster-pay.example.".into(),
        }],
        ..Found::default()
    }
}

/// [`one_finding`], and the member can be asked to look at the address again.
#[cfg(test)]
pub(crate) fn one_to_check() -> Found {
    let strange = Strange::New {
        address: test_crew::mail("orders@roaster-pay.example"),
        from: Heard::Nowhere,
        about: FindingAbout::To,
    };
    Found {
        again: Again::of([&strange].into_iter(), 0),
        ..one_finding()
    }
}

#[cfg(test)]
#[path = "found_tests.rs"]
mod found_tests;
#[cfg(test)]
mod test_crew;
