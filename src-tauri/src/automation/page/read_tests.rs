//! What Troupe reads of a page: its words, and its prices. The shops, the
//! schools and what they sell are made up.

use std::sync::Arc;
use std::time::Duration;

use troupe_protocol::ws::{CrewAmount, CrewPagePrice, CrewPageProblem};
use url::Url;

use super::fetch::Fetched;
use super::look::{read_page, Reading};
use super::test_site::{Reply, TestSite};
use super::{Fetcher, PriceLimit};

fn read(html: &str) -> Result<Reading, CrewPageProblem> {
    read_page(Fetched {
        url: Url::parse("https://toko.example/kopi").unwrap(),
        html: html.to_string(),
        mark: None,
    })
    .map_err(|refusal| refusal.problem)
}

fn problem(html: &str) -> Option<CrewPageProblem> {
    read(html).err()
}

fn lines(html: &str) -> Vec<String> {
    read(html).unwrap_or_else(|why| panic!("{why:?}")).lines
}

/// Each price as a person reads it, and the words beside it.
fn prices(html: &str) -> Vec<[String; 2]> {
    let page = read(html).unwrap_or_else(|why| panic!("{why:?}"));
    let read = |price: CrewPagePrice| {
        let beside = price.beside.unwrap_or_default();
        [format!("{} {}", price.shown, price.currency), beside]
    };
    page.prices.list.into_iter().map(read).collect()
}

fn one_price(html: &str) -> String {
    let found = prices(html);
    let [[shown, _]] = &found[..] else {
        panic!("{found:?}");
    };
    shown.clone()
}

/// Enough words that it is a page.
const ABOUT: &str = "<p>Biji kopi pilihan dari kebun Pak Rahmat, disangrai setiap hari Selasa \
    di Bandung dan dikirim ke seluruh Indonesia.</p>";

fn shop(inside: &str) -> String {
    format!(
        "<!doctype html><html><head><title>Toko Lestari</title></head><body>\
         <header><a href=/>Toko Lestari</a> Keranjang (2) Rp 45.000</header>\
         <nav><ul><li>Kopi<li>Teh<li>Gelas Rp 20.000</ul></nav>\
         <main><h1>Kopi Gayo</h1>{inside}{ABOUT}</main>\
         <aside>Orang juga melihat: Teh Melati Rp 30.000</aside>\
         <footer>Ongkir mulai Rp 9.000</footer></body></html>"
    )
}

#[test]
fn the_words_are_those_of_the_main_part() {
    let page = shop(
        "<script>var promo = 'Rp 1';</script><style>p{color:red}</style>\
         <!-- Rp 2 --><p>Berat <b>bersih</b>:\n   500\tg</p><p hidden>Rahasia</p>\
         <p style='display:none'>Tersembunyi</p><button>Beli</button>\
         <ul><li>Asal: Takengon<li>Panen: raya</ul>",
    );
    let text = lines(&page);
    assert_eq!(
        text[..4],
        [
            "Kopi Gayo",
            "Berat bersih: 500 g",
            "Asal: Takengon",
            "Panen: raya"
        ]
    );
    assert_eq!(text.len(), 5);
}

#[test]
fn a_page_without_a_main_part_loses_its_frame_and_its_notices() {
    let text = lines(
        "<body><header>Universitas Nusantara Raya</header>\
         <div class='cookie-bar'>We use cookies to remember you. <a>Accept</a></div>\
         <div role=navigation>Beranda Akademik</div>\
         <h1>Jadwal ujian akhir</h1><table><tr><td>Aljabar linear<td>Ruang 201\
         <tr><td>Fisika dasar<td>Ruang 105</table>\
         <p>Bawa kartu mahasiswa dan datang lima belas menit lebih awal.</p>\
         <footer>Jalan Merdeka 1</footer></body>",
    );
    assert_eq!(
        text,
        [
            "Jadwal ujian akhir",
            "Aljabar linear",
            "Ruang 201",
            "Fisika dasar",
            "Ruang 105",
            "Bawa kartu mahasiswa dan datang lima belas menit lebih awal.",
        ]
    );
}

#[test]
fn a_page_named_after_cookies_is_still_a_page() {
    let recipe = "Cream the butter, add the oats and bake for twelve minutes. ".repeat(40);
    let text = lines(&format!(
        "<div class='cookie-recipes'><p>{recipe}</p></div>"
    ));
    assert_eq!(text.len(), 1);
}

