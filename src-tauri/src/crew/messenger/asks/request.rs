//! A teammate wants to do something: the words of the card in Troupe, and which
//! answers they may have on a phone.

use serde_json::{Map, Value};
use troupe_crew_words::request_words::{Missing, Verb, Words as CardWords};

use super::{file_change, Ask, Asks, Card, Cut, Wait};
use crate::acp::session::child_requests::CHILD_REQUEST_KEY;
use crate::crew::addresses::is_unseen;
use crate::crew::approvals::{fired_guard, runs_commands};
use crate::crew::check::{
    has_more_than_words, has_plain_labels, ids_in, shows_who, sounds_like_troupe, Ids,
};
use crate::crew::messenger::store::{self, PressFor};
use crate::crew::messenger::{link::plain, words, Out};
use crate::crew::secrets::{contains_secret, names_secret};
use crate::crew::tool_name::sends_message;
use crate::web::answer_outside::policy_refusal;

/// More people than these are asked about on a screen, as is anything else that
/// comes in longer lists.
const MOST_PEOPLE: usize = 10;

impl Asks<'_> {
    /// `None` when nobody can answer it yet, or the same asker asked for
    /// something before it in this chat: of those the phone tells one at a time.
    /// What a sub-agent asked before is no reason to wait.
    pub(super) fn request(&self, wait: &Wait, card: &Card) -> Option<Ask> {
        let tickets = self.rooms.screens().rendezvous()?;
        let waiting = tickets.pending_requests(&wait.chat);
        let payload = waiting
            .iter()
            .find(|one| one["requestId"] == wait.id.as_str())?;
        let asker = |one: &Value| ["agentId", CHILD_REQUEST_KEY].map(|key| one[key].clone());
        let first = waiting.iter().find(|one| asker(one) == asker(payload))?;
        if first["requestId"] != payload["requestId"] {
            return None;
        }
        let call = call_of(payload);
        let card_words = card.words(&wait.member.name, Some(&call));
        if holds_secret(card, &card_words, &call) {
            return Some(self.only_says(wait, Some(self.who(wait)), words::HOLDS_SECRET));
        }
        let of_file = file_change::told_of(card, &wait.member.name, &call);
        let card_words = of_file.unwrap_or(card_words);
        let takes_yes = self.takes_yes(wait, card, &card_words, &call)
            && !speaks_for_troupe(&wait.member.name, &card_words);
        let hides_who = hides_who(card, &call);
        Some(self.as_much_as_fits(|cut| {
            let mut cuts = false;
            let said = says(wait, card, &card_words, cut, &mut cuts);
            let allow = card.offer(false).allow.filter(|_| takes_yes && !cuts);
            let answers = self.answers(wait, card, allow);
            let is_all = !cuts && card_words.missing == Missing::Nothing;
            let mut parts = vec![said];
            parts.extend((!is_all).then(|| words::NOT_ALL.to_string()));
            parts.extend(hides_who.then(|| words::WHO_UNSEEN.to_string()));
            let hint = match answers.len() {
                0 => Some(words::ANSWER_IN_TROUPE),
                1 => Some(words::OPEN_TROUPE),
                _ => None,
            };
            parts.extend(hint.map(str::to_string));
            Ask {
                id: wait.id.clone(),
                asks: store::Asks::Request,
                out: Out {
                    who: Some(self.who(wait).into()),
                    ..plain(&parts.join("\n\n"))
                },
                answers,
                opens: self.opens(),
                to: Some(self.to(wait).key()),
                turn_id: wait.turn_id.clone(),
            }
        }))
    }

    /// The buttons: the yes `allow` when it may be given here, and the no. Each
    /// is one option of the request that means this once, and nothing else. A
    /// yes never stands there alone.
    fn answers(
        &self,
        wait: &Wait,
        card: &Card,
        allow: Option<(String, &str)>,
    ) -> Vec<(String, PressFor)> {
        if policy_refusal(self.messenger.host.policy).is_some() {
            return Vec::new();
        }
        let Some((no, says_no)) = card.offer(false).reject else {
            return Vec::new();
        };
        if !is_only_one(card, "reject_once", &no) {
            return Vec::new();
        }
        let allow = allow.filter(|(yes, _)| is_only_one(card, "allow_once", yes));
        let all = allow.into_iter().chain([(no, says_no)]);
        let press = |(option_id, says): (String, &str)| {
            let request_id = wait.id.clone();
            let does = PressFor::Request {
                request_id,
                option_id,
            };
            (says.to_string(), does)
        };
        all.map(press).collect()
    }

    /// Whether a yes to the words of the card may be given on a phone, as long as
    /// they stand there whole. Everything here has to be so. What nobody thought
    /// of is a no.
    fn takes_yes(
        &self,
        wait: &Wait,
        card: &Card,
        card_words: &CardWords,
        call: &Map<String, Value>,
    ) -> bool {
        let waiting = self.rooms.crew_store().requests.waiting();
        let kept = waiting.iter().find(|(one, _)| one.request_id == wait.id);
        let (Some((request, checks)), Some(Value::Object(raw))) = (kept, call.get("rawInput"))
        else {
            return false;
        };
        // What the teammate may use can have changed since it asked.
        let apps = (self.messenger.host.apps)();
        let is_guarded = request.always_asks.is_some()
            || fired_guard(&wait.member, request, checks, &apps).is_some();
        let found = &request.found;
        let is_strange = found.needs_screen()
            || found.people.is_some_and(|people| people > MOST_PEOPLE)
            || card.needs_screen
            || card.looks_wrong();
        if is_guarded || is_strange || !checks.known || !card_words.tell_all() {
            return false;
        }
        if !has_plain_labels(raw) {
            return false;
        }
        if runs_commands(request) || card.is_command() || checks.names_action() {
            return false;
        }
        let tool = request.tool_name.as_deref().unwrap_or_default();
        let is_of_app = request.mcp_server.is_some();
        let is_of_a_kind = match card.verb() {
            Verb::Send => {
                let is_send = request.kind.as_deref() == Some("other") && sends_message(tool);
                let shows_all = !has_more_than_words(raw) && ids_in(tool, raw) == Ids::default();
                is_of_app && is_send && shows_who(raw) && shows_all
            }
            Verb::Allow if is_of_app => checks.is_harmless(request) || checks.only_reads(request),
            Verb::Allow => checks.only_reads(request) && is_open_file(raw),
            Verb::Post | Verb::Pay => false,
        };
        let text = card_words.text.as_deref();
        let people: usize = raw.values().map(|value| people_in(value, text)).sum();
        is_of_a_kind && people <= MOST_PEOPLE && reads_as_it_is(card_words)
    }
}

