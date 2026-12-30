//! The "A web page" side of the routine dialog: which page, what a person waits for there, what
//! Troupe found when it looked, and its round trip to the host's `when`. Nothing is looked at before
//! somebody presses.

use model::crew_routine_page::{self as pages, DEFAULT_CADENCE, Limit, Tell, Watch, address, digits, money, same_price, typed_amount};
use model::crew_routines::CrewRoutine;
use rune::TextEdit;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{CrewPagePrice, CrewPageProblem, CrewPageTried, WsError};
use ui::overlay::ToastKind;

use super::{ABOVE, Draft, Field, PagePart};
use crate::State;
use crate::crew::app_source::issues;
use crate::crew::members::Call;
use crate::crew::routine_commands::words;
use crate::crew::routine_event::Rhythm;
use crate::crew::routines::{Act, Then};
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

const ENTER_ADDRESS: &str = "Enter the address of a page, like toko.example/kopi.";
const ENTER_LIMIT: &str = "Enter an amount, like 900.000.";
const DROPPED: &str = "The connection dropped before the page answered. Try again.";
const UNREADABLE: &str = "Troupe couldn't read what it found there.";

/// How far a look at the page is.
pub(crate) enum Look {
    Not,
    /// The call on the wire. Typing another address drops its answer.
    Asking(u64),
    Found { address: String, tried: CrewPageTried },
    Failed(String),
}

/// One price of a page: its currency, and the words beside it where there are several.
#[derive(Clone, PartialEq, Eq)]
struct Pick {
    currency: String,
    beside: Option<String>,
}

pub(crate) struct PageForm {
    pub url: TextEdit,
    /// It waits for a price, not for a change.
    pub price: bool,
    pub under: TextEdit,
    pub rhythm: Rhythm,
    pub look: Look,
    picked: Option<Pick>,
    /// The price of a stored routine, as its last look found it.
    now: Option<String>,
    /// The address typed led to the one that is there now.
    pub led: bool,
    /// The press that waits for the look.
    pub wanted: Option<Then>,
    /// The look came of a press on the main button, which is to be pressed again.
    pub check_first: bool,
    /// What came of a press on a button is further up, maybe out of sight: the form scrolls there.
    pub shows: bool,
    /// The trigger as the host has it, with whatever this client does not know.
    kept: Value,
    /// A person turned that on, so they know the page.
    known: bool,
    /// It is on, and waits for a person to say which price it is now. The host looks anew at any
    /// save of it.
    pub mends: bool,
    touched: bool,
}

impl Default for PageForm {
    fn default() -> Self {
        Self {
            url: TextEdit::default(),
            price: false,
            under: TextEdit::default(),
            rhythm: Rhythm::new(DEFAULT_CADENCE),
            look: Look::Not,
            picked: None,
            now: None,
            led: false,
            wanted: None,
            check_first: false,
            shows: false,
            kept: Value::Null,
            known: false,
            mends: false,
            touched: false,
        }
    }
}

fn said(part: PagePart, why: &str) -> (Field, String) {
    (Field::Page(part), why.to_owned())
}

impl PageForm {
    /// Take the stored routine's page.
    pub fn load(&mut self, when: &Value, routine: &CrewRoutine) {
        let watch = Watch::parse(when);
        let url = when.get("url").and_then(Value::as_str).unwrap_or_default();
        let mends = routine.enabled && routine.page_problem() == Some(CrewPageProblem::PriceUnclear);
        *self = Self { kept: when.clone(), known: !routine.proposed, mends, ..Self::default() };
        self.url.replace_text(url);
        self.rhythm.load(when);
        self.now = routine.page.as_ref().and_then(|page| page.price.as_ref()).map(pages::price_words);
        if let Some(Watch { tell: Tell::Under(limit), .. }) = watch {
            self.price = true;
            self.under.replace_text(digits(limit.under, &limit.currency));
            self.picked = Some(Pick { currency: limit.currency, beside: limit.beside });
        }
    }

    /// The host has a newer trigger. What is on screen was changed here, and stays.
    pub fn rebase(&mut self, when: &Value) {
        self.kept = when.clone();
    }

    /// Nobody has put anything in it.
    pub fn blank(&self) -> bool {
        self.url.text.trim().is_empty() && self.under.text.trim().is_empty() && !self.price && self.rhythm.is_new()
    }