#[test]
fn a_page_that_a_person_cannot_read_here_says_why() {
    use CrewPageProblem::{NeedsBrowser, SignInNeeded};
    for (html, why) in [
        ("", NeedsBrowser),
        (
            "<div id=root></div><script src=/app.js></script>",
            NeedsBrowser,
        ),
        (
            "<noscript>You need to enable JavaScript to run this app, please do so now.</noscript>\
          <div id=app>Loading...</div>",
            NeedsBrowser,
        ),
        (
            "<h1>Welcome back</h1><p>Sign in to Kampus Nusantara to see your timetable and grades \
          for this term.</p><form><input name=u><input type=password></form>",
            SignInNeeded,
        ),
    ] {
        assert_eq!(problem(html), Some(why), "{html}");
    }
}

#[test]
fn a_long_page_is_cut_and_a_deep_one_is_read() {
    let deep = format!("{}{ABOUT}", "<div>".repeat(1_000));
    assert!(lines(&deep)[0].starts_with("Biji kopi"));
    let long = "<p>Satu kalimat tentang kopi yang enak sekali.</p>".repeat(5_000);
    let bytes: usize = lines(&long).iter().map(String::len).sum();
    assert_eq!(bytes, 64 * 1024);
}

/// Each of these would keep the host busy for minutes, or fill its memory.
#[test]
fn a_page_that_was_made_to_be_slow_is_given_up() {
    let open: String = (0..3_000).map(|n| format!("<b id={n}>")).collect();
    let pages = [
        "<div>".repeat(400_000),
        format!("{open}{}", "<p>x".repeat(100_000)),
        "Rp 5 ".repeat(400_000),
        format!("<p>{}</p>", "$1 ".repeat(660)).repeat(40),
        format!(
            "{}{}{}",
            "<div itemscope>".repeat(4),
            "<i itemprop=price>Rp 5</i>".repeat(60),
            "<wbr>".repeat(300_000)
        ),
    ];
    for page in &pages {
        let begun = std::time::Instant::now();
        let _ = read(page);
        let took = begun.elapsed().as_secs();
        assert!(took < 30, "{took} s: {}", &page[..40]);
    }
}

#[tokio::test]
async fn two_pages_are_read_at_once_and_the_next_one_waits() {
    let site = TestSite::open().await;
    let kopi = shop("<p>Rp 75.000</p>");
    site.has("toko.example/kopi", Reply::html(kopi));
    let fetcher = Fetcher::new(site.door()).unwrap();
    let turn = || Arc::clone(&fetcher.reading).try_acquire_owned();
    let (one, _two) = (turn().unwrap(), turn().unwrap());
    assert!(turn().is_err());

    let look = fetcher.try_out("https://toko.example/kopi", 1_800_000_000_000);
    tokio::pin!(look);
    let early = tokio::time::timeout(Duration::from_secs(1), look.as_mut()).await;
    assert!(early.is_err(), "two are read already");
    assert_eq!(site.pages_asked().len(), 1);
    drop(one);
    let Ok(tried) = look.await else {
        panic!("it was refused");
    };
    assert_eq!(tried.prices.len(), 1);
}

#[test]
fn the_data_that_a_shop_puts_there_for_search_goes_first() {
    let page = shop(
        r#"<p>Hemat Rp 100.000 hari ini, bayar Rp 1.150.000</p>
        <script type="application/ld+json">{"@context":"https://schema.org","@type":"Product",
        "name":"Kopi Gayo 5 kg","offers":{"@type":"Offer","price":"1150000.00",
        "priceCurrency":"IDR","availability":"https://schema.org/InStock"}}</script>"#,
    );
    assert_eq!(prices(&page), [["Rp 1.150.000 IDR", "Kopi Gayo 5 kg"]]);
}

#[test]
fn data_with_several_sizes_gives_each_with_its_name() {
    let page = shop(
        r#"<script type="application/ld+json">{"@graph":[{"@type":"BreadcrumbList"},
        {"@type":"ProductGroup","name":"House blend","hasVariant":[
        {"@type":"Product","name":"House blend 250 g","offers":{"price":9.5,"priceCurrency":"USD"}},
        {"@type":"Product","name":"House blend 1 kg","offers":[{"price":"31.00","priceCurrency":"USD"}]}
        ]}]}</script>"#,
    );
    assert_eq!(
        prices(&page),
        [
            ["$9.50 USD", "House blend 250 g"],
            ["$31 USD", "House blend 1 kg"],
        ]
    );
}

