//! What is asked of a site, and what never is, against a server in the test.

use super::*;
use crate::automation::page::test_site::{Reply, TestSite};

const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 60 * 60 * 1000;

struct Host {
    site: TestSite,
    fetcher: Fetcher,
}

impl Host {
    async fn open() -> Self {
        let site = TestSite::open().await;
        let fetcher = Fetcher::new(site.door()).unwrap();
        Self { site, fetcher }
    }

    async fn ask(
        &self,
        address: &str,
        within: Option<&str>,
        mark: Option<&Mark>,
        now: i64,
    ) -> Result<Got, Refusal> {
        let url = Url::parse(address).unwrap();
        let ask = Ask {
            url: &url,
            within,
            mark,
            is_known: mark.is_some(),
        };
        self.fetcher.fetch(&ask, now).await
    }

    async fn page(&self, address: &str) -> Fetched {
        match self.ask(address, None, None, NOW).await {
            Ok(Got::Page(page)) => page,
            Ok(Got::Same) => panic!("nothing was known"),
            Err(refusal) => panic!("{refusal:?}"),
        }
    }

    async fn refusal(&self, address: &str) -> CrewPageProblem {
        let refused = self.ask(address, None, None, NOW).await.err();
        refused.expect("it has to be refused").problem
    }
}

#[tokio::test]
async fn a_page_is_one_plain_request_after_the_rules_of_its_site() {
    let host = Host::open().await;
    host.site.has(
        "toko.example/kopi?ukuran=1",
        Reply::html("<p>Kopi</p>").with("Set-Cookie", "a=1"),
    );
    for _ in 0..2 {
        let page = host.page("https://toko.example/kopi?ukuran=1#ulasan").await;
        assert_eq!(page.html, "<p>Kopi</p>");
        assert!(page.mark.is_none());
    }
    let asked = host.site.asked();
    let addresses: Vec<&str> = asked.iter().map(|asked| asked.address.as_str()).collect();
    assert_eq!(
        addresses,
        [
            "toko.example/robots.txt",
            "toko.example/kopi?ukuran=1",
            "toko.example/kopi?ukuran=1",
        ]
    );
    for asked in &asked {
        assert!(
            asked.headers.contains("user-agent: troupe/1.0"),
            "{asked:?}"
        );
        for never in ["cookie", "referer", "authorization", "ulasan"] {
            assert!(!asked.headers.contains(never), "{never}: {asked:?}");
        }
    }
}

#[tokio::test]
async fn a_name_that_stands_in_this_computer_or_its_network_is_never_asked() {
    let host = Host::open().await;
    let own_v4 = address::TEST_OWN_V4.to_string();
    let own_v6 = address::TEST_OWN_V6.to_string();
    for at in [
        "10.0.0.5",
        "192.168.1.1",
        "169.254.169.254",
        "::1",
        "fd00::5",
        "2a0f:ff00:1:2::77",
        own_v4.as_str(),
        own_v6.as_str(),
    ] {
        host.site.stands_at("toko.example", &[at]);
        host.site
            .has("toko.example/kopi", Reply::html("<p>Kopi</p>"));
        let refused = host.refusal("https://toko.example/kopi").await;
        assert_eq!(refused, CrewPageProblem::AddressRefused, "{at}");
    }
    assert!(host.site.asked().is_empty());
}

/// As in a hotel that has not let the computer in yet.
#[tokio::test]
async fn a_page_that_was_read_before_and_stands_in_the_network_now_gives_no_answer() {
    let host = Host::open().await;
    let kopi = "https://toko.example/kopi";
    let page = Reply::html("<p>Kopi</p>").with("ETag", "\"v1\"");
    host.site.has("toko.example/kopi", page);
    let mark = host.page(kopi).await.mark.unwrap();
    host.site.stands_at("toko.example", &["10.0.0.5"]);
    // Its rules are known today, and are read again tomorrow.
    for at in [NOW, NOW + 24 * HOUR] {
        let refused = host.ask(kopi, None, Some(&mark), at).await.err();
        assert_eq!(refused, Some(NO_ANSWER));
        let new = host.ask(kopi, None, None, at).await.err();
        assert_eq!(new.unwrap().problem, CrewPageProblem::AddressRefused);
    }
    assert_eq!(host.site.pages_asked().len(), 1);
}

#[tokio::test]
async fn what_a_site_sends_beside_its_page_has_a_limit() {
    let host = Host::open().await;
    let long = "a".repeat(MAX_MARK_BYTES);
    let page = Reply::html("<p>Kopi</p>").with("ETag", &format!("\"{long}\""));
    host.site.has("toko.example/kopi", page);
    assert!(host.page("https://toko.example/kopi").await.mark.is_none());
    let far = format!("https://toko.example/{}", "a/".repeat(1_000));
    host.site.has("toko.example/kopi", Reply::to(&far));
    let refused = host.refusal("https://toko.example/kopi").await;
    assert_eq!(refused, CrewPageProblem::AddressRefused);
}

