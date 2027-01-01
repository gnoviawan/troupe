//! The addresses in words that are heard: those of the user and those that a tool
//! gave. They are read as those of a request are, so that both are compared in
//! one form. But a long number is taken without a word that says what it is, and
//! comes out as each kind that it can be: only the request knows which it is.

use super::parts::words;
use super::{Address, AddressKind, Amount};
use crate::crew::addresses::addresses;

const FEWEST_DIGITS: usize = 6;
/// The digits a phone number has at least and at most.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 8..=15;

/// Every address in `text`, some of them twice, and every number.
pub(super) fn heard_in(text: &str) -> (Vec<Address>, Vec<Amount>) {
    let words = words::read(text);
    let mut found = words.people;
    found.extend(words.links.into_iter().map(|link| link.goes_to));
    found.extend(words.accounts);
    let numbers = addresses(text).into_iter();
    found.extend(numbers.flat_map(|number| of_number(&number)));
    (found, words.amounts)
}

pub(super) fn addresses_in(text: &str) -> Vec<Address> {
    heard_in(text).0
}

/// What `digits` can be, when they are only digits and enough of them.
pub(super) fn of_number(digits: &str) -> Vec<Address> {
    if digits.len() < FEWEST_DIGITS || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Vec::new();
    }
    let address = |kind, key: &str| Address {
        kind,
        key: key.to_string(),
        shown: digits.to_string(),
    };
    let phone = digits.trim_start_matches('0');
    let phone = PHONE_DIGITS
        .contains(&phone.len())
        .then(|| address(AddressKind::Phone, phone));
    let account = address(AddressKind::Account, digits);
    phone.into_iter().chain([account]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(AddressKind, String)> {
        let found = addresses_in(text).into_iter();
        let mut found: Vec<_> = found.map(|address| (address.kind, address.key)).collect();
        found.dedup();
        found
    }

    #[test]
    fn a_long_number_is_each_kind_that_it_can_be() {
        let account = |key: &str| (AddressKind::Account, key.to_string());
        let phone = |key: &str| (AddressKind::Phone, key.to_string());
        assert_eq!(
            found("8877 0012 23"),
            [phone("8877001223"), account("8877001223")]
        );
        assert_eq!(found("1234567"), [account("1234567")]);
        assert!(found("Look at the list, please").is_empty());
    }

    #[test]
    fn an_address_has_the_form_that_a_request_gives_it() {
        for (text, kind, key) in [
            (
                "Ask Sari@Tokosari.example.",
                AddressKind::Mail,
                "sari@tokosari.example",
            ),
            (
                "https://www.pay.shop.example/in",
                AddressKind::Site,
                "pay.shop.example",
            ),
            ("https://bit.ly/kopi", AddressKind::Site, "bit.ly/kopi"),
            (
                "GB82 WEST 1234 5698 7654 32",
                AddressKind::Account,
                "GB82WEST12345698765432",
            ),
        ] {
            assert!(found(text).contains(&(kind, key.to_string())), "{text}");
        }
    }
}
