//! Whole small pages, before and after: which amount is still the price that was
//! picked. The shops and what they sell are made up.

use url::Url;

use super::*;
use crate::automation::page::fetch::Fetched;
use crate::automation::page::look::read_page;
use Is::{NoPrice, Price, Unclear};

/// What the watch makes of a page.
#[derive(Debug, PartialEq)]
enum Is {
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
        under: CrewAmount::of_hundredths(90_000_000).unwrap(),
        currency: "IDR".into(),
        beside: beside.map(Into::into),
    }
}

/// What `page` has of the price that stood at `place`, and its place now.
#[track_caller]
fn looked(page: &str, limit: &PriceLimit, place: Option<&Place>) -> (Is, Option<Place>) {
    let (shown, place) = match prices(page).look(limit, place) {
        Err(CrewPageProblem::NoPrice) => return (NoPrice, None),
        Err(problem) => panic!("{page}: {problem:?}"),
        Ok(found) if found.prices.is_empty() => {
            let (price, place) = found.price.unwrap();
            (Price(price.shown.leak()), Some(place))
        }
        Ok(found) => {
            let shown = found.prices.into_iter().map(|price| &*price.shown.leak());
            let shown: Vec<&str> = shown.collect();
            (Unclear(shown.leak()), found.price.map(|(_, place)| place))
        }
    };
    (shown, place)
}

/// Picks the price of `was`, beside those words when there are several, and looks
/// at `now`.
#[track_caller]
fn check(was: &str, beside: Option<&str>, now: &str, found: &Is) {
    let limit = limit(beside);
    let (Price(_), Some(place)) = looked(was, &limit, None) else {
        panic!("nothing to pick on {was}");
    };
    let (is, _) = looked(now, &limit, Some(&place));
    assert_eq!(is, *found, "{was} -> {now}");
}

const WAS: &str = "Kopi Gayo / Rp 1.150.000";
const OLD: &str = "Rp 1.150.000";
const LOW: &str = "Rp 850.000";
/// The page asks: under the limit, and not all around it is as at the pick.
const ASKS: Is = Unclear(&[LOW]);
const BOTH: Is = Unclear(&[OLD, LOW]);
const SMALL: Is = Unclear(&["Rp 60.000"]);

/// The price of `WAS` fell, and the page says so in the words of shops.
const FELL: [(&str, Is); 48] = [
    ("Kopi Gayo / Rp 850.000", Price(LOW)),
    ("Kopi Gayo / Rp 850.000 Hemat 26%", ASKS),
    ("Kopi Gayo / Hemat 26% / Rp 850.000", ASKS),
    ("Kopi Gayo / Harga diskon Rp 850.000", ASKS),
    ("Kopi Gayo / Harga hemat: Rp 850.000", ASKS),
    ("Kopi Gayo / Promo bulan ini Rp 850.000", ASKS),
    ("Kopi Gayo / Discount price Rp 850.000", ASKS),
    ("Kopi Gayo / Harga setelah diskon Rp 850.000", ASKS),
    (
        "Kopi Gayo / Harga normal <del>Rp 1.150.000</del> / Harga diskon Rp 850.000",
        ASKS,
    ),
    (
        "Kopi Gayo / Rp 850.000 / Gratis ongkir mulai Rp 50.000",
        Unclear(&[LOW, "Rp 50.000"]),
    ),
    (
        "Kopi Gayo / Rp 850.000 / Cicilan 3 x Rp 283.000",
        Unclear(&[LOW, "Rp 283.000"]),
    ),
    (
        "Kopi Gayo / Rp 850.000 / Voucher Rp 20.000",
        Unclear(&[LOW, "Rp 20.000"]),
    ),
    (
        "Kopi Gayo / Flash sale / Berakhir dalam 02:13:45 / Rp 850.000",
        ASKS,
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
    // Words that are on no list.
    ("Kopi Gayo / Rp 1.150.000 / Diskon jadi Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 Diskon jadi Rp 850.000", BOTH),
    (
        "Kopi Gayo / Rp 1.150.000 / Hemat! Sekarang Rp 850.000",
        BOTH,
    ),
    ("Kopi Gayo / Rp 1.150.000 / Turun harga! / Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Obral / Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Cuci gudang Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Price drop / Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Anda bayar / Rp 850.000", BOTH),
    ("Kopi Gayo / Rp 1.150.000 / Rp 850.000 saja", BOTH),
    ("Kopi Gayo / Diskon jadi Rp 850.000", ASKS),
    ("Kopi Gayo / Rp 850.000 saja", ASKS),
    // A smaller bag, or many of them.
    ("Kopi Gayo / Mulai dari Rp 60.000", SMALL),
    ("Kopi Gayo / From Rp 60.000", SMALL),
    ("Kopi Gayo / Beli 10 Rp 60.000", SMALL),
    ("Kopi Gayo / Qty 10: Rp 60.000", SMALL),
    // More than one amount in the line.
    (
        "Kopi Gayo / Rp 850.000 Hemat Rp 300.000",
        Unclear(&[LOW, "Rp 300.000"]),
    ),
    (
        "Kopi Gayo / Rp 850.000 (Rp 850/g)",
        Unclear(&[LOW, "Rp 850"]),
    ),
    (
        "Kopi Gayo / Rp 1.150.000 atau Rp 95.000/bulan / Hemat Rp 50.000",
        Unclear(&[OLD, "Rp 95.000", "Rp 50.000"]),
    ),
    (
        "Kopi Gayo / Hemat 26% Rp 300.000 / Bayar Rp 850.000",
        Unclear(&["Rp 300.000", LOW]),
    ),
    // It may be the price, or what is saved, or that of members.
    ("Kopi Gayo / Potongan harga Rp 850.000", ASKS),
    ("Kopi Gayo / Khusus member Rp 850.000", ASKS),
    ("Kopi Gayo / Spesial akhir tahun / Rp 850.000", ASKS),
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
        for price in prices(page).list {
            let limit = limit(price.beside.as_deref());
            let (_, place) = looked(page, &limit, None);
            let (is, _) = looked(page, &limit, place.as_ref());
            assert_eq!(is, Price(price.shown.clone().leak()), "{page}");
        }
    }
}