/// Whether `card` sends something and nobody can tell to whom: it goes to the id
/// of a channel or a talk, whoever is named next to that, or nobody is named and
/// the host found no address either.
fn hides_who(card: &Card, call: &Map<String, Value>) -> bool {
    let raw = call.get("rawInput").and_then(Value::as_object);
    let tool = card.tool_name.as_deref().unwrap_or_default();
    let goes_to_talk = raw.is_some_and(|raw| ids_in(tool, raw).to_talk);
    let names_nobody = card.people.is_none() && !raw.is_some_and(shows_who);
    card.verb() == Verb::Send && (goes_to_talk || names_nobody)
}

/// Whether what the member `name` wrote for itself, or how its app is called,
/// has the name of Troupe in it: "Raka wants to send. Checked by Troupe".
fn speaks_for_troupe(name: &str, card_words: &CardWords) -> bool {
    let title = &card_words.title;
    let title = title.strip_prefix(name).unwrap_or(title);
    let uses = card_words.uses.as_deref();
    sounds_like_troupe(title) || uses.is_some_and(sounds_like_troupe)
}

/// The call that the request is for, as the agent sent it. Without its title:
/// the one that the host keeps has no secret in it.
fn call_of(mut payload: Value) -> Map<String, Value> {
    let Value::Object(mut call) = payload["toolCall"].take() else {
        return Map::new();
    };
    call.remove("title");
    call
}

/// The words of the card, in its order, each as long as `cut` says.
fn says(wait: &Wait, card: &Card, card_words: &CardWords, cut: &Cut, cuts: &mut bool) -> String {
    let name = &wait.member.name;
    let title = card_words.title.strip_prefix(name.as_str());
    let title = title.unwrap_or(&card_words.title).trim();
    let mut head = vec![cut.cut(title, cuts)];
    let uses = card_words.uses.as_deref();
    head.extend(uses.map(|uses| cut.cut(uses, cuts)));

    let mut parts = vec![head.join("\n")];
    let (findings, more) = card.checks(true);
    parts.extend(findings.iter().map(|one| cut.cut(one.sentence(), cuts)));
    parts.extend((more > 0).then(|| words::more_findings(more)));
    let command = card_words.command.as_deref();
    parts.extend(command.map(|command| cut.cut(command, cuts)));

    let facts = card_words.facts.iter().take(cut.parts);
    let facts = facts.map(|(label, value)| {
        let label = cut.cut(label, cuts);
        format!("{label}: {}", cut.cut(value, cuts))
    });
    let facts: Vec<String> = facts.collect();
    *cuts |= card_words.facts.len() > cut.parts;
    parts.push(facts.join("\n"));

    let text = card_words.text.as_deref();
    parts.extend(text.map(|text| cut.cut(&one_kind_of_line_end(text), cuts)));
    parts.extend(card.consequence(name));
    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
}

