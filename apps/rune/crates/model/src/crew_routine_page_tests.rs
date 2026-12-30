use serde_json::json;

use super::*;
use crate::crew_routines::{RoutineRun, Routines, reason_words};
use crate::crew_schedule;

fn amount(whole: u64) -> CrewAmount {
    CrewAmount::of_hundredths(whole * 100).expect("an amount")
}

fn price_under() -> Value {
    json!({
        "kind": "page", "url": "https://www.toko.example/bali?day=3", "tell": "price_under", "under": 900_000,
        "currency": "IDR", "beside": "Night flight", "every_ms": 3_600_000,
        "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"},
    })
}

fn routine(id: &str, when: &Value) -> Value {
    json!({"id": id, "memberId": "leo", "name": "Ticket to Bali", "when": when, "whenLabel": "the host's words",
        "enabled": true, "armed": true, "revision": 1})
}

fn listed(routines: Vec<Value>) -> Routines {
    let mut out = Routines::default();
    out.replace(&json!({"watchesPages": true, "routines": routines, "groupRoutines": []})).expect("a list");
    out
}

#[test]
fn a_row_says_what_is_watched_and_how_often() {
    let words = "Under Rp 900.000, looked at every hour, 08:00 to 20:00";
    assert_eq!(row_words(&price_under(), "Asia/Jakarta").as_deref(), Some(words));
    let changes = json!({"kind": "page", "url": "https://www.toko.example/kopi", "tell": "changes", "every_ms": 86_400_000});
    assert_eq!(row_words(&changes, "").as_deref(), Some("Changes at toko.example, looked at once a day"));
}

#[test]
fn a_way_of_starting_this_client_does_not_know_keeps_the_list_and_the_words_of_the_host() {
    let mut newer = price_under();
    newer["tell"] = json!("sold_out");
    let mut odd = routine("odd", &price_under());
    odd["page"] = json!("not a page");
    let list = listed(vec![
        routine("known", &price_under()),
        routine("newer", &newer),
        routine("letter", &json!({"kind": "a_letter", "from": "Bu Sari"})),
        odd,
    ]);
    assert_eq!((list.all().len(), list.left_out), (4, 0));
    let words = |id: &str| list.get(id).expect("listed").when_words("Asia/Jakarta", |_| String::new());
    assert!(words("known").starts_with("Under Rp 900.000"));
    assert_eq!((words("newer").as_str(), words("letter").as_str()), ("the host's words", "the host's words"));
    assert!(list.get("odd").expect("listed").page.is_none());
}

#[test]
fn an_older_host_watches_no_pages() {
    let mut list = Routines::default();
    list.replace(&json!({"routines": []})).expect("a list");
    assert!(!list.watches_pages());
    assert!(listed(vec![]).watches_pages());
}

#[test]
fn money_reads_as_the_host_writes_it() {
    let cases = [("IDR", 115_000_000, "Rp 1.150.000"), ("USD", 1_250, "$12.50"), ("SEK", 120_000, "SEK 1,200"), ("MYR", 9_900, "RM 99")];
    for (currency, hundredths, shown) in cases {
        assert_eq!(money(CrewAmount::of_hundredths(hundredths).expect("an amount"), currency), shown);
    }
    assert_eq!((sign("IDR"), sign("SGD"), sign("SEK")), ("Rp", "S$", "SEK"));
}

#[test]
fn an_amount_is_read_as_people_type_it() {
    for typed in ["900000", "900.000", "900,000", "Rp 900.000", "Rp. 900.000,-", "900 000", "IDR 900.000", "900.000,00", "900.000."] {
        assert_eq!(typed_amount(typed), Some(amount(900_000)), "{typed}");
    }
    for typed in ["12.50", "12,5", "$12.50"] {
        assert_eq!(typed_amount(typed).map(CrewAmount::hundredths), Some(1_250), "{typed}");
    }
    assert_eq!(typed_amount("1,200.50").map(CrewAmount::hundredths), Some(120_050));
    for typed in ["", "0", "cheap", "1.50.000", "12.5000", "0.900", ".900", "9e5", "-", "1..5", "99999999999999999999"] {
        assert_eq!(typed_amount(typed), None, "{typed}");
    }
}

