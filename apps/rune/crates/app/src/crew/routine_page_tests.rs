//! The page's side of the routine form by itself: what a look finds, which price is watched, and the
//! `when` that goes back to the host.

use super::*;

const TICKET: &str = "https://ticket.example/jakarta-bali";

fn price(amount: i64, beside: Option<&str>) -> Value {
    json!({"amount": amount, "currency": "IDR", "shown": format!("Rp {amount}"), "beside": beside})
}

fn tried(prices: &[Value]) -> CrewPageTried {
    serde_json::from_value(json!({"changes": true, "preview": [], "prices": prices})).expect("an answer")
}

/// A form for `TICKET` that waits for a price under 900.000.
fn form() -> PageForm {
    let mut out = PageForm::default();
    out.url.replace_text(TICKET);
    out.url_changed();
    out.set_price(true);
    out.under.replace_text("900.000");
    out
}

fn stored(when: Value, proposed: bool) -> PageForm {
    let mut routine = crate::crew_routines_tests::routine("a");
    routine["when"] = when.clone();
    routine["proposed"] = json!(proposed);
    let routine: CrewRoutine = serde_json::from_value(routine).expect("a routine");
    let mut out = PageForm::default();
    out.load(&when, &routine);
    out
}

fn fault(form: &PageForm, turns_on: bool) -> Option<Field> {
    form.ready(turns_on).err().map(|(field, _)| field)
}

#[test]
fn nothing_is_ready_before_somebody_saw_the_page() {
    let mut form = form();
    assert_eq!(fault(&form, true), Some(Field::Page(PagePart::Look)));
    form.found(TICKET.into(), tried(&[price(1_150_000, None)]));
    assert!(form.seen() && form.ready(true).is_ok());
    form.url.replace_text("ticket.example/jakarta-medan");
    form.url_changed();
    assert_eq!(fault(&form, true), Some(Field::Page(PagePart::Look)), "it is another page now");
    assert!(form.picked_price().is_none());
}

#[test]
fn the_only_price_is_the_one_and_of_several_a_person_picks() {
    let mut form = form();
    form.found(TICKET.into(), tried(&[price(1_150_000, None)]));
    let when = form.when("Asia/Jakarta").expect("a trigger");
    assert_eq!(when["tell"], "price_under");
    assert_eq!((&when["under"], &when["currency"]), (&json!(900_000), &json!("IDR")));
    assert!(when.get("beside").is_none());

    let several = [price(1_150_000, Some("Morning")), price(985_000, Some("Night"))];
    let mut form = self::form();
    form.found(TICKET.into(), tried(&several));
    assert_eq!(form.when("Asia/Jakarta").err().map(|(field, _)| field), Some(Field::Page(PagePart::Address)));
    let night = form.tried().expect("a look").prices[1].clone();
    form.pick(&night);
    assert_eq!(form.when("Asia/Jakarta").expect("a trigger")["beside"], "Night");
    form.found(TICKET.into(), tried(&several));
    assert_eq!(form.price_now(), Some("Rp 985000".to_owned()), "another look keeps what was picked");
    form.found(TICKET.into(), tried(&several[..1]));
    assert_eq!(form.price_now(), Some("Rp 1150000".to_owned()), "the picked one is gone, and only one is left");
}

#[test]
fn a_price_that_is_under_the_limit_already_only_stops_what_turns_it_on() {
    let mut form = form();
    form.found(TICKET.into(), tried(&[price(890_000, None)]));
    assert_eq!(fault(&form, true), Some(Field::Page(PagePart::Tell)));
    assert!(form.ready(false).is_ok(), "a try stores it switched off");
    form.found(TICKET.into(), tried(&[price(900_000, None)]));
    assert!(form.ready(true).is_ok(), "the same price is not under it");
}

#[test]
fn a_short_address_is_replaced_by_the_one_it_leads_to() {
    let mut form = PageForm::default();
    form.url.replace_text("ticket.example/s/7fk2");
    form.url_changed();
    let mut answer = tried(&[]);
    answer.found_at = Some(TICKET.into());
    form.found("https://ticket.example/s/7fk2".into(), answer);
    assert!(form.led && form.seen());
    assert_eq!(form.url.text, TICKET);
    assert_eq!(form.when("Asia/Jakarta").expect("a trigger")["url"], TICKET);
    form.url_changed();
    assert!(!form.led, "typing in it is about the address on screen");
}