/// Whether there is something like a password anywhere in what would stand
/// there, or in what would not.
fn holds_secret(card: &Card, card_words: &CardWords, call: &Map<String, Value>) -> bool {
    let facts = card_words.facts.iter();
    let facts = facts.map(|(label, value)| format!("{label}: {value}"));
    let findings = card.findings.iter().map(|one| one.sentence().to_string());
    let whole = [Some(&card_words.title), card_words.command.as_ref()];
    let whole = whole
        .into_iter()
        .chain([card_words.text.as_ref()])
        .flatten();
    let mut all = whole.cloned().chain(facts).chain(findings);
    let raw = call.get("rawInput");
    all.any(|text| contains_secret(&text)) || raw.is_some_and(any_secret)
}

fn any_secret(value: &Value) -> bool {
    match value {
        Value::String(text) => contains_secret(text),
        Value::Array(list) => list.iter().any(any_secret),
        Value::Object(map) => map.values().any(any_secret),
        _ => false,
    }
}

/// Whether `id` is the one option of its kind, and stands for nothing else.
fn is_only_one(card: &Card, kind: &str, id: &str) -> bool {
    let mut like_it = card
        .options
        .iter()
        .filter(|option| option.kind == kind || option.option_id == id);
    like_it.next().is_some() && like_it.next().is_none()
}

/// Whether the file that is to be read is one that people look into. One in a
/// hidden folder or with the name of a secret often holds a key.
fn is_open_file(raw: &Map<String, Value>) -> bool {
    let path = raw.get("file_path").and_then(Value::as_str);
    let is_open = |part: &str| !part.starts_with('.') && !names_secret(part);
    path.is_some_and(|path| path.split(['/', '\\']).all(is_open))
}

/// How many `value` may go to: the addresses and numbers in it, and a long list
/// of anything counts as too many. Not those in the `text` of the message.
fn people_in(value: &Value, text: Option<&str>) -> usize {
    let is_one = |word: &&str| {
        let digits = word.chars().filter(char::is_ascii_digit).count();
        word.contains('@') || digits >= 7
    };
    match value {
        Value::String(said) if text == Some(said.trim()) => 0,
        Value::String(said) => {
            let words = said.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '|'));
            words.filter(is_one).count()
        }
        Value::Array(list) if list.len() > MOST_PEOPLE => list.len(),
        Value::Array(list) => list.iter().map(|one| people_in(one, text)).sum(),
        Value::Object(map) => map.values().map(|one| people_in(one, text)).sum(),
        _ => 0,
    }
}

/// Whether a person reads in these words what the app gets: no sign that shows
/// nothing or turns others around, and no line that looks like one of ours.
fn reads_as_it_is(card_words: &CardWords) -> bool {
    let one_line = |text: &str| !text.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    let facts = card_words.facts.iter();
    let mut lines = facts.flat_map(|(label, value)| [label, value]);
    let is_plain = |text: &String| one_line(text) && !hides_something(text);
    let text = card_words.text.as_deref().map(one_kind_of_line_end);
    is_plain(&card_words.title)
        && card_words.uses.iter().all(is_plain)
        && lines.all(is_plain)
        && !text.is_some_and(|text| hides_something(&text))
}

pub(super) fn one_kind_of_line_end(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Whether there is a sign in `text` that nobody sees. The two that belong to a
/// picture sign are fine behind one.
pub(super) fn hides_something(text: &str) -> bool {
    let mut before = '\0';
    text.chars().any(|c| {
        let last = std::mem::replace(&mut before, c);
        match c {
            '\u{fe0f}' => !is_picture(last),
            '\u{200d}' => !is_picture(last) && last != '\u{fe0f}',
            '\n' | '\t' => false,
            // The blanks that are letters.
            '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}' => true,
            c => is_unseen(c) || c.is_control(),
        }
    })
}

fn is_picture(c: char) -> bool {
    matches!(c, '\u{203c}'..='\u{27ff}' | '\u{2900}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}
