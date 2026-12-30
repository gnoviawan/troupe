//! How a routine stands that watches a page: the words of its rows, its part of the panel, looking
//! now and watching again. The host looks; nothing here does.

use model::crew_routine_event::active_hours;
use model::crew_routine_page::{Tell, Watch, stopped_words, unclear_lines, unclear_words};
use model::crew_routines::{CrewRoutine, RunStatus};
use rune::{El, Tx, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{CrewPageOver, CrewPageProblem, WsError};
use ui::overlay::ToastKind;
use ui::type_::sans;
use ui::{Button, ButtonVariant};

use crate::State;
use crate::crew::form_rows::{note, small_button};
use crate::crew::local_time;
use crate::crew::members::Call;
use crate::crew::routine_commands::{reply_routine, words};
use crate::crew::routine_parts::device_zone;
use crate::crew::routines::whose;
use crate::crew::routines::{Act, OnePageLook, RunsOf};
use crate::crew::rule_sheet::part;
use crate::ids::now_ms;
use crate::sync::Pending;

const COULD_NOT_LOOK: &str = "Couldn't look at the page";
/// While a look is on its way, here and on the form.
pub(in crate::crew) const LOOKING: &str = "This can take a minute. You can close this.";
const LOOKED_JUST_NOW_MS: i64 = 60_000;

/// "yesterday", "on 3 January".
fn on_day(at: i64, now: i64) -> String {
    match local_time::days_from(at, now) {
        0 => "today".to_owned(),
        -1 => "yesterday".to_owned(),
        _ => format!("on {}", local_time::said_on(at, now)),
    }
}

fn ms(at: Option<u64>) -> Option<i64> {
    at.and_then(|at| i64::try_from(at).ok())
}

/// "Reached on 3 January", or "Stopped looking on 3 January" with why.
pub(in crate::crew) fn over_words(routine: &CrewRoutine) -> Option<String> {
    let page = routine.page.as_ref().filter(|_| routine.is_over())?;
    let how = match page.over? {
        CrewPageOver::Reached => "Reached",
        CrewPageOver::GaveUp => "Stopped looking",
        CrewPageOver::Unknown => "Done watching",
    };
    let when = ms(page.over_at).map_or_else(String::new, |at| format!(" {}", on_day(at, now_ms() as i64)));
    Some(match routine.page_problem().filter(|_| page.over == Some(CrewPageOver::GaveUp)) {
        Some(problem) => format!("{how}{when}. {}", stopped_words(problem)),
        None => format!("{how}{when}"),
    })
}

/// How its page stood at the last look: "Rp 1.150.000 now", "Not changed since Monday". None before
/// the first look, and while the page cannot be read: nobody knows then.
pub(in crate::crew) fn stood(routine: &CrewRoutine) -> Option<String> {
    let page = routine.page.as_ref().filter(|_| routine.page_problem().is_none())?;
    if let Some(price) = &page.price {
        return Some(format!("{} now", price.read_as.as_ref().unwrap_or(&price.shown)));
    }
    // A price that the page does not show at the moment is no page that did not change.
    if !matches!(Watch::parse(&routine.when)?.tell, Tell::Changes) {
        return None;
    }
    let now = now_ms() as i64;
    match ms(page.changed_at) {
        Some(at) if local_time::days_from(at, now) == 0 => Some(format!("Changed at {}", local_time::clock(at))),
        Some(at) if local_time::days_from(at, now) > -7 => Some(format!("Not changed since {}", local_time::since(at, now))),
        Some(at) => Some(format!("Not changed since {}", local_time::day_and_year(at, now))),
        None => page.looked_at.map(|_| "Not changed yet".to_owned()),
    }
}

/// What it watches, short enough for a wide row beside the teammate's name: "under Rp 900.000".
pub(in crate::crew) fn beside_name(routine: &CrewRoutine) -> Option<String> {
    const FITS: usize = 34;
    let tells = Watch::parse(&routine.when)?.tells();
    let mut letters = tells.chars();
    let small: String = letters.next()?.to_lowercase().chain(letters).collect();
    (small.chars().count() <= FITS).then_some(small)
}

/// Why its page cannot be read, as the line over the buttons says it.
pub(super) fn reason(routine: &CrewRoutine) -> String {
    let prices = routine.page.as_ref().map_or(&[][..], |page| page.prices.as_slice());
    match routine.page_problem() {
        Some(CrewPageProblem::PriceUnclear) => {
            unclear_words(prices).unwrap_or_else(|| stopped_words(CrewPageProblem::PriceUnclear).to_owned())
        }
        problem => problem.map_or(COULD_NOT_LOOK, stopped_words).to_owned(),
    }
}

/// Under [`reason`], what the page says beside each price it asks about.
pub(super) fn reason_lines(routine: &CrewRoutine) -> Vec<String> {
    let asks = routine.is_failing() && routine.page_problem() == Some(CrewPageProblem::PriceUnclear);
    routine.page.as_ref().filter(|_| asks).map_or_else(Vec::new, |page| unclear_lines(&page.prices))
}

/// The same in a few words, where a row has no room for more.
pub(in crate::crew) fn cannot(routine: &CrewRoutine) -> &'static str {
    match routine.page_problem() {
        Some(CrewPageProblem::Moved) => "The page moved",
        Some(CrewPageProblem::NoPrice) => "No price there",
        Some(CrewPageProblem::PriceUnclear) => "Check the price",
        _ => "Can't look there",
    }
}

