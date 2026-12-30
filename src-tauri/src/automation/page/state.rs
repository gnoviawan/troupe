//! What is kept of a page between two looks, and what a look makes of it. All
//! of it is one row, deleted with the routine. Nothing here fetches, stores or
//! reads a clock.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use troupe_protocol::ws::{CrewPageOver, CrewPagePrice, CrewPageProblem, CrewRoutinePage};

use super::compare::{changes, leave_out, steady, with_dates, with_only, Change, Restless};
use super::dates::{day_of, Days};
use super::fetch::{Mark, Refusal};
use super::look::{Looked, Reading};
use super::place::{is_known, remember, Found, Known, Memory, Place as PricePlace, MAX_KNOWN};
use super::{address, money, Notice, PageTell, PageWatch, PriceLimit};
use crate::automation::events::RunEvent;

const MINUTE_MS: i64 = 60 * 1000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
/// Runs for changes of one page and for questions about it in 24 hours. What changes
/// after that waits and comes together.
const MAX_TOLD_PER_DAY: usize = 4;
/// A place that changed in so many of the last looks changes all the time.
const RESTLESS_AFTER: usize = 3;
const LOOKS_KEPT: usize = 5;
/// Days with a look that are remembered: a computer may be off for a weekend.
const DAYS_KEPT: usize = 7;
/// A look that fails is told when the next one fails too: a site may stumble.
const TOLD_AFTER_FAILURES: u32 = 2;
/// This long without a look that worked, and a routine turns itself off. Both
/// need a few looks, as a computer that slept for a week did not look.
const GIVES_UP_AFTER_MS: i64 = 7 * DAY_MS;
const GIVES_UP_AFTER_FAILURES: u32 = 5;
const SILENT_FAILURES: u32 = 3;

/// The page of a routine as the last look left it.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::automation) struct PageState {
    /// Raised by each write, so that of two looks at once only one counts.
    pub(in crate::automation) serial: u64,
    /// Where the page was found at the first look. Every later one begins there
    /// and stays on its site.
    found_at: Option<String>,
    /// The last look, whatever came of it.
    pub(in crate::automation) tried_at: Option<i64>,
    looked_at: Option<i64>,
    /// The last days with a look after which `base` was known.
    looked_on: Vec<NaiveDate>,
    changed_at: Option<i64>,
    /// Given with what the last look read, when that is still known here.
    mark: Option<Mark>,
    /// The text that the next change is compared with, without what is left out.
    base: Vec<String>,
    /// The first of two looks a minute apart.
    check: Option<Check>,
    restless: Vec<Restless>,
    leaves_out: u32,
    /// The places that changed in each of the last looks.
    recent: Vec<Vec<Place>>,
    /// The places that differed from `base` at the last look.
    open: Vec<Place>,
    /// When something was told in the last 24 hours.
    told: Vec<i64>,
    waits: bool,
    price: Option<CrewPagePrice>,
    /// Where the price stood at the first look. One at another place never counts.
    price_at: Option<PricePlace>,
    /// Looks in a row at which it was gone and other prices were there.
    gone: u32,
    /// The price and those that may be it too, when nobody can tell.
    maybe: Vec<CrewPagePrice>,
    /// What each of those is known by that is in doubt, and in how many looks in a
    /// row there was a new one.
    doubts: Vec<(String, u64)>,
    doubted: u32,
    /// The doubts a person was told of, and when that was the last time.
    asked: Known,
    asked_at: Option<i64>,
    /// What a person knew of the page before they saved the routine again.
    before: Option<Memory>,
    /// Failed looks in a row, and those of them with an answer.
    failures: u32,
    answered: u32,
    failing_since: Option<i64>,
    /// Whether the person was told of these failures.
    is_told: bool,
    problem: Option<CrewPageProblem>,
    pub(in crate::automation) over: Option<CrewPageOver>,
    over_at: Option<i64>,
    /// What to go back to when the last run never reached its chat.
    undo: Option<Box<Undo>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Check {
    /// The routine was just turned on: what differs a minute later is left out.
    First(Vec<String>),
    /// Something changed; what is still so a minute later is told.
    Changed(Vec<String>),
    /// The price is under the limit. The price before that, for a person.
    Under(Option<String>),
}

/// A place on the page and what stood there, both as digests.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Place(String, String);

#[derive(Clone, Serialize, Deserialize)]
struct Undo {
    run_id: String,
    base: Vec<String>,
    changed_at: Option<i64>,
    asked: Known,
    asked_at: Option<i64>,
}