#[test]
fn other_data_is_read_too_and_a_product_beside_it_is_not() {
    for (data, shown) in [
        (
            r#"{"@type":"Product","offers":{"@type":"AggregateOffer","lowPrice":45000,
            "highPrice":90000,"priceCurrency":"IDR"}}"#,
            "Rp 45.000 IDR",
        ),
        (
            r#"[{"@type":"Product","offers":{"priceSpecification":[{"price":"19.99",
            "priceCurrency":"EUR"}]}}]"#,
            "€19.99 EUR",
        ),
        (
            r#"{"@type":"Product","offers":{"price":"75000","priceCurrency":"IDR"},
            "isSimilarTo":{"@type":"Product","offers":{"price":"1","priceCurrency":"IDR"}}}"#,
            "Rp 75.000 IDR",
        ),
    ] {
        let page = shop(&format!(
            "<script type='application/ld+json'>not json</script>\
             <script type=\"application/ld+json\">{data}</script>"
        ));
        assert_eq!(one_price(&page), shown);
    }
}

#[test]
fn marks_on_the_page_are_read_when_there_is_no_data() {
    let page = shop(
        "<div itemscope itemtype='https://schema.org/Product'><span itemprop=name>Teko tembaga</span>\
         <div itemprop=offers itemscope><meta itemprop=priceCurrency content=IDR>\
         <span itemprop=price content='325000'>Rp 325.000</span></div>\
         <div itemprop=isRelatedTo itemscope><span itemprop=name>Cangkir</span>\
         <span itemprop=price content='15000'>Rp 15.000</span></div></div>",
    );
    assert_eq!(prices(&page), [["Rp 325.000 IDR", "Teko tembaga"]]);

    let card = format!(
        "<html><head><meta property='og:price:amount' content='18.40'>\
         <meta property='og:price:currency' content='GBP'></head><body>{ABOUT}</body></html>"
    );
    assert_eq!(one_price(&card), "£18.40 GBP");
}

#[test]
fn a_price_in_the_text_is_read_as_a_person_reads_it() {
    for (text, shown) in [
        ("<p>Rp 1.150.000</p>", "Rp 1.150.000 IDR"),
        ("<p>Harga: Rp85.000,-</p>", "Rp85.000 IDR"),
        ("<p>IDR 85,000</p>", "IDR 85,000 IDR"),
        ("<p>Only $12.50 a bag</p>", "$12.50 USD"),
        ("<p>12,99 €</p>", "12,99 € EUR"),
        ("<p>£7 per week</p>", "£7 GBP"),
        ("<p>S$ 1,200</p>", "S$ 1,200 SGD"),
        ("<p>$<b>12</b><sup>99</sup></p>", "$12.99 USD"),
        // The crossed out one was last week.
        ("<p><del>Rp 200.000</del> Rp 150.000</p>", "Rp 150.000 IDR"),
        (
            "<p><span class='text-sm line-through'>Rp 200.000</span> Rp 150.000</p>",
            "Rp 150.000 IDR",
        ),
        // A form holds what is bought, and its fields are no text.
        (
            "<form><p>Rp 60.000</p><input value='Rp 5'><select><option>Rp 9</select></form>",
            "Rp 60.000 IDR",
        ),
    ] {
        assert_eq!(one_price(&shop(text)), shown, "{text}");
    }
}

/// "3.500" is three and a half in one country. Troupe takes the larger amount, and
/// says so.
#[test]
fn an_amount_that_can_be_read_in_two_ways_says_how_it_was_read() {
    for (text, shown, read_as) in [
        ("$3.500", "$3.500", Some("$3,500")),
        ("Rp 1,125 jt", "Rp 1,125 jt", Some("Rp 1.125.000.000")),
        ("€1.200", "€1.200", Some("€1,200")),
        // What it was read as stands there already.
        ("Rp85.000", "Rp85.000", None),
        ("$3,500", "$3,500", None),
        ("12,99 €", "12,99 €", None),
        ("Rp 1.150.000", "Rp 1.150.000", None),
    ] {
        let page = read(&shop(&format!("<p>{text}</p>"))).unwrap();
        let price = &page.prices.list[0];
        assert_eq!(price.shown, shown);
        assert_eq!(price.read_as.as_deref(), read_as, "{text}");
    }
}

#[test]
fn several_prices_come_with_the_words_beside_each() {
    let page = shop(
        "<ul><li>Paket 250 g: Rp 60.000<li>Paket 1 kg: Rp 210.000</ul>\
         <h2>Langganan</h2><p>Rp 190.000</p><p>4 orang membeli, stok 12</p>",
    );
    assert_eq!(
        prices(&page),
        [
            ["Rp 60.000 IDR", "Paket 250 g"],
            ["Rp 210.000 IDR", "Paket 1 kg"],
            ["Rp 190.000 IDR", "Langganan"],
        ]
    );
    // With their own words a person can tell the two apart.
    let sale = shop("<p>Harga normal Rp 80.000</p><p>Rp 60.000 Hemat 25%</p>");
    assert_eq!(
        prices(&sale),
        [
            ["Rp 80.000 IDR", "Harga normal"],
            ["Rp 60.000 IDR", "Hemat 25%"],
        ]
    );
    // Two that say the same get the line above in front.
    let list = shop("<h3>Gayo</h3><p>Harga: Rp 80.000</p><h3>Bali</h3><p>Harga: Rp 60.000</p>");
    assert_eq!(
        prices(&list),
        [
            ["Rp 80.000 IDR", "Gayo: Harga"],
            ["Rp 60.000 IDR", "Bali: Harga"],
        ]
    );
}