#[test]
fn a_question_has_the_words_of_the_page() {
    let limit = limit(None);
    let (_, place) = looked(WAS, &limit, None);
    for (page, words) in [
        ("Kopi Gayo / Mulai dari Rp 60.000", "Mulai dari"),
        (
            "Kopi Gayo / Rp 1.150.000 / Harga diskon: Rp 60.000",
            "Harga diskon",
        ),
        ("Kopi Gayo / Rp 1.150.000 / Rp 60.000 saja", "saja"),
        ("Kopi Gayo / Rp 1.150.000 / Obral / Rp 60.000", "Obral"),
        ("Kopi Gayo / Rp 1.150.000 / Rp 60.000", "Kopi Gayo"),
    ] {
        let on_page = prices(page);
        let asked = on_page.look(&limit, place.as_ref()).unwrap().prices;
        let beside = asked.last().unwrap().beside.clone();
        assert_eq!(beside.as_deref(), Some(words), "{page}");
        // Sent back, they pick it.
        let picked = on_page.look(&self::limit(Some(words)), None).unwrap();
        assert_eq!(picked.price.unwrap().0.shown, "Rp 60.000", "{page}");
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
        (
            "Kopi Gayo / Enak / Mantap / Suka / Rp 1.150.000",
            "Kopi Gayo / Harum / Cepat sampai / Lumayan / Rp 1.150.000",
        ),
        // One that costs more.
        (
            WAS,
            "Kopi Gayo / Harga Rp 1.150.000 / Harga coret Rp 1.300.000",
        ),
    ];
    for (was, now) in pages {
        check(was, None, now, &Price(OLD));
    }
    // What stood below it at the pick, and what is below the next product.
    let list = "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000";
    for now in [
        "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 80.000",
        "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000 / Kopi Bali / Rp 90.000",
        "Teh Melati / Rp 20.000 / Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000",
    ] {
        check(list, Some("Kopi Gayo"), now, &Price(OLD));
    }
}

