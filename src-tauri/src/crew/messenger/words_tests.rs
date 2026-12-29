use super::*;

fn crew(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn the_greeting_says_who_is_there_and_how_to_begin() {
    assert_eq!(
        greeting("Dina Kopi", &crew(&["Mia", "Leo", "Bima", "Raka"])),
        "Hi Dina, this is your crew: Mia, Leo, Bima and Raka. \
         Begin with a name, like this: Mia, what came in today?"
    );
    assert_eq!(
        greeting(" ", &crew(&["Mia"])),
        "Hi, this is your crew: Mia. Begin with a name, like this: Mia, what came in today?"
    );
}

#[test]
fn a_big_crew_and_an_empty_one_have_a_greeting_too() {
    let many = crew(&["Mia", "Leo", "Bima", "Raka", "Ana", "Ben", "Cici", "Dodi"]);
    let six = greeting("Dina", &many[..6]);
    assert!(six.contains("Mia, Leo, Bima, Raka, Ana and Ben. "), "{six}");
    let eight = greeting("Dina", &many);
    assert!(
        eight.contains("Mia, Leo, Bima, Raka, Ana, Ben and 2 more. "),
        "{eight}"
    );
    assert_eq!(
        greeting("Dina", &[]),
        "Hi Dina, this is your crew. Nobody is on it yet. Hire somebody in Troupe."
    );
}
