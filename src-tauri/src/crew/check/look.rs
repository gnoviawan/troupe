//! From a request to what is strange in it, before anybody is told of it, and
//! from its answer to what is known.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use super::known::Known;
use super::{
    again, amounts, parts, says, Address, AddressKind, Again, Almost, Around, FindingAbout,
    FindingKind, Found, Heard, Likeness, Link, Parts, Strange, Taught, MAX_FINDINGS,
};
use crate::crew::draft::DraftText;
use crate::crew::requests::{ApprovalRequest, Files};
use crate::crew::store::now_ms;
use crate::crew::{CrewError, CrewStore};
use crate::telemetry::crash;

/// A request that takes longer is worth a warning. It is cut by its length
/// ([`parts`]), so it never takes much longer.
const SLOW: Duration = Duration::from_millis(100);
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

impl CrewStore {
    /// What is strange in `request`, whose call has `arguments`. Call it before
    /// [`Self::approve_request`], and only for a call that leaves the host.
    ///
    /// When it fails, the request goes on as if nothing was found: the guards
    /// that are no part of this still stand.
    pub fn look_into(&self, request: &ApprovalRequest, arguments: Option<&Value>) -> Found {
        let crew = self.state();
        let member = request.member_id.as_deref().and_then(|id| crew.member(id));
        let (Some(member), Some(arguments)) = (member, arguments) else {
            return Found::default();
        };
        // What tools gave may still be read on another thread.
        self.known.catch_up();
        let began = Instant::now();
        let chat = &request.session_id;
        let tool_name = request.tool_name.as_deref();
        let look = || {
            let words = DraftText::for_call(request.kind.as_deref(), tool_name, arguments);
            let words = words.as_ref().map(DraftText::as_str);
            find(&self.known, chat, &member.name, tool_name, arguments, words)
        };
        let found = match crash::quietly(look) {
            Ok(Some(found)) => found,
            Ok(None) => return Found::default(),
            Err(place) => {
                log::warn!("[crew-approvals] a request could not be looked into: {place}");
                return Found::default();
            }
        };
        let took = began.elapsed();
        if took > SLOW {
            log::warn!(
                "[crew-approvals] looking into a request took {} ms",
                took.as_millis()
            );
        }
        if let Some(line) = self.looks.count(now_ms() / DAY_MS, &found) {
            log::info!("[crew-approvals] {line}");
        }
        found
    }

    /// The agent has `option` as the answer to the request `id`. A yes makes
    /// known what was in it, a no teaches nothing.
    pub fn answered(&self, id: &str, option: Option<String>) -> Result<(), CrewError> {
        let taught = self.requests.taught_by(id, option.as_deref());
        self.requests.note_given(id, option.as_deref());
        let saved = self.requests.answer(id, option, None, None);
        if let Some((chat, taught)) = taught {
            self.let_through(&chat, &taught);
        }
        saved
    }

    /// A request of `chat` was let through.
    pub(in crate::crew) fn let_through(&self, chat: &str, taught: &Taught) {
        if !taught.addresses.is_empty() {
            self.known.went(chat, &taught.addresses, &taught.sources);
        }
    }

    /// What a notification says of the waiting request `id` when it needs a
    /// screen. No address and no amount.
    pub fn look_first(&self, id: &str) -> Option<String> {
        let read = |request: &ApprovalRequest| {
            let first = request.found.findings.first();
            let check = first.map(|first| says::to_check(first.kind, first.about));
            Some((
                check.or_else(|| request.found.files.to_check())?,
                request.member_id.clone()?,
                request.always_asks.clone(),
            ))
        };
        let (check, member, guard) = self.requests.read_waiting(id, read).flatten()?;
        let crew = self.state();
        let who = crew
            .member(&member)
            .map_or("A teammate", |member| member.name.as_str());
        Some(says::look_first(who, guard.as_deref(), check))
    }
}

/// `None` for a call that goes to nobody.
fn find(
    known: &Known,
    chat: &str,
    who: &str,
    tool_name: Option<&str>,
    arguments: &Value,
    words: Option<&str>,
) -> Option<Found> {
    let parts = parts::of(tool_name, arguments)?;
    let around = Around::of(&parts, arguments, words);
    let strange = strange_in(&parts, known, chat);
    known.asks_for(chat, &parts.to);
    let sources = strange.iter().filter_map(|one| match one {
        Strange::New {
            from: Heard::Stood { source, .. },
            ..
        } => Some(*source),
        _ => None,
    });
    let sources = sources.collect();
    // The card has these first, and no more than it can show.
    let alike = strange.iter().filter_map(|one| match one {
        Strange::Alike { address, .. } => Some(address.clone()),
        _ => None,
    });
    let alike: Vec<Address> = alike.take(MAX_FINDINGS).collect();
    let (findings, more) = says::findings(&strange, who);
    let looked_at = known.looked_at(chat);
    let request = again::request_of(&parts, arguments);
    let is_left = |one: &&Strange| !looked_at.contains(&again::id_of(one, request));
    let again = Again::of(strange.iter().filter(is_left), request);
    let things = Again::of(strange.iter(), request).count();
    let has_looked = !strange.is_empty() && again.is_empty();
    let Parts {
        to,
        people,
        accounts,
        links,
        ..
    } = parts;
    let goes_to = links.into_iter().map(|link| link.goes_to);
    let addresses = to.into_iter().chain(accounts).chain(goes_to);
    let addresses = addresses.chain(alike).collect();
    Some(Found {
        findings,
        more,
        people,
        taught: Arc::new(Taught { addresses, sources }),
        again,
        looked_again: has_looked.then(|| says::looked_again(who, things)),
        files: Files::default(),
        around: Some(around),
        before: None,
    })
}