/// What a look led to.
pub(in crate::automation) enum Verdict {
    Quiet,
    /// The member is told.
    Tell(RunEvent),
    /// The person is told why the page cannot be read.
    Fail(CrewPageProblem),
}

/// When to look next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::automation) enum Next {
    AsPlanned,
    At(i64),
    /// The site asks not to come sooner. That may move the planned look later and
    /// never earlier.
    NotBefore(i64),
    /// The routine turns itself off.
    Never,
}

pub(in crate::automation) struct Judged {
    pub state: PageState,
    pub verdict: Verdict,
    pub next: Next,
}

impl PageState {
    /// What a look at the page of `watch` makes of it.
    pub(in crate::automation) fn judge(
        &self,
        watch: &PageWatch,
        looked: Result<Looked, Refusal>,
        now_ms: i64,
    ) -> Judged {
        let mut state = Self {
            undo: None,
            ..self.clone()
        };
        state.serial += 1;
        state.tried_at = Some(now_ms);
        let read = looked.and_then(|looked| match &watch.tell {
            PageTell::Changes => state.see_text(looked, now_ms),
            PageTell::PriceUnder(limit) => state.see_price(limit, looked, now_ms),
        });
        let (verdict, next) = match read {
            Ok(seen) => {
                state.looked_at = Some(now_ms);
                state.note_day(now_ms);
                (state.failures, state.answered) = (0, 0);
                (state.failing_since, state.is_told) = (None, false);
                state.problem = state.is_open().then_some(CrewPageProblem::PriceUnclear);
                seen
            }
            Err(refusal) => state.fail(refusal, now_ms),
        };
        Judged {
            state,
            verdict,
            next,
        }
    }

    /// Why the price that `reading` has cannot be watched for `watch` now. A
    /// person who turns it on sees that at once.
    pub(in crate::automation) fn refusal(
        watch: &PageWatch,
        reading: &Reading,
    ) -> Option<CrewPageProblem> {
        match &watch.tell {
            PageTell::Changes => (!reading.has_words()).then_some(CrewPageProblem::NeedsBrowser),
            PageTell::PriceUnder(limit) => match reading.prices.look(limit, None) {
                Ok(Found { price, .. }) => match price {
                    Some((price, _)) if price.amount < limit.under => {
                        Some(CrewPageProblem::AlreadyUnder)
                    }
                    Some(_) => None,
                    None => Some(CrewPageProblem::PriceUnclear),
                },
                Err(problem) => Some(problem),
            },
        }
    }

    /// What a routine that was saved again knows of its page: only what a person was
    /// asked about, or saw and did not pick.
    pub(in crate::automation) fn begun_anew(self) -> Self {
        let before = self.price_at.map(|place| place.memory(&self.asked));
        Self {
            asked_at: self.asked_at,
            before: before.or(self.before),
            ..Self::default()
        }
    }

    /// Takes over what a person knew of the page `before` they saved.
    pub(in crate::automation) fn recall(&mut self, before: &Self) {
        self.asked_at = before.asked_at;
        self.before.clone_from(&before.before);
        self.recall_known();
    }

    fn recall_known(&mut self) {
        if let Some(place) = self.price_at.as_mut() {
            if let Some(before) = self.before.take() {
                place.recall(&before);
            }
        }
    }

    /// Whether the page was not looked at yet, or only once since it was turned
    /// on. That starts nothing, so it does not wait for the hours.
    pub(in crate::automation) fn is_new(&self) -> bool {
        self.looked_at.is_none() || matches!(self.check, Some(Check::First(_)))
    }

    /// Whether the person was told that the page cannot be read, and it still
    /// cannot.
    pub(in crate::automation) fn is_failing(&self) -> bool {
        self.problem.is_some()
    }

    /// Whether a person was told to pick the price again. Whatever they save then
    /// begins anew, also when the words are the same.
    pub(in crate::automation) fn waits_for_pick(&self) -> bool {
        self.problem == Some(CrewPageProblem::PriceUnclear)
    }

    pub(super) fn found_at(&self) -> Option<&str> {
        self.found_at.as_deref()
    }

    pub(super) fn mark(&self) -> Option<&Mark> {
        self.mark.as_ref()
    }

    fn found(&mut self, reading: &Reading) {
        if self.found_at.is_none() {
            self.found_at = Some(reading.url.to_string());
        }
    }

