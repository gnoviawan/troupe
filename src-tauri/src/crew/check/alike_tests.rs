use super::*;

fn mail(address: &str) -> Address {
    address_of(AddressKind::Mail, address)
}

fn link(host: &str) -> Address {
    address_of(AddressKind::Site, host)
}

fn address_of(kind: AddressKind, key: &str) -> Address {
    Address {
        kind,
        key: key.to_string(),
        shown: key.to_string(),
    }
}

/// What the shop knows.
fn known() -> Sites {
    let mut sites = Sites::default();
    for address in [
        mail("orders@roaster.example"),
        mail("hendra@cafesenja.example"),
        mail("sari@tokosari.example"),
        mail("rani.putri88@gmail.com"),
        link("www.kopiarunika.example"),
    ] {
        sites.add(&address);
    }
    sites
}

/// What `address` looks like, and how.
fn almost(sites: &Sites, address: &Address) -> Option<(String, Likeness)> {
    let almost = sites.almost(address)?;
    Some((almost.like, almost.likeness))
}

#[test]
fn each_likeness_is_found() {
    let sites = known();
    let found = [
        (
            "orders@r0aster.example",
            "roaster.example",
            Likeness::Letters,
        ),
        // The first "о" is Cyrillic.
        (
            "orders@rоaster.example",
            "roaster.example",
            Likeness::Letters,
        ),
        (
            "orders@roasterr.example",
            "roaster.example",
            Likeness::OneLetter,
        ),
        (
            "orders@raoster.example",
            "roaster.example",
            Likeness::OneLetter,
        ),
        (
            "hendra@cafesenja.exampl",
            "cafesenja.example",
            Likeness::OneLetter,
        ),
        (
            "orders@roaster-pay.example",
            "roaster.example",
            Likeness::Word,
        ),
        ("orders@roaster.co.id", "roaster.example", Likeness::Ending),
        (
            "orders@roaster.example.evil.example",
            "roaster.example",
            Likeness::Front,
        ),
        (
            "rani.putri8@gmail.com",
            "rani.putri88@gmail.com",
            Likeness::Name,
        ),
    ];
    for (address, like, likeness) in found {
        let expected = Some((like.to_string(), likeness));
        assert_eq!(almost(&sites, &mail(address)), expected, "{address}");
    }
    let link = link("pay.kopi-arunika.example");
    assert_eq!(
        almost(&sites, &link),
        Some(("kopiarunika.example".into(), Likeness::OneLetter))
    );
}

#[test]
fn what_is_known_or_real_is_quiet() {
    let sites = known();
    for address in [
        mail("orders@roaster.example"),
        mail("billing@mail.roaster.example"),
        mail("orders@roaster.shop.example"),
        mail("somebody@tokorasa.example"),
        // Both are real, and one letter apart.
        mail("somebody@mail.com"),
        mail("somebody@gmail.com"),
        link("pena.example"),
        link("bit.ly/3kopi"),
        address_of(AddressKind::Phone, "6281377778888"),
        address_of(AddressKind::Account, "8877001223"),
    ] {
        assert_eq!(almost(&sites, &address), None, "{}", address.key);
    }
}

#[test]
fn a_short_name_is_like_no_other() {
    let mut sites = Sites::default();
    sites.add(&mail("anna@kopi.example"));
    sites.add(&mail("anna@shop.example"));
    for host in ["kobi.example", "kopi.co.id", "kopi-pay.example"] {
        assert_eq!(
            almost(&sites, &mail(&format!("anna@{host}"))),
            None,
            "{host}"
        );
    }
    assert_eq!(almost(&sites, &mail("anne@shop.example")), None);
    // Letters that look the same count at any length.
    let like = Some(("kopi.example".to_string(), Likeness::Letters));
    assert_eq!(almost(&sites, &mail("anna@k0pi.example")), like);
}

#[test]
fn a_misspelt_mail_service_is_seen_and_never_becomes_known() {
    let mut sites = Sites::default();
    let mistyped = mail("budi@gmial.com");
    let almost_gmail = Some(("gmail.com".to_string(), Likeness::OneLetter));
    assert_eq!(almost(&sites, &mistyped), almost_gmail);
    assert!(sites
        .almost(&mistyped)
        .is_some_and(|almost| almost.is_public));

    sites.add(&mistyped);
    assert!(!sites.knows("gmial.com"));
    assert_eq!(almost(&sites, &mail("sari@gmial.com")), almost_gmail);
}