    /// The whole address on screen, when it can be one.
    pub fn address(&self) -> Option<String> {
        address(&self.url.text)
    }

    pub fn asking(&self) -> bool {
        matches!(self.look, Look::Asking(_))
    }

    pub(in crate::crew) fn asks(&self, call: u64) -> bool {
        matches!(self.look, Look::Asking(asked) if asked == call)
    }

    /// A trigger that only the host can read, as nobody changed it.
    pub fn unread(&self) -> bool {
        !self.touched && self.kept.is_object() && Watch::parse(&self.kept).is_none()
    }

    /// Another address: what was found, and the price that was picked, was somewhere else.
    pub fn url_changed(&mut self) {
        self.touched = true;
        self.led = false;
        self.check_first = false;
        self.wanted = None;
        let there = match &self.look {
            Look::Found { address, .. } => self.address().as_ref() == Some(address),
            Look::Not => self.address().as_deref() == self.stored_url(),
            Look::Asking(_) | Look::Failed(_) => false,
        };
        if !there {
            self.look = Look::Not;
            self.picked = None;
            self.now = None;
        }
    }

    pub fn set_price(&mut self, price: bool) {
        self.price = price;
        self.touched = true;
        self.check_first = false;
    }

    pub fn tried(&self) -> Option<&CrewPageTried> {
        match &self.look {
            Look::Found { tried, .. } => Some(tried),
            _ => None,
        }
    }

    pub fn pick(&mut self, price: &CrewPagePrice) {
        self.picked = Some(Pick { currency: price.currency.clone(), beside: price.beside.clone() });
        self.touched = true;
    }

    /// The price that is watched, among those the last look found.
    pub fn picked_price(&self) -> Option<&CrewPagePrice> {
        let pick = self.picked.as_ref()?;
        same_price(&self.tried()?.prices, &pick.currency, pick.beside.as_deref())
    }

    /// "Rp 1.150.000", of the last look there was, here or on the host.
    pub fn price_now(&self) -> Option<String> {
        self.picked_price().map(pages::price_words).or_else(|| self.now.clone().filter(|_| self.tried().is_none()))
    }

    pub fn currency(&self) -> Option<&str> {
        self.picked.as_ref().map(|pick| pick.currency.as_str())
    }

    /// "Under Rp 900.000", as far as it is filled in.
    pub fn short_words(&self) -> String {
        let site = self.address().map_or_else(|| "a page".to_owned(), |url| pages::site(&url).to_owned());
        let limit = self.currency().filter(|_| self.price).zip(typed_amount(&self.under.text));
        match limit {
            Some((currency, under)) => format!("Under {}", money(under, currency)),
            None if self.price => format!("A lower price at {site}"),
            None => format!("Changes at {site}"),
        }
    }

    /// Somebody saw what is at the address on screen, or turned it on before.
    pub fn seen(&self) -> bool {
        let Some(here) = self.address() else { return false };
        match &self.look {
            Look::Found { address, .. } => *address == here,
            _ => self.known && !self.mends && self.stored_url() == Some(here.as_str()) && (!self.price || self.picked.is_some()),
        }
    }

    fn stored_url(&self) -> Option<&str> {
        self.kept.get("url").and_then(Value::as_str)
    }

    fn found(&mut self, address: String, tried: CrewPageTried) {
        if let Some(pick) = &self.picked
            && same_price(&tried.prices, &pick.currency, pick.beside.as_deref()).is_none()
        {
            self.picked = None;
        }
        if let [only] = pages::choices(&tried.prices).as_slice() {
            self.picked = Some(Pick { currency: only.currency.clone(), beside: only.beside.clone() });
        }
        let address = match &tried.found_at {
            Some(there) if *there != address => {
                self.url.replace_text(there);
                self.led = true;
                there.clone()
            }
            _ => address,
        };
        self.look = Look::Found { address, tried };
    }

