//! Whole small pages, before and after: which amount is still the price that was
//! picked. The shops and what they sell are made up.

use url::Url;

use super::*;
use crate::automation::page::fetch::Fetched;
use crate::automation::page::look::read_page;
use Found::{NoPrice, Price, Unclear};

/// What the watch makes of a page.
#[derive(Debug, PartialEq)]
enum Found {
    Price(&'static str),
    /// A person is asked which of these it is.
    Unclear(&'static [&'static str]),
    NoPrice,
}

/// One line of the page for each part between `/`.
fn prices(lines: &str) -> Prices {
    let lines: String = lines
        .split(" / ")
        .map(|line| format!("<p>{line}</p>"))
        .collect();
    let html = format!(
        "{lines}<h2>Tentang toko</h2><p>Disangrai setiap Selasa di Bandung dan dikirim ke seluruh \
         Indonesia oleh Pak Rahmat.</p>"
    );
    let page = read_page(Fetched {
        url: Url::parse("https://toko.example/kopi").unwrap(),
        html,
        mark: None,
    });
    page.unwrap_or_else(|why| panic!("{lines}: {:?}", why.problem))
        .prices
}

fn limit(beside: Option<&str>) -> PriceLimit {
    PriceLimit {
        under: CrewAmount::of_hundredths(100).unwrap(),
        currency: "IDR".into(),
        beside: beside.map(Into::into),
    }
}

/// Picks the price of `was`, beside those words when there are several, and looks
/// at `now`.
#[track_caller]
fn check(was: &str, beside: Option<&str>, now: &str, found: &Found) {
    let limit = limit(beside);
    let Ok((_, place)) = prices(was).pick(&limit, None) else {
        panic!("nothing to pick on {was}");
    };
    let (shown, problem) = match prices(now).pick(&limit, Some(&place)) {
        Ok((price, _)) => (vec![price.shown], None),
        Err(not) => {
            let prices = not.prices.into_iter().map(|price| price.shown).collect();
            (prices, Some(not.problem))
        }
    };
    let shown: Vec<String> = shown;
    let (may_be, why): (&[&str], _) = match found {
        Price(shown) => (std::slice::from_ref(shown), None),
        Unclear(shown) => (shown, Some(CrewPageProblem::PriceUnclear)),
        NoPrice => (&[], Some(CrewPageProblem::NoPrice)),
    };
    assert_eq!(shown, may_be, "{was} -> {now}");
    assert_eq!(problem, why, "{was} -> {now}");
}

const WAS: &str = "Kopi Gayo / Rp 1.150.000";
const OLD: &str = "Rp 1.150.000";
const LOW: &str = "Rp 850.000";
const BOTH: Found = Unclear(&[OLD, LOW]);

/// The price of `WAS` fell, and the page says so in the words of shops.
const FELL: [(&str, Found); 31] = [
    ("Kopi Gayo / Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Rp 850.000 Hemat 26%", Price(LOW)),
    ("Kopi Gayo / Hemat 26% / Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Harga diskon Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Harga hemat: Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Promo bulan ini Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Discount price Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Harga setelah diskon Rp 850.000", Price(LOW)),
    (
        "Kopi Gayo / Harga normal <del>Rp 1.150.000</del> / Harga diskon Rp 850.000",
        Price(LOW),
    ),
    ("Kopi Gayo / Rp 850.000 Hemat Rp 300.000", Price(LOW)),
    (
        "Kopi Gayo / Rp 850.000 / Gratis ongkir mulai Rp 50.000",
        Price(LOW),
    ),
    (
        "Kopi Gayo / Rp 850.000 / Cicilan 3 x Rp 283.000",
        Price(LOW),
    ),
    ("Kopi Gayo / Rp 850.000 (Rp 850/g)", Price(LOW)),
    ("Kopi Gayo / Rp 850.000 / Voucher Rp 20.000", Price(LOW)),
    (
        "Kopi Gayo / Flash sale / Berakhir dalam 02:13:45 / Rp 850.000",
        Price(LOW),
    ),
    // The old price stands there too, and nothing says which one is paid.
    ("Kopi Gayo / Rp 1.150.000 Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Rp 850.000", BOTH),
    (
        "Kopi Gayo / Harga normal Rp 1.150.000 / Harga diskon Rp 850.000",
        BOTH,
    ),
    (
        "Kopi Gayo / Harga normal / Rp 1.150.000 / Harga promo / Rp 850.000",
        BOTH,
    ),
    (
        "Kopi Gayo / Rp 1.150.000 / Promo bulan ini Rp 850.000",
        BOTH,
    ),
    (
        "Kopi Gayo / Harga normal Rp 1.150.000 Discount price Rp 850.000",
        BOTH,
    ),
    (
        "Kopi Gayo / Rp 1.150.000 / Promo akhir tahun / Rp 850.000",
        BOTH,
    ),
    ("Kopi Gayo / Rp 1.150.000 Khusus member Rp 850.000", BOTH),
    (
        "Kopi Gayo / Rp 1.150.000 / Khusus member / Rp 850.000",
        BOTH,
    ),
    ("Kopi Gayo / Rp 1.150.000 / Promo diskon Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Bayar cuma Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Setelah kupon Rp 850.000", BOTH),
    (
        "Kopi Gayo / Rp 1.150.000 / Harga setelah voucher Rp 850.000",
        BOTH,
    ),
    // It may be the price, or what is saved, or that of members.
    ("Kopi Gayo / Potongan harga Rp 850.000", Unclear(&[LOW])),
    ("Kopi Gayo / Khusus member Rp 850.000", Unclear(&[LOW])),
    (
        "Kopi Gayo / Spesial akhir tahun / Rp 850.000",
        Unclear(&[LOW]),
    ),
];

