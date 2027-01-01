use super::*;
use crate::crew::MAX_ROLE_BYTES;

fn jobs(answer: &str) -> Vec<&'static str> {
    suggest(answer).people.iter().map(|p| p.job).collect()
}

#[test]
fn a_shop_owners_answer_suggests_the_four_people_it_names() {
    let answer = "Kopi Arunika, we roast and sell coffee beans online and on WhatsApp. Emails, customer chats, Instagram and matching payments.";
    let found = suggest(answer);
    assert!(found.matched);
    let names: Vec<_> = found.people.iter().map(|p| (p.name, p.job)).collect();
    assert_eq!(names, [("Leo", "Inbox"), ("Mia", "Customer chat"), ("Raka", "Instagram"), ("Bima", "Bookkeeping")]);
}

#[test]
fn indonesian_words_name_the_same_jobs() {
    assert_eq!(jobs("Balas pelanggan, bikin konten dan cek pembayaran"), ["Customer chat", "Instagram", "Bookkeeping"]);
    assert_eq!(jobs("Stok, jadwal, desain"), ["Orders", "Scheduler", "Designer"]);
}

#[test]
fn an_answer_that_names_no_work_gets_a_common_start() {
    let found = suggest("We are a family business in Bandung.");
    assert!(!found.matched);
    let jobs: Vec<_> = found.people.iter().map(|p| p.job).collect();
    assert_eq!(jobs, ["Inbox", "Customer chat", "Writer"]);
    assert!(!suggest("").matched);
}

#[test]
fn a_word_inside_another_word_does_not_count() {
    assert!(!suggest("In order to grow, we dig wells and mail nobody").matched);
}

#[test]
fn one_answer_never_suggests_more_than_four() {
    let everything = "email, chats, instagram, payments, orders, calendar, newsletter, website, posters, research";
    assert_eq!(jobs(everything), ["Inbox", "Customer chat", "Instagram", "Bookkeeping"]);
}

#[test]
fn every_job_card_but_custom_has_a_person_with_its_face_and_text() {
    for (job, face, role) in JOBS.into_iter().filter(|(job, ..)| *job != "Custom") {
        let person = person(job).unwrap_or_else(|| panic!("no person for {job}"));
        assert_eq!((person.face, person.role), (face, role));
        assert!(!person.line.is_empty());
    }
}

#[test]
fn no_two_people_master_crew_suggests_look_alike() {
    // The same animal in the same color reads as one person at 32 px, whatever it wears.
    let mut looks: Vec<_> = PEOPLE.iter().chain([&MASTER_CREW]).map(|p| (p.face.kind, p.face.tone)).collect();
    looks.sort_unstable();
    looks.dedup();
    assert_eq!(looks.len(), PEOPLE.len() + 1);
}

#[test]
fn a_role_is_the_job_then_the_users_words_then_the_language() {
    assert_eq!(
        role_text("Sort the inbox.", "  Kopi Arunika  "),
        "Sort the inbox.\n\n## About the business\n\nKopi Arunika\n\nReply in the user's language."
    );
    assert_eq!(role_text("Sort the inbox.", " "), "Sort the inbox.\n\nReply in the user's language.");
}

#[test]
fn a_long_answer_is_clipped_on_a_whole_character_and_keeps_the_last_line() {
    let role = role_text("Sort the inbox.", &"é".repeat(MAX_ROLE_BYTES));
    assert!(role.len() <= MAX_ROLE_BYTES);
    assert!(role.len() > MAX_ROLE_BYTES - 4);
    assert!(role.ends_with("é\n\nReply in the user's language."));
}

#[test]
fn a_taken_id_counts_up_and_stays_inside_the_hosts_limit() {
    assert_eq!(free_id("Leo", |_| false), "leo");
    assert_eq!(free_id("Leo", |id| id == "leo" || id == "leo-2"), "leo-3");
    let long = "a".repeat(60);
    let id = free_id(&long, |id| !id.ends_with("-2"));
    assert_eq!(id.len(), 48);
}
