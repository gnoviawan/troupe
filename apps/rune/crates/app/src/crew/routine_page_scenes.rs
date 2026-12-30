//! Snapshot scenes for a routine that watches a page or a price: each step of the form, a
//! suggestion, the rows, the panel, and one that is done.

use model::crew::CrewPage;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::{RunsOf, Then};
use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::routine_draft::page::Look;
use crate::crew::routine_draft::{Draft, Start};
use crate::crew::routine_scenes::{propose, routine, run, today};
use crate::crew::scenes::about_scene;
use crate::crew::{code_tab_scenes, schedule_scenes};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const TICKET: &str = "https://ticket.example/jakarta-bali?date=2027-01-22&seats=1";
const BEANS: &str = "https://beans.example/wholesale/gayo-green";

fn show(s: &mut State, routines: Vec<Value>) {
    s.crew_routines_watched(&json!({"watchesPages": true, "routines": routines, "groupRoutines": []}));
}

/// A routine of Mia's that waits for a cheaper ticket. `price` is what it costs now.
fn ticket(price: i64, shown: &str) -> Value {
    let mut out = routine("ticket", "mia", "Ticket to Bali", "0 8 * * *", 0);
    out["message"] = json!("Tell me what the ticket costs and until when I can book it.");
    out["whenLabel"] = json!("When the price at ticket.example is under Rp 900.000, looked at every hour");
    out["when"] = json!({"kind": "page", "url": TICKET, "tell": "price_under", "under": 900_000, "currency": "IDR", "every_ms": HOUR});
    out["upcoming"] = json!([]);
    out["page"] = json!({
        "lookedAt": today(MINUTE), "nextLookAt": crate::ids::now_ms() as i64 + HOUR,
        "price": {"amount": price, "currency": "IDR", "shown": shown},
    });
    out
}

/// One that waits for another price list, which did not change since some days ago.
fn list() -> Value {
    let mut out = routine("list", "mia", "New price list for beans", "0 8 * * *", 0);
    let zone = crate::chat_strips::user_timezone();
    out["message"] = json!("Say which beans changed and by how much.");
    out["whenLabel"] = json!(format!("When the page at beans.example changes, looked at every 3h, 08:00 to 20:00 ({zone})"));
    out["when"] = json!({"kind": "page", "url": BEANS, "tell": "changes", "every_ms": 3 * HOUR,
        "active_hours": {"from": "08:00", "to": "20:00", "timezone": zone}});
    out["upcoming"] = json!([]);
    out["page"] = json!({"lookedAt": today(MINUTE), "nextLookAt": crate::ids::now_ms() as i64 + 3 * HOUR,
        "changedAt": today(-9 * DAY), "leavesOut": 4});
    out
}

/// One whose page is gone since just after midnight, and the run that says so.
fn gone() -> (Value, Value) {
    let mut out = list();
    out["id"] = json!("menu");
    out["name"] = json!("Menu of the café next door");
    out["when"]["url"] = json!("https://cafe.example/menu");
    out["failing"] = json!(true);
    out["unseenFailures"] = json!(1);
    out["page"]["problem"] = json!("page_gone");
    out["page"]["lookedAt"] = json!(today(-6 * HOUR));
    out["lastRun"] = json!({"runId": "menu-failed", "status": "failed", "finishedAt": today(5 * MINUTE)});
    let mut stopped = run("menu-failed", ("menu", "Menu of the café next door"), "mia", "failed", today(MINUTE), Value::Null);
    stopped["trigger"] = json!("event");
    stopped["stopReason"] = json!("page_gone");
    stopped.as_object_mut().expect("a run").remove("chatId");
    (out, stopped)
}

/// One that reached its price some days ago.
fn reached() -> Value {
    let mut out = ticket(890_000, "Rp 890.000");
    out["id"] = json!("seat");
    out["name"] = json!("Ticket to Medan");
    out["enabled"] = json!(false);
    out["armed"] = json!(false);
    out["page"]["over"] = json!("reached");
    out["page"]["overAt"] = json!(today(-9 * DAY + 14 * HOUR));
    out["page"]["lookedAt"] = json!(today(-9 * DAY + 14 * HOUR));
    out["page"].as_object_mut().expect("a page").remove("nextLookAt");
    out["lastRun"] = json!({"runId": "seat-1", "status": "succeeded", "finishedAt": today(-9 * DAY + 14 * HOUR)});
    out
}