#[test]
fn a_price_that_fell_is_found_or_asked_about() {
    for (now, found) in &FELL {
        check(WAS, None, now, found);
    }
}

/// Whichever amount a person picks, the same page is not asked about again.
#[test]
fn a_page_does_not_ask_twice() {
    for (page, _) in &FELL {
        let on_page = prices(page);
        for price in &on_page.list {
            let limit = limit(price.beside.as_deref());
            let Ok((picked, place)) = on_page.pick(&limit, None) else {
                panic!("{page}: {} cannot be picked", price.shown);
            };
            let Ok((again, _)) = on_page.pick(&limit, Some(&place)) else {
                panic!("{page}: asks again after {}", price.shown);
            };
            assert_eq!(
                (&picked.shown, &again.shown),
                (&price.shown, &price.shown),
                "{page}"
            );
        }
    }
}

/// Numbers, dates and neighbours change every day, and the price does not.
#[test]
fn a_price_that_stayed_is_still_the_price_whatever_changes_around_it() {
    let pages = [
        (WAS, "Kopi Gayo / Terjual 12 Rp 1.150.000"),
        (WAS, "Kopi Gayo / Stok 2 Rp 1.150.000"),
        (WAS, "Kopi Gayo / Tersisa 4512 Rp 1.150.000"),
        (
            "Kopi Gayo / (12 customer reviews) / Rp 1.150.000",
            "Kopi Gayo / (13 customer reviews) / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / (12 ulasan pelanggan) / Rp 1.150.000",
            "Kopi Gayo / (13 ulasan pelanggan) / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / Dilihat 230 kali / Rp 1.150.000",
            "Kopi Gayo / Dilihat 1.231 kali / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / 4,8 (120 ulasan) / Rp 1.150.000",
            "Kopi Gayo / 4,9 (1rb+ ulasan) / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / Berakhir dalam 02:13:45 / Rp 1.150.000",
            "Kopi Gayo / Berakhir dalam 01:59:03 / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / Berakhir dalam 3 hari 2 jam / Rp 1.150.000",
            "Kopi Gayo / Berakhir dalam 2 hari 9 jam / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / Diperbarui 30/12/2026 / Rp 1.150.000",
            "Kopi Gayo / Diperbarui 31/12/2026 / Rp 1.150.000",
        ),
        (
            "Kopi Gayo / 12 orang melihat / Rp 1.150.000",
            "Kopi Gayo / 9 orang melihat / Rp 1.150.000",
        ),
        // Numbers that nobody foresaw, and a new line.
        (
            "Kopi Gayo / Nomor 12 di Kopi / Rp 1.150.000",
            "Kopi Gayo / Nomor 15 di Kopi / Rp 1.150.000",
        ),
        (WAS, "Kopi Gayo / Pilihan redaksi / Rp 1.150.000"),
        // Below it.
        (
            WAS,
            "Kopi Gayo / Rp 1.150.000 / Kopi Bali / Harga: Rp 90.000",
        ),
        (
            WAS,
            "Kopi Gayo / Rp 1.150.000 / Gratis ongkir setelah belanja Rp 50.000",
        ),
        (WAS, "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000"),
        (
            WAS,
            "Kopi Gayo / Rp 1.150.000 / Stok habis / Produk serupa / Kopi Gayo 250 g / Rp 60.000",
        ),
        (
            WAS,
            "Kopi Gayo / Rp 1.150.000 atau Rp 95.000/bulan / Hemat Rp 50.000",
        ),
        (
            WAS,
            "Kopi Gayo / Harga Rp 1.150.000 / Harga coret Rp 1.300.000",
        ),
    ];
    for (was, now) in pages {
        check(was, None, now, &Price(OLD));
    }
}

