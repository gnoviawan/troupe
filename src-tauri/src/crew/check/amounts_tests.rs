use serde_json::json;

use super::*;

/// What `text` holds: the largest and the smallest reading of each number that
/// is money.
fn money(text: &str) -> Vec<(f64, f64)> {
    let amounts = read(text).into_iter().filter(|amount| amount.is_money);
    let range = |amount: Amount| {
        let least = amount.readings.iter().min().copied().unwrap_or_default();
        (largest(&amount) as f64 / 100.0, least as f64 / 100.0)
    };
    amounts.map(range).collect()
}

fn parts(amounts: &str) -> Parts {
    Parts {
        amounts: read(amounts),
        ..Parts::default()
    }
}

fn payment(amounts: &str) -> Parts {
    Parts {
        pays: true,
        ..parts(amounts)
    }
}

fn wrote(text: &str) -> Figures {
    Figures {
        wrote: read(text),
        heard_all: true,
        ..Figures::default()
    }
}

fn gave(text: &str) -> Figures {
    Figures {
        read: read(text),
        heard_all: true,
        ..Figures::default()
    }
}

fn than(shown: &str, by_user: bool) -> Figure {
    Figure {
        shown: shown.to_string(),
        by: if by_user { By::User } else { By::Member },
    }
}

fn kinds(parts: &Parts, figures: &Figures) -> Vec<SlipKind> {
    let slips = slips(parts, figures).into_iter();
    slips.map(|slip| slip.kind).collect()
}

#[test]
fn money_is_read_in_every_form_and_way() {
    let same = |whole: f64| (whole, whole);
    let forms = [
        ("Rp 3,5 jt", same(3_500_000.0)),
        ("3,5 juta", same(3_500_000.0)),
        ("IDR 3500000", same(3_500_000.0)),
        ("Rp3.500.000,00", same(3_500_000.0)),
        ("175rb", same(175_000.0)),
        ("1,5 miliar", same(1_500_000_000.0)),
        ("US$ 1,234.50", same(1_234.5)),
        ("20 €", same(20.0)),
        ("₹1,50,000", same(150_000.0)),
        ("€3k", same(3_000.0)),
        ("$3,500", (3_500.0, 3.5)),
        ("Rp. 150.000,-", (150_000.0, 150.0)),
        ("3.500 rupiah", (3_500.0, 3.5)),
        ("Rp1.5M", (1_500_000_000.0, 1_500_000.0)),
    ];
    for (form, readings) in forms {
        assert_eq!(money(form), [readings], "{form}");
    }
    // A sign that nobody sees does not cut a number in two.
    assert_eq!(money("Rp 150\u{200b}.000"), money("Rp 150.000"));
}

#[test]
fn a_number_is_shown_with_what_makes_it_money() {
    let text = "Please pay Rp 3,5 jt, or 20 € for 14 bags.";
    let shown: Vec<String> = read(text).into_iter().map(|amount| amount.shown).collect();
    assert_eq!(shown, ["Rp 3,5 jt", "20 €", "14"]);
}