#[tokio::test]
async fn a_second_lookup_that_answers_something_else_is_checked_again() {
    let host = Host::open().await;
    host.site
        .has("toko.example/kopi", Reply::html("<p>Kopi</p>"));
    // `robots.txt` is asked at the first, the page at the second.
    host.site
        .stands_at("toko.example", &["127.0.0.1", "10.0.0.5"]);
    let refused = host.refusal("https://toko.example/kopi").await;
    assert_eq!(refused, CrewPageProblem::AddressRefused);
    assert_eq!(host.site.asked().len(), 1);
    assert!(host.site.pages_asked().is_empty());
}

#[tokio::test]
async fn each_step_of_a_redirect_is_checked_like_the_first() {
    let host = Host::open().await;
    host.site.stands_at("dalam.example", &["2a0f:ff00:1:2::77"]);
    for to in [
        "http://toko.example/kopi",
        "https://127.0.0.1/admin",
        "https://[::1]/admin",
        "https://192.168.1.1/",
        "https://localhost/",
        "https://toko.example:8443/",
        "https://ana:rahasia@toko.example/",
        "https://toko.example/a?access_token=abc",
        "https://dalam.example/",
        "file:///etc/passwd",
    ] {
        host.site.has("toko.example/kopi", Reply::to(to));
        let refused = host.refusal("https://toko.example/kopi").await;
        assert_eq!(refused, CrewPageProblem::AddressRefused, "{to}");
        host.site.has("lain.example/robots.txt", Reply::to(to));
        let refused = host.refusal("https://lain.example/kopi").await;
        assert_eq!(refused, CrewPageProblem::AddressRefused, "robots {to}");
    }
    let pages = host.site.pages_asked();
    assert!(
        pages.iter().all(|page| page == "toko.example/kopi"),
        "{pages:?}"
    );
}

#[tokio::test]
async fn a_page_that_moved_is_followed_when_it_is_chosen_and_never_to_another_site_later() {
    let host = Host::open().await;
    host.site
        .has("toko.example/k", Reply::to("https://www.toko.example/kopi"));
    host.site
        .has("www.toko.example/kopi", Reply::html("<p>Kopi</p>"));
    let found = host.page("https://toko.example/k").await;
    assert_eq!(found.url.as_str(), "https://www.toko.example/kopi");

    host.site
        .has("toko.example/k", Reply::to("https://iklan.example/"));
    host.site.has("iklan.example/", Reply::html("<p>Iklan</p>"));
    let within = Some("toko.example");
    let moved = host.ask("https://toko.example/k", within, None, NOW).await;
    assert_eq!(moved.err().unwrap().problem, CrewPageProblem::Moved);
    assert!(!host
        .site
        .pages_asked()
        .contains(&"iklan.example/".to_string()));

    host.site.has(
        "toko.example/k",
        Reply::to("https://toko.example/masuk?next=/k"),
    );
    let refused = host.refusal("https://toko.example/k").await;
    assert_eq!(refused, CrewPageProblem::SignInNeeded);

    host.site
        .has("toko.example/k", Reply::to("https://toko.example/k"));
    let refused = host.refusal("https://toko.example/k").await;
    assert_eq!(refused, CrewPageProblem::NoAnswer);
}

#[tokio::test]
async fn a_site_that_says_no_to_programs_is_not_asked_for_the_page() {
    let host = Host::open().await;
    host.site
        .has("toko.example/kopi", Reply::html("<p>Kopi</p>"));
    let no = Reply::text("User-agent: *\nDisallow: /kopi");
    host.site.has("toko.example/robots.txt", no);
    let refused = host.refusal("https://toko.example/kopi").await;
    assert_eq!(refused, CrewPageProblem::Refuses);
    // The rules cannot be read, so nobody knows whether it may.
    host.site.has("lain.example/robots.txt", Reply::status(503));
    let refused = host.refusal("https://lain.example/kopi").await;
    assert_eq!(refused, CrewPageProblem::NoAnswer);
    assert!(host.site.pages_asked().is_empty());

    // Read again after a day.
    host.site.has("toko.example/robots.txt", Reply::status(404));
    let ask = |now| host.ask("https://toko.example/kopi", None, None, now);
    assert!(ask(NOW + 23 * HOUR).await.is_err());
    assert!(ask(NOW + 24 * HOUR).await.is_ok());
}

