//! What a row of looks at one page leads to.

use troupe_protocol::ws::CrewAmount;
use url::Url;

use super::*;
use crate::automation::page::fetch::Fetched;
use crate::automation::page::look::read_page;

const T0: i64 = 1_800_000_000_000;
const HOUR: i64 = 60 * MINUTE_MS;

/// A routine that is on, and the clock of its host.
struct Watched {
    watch: PageWatch,
    state: PageState,
    now: i64,
}

/// What a look led to, in one word, and the next one.
type Led = (&'static str, Next);

const QUIET: Led = ("quiet", Next::AsPlanned);
/// A question for the person. The watch goes on.
const ASKS: Led = ("ask", Next::AsPlanned);

fn exam(rooms: &[&str]) -> String {
    let rooms: String = rooms.iter().map(|room| format!("<li>{room}")).collect();
    format!(
        "<h1>Jadwal ujian semester ganjil</h1><ul>{rooms}</ul>\
         <p>Bawa kartu mahasiswa dan datang lebih awal.</p>"
    )
}

fn price(text: &str) -> String {
    format!(
        "<h1>Kopi Gayo 1 kg</h1><p>{text}</p>\
         <p>Disangrai setiap Selasa dan dikirim ke seluruh Indonesia.</p>"
    )
}

fn read(html: &str) -> Looked {
    let page = read_page(Fetched {
        url: Url::parse("https://kampus.example/jadwal").unwrap(),
        html: html.to_string(),
        mark: None,
    });
    Looked::Read(Box::new(page.unwrap()))
}

impl Watched {
    fn new(tell: PageTell) -> Self {
        Self {
            watch: PageWatch {
                url: "https://kampus.example/jadwal".into(),
                tell,
                every_ms: 3_600_000,
                active_hours: None,
            },
            state: PageState::default(),
            now: T0,
        }
    }

    /// One that watches the text, after its two first looks.
    fn settled(html: &str) -> Self {
        let mut it = Self::new(PageTell::Changes);
        it.look(html);
        assert_eq!(it.look(html), QUIET);
        it
    }

    fn under(rupiah: u64) -> Self {
        Self::new(PageTell::PriceUnder(PriceLimit {
            under: CrewAmount::of_hundredths(rupiah * 100).unwrap(),
            currency: "IDR".into(),
            beside: None,
        }))
    }

    /// The price beside `words`.
    fn picks(&mut self, words: &str) {
        let PageTell::PriceUnder(limit) = &mut self.watch.tell else {
            unreachable!()
        };
        limit.beside = Some(words.into());
    }

    fn judge(&mut self, looked: Result<Looked, Refusal>) -> (Verdict, Next) {
        let judged = self.state.judge(&self.watch, looked, self.now);
        self.state = judged.state;
        // The next look comes when it was planned.
        self.now = match judged.next {
            Next::At(at) => at,
            Next::NotBefore(at) => at.max(self.now + HOUR),
            Next::AsPlanned | Next::Never => self.now + HOUR,
        };
        (judged.verdict, judged.next)
    }

    fn led(&mut self, looked: Result<Looked, Refusal>) -> Led {
        let (verdict, next) = self.judge(looked);
        let word = match verdict {
            Verdict::Quiet => "quiet",
            Verdict::Tell(event) if event.notice.is_some() => "ask",
            Verdict::Tell(_) => "tell",
            Verdict::Fail(_) => "fail",
        };
        (word, next)
    }

    fn look(&mut self, html: &str) -> Led {
        self.led(Ok(read(html)))
    }

    fn fails(&mut self, problem: CrewPageProblem) -> Led {
        self.led(Err(problem.into()))
    }

    /// The page leads to a question, after the look that makes sure of it.
    #[track_caller]
    fn asks(&mut self, html: &str) {
        let soon = Next::At(self.now + MINUTE_MS);
        let led = [self.look(html), self.look(html)];
        assert_eq!(led, [("quiet", soon), ASKS], "{html}");
    }

    /// The change that the page now has, after the look that makes sure of it.
    fn told(&mut self, html: &str) -> RunEvent {
        let soon = Next::At(self.now + MINUTE_MS);
        assert_eq!(self.look(html), ("quiet", soon));
        match self.judge(Ok(read(html))).0 {
            Verdict::Tell(event) => event,
            _ => panic!("nothing was told"),
        }
    }
}

#[test]
fn two_first_looks_start_nothing_and_a_change_is_told_once() {
    let mut it = Watched::new(PageTell::Changes);
    assert!(it.state.is_new());
    let soon = Next::At(T0 + MINUTE_MS);
    assert_eq!(
        it.look(&exam(&["Aljabar: 201", "Fisika: 105"])),
        ("quiet", soon)
    );
    assert!(it.state.is_new());
    assert_eq!(it.look(&exam(&["Aljabar: 201", "Fisika: 105"])), QUIET);
    assert!(!it.state.is_new());
    assert_eq!(it.look(&exam(&["Aljabar: 201", "Fisika: 105"])), QUIET);

    let event = it.told(&exam(&["Aljabar: 204", "Fisika: 105"]));
    assert_eq!(event.count, 1);
    assert_eq!(event.page.as_deref(), Some("https://kampus.example/jadwal"));
    assert_eq!(
        event.items,
        [json!({
            "was": ["Aljabar: 201"], "now": ["Aljabar: 204"],
            "after": "Jadwal ujian semester ganjil"
        })]
    );
    assert_eq!(it.look(&exam(&["Aljabar: 204", "Fisika: 105"])), QUIET);
}

#[test]
fn what_differs_between_the_first_looks_is_left_out_and_shown() {
    let page =
        |visitors: u32, room: &str| exam(&[&format!("Dibaca {visitors} kali"), "Kimia: 3", room]);
    let mut it = Watched::new(PageTell::Changes);
    it.look(&page(10, "Fisika: 105"));
    it.look(&page(12, "Fisika: 105"));
    assert_eq!(it.look(&page(90, "Fisika: 105")), QUIET);
    assert_eq!(it.state.view(&it.watch, None).leaves_out, 1);
    let event = it.told(&page(95, "Fisika: 106"));
    assert_eq!(event.items[0]["now"], json!(["Fisika: 106"]));
}

#[test]
fn a_change_that_is_gone_a_minute_later_is_not_told() {
    let was = exam(&["Aljabar: 201"]);
    let mut it = Watched::settled(&was);
    let soon = Next::At(it.now + MINUTE_MS);
    assert_eq!(it.look(&exam(&["Sedang diperbaiki"])), ("quiet", soon));
    assert_eq!(it.look(&was), QUIET);
    assert_eq!(it.look(&was), QUIET);
}

#[test]
fn a_place_that_changes_at_every_look_is_told_three_times_and_then_left_out() {
    let page = |stock: u32| exam(&[&format!("Sisa kursi {stock}"), "Kimia: 3", "Fisika: 105"]);
    let mut it = Watched::settled(&page(40));
    it.told(&page(39));
    it.told(&page(38));
    it.told(&page(37));
    assert_eq!(it.look(&page(36)), QUIET);
    assert_eq!(it.look(&page(35)), QUIET);
    assert_eq!(it.state.view(&it.watch, None).leaves_out, 1);
    // Everything else on the page still counts.
    let other = page(34).replace("Fisika: 105", "Fisika: 9");
    assert_eq!(it.told(&other).items[0]["now"], json!(["Fisika: 9"]));
}

#[test]
fn a_list_that_grows_at_the_top_is_told_post_by_post() {
    let page = |posts: usize| {
        let posts: Vec<String> = (0..posts)
            .rev()
            .map(|n| format!("Pengumuman {n}"))
            .collect();
        exam(&posts.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let mut it = Watched::settled(&page(3));
    for posts in 4..=10 {
        it.now += 8 * HOUR;
        let event = it.told(&page(posts));
        let new = format!("Pengumuman {}", posts - 1);
        assert_eq!(event.count, 1);
        assert_eq!(event.items[0]["now"], json!([new]), "only the new one");
        assert_eq!(it.look(&page(posts)), QUIET);
    }
    assert_eq!(it.state.view(&it.watch, None).leaves_out, 0);

    // One came in the minute between the two first looks.
    let mut it = Watched::new(PageTell::Changes);
    it.look(&page(3));
    it.look(&page(4));
    assert_eq!(it.told(&page(5)).items[0]["now"], json!(["Pengumuman 4"]));
}

#[test]
fn the_fifth_change_of_a_day_waits_and_comes_with_the_next() {
    // Each at another place, so that none is left out.
    let page = |changed: usize| {
        let rooms: Vec<String> = (0..8)
            .map(|n| {
                format!(
                    "Ruang {n}: {}",
                    if n < changed { "penuh" } else { "kosong" }
                )
            })
            .collect();
        exam(&rooms.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let mut it = Watched::settled(&page(0));
    for changed in 1..=4 {
        it.told(&page(changed));
    }
    for _ in 0..3 {
        assert_eq!(it.look(&page(5)), QUIET);
        assert!(it.state.view(&it.watch, None).waits);
    }
    assert_eq!(it.look(&page(6)), QUIET);
    it.now = T0 + 30 * HOUR;
    let event = it.told(&page(6));
    assert_eq!(
        event.items[0]["now"],
        json!(["Ruang 4: penuh", "Ruang 5: penuh"])
    );
    assert!(!it.state.view(&it.watch, None).waits);
}

/// A look is on 15 January 2027 at first, one day later with each `day`.
#[test]
fn an_exam_that_moves_is_told_and_the_day_of_an_update_never() {
    let page = |day: u32, updated: u32| {
        exam(&[
            &format!("Aljabar: {day} Maret"),
            &format!("Diperbarui {updated} Januari 2027"),
        ])
    };
    let mut it = Watched::settled(&page(12, 15));
    for day in 1..=5 {
        it.now = T0 + i64::from(day) * DAY_MS;
        assert_eq!(it.look(&page(12, 15 + day)), QUIET);
    }
    // Off for two weeks: the page is from a day when nobody looked.
    it.now = T0 + 19 * DAY_MS;
    assert_eq!(it.look(&page(12, 28)), QUIET);
    let event = it.told(&page(14, 28));
    assert_eq!(event.count, 1);
    assert_eq!(event.items[0]["was"], json!(["Aljabar: 12 Maret"]));
    assert_eq!(event.items[0]["now"], json!(["Aljabar: 14 Maret"]));
    assert_eq!(it.look(&page(14, 28)), QUIET);
}

#[test]
fn an_update_is_not_told_later_when_something_else_was_told_that_day() {
    let page = |rooms: [&str; 2], updated: &str| {
        exam(&[rooms[0], "Kimia: 3", rooms[1], "Biologi: 7", updated])
    };
    let old = "Updated 3 January 2027";
    let new = "Updated 16 January 2027";
    let mut it = Watched::settled(&page(["Aljabar: 201", "Fisika: 105"], old));
    it.now = T0 + DAY_MS;
    it.look(&page(["Aljabar: 204", "Fisika: 105"], new));
    // Only one of the two was there a minute ago, so the other waits.
    let (verdict, _) = it.judge(Ok(read(&page(["Aljabar: 204", "Fisika: 9"], new))));
    assert!(matches!(verdict, Verdict::Tell(event) if event.count == 1));
    it.now = T0 + 5 * DAY_MS;
    let event = it.told(&page(["Aljabar: 204", "Fisika: 9"], new));
    assert_eq!(event.count, 1);
    assert_eq!(event.items[0]["now"], json!(["Fisika: 9"]));
}

/// Hourly looks see such a line change once in 24, which is not all the time.
#[test]
fn a_short_date_of_today_is_not_told_every_day_and_an_exam_tomorrow_is() {
    let page = |day: u32, exam_on: &str| {
        exam(&[
            &format!("Aljabar: {exam_on}"),
            &format!("Diperbarui {day}/01"),
        ])
    };
    let mut it = Watched::settled(&page(15, "12/03/2027"));
    for days in 1..8 {
        it.now = T0 + i64::from(days) * DAY_MS;
        assert_eq!(it.look(&page(15 + days, "12/03/2027")), QUIET);
    }
    let event = it.told(&page(22, "23/01/2027"));
    assert_eq!(event.items[0]["now"], json!(["Aljabar: 23/01/2027"]));
}

#[test]
fn an_exam_that_moves_while_the_computer_was_off_is_told_on_its_old_day() {
    let page = |day: u32| exam(&[&format!("Algebra: {day} January 2027")]);
    let mut it = Watched::settled(&page(20));
    it.now = T0 + 5 * DAY_MS;
    let event = it.told(&page(27));
    assert_eq!(event.items[0]["now"], json!(["Algebra: 27 January 2027"]));
}

#[test]
fn a_price_is_told_once_and_ends_the_routine() {
    let mut it = Watched::under(900_000);
    assert_eq!(it.look(&price("Rp 1.150.000")), QUIET);
    assert_eq!(it.look(&price("Rp 900.000")), QUIET, "as much is not under");
    let soon = Next::At(it.now + MINUTE_MS);
    assert_eq!(it.look(&price("Rp 899.000")), ("quiet", soon));
    let (verdict, next) = it.judge(Ok(read(&price("Rp 899.000"))));
    let Verdict::Tell(event) = verdict else {
        panic!("nothing was told");
    };
    assert_eq!(next, Next::Never);
    assert_eq!(
        event.items,
        [json!({
            "price": "Rp 899.000", "was": "Rp 900.000", "limit": "under Rp 900.000",
            "beside": "Kopi Gayo 1 kg"
        })]
    );
    let view = it.state.view(&it.watch, None);
    assert_eq!(view.over, Some(CrewPageOver::Reached));
    assert_eq!(view.price.unwrap().shown, "Rp 899.000");
}

#[test]
fn a_price_that_is_low_for_a_minute_is_not_told() {
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    it.look(&price("Rp 1.150"));
    assert_eq!(it.look(&price("Rp 1.150.000")), QUIET);
    let soon = Next::At(it.now + MINUTE_MS);
    assert_eq!(
        it.look(&price("Rp 1.150")),
        ("quiet", soon),
        "it begins anew"
    );
}

/// A page with prices in the data of the shop, beside another one in its text.
fn shop(name: &str, amounts: &[&str], text: &str) -> String {
    let offer = |(nth, amount): (usize, &&str)| json!({ "sku": format!("{name}-{nth}"), "price": amount, "priceCurrency": "IDR" });
    let offers: Vec<Value> = amounts.iter().enumerate().map(offer).collect();
    let data = json!({ "@type": "Product", "name": name, "offers": offers });
    let text = price(text);
    format!(r#"<script type="application/ld+json">{data}</script>{text}"#)
}

#[test]
fn an_amount_at_another_place_is_not_the_price_that_is_watched() {
    let shipping = "Gratis ongkir mulai Rp 50.000";
    let by_shop = |name: &str, amount: &str| shop(name, &[amount], shipping);
    use CrewPageProblem::{NoPrice, PriceUnclear};
    // The price was in the text, or in the data of the shop.
    for (before, why) in [
        (price("Rp 1.150.000"), PriceUnclear),
        (by_shop("Kopi", "1150000"), NoPrice),
    ] {
        let mut it = Watched::under(900_000);
        assert_eq!(it.look(&before), QUIET);
        if why == PriceUnclear {
            it.asks(&price(shipping));
        } else {
            it.look(&price(shipping));
            assert_eq!(it.look(&price(shipping)), ("fail", Next::AsPlanned));
        }
        assert_eq!(it.look(&price(shipping)), QUIET);
        let view = it.state.view(&it.watch, None);
        assert_eq!(view.problem, Some(why));
        assert_eq!(view.over, None);
        // It is for sale again.
        assert_eq!(it.look(&before), QUIET);
        it.told(
            &before
                .replace("1.150.000", "850.000")
                .replace("1150000", "850000"),
        );
    }
    // The shop's data has another name, or the lowest price of several alone.
    let long = "Kopi Gayo ".repeat(12);
    for (name, field, now) in [
        ("Kopi", "price", "Kopi, promo akhir tahun"),
        ("Kaos Merah", "price", "Kaos Biru"),
        ("Kopi", "lowPrice", "Kopi (from)"),
        (long.as_str(), "lowPrice", "(from)"),
    ] {
        let mut it = Watched::under(900_000);
        it.look(&by_shop(name, "1150000"));
        let is_from = field == "lowPrice";
        let page = by_shop(if is_from { name } else { now }, "60000");
        let page = page.replace("\"price\"", &format!("\"{field}\""));
        it.asks(&page);
        let view = it.state.view(&it.watch, None);
        assert_eq!(view.problem, Some(PriceUnclear));
        let beside = view.prices[0].beside.as_deref().unwrap_or_default();
        assert!(beside.ends_with(now), "{beside}");
    }
}

/// Shops add words and a second amount just when a price falls.
#[test]
fn a_price_on_sale_in_other_words_is_asked_about() {
    for sale in [
        "Rp 850.000 <span>Hemat 26%</span>",
        "<span>Hemat 26%</span> Rp 850.000",
        "<b>Diskon s.d. 26%</b> <b>Rp 850.000</b>",
        "-26%</p><p>Rp 850.000",
        "Harga promo: Rp 850.000 Gratis ongkir",
        "Rp 850.000 Hanya sampai Minggu",
        "Terjual 1rb+</p><p>Rp 850.000",
        "<del>Rp 1.150.000</del> Rp 850.000 Hemat 26%",
        "Rp 850.000</p><p>Gratis ongkir mulai Rp 50.000",
        "Rp 850.000</p><p>Cicilan 3 x Rp 283.000",
    ] {
        let mut it = Watched::under(900_000);
        assert_eq!(it.look(&price("Rp 1.150.000")), QUIET);
        it.asks(&price(sale));
        let view = it.state.view(&it.watch, None);
        assert_eq!(view.problem, Some(CrewPageProblem::PriceUnclear));
        assert_eq!(view.prices[0].shown, "Rp 850.000", "{sale}");
    }
    // What is crossed out is no text.
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    let crossed = "<span style='text-decoration: line-through'>Rp 1.150.000</span> Rp 850.000";
    it.told(&price(crossed));
}

/// The person would leave such a question alone, and the next one would come too late.
#[test]
fn an_amount_over_the_limit_is_shown_and_never_asked_about() {
    let sale = |amount: &str| format!("Turun harga!</p><p>Rp {amount}");
    let beside = |amount: &str| price(&format!("Rp 1.150.000</p><p>{}", sale(amount)));
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    for _ in 0..3 {
        assert_eq!(it.look(&beside("1.100.000")), QUIET);
        assert!(!it.state.is_failing());
    }
    it.asks(&beside("850.000"));
    // Lower again, on the next day.
    for _ in 0..22 {
        assert_eq!(it.look(&beside("790.000")), QUIET);
    }
    let led = [(); 4].map(|()| it.look(&beside("790.000")));
    assert_eq!(led.iter().filter(|led| **led == ASKS).count(), 1);

    // The old price is gone. The watch goes on, also after a week.
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    let over = price(&sale("1.100.000"));
    for _ in 0..200 {
        assert_eq!(it.look(&over), QUIET);
    }
    let view = it.state.view(&it.watch, None);
    assert_eq!(view.problem, Some(CrewPageProblem::PriceUnclear));
    assert_eq!(
        (view.prices[0].shown.as_str(), view.over),
        ("Rp 1.100.000", None)
    );
    let under = price(&sale("850.000"));
    it.asks(&under);
}

/// Nobody can tell from the page alone which one is paid.
#[test]
fn a_second_amount_beside_the_price_is_for_a_person_to_pick() {
    let both = "<span class='harga-lama'>Rp 1.150.000</span> Rp 850.000 Hemat 26%";
    for (sale, may_be) in [
        (both, ["Rp 1.150.000", "Rp 850.000"]),
        (
            "Rp 1.150.000</p><p>Rp 850.000",
            ["Rp 1.150.000", "Rp 850.000"],
        ),
        (
            "Harga normal Rp 1.150.000 Harga promo Rp 850.000",
            ["Rp 1.150.000", "Rp 850.000"],
        ),
        (
            "Rp 1.150.000 Khusus member Rp 850.000",
            ["Rp 1.150.000", "Rp 850.000"],
        ),
        // Sizes that were not there before.
        (
            "250 g: Rp 300.000</p><p>1 kg: Rp 1.150.000",
            ["Rp 300.000", "Rp 1.150.000"],
        ),
    ] {
        let mut it = Watched::under(900_000);
        it.look(&price("Rp 1.150.000"));
        it.asks(&price(sale));
        let view = it.state.view(&it.watch, None);
        assert_eq!(view.problem, Some(CrewPageProblem::PriceUnclear));
        let shown: Vec<String> = view.prices.into_iter().map(|price| price.shown).collect();
        assert_eq!(shown, may_be);
        assert!(it.state.waits_for_pick());
        // The sale is over.
        assert_eq!(it.look(&price("Rp 1.150.000")), QUIET);
        assert!(it.state.view(&it.watch, None).prices.is_empty());
    }
    // Picked again, the lower one is the price, and both are known.
    let mut it = Watched::under(800_000);
    it.picks("Hemat 26%");
    for _ in 0..3 {
        assert_eq!(it.look(&price(both)), QUIET);
    }
    assert_eq!(it.state.price.as_ref().unwrap().shown, "Rp 850.000");
    it.told(&price(&both.replace("850.000", "790.000")));

    // The shop's own data has two now.
    let mut it = Watched::under(900_000);
    it.look(&shop("Kopi", &["1150000"], ""));
    let two = shop("Kopi", &["1150000", "850000"], "");
    it.asks(&two);
    assert!(it.state.waits_for_pick());
}

#[test]
fn a_person_is_asked_once_about_the_same_prices() {
    let mut it = Watched::under(900_000);
    let both = |low: &str| price(&format!("Rp 1.150.000</p><p>{low}"));
    let mut led = Vec::new();
    for low in ["Rp 850.000", "Rp 850.000", "Rp 790.000"] {
        // The sale is over for a day.
        it.now += 24 * HOUR;
        it.look(&price("Rp 1.150.000"));
        it.look(&both(low));
        led.push(it.look(&both(low)));
        let view = it.state.view(&it.watch, None);
        assert_eq!(view.problem, Some(CrewPageProblem::PriceUnclear));
        assert_eq!(view.prices.len(), 2);
    }
    assert_eq!(led, [ASKS, QUIET, ASKS]);
    // Nobody answered, and the price itself is still watched.
    it.told(&price("Rp 880.000"));
}

/// Another neighbour at each look.
#[test]
fn a_list_asks_once_a_day() {
    let list = |name: &str, amount: usize| {
        price(&format!("Rp 1.150.000</p><p>{name}</p><p>Rp {amount}.000"))
    };
    let mut it = Watched::under(900_000);
    it.picks("Kopi Gayo 1 kg");
    it.look(&list("Kopi Toraja", 95));
    let mut asked = 0;
    for at in 0..72 {
        let page = list(&format!("Kopi nomor {at}"), 800 - at);
        let led = [it.led(Ok(read(&page))), it.led(Ok(read(&page)))];
        asked += led.iter().filter(|led| **led == ASKS).count();
    }
    assert_eq!(asked, 6, "144 hours");

    // Two that take turns are asked about once each.
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    let mut asked = Vec::new();
    for day in 0..8 {
        let page = list(["Kopi Bali", "Teh Melati"][day % 2], 90);
        for _ in 0..24 {
            if it.look(&page) == ASKS {
                asked.push(day);
            }
        }
    }
    assert_eq!(asked.len(), 2, "{asked:?}");
}

/// What a person saw and did not pick stays known when they save.
#[test]
fn a_save_does_not_forget_what_was_asked() {
    let page = |below: &str| price(&format!("Rp 1.150.000</p><p>{below}"));
    let (one, other) = (page("Obral</p><p>Rp 850.000"), page("Teh</p><p>Rp 80.000"));
    let mut it = Watched::under(900_000);
    it.picks("Kopi Gayo 1 kg");
    it.look(&price("Rp 1.150.000"));
    it.asks(&one);
    // Saved while the other one is there.
    it.state = it.state.clone().begun_anew();
    assert!(!it.state.waits_for_pick());
    it.look(&other);
    it.now += 48 * HOUR;
    for page in [&one, &one, &other, &other] {
        assert_eq!(it.look(page), QUIET);
        assert!(!it.state.waits_for_pick());
    }
    // For less it is another question.
    let less = page("Obral</p><p>Rp 700.000");
    it.asks(&less);
    it.now += 48 * HOUR;
    // Another product is new.
    it.state = it.state.clone().begun_anew();
    it.picks("Teh Hijau 1 kg");
    let tea = |page: &str| page.replace("Kopi Gayo", "Teh Hijau");
    it.look(&tea(&price("Rp 1.150.000")));
    it.asks(&tea(&one));
}

#[test]
fn another_size_is_not_the_one_that_was_picked() {
    let sizes = |small: &str, large: &str| {
        let row = |size: &str, amount: &str| match amount {
            "" => String::new(),
            amount => format!("<p>Paket {size}: {amount}</p>"),
        };
        price(&format!("{}{}", row("250 g", small), row("1 kg", large)))
    };
    let mut it = Watched::under(900_000);
    it.picks("Paket 1 kg");
    assert_eq!(it.look(&sizes("Rp 60.000", "Rp 950.000")), QUIET);
    // Only the small one is left, then one that says nothing.
    assert_eq!(it.look(&sizes("Rp 60.000", "")), QUIET);
    let one = price("Rp 60.000");
    it.asks(&one);
    // The small one is on sale, and that is another price.
    for small in ["Rp 40.000", "Rp 60.000 Rp 40.000 Hemat 33%"] {
        assert_eq!(it.look(&sizes(small, "Rp 950.000")), QUIET, "{small}");
    }
    it.now += 24 * HOUR;
    let both = sizes("Rp 60.000", "Rp 950.000 Rp 880.000 Hemat 7%");
    it.asks(&both);
    it.look(&sizes("Rp 60.000", "Rp 950.000"));
    it.told(&sizes("Rp 60.000", "Rp 880.000"));
}

#[test]
fn a_price_that_cannot_be_watched_is_refused_when_it_is_turned_on() {
    use CrewPageProblem::{AlreadyUnder, NoPrice, OtherCurrency, PriceUnclear};
    let it = Watched::under(900_000);
    let pages: [(String, Option<CrewPageProblem>); 5] = [
        (price("Rp 1.150.000"), None),
        (price("Rp 899.000"), Some(AlreadyUnder)),
        (price("$70"), Some(OtherCurrency)),
        (price("Segera hadir"), Some(NoPrice)),
        (
            price("Besar Rp 1.950.000</p><p>Kecil Rp 990.000"),
            Some(PriceUnclear),
        ),
    ];
    for (html, why) in pages {
        let Looked::Read(reading) = read(&html) else {
            unreachable!()
        };
        assert_eq!(PageState::refusal(&it.watch, &reading), why, "{html}");
    }
}

#[test]
fn a_failure_is_told_at_the_second_look_and_only_once() {
    let page = exam(&["Aljabar: 201"]);
    let mut it = Watched::settled(&page);
    let gone = CrewPageProblem::Gone;
    assert_eq!(it.fails(gone), QUIET);
    assert!(!it.state.is_failing());
    assert_eq!(it.fails(gone), ("fail", Next::AsPlanned));
    assert!(it.state.is_failing());
    assert_eq!(it.fails(gone), QUIET);
    assert_eq!(it.look(&page), QUIET);
    assert!(!it.state.is_failing());
    assert_eq!(it.fails(gone), QUIET, "it counts anew");
}

#[test]
fn a_site_that_does_not_answer_is_told_after_a_day() {
    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    let began = it.now;
    let mut led = QUIET;
    while led == QUIET {
        led = it.fails(CrewPageProblem::NoAnswer);
    }
    assert_eq!(led.0, "fail");
    assert_eq!(it.now - HOUR - began, 24 * HOUR);
}

#[test]
fn a_site_is_asked_again_when_it_said() {
    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    let at = it.now + 5 * HOUR;
    let busy = Refusal {
        problem: CrewPageProblem::NoAnswer,
        not_before: Some(at),
    };
    assert_eq!(it.led(Err(busy)), ("quiet", Next::NotBefore(at)));
}

#[test]
fn after_a_week_without_the_page_it_ends_and_a_long_sleep_is_no_week() {
    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    it.fails(CrewPageProblem::Gone);
    it.now += 30 * 24 * HOUR;
    assert_eq!(it.fails(CrewPageProblem::Gone).1, Next::AsPlanned);

    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    let began = it.now;
    let mut led = QUIET;
    while led.1 != Next::Never {
        led = it.fails(CrewPageProblem::Refuses);
    }
    assert_eq!(led.0, "ask", "the teammate says that it ended");
    assert_eq!(it.now - HOUR - began, 7 * 24 * HOUR);
    let view = it.state.view(&it.watch, None);
    assert_eq!(view.over, Some(CrewPageOver::GaveUp));
}

#[test]
fn a_question_is_one_of_the_four_in_a_day() {
    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    it.state.told = vec![it.now; 4];
    let sale = price("Promo</p><p>Rp 850.000");
    let until = it.now + 24 * HOUR;
    while it.now < until {
        assert_eq!(it.look(&sale), QUIET);
    }
    assert_eq!(it.look(&sale), ASKS);
    assert_eq!(it.state.told.len(), 1);
}

#[test]
fn what_never_reached_the_chat_is_new_again() {
    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    let new = exam(&["Aljabar: 204"]);
    it.told(&new);
    it.state.told_by("run-1");
    assert!(!it.state.take_back("run-0"), "another run");
    assert!(it.state.take_back("run-1"));
    assert!(!it.state.take_back("run-1"));
    assert_eq!(it.told(&new).items[0]["was"], json!(["Aljabar: 201"]));

    let mut it = Watched::under(900_000);
    it.look(&price("Rp 1.150.000"));
    it.told(&price("Rp 899.000"));
    it.state.told_by("run-2");
    assert!(it.state.take_back("run-2"));
    assert_eq!(it.state.over, None);
    it.told(&price("Rp 899.000"));
}

#[test]
fn a_site_that_says_nothing_changed_is_believed() {
    let page = exam(&["Aljabar: 201"]);
    let mut it = Watched::settled(&page);
    assert_eq!(it.led(Ok(Looked::Same)), QUIET);
    let new = exam(&["Aljabar: 204"]);
    it.look(&new);
    // The change is still there a minute later.
    assert_eq!(it.led(Ok(Looked::Same)).0, "tell");

    let mut it = Watched::under(900_000);
    it.look(&price("Rp 899.000"));
    assert_eq!(it.led(Ok(Looked::Same)).0, "tell");
}

#[test]
fn what_is_kept_can_be_read_back_and_says_nothing_in_a_log() {
    let mut it = Watched::settled(&exam(&["Aljabar: 201"]));
    it.look(&exam(&["Aljabar: 204"]));
    let kept = serde_json::to_string(&it.state).unwrap();
    it.state = serde_json::from_str(&kept).unwrap();
    assert_eq!(it.led(Ok(read(&exam(&["Aljabar: 204"])))).0, "tell");

    let line = format!("{:?}", Watched::under(900_000).watch);
    assert!(!line.contains("kampus") && !line.contains("900"), "{line}");
}
