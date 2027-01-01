//! Who goes first, as a queue of turns and what comes of each.

use super::*;

const MOST: usize = 6;

fn group(id: &str) -> Place {
    Place::Group { id: id.to_string() }
}

fn at_work(member: &str, place: Place) -> AtWork {
    AtWork {
        member: member.to_string(),
        place,
        waits_for_person: false,
        is_round: false,
    }
}

fn asks_the_person(member: &str, place: Place) -> AtWork {
    AtWork {
        waits_for_person: true,
        ..at_work(member, place)
    }
}

/// `count` other members, each at work in the shop team.
fn others(count: usize) -> Vec<AtWork> {
    (0..count)
        .map(|n| at_work(&format!("other-{n}"), group("shop")))
        .collect()
}

fn person<'a>(member: &'a str, place: &'a Place) -> Ask<'a> {
    Ask {
        member,
        place,
        by_person: true,
        only_hears: false,
        one_at_a_time: false,
        is_round: false,
    }
}

fn host<'a>(member: &'a str, place: &'a Place) -> Ask<'a> {
    Ask {
        by_person: false,
        ..person(member, place)
    }
}

fn only_one(ask: Ask<'_>) -> Ask<'_> {
    Ask {
        one_at_a_time: true,
        ..ask
    }
}

/// Asks for each of `queue`, the oldest first, as the engine does, and answers
/// which started, in order.
fn started<'a>(mut queue: Vec<(&'a str, Ask<'a>)>, most: usize) -> Vec<&'a str> {
    in_order(&mut queue, |(_, ask)| ask.by_person);
    let mut working = Vec::new();
    let mut started = Vec::new();
    for (name, ask) in queue {
        if may_start(&ask, &working, most).is_ok() {
            working.push(at_work(ask.member, ask.place.clone()));
            started.push(name);
        }
    }
    started
}

#[test]
fn the_memory_of_the_machine_sets_how_many_work_at_once() {
    let cases = [
        (Some(4 * GIB), 2),
        (Some(8 * GIB), 2),
        (Some(8 * GIB + 1), 3),
        (Some(16 * GIB), 3),
        (Some(16 * GIB + 1), 6),
        (None, 3),
    ];
    for (memory, most) in cases {
        assert_eq!(most_with(memory), most, "{memory:?}");
    }
}

#[test]
fn a_third_turn_of_a_member_waits_and_says_where_the_member_is() {
    let (ads, shop, launch) = (group("ads"), group("shop"), group("launch"));
    let two = [at_work("raka", shop), at_work("raka", ads.clone())];
    assert_eq!(may_start(&person("raka", &launch), &two[..1], MOST), Ok(()));
    let third = may_start(&person("raka", &launch), &two, MOST);
    assert_eq!(third, Err(Blocked::Member(ads)));
    assert_eq!(may_start(&person("dewi", &launch), &two, MOST), Ok(()));
}

#[test]
fn a_chat_runs_one_turn_also_when_that_one_waits_for_the_person() {
    let shop = group("shop");
    let asks = [asks_the_person("raka", shop.clone())];
    let next = may_start(&person("raka", &shop), &asks, MOST);
    assert_eq!(next, Err(Blocked::Member(shop)));
}

#[test]
fn the_own_chat_never_waits_and_is_never_counted() {
    let own = Place::Personal;
    let mut busy = others(MOST);
    busy.push(at_work("raka", group("shop")));
    busy.push(at_work("raka", group("ads")));
    assert_eq!(may_start(&person("raka", &own), &busy, MOST), Ok(()));
    assert_eq!(may_start(&host("raka", &own), &busy, MOST), Ok(()));

    let launch = group("launch");
    let mut own_chats = others(MOST - 1);
    own_chats.push(at_work("raka", own));
    own_chats.push(at_work("raka", group("shop")));
    own_chats.remove(0);
    let beside = may_start(&person("raka", &launch), &own_chats, MOST);
    assert_eq!(beside, Ok(()), "one of the member's and one of the host's");
}

#[test]
fn a_round_takes_a_place_also_in_the_own_chat() {
    let own = Place::Personal;
    let round = Ask {
        is_round: true,
        ..host("raka", &own)
    };
    let full = Err(Blocked::Host { working: MOST - 1 });
    assert_eq!(may_start(&round, &others(MOST - 1), MOST), full);

    // It counts for the others, and not for what a person writes there.
    let mut busy = others(MOST - 2);
    busy.push(AtWork {
        is_round: true,
        ..at_work("ana", own.clone())
    });
    assert_eq!(may_start(&round, &busy, MOST), full);
    assert_eq!(may_start(&person("raka", &own), &busy, MOST), Ok(()));
    let launch = group("launch");
    busy.push(at_work("other", launch.clone()));
    let waits = may_start(&person("raka", &launch), &busy, MOST);
    assert_eq!(waits, Err(Blocked::Host { working: MOST }));
}

#[test]
fn a_full_host_says_how_many_are_at_work() {
    let launch = group("launch");
    let waits = may_start(&person("raka", &launch), &others(MOST), MOST);
    assert_eq!(waits, Err(Blocked::Host { working: MOST }));
}

#[test]
fn what_the_host_starts_leaves_the_last_place_to_a_person() {
    for place in [Place::Teammates, Place::Initiative, group("launch")] {
        let elsewhere = [at_work("raka", group("shop"))];
        assert_eq!(
            may_start(&host("raka", &place), &elsewhere, MOST),
            Err(Blocked::Member(group("shop"))),
            "{place:?}, of the member"
        );
        assert_eq!(
            may_start(&host("raka", &place), &others(MOST - 1), MOST),
            Err(Blocked::Host { working: MOST - 1 }),
            "{place:?}, of the host"
        );
        assert_eq!(
            may_start(&person("raka", &place), &others(MOST - 1), MOST),
            Ok(())
        );
        assert_eq!(
            may_start(&host("raka", &place), &others(MOST - 2), MOST),
            Ok(())
        );
    }
}

#[test]
fn six_that_wait_for_the_person_stop_nobody() {
    let launch = group("launch");
    let mut asks: Vec<AtWork> = (0..6)
        .map(|n| asks_the_person(&format!("other-{n}"), group("shop")))
        .collect();
    asks.push(asks_the_person("raka", group("shop")));
    asks.push(asks_the_person("raka", group("ads")));
    for most in [2, 3, 6] {
        assert_eq!(may_start(&person("raka", &launch), &asks, most), Ok(()));
        assert_eq!(may_start(&host("raka", &launch), &asks, most), Ok(()));
    }
}

/// Seven at work with a limit of six: the answer let one of them go on.
#[test]
fn after_an_answer_nothing_queued_starts_until_there_is_a_place_again() {
    let launch = group("launch");
    let waits = |working| may_start(&person("raka", &launch), &others(working), MOST);
    assert_eq!(waits(7), Err(Blocked::Host { working: 7 }));
    assert_eq!(waits(6), Err(Blocked::Host { working: 6 }));
    assert_eq!(waits(5), Ok(()));
}

#[test]
fn one_thing_at_a_time_counts_the_own_chat_and_what_waits_for_the_person() {
    let (own, shop, team) = (Place::Personal, group("shop"), Place::Teammates);
    let works = [
        at_work("raka", own.clone()),
        at_work("raka", shop.clone()),
        asks_the_person("raka", shop.clone()),
    ];
    for work in works {
        let there = work.place.clone();
        let beside = [work];
        for ask in [person("raka", &team), host("raka", &team)] {
            let waits = may_start(&only_one(ask), &beside, MOST);
            assert_eq!(waits, Err(Blocked::Member(there.clone())));
        }
    }
    // It does run when the member does nothing else, also what the host starts.
    let free = others(1);
    assert_eq!(
        may_start(&only_one(host("raka", &team)), &free, MOST),
        Ok(())
    );

    let elsewhere = [at_work("raka", shop.clone())];
    let words = may_start(&only_one(person("raka", &own)), &elsewhere, MOST);
    assert_eq!(words, Ok(()), "a person's words never wait");
    let routine = may_start(&only_one(host("raka", &own)), &elsewhere, MOST);
    assert_eq!(routine, Err(Blocked::Member(shop)));
}

#[test]
fn a_person_goes_first_and_equals_keep_their_order() {
    let (shop, ads) = (group("shop"), group("ads"));
    let (team, ideas) = (Place::Teammates, Place::Initiative);
    let queue = vec![
        ("old hand-off", host("ana", &team)),
        ("idea", host("ben", &ideas)),
        ("first message", person("cleo", &shop)),
        ("second message", person("dan", &shop)),
        ("new hand-off", host("eva", &team)),
        ("third message", person("cleo", &ads)),
    ];
    let all = [
        "first message",
        "second message",
        "third message",
        "old hand-off",
        "idea",
        "new hand-off",
    ];
    assert_eq!(started(queue.clone(), 7), all);
    assert_eq!(started(queue.clone(), 6), all[..5]);
    assert_eq!(started(queue.clone(), 3), all[..3]);
    assert_eq!(started(queue, 2), all[..2]);
}

/// One that waits for its member holds up nobody behind it.
#[test]
fn who_can_start_does_not_wait_for_who_cannot() {
    let (shop, ads, launch) = (group("shop"), group("ads"), group("launch"));
    let queue = vec![
        ("one", person("raka", &shop)),
        ("two", person("raka", &ads)),
        ("three", person("raka", &launch)),
        ("four", person("dewi", &launch)),
    ];
    assert_eq!(started(queue, MOST), ["one", "two", "four"]);
}

/// The smallest host takes two. Work from teammates still gets done there.
#[test]
fn work_from_teammates_runs_on_the_smallest_host_when_nothing_else_does() {
    let team = Place::Teammates;
    let small = most_with(Some(4 * GIB));
    assert_eq!(may_start(&host("raka", &team), &[], small), Ok(()));
    let waits = may_start(&host("raka", &team), &others(1), small);
    assert_eq!(waits, Err(Blocked::Host { working: 1 }));
}

/// Who is busy somewhere else still hears the group.
#[test]
fn who_only_hears_a_message_may_take_its_members_second_place_but_not_the_hosts_last() {
    let (ads, shop, launch) = (group("ads"), group("shop"), group("launch"));
    let hears = Ask {
        only_hears: true,
        ..person("ana", &launch)
    };
    let one = [at_work("ana", ads.clone())];
    assert_eq!(may_start(&hears, &one, MOST), Ok(()));
    let blocked = may_start(&host("ana", &launch), &one, MOST);
    assert_eq!(blocked, Err(Blocked::Member(ads.clone())));

    let two = [at_work("ana", ads.clone()), at_work("ana", shop)];
    let blocked = may_start(&hears, &two, MOST);
    assert!(matches!(blocked, Err(Blocked::Member(_))));
    let here = [at_work("ana", launch.clone())];
    let blocked = may_start(&hears, &here, MOST);
    assert_eq!(blocked, Err(Blocked::Member(launch.clone())));
    let blocked = may_start(&only_one(hears), &one, MOST);
    assert_eq!(blocked, Err(Blocked::Member(ads)));

    let working = MOST - 1;
    let others = others(working);
    let blocked = may_start(&hears, &others, MOST);
    assert_eq!(blocked, Err(Blocked::Host { working }));
    let named = person("ana", &launch);
    assert_eq!(may_start(&named, &others, MOST), Ok(()));
}
