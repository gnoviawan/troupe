//! How a group's conversation is laid out: which entries have a place of their own, in what order,
//! and what stands for several of them.

use std::collections::{BTreeMap, BTreeSet};

use super::{Cause, Entry, Message, Room, Turn, TurnState};

/// One thing the transcript draws, in reading order.
#[derive(Debug, PartialEq, Eq)]
pub enum Item<'a> {
    Message(&'a Message),
    Turn(&'a Turn),
    /// The hand-offs that led to a cap turn, oldest first, as one line. `open` also shows what
    /// they said.
    Chain { cap: &'a Turn, turns: Vec<&'a Turn>, open: bool },
    /// Everybody who reads, works or waits and does not write, those who run first. It comes last, and
    /// there is one at most.
    AtWork(Vec<&'a Turn>),
    /// Two or more who were stopped while they decided about one message.
    Stopped(Vec<&'a Turn>),
}

/// What the app knows of a turn beside what the room has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// Something of its own always shows: what it waits for, what was answered here, or what it left.
    pub shows: bool,
    /// It waits for the person, so its member does nothing now.
    pub needs: bool,
    /// When it asked the person for that, also once they answered.
    pub asked: Option<i64>,
    /// Its words stopped coming, and its member does something else.
    pub pauses: bool,
}

/// Where an entry stands: who wrote, asked or answered by when that was, then who writes by who began
/// first, then everybody else who is open. So nothing ever comes between two things that were sent.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// At that time, and a question after an answer of the same moment.
    Sent(i64, bool),
    Writes(usize),
    Open,
}

/// The transcript, laid out.
#[derive(Debug, Default)]
pub struct Reading<'a> {
    pub items: Vec<Item<'a>>,
    /// Every turn's hand-offs, in the order it asked.
    handed: BTreeMap<&'a str, Vec<&'a Turn>>,
    /// Hand-offs one collapsed line stands for.
    folded: BTreeSet<&'a str>,
}

/// One emoji on a message of the person, and who put it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction<'a> {
    pub emoji: &'a str,
    pub names: Vec<&'a str>,
}

/// What the host sends is one emoji. Anything that could be words is not drawn on a message.
fn is_one_sign(emoji: &str) -> bool {
    const LONGEST: usize = 16;
    !emoji.is_empty() && emoji.chars().count() <= LONGEST && !emoji.chars().any(|c| c.is_whitespace() || c.is_control() || c.is_ascii_alphabetic())
}

impl<'a> Reading<'a> {
    /// The plan card's rows under a turn: what it handed to others.
    pub fn plan(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.asked(id).filter(|t| t.state != TurnState::Refused && !self.folded.contains(t.id.as_str()))
    }

    /// Everything a turn asked of others, what the host turned down included.
    pub fn asked(&self, id: &str) -> impl Iterator<Item = &'a Turn> {
        self.handed.get(id).into_iter().flatten().copied()
    }
}

impl Room {
    /// The hand-off that led to this one. A turn that read the replies follows the last of them.
    fn before(&self, turn: &Turn) -> Option<&Turn> {
        let from = self.turn(turn.from_turn_id.as_deref()?)?;
        match from.cause {
            Cause::Handoff => Some(from),
            Cause::Replies => {
                let asked = self.handed(from.from_turn_id.as_deref()?);
                asked.into_iter().rfind(|t| t.seq < from.seq)
            }
            _ => None,
        }
    }

    /// The hand-offs that led to a cap turn, oldest first. Fewer than two are no chain.
    #[must_use]
    pub fn chain(&self, cap: &Turn) -> Vec<&Turn> {
        if cap.cause != Cause::Cap {
            return Vec::new();
        }
        let ran = |t: &&Turn| {
            t.cause == Cause::Handoff
                && t.state != TurnState::Refused
                && t.request_id == cap.request_id
                && t.seq < cap.seq
        };
        // The host need not say which turn hit the limit: it is the deepest one before it.
        let named = cap.from_turn_id.as_deref().and_then(|id| self.turn(id)).filter(ran);
        let mut next = named.or_else(|| self.turns().filter(ran).max_by_key(|t| (t.hop, t.seq)));
        let mut chain: Vec<&Turn> = Vec::new();
        while let Some(turn) = next.filter(|turn| chain.iter().all(|seen| seen.id != turn.id)) {
            chain.push(turn);
            next = self.before(turn);
        }
        chain.reverse();
        if chain.len() < 2 { Vec::new() } else { chain }
    }