/// When it looks from, while `at` is outside the hours in which it does. Only for hours of this device's
/// zone, and not before the first look, which waits for no hour.
fn waits_until(routine: &CrewRoutine, at: i64) -> Option<String> {
    routine.page.as_ref()?.looked_at?;
    let hours = active_hours(&routine.when).filter(|hours| hours.timezone == device_zone())?;
    let at = local_time::clock(at);
    let inside = if hours.from <= hours.to { hours.from <= at && at < hours.to } else { hours.from <= at || at < hours.to };
    (!inside).then_some(hours.from)
}

/// "Looks again at 14:05.", or from the hour in which it begins again. None while nothing is looked at:
/// the panel says who is paused.
fn next_words(s: &State, routine: &CrewRoutine, now: i64) -> Option<String> {
    let at = ms(routine.page.as_ref()?.next_look_at).filter(|at| routine.enabled && *at > now)?;
    if whose::held(s, routine, at) {
        return None;
    }
    Some(match waits_until(routine, at) {
        Some(from) => format!("Looks again from {from}."),
        None => format!("Looks again {}.", local_time::soon(at, now)),
    })
}

/// What came of **Look now**, in a sentence. The host answers with the routine as it stands, so a look it
/// left out, and one that read nothing, show only in the time of the last one, `before` the press.
fn look_words(s: &State, routine: &CrewRoutine, before: Option<u64>) -> String {
    let now = now_ms() as i64;
    let looked_at = routine.page.as_ref().and_then(|page| page.looked_at);
    if let Some(at) = ms(looked_at).filter(|_| looked_at != before) {
        return format!("Troupe looked at {}.", local_time::clock(at));
    }
    if let Some(still) = whose::still(s, routine, now) {
        return format!("Troupe didn't look, because {}.", still.words());
    }
    if let Some(from) = waits_until(routine, now) {
        return format!("Troupe didn't look, because it only does from {from}.");
    }
    let runs = s.crew_ui.routines.runs(&RunsOf::Routine(routine.id.clone()));
    if runs.is_some_and(|runs| runs.rows.iter().any(|run| run.status == RunStatus::Running)) {
        return "Troupe didn't look, because this routine is running now.".to_owned();
    }
    if ms(looked_at).is_some_and(|at| (now - at).abs() < LOOKED_JUST_NOW_MS) {
        return "Troupe looked a moment ago.".to_owned();
    }
    match routine.page_problem() {
        Some(problem) => format!("{}.", stopped_words(problem)),
        None => format!("Troupe couldn't read the page at {}. It tries again.", local_time::clock(now)),
    }
}

/// **Watch again**: one press, and Troupe looks first.
pub(in crate::crew) fn again_button(s: &State, t: &'static Tokens, routine: &CrewRoutine, key: &str, phone: bool) -> El {
    let busy = s.crew_ui.routines.switching(&routine.id);
    let off = s.routines_locked();
    let label = if busy { "Looking…" } else { "Watch again" };
    let out = small_button(t, Button::new(label).variant(ButtonVariant::Secondary).disabled(off).settling(busy), phone);
    let out = out.key(format!("{key}-again")).label(format!("{label}: {}", routine.name)).shrink_by(0.0);
    let id = routine.id.clone();
    if off { out } else { out.on_press(move |s: &mut State| s.set_routine_enabled(&id, true)) }
}