    /// Not while a change waits for its second look: the older text is no longer
    /// what the page says on that day.
    fn note_day(&mut self, now_ms: i64) {
        let day = day_of(now_ms);
        if self.check.is_none() && self.looked_on.last() != Some(&day) {
            self.looked_on.push(day);
            let over = self.looked_on.len().saturating_sub(DAYS_KEPT);
            self.looked_on.drain(..over);
        }
    }

    fn see_text(&mut self, looked: Looked, now_ms: i64) -> Result<(Verdict, Next), Refusal> {
        let is_same = matches!(looked, Looked::Same);
        let lines = match looked {
            Looked::Read(reading) if !reading.has_words() => {
                return Err(CrewPageProblem::NeedsBrowser.into())
            }
            Looked::Read(reading) => {
                self.found(&reading);
                self.mark = reading.mark;
                reading.lines
            }
            Looked::Same => match &self.check {
                Some(Check::First(lines) | Check::Changed(lines)) => lines.clone(),
                Some(Check::Under(_)) | None => self.base.clone(),
            },
        };
        let days = Days::new(day_of(now_ms), &self.looked_on);
        let soon = Next::At(now_ms + MINUTE_MS);
        let first = match self.check.take() {
            Some(Check::First(first)) => {
                leave_out(&mut self.restless, &changes(&first, &lines, &days));
                self.settle(&lines);
                return Ok((Verdict::Quiet, Next::AsPlanned));
            }
            _ if self.looked_at.is_none() => {
                self.check = Some(Check::First(lines));
                return Ok((Verdict::Quiet, soon));
            }
            Some(Check::Changed(first)) => Some(first),
            Some(Check::Under(_)) | None => None,
        };
        let (now, left_out) = steady(&lines, &self.restless);
        let base = with_dates(&steady(&self.base, &self.restless).0, &now, &days);
        // `base` has nothing in it any more that is left out.
        if !is_same {
            self.leaves_out = u32::try_from(left_out).unwrap_or(u32::MAX);
        }
        let found = changes(&base, &now, &days);
        if found.is_empty() {
            self.base = now;
            self.waits = false;
            self.remember(&[], &days);
            return Ok((Verdict::Quiet, Next::AsPlanned));
        }
        self.base.clone_from(&base);
        if !self.may_tell(now_ms) {
            self.waits = true;
            // `base` is no longer what the site's mark stands for.
            self.mark = None;
            self.remember(&found, &days);
            return Ok((Verdict::Quiet, Next::AsPlanned));
        }
        let Some(first) = first else {
            self.check = Some(Check::Changed(lines));
            return Ok((Verdict::Quiet, soon));
        };
        let before = changes(&base, &steady(&first, &self.restless).0, &days);
        let counts = |change: &&Change| before.iter().any(|before| before.says(change, &days));
        let taken: Vec<&Change> = found.iter().filter(counts).collect();
        self.remember(&found, &days);
        let is_all = taken.len() == found.len();
        if !is_all {
            self.mark = None;
        }
        if taken.is_empty() {
            return Ok((Verdict::Quiet, Next::AsPlanned));
        }
        let new_base = if is_all {
            now
        } else {
            with_only(&base, &taken)
        };
        let base = std::mem::replace(&mut self.base, new_base);
        self.undo = self.undo_with(base);
        self.changed_at = Some(now_ms);
        self.told.push(now_ms);
        self.waits = false;
        let items = taken.iter().map(|change| shown(change)).collect();
        let event = RunEvent::of_page(self.address(), items);
        Ok((Verdict::Tell(event), Next::AsPlanned))
    }

    /// Takes the second look after it was turned on as what is known.
    fn settle(&mut self, lines: &[String]) {
        let (base, left_out) = steady(lines, &self.restless);
        self.base = base;
        self.leaves_out = u32::try_from(left_out).unwrap_or(u32::MAX);
    }

    /// Notes which places changed, and leaves out those that do all the time.
    fn remember(&mut self, found: &[Change], days: &Days) {
        let place = |change: &Change| Place(change.above.clone(), change.now_digest(days));
        // What only waits to be told did not change again.
        let known = std::mem::take(&mut self.open);
        let gone = found.iter().filter(|change| change.has_gone());
        let changed = gone.map(place).filter(|place| !known.contains(place));
        self.recent.push(changed.collect());
        self.open = found.iter().map(place).collect();
        let over = self.recent.len().saturating_sub(LOOKS_KEPT);
        self.recent.drain(..over);
        let often = |change: &&Change| {
            let looks = self.recent.iter();
            let times = looks.filter(|look| look.iter().any(|place| place.0 == change.above));
            times.count() >= RESTLESS_AFTER
        };
        let restless: Vec<Change> = found.iter().filter(often).cloned().collect();
        leave_out(&mut self.restless, &restless);
    }