    /// The host's `when`. What was not changed goes back as it came.
    pub fn when(&self, zone: &str) -> Result<Value, (Field, String)> {
        if self.unread() {
            return Ok(self.kept.clone());
        }
        let address = self.address().ok_or_else(|| said(PagePart::Address, ENTER_ADDRESS))?;
        let hours = self.rhythm.hours(zone).map_err(|why| (Field::When, why))?;
        let tell = if self.price {
            let under = typed_amount(&self.under.text).ok_or_else(|| said(PagePart::Tell, ENTER_LIMIT))?;
            let pick = self.picked.clone().ok_or_else(|| self.no_pick())?;
            Tell::Under(Limit { under, currency: pick.currency, beside: pick.beside })
        } else {
            Tell::Changes
        };
        let stored = Watch::parse(&self.kept);
        let mut out = self.kept.as_object().filter(|_| stored.is_some()).cloned().unwrap_or_else(Map::new);
        if stored.as_ref().map(|stored| &stored.url) != Some(&address) {
            out.insert("kind".to_owned(), json!("page"));
            out.insert("url".to_owned(), json!(address));
        }
        if stored.as_ref().map(|stored| &stored.tell) != Some(&tell) {
            for field in ["under", "currency", "beside"] {
                out.shift_remove(field);
            }
            match tell {
                Tell::Changes => {
                    out.insert("tell".to_owned(), json!("changes"));
                }
                Tell::Under(limit) => {
                    out.insert("tell".to_owned(), json!("price_under"));
                    out.insert("under".to_owned(), json!(limit.under));
                    out.insert("currency".to_owned(), json!(limit.currency));
                    if let Some(beside) = limit.beside {
                        out.insert("beside".to_owned(), json!(beside));
                    }
                }
            }
        }
        self.rhythm.write(&mut out, &self.kept, hours, stored.is_none());
        Ok(Value::Object(out))
    }

    /// Why no price of the page is the one to watch.
    fn no_pick(&self) -> (Field, String) {
        match self.tried() {
            None => (Field::Page(PagePart::Look), String::new()),
            Some(tried) if tried.prices.is_empty() => Field::of_page(CrewPageProblem::NoPrice),
            Some(_) => Field::of_page(CrewPageProblem::PriceUnclear),
        }
    }

    /// Whether what is on screen was looked at, and can be watched. `turns_on` with a price that is
    /// under the limit already, it would be over at once.
    pub fn ready(&self, turns_on: bool) -> Result<(), (Field, String)> {
        if !self.seen() {
            return Err((Field::Page(PagePart::Look), String::new()));
        }
        if self.price {
            let limit = typed_amount(&self.under.text);
            let low = self.picked_price().zip(limit).is_some_and(|(price, limit)| price.amount < limit);
            return if turns_on && low { Err(Field::of_page(CrewPageProblem::AlreadyUnder)) } else { Ok(()) };
        }
        match self.tried() {
            Some(tried) if !tried.changes => Err(said(PagePart::Tell, "Only the price can be watched on this page.")),
            _ => Ok(()),
        }
    }

    /// The link is new, and the look that was asked over the old one gets no answer.
    pub(in crate::crew) fn relink(&mut self) {
        if self.asking() {
            self.wanted = None;
            self.look = Look::Failed(DROPPED.to_owned());
        }
    }

    /// The host said no to this page.
    fn refused(&mut self, problem: CrewPageProblem) {
        self.look = Look::Failed(format!("{}.", pages::problem_words(problem)));
    }
}

/// The reason about a page in a refusal.
pub(in crate::crew) fn problem_of(error: &WsError) -> Option<CrewPageProblem> {
    issues(error).iter().find_map(|issue| pages::problem(&issue.code))
}

impl State {
    /// Look at the page of the open form now: what can be watched there. `wanted` is the press that
    /// needs it first.
    pub(crate) fn look_at_page(&mut self, wanted: Option<Then>) {
        if self.routines_locked() {
            return;
        }
        let Some(draft) = self.crew_ui.routines.dialog.as_mut().filter(|draft| draft.saving.is_none()) else { return };
        draft.error = None;
        draft.tried = false;
        draft.page.check_first = false;
        draft.page.wanted = wanted;
        draft.page.shows = wanted.is_some();
        if draft.page.asking() {
            return;
        }
        let Some(url) = draft.page.address() else {
            draft.page.wanted = None;
            return draft.refuse(Field::Page(PagePart::Address), ENTER_ADDRESS.to_owned());
        };
        log::info!("[crew.routines] looking at a page");
        let asked = self.raw_call_with("crew_page_try", json!({"url": url}), |call| Pending::Crew(Call::Routine(Act::PageTry, call)));
        if let Some(draft) = &mut self.crew_ui.routines.dialog {
            draft.page.look = Look::Asking(asked);
        }
    }

