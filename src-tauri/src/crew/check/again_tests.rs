use super::super::{Almost, Heard, Likeness, SlipKind};
use super::*;

fn address(kind: AddressKind, shown: &str) -> Address {
    Address {
        kind,
        key: shown.to_lowercase(),
        shown: shown.to_string(),
    }
}

fn new(kind: AddressKind, shown: &str, about: FindingAbout) -> Strange {
    Strange::New {
        address: address(kind, shown),
        from: Heard::Nowhere,
        about,
    }
}

fn alike(shown: &str) -> Strange {
    Strange::Alike {
        address: address(AddressKind::Mail, shown),
        almost: Almost {
            like: "known.example".into(),
            is_public: false,
            likeness: Likeness::Word,
            may_name: true,
        },
        about: FindingAbout::To,
    }
}

fn ten_times(shown: &str, than: &str, by: By) -> Strange {
    let shown = shown.to_string();
    let than = Figure {
        shown: than.into(),
        by,
    };
    let factor = 10;
    Strange::Amount(Slip {
        shown,
        kind: SlipKind::Times { factor, than },
    })
}

fn shown(strange: &[Strange]) -> String {
    Again::of(strange.iter(), 0).shown()
}

#[test]
fn it_names_each_thing_and_nothing_that_the_host_knows() {
    let strange = [
        alike("orders@roaster-pay.example"),
        ten_times("Rp 2.040.000", "204.000", By::User),
        ten_times("Rp 90.000", "9.000", By::Member),
        Strange::Elsewhere {
            address: address(AddressKind::Mail, "agus@kopi.example"),
            named: address(AddressKind::Mail, "known@known.example"),
            by_message: false,
        },
        Strange::Link {
            says: "known.example/pay".into(),
            goes_to: address(AddressKind::Site, "pay.example"),
        },
        new(AddressKind::Site, "shop.example", FindingAbout::Words),
        new(AddressKind::Phone, "0813 2222 3333", FindingAbout::To),
        Strange::Account {
            address: address(AddressKind::Account, "8877 001 223"),
            from: Heard::CannotTell,
            about: FindingAbout::To,
        },
    ];
    let again = Again::of(strange.iter(), 0);
    let things = "the address orders@roaster-pay.example, the amount Rp 2.040.000 (the user \
                  wrote 204.000), the amount Rp 90.000, the address agus@kopi.example, the link \
                  to pay.example, the link to shop.example, the phone number 0813 2222 3333 and \
                  the account number 8877 001 223";
    // The bubble is the user's own.
    let theirs = things.replace("the user wrote", "I wrote");
    assert_eq!(again.shown(), format!("Check this first: {theirs}."));
    let prompt = again.prompt();
    assert!(prompt.starts_with(&format!(
        "The user has not allowed this yet. Check this first: {things}. Look where"
    )));
    assert!(prompt.ends_with("Do not send it in another way."));
    for told in [
        "known.example",
        "9.000 ",
        "Troupe",
        "looks like",
        "check_first",
    ] {
        assert!(!prompt.contains(told), "{told}");
    }
}

#[test]
fn an_amount_that_a_button_said_is_not_told_as_the_users() {
    let one = ten_times("Rp 2.040.000", "204.000", By::Message);
    let again = Again::of([one].iter(), 0);
    let thing = "the amount Rp 2.040.000 (my message said 204.000)";
    assert_eq!(again.shown(), format!("Check this first: {thing}."));
    let theirs = thing.replace("my message", "the user's message");
    assert!(again.prompt().contains(&theirs));

    // The same amount is one thing, also when something else is wrong with it.
    let read = ten_times("Rp 2.040.000", "9.000", By::Member);
    let one = ten_times("Rp 2.040.000", "204.000", By::Message);
    let both = Again::of([read, one].iter(), 0);
    assert_eq!((both.shown(), both.count()), (again.shown(), 1));
}

#[test]
fn the_file_and_the_log_have_only_the_kinds() {
    let strange = [
        alike("orders@roaster-pay.example"),
        alike("sales@roaster-pay.example"),
        new(AddressKind::Site, "shop.example", FindingAbout::Words),
        ten_times("Rp 2.040.000", "204.000", By::User),
    ];
    let again = Again::of(strange.iter(), 0);
    let saved = serde_json::to_string(&again).unwrap();
    assert_eq!(saved, r#"{"kinds":"the address, the link and the amount"}"#);
    assert!(!format!("{again:?}").contains("roaster"));
    let read: Again = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        read.shown(),
        "Check this first: the address, the link and the amount."
    );
    assert!(read.ids().is_empty());
}

#[test]
fn what_may_be_a_secret_is_not_named_and_many_are_counted() {
    let secret = "https://user:hunter2@shop.example";
    let one = new(AddressKind::Site, secret, FindingAbout::Words);
    assert_eq!(shown(&[one]), "Check this first: the link.");

    let mail = |n: usize| {
        new(
            AddressKind::Mail,
            &format!("a{n}@x.example"),
            FindingAbout::To,
        )
    };
    let many: Vec<Strange> = (0..12).map(mail).collect();
    assert!(shown(&many).ends_with("the address a7@x.example and 4 more."));
    // The same address who gets it and in the words is one thing.
    assert_eq!(
        shown(&[mail(1), mail(1)]),
        "Check this first: the address a1@x.example."
    );
}