/// What stands between two numbers may be the currency of either. The check before
/// sending counts both, so it misses none; on a page only what is a price counts.
#[test]
fn no_amount_beside_another_number_is_missed() {
    let table: [(&str, &[&str], &[&str]); 30] = [
        // Each with its own.
        (
            "Rp 5.000 Rp 3.000",
            &["Rp 5.000", "Rp 3.000"],
            &["Rp 5.000", "Rp 3.000"],
        ),
        (
            "Rp1.150.000 Rp. 850.000",
            &["Rp1.150.000", "Rp. 850.000"],
            &["Rp1.150.000", "Rp. 850.000"],
        ),
        (
            "Rp 9.000 Rp 8.000 Rp 7.000",
            &["Rp 9.000", "Rp 8.000", "Rp 7.000"],
            &["Rp 9.000", "Rp 8.000", "Rp 7.000"],
        ),
        (
            "IDR 5 jt IDR 3 jt",
            &["IDR 5 jt", "IDR 3 jt"],
            &["IDR 5 jt", "IDR 3 jt"],
        ),
        ("$ 20 $ 15", &["$ 20", "$ 15"], &["$ 20", "$ 15"]),
        ("$20 $15", &["$20", "$15"], &["$20", "$15"]),
        (
            "€ 12,99 € 9,99",
            &["€ 12,99", "€ 9,99"],
            &["€ 12,99", "€ 9,99"],
        ),
        (
            "12,99 € 9,99 €",
            &["12,99 €", "9,99 €"],
            &["12,99 €", "9,99 €"],
        ),
        ("12,99€ 9,99€", &["12,99€", "9,99€"], &["12,99€", "9,99€"]),
        (
            "20 USD 15 USD",
            &["20 USD", "15 USD"],
            &["20 USD", "15 USD"],
        ),
        (
            "Rp 1.600.000 USD 100",
            &["Rp 1.600.000", "USD 100"],
            &["Rp 1.600.000", "USD 100"],
        ),
        ("€ 90 $ 100", &["€ 90", "$ 100"], &["€ 90", "$ 100"]),
        ("US$ 5 S$ 7", &["US$ 5", "S$ 7"], &["US$ 5", "S$ 7"]),
        // Another number in front.
        (
            "Order 4512 Rp 1.500.000",
            &["4512 Rp", "Rp 1.500.000"],
            &["Rp 1.500.000"],
        ),
        (
            "Transfer 12 Des 2026 Rp 5.000.000",
            &["2026 Rp", "Rp 5.000.000"],
            &["Rp 5.000.000"],
        ),
        (
            "Kopi Gayo 2 Rp 150.000",
            &["2 Rp", "Rp 150.000"],
            &["Rp 150.000"],
        ),
        (
            "Qty 2 IDR 75,000",
            &["2 IDR", "IDR 75,000"],
            &["IDR 75,000"],
        ),
        (
            "Terjual 12 Rp 1.150.000",
            &["12 Rp", "Rp 1.150.000"],
            &["Rp 1.150.000"],
        ),
        ("Stok 2 Rp 95000", &["2 Rp", "Rp 95000"], &["Rp 95000"]),
        (
            "Terjual 12 Rp 9.000 Rp 8.000",
            &["12 Rp", "Rp 9.000", "Rp 8.000"],
            &["Rp 9.000", "Rp 8.000"],
        ),
        ("Stok 2 $5", &["$5"], &["$5"]),
        ("Stok 2 Rp5.000", &["Rp5.000"], &["Rp5.000"]),
        // And behind.
        (
            "1.500.000 Rp 12 pcs",
            &["1.500.000 Rp", "Rp 12"],
            &["1.500.000 Rp"],
        ),
        ("9,99 € 3 Stück", &["9,99 €", "€ 3"], &["9,99 €"]),
        ("12€ 3 Stück", &["12€", "€ 3"], &["12€"]),
        ("$20 AUD 3 bags", &["$20 AUD", "AUD 3"], &["$20 AUD"]),
        ("3,5 jt untuk 12 orang", &["3,5 jt"], &["3,5 jt"]),
        // Nothing tells whose it is.
        ("5 € 3", &["5 €", "€ 3"], &["5 €", "€ 3"]),
        (
            "45.000 Rp 95.000",
            &["45.000 Rp", "Rp 95.000"],
            &["45.000 Rp", "Rp 95.000"],
        ),
        ("14 bags on 12 January", &[], &[]),
    ];
    for (text, checked, on_a_page) in table {
        let amounts = read(text).into_iter().filter(|amount| amount.is_money);
        let shown: Vec<String> = amounts.map(|amount| amount.shown).collect();
        assert_eq!(shown, checked, "{text}");
        let (seen, prices) = money_in(text);
        let shown: Vec<&str> = prices.into_iter().map(|price| &seen[price.at]).collect();
        assert_eq!(shown, on_a_page, "{text}");
    }
}