#[test]
fn what_is_sold_out_has_no_price() {
    let sold_out = shop(
        r#"<p>Rp 75.000</p><script type="application/ld+json">{"@type":"Product",
        "offers":{"price":"75000","priceCurrency":"IDR",
        "availability":"http://schema.org/OutOfStock"}}</script>"#,
    );
    assert!(prices(&sold_out).is_empty());
    assert!(prices(&shop("<p>Segera hadir, 12 warna.</p>")).is_empty());
}

fn limit(currency: &str, beside: Option<&str>) -> PriceLimit {
    PriceLimit {
        under: CrewAmount::of_hundredths(100).unwrap(),
        currency: currency.into(),
        beside: beside.map(Into::into),
    }
}

#[test]
fn the_price_that_was_picked_is_found_again_or_none_is() {
    let page = read(&shop(
        "<p>Paket 250 g: Rp 60.000</p><p>Paket 1 kg: Rp 210.000</p><p>Ekspor: $19</p>",
    ))
    .unwrap();
    let pick = |currency: &str, beside: Option<&str>| {
        let found = page.prices.look(&limit(currency, beside), None)?;
        let picked = found.price.map(|(price, _)| price.shown);
        picked.ok_or(CrewPageProblem::PriceUnclear)
    };
    assert_eq!(pick("IDR", Some("paket 1 KG")), Ok("Rp 210.000".into()));
    assert_eq!(pick("IDR", Some("1 kg")), Ok("Rp 210.000".into()));
    assert_eq!(pick("USD", None), Ok("$19".into()));
    assert_eq!(pick("IDR", None), Err(CrewPageProblem::PriceUnclear));
    assert_eq!(
        pick("IDR", Some("Paket")),
        Err(CrewPageProblem::PriceUnclear)
    );
    assert_eq!(
        pick("IDR", Some("Paket 5 kg")),
        Err(CrewPageProblem::PriceUnclear)
    );
    assert_eq!(pick("EUR", None), Err(CrewPageProblem::OtherCurrency));
    let none = read(&shop("")).unwrap().prices;
    let none = none.look(&limit("IDR", None), None).err();
    assert_eq!(none, Some(CrewPageProblem::NoPrice));
}

/// Two sizes that a shop tells apart, or does not.
#[test]
fn an_offer_without_a_name_of_its_own_is_never_the_price_for_sure() {
    // What is left of the page: the small one, the large one, or both.
    let page = |ids: [&str; 2], small: Option<&str>, large: Option<&str>| {
        let offer = |id: &str, stock: &str, amount: &str| {
            format!(r#"{{{id}"price":"{amount}","priceCurrency":"IDR","availability":"{stock}"}}"#)
        };
        let offers = [(ids[0], small), (ids[1], large)].map(|(id, amount)| match amount {
            Some(amount) => offer(id, "InStock", amount),
            None => offer(id, "OutOfStock", "1"),
        });
        read(&shop(&format!(
            r#"<script type="application/ld+json">{{"@type":"Product","name":"Kopi Gayo",
            "offers":[{}]}}</script>"#,
            offers.join(",")
        )))
        .unwrap()
        .prices
    };
    let limit = PriceLimit {
        under: CrewAmount::of_hundredths(90_000_000).unwrap(),
        ..limit("IDR", None)
    };
    let own = [r#""sku":"KG-250","#, r#""sku":"KG-1000","#];
    for (ids, small, large, is_sure) in [
        (["", ""], Some("60000"), None, false),
        ([own[0], own[0]], Some("60000"), None, false),
        (own, Some("60000"), None, false),
        (["", ""], None, Some("850000"), false),
        (own, None, Some("850000"), true),
    ] {
        let first = page(ids, None, Some("1150000")).look(&limit, None);
        let (_, place) = first.unwrap().price.unwrap();
        let now = page(ids, small, large).look(&limit, Some(&place)).unwrap();
        let led = (now.price.is_some(), now.prices.len());
        let wanted = if is_sure { (true, 0) } else { (false, 1) };
        assert_eq!(led, wanted, "{ids:?} {small:?}");
    }
}