/// What is under the limit on the page is another thing, or may be one.
#[test]
fn another_product_is_never_the_price() {
    let sizes = "Paket 250 g: Rp 300.000 / Paket 1 kg: Rp 1.150.000";
    let large = Some("Paket 1 kg");
    let products = "Kopi Gayo / 1 kg: Rp 1.150.000 / Kopi Toraja / 1 kg: Rp 950.000";
    let toraja = Some("Kopi Toraja: 1 kg");
    let tents = "Tenda 4 orang Rp 1.150.000 / Tenda 2 orang Rp 400.000";
    for (was, beside, now, found) in [
        // The first one is sold out, and what is there is like it.
        (
            WAS,
            None,
            "Kopi Gayo / Stok habis / Produk serupa / Kopi Gayo 250 g / Rp 60.000",
            &SMALL,
        ),
        (WAS, None, "Kopi Gayo 250 g / Rp 60.000", &SMALL),
        (WAS, None, "Kopi Gayo / 250 g: Rp 60.000", &SMALL),
        (WAS, None, "Kopi Gayo / Mulai Rp 60.000/bulan", &SMALL),
        (
            "Tenda 4 orang / Rp 1.150.000",
            None,
            "Tenda 2 orang / Rp 60.000",
            &SMALL,
        ),
        // Nothing there may be it.
        (WAS, None, "Kopi Gayo / Stok habis", &NoPrice),
        (
            WAS,
            None,
            "Kopi Gayo / Stok habis / Gratis ongkir mulai Rp 50.000",
            &Unclear(&["Rp 50.000"]),
        ),
        (
            WAS,
            None,
            "Kopi Gayo / 3 x Rp 283.000",
            &Unclear(&["Rp 283.000"]),
        ),
        // The lines between are the same, and the first one is not.
        (
            "Kaos Merah / Katun / S-XL / Lengan pendek / Rp 1.150.000",
            None,
            "Kaos Biru / Katun / S-XL / Lengan pendek / Rp 60.000",
            &SMALL,
        ),
        // The name stands below.
        (
            "Produk hari ini / Rp 1.150.000 / Kopi Gayo",
            None,
            "Produk hari ini / Rp 60.000 / Teh Melati",
            &SMALL,
        ),
        (WAS, None, "Teh Melati / Rp 60.000", &NoPrice),
        // The neighbour in a list is another one now.
        (
            "Kopi Gayo / Rp 1.150.000 / Kopi Toraja / Rp 95.000",
            Some("Kopi Gayo"),
            "Kopi Gayo / Rp 1.150.000 / Kopi Bali / Rp 90.000",
            &Unclear(&[OLD, "Rp 90.000"]),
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
        (sizes, large, "Paket 1 kg: Rp 850.000", &ASKS),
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
            toraja,
            "Kopi Gayo / 1 kg: Rp 850.000 / Kopi Toraja / 1 kg: Rp 950.000",
            &Price("Rp 950.000"),
        ),
        (products, toraja, "Kopi Gayo / 1 kg: Rp 850.000", &NoPrice),
    ] {
        check(was, beside, now, found);
    }
}

/// The shirt that was picked is sold out, and another one costs the same for a day.
#[test]
fn a_part_of_the_place_never_takes_over() {
    let limit = limit(None);
    let sold_out = "Kaos Merah / Stok 0 / Produk terkait / Kaos Biru / Rp 1.150.000";
    let (_, picked) = looked("Kaos Merah / Rp 1.150.000", &limit, None);
    let (is, place) = looked(sold_out, &limit, picked.as_ref());
    assert_eq!(is, Price(OLD));
    let cheaper = sold_out.replace("1.150.000", "850.000");
    assert_eq!(looked(&cheaper, &limit, place.as_ref()).0, ASKS);
}