    fn see_price(
        &mut self,
        limit: &PriceLimit,
        looked: Looked,
        now_ms: i64,
    ) -> Result<(Verdict, Next), Refusal> {
        let price = match looked {
            Looked::Read(reading) => {
                let found = reading.prices.look(limit, self.price_at.as_ref())?;
                (self.maybe, self.doubts) = (found.prices, found.doubts);
                self.found(&reading);
                let Some((price, at)) = found.price else {
                    self.gone = self.gone.saturating_add(1);
                    self.check = None;
                    // It stands for a page that had the price.
                    self.mark = None;
                    return Ok(self.question(limit, now_ms));
                };
                self.gone = 0;
                self.price_at = Some(at);
                self.recall_known();
                self.mark = reading.mark;
                price
            }
            Looked::Same => self.price.clone().ok_or(CrewPageProblem::NoAnswer)?,
        };
        let before = self.price.replace(price.clone());
        if before
            .as_ref()
            .is_some_and(|before| before.amount != price.amount)
        {
            self.changed_at = Some(now_ms);
        }
        if price.amount >= limit.under {
            self.check = None;
            return Ok(self.question(limit, now_ms));
        }
        let Some(Check::Under(before)) = self.check.take() else {
            self.check = Some(Check::Under(before.map(|before| before.shown)));
            return Ok((Verdict::Quiet, Next::At(now_ms + MINUTE_MS)));
        };
        self.over = Some(CrewPageOver::Reached);
        self.over_at = Some(now_ms);
        self.undo = self.undo_with(Vec::new());
        let mut item = json!({
            "price": price.shown,
            "limit": format!("under {}", money(limit.under, &limit.currency)),
        });
        for (name, words) in [("was", before), ("beside", price.beside)] {
            if let Some(words) = words {
                item[name] = Value::String(words);
            }
        }
        let event = RunEvent::of_page(self.address(), vec![item]);
        Ok((Verdict::Tell(event), Next::Never))
    }

    fn fail(&mut self, refusal: Refusal, now_ms: i64) -> (Verdict, Next) {
        let Refusal {
            problem,
            not_before,
        } = refusal;
        let since = *self.failing_since.get_or_insert(now_ms);
        self.failures = self.failures.saturating_add(1);
        let is_silent = problem == CrewPageProblem::NoAnswer;
        if !is_silent {
            self.answered = self.answered.saturating_add(1);
        }
        if now_ms - since >= GIVES_UP_AFTER_MS && self.failures >= GIVES_UP_AFTER_FAILURES {
            self.problem = Some(problem);
            self.over = Some(CrewPageOver::GaveUp);
            self.over_at = Some(now_ms);
            self.undo = self.undo_with(Vec::new());
            let event = RunEvent {
                notice: Some(Notice::Stopped { why: problem }),
                ..RunEvent::of_page(self.address(), Vec::new())
            };
            return (Verdict::Tell(event), Next::Never);
        }
        let tells = if is_silent {
            now_ms - since >= DAY_MS && self.failures >= SILENT_FAILURES
        } else {
            self.answered >= TOLD_AFTER_FAILURES
        };
        if tells || self.is_told {
            self.problem = Some(problem);
        }
        let verdict = if tells && !self.is_told {
            self.is_told = true;
            Verdict::Fail(problem)
        } else {
            Verdict::Quiet
        };
        (verdict, not_before.map_or(Next::AsPlanned, Next::NotBefore))
    }

    /// Whether a person has not said yet which amount is the price.
    fn is_open(&self) -> bool {
        self.gone.max(self.doubted) >= TOLD_AFTER_FAILURES
            || self.doubts.iter().any(|doubt| is_known(&self.asked, doubt))
    }