/// An order number in front of the amount does not hide a nought too many.
#[test]
fn a_slip_behind_another_number_is_seen() {
    for text in [
        "Order 4512 Rp 1.750.000",
        "Transfer 12 Des 2026 Rp 1.750.000",
    ] {
        let slips = slips(&payment(text), &wrote("Refund Rani 175.000"));
        let ten = SlipKind::Times {
            factor: 10,
            than: than("175.000", true),
        };
        let found = slips
            .iter()
            .any(|slip| slip.shown == "Rp 1.750.000" && slip.kind == ten);
        assert!(found, "{text}");
    }
}

#[test]
fn dates_weights_and_counts_are_no_money() {
    let texts = [
        "12 January 2027",
        "14 bags",
        "250 g",
        "0812 3456 789",
        "at 10:30",
        "INV-2041",
        "5 k",
    ];
    for text in texts {
        assert_eq!(money(text), [], "{text}");
    }
}

#[test]
fn what_names_something_is_no_number() {
    for text in ["30.12.2026", "10.0.0.7", "A4", "0412", "8877001223445566"] {
        assert!(read(text).is_empty(), "{text}");
    }
}

#[test]
fn an_amount_field_holds_money_without_a_word_for_it() {
    let reading = |value: Value| of_field(&value).map(|amount| (amount.is_money, largest(&amount)));
    assert_eq!(reading(json!(3_500_000)), Some((true, 350_000_000)));
    assert_eq!(reading(json!(12.5)), Some((true, 1_250)));
    assert_eq!(reading(json!("175000")), Some((true, 17_500_000)));
    assert_eq!(reading(json!("Rp 175.000")), Some((true, 17_500_000)));
    for value in [
        json!("2 kg"),
        json!("10 or 20"),
        json!(""),
        json!(true),
        json!(1e30),
    ] {
        assert_eq!(reading(value), None);
    }
}

#[test]
fn an_amount_ten_times_yours_is_a_slip() {
    let slip = Slip {
        shown: "Rp 2.040.000".to_string(),
        kind: SlipKind::Times {
            factor: 10,
            than: than("204.000", true),
        },
    };
    let figures = wrote("the total is 204.000");
    let found = slips(&parts("the total is Rp 2.040.000"), &figures);
    assert_eq!(found, [slip]);
    // Twice in a request is one slip.
    let twice = parts("Rp 2.040.000, that is 2.040.000 rupiah");
    assert_eq!(slips(&twice, &figures).len(), 1);
}

#[test]
fn a_part_of_yours_and_swapped_digits_are_slips() {
    let figures = wrote("the total is 204.000");
    let than = than("204.000", true);
    let part = SlipKind::PartOf {
        factor: 100,
        than: than.clone(),
    };
    assert_eq!(kinds(&parts("Rp 2.040"), &figures), [part]);
    let swapped = SlipKind::Swapped { than };
    assert_eq!(kinds(&parts("Rp 240.000"), &figures), [swapped]);
}

#[test]
fn your_own_amount_or_the_factor_makes_it_quiet() {
    let quiet = [
        ("Rp 204.000 of Rp 2.040.000", "the total is 204.000"),
        ("Rp 1.500.000", "10 kg at 150.000"),
        ("$3.50", "$3,500"),
        ("Rp 204.000", "the total is 204rb"),
        // Ten times as much is no money.
        ("order 2040000", "the total is 204.000"),
    ];
    for (request, message) in quiet {
        assert_eq!(kinds(&parts(request), &wrote(message)), [], "{request}");
    }
}