/// What goes out, minus what is known.
fn strange_in(parts: &Parts, known: &Known, chat: &str) -> Vec<Strange> {
    let talk = known.talk(chat);
    let mut strange = Vec::new();
    // "Tell Rani that Sari is at sari@shop.example": it stands in the words.
    let in_words = |one: &Address| parts.mentioned.iter().any(|it| is_same(it, one));
    let goes_to = |one: &Address| parts.to.iter().any(|to| is_same(to, one));
    // One line is enough to say that it goes somewhere else.
    let mut named = None;
    if !talk.named.iter().any(goes_to) {
        let as_pressed = talk.pressed.iter().any(goes_to);
        let pressed = talk.pressed.iter().filter(|_| !as_pressed);
        let wrote = talk.named.iter().map(|named| (named, false));
        let mut all = wrote.chain(pressed.map(|named| (named, true)));
        named = all.find(|(named, _)| !in_words(named));
    }
    for address in &parts.to {
        let from = known.heard(chat, address);
        let address = address.clone();
        let about = FindingAbout::To;
        if let Some(almost) = almost(known, chat, &address, from) {
            strange.push(Strange::Alike {
                address,
                almost,
                about,
            });
            continue;
        }
        if from == Heard::Known {
            continue;
        }
        if address.kind == AddressKind::Mail {
            if let Some((named, by_message)) = named.take() {
                strange.push(Strange::Elsewhere {
                    address: address.clone(),
                    named: named.clone(),
                    by_message,
                });
                // Where a new one stood is told beside what an AI wrote.
                if !by_message {
                    continue;
                }
            }
        }
        if is_new(from) {
            strange.push(Strange::New {
                address,
                from,
                about,
            });
        }
    }
    for account in &parts.accounts {
        let from = known.heard(chat, account);
        if from != Heard::Known {
            strange.push(Strange::Account {
                address: account.clone(),
                from,
                about: if parts.pays {
                    FindingAbout::To
                } else {
                    FindingAbout::Words
                },
            });
        }
    }
    let links = parts.links.iter();
    strange.extend(links.filter_map(|link| strange_link(link, known, chat)));
    for address in &parts.mentioned {
        let from = known.heard(chat, address);
        if let Some(almost) = almost(known, chat, address, from) {
            strange.push(Strange::Alike {
                address: address.clone(),
                almost,
                about: FindingAbout::Words,
            });
        }
    }
    let slips = amounts::slips(parts, &talk.figures);
    strange.extend(slips.into_iter().map(Strange::Amount));
    strange
}

fn strange_link(link: &Link, known: &Known, chat: &str) -> Option<Strange> {
    let address = link.goes_to.clone();
    if let Some(says) = &link.says {
        return Some(Strange::Link {
            says: says.clone(),
            goes_to: address,
        });
    }
    let from = known.heard(chat, &address);
    if link.is_short {
        return (from != Heard::Known).then_some(Strange::Short { address });
    }
    let about = FindingAbout::Words;
    if let Some(almost) = almost(known, chat, &address, from) {
        return Some(Strange::Alike {
            address,
            almost,
            about,
        });
    }
    is_new(from).then_some(Strange::New {
        address,
        from,
        about,
    })
}

/// The known one that `address` looks like. A party with almost the name of
/// another customer is no sign of anything.
fn almost(known: &Known, chat: &str, address: &Address, from: Heard) -> Option<Almost> {
    let almost = known.almost(chat, address)?;
    let is_customer = almost.likeness == Likeness::Name && from == Heard::Party;
    (!is_customer).then_some(almost)
}

/// Whether it is strange that `from` is all that is known of an address.
fn is_new(from: Heard) -> bool {
    match from {
        Heard::Known | Heard::Party => false,
        Heard::Stood { is_quiet, .. } => !is_quiet,
        Heard::OnPhone | Heard::Nowhere | Heard::CannotTell => true,
    }
}

fn is_same(one: &Address, other: &Address) -> bool {
    one.kind == other.kind && one.key == other.key
}

/// How many requests of a day were looked into, and what was strange in them.
#[derive(Default)]
pub(in crate::crew) struct Looks(Mutex<Day>);

#[derive(Default)]
struct Day {
    day: u64,
    looks: usize,
    strange: usize,
    /// Requests, not findings.
    kinds: BTreeMap<FindingKind, usize>,
}

impl Looks {
    /// Counts one of `day`. The first one of a day answers with a line about
    /// the day before it.
    fn count(&self, day: u64, found: &Found) -> Option<String> {
        let mut held = self.0.lock();
        let before = (held.day != day).then(|| {
            let new = Day {
                day,
                ..Day::default()
            };
            std::mem::replace(&mut *held, new)
        });
        held.looks += 1;
        held.strange += usize::from(found.needs_screen());
        let mut kinds: Vec<FindingKind> = found.findings.iter().map(|f| f.kind).collect();
        kinds.dedup();
        for kind in kinds {
            *held.kinds.entry(kind).or_default() += 1;
        }
        before.filter(|before| before.looks > 0).map(|before| {
            let kinds = before.kinds.iter().map(|(kind, n)| format!("{kind:?} {n}"));
            let kinds: Vec<String> = kinds.collect();
            format!(
                "{} requests looked into that day, {} with something strange [{}]",
                before.looks,
                before.strange,
                kinds.join(", ")
            )
        })
    }
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "look_button_tests.rs"]
mod button_tests;