#[tokio::test]
async fn the_rules_of_many_names_of_a_site_do_not_add_up() {
    let host = Host::open().await;
    let kept = || async {
        let site = host.fetcher.site("toko.example");
        let site = site.lock().await;
        site.robots.len()
    };
    for n in 0..2 * MAX_HOSTS {
        let address = format!("https://t{n}.toko.example/kopi");
        assert_eq!(host.refusal(&address).await, CrewPageProblem::Gone);
        assert!((1..=MAX_HOSTS).contains(&kept().await));
    }
    let next_day = NOW + 24 * HOUR;
    let _ = host
        .ask("https://toko.example/kopi", None, None, next_day)
        .await;
    assert_eq!(kept().await, 1);
}

#[tokio::test]
async fn each_answer_that_is_no_page_has_its_reason() {
    use CrewPageProblem::{Gone, NoAnswer, Refuses, SignInNeeded, Unreadable};
    let host = Host::open().await;
    let large = vec![b'a'; MAX_PAGE_BYTES + 1];
    for (reply, why) in [
        (Reply::status(404), Gone),
        (Reply::status(410), Gone),
        (Reply::status(401), SignInNeeded),
        (Reply::status(403), Refuses),
        (Reply::status(429), Refuses),
        (Reply::status(451), Refuses),
        (Reply::status(500), NoAnswer),
        (Reply::status(503), NoAnswer),
        (
            Reply::html("<p>Are you a person?</p>").with("cf-mitigated", "challenge"),
            Refuses,
        ),
        (
            Reply::status(200).body("application/pdf", "%PDF"),
            Unreadable,
        ),
        (Reply::status(200).body("image/png", "png"), Unreadable),
        (Reply::html(large), Unreadable),
    ] {
        host.site.has("toko.example/kopi", reply);
        let refused = host.refusal("https://toko.example/kopi").await;
        assert_eq!(refused, why);
    }
    let just_fits = vec![b'a'; MAX_PAGE_BYTES];
    host.site.has("toko.example/kopi", Reply::html(just_fits));
    let page = host.page("https://toko.example/kopi").await;
    assert_eq!(page.html.len(), MAX_PAGE_BYTES);
}

#[tokio::test]
async fn a_site_that_says_when_to_come_back_is_left_alone_until_then() {
    let host = Host::open().await;
    let busy = Reply::status(429).with("Retry-After", "7200");
    host.site.has("toko.example/kopi", busy);
    host.site.has("toko.example/teh", Reply::html("<p>Teh</p>"));
    let ask = |address, now| host.ask(address, None, None, now);
    let wait = Refusal {
        problem: CrewPageProblem::NoAnswer,
        not_before: Some(NOW + 2 * HOUR),
    };
    let kopi = "https://toko.example/kopi";
    assert_eq!(ask(kopi, NOW).await.err(), Some(wait));
    // Also for another page of the site, and nothing is sent.
    let teh = "https://toko.example/teh";
    assert_eq!(ask(teh, NOW + HOUR).await.err(), Some(wait));
    assert_eq!(host.site.pages_asked(), ["toko.example/kopi"]);
    assert!(ask(teh, NOW + 2 * HOUR).await.is_ok());

    assert_eq!(
        retry_at("Fri, 15 Jan 2027 10:00:00 GMT", NOW),
        Some(NOW + 2 * HOUR)
    );
    assert_eq!(retry_at("99999999999", NOW), Some(NOW + MAX_WAIT_MS));
    assert_eq!(retry_at("0", NOW), None);
    assert_eq!(retry_at("soon", NOW), None);
}

#[tokio::test]
async fn a_site_that_can_say_that_nothing_changed_is_asked_that() {
    let host = Host::open().await;
    let page = Reply::html("<p>Kopi</p>").with("ETag", "\"v1\"");
    host.site.has("toko.example/kopi", page);
    let mark = host.page("https://toko.example/kopi").await.mark.unwrap();
    let kopi = "https://toko.example/kopi";
    let same = host.ask(kopi, None, Some(&mark), NOW).await;
    assert!(matches!(same, Ok(Got::Same)));

    // A mark can tell one visitor from another, so it goes to no other page.
    host.site
        .has("iklan.example/kopi", Reply::html("<p>Iklan</p>"));
    let other = host.ask("https://iklan.example/kopi", None, Some(&mark), NOW);
    assert!(matches!(other.await, Ok(Got::Page(_))));
    let asked = host.site.asked();
    assert!(!asked.last().unwrap().headers.contains("if-none-match"));

    host.site.has(
        "toko.example/kopi",
        Reply::html("<p>Teh</p>").with("ETag", "\"v2\""),
    );
    let new = host.ask(kopi, None, Some(&mark), NOW).await;
    assert!(matches!(new, Ok(Got::Page(page)) if page.html == "<p>Teh</p>"));
}