#[test]
fn a_discount_a_tax_and_a_new_number_are_quiet() {
    let figures = gave("Arabica Rp 175.000, Robusta Rp 120.000");
    for request in ["Rp 157.500", "Rp 194.250", "Rp 88.000", "Rp 470.000"] {
        assert_eq!(kinds(&parts(request), &figures), [], "{request}");
    }
}

#[test]
fn a_price_that_was_read_is_compared_unless_a_sum_explains_it() {
    let figures = gave("Arabica Rp 175.000, Robusta Rp 120.000");
    let times = SlipKind::Times {
        factor: 10,
        than: than("Rp 175.000", false),
    };
    assert_eq!(kinds(&parts("Arabica Rp 1.750.000"), &figures), [times]);
    assert_eq!(kinds(&parts("10 bags, Rp 1.750.000"), &figures), []);
}

#[test]
fn of_many_amounts_that_were_read_none_is_compared() {
    let prices = |count: u32| {
        let prices = (0..count).map(|number| format!("Rp {}", 175_000 + number * 1_300));
        gave(&prices.collect::<Vec<_>>().join("\n"))
    };
    let request = parts("Rp 1750000");
    assert_eq!(kinds(&request, &prices(20)).len(), 1);
    assert_eq!(kinds(&request, &prices(21)), []);
}

#[test]
fn hundredths_are_quiet_and_ten_times_is_not() {
    let figures = wrote("Refund Rani 175.000");
    let refund = |amount: u64| Parts {
        amounts: of_field(&json!(amount)).into_iter().collect(),
        in_cents: counts_in_cents("stripe_api_write"),
        ..payment("")
    };
    assert_eq!(kinds(&refund(17_500_000), &figures), []);
    assert_eq!(kinds(&refund(175_000), &figures), []);
    let times = SlipKind::Times {
        factor: 10,
        than: than("175.000", true),
    };
    assert_eq!(kinds(&refund(1_750_000), &figures), [times]);
    assert!(!counts_in_cents("send_money"));
}

#[test]
fn a_payment_of_another_amount_than_yours_is_a_slip() {
    let other = SlipKind::Other {
        than: than("Rp 175.000", true),
    };
    let figures = wrote("Refund Rani Rp 175.000");
    assert_eq!(kinds(&payment("Rp 160.000"), &figures), [other]);
    assert_eq!(kinds(&payment("Rp 175.000"), &figures), []);
    assert_eq!(kinds(&parts("Rp 160.000"), &figures), []);
    let two = wrote("Refund Rani Rp 175.000 and Sari Rp 120.000");
    assert_eq!(kinds(&payment("Rp 295.000"), &two), []);
}

#[test]
fn a_payment_of_an_amount_that_stands_nowhere_is_a_slip() {
    let mut figures = gave("The bill is Rp 612.500");
    assert_eq!(kinds(&payment("Rp 612.500"), &figures), []);
    let request = payment("Rp 610.000");
    assert_eq!(kinds(&request, &figures), [SlipKind::Nowhere]);
    figures.before = read("Rp 610.000");
    assert_eq!(kinds(&request, &figures), []);
    // Without all of the chat nobody can say so.
    figures.before.clear();
    figures.heard_all = false;
    assert_eq!(kinds(&request, &figures), []);
}

/// Numbers that are the same in each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: u64) -> u64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % count
    }

    fn one_of(&mut self, values: &[u64]) -> u64 {
        values[self.below(values.len() as u64) as usize]
    }
}

/// "1.234.500"
fn dotted(amount: u64) -> String {
    let digits = amount.to_string();
    let mut dotted = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            dotted.push('.');
        }
        dotted.push(digit);
    }
    dotted
}

