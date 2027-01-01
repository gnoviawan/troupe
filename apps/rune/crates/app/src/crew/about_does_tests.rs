use super::job_line;

#[test]
fn the_first_sentence_stands_after_the_job() {
    let line = |role: &str| job_line("Mia", "Inbox", role);
    for (role, said) in [
        ("Keeps the shop inbox clean. Asks before a refund.", "Inbox · keeps the shop inbox clean"),
        ("Keeps the shop inbox clean", "Inbox · keeps the shop inbox clean"),
        ("# Mia\n\n- **Answers** customers\n- Chases late payments", "Inbox · answers customers"),
        ("Keeps the inbox\nof the shop clean.\nThen reports.", "Inbox · keeps the inbox of the shop clean"),
        ("1. Sorts the mail\n2. Answers it", "Inbox · sorts the mail"),
        ("Helps Mr. Budi with mail, e.g. orders. Then reports.", "Inbox · helps Mr. Budi with mail, e.g. orders"),
        ("Updates kopi-arunika.example every day! Never on Sunday.", "Inbox · updates kopi-arunika.example every day!"),
        ("3 emails a day at most.", "Inbox · 3 emails a day at most"),
    ] {
        assert_eq!(line(role), said, "{role}");
    }
}

#[test]
fn a_name_keeps_its_capital() {
    for (role, said) in [
        ("WhatsApp replies for the shop.", "Care · WhatsApp replies for the shop"),
        ("Mia answers customers.", "Care · Mia answers customers"),
        ("I answer customers.", "Care · I answer customers"),
        ("I'm the first to answer.", "Care · I'm the first to answer"),
    ] {
        assert_eq!(job_line("Mia", "Care", role), said);
    }
}

#[test]
fn nothing_is_added_where_nothing_is_written() {
    for role in ["", " \n\n", "# Mia\n---\n", "care."] {
        assert_eq!(job_line("Mia", "Care", role), "Care", "{role:?}");
    }
    assert_eq!(job_line("Mia", "", "Answers customers."), "Answers customers");
    assert_eq!(job_line("Mia", "", ""), "");
}

#[test]
fn a_page_without_a_dot_is_not_all_drawn() {
    let line = job_line("Mia", "Care", &"many words ".repeat(700));
    assert!(line.chars().count() <= 210, "{}", line.len());
}
