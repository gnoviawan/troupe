use super::*;

// The Rust host's `pairing_url` fixture: this SPKI's fingerprint is `XNJS-wzokyQ2-vjM0QQJgQ`.
const SPKI: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";

fn fragment(key: &str) -> String {
    format!(
        "#pair=code&host=host-id&key={key}&spki={SPKI}&relay=https%3A%2F%2Fconnect.usetroupe.dev"
    )
}

#[test]
fn reads_the_relay_fields_of_a_matching_link() {
    let frag = fragment("XNJS-wzokyQ2-vjM0QQJgQ");
    let pairing = crate::device::pairing_from_fragment(&frag)
        .unwrap()
        .unwrap();
    assert_eq!(
        from_fragment(&frag, &pairing),
        Some(RelayLink {
            public_spki: SPKI.to_owned(),
            relay: "https://connect.usetroupe.dev".to_owned(),
        })
    );
}

#[test]
fn refuses_a_key_that_fails_the_fingerprint() {
    let frag = fragment("AAAAAAAAAAAAAAAAAAAAAA");
    let pairing = crate::device::pairing_from_fragment(&frag)
        .unwrap()
        .unwrap();
    assert_eq!(from_fragment(&frag, &pairing), None);
}

#[test]
fn a_direct_link_has_no_relay_fields() {
    let frag = "#pair=code&host=host-id&key=XNJS-wzokyQ2-vjM0QQJgQ";
    let pairing = crate::device::pairing_from_fragment(frag).unwrap().unwrap();
    assert_eq!(from_fragment(frag, &pairing), None);
}