    /// What Troupe found, for the form that asked: the open one, or one that was put aside.
    pub(in crate::crew) fn page_tried(&mut self, call: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.routines;
        let aside = ui.parked.iter().position(|draft| draft.page.asks(call));
        let Some(draft) = ui.dialog.iter_mut().chain(&mut ui.parked).find(|draft| draft.page.asks(call)) else { return };
        let form = &mut draft.page;
        let wanted = form.wanted.take();
        match result.map(|value| serde_json::from_value::<CrewPageTried>(value.unwrap_or(Value::Null))) {
            Ok(Ok(tried)) => {
                let address = form.address().unwrap_or_default();
                form.found(address, tried);
            }
            Ok(Err(_)) => form.look = Look::Failed(UNREADABLE.to_owned()),
            Err(e) => {
                log::warn!("[crew.routines] a look at a page was refused: {}", e.code);
                match problem_of(&e) {
                    Some(problem) => form.refused(problem),
                    None if e.code == CLOSED => form.look = Look::Failed(DROPPED.to_owned()),
                    None => form.look = Look::Failed(words(&e)),
                }
            }
        }
        if let Some(at) = aside {
            let how = self.goes_on(&self.crew_ui.routines.parked[at]);
            self.toasts.push(self.now, ToastKind::Info, "Troupe looked at the page", Some(how.as_str()));
            return;
        }
        let Some((draft, then)) = self.crew_ui.routines.dialog.as_mut().zip(wanted) else { return };
        draft.page.shows = true;
        if draft.page.tried().is_none() {
            draft.error = Some((Field::Form, ABOVE.to_owned()));
            return;
        }
        match draft.payload(then, &crate::chat_strips::user_timezone(), now_ms() as i64) {
            Err((field, why)) => draft.refuse(field, why),
            Ok(_) if then == Then::Try => {
                draft.page.shows = false;
                self.submit_routine(then);
            }
            // The person sees what is there before anything is turned on.
            Ok(_) => draft.page.check_first = true,
        }
    }

    /// Scroll the form to what came of a press on one of its buttons, which stand under it.
    pub(crate) fn page_shown_tick(&mut self, tx: &mut rune::Tx) {
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return };
        if std::mem::take(&mut draft.page.shows) && draft.is_page() {
            tx.scroll_into_view(match draft.error {
                Some((Field::Page(PagePart::Tell), _)) => "crew-routine-tell-row",
                Some((Field::Page(PagePart::Address), _)) if draft.page.tried().is_none() => "crew-routine-address-row",
                _ => "crew-routine-there",
            });
        }
    }

    /// A page could not be turned on from its row, and its form has the way on: a price that was
    /// reached is still that low and needs another limit, or a look shows what is there now. Not over
    /// a form that is open.
    pub(in crate::crew) fn page_not_on(&mut self, id: &str, problem: CrewPageProblem) -> bool {
        let opened = if pages::looks_again(problem) {
            self.look_from_form(id)
        } else {
            problem == CrewPageProblem::AlreadyUnder && self.page_form(id)
        };
        let Some(draft) = self.crew_ui.routines.dialog.as_mut().filter(|_| opened) else { return false };
        draft.turns_on = true;
        if problem == CrewPageProblem::AlreadyUnder {
            draft.page_refused(problem);
        }
        true
    }

    fn page_form(&mut self, id: &str) -> bool {
        if self.crew_ui.routines.dialog.is_some() {
            return false;
        }
        self.edit_routine(id);
        self.crew_ui.routines.dialog.is_some()
    }

    /// Open the form of a routine and look at its page: it moved, or its price has to be picked again.
    pub(in crate::crew) fn look_from_form(&mut self, id: &str) -> bool {
        if !self.page_form(id) {
            return false;
        }
        self.look_at_page(None);
        if let Some(draft) = &mut self.crew_ui.routines.dialog {
            draft.when_open = true;
            draft.page.shows = true;
        }
        true
    }
}

impl Draft {
    /// The host would not watch this page: say so where it stands on the form.
    pub(in crate::crew) fn page_refused(&mut self, problem: CrewPageProblem) {
        let (field, why) = Field::of_page(problem);
        self.page.shows = true;
        if field == Field::Page(PagePart::Tell) {
            return self.refuse(field, why);
        }
        self.page.refused(problem);
        self.when_open = true;
        self.error = Some((Field::Form, ABOVE.to_owned()));
    }
}

#[cfg(test)]
#[path = "routine_page_tests.rs"]
mod tests;