/// What is under the limit on the page is another thing, or may be one.
#[test]
fn another_product_is_never_the_price() {
    let sizes = "Paket 250 g: Rp 300.000 / Paket 1 kg: Rp 1.150.000";
    let large = Some("Paket 1 kg");
    let products = "Kopi Gayo / 1 kg: Rp 1.150.000 / Kopi Toraja / 1 kg: Rp 950.000";
    let tents = "Tenda 4 orang Rp 1.150.000 / Tenda 2 orang Rp 400.000";
    let small = Unclear(&["Rp 60.000"]);
    for (was, beside, now, found) in [
        // The first one is sold out, and what is there is like it.
        (
            WAS,
            None,
            "Kopi Gayo / Stok habis / Produk serupa / Kopi Gayo 250 g / Rp 60.000",
            &small,
        ),
        (WAS, None, "Kopi Gayo 250 g / Rp 60.000", &small),
        (WAS, None, "Kopi Gayo / 250 g: Rp 60.000", &small),
        (WAS, None, "Kopi Gayo / Mulai Rp 60.000/bulan", &small),
        (
            "Tenda 4 orang / Rp 1.150.000",
            None,
            "Tenda 2 orang / Rp 60.000",
            &small,
        ),
        // Nothing there may be it.
        (WAS, None, "Kopi Gayo / Stok habis", &NoPrice),
        (
            WAS,
            None,
            "Kopi Gayo / Stok habis / Gratis ongkir mulai Rp 50.000",
            &NoPrice,
        ),
        (WAS, None, "Kopi Gayo / Cicilan Rp 95.000/bulan", &NoPrice),
        (WAS, None, "Kopi Gayo / 3 x Rp 283.000", &NoPrice),
        (WAS, None, "Teh Melati / Rp 60.000", &NoPrice),
        // The neighbour in a list is another one now.
        (
            "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000",
            Some("Kopi Gayo"),
            "Kopi Gayo / Rp 1.150.000 / Kopi Bali / Rp 90.000",
            &Price(OLD),
        ),
        // One of several.
        (
            sizes,
            large,
            "Paket 250 g: Rp 290.000 / Paket 1 kg: Rp 1.150.000",
            &Price(OLD),
        ),
        (
            sizes,
            large,
            "Paket 250 g: Rp 300.000 / Paket 1 kg: Rp 850.000",
            &Price(LOW),
        ),
        (sizes, large, "Paket 250 g: Rp 290.000", &NoPrice),
        (sizes, large, "Paket 1 kg: Rp 850.000", &Price(LOW)),
        (
            sizes,
            large,
            "Paket 250 g: Rp 300.000 / Paket 1 kg: Rp 1.150.000 Rp 850.000",
            &BOTH,
        ),
        (
            sizes,
            large,
            "Paket 250 g: Rp 300.000 / Paket 1 kg: Rp 1.150.000 / Rp 850.000",
            &BOTH,
        ),
        (
            tents,
            Some("Tenda 4 orang"),
            "Tenda 2 orang Rp 390.000",
            &NoPrice,
        ),
        (
            products,
            None,
            "Kopi Gayo / 1 kg: Rp 850.000 / Kopi Toraja / 1 kg: Rp 950.000",
            &Price("Rp 950.000"),
        ),
        (products, None, "Kopi Gayo / 1 kg: Rp 850.000", &NoPrice),
    ] {
        check(was, beside, now, found);
    }
}

/// The page writes its currency behind the amount, or a number stands in front.
#[test]
fn a_number_in_front_of_a_price_is_none() {
    for (lines, found) in [
        ("Kopi Gayo / Terjual 12 Rp 1.150.000", &[OLD][..]),
        ("Kopi Gayo / Pesanan 4512 Rp 1.150.000", &[OLD]),
        ("Kopi Gayo / 24 Rp 950", &["24 Rp", "Rp 950"]),
        (
            "Kopi Gayo / Rp 1.150.000 / Teh / 24 Rp 950",
            &[OLD, "Rp 950"],
        ),
        (
            "Kopi Gayo / 1.150.000 IDR / Teh / 950 IDR 24",
            &["1.150.000 IDR", "950 IDR"],
        ),
    ] {
        let found_there: Vec<String> = prices(lines)
            .text
            .into_iter()
            .map(|spot| spot.price.shown)
            .collect();
        assert_eq!(found_there, found, "{lines}");
    }
}
