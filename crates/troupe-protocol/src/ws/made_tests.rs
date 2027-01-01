//! `fixtures/crew-made.json` has what a host sends of the files under an
//! answer, for the tests of the clients too.

use serde_json::{from_str, from_value, to_value, Value};

use super::{CrewMade, CrewMadeFile, CrewMadeItems, CrewMadeKind, CrewMadeState};

fn fixtures() -> Value {
    from_str(include_str!("../../fixtures/crew-made.json")).expect("the fixtures are JSON")
}

#[test]
fn every_frame_keeps_every_field() {
    let fixtures = fixtures();
    let frames = fixtures["watch"].as_object().expect("frames by name");
    assert!(frames.len() > 5);
    for (name, frame) in frames {
        let made = frame.get("state").unwrap_or(&frame["delta"]);
        let read: CrewMade = from_value(made.clone()).expect(name);
        assert_eq!(&to_value(read).expect(name), made, "{name}");
    }
    let items = &fixtures["http"]["items"]["body"];
    let read: CrewMadeItems = from_value(items.clone()).expect("the files of a folder");
    assert_eq!(&to_value(read).expect("the files of a folder"), items);
}

/// A newer host may know kinds and states that this client does not.
#[test]
fn a_word_nobody_knows_yet_does_not_cost_the_row() {
    let mut row = fixtures()["watch"]["state"]["state"]["files"][0].clone();
    row["kind"] = "hologram".into();
    row["state"] = "asleep".into();
    row["later"] = true.into();
    let row: CrewMadeFile = from_value(row).expect("the row still parses");
    assert_eq!(row.kind, CrewMadeKind::Other);
    assert_eq!(row.state, CrewMadeState::Away);
}