#[test]
fn a_short_word_behind_an_amount_counts_and_any_other_letters_are_refused() {
    for typed in ["900rb", "900 rb", "900RB", "900 ribu", "900k", "900K", "Rp 900rb", "Rp. 900 rb,-", "900rb IDR", "0,9jt", "0.9 juta", "0.9m"] {
        assert_eq!(typed_amount(typed), Some(amount(900_000)), "{typed}");
    }
    for typed in ["1,5jt", "1.5 jt", "1.5m", "1,50 juta", "1500rb", "1 500 rb"] {
        assert_eq!(typed_amount(typed), Some(amount(1_500_000)), "{typed}");
    }
    assert_eq!(typed_amount("12,5k"), Some(amount(12_500)));
    // "1,5 M" is 1.5 billion to one reader and 1.5 million to another, and so is "1.500rb".
    let unclear = ["1,5M", "1.500rb", "1.250jt", "1,234k", "1.500.000rb"];
    let unknown = ["900rbu", "900x", "900 or less", "about 900", "900kr", "900 ribuan", "900mil", "900jt more", "900 per kg", "-900"];
    for typed in unclear.into_iter().chain(unknown) {
        assert_eq!(typed_amount(typed), None, "{typed}");
    }
}

#[test]
fn an_amount_in_another_money_is_known_as_one() {
    for (typed, currency) in [("900", "IDR"), ("Rp 900", "IDR"), ("idr 900", "IDR"), ("$50", "SGD"), ("S$50", "SGD"), ("50 EUR", "EUR"), ("SEK 50", "SEK")] {
        assert!(!typed_in_another(typed, currency), "{typed} for {currency}");
    }
    for (typed, currency) in [("$50", "IDR"), ("Rp 900rb", "USD"), ("US$50", "SGD"), ("50 EUR", "IDR"), ("SEK 50", "USD")] {
        assert!(typed_in_another(typed, currency), "{typed} for {currency}");
    }
}

#[test]
fn an_amount_is_written_out_where_it_was_typed_short() {
    for (typed, currency, whole) in [
        ("900rb", Some("IDR"), Some("Rp 900.000")),
        ("1,5jt", None, Some("1.500.000")),
        ("Rp 1,5jt", None, Some("Rp 1.500.000")),
        ("900000", Some("IDR"), Some("Rp 900.000")),
        ("1.5k", Some("USD"), Some("$1,500")),
        ("900.000", Some("IDR"), None),
        ("900", None, None),
        ("900rbu", Some("IDR"), None),
    ] {
        assert_eq!(written_out(typed, currency).as_deref(), whole, "{typed}");
    }
}

#[test]
fn an_address_may_be_typed_without_its_beginning() {
    assert_eq!(address(" toko.example/kopi ").as_deref(), Some("https://toko.example/kopi"));
    assert_eq!(address("http://toko.example").as_deref(), Some("https://toko.example"));
    assert_eq!(address("https://toko.example/a?b=http://c").as_deref(), Some("https://toko.example/a?b=http://c"));
    for typed in ["", "toko", "the ticket page", "ftp://toko.example", "https://toko", "toko.example and more"] {
        assert_eq!(address(typed), None, "{typed}");
    }
    assert_eq!(site("https://www.toko.example/kopi"), "toko.example");
}

#[test]
fn a_reason_reads_as_words_and_an_unknown_one_too() {
    assert_eq!(problem("page_gone"), Some(CrewPageProblem::Gone));
    assert_eq!(problem("app_unavailable: Gmail"), None);
    assert_eq!(problem("page_on_fire").map(problem_words), Some("Troupe can't watch this page"));
    assert_eq!(reason_words("page_no_price", "Leo"), "There is no price on the page any more");
    assert_eq!(remedy(CrewPageProblem::NoAnswer), Remedy::Wait);
    assert_eq!(remedy(CrewPageProblem::Gone), Remedy::Edit);
    let run = json!({"runId": "r", "routineId": "a", "memberId": "leo", "status": "failed", "stopReason": "page_gone"});
    let run: RoutineRun = serde_json::from_value(run).expect("a run");
    assert_eq!(run.page_problem(), Some(CrewPageProblem::Gone));
    assert!(run.app_problem().is_none());
}

#[test]
fn a_picked_price_is_found_again_and_a_lone_one_needs_no_words() {
    let price = |currency: &str, beside: Option<&str>| CrewPagePrice {
        amount: amount(5),
        currency: currency.to_owned(),
        shown: String::new(),
        read_as: None,
        beside: beside.map(str::to_owned),
    };
    let several = [price("IDR", Some("Day")), price("IDR", Some("Night"))];
    assert!(same_price(&several, "IDR", Some("Night")).is_some_and(|found| found.beside.as_deref() == Some("Night")));
    assert!(same_price(&several, "IDR", None).is_none());
    assert!(same_price(&several[..1], "USD", None).is_some());
    let export = CrewPagePrice { shown: "$3.500".into(), read_as: Some("$3,500".into()), ..price("USD", None) };
    assert_eq!(price_words(&export), "$3.500, read as $3,500");
    assert_eq!(price_words(&several[0]), several[0].shown);
}