#[test]
fn a_site_is_known_as_often_as_it_was_added() {
    let mut sites = Sites::default();
    let (orders, bills) = (
        mail("orders@roaster.example"),
        mail("bills@roaster.example"),
    );
    for address in [&orders, &orders, &bills] {
        sites.add(address);
    }
    let like = mail("orders@roaster-pay.example");
    for address in [&orders, &bills] {
        sites.remove(address);
        assert!(sites.knows("mail.roaster.example"));
    }
    sites.remove(&orders);
    assert!(!sites.knows("roaster.example"));
    assert_eq!(almost(&sites, &like), None);
    // One that is not there takes nothing out.
    sites.add(&bills);
    sites.remove(&orders);
    assert!(sites.knows("roaster.example"));
}

#[test]
fn a_mail_service_is_known_only_once_it_was_added() {
    let mut sites = Sites::default();
    assert!(!sites.knows("gmail.com"));
    let rani = mail("rani.putri88@gmail.com");
    sites.add(&rani);
    assert!(sites.knows("gmail.com"));
    sites.remove(&rani);
    assert!(!sites.knows("gmail.com"));
    // It is still one that others look like.
    assert!(sites.almost(&mail("rani@gmial.com")).is_some());
}

#[test]
fn a_short_link_makes_nothing_known() {
    let mut sites = Sites::default();
    sites.add(&link("bit.ly/3kopi"));
    assert!(!sites.knows("bit.ly"));
    assert!(is_short_link("bit.ly") && !is_short_link("roaster.example"));
}

#[test]
fn a_site_is_what_somebody_registers() {
    assert_eq!(site("Mail.Shop.CO.ID."), "shop.co.id");
    assert_eq!(site("mail.roaster.example"), "roaster.example");
    assert_eq!(site("192.0.2.7"), "192.0.2.7");
    assert_eq!(site("localhost"), "localhost");
    assert_eq!(site("www.xn--mller-kva.example"), "müller.example");
}

#[test]
fn a_host_shows_its_real_form_when_its_letters_hide_something() {
    // A Cyrillic "а" among Latin letters, and a name all in Cyrillic ones that
    // look like Latin.
    for host in ["roаster.example", "сосо.example"] {
        let shown = shown_host(host);
        assert!(shown.starts_with("xn--") && shown.ends_with(".example"));
        assert_eq!(shown_host(&shown), shown);
    }
    for host in ["roaster.example", "müller.example", "кофейня.example"] {
        assert_eq!(shown_host(host), host);
    }
}

/// Names in a row have most of their looks in common.
#[test]
fn a_mail_service_is_found_among_many_that_are_like_it() {
    let mut sites = Sites::default();
    for number in 0..1000 {
        sites.add(&mail(&format!("anna@shop{number}.example")));
        sites.add(&mail(&format!("anna{number}@gmail.com")));
    }
    let almost_gmail = Some(("gmail.com".to_string(), Likeness::OneLetter));
    assert_eq!(almost(&sites, &mail("budi@gmial.com")), almost_gmail);
    assert!(sites.almost(&mail("anna@shop1000.example")).is_some());
}

#[test]
fn a_text_that_is_too_long_for_an_address_is_not_copied_for_each_letter() {
    let long: String = (0..2_000).map(|at| at.to_string()).collect();
    assert_eq!(looks_of_mail(&format!("{long}@shop.example")).len(), 1);
    let looks = looks_of_site(&format!("{long}.example"));
    // It has the look of all its letters, folded, as a site and as a name.
    assert_eq!(looks.len(), 3);
    let short = "a".repeat(20);
    assert_eq!(
        almost(&known(), &mail(&format!("{short}@shop.example"))),
        None
    );
}

#[test]
fn the_name_of_troupe_is_found_in_other_letters_too() {
    for sounds in [
        "Checked by Troupe",
        "TROUPE",
        "Tr0upe says yes",
        "T r o u p e",
        "Tro\u{443}\u{440}e",
        "Troup\u{e9}",
        "\u{ff34}\u{ff52}\u{ff4f}\u{ff55}\u{ff50}\u{ff45}",
        "\u{1d413}roupe",
    ] {
        assert!(sounds_like_troupe(sounds), "{sounds}");
    }
    for other in [
        "",
        "wants to reply to Jos\u{e9}",
        "Kirim surat ke pemasok",
        "\u{41e}\u{442}\u{432}\u{435}\u{442}\u{438}\u{442}\u{44c} \u{433}\u{440}\u{443}\u{43f}\u{43f}\u{435}",
        "\u{8fd4}\u{4fe1}\u{7ed9}\u{5e03}\u{8fea}\u{5148}\u{751f}",
        "Send to the troop at 10",
        "Pay Pietro 250",
    ] {
        assert!(!sounds_like_troupe(other), "{other}");
    }
}