/// A price that is not that of the same day, time, size or product.
#[test]
fn one_word_that_changed_is_enough_to_ask() {
    let is_wrong = |(was, beside, now, found): &(&str, Option<&str>, &str, Is)| {
        let limit = limit(*beside);
        let (_, place) = looked(was, &limit, None);
        let (is, _) = looked(now, &limit, place.as_ref());
        (is != *found).then(|| format!("{now}: {is:?}"))
    };
    let wrong: Vec<String> = [
        (
            "Tiket Bali / 12 Maret 2027 / Rp 1.150.000",
            None,
            "Tiket Bali / 13 Maret 2027 / Rp 850.000",
            ASKS,
        ),
        (
            "Tiket Bali / Sabtu / Rp 1.150.000",
            None,
            "Tiket Bali / Selasa / Rp 850.000",
            ASKS,
        ),
        (
            "Kereta Senja / 08:00 Rp 1.150.000",
            None,
            "Kereta Senja / 21:30 Rp 850.000",
            ASKS,
        ),
        (
            "Kaos anak 10/12 / Rp 1.150.000",
            None,
            "Kaos anak 12/14 / Rp 850.000",
            ASKS,
        ),
        (
            "Kunci pas 9/16 inci / Rp 1.150.000",
            None,
            "Kunci pas 5/16 inci / Rp 850.000",
            ASKS,
        ),
        (
            "Paket 10.000 views / Rp 1.150.000",
            None,
            "Paket 1.000 views / Rp 850.000",
            ASKS,
        ),
        (
            "Kelas A+ / Rp 1.150.000",
            None,
            "Kelas A / Rp 850.000",
            ASKS,
        ),
        // Its name stands above another amount, or below.
        (
            "Kaos Biru / Rp 1.400.000 / Diskon / Rp 1.150.000 / Beli",
            Some("Diskon"),
            "Kaos Merah / Rp 1.500.000 / Diskon / Rp 850.000 / Beli",
            ASKS,
        ),
        (
            "Produk hari ini / Rp 1.150.000 / Lihat detail / Kopi Gayo",
            None,
            "Produk hari ini / Rp 60.000 / Lihat detail / Teh Melati",
            SMALL,
        ),
        (
            "Hari ini / Rp 1.150.000 / Ongkir Rp 95.000 / Kopi Gayo",
            Some("Hari ini"),
            "Hari ini / Rp 850.000 / Ongkir Rp 95.000 / Teh Melati",
            ASKS,
        ),
        // The sale stands below the shipping, which is no product.
        (
            "Kopi Gayo / Rp 1.150.000 / Pengiriman / Ongkir Rp 20.000",
            Some("Kopi Gayo"),
            "Kopi Gayo / Rp 1.150.000 / Pengiriman / Ongkir Rp 20.000 / Obral / Rp 850.000",
            BOTH,
        ),
        // Nothing under the limit is no question, only what is there now.
        (
            WAS,
            None,
            "Kopi Gayo / Rp 1.150.000 / Turun harga! / Rp 1.100.000",
            Price(OLD),
        ),
        (
            WAS,
            None,
            "Kopi Gayo / Turun harga! / Rp 1.100.000",
            Unclear(&["Rp 1.100.000"]),
        ),
    ]
    .iter()
    .filter_map(is_wrong)
    .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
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

/// Ten pages that were made up when the code was done.
#[test]
fn pages_that_the_code_was_not_written_for() {
    let furniture =
        "Meja Jati / Rp 2.100.000 / Kursi Jati / Rp 1.150.000 / Lemari Jati / Rp 3.000.000";
    let pages = [
        (
            "Beranda / Laptop / Laptop Nusa 14 / 4,7 (58 ulasan) / Rp 1.150.000 / Stok 8 / Keranjang",
            None,
            "Beranda / Laptop / Laptop Nusa 14 / 4,8 (61 ulasan) / -26% / Rp 850.000 / Stok 3 / Keranjang",
            ASKS,
        ),
        (
            "Sepatu Lari Angin / Harga resmi Rp 1.150.000 / Ukuran 42",
            None,
            "Sepatu Lari Angin / Harga resmi Rp 1.150.000 / Harga pelajar Rp 850.000 / Ukuran 42",
            BOTH,
        ),
        (
            "Konser Senja / Kelas A Rp 1.150.000 / Kelas B Rp 950.000",
            Some("Kelas A"),
            "Konser Senja / Kelas A habis / Kelas B Rp 850.000",
            ASKS,
        ),
        (
            "Camping stove / IDR 1,150,000 / Ships in 2 days",
            None,
            "Camping stove / Black Friday / IDR 850,000 / Ships in 2 days",
            Unclear(&["IDR 850,000"]),
        ),
        (
            "Sewa kamar / Rp 1.150.000 per malam / Termasuk sarapan",
            None,
            "Sewa kamar / Rp 850.000 per malam / Tanpa sarapan",
            ASKS,
        ),
        (
            "Jam Dinding / Rp 1.150.000 / Dikirim 2 Januari 2027",
            None,
            "Jam Dinding / Rp 850.000 / Dikirim 9 Januari 2027",
            ASKS,
        ),
        (
            furniture,
            Some("Kursi Jati"),
            "Meja Jati / Rp 700.000 / Kursi Jati / Rp 1.150.000 / Lemari Jati / Rp 800.000",
            Price(OLD),
        ),
        (
            furniture,
            Some("Kursi Jati"),
            "Meja Jati / Rp 2.100.000 / Lemari Jati / Rp 800.000",
            NoPrice,
        ),
        (
            "Paket Data 30 GB / Rp 1.150.000",
            None,
            "Paket Data 10 GB / Rp 850.000",
            ASKS,
        ),
        (
            "Tas Kulit / Rp 1.150.000 / Warna cokelat",
            None,
            "Tas Kulit / Rp 1.150.000 / Warna cokelat / Tambah dompet Rp 75.000",
            Unclear(&[OLD, "Rp 75.000"]),
        ),
    ];
    let mut wrong = Vec::new();
    for (was, beside, now, found) in &pages {
        let limit = limit(*beside);
        let (_, place) = looked(was, &limit, None);
        let (is, _) = looked(now, &limit, place.as_ref());
        if is != *found {
            wrong.push((now, is));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
