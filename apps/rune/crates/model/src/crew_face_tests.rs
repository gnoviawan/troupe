use super::*;
use crate::chat_activity::TurnEnd;

#[test]
fn a_face_round_trips_through_its_avatar_string() {
    for seed in 0..500 {
        let face = Face::from_seed(seed);
        assert_eq!(Face::parse(&face.encode()), Some(face), "{face:?}");
    }
    assert_eq!(Face::new(0, 0, 1, 0, 1).encode(), "face2:0.0.1.0.1");
    assert_eq!(
        Face::parse("face2:5.7.3.2.5"),
        Some(Face::new(5, 7, 3, 2, 5))
    );
}

#[test]
fn unknown_values_stay_safe() {
    assert_eq!(
        Face::parse("face2:6.9.4.3.7"),
        Some(Face::new(0, 1, 0, 0, 1)),
        "numbers past a table wrap into range"
    );
    assert_eq!(
        Face::parse("face2:1.2.3.1.4.9"),
        Some(Face::new(1, 2, 3, 1, 4)),
        "a field a newer client added is ignored"
    );
    for bad in [
        "",
        "nina",
        "portrait:nina",
        "face2:",
        "face2:1.2.3",
        "face2:a.b.c.d.e",
        "face2:-1.0.0.0.0",
        "face2:1.2.3.4.99999999999999999999999",
        "face1:0.0.0.0.0",
    ] {
        assert_eq!(Face::parse(bad), None, "{bad:?}");
    }
    for seed in 0..2000 {
        let f = Face::from_seed(seed);
        assert!(f.kind < 6 && f.tone < 8 && f.mood < 4 && f.mark < 3 && f.gear < 6);
    }
}

#[test]
fn a_member_without_a_face_keeps_the_same_face_forever() {
    // Pinned values: changing the hash or the seed mapping would restyle existing teammates.
    assert_eq!(stable_hash("mia"), 573_144_732_999_757_254);
    assert_eq!(
        Face::of_member("mia", Some("mia")),
        Face::new(3, 0, 0, 0, 4)
    );
    assert_eq!(Face::of_member("mia", None), Face::new(3, 0, 0, 0, 4));
    assert_eq!(
        Face::of_member("leo", Some("portrait:leo")),
        Face::new(0, 0, 1, 1, 0)
    );
    assert_eq!(Face::of_member("nina", Some("")), Face::new(1, 2, 1, 1, 2));
    assert_eq!(Face::from_seed(42), Face::new(1, 6, 1, 2, 1));
    assert_eq!(
        Face::of_member("mia", Some("face2:0.0.1.0.1")),
        Face::new(0, 0, 1, 0, 1),
        "a saved face wins over the id"
    );
}

#[test]
fn shuffle_always_changes_character_and_colour() {
    let mut face = Face::new(0, 0, 1, 0, 1);
    for seed in 0..300 {
        let next = face.shuffled(seed, &[]);
        assert_ne!(next.kind, face.kind);
        assert_ne!(next.tone, face.tone);
        assert_eq!(Face::parse(&next.encode()), Some(next));
        face = next;
    }
}

#[test]
fn shuffle_never_lands_on_a_taken_face_while_a_free_one_is_left() {
    let looks: Vec<Face> = (0..48).map(|n| Face::new(n % 6, n / 6, 0, 0, 0)).collect();
    let face = Face::new(2, 3, 1, 0, 1);
    for seed in 0..100 {
        let next = face.shuffled(seed, &looks[..24]);
        assert!(next.tone > 3 && next.kind != face.kind, "{next:?} is free and has another character");
        // One look is left, whether or not it shares the character or the colour.
        for left in &looks {
            let taken: Vec<Face> = looks.iter().copied().filter(|f| f != left).collect();
            let next = face.shuffled(seed, &taken);
            assert_eq!((next.kind, next.tone), (left.kind, left.tone));
        }
    }
}

#[test]
fn a_free_face_is_one_nobody_has_while_any_is_left() {
    let writer = Face::new(1, 3, 0, 0, 4);
    assert_eq!(writer.free(&[Face::new(0, 0, 0, 0, 0)]), writer, "a face nobody has is kept");
    let mut crew = vec![writer];
    for _ in 1..48 {
        let next = writer.free(&crew);
        assert!(
            crew.iter().all(|f| (f.kind, f.tone) != (next.kind, next.tone)),
            "{next:?} looks like someone else"
        );
        crew.push(next);
    }
    assert_eq!(crew[1], Face::new(1, 4, 0, 0, 4), "the colour changes first");
    for _ in 0..50 {
        let next = writer.free(&crew);
        assert!(!crew.contains(&next), "every look is taken, so a detail changes");
        crew.push(next);
    }
    let all: Vec<Face> = (0..6 * 8 * 4 * 3 * 6_u32)
        .map(|n| Face::new((n % 6) as u8, (n / 6 % 8) as u8, (n / 48 % 4) as u8, (n / 192 % 3) as u8, (n / 576) as u8))
        .collect();
    assert_eq!(writer.free(&all), writer, "none is left");
}

#[test]
fn chat_activity_maps_to_a_face_state() {
    let busy = Record {
        busy: true,
        ..Record::default()
    };
    let idle = Record::default();
    assert_eq!(FaceState::of_chat(Some(&busy), false), FaceState::Working);
    assert_eq!(
        FaceState::of_chat(Some(&busy), true),
        FaceState::Working,
        "a new turn wins"
    );
    assert_eq!(FaceState::of_chat(Some(&idle), true), FaceState::Done);
    assert_eq!(FaceState::of_chat(None, true), FaceState::Done);
    assert_eq!(FaceState::of_chat(Some(&idle), false), FaceState::Idle);
    assert_eq!(FaceState::of_chat(None, false), FaceState::Idle);
}

#[test]
fn a_turn_ends_when_busy_stops_or_a_newer_end_arrives() {
    let busy = Record {
        busy: true,
        ..Record::default()
    };
    let unread = Record {
        unread: true,
        ..Record::default()
    };
    let ended = |seq| Record {
        turn_end: Some(TurnEnd {
            seq,
            log_epoch: "e".into(),
        }),
        ..Record::default()
    };
    assert!(turn_ended(Some(&busy), None), "busy then dropped as idle");
    assert!(turn_ended(Some(&busy), Some(&unread)));
    assert!(turn_ended(None, Some(&unread)), "a chat became unread");
    assert!(turn_ended(Some(&ended(1)), Some(&ended(2))));
    assert!(
        !turn_ended(Some(&ended(2)), Some(&ended(2))),
        "the same end"
    );
    assert!(!turn_ended(Some(&unread), Some(&unread)), "still unread");
    assert!(!turn_ended(None, Some(&busy)), "a turn started");
    assert!(!turn_ended(Some(&busy), Some(&busy)));
    assert!(!turn_ended(None, None));
}

#[test]
fn every_face_has_a_name_and_a_phase() {
    let face = Face::new(0, 0, 1, 0, 1);
    assert_eq!(face.label(), "Glacier Cat");
    assert_eq!(Face::new(5, 7, 0, 0, 0).label(), "Slate Penguin");
    assert!((face.phase() - 0.816).abs() < 1e-6);
    for part in Part::ALL {
        assert!(!part.title().is_empty());
        assert!(part.names().len() >= 3);
    }
}
