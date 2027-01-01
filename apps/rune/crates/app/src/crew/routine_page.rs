//! The "A web page" side of the routine dialog: which page, what a person waits for there, what
//! Troupe found when it looked, and its round trip to the host's `when`. Nothing is looked at before
//! somebody presses.

use model::crew_routine_page::{self as pages, DEFAULT_CADENCE, Limit, Tell, Watch, address, digits, money, same_price, sign, typed_amount};
use model::crew_routines::CrewRoutine;
use rune::TextEdit;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem, CrewPageTried, WsError};
use ui::overlay::ToastKind;

use super::{ABOVE, Draft, Field, PagePart, UNDER_WHEN};
use crate::State;
use crate::crew::app_source::issues;
use crate::crew::members::Call;
use crate::crew::routine_commands::words;
use crate::crew::routine_event::{HOW_OFTEN, Rhythm};
use crate::crew::routines::{Act, Then};
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

const ENTER_ADDRESS: &str = "Enter the address of a page, like toko.example/kopi.";
const ENTER_LIMIT: &str = "Enter an amount, like 900.000.";
const ONLY_NUMBERS: &str = "Enter the amount in numbers, like 900.000.";
pub(in crate::crew) const DROPPED: &str = "The connection dropped before the page answered. Try again.";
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
    /// The currency the amount was typed for, once a price of the page said which.
    limit_in: Option<String>,
    /// The page has another currency now, so its amount was emptied.
    asks_again: bool,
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
            limit_in: None,
            asks_again: false,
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
    /// Take the stored routine's page. What was found there stays, so nobody turns on what is no longer
    /// on screen.
    pub fn load(&mut self, when: &Value, routine: &CrewRoutine) {
        let watch = Watch::parse(when);
        let url = when.get("url").and_then(Value::as_str).unwrap_or_default();
        let mends = routine.enabled && routine.page_problem() == Some(CrewPageProblem::PriceUnclear);
        let mut look = Look::Not;
        let mut led = false;
        if matches!(&self.look, Look::Found { address, .. } if address == url) {
            look = std::mem::replace(&mut self.look, Look::Not);
            led = self.led;
        }
        *self = Self { look, led, kept: when.clone(), known: !routine.proposed, mends, ..Self::default() };
        self.url.replace_text(url);
        self.rhythm.load(when);
        self.now = routine.page.as_ref().and_then(|page| page.price.as_ref()).map(pages::price_words);
        if let Some(Watch { tell: Tell::Under(limit), .. }) = watch {
            self.price = true;
            self.under.replace_text(digits(limit.under, &limit.currency));
            self.limit_in = Some(limit.currency.clone());
            self.picked = Some(Pick { currency: limit.currency, beside: limit.beside });
        }
    }

    /// The host has a newer trigger. What was changed here stays, and how often it looks is taken where
    /// nobody changed that here. The places of what changed there too.
    pub fn rebase(&mut self, when: &Value, zone: &str) -> Vec<&'static str> {
        let old = std::mem::replace(&mut self.kept, when.clone());
        let what = |when: &Value| Watch::parse(when).map(|watch| (watch.url, watch.tell));
        let mut both = Vec::new();
        let mine = self.when(zone).ok();
        if what(&old) != what(when) && mine.as_ref().and_then(what) != what(when) {
            both.push(UNDER_WHEN);
        }
        if self.rhythm.rebase(&old, when, zone) {
            both.push(HOW_OFTEN);
        }
        both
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
        self.settle_money();
    }

    /// A person typed in the amount.
    pub fn limit_changed(&mut self) {
        self.check_first = false;
        self.asks_again = false;
        self.limit_in = self.currency().map(str::to_owned);
    }

    /// An amount is meant in one currency. For a price in another it is emptied and asked for again,
    /// because the same number would be another limit.
    fn settle_money(&mut self) {
        let Some(currency) = self.currency().map(str::to_owned) else { return };
        let typed = self.under.text.trim();
        let other = self.limit_in.as_ref().is_some_and(|was| *was != currency) || pages::typed_in_another(typed, &currency);
        if other && !typed.is_empty() {
            self.under.replace_text("");
            self.asks_again = true;
        }
        self.limit_in = Some(currency);
    }

    /// "The price is in Rp now. Enter your limit again.", until somebody does.
    pub fn asks_again(&self) -> Option<String> {
        let currency = self.currency().filter(|_| self.price && self.asks_again && self.under.text.trim().is_empty())?;
        Some(format!("The price is in {} now. Enter your limit again.", sign(currency)))
    }

    /// The amount on screen, or what is wrong with it.
    fn limit(&self) -> Result<CrewAmount, String> {
        let typed = self.under.text.trim();
        if let Some(currency) = self.currency().filter(|currency| pages::typed_in_another(typed, currency)) {
            return Err(format!("The price is in {0}. Enter your limit in {0} too.", sign(currency)));
        }
        typed_amount(typed).ok_or_else(|| match self.asks_again() {
            Some(words) => words,
            None if typed.contains(char::is_alphabetic) => ONLY_NUMBERS.to_owned(),
            None => ENTER_LIMIT.to_owned(),
        })
    }

    /// The whole amount of one that was typed short, for a person to check.
    pub fn limit_written_out(&self) -> Option<String> {
        self.limit().ok()?;
        pages::written_out(&self.under.text, self.currency())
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
        let limit = self.currency().filter(|_| self.price).zip(self.limit().ok());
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
        self.settle_money();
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
            let under = self.limit().map_err(|why| (Field::Page(PagePart::Tell), why))?;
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
            let limit = self.limit().ok();
            let low = self.picked_price().zip(limit).is_some_and(|(price, limit)| price.amount < limit);
            return if turns_on && low { Err(Field::of_page(CrewPageProblem::AlreadyUnder)) } else { Ok(()) };
        }
        match self.tried() {
            Some(tried) if !tried.changes => Err(said(PagePart::Tell, "Only the price can be watched on this page.")),
            _ => Ok(()),
        }
    }

    /// The link is new, and the look that was asked over the old one gets no answer. Whether there was
    /// one.
    pub(in crate::crew) fn relink(&mut self) -> bool {
        let lost = self.asking();
        if lost {
            self.wanted = None;
            self.look = Look::Failed(DROPPED.to_owned());
        }
        lost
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
        // The button keeps the focus while it says "Looking…", and a press on it then does nothing.
        if draft.page.asking() && wanted.is_none() {
            return;
        }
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
        let looked = form.tried().is_some();
        if let Some(at) = aside {
            return self.say_page_looked(at, looked);
        }
        let Some(draft) = &mut self.crew_ui.routines.dialog else { return };
        // The amount is asked for again there.
        draft.when_open |= draft.page.asks_again().is_some();
        let Some(then) = wanted else { return };
        draft.page.shows = true;
        if draft.page.tried().is_none() {
            draft.error = Some((Field::Form, ABOVE.to_owned()));
            return;
        }
        match draft.payload(then, &crate::chat_strips::user_timezone(), now_ms() as i64) {
            Err((field, why)) => draft.refuse(field, why),
            // One that is on would go on with a page nobody saw.
            Ok(_) if then == Then::Try && !(draft.enabled && !draft.proposed) => {
                draft.page.shows = false;
                self.submit_routine(then);
            }
            // The person sees what is there before anything is turned on.
            Ok(_) => draft.page.check_first = true,
        }
    }

    /// A look for the form that was put aside at `at` ended, while nobody could see it.
    fn say_page_looked(&mut self, at: usize, looked: bool) {
        let how = self.goes_on(&self.crew_ui.routines.parked[at]);
        let title = if looked { "Troupe looked at the page" } else { "Troupe couldn't look at the page" };
        self.toasts.push(self.now, ToastKind::Info, title, Some(how.as_str()));
    }

    /// The link was replaced, and the looks for the forms at `lost` that were put aside get no answer.
    pub(crate) fn say_looks_lost(&mut self, lost: Vec<usize>) {
        for at in lost {
            self.say_page_looked(at, false);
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
    /// reached is still that low and needs another limit, or a look shows what is there now. The answer
    /// can take a minute, so a person who has moved on only hears why.
    pub(in crate::crew) fn page_not_on(&mut self, id: &str, problem: CrewPageProblem) {
        if !self.routine_in_sight(id) || !self.page_form_with_way_on(id, problem) {
            let name = self.crew_ui.routines.list.get(id).map_or("The routine", |routine| routine.name.as_str());
            let title = format!("{name} is still off");
            self.toast_error(&title, &format!("{}.", pages::problem_words(problem)));
        }
    }

    fn page_form_with_way_on(&mut self, id: &str, problem: CrewPageProblem) -> bool {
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