    /// Asks a person about all doubts when one of them is new and still there a minute
    /// later. Not twice in a day: a list of products changes all the time, and what is
    /// still there tomorrow is asked about then.
    fn question(&mut self, limit: &PriceLimit, now_ms: i64) -> (Verdict, Next) {
        let is_new = |doubt: &(String, u64)| !is_known(&self.asked, doubt);
        if !self.doubts.iter().any(is_new) {
            self.doubted = 0;
            return (Verdict::Quiet, Next::AsPlanned);
        }
        self.doubted = self.doubted.saturating_add(1);
        let was_today = self.asked_at.is_some_and(|at| now_ms - at < DAY_MS);
        if was_today || !self.may_tell(now_ms) {
            return (Verdict::Quiet, Next::AsPlanned);
        }
        if self.doubted < TOLD_AFTER_FAILURES {
            return (Verdict::Quiet, Next::At(now_ms + MINUTE_MS));
        }
        self.undo = self.undo_with(Vec::new());
        if self.asked.len() >= MAX_KNOWN {
            self.asked.clear();
        }
        remember(&mut self.asked, &self.doubts.iter().cloned().collect());
        self.asked_at = Some(now_ms);
        self.doubted = 0;
        self.told.push(now_ms);
        let mut may_be = self.maybe.clone();
        may_be.retain(|price| price.amount < limit.under);
        let items = may_be.iter().map(|price| {
            let mut item = json!({ "price": price.shown });
            if let Some(words) = &price.beside {
                item["beside"] = Value::String(words.clone());
            }
            item
        });
        let event = RunEvent::of_page(self.address(), items.collect());
        let amounts = may_be.iter().map(|it| money(it.amount, &it.currency));
        let notice = Notice::PriceUnclear {
            may_be: amounts.collect(),
            limit: money(limit.under, &limit.currency),
        };
        let event = RunEvent {
            notice: Some(notice),
            ..event
        };
        (Verdict::Tell(event), Next::AsPlanned)
    }

    fn may_tell(&mut self, now_ms: i64) -> bool {
        self.told.retain(|at| *at > now_ms - DAY_MS);
        self.told.len() < MAX_TOLD_PER_DAY
    }

    /// What to go back to, before anything is told: `base`, and all as it is now.
    fn undo_with(&self, base: Vec<String>) -> Option<Box<Undo>> {
        Some(Box::new(Undo {
            run_id: String::new(),
            base,
            changed_at: self.changed_at,
            asked: self.asked.clone(),
            asked_at: self.asked_at,
        }))
    }

    fn address(&self) -> String {
        self.found_at.clone().unwrap_or_default()
    }

    /// `run_id` tells the member what this look found.
    pub(in crate::automation) fn told_by(&mut self, run_id: &str) {
        if let Some(undo) = self.undo.as_mut() {
            undo.run_id = run_id.to_string();
        }
    }

    /// The run `run_id` never reached its chat, so what it was to tell is new
    /// again. `false` when that is not what the last run told.
    pub(in crate::automation) fn take_back(&mut self, run_id: &str) -> bool {
        let Some(undo) = self.undo.take_if(|undo| undo.run_id == run_id) else {
            return false;
        };
        self.serial += 1;
        self.changed_at = undo.changed_at;
        (self.asked, self.asked_at) = (undo.asked, undo.asked_at);
        if self.over.take().is_some() {
            self.over_at = None;
        } else {
            self.base = undo.base;
            self.told.pop();
            self.open.clear();
        }
        self.check = None;
        self.mark = None;
        true
    }

    /// How it stands, for a person. `next_look_at` is `None` while it is off.
    pub(in crate::automation) fn view(
        &self,
        watch: &PageWatch,
        next_look_at: Option<i64>,
    ) -> CrewRoutinePage {
        let at = |at: Option<i64>| at.and_then(|at| u64::try_from(at).ok());
        let asked = address::read(&watch.url).ok();
        let found_at = self.found_at.clone();
        CrewRoutinePage {
            found_at: found_at.filter(|found| asked.is_none_or(|asked| asked.as_str() != found)),
            looked_at: at(self.looked_at),
            changed_at: at(self.changed_at),
            next_look_at: at(next_look_at),
            price: self.price.clone(),
            prices: if self.waits_for_pick() {
                self.maybe.clone()
            } else {
                Vec::new()
            },
            leaves_out: self.leaves_out,
            waits: self.waits,
            problem: self.problem,
            over: self.over,
            over_at: at(self.over_at),
        }
    }
}

/// A change as the member reads it.
fn shown(change: &Change) -> Value {
    let mut item = json!({ "was": change.was, "now": change.now });
    if let Some(after) = &change.after {
        item["after"] = Value::String(after.clone());
    }
    item
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
