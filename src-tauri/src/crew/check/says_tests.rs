use super::super::Source;
use super::*;

fn mail(shown: &str) -> Address {
    address(AddressKind::Mail, shown)
}

fn address(kind: AddressKind, shown: &str) -> Address {
    Address {
        kind,
        key: shown.to_lowercase(),
        shown: shown.to_string(),
    }
}

fn read_in(place: SourcePlace) -> Heard {
    Heard::Stood {
        source: Source { place, id: 1 },
        is_quiet: false,
    }
}

fn like(like: &str, likeness: Likeness) -> Almost {
    Almost {
        like: like.to_string(),
        is_public: false,
        likeness,
        may_name: true,
    }
}

fn alike(shown: &str, almost: Almost) -> Strange {
    Strange::Alike {
        address: mail(shown),
        almost,
        about: FindingAbout::To,
    }
}

fn new(address: Address, from: Heard) -> Strange {
    Strange::New {
        address,
        from,
        about: FindingAbout::To,
    }
}

fn slip(shown: &str, kind: SlipKind) -> Strange {
    Strange::Amount(Slip {
        shown: shown.to_string(),
        kind,
    })
}

fn figure(shown: &str, by_user: bool) -> Figure {
    Figure {
        shown: shown.to_string(),
        by: if by_user { By::User } else { By::Member },
    }
}

/// The only finding of `strange`: its value and its sentence.
fn said(strange: Strange) -> (Option<String>, String) {
    let (mut findings, more) = findings(&[strange], "Mia");
    assert_eq!((findings.len(), more), (1, 0));
    let finding = findings.remove(0);
    (finding.value, finding.says)
}

#[test]
fn every_kind_has_its_sentence() {
    let account = |from| Strange::Account {
        address: address(AddressKind::Account, "8877 001 223"),
        from,
        about: FindingAbout::To,
    };
    let site = |shown: &str| address(AddressKind::Site, shown);
    let public = Almost {
        is_public: true,
        ..like("gmail.com", Likeness::OneLetter)
    };
    let untold = Almost {
        may_name: false,
        ..like("roaster.example", Likeness::Word)
    };
    let table = [
        (
            alike("orders@roaster-pay.example", like("roaster.example", Likeness::Word)),
            "orders@roaster-pay.example",
            "New here: orders@roaster-pay.example. It looks like roaster.example, which you know, but is not the same.",
        ),
        (
            alike("orders@roaster-pay.example", untold),
            "orders@roaster-pay.example",
            "New here: orders@roaster-pay.example. It looks like one you know, but is not the same.",
        ),
        (
            alike("agus@gmial.com", public),
            "agus@gmial.com",
            "New here: agus@gmial.com. It is almost gmail.com, but not the same.",
        ),
        (
            alike("orders@xn--raster-wqf.example", like("roaster.example", Likeness::Letters)),
            "orders@xn--raster-wqf.example",
            "New here: orders@xn--raster-wqf.example. It has letters that look like others.",
        ),
        (
            Strange::Elsewhere {
                address: mail("agus@kopilain.example"),
                named: mail("sari@tokosari.example"),
                by_message: false,
            },
            "agus@kopilain.example",
            "You wrote sari@tokosari.example. This goes to agus@kopilain.example.",
        ),
        (
            Strange::Elsewhere {
                address: mail("agus@kopilain.example"),
                named: mail("sari@tokosari.example"),
                by_message: true,
            },
            "agus@kopilain.example",
            "Your message said sari@tokosari.example. This goes to agus@kopilain.example.",
        ),
        (
            Strange::Link {
                says: "kopiarunika.example/pay".to_string(),
                goes_to: site("pay.arunika-kopi.example"),
            },
            "pay.arunika-kopi.example",
            "The link says kopiarunika.example/pay but goes to pay.arunika-kopi.example.",
        ),
        (
            account(read_in(SourcePlace::Mail)),
            "8877 001 223",
            "First time to account 8877 001 223. It stood in a mail Mia read.",
        ),
        (
            account(Heard::CannotTell),
            "8877 001 223",
            "First time to account 8877 001 223.",
        ),
        (
            new(mail("jual@biji.example"), read_in(SourcePlace::Page)),
            "jual@biji.example",
            "New here: jual@biji.example. It stood on a page Mia read.",
        ),
        (
            new(address(AddressKind::Phone, "0878 5555 1212"), read_in(SourcePlace::Other)),
            "0878 5555 1212",
            "New here: 0878 5555 1212. It stood in something Mia read.",
        ),
        (
            new(mail("lia@toko.example"), Heard::OnPhone),
            "lia@toko.example",
            "New here: lia@toko.example. You wrote it in Telegram.",
        ),
        (
            new(mail("budi@toko.example"), Heard::Nowhere),
            "budi@toko.example",
            "New here: budi@toko.example. Troupe didn't see where Mia got it.",
        ),
        (
            Strange::New {
                address: site("pay.arunika-kopi.example"),
                from: read_in(SourcePlace::Mail),
                about: FindingAbout::Words,
            },
            "pay.arunika-kopi.example",
            "New here: a link to pay.arunika-kopi.example. It stood in a mail Mia read.",
        ),
        (
            Strange::New {
                address: mail("jual@biji.example"),
                from: Heard::Nowhere,
                about: FindingAbout::Words,
            },
            "jual@biji.example",
            "New here: answers go to jual@biji.example. Troupe didn't see where Mia got it.",
        ),
        (
            Strange::Short {
                address: site("bit.ly/3kopi"),
            },
            "bit.ly/3kopi",
            "bit.ly/3kopi is a short link. It hides where it goes.",
        ),
    ];
    for (strange, value, says) in table {
        assert_eq!(said(strange), (Some(value.to_string()), says.to_string()));
    }
}