#[test]
fn what_nobody_changed_goes_back_as_it_came() {
    let when = json!({"kind": "page", "url": TICKET, "tell": "price_under", "under": 900_000, "currency": "IDR",
        "beside": "Night", "every_ms": 5_400_000, "later": {"kept": 1}});
    let mut form = stored(when.clone(), false);
    assert_eq!(form.when("Asia/Jakarta").expect("a trigger"), when);
    assert!(form.seen(), "a person turned it on before");
    form.set_price(false);
    let changed = form.when("Asia/Jakarta").expect("a trigger");
    assert_eq!(changed, json!({"kind": "page", "url": TICKET, "tell": "changes", "every_ms": 5_400_000, "later": {"kept": 1}}));
    assert!(!stored(when, true).seen(), "a suggestion was seen by nobody");
}

#[test]
fn a_trigger_of_a_newer_host_stays_whole() {
    let when = json!({"kind": "page", "url": TICKET, "tell": "stock_over", "count": 3, "every_ms": 3_600_000});
    let form = stored(when.clone(), false);
    assert!(form.unread());
    assert_eq!(form.when("Asia/Jakarta").expect("a trigger"), when);
}

#[test]
fn a_page_that_is_new_every_time_is_only_good_for_its_price() {
    let mut form = PageForm::default();
    form.url.replace_text(TICKET);
    form.url_changed();
    let mut answer = tried(&[price(1_150_000, None)]);
    answer.changes = false;
    form.found(TICKET.into(), answer);
    assert_eq!(fault(&form, true), Some(Field::Page(PagePart::Tell)));
    form.set_price(true);
    form.under.replace_text("900000");
    assert!(form.ready(true).is_ok());
}

#[test]
fn an_address_and_an_amount_are_asked_for_where_they_belong() {
    let mut form = PageForm::default();
    let asked = |form: &PageForm| form.when("Asia/Jakarta").err().map(|(field, _)| field);
    assert_eq!(asked(&form), Some(Field::Page(PagePart::Address)));
    form.url.replace_text("ticket");
    form.url_changed();
    assert_eq!(asked(&form), Some(Field::Page(PagePart::Address)));
    form.url.replace_text(TICKET);
    form.url_changed();
    form.set_price(true);
    assert_eq!(asked(&form), Some(Field::Page(PagePart::Tell)));
}

#[test]
fn what_was_found_stays_when_the_same_page_was_saved() {
    let mut form = form();
    form.found(TICKET.into(), tried(&[price(1_150_000, None)]));
    let when = form.when("Asia/Jakarta").expect("a trigger");
    let mut routine = crate::crew_routines_tests::routine("a");
    routine["when"] = when.clone();
    let routine: CrewRoutine = serde_json::from_value(routine).expect("a routine");
    form.load(&when, &routine);
    assert_eq!(form.price_now().as_deref(), Some("Rp 1150000"));
    assert!(form.tried().is_some());
    let mut elsewhere = when;
    elsewhere["url"] = json!("https://ticket.example/jakarta-medan");
    form.load(&elsewhere, &routine);
    assert!(form.tried().is_none(), "another address was not looked at");
}

#[test]
fn an_amount_is_never_taken_over_into_another_currency() {
    let dollars = |beside: Option<&str>| json!({"amount": 80, "currency": "USD", "shown": "$80", "beside": beside});
    let mut form = form();
    form.found(TICKET.into(), tried(&[price(1_150_000, None)]));
    assert_eq!(form.under.text, "900.000", "the first look only says which currency it is");
    form.found(TICKET.into(), tried(&[dollars(None)]));
    assert_eq!((form.under.text.as_str(), form.asks_again().as_deref()), ("", Some("The price is in $ now. Enter your limit again.")));
    assert_eq!(form.when("Asia/Jakarta").err().map(|(field, _)| field), Some(Field::Page(PagePart::Tell)));

    let mut form = self::form();
    form.found(TICKET.into(), tried(&[price(1_150_000, Some("Here")), dollars(Some("Abroad"))]));
    let prices = form.tried().expect("a look").prices.clone();
    form.pick(&prices[0]);
    assert_eq!(form.under.text, "900.000");
    form.pick(&prices[1]);
    assert_eq!(form.under.text, "", "the picked one is in dollars");
}
