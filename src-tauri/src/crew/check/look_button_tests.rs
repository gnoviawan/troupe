#![allow(clippy::unwrap_used)]
//! What a request does not have in common with the button that the user pressed.
//! An AI drew the button, so it makes a line and proves nothing.

use serde_json::{json, Value};
use troupe_protocol::ws::written_by_ai;

use super::tests::{Shop, CHAT};

const SARI: &str = "sari@pasar.example";
const AGUS: &str = "agus@kopilain.example";

impl Shop {
    /// The user pressed a button that says `words`, and typed `typed` with it.
    fn begins_with(&self, words: &str, typed: Option<&str>) {
        self.begins(typed);
        let button = serde_json::from_value(written_by_ai(words)).unwrap();
        self.store.user_presses(CHAT, &[button]);
    }
}

fn mail(to: &str) -> Value {
    json!({"to": to, "subject": "Order", "body": "It is ready."})
}

fn payment(amount: u64) -> Value {
    json!({"account_number": "8877001223", "bank": "BCA", "amount": amount, "note": "Beans"})
}

#[test]
fn a_mail_to_somebody_else_than_the_button_said_has_its_line() {
    let mut shop = Shop::open();
    shop.begins(None);
    let is_new = shop.says("gmail.send_email", mail(AGUS));
    assert_eq!(is_new.len(), 1);

    shop.begins_with(&format!("Write to {SARI}"), None);
    let differs = shop.asks("gmail.send_email", &mail(AGUS), true, "no");
    assert!(!differs.passes);
    let line = format!("The button said {SARI}. This goes to {AGUS}.");
    assert_eq!(differs.says, [line]);

    // One that agrees is as new as without the button, and nobody knows it.
    let agrees = shop.asks("gmail.send_email", &mail(SARI), true, "no");
    assert!(!agrees.passes);
    assert_eq!(
        agrees.says,
        [format!(
            "New here: {SARI}. Troupe didn't see where Mia got it."
        )]
    );
    let known = shop.store.known_addresses(SARI, None).unwrap();
    assert!(!known.to_string().contains(SARI), "{known}");

    // The next answer has nothing to do with it.
    shop.begins(None);
    assert_eq!(shop.says("gmail.send_email", mail(AGUS)), is_new);
}

#[test]
fn a_payment_of_another_amount_than_the_button_said_has_its_line() {
    let says_button = |says: &[String]| says.iter().any(|line| line.contains("The button said"));
    let mut shop = Shop::open();
    shop.begins(None);
    let without = shop.says("bank.send_money", payment(350_000));

    shop.begins_with("Pay Rp 204.000 to Sari", None);
    let differs = shop.asks("bank.send_money", &payment(350_000), true, "no");
    assert!(!differs.passes);
    let line = "The button said Rp 204.000. This pays 350000.";
    assert!(differs.says.iter().any(|says| says == line));
    assert_eq!(differs.says.len(), without.len());

    let agrees = shop.asks("bank.send_money", &payment(204_000), true, "no");
    assert!(!agrees.passes && !says_button(&agrees.says));
    assert_eq!(agrees.says.len(), without.len());
}

#[test]
fn what_the_user_typed_goes_before_what_the_button_said() {
    let mut shop = Shop::open();
    let typed = "Write to tia@kedai.example and pay Rp 500.000";
    shop.begins_with(&format!("Write to {SARI} and pay Rp 204.000"), Some(typed));
    assert_eq!(
        shop.says("gmail.send_email", mail(AGUS)),
        [format!("You wrote tia@kedai.example. This goes to {AGUS}.")]
    );
    let pays = shop.says("bank.send_money", payment(350_000));
    let line = "You wrote Rp 500.000. This pays 350000.";
    assert!(pays.iter().any(|says| says == line), "{pays:?}");
}