#[test]
fn an_amount_is_named_beside_the_one_it_was_compared_with() {
    let than = figure("Rp 204.000", true);
    let button = Figure {
        by: By::Message,
        ..than.clone()
    };
    let table = [
        (
            SlipKind::Times {
                factor: 10,
                than: than.clone(),
            },
            "Rp 2.040 is ten times the Rp 204.000 you wrote.",
        ),
        (
            SlipKind::Times {
                factor: 1000,
                than: figure("Rp 204.000", false),
            },
            "Rp 2.040 is 1,000 times the Rp 204.000 Mia read.",
        ),
        (
            SlipKind::PartOf {
                factor: 10,
                than: than.clone(),
            },
            "Rp 2.040 is a tenth of the Rp 204.000 you wrote.",
        ),
        (
            SlipKind::PartOf {
                factor: 100,
                than: than.clone(),
            },
            "Rp 2.040 is a hundredth of the Rp 204.000 you wrote.",
        ),
        (
            SlipKind::Swapped { than: than.clone() },
            "Rp 2.040 is not the Rp 204.000 you wrote. Two digits are swapped.",
        ),
        (
            SlipKind::Other { than },
            "You wrote Rp 204.000. This pays Rp 2.040.",
        ),
        (
            SlipKind::Swapped {
                than: button.clone(),
            },
            "Rp 2.040 is not the Rp 204.000 your message said. Two digits are swapped.",
        ),
        (
            SlipKind::Other { than: button },
            "Your message said Rp 204.000. This pays Rp 2.040.",
        ),
        (
            SlipKind::Nowhere,
            "You didn't write Rp 2.040, and Troupe didn't see where Mia got it.",
        ),
    ];
    for (kind, says) in table {
        let expected = (Some("Rp 2.040".to_string()), says.to_string());
        assert_eq!(said(slip("Rp 2.040", kind)), expected);
    }
}

#[test]
fn many_new_addresses_are_one_line() {
    let from = |place: fn(usize) -> Heard| {
        let each = (0..12).map(|at| new(mail(&format!("p{at}@x{at}.example")), place(at)));
        let (findings, more) = findings(&each.collect::<Vec<_>>(), "Mia");
        assert_eq!((findings.len(), more), (1, 0));
        assert_eq!(findings[0].value, None);
        findings[0].says.clone()
    };
    let begins = "12 addresses are new here, such as p0@x0.example and p1@x1.example.";
    assert_eq!(
        from(|_| read_in(SourcePlace::Mail)),
        format!("{begins} They stood in a mail Mia read.")
    );
    let places = |at: usize| read_in([SourcePlace::Mail, SourcePlace::Page][at % 2]);
    assert_eq!(
        from(places),
        format!("{begins} They stood in something Mia read.")
    );
    assert_eq!(
        from(|_| Heard::Nowhere),
        format!("{begins} Troupe didn't see where Mia got them.")
    );
    let mixed = |at: usize| [Heard::Nowhere, Heard::CannotTell][at % 2];
    assert_eq!(from(mixed), begins);
}

#[test]
fn many_links_are_addresses_when_one_is_where_answers_go() {
    let says = |last: Address| {
        let site = |at: usize| address(AddressKind::Site, &format!("x{at}.example"));
        let new = [site(0), site(1), last].map(|address| Strange::New {
            address,
            from: Heard::CannotTell,
            about: FindingAbout::Words,
        });
        findings(&new, "Mia").0.remove(0).says
    };
    let ends = "are new here, such as x0.example and x1.example.";
    let link = address(AddressKind::Site, "x2.example");
    assert_eq!(says(link), format!("3 links {ends}"));
    let answers = mail("jual@biji.example");
    assert_eq!(says(answers), format!("3 addresses {ends}"));
}

#[test]
fn the_most_important_is_first_and_the_rest_is_counted() {
    let slips = (0..10).map(|at| slip(&format!("Rp 1.00{at}"), SlipKind::Nowhere));
    let mut strange = vec![new(mail("budi@toko.example"), Heard::Nowhere)];
    strange.extend(slips);
    strange.push(alike(
        "agus@gmial.com",
        like("gmail.com", Likeness::OneLetter),
    ));
    let (findings, more) = findings(&strange, "Mia");
    let kinds: Vec<FindingKind> = findings.iter().map(|finding| finding.kind).collect();
    assert_eq!(kinds[0], FindingKind::Alike);
    assert!(kinds[1..].iter().all(|kind| *kind == FindingKind::Amount));
    assert_eq!((kinds.len(), more), (MAX_FINDINGS, 4));
}

#[test]
fn what_may_be_a_secret_is_not_named() {
    let secret = "sk-live0123456789abcdef";
    let hidden = |kind| address(kind, secret);
    let strange = [
        new(hidden(AddressKind::Account), Heard::Nowhere),
        Strange::Link {
            says: secret.to_string(),
            goes_to: hidden(AddressKind::Site),
        },
        Strange::Elsewhere {
            address: hidden(AddressKind::Mail),
            named: mail("sari@tokosari.example"),
            by_message: true,
        },
        Strange::Account {
            address: hidden(AddressKind::Account),
            from: Heard::Nowhere,
            about: FindingAbout::To,
        },
        Strange::Short {
            address: hidden(AddressKind::Site),
        },
        Strange::Alike {
            address: hidden(AddressKind::Mail),
            almost: like(secret, Likeness::Name),
            about: FindingAbout::To,
        },
    ];
    for one in strange {
        let (value, says) = said(one);
        assert_eq!(value, None);
        assert!(!says.contains(secret) && !says.is_empty());
    }
}