    /// Lay the conversation out as any group chat is: what was sent by when it was, and who is still at
    /// it under all of that. `opened` has the cap turns whose chain is open.
    pub fn read<'a>(&'a self, detailed: bool, opened: &BTreeSet<String>, know: impl Fn(&Turn) -> Known) -> Reading<'a> {
        let mut reading = Reading::default();
        let in_talk = |entry: &&Entry| !matches!(entry, Entry::Turn(turn) if turn.quiet);
        let mut entries: Vec<(Place, i64, &Entry)> = Vec::new();
        for entry in self.entries.values().filter(in_talk) {
            let place = match entry {
                Entry::Message(message) => Place::Sent(message.at, false),
                Entry::Turn(turn) => self.place(turn, &know),
            };
            entries.push((place, entry.seq(), entry));
        }
        entries.sort_by_key(|(place, seq, _)| (*place, *seq));
        let retried: BTreeSet<&str> = self.turns().filter_map(|t| t.retry_of.as_deref()).collect();
        for turn in self.turns().filter(|t| t.cause == Cause::Handoff && !retried.contains(t.id.as_str())) {
            if let Some(from) = turn.from_turn_id.as_deref() {
                reading.handed.entry(from).or_default().push(turn);
            }
        }
        for turns in reading.handed.values_mut() {
            turns.sort_by_key(|t| t.seq);
        }
        // Detailed lists every hand-off where it was made, so nothing collapses there.
        let mut chains: Vec<(&Turn, Vec<&Turn>)> = Vec::new();
        for cap in self.turns().filter(|t| !detailed && t.cause == Cause::Cap) {
            let chain = self.chain(cap);
            if chain.is_empty() {
                continue;
            }
            if !opened.contains(&cap.id) {
                reading.folded.extend(chain.iter().map(|t| t.id.as_str()));
            }
            chains.push((cap, chain));
        }
        let said_nothing = |turn: &Turn| self.only_heard(turn) && !retried.contains(turn.id.as_str()) && !know(turn).shows;
        let mut stopped: BTreeMap<&str, Vec<&Turn>> = BTreeMap::new();
        let turns = entries.iter().filter_map(|(_, _, entry)| match entry {
            Entry::Turn(turn) => Some(turn.as_ref()),
            Entry::Message(_) => None,
        });
        for turn in turns.filter(|turn| turn.state == TurnState::Stopped && said_nothing(turn)) {
            stopped.entry(turn.request_id.as_str()).or_default().push(turn);
        }
        stopped.retain(|_, turns| turns.len() > 1);
        let mut at_work: Vec<&Turn> = Vec::new();
        for (_, _, entry) in entries {
            let turn = match entry {
                Entry::Message(message) => {
                    reading.items.push(Item::Message(message));
                    continue;
                }
                Entry::Turn(turn) => turn.as_ref(),
            };
            if let Some(turns) = stopped.get(turn.request_id.as_str())
                && turns.iter().any(|t| t.id == turn.id)
            {
                // The first of them stands for all.
                if turns[0].id == turn.id {
                    reading.items.push(Item::Stopped(turns.clone()));
                }
                continue;
            }
            if let Some(nth) = chains.iter().position(|(_, turns)| turns.iter().any(|t| t.id == turn.id)) {
                let (cap, turns) = chains.remove(nth);
                reading.items.push(Item::Chain { cap, turns, open: opened.contains(&cap.id) });
            }
            if turn.open() {
                let known = know(turn);
                if known.shows || self.speaks(turn) {
                    reading.items.push(Item::Turn(turn));
                }
                if self.is_at_work(turn, known) {
                    at_work.push(turn);
                }
                continue;
            }
            let folded = reading.folded.contains(turn.id.as_str());
            let retried = retried.contains(turn.id.as_str());
            if know(turn).shows || (!folded && self.stands_alone(&reading, turn, retried, detailed)) {
                reading.items.push(Item::Turn(turn));
            }
        }
        if !at_work.is_empty() {
            at_work.sort_by_key(|t| (t.state != TurnState::Running, t.started_at.unwrap_or(i64::MAX), t.seq));
            reading.items.push(Item::AtWork(at_work));
        }
        reading
    }

    /// One that asked the person stays where it did, also with their answer in it, until more is
    /// written.
    fn place(&self, turn: &Turn, know: impl Fn(&Turn) -> Known) -> Place {
        if !turn.open() {
            return Place::Sent(turn.sent_at(), false);
        }
        let (known, writes) = (know(turn), self.speaks(turn));
        match known.asked {
            Some(at) if known.needs || !writes => Place::Sent(at, true),
            None if known.needs => Place::Sent(i64::MAX, true),
            _ if writes => Place::Writes(self.live.began(&turn.id)),
            _ => Place::Open,
        }
    }

    /// Whether there are words of `turn` in the talk, all or the first of them.
    fn speaks(&self, turn: &Turn) -> bool {
        turn.said().or(self.writing(turn)).is_some()
    }

    /// Whether the member of `turn` reads, works or waits, so that the last row of the talk says so.
    #[must_use]
    pub fn is_at_work(&self, turn: &Turn, known: Known) -> bool {
        turn.open() && !known.needs && (known.pauses || !self.speaks(turn))
    }

    /// When the last thing was sent that is here.
    #[must_use]
    pub fn last_sent_at(&self) -> i64 {
        let at = |entry: &Entry| match entry {
            Entry::Message(message) => message.at,
            Entry::Turn(turn) if turn.open() => 0,
            Entry::Turn(turn) => turn.sent_at(),
        };
        self.entries.values().map(at).max().unwrap_or(0)
    }

    /// The turn whose answer comes last: who writes, of several the one who began last, and once
    /// nobody works any more the answer that was sent last.
    #[must_use]
    pub fn last_answer(&self) -> Option<&Turn> {
        let writes = self.turns().filter(|turn| turn.open() && self.speaks(turn));
        let writes = writes.max_by_key(|turn| (self.live.began(&turn.id), turn.seq));
        let is_busy = || self.turns().any(|turn| turn.state == TurnState::Running);
        writes.or_else(|| {
            let sent = self.turns().filter(|turn| turn.said().is_some() && !turn.open());
            sent.max_by_key(|turn| (turn.sent_at(), turn.seq)).filter(|_| !is_busy())
        })
    }

    /// The emoji on the message `message`, in the order its readers were asked.
    #[must_use]
    pub fn reactions(&self, message: &str) -> Vec<Reaction<'_>> {
        let mut turns: Vec<(&Turn, &str)> = self
            .all_turns()
            .filter(|turn| turn.request_id == message)
            .filter_map(|turn| Some((turn, turn.reaction.as_deref().filter(|emoji| is_one_sign(emoji))?)))
            .collect();
        turns.sort_by_key(|(turn, _)| turn.seq);
        // A member has one reaction on a message, the newest.
        let newest: BTreeMap<&str, i64> = turns.iter().map(|(turn, _)| (turn.member_id.as_str(), turn.seq)).collect();
        let mut out: Vec<Reaction<'_>> = Vec::new();
        for (turn, emoji) in turns.into_iter().filter(|(turn, _)| newest[turn.member_id.as_str()] == turn.seq) {
            match out.iter_mut().find(|one| one.emoji == emoji) {
                Some(one) => one.names.push(&turn.member_name),
                None => out.push(Reaction { emoji, names: vec![&turn.member_name] }),
            }
        }
        out
    }

    /// Whether its member heard a message and nothing came of it yet, neither words nor work for others.
    fn only_heard(&self, turn: &Turn) -> bool {
        turn.may_pass && turn.said().is_none() && !self.live.spoke(&turn.id) && self.handed(&turn.id).is_empty()
    }

    /// Whether the member of `turn` still decides whether to answer. What they do before the first
    /// word is not known here.
    #[must_use]
    pub fn decides(&self, turn: &Turn) -> bool {
        turn.open() && self.only_heard(turn)
    }

    /// Whether somebody read this message, and nobody said anything to it or is about to.
    #[must_use]
    pub fn only_read(&self, message: &str) -> bool {
        let mut heard = self.all_turns().filter(|turn| turn.request_id == message).peekable();
        heard.peek().is_some() && heard.all(|turn| turn.quiet)
    }

    /// Whether a turn that ended has something of its own to show, and not only a row under who asked.
    fn stands_alone(&self, reading: &Reading<'_>, turn: &Turn, retried: bool, detailed: bool) -> bool {
        if turn.state == TurnState::Refused {
            return false;
        }
        if turn.said().is_some() || reading.plan(&turn.id).next().is_some() {
            return true;
        }
        if retried {
            return false;
        }
        let quiet = turn.state != TurnState::Failed;
        match turn.cause {
            Cause::Replies if quiet => false,
            Cause::Handoff if turn.from_turn_id.as_deref().is_some_and(|id| self.turn(id).is_some()) => {
                detailed
            }
            _ => true,
        }
    }
}