fn told() -> Value {
    let mut out = run("seat-1", ("seat", "Ticket to Medan"), "mia", "succeeded", today(-9 * DAY + 14 * HOUR), json!("The ticket is Rp 890.000 until Friday"));
    out["trigger"] = json!("event");
    out["eventCount"] = json!(1);
    out
}

fn tab(s: &mut State) {
    about_scene(s);
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Routines);
}

fn dialog(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the scene opened it")
}

/// Mia's Routines tab with a new routine open on "A web page".
fn open(s: &mut State) {
    tab(s);
    show(s, vec![]);
    s.new_routine("mia");
    dialog(s).set_start(Start::Page);
}

/// The same, filled in. `under` waits for that price, and without it for a change.
fn fill(s: &mut State, url: &str, under: Option<&str>, message: &str) {
    open(s);
    let draft = dialog(s);
    draft.page.url = TextEdit::new(url);
    draft.page.url_changed();
    draft.page.set_price(under.is_some());
    draft.page.under = TextEdit::new(under.unwrap_or_default());
    draft.message = TextEdit::new(message);
    draft.message_changed();
}

/// Troupe looked, after a press on the main button, and `result` came back.
fn looked(s: &mut State, result: Result<Value, &str>) {
    s.look_at_page(Some(Then::Close));
    let Look::Asking(call) = dialog(s).page.look else { return };
    let result = result.map(Some).map_err(|code| WsError {
        code: "VALIDATION_ERROR".into(),
        message: String::new(),
        details: serde_json::from_value(json!({"issues": [{"code": code, "message": code}]})).ok(),
    });
    s.page_tried(call, result);
}

fn price(amount: i64, shown: &str, beside: Option<&str>) -> Value {
    let mut out = json!({"amount": amount, "currency": "IDR", "shown": shown});
    if let Some(words) = beside {
        out["beside"] = json!(words);
    }
    out
}

const TELL: &str = "Tell me what the ticket costs and until when I can book it.";

pub fn new_scene(s: &mut State) {
    open(s);
}

pub fn new_light_scene(s: &mut State) {
    open(s);
    s.dark = false;
}

/// A limit typed the short way, before Troupe knows the currency.
pub fn looking_scene(s: &mut State) {
    fill(s, TICKET, Some("900rb"), TELL);
    s.look_at_page(None);
}

pub fn price_scene(s: &mut State) {
    fill(s, TICKET, Some("900000"), TELL);
    looked(s, Ok(json!({"changes": true, "preview": ["Jakarta to Bali"], "prices": [price(1_150_000, "Rp 1.150.000", None)]})));
}

/// Several prices, and none is picked yet.
pub fn prices_scene(s: &mut State) {
    fill(s, TICKET, Some("900.000"), TELL);
    let prices = [
        price(1_150_000, "Rp 1.150.000", Some("Morning flight, 1 bag")),
        price(1_420_000, "Rp 1.420.000", Some("Noon flight, seat at the window and 1 bag of 20 kg")),
        price(985_000, "Rp 985.000", Some("Night flight")),
    ];
    looked(s, Ok(json!({"changes": true, "preview": [], "prices": prices})));
}

/// Prices that can be read in two ways, one of them picked.
pub fn prices_light_scene(s: &mut State) {
    fill(s, BEANS, Some("3,000"), "Tell me which beans are cheaper now.");
    let export = |amount: i64, shown: &str, read: &str, beside: &str| {
        json!({"amount": amount, "currency": "USD", "shown": shown, "readAs": read, "beside": beside})
    };
    let prices = [
        export(3_500, "$3.500", "$3,500", "Gayo natural, 200 kg for export"),
        export(6_200, "$6.200", "$6,200", "Gayo natural, 400 kg for export"),
    ];
    looked(s, Ok(json!({"changes": true, "preview": [], "prices": prices})));
    let form = &mut dialog(s).page;
    let picked = form.tried().map(|tried| tried.prices[0].clone());
    form.pick(&picked.expect("it found some"));
    dialog(s).error = None;
    s.dark = false;
}