/// An amount that an AI wrote and the user sent makes a line about one that
/// differs, beside the others, and explains none.
#[test]
fn what_an_ai_wrote_is_only_compared() {
    let pressed = |said: &str, figures: Figures| Figures {
        pressed: read(said),
        ..figures
    };
    let sent = |shown: &str| Figure {
        shown: shown.to_string(),
        by: By::Message,
    };
    let said = "Pay Rp 204.000 to Sari";
    let nothing = || wrote("");
    let times = |than| SlipKind::Times { factor: 10, than };

    let other = SlipKind::Other {
        than: sent("Rp 204.000"),
    };
    let pays = |amount: &str, figures| kinds(&payment(amount), &figures);
    assert_eq!(
        pays("Rp 350.000", pressed(said, nothing())),
        [SlipKind::Nowhere, other]
    );
    let wrong = parts("Total Rp 2.040.000");
    assert_eq!(
        kinds(&wrong, &pressed(said, nothing())),
        [times(sent("Rp 204.000"))]
    );

    // One that was read keeps its line.
    let both = Figures {
        pressed: read("Rp 125.000"),
        ..gave("Rp 1.250.000")
    };
    let of_message = SlipKind::Times {
        factor: 100,
        than: sent("Rp 125.000"),
    };
    assert_eq!(
        kinds(&parts("Total Rp 12.500.000"), &both),
        [times(than("Rp 1.250.000", false)), of_message]
    );

    // The same amount has no line of its own. That nobody wrote it stays.
    let same = pays("Rp 204.000", pressed(said, nothing()));
    assert_eq!(same, [SlipKind::Nowhere]);
    assert_eq!(same, pays("Rp 204.000", nothing()));

    // What the user typed goes first, and what fits it has no line.
    let typed = wrote("Make it Rp 350.000");
    assert_eq!(pays("Rp 350.000", pressed(said, typed.clone())), []);
    let ten_times = [times(than("Rp 350.000", true))];
    assert_eq!(
        pays("Rp 3.500.000", pressed(said, typed.clone())),
        ten_times
    );
    assert_eq!(pays("Rp 3.500.000", typed), ten_times);
}

/// 500 orders over each of four price lists, which the member read: one to
/// three goods, shipping, and a discount or a tax. No right one may speak. With
/// ten times the total that the user wrote, 1,985 of 2,000 are seen: in the
/// others that amount stands in the price list or is a sum of it.
#[test]
fn right_orders_are_quiet_and_ten_times_the_total_is_seen() {
    let mut seen = 0;
    for size in [8, 20, 60, 400] {
        let mut dice = Dice(1000 + size);
        for order in 0..500 {
            let prices: Vec<u64> = (0..size)
                .map(|_| dice.one_of(&[1000, 500, 2500]) * (10 + dice.below(390)))
                .collect();
            let (mut lines, mut counts, mut total) = (String::new(), String::new(), 0);
            for _ in 0..1 + dice.below(3) {
                let count = 1 + dice.below(12);
                let price = dice.one_of(&prices);
                lines += &format!("{count} x Rp {}\n", dotted(price));
                counts += &format!("{count} bags ");
                total += count * price;
            }
            let shipping = dice.one_of(&[0, 9_000, 22_000, 35_000]);
            total = total * dice.one_of(&[100, 100, 100, 90, 95, 111]) / 100 + shipping;

            let list: Vec<String> = prices
                .iter()
                .map(|p| format!("Rp {}", dotted(*p)))
                .collect();
            let mut figures = gave(&list.join("\n"));
            figures.wrote = read(&counts);
            let right = parts(&format!("{lines}Total Rp {}", dotted(total)));
            assert_eq!(kinds(&right, &figures), [], "order {order} of {size}");

            figures.wrote = read(&format!("the total is {}", dotted(total)));
            let wrong = parts(&format!("{lines}Total Rp {}", dotted(total * 10)));
            let kinds = kinds(&wrong, &figures);
            let is_seen = |kind: &SlipKind| matches!(kind, SlipKind::Times { factor: 10, than } if than.by == By::User);
            seen += usize::from(kinds.iter().any(is_seen));
        }
    }
    assert!(seen >= 1985, "{seen} of 2000");
}
