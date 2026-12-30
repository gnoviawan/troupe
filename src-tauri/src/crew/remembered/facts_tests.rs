use super::{are_in, new_word};

fn stand(new: &str, notes: &str) -> bool {
    are_in(new, notes.lines())
}

#[test]
fn numbers_dates_and_addresses_have_to_be_there() {
    let notes = "Nina pays Rp 204.000 on 5 March, before 9 am\nThe rent is $900 for 2 weeks\n\
                 Reviews on Friday to nina@arunika.id, or 0812 3456 7890\nTwo cups for Mia";
    for there in [
        "Nina's Rp 204.000: March 5, 9 am",
        "Rent: $900 (2 weeks).",
        "On Fridays, reviews go to nina@arunika.id",
        "Mia has two cups, and Nina is asked first",
        "I am glad when it is done, and it may wait",
    ] {
        assert!(stand(there, notes), "{there}");
    }
    for made_up in [
        "Nina pays Rp 205.000",
        "Nina pays Rp 900",
        "The rent is €900",
        "The rent is 900 %",
        "The rent is $900 for 5 weeks",
        "Nina pays on 2 March",
        "Nina pays in May",
        "Reviews on Saturday",
        "Reviews on Sat",
        "Reviews to nina@arunika.com",
        "Call 0812 3456 7891",
        "Call 0812 3456 7890 at 9 pm",
        "Three cups for Mia",
        "See arunika.id/reviews",
        "The rent is −$900",
    ] {
        assert!(!stand(made_up, notes), "{made_up}");
    }
}

#[test]
fn it_reads_indonesian_too() {
    let notes = "Sewa Rp 2 juta tiap tanggal 5 Agustus\nRapat hari Kamis jam 10.30, dua orang";
    assert!(stand("Kamis jam 10.30 rapat untuk dua orang", notes));
    assert!(stand("Kami bayar sewa Rp 2 juta, 5 Agustus", notes));
    for made_up in [
        "Rapat hari Jumat jam 10.30",
        "Rapat Kamis jam 11.30",
        "Rapat tiga orang",
        "Sewa Rp 2 ribu",
        "Sewa tiap 5 September",
    ] {
        assert!(!stand(made_up, notes), "{made_up}");
    }
}

#[test]
fn a_sign_that_nobody_sees_hides_no_number() {
    assert!(!stand(
        "The rent is 9\u{200b}50",
        "The rent is 900, for 50 cups"
    ));
}

#[test]
fn a_word_has_to_be_there_as_it_is() {
    let notes = ["Sari’s raise is in May", "Kopi untuk Büro"];
    let new = |text: &str| new_word(text, notes.iter());
    assert_eq!(new("RAISE for... "), Some("for".into()));
    assert_eq!(new("büro: kopi, Sari's!"), None);
    assert_eq!(new("Sari raises"), Some("raises".into()));
    assert_eq!(new("ra\u{200b}ise"), None);
    assert_eq!(new(" — "), None);
}