/// The panel's part about the page: the whole address, how it stands, and the ways to look now and to
/// open it.
pub(in crate::crew) fn panel(s: &State, t: &'static Tokens, routine: &CrewRoutine, touch: bool) -> Option<El> {
    let c = &t.colors;
    let url = routine.when.get("url").and_then(Value::as_str)?;
    let page = routine.page.clone().unwrap_or_default();
    let now = now_ms() as i64;
    let font = sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 });
    let quiet = |key: &str, words: String| text(words).key(format!("crew-routine-page-{key}")).font(font).color(c.muted_foreground).wrap();
    // "Looked at 14:05. Not changed since Monday."
    let looked = ms(page.looked_at).map(|at| match local_time::days_from(at, now) {
        0 => format!("Looked at {}.", local_time::clock(at)),
        _ => format!("Looked {} at {}.", on_day(at, now), local_time::clock(at)),
    });
    let stood = stood(routine).filter(|_| !routine.is_over()).map(|words| format!("{words}."));
    let stands: Vec<String> = looked.into_iter().chain(stood).collect();
    let stands = if stands.is_empty() { "Troupe didn't look yet.".to_owned() } else { stands.join(" ") };
    let next = next_words(s, routine, now);
    let left = match page.leaves_out {
        0 => None,
        1 => Some("Leaves out 1 line that changes all the time.".to_owned()),
        n => Some(format!("Leaves out {n} lines that change all the time.")),
    };
    let waits = page.waits.then(|| "Something changed again. That is told later, because it was told often enough today.".to_owned());
    let there = page.found_at.as_deref().filter(|there| *there != url).unwrap_or(url).to_owned();
    let look = look_button(s, t, routine, touch);
    let ui = &s.crew_ui.routines;
    // From the press on, so what is under it stays where it is when the answer comes.
    let said = if ui.looks.contains_key(&routine.id) {
        Some(LOOKING)
    } else {
        ui.look_said.as_ref().filter(|(id, _)| *id == routine.id).map(|(_, words)| words.as_str())
    };
    let said = said.map(|words| {
        note(t, words, touch).key("crew-routine-page-look-said").role("status").min_h(if touch { 40.0 } else { 16.0 })
    });
    // Alone it is the button of this part, and starts where the words do.
    let variant = if look.is_some() { ButtonVariant::Ghost } else { ButtonVariant::Secondary };
    let open = small_button(t, Button::new("Open the page").variant(variant), touch).key("crew-routine-page-open").on_press(
        move |s: &mut State, tx: &mut Tx| {
            if tx.open_url_redacted_then(&there, |_: &mut State, _, _| {}).is_err() {
                s.toast_error("The page didn't open", "Copy its address into your browser.");
            }
        },
    );
    let heading = text("The page").font(font).color(c.muted_foreground);
    let address = text(url.to_owned()).key("crew-routine-page-address").font(font).color(c.foreground).wrap_anywhere();
    Some(
        part("crew-routine-panel-page").gap(10.0).child(heading).child(address).child(
            col()
                .key("crew-routine-page-stands")
                .role("status")
                .w_full()
                .gap(4.0)
                .child(quiet("looked", stands))
                .children(waits.map(|words| quiet("waits", words)))
                .children(next.map(|words| quiet("next", words)))
                .children(left.map(|words| quiet("left-out", words))),
        )
        .child(row().w_full().gap(8.0).children(look).child(open))
        .children(said),
    )
}

/// **Look now**, while the routine is on.
fn look_button(s: &State, t: &'static Tokens, routine: &CrewRoutine, touch: bool) -> Option<El> {
    if !routine.enabled || routine.proposed {
        return None;
    }
    let busy = s.crew_ui.routines.looks.contains_key(&routine.id);
    let off = s.routines_locked();
    let button = Button::new(if busy { "Looking…" } else { "Look now" }).variant(ButtonVariant::Secondary).disabled(off).settling(busy);
    let out = small_button(t, button, touch).key("crew-routine-panel-look");
    let id = routine.id.clone();
    Some(if off { out } else { out.on_press(move |s: &mut State| s.look_at_routine(&id)) })
}

/// The mark of a routine: what starts it.
pub(in crate::crew) fn glyph(routine: &CrewRoutine) -> &'static rune::Icon {
    if routine.is_page() {
        &i::GLOBE
    } else if routine.is_event() {
        &i::INBOX
    } else {
        &i::CALENDAR_CLOCK
    }
}

impl State {
    /// Look at the page of a routine now. What is new there starts it, as at any other look.
    pub(crate) fn look_at_routine(&mut self, id: &str) {
        if self.routines_locked() || self.crew_ui.routines.looks.contains_key(id) {
            return;
        }
        log::info!("[crew.routines] looking at the page of a routine");
        let of = id.to_owned();
        let call = self.raw_call_with("crew_page_look", json!({"routineId": id}), |call| Pending::Crew(Call::Routine(Act::PageLook(of), call)));
        let ui = &mut self.crew_ui.routines;
        let before = ui.list.get(id).and_then(|routine| routine.page.as_ref()?.looked_at);
        ui.looks.insert(id.to_owned(), OnePageLook { call, before });
    }

    pub(in crate::crew) fn page_looked(&mut self, id: &str, call: u64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.routines;
        // An answer over a link that was replaced is nobody's any more.
        if ui.looks.get(id).is_none_or(|look| look.call != call) {
            return;
        }
        let before = ui.looks.remove(id).and_then(|look| look.before);
        let (said, looked) = match result {
            Ok(value) => {
                if let Some(routine) = reply_routine(value) {
                    ui.list.upsert(routine);
                    ui.follow_dialog();
                }
                let Some(routine) = self.crew_ui.routines.list.get(id) else { return };
                let looked = routine.page.as_ref().is_some_and(|page| page.looked_at != before);
                (look_words(self, routine, before), looked)
            }
            Err(e) => {
                log::warn!("[crew.routines] a look was refused: {}", e.code);
                (words(&e), false)
            }
        };
        if self.crew_ui.routines.panel.as_deref() == Some(id) {
            self.crew_ui.routines.look_said = Some((id.to_owned(), said));
        } else if !looked {
            let name = self.crew_ui.routines.list.get(id).map_or_else(|| COULD_NOT_LOOK.to_owned(), |routine| routine.name.clone());
            self.toasts.push(self.now, ToastKind::Info, name, Some(said.as_str()));
        }
    }
}

#[cfg(test)]
#[path = "routine_watch_tests.rs"]
mod tests;