#[test]
fn of_two_amounts_with_the_same_words_the_lower_one_is_the_choice() {
    let price = |shown: &str, whole: u64, beside: &str| CrewPagePrice {
        amount: amount(whole),
        currency: "IDR".to_owned(),
        shown: shown.to_owned(),
        read_as: None,
        beside: Some(beside.to_owned()),
    };
    let sale = [price("Rp 1.150.000", 1_150_000, "1 kg"), price("Rp 850.000", 850_000, "1 kg")];
    let shown = |prices: &[CrewPagePrice]| choices(prices).into_iter().map(|price| price.shown.clone()).collect::<Vec<_>>();
    assert_eq!(shown(&sale), ["Rp 850.000"]);
    assert_eq!(same_price(&sale, "IDR", Some("1 kg")).map(|price| price.shown.as_str()), Some("Rp 850.000"));
    let on_one_line = |words: &str| words.replace("Rp ", "Rp\u{a0}");
    let words = "There are two prices now: Rp 1.150.000 and Rp 850.000. Troupe can watch the lowest one.";
    assert_eq!(unclear_words(&sale), Some(on_one_line(words)));
    let words = "The price may be Rp 1.150.000 now. Check that it is the one to watch.";
    assert_eq!(unclear_words(&sale[..1]), Some(on_one_line(words)));
    assert_eq!(unclear_words(&[]), None);
    let apart = [sale[0].clone(), price("Rp 300.000", 300_000, "250 g")];
    assert_eq!(shown(&apart).len(), 2);
    assert_eq!(unclear_words(&apart).as_deref(), Some("There are two prices now. Pick the one to watch."));
}

#[test]
fn a_question_has_the_words_of_the_page_beside_each_amount() {
    let price = |shown: &str, whole: u64, beside: Option<&str>| CrewPagePrice {
        amount: amount(whole),
        currency: "IDR".to_owned(),
        shown: shown.to_owned(),
        read_as: None,
        beside: beside.map(str::to_owned),
    };
    let both = [price("Rp 1.150.000", 1_150_000, Some("Kopi Gayo 1 kg")), price("Rp 850.000", 850_000, Some("Kopi Gayo (from)"))];
    assert_eq!(unclear_lines(&both), ["Rp\u{a0}1.150.000 · Kopi Gayo 1 kg", "Rp\u{a0}850.000 · Kopi Gayo (from)"]);
    assert_eq!(unclear_lines(&both[1..]), ["Beside it on the page: Kopi Gayo (from)"]);
    let bare = [price("Rp 1.150.000", 1_150_000, None), price("Rp 850.000", 850_000, Some("Mulai dari"))];
    assert_eq!(unclear_lines(&bare), ["Rp\u{a0}1.150.000", "Rp\u{a0}850.000 · Mulai dari"]);
    let same = [both[0].clone(), price("Rp 850.000", 850_000, Some("Kopi Gayo 1 kg"))];
    assert!(unclear_lines(&same).is_empty() && unclear_lines(&[]).is_empty());
}

#[test]
fn a_routine_that_reached_its_price_is_over_and_not_paused() {
    let mut reached = routine("reached", &price_under());
    reached["enabled"] = json!(false);
    reached["armed"] = json!(false);
    let paused = reached.clone();
    reached["page"] = json!({"over": "reached", "overAt": 5, "price": {"amount": 890_000, "currency": "IDR", "shown": "Rp 890.000"}});
    let mut paused = paused;
    paused["id"] = json!("paused");
    let list = listed(vec![reached, paused, routine("on", &price_under())]);
    let ids = |of: Vec<&crate::crew_routines::CrewRoutine>| of.into_iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(crew_schedule::over(&list)), ["reached"]);
    assert_eq!(ids(crew_schedule::paused(&list, 10)), ["paused"]);
    assert_eq!(crew_schedule::summary(&list, &[], 10, 0, 0, false), "2 routines · 1 paused");
}

#[test]
fn a_look_is_never_a_time_it_runs_at() {
    let mut on = routine("on", &price_under());
    on["page"] = json!({"nextLookAt": 500, "lookedAt": 1});
    let list = listed(vec![on]);
    assert!(list.get("on").expect("listed").slots(0).is_empty());
    assert!(list.coming_up(0, 4, |_, _| false).is_empty());
    let week = crew_schedule::week(&list, &[], 10, |_| 0, |_, _| false);
    assert!(matches!(week[0].slots[0].went, crew_schedule::Went::AllDay { done: 0, .. }));
}