/// A short address that led to another one, which is watched for changes.
pub fn changes_scene(s: &mut State) {
    fill(s, "beans.example/s/7fk2", None, "Say which beans changed and by how much.");
    looked(s, Ok(json!({"foundAt": BEANS, "changes": true, "prices": [], "preview": [
        "Green beans for roasters", "Gayo natural, 1 kg: Rp 142.000", "Toraja washed, 1 kg: Rp 138.000", "Orders before 14:00 leave the same day",
    ]})));
}

pub fn failed_scene(s: &mut State) {
    fill(s, TICKET, Some("900.000"), TELL);
    looked(s, Err("page_needs_browser"));
}

/// The price is under the limit already.
pub fn low_scene(s: &mut State) {
    fill(s, TICKET, Some("1.200.000"), TELL);
    looked(s, Ok(json!({"changes": true, "preview": [], "prices": [price(1_150_000, "Rp 1.150.000", None)]})));
}

/// A limit in dollars, and the page has only rupiah now.
pub fn currency_scene(s: &mut State) {
    tab(s);
    let mut out = ticket(0, "");
    out["when"]["under"] = json!(50);
    out["when"]["currency"] = json!("USD");
    out["failing"] = json!(true);
    out["page"].as_object_mut().expect("a page").remove("price");
    out["page"]["problem"] = json!("page_other_currency");
    show(s, vec![out]);
    s.look_from_form("ticket");
    let Look::Asking(call) = dialog(s).page.look else { return };
    let prices = [price(750_000, "Rp 750.000", None)];
    s.page_tried(call, Ok(Some(json!({"changes": true, "preview": [], "prices": prices}))));
}

fn suggest(s: &mut State) {
    tab(s);
    let mut idea = ticket(0, "");
    propose(&mut idea);
    idea.as_object_mut().expect("a routine").remove("page");
    show(s, vec![idea]);
    s.edit_routine("ticket");
}

/// A teammate suggests one. Nobody looked there yet.
pub fn suggested_scene(s: &mut State) {
    suggest(s);
}

pub fn suggested_found_scene(s: &mut State) {
    suggest(s);
    looked(s, Ok(json!({"changes": true, "preview": [], "prices": [price(1_150_000, "Rp 1.150.000", None)]})));
}

pub fn edit_scene(s: &mut State) {
    tab(s);
    show(s, vec![ticket(1_150_000, "Rp 1.150.000")]);
    s.edit_routine("ticket");
    dialog(s).toggle_when();
}

/// Mia's Routines tab: a price, a page that is the same, one that is gone, and one that is done.
pub fn rows_scene(s: &mut State) {
    tab(s);
    let (menu, stopped) = gone();
    show(s, vec![ticket(1_150_000, "Rp 1.150.000"), list(), menu, reached()]);
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({"runs": [stopped, told()]}));
}

fn panel(s: &mut State, routine: Value, runs: Vec<Value>) {
    tab(s);
    s.crew_ui.routines.panel = routine["id"].as_str().map(str::to_owned);
    let id = routine["id"].as_str().unwrap_or_default().to_owned();
    show(s, vec![routine]);
    s.crew_ui.routines.fill(RunsOf::Routine(id), &json!({ "runs": runs }));
}

pub fn panel_scene(s: &mut State) {
    panel(s, ticket(1_150_000, "Rp 1.150.000"), vec![]);
}

/// More changed than Mia hears of in a day.
pub fn panel_changes_scene(s: &mut State) {
    let mut busy = list();
    busy["page"]["waits"] = json!(true);
    busy["page"]["changedAt"] = json!(today(0));
    let runs = (1..=4).map(|n| {
        let mut out = run(&format!("c{n}"), ("list", "New price list for beans"), "mia", "succeeded", today(0), json!("Gayo natural is Rp 142.000 now"));
        out["trigger"] = json!("event");
        out["eventCount"] = json!(n);
        out
    });
    panel(s, busy, runs.collect());
}

