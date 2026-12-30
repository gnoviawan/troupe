use super::*;

#[test]
fn a_public_page_is_taken_as_it_was_pasted() {
    for text in [
        "https://www.toko.example/kopi-arabika-gayo-premium-1kg-i.284756102.7483920156",
        " https://shop.example/dp/B0C7XK9Q2M?ref=list&page=2#reviews ",
        "https://kampus.example/jadwal/ujian-2026?prodi=informatika",
        "https://toko.example:443/kopi",
    ] {
        let read = read(text).map(|url| url.to_string());
        assert!(read.is_ok(), "{text}");
    }
}

#[test]
fn a_link_from_a_search_or_an_advert_is_the_page_without_what_was_added() {
    let added = "srsltid=AfmBOoq7Rk2Vx9LwZt4Nc8Pd1Hs6Yb3";
    for (text, page) in [
        (
            format!("https://toko.example/kopi?{added}"),
            "https://toko.example/kopi",
        ),
        (
            format!("https://toko.example/kopi?ukuran=1%20kg&{added}&warna=a+b#ulasan"),
            "https://toko.example/kopi?ukuran=1%20kg&warna=a+b#ulasan",
        ),
        (
            "https://toko.example/kopi?gclid=EAIaIQobChMI9vK2mQ7xR4tZ&fbclid=IwAR0fK2mQ7xR4tZ8wB1"
                .into(),
            "https://toko.example/kopi",
        ),
    ] {
        let read = read(&text).map(|url| url.to_string());
        assert_eq!(read, Ok(page.to_string()), "{text}");
    }
    let other = format!("https://toko.example/kopi?{added}&access_token=abc");
    assert_eq!(read(&other), Err(CrewPageProblem::AddressRefused));
}

#[test]
fn an_address_that_says_more_than_where_a_page_is_is_refused() {
    let long = format!("https://toko.example/{}", "a".repeat(MAX_ADDRESS_BYTES));
    for text in [
        "http://toko.example/kopi",
        "ftp://toko.example/kopi",
        "file:///etc/passwd",
        "toko.example/kopi",
        "https://toko.example:8443/kopi",
        "https://ana@toko.example/kopi",
        "https://ana:rahasia@toko.example/kopi",
        "https://toko.example/kopi?access_token=abc",
        "https://toko.example/kopi?api_key=1234",
        "https://toko.example/kopi?password=rahasia",
        "https://toko.example/undangan/sk-live-9fK2mQ7xR4tZ8wB1nL6v",
        &long,
        "",
    ] {
        let refused = read(text).err();
        assert_eq!(refused, Some(CrewPageProblem::AddressRefused), "{text}");
    }
}

#[test]
fn this_computer_and_a_private_network_are_refused_however_they_are_written() {
    for host in [
        "localhost",
        "printer",
        "nas.local",
        "server.internal",
        "router.home.arpa",
        "127.0.0.1",
        "0.0.0.0",
        "2130706433",
        "0x7f.1",
        "10.0.0.8",
        "172.16.4.1",
        "192.168.1.1",
        "100.64.0.7",
        "169.254.169.254",
        "[::1]",
        "[::]",
        "[fe80::1]",
        "[fd00::12]",
        "[::ffff:192.168.1.1]",
        "[64:ff9b::7f00:1]",
        "[2002:a00:1::1]",
    ] {
        let refused = read(&format!("https://{host}/")).err();
        assert_eq!(refused, Some(CrewPageProblem::AddressRefused), "{host}");
    }
}

/// `source_for` of a computer with these two addresses.
fn has(v4: &str, v6: &str) -> impl Fn(IpAddr) -> Option<IpAddr> {
    let (v4, v6): (IpAddr, IpAddr) = (v4.parse().unwrap(), v6.parse().unwrap());
    move |ip| Some(if ip.is_ipv4() { v4 } else { v6 })
}

#[test]
fn a_public_address_of_this_computer_or_its_ipv6_network_is_refused() {
    let own = has("203.0.114.4", "2a0f:ff00:1:2::1");
    for (ip, open) in [
        ("203.0.114.4", false),
        ("::ffff:203.0.114.4", false),
        ("203.0.114.5", true),
        ("2a0f:ff00:1:2::1", false),
        ("2a0f:ff00:1:2:dead:beef:0:9", false),
        ("2a0f:ff00:1:3::1", true),
    ] {
        let ip: IpAddr = ip.parse().unwrap();
        assert_eq!(is_open_beside(ip, &own), open, "{ip}");
    }
    // Behind a router its own address is another one, and it has no IPv6.
    let behind = |ip: IpAddr| ip.is_ipv4().then(|| IpAddr::from([192, 168, 1, 20]));
    assert!(is_open_beside(IpAddr::from([203, 0, 114, 4]), behind));
    assert!(is_open_beside("2a0f:ff00:1:2::1".parse().unwrap(), behind));
}

/// The way it finds that out: to reach itself, a computer sends from the very
/// address that is asked for.
#[test]
fn a_computer_sends_from_the_address_it_asks_for_when_that_is_its_own() {
    let own = IpAddr::from([127, 0, 0, 1]);
    assert_eq!(source_for(own), Some(own));
    assert!(is_own(own, source_for));
}

#[test]
fn a_site_is_known_whatever_stands_in_front_of_its_name() {
    let at = |text: &str| Url::parse(text).unwrap();
    assert_eq!(site_of(&at("https://m.toko.example/a")), "toko.example");
    assert_eq!(site_of(&at("https://toko.example/b")), "toko.example");
    assert_eq!(
        shown_host(&at("https://www.toko.example/b")),
        "toko.example"
    );
    for (text, asks) in [
        ("https://toko.example/masuk?next=/kopi", true),
        ("https://accounts.toko.example/a", true),
        ("https://toko.example/user/Login.php", true),
        ("https://toko.example/kopi-masuk-angin", false),
    ] {
        assert_eq!(is_sign_in(&at(text)), asks, "{text}");
    }
}