/// After **Look now**, when the page didn't answer for the first time.
pub fn panel_looked_scene(s: &mut State) {
    let mut quiet = list();
    quiet["page"]["lookedAt"] = json!(today(-6 * HOUR));
    panel(s, quiet.clone(), vec![]);
    s.look_at_routine("list");
    let Some(call) = s.crew_ui.routines.looks.get("list").map(|look| look.call) else { return };
    s.page_looked("list", call, Ok(Some(json!({ "routine": quiet }))));
}

pub fn panel_gone_scene(s: &mut State) {
    let (menu, stopped) = gone();
    panel(s, menu, vec![stopped]);
}

/// A sale: a second price stands where one was.
pub fn panel_unclear_scene(s: &mut State) {
    let mut out = ticket(0, "");
    out["failing"] = json!(true);
    out["page"].as_object_mut().expect("a page").remove("price");
    out["page"]["problem"] = json!("page_price_unclear");
    out["page"]["prices"] = json!([price(1_150_000, "Rp 1.150.000", Some("Economy, 1 seat with a bag of 20 kg")), price(850_000, "Rp 850.000", Some("Jakarta to Bali on 22 January, all flights of the day (from)"))]);
    let mut stopped = run("ticket-failed", ("ticket", "Ticket to Bali"), "mia", "failed", today(MINUTE), Value::Null);
    stopped["trigger"] = json!("event");
    stopped["stopReason"] = json!("page_price_unclear");
    stopped.as_object_mut().expect("a run").remove("chatId");
    out["lastRun"] = json!({"runId": "ticket-failed", "status": "failed", "finishedAt": today(MINUTE)});
    panel(s, out, vec![stopped]);
}

/// The form after its **Pick again**: the same words stand beside both, so there is one to watch.
pub fn lower_scene(s: &mut State) {
    panel_unclear_scene(s);
    s.crew_ui.routines.panel = None;
    s.look_from_form("ticket");
    let Look::Asking(call) = dialog(s).page.look else { return };
    let prices = [price(1_150_000, "Rp 1.150.000", None), price(950_000, "Rp 950.000", None)];
    s.page_tried(call, Ok(Some(json!({"changes": true, "preview": [], "prices": prices}))));
}

pub fn panel_reached_scene(s: &mut State) {
    panel(s, reached(), vec![told()]);
}

pub fn panel_reached_light_scene(s: &mut State) {
    panel_reached_scene(s);
    s.dark = false;
}

/// The four, of the crew that Schedule and Code show.
fn of_the_crew() -> [Value; 4] {
    let of = |mut routine: Value, member: &str| {
        routine["memberId"] = json!(member);
        routine
    };
    [of(ticket(1_150_000, "Rp 1.150.000"), "leo"), of(list(), "raka"), of(gone().0, "bima"), of(reached(), "leo")]
}

/// The week with the four beside what runs at a time.
pub fn schedule_scene(s: &mut State) {
    schedule_scenes::schedule_scene(s);
    let mut all = schedule_scenes::week();
    all.extend(of_the_crew());
    let mut stopped = gone().1;
    stopped["memberId"] = json!("bima");
    show(s, all);
    let mut runs = schedule_scenes::runs();
    stopped["scheduledFor"] = json!(today(-10 * HOUR));
    stopped["startedAt"] = json!(today(-10 * HOUR));
    stopped["finishedAt"] = json!(today(-10 * HOUR));
    runs.push(stopped);
    s.crew_ui.routines.fill(RunsOf::Week, &json!({ "runs": runs }));
    s.crew.enter(CrewPage::Schedule);
}

pub fn schedule_light_scene(s: &mut State) {
    schedule_scene(s);
    s.dark = false;
}

pub fn schedule_all_scene(s: &mut State) {
    schedule_scene(s);
    s.crew_ui.feeds.all_routines = true;
}

/// The four in Code's Automations tab.
pub fn code_scene(s: &mut State) {
    code_tab_scenes::code_automations_scene(s);
    show(s, of_the_crew().into());
}
