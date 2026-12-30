use super::*;

/// Whether `now` is news to one who knows `was`, on the day `today`, after looks
/// on `looked`.
fn news(today: &str, looked: &[&str], was: &str, now: &str) -> bool {
    let day = |day: &str| day.parse::<NaiveDate>().unwrap();
    let looked: Vec<NaiveDate> = looked.iter().map(|it| day(it)).collect();
    let days = Days::new(day(today), &looked);
    let (was, now) = (days.read(was), days.read(now));
    assert_eq!(was.text, now.text, "the words differ too");
    days.is_news(&was, &now)
}

#[test]
fn a_date_that_moves_is_news() {
    for (was, now) in [
        ("Exam: 12 March 2026", "Exam: 14 March 2026"),
        ("Exam: Thursday, 12 March", "Exam: Saturday, 14 March"),
        ("Exam on Mar 12th, 2026", "Exam on Apr 2nd, 2026"),
        ("Ujian: 12 Maret 2026", "Ujian: 14 Maret 2026"),
        (
            "Ujian: Kamis, 12 Maret pukul 08.00",
            "Ujian: Sabtu, 14 Maret pukul 08.00",
        ),
        ("Ujian: 12 Mei 2026", "Ujian: 14 Mei 2026"),
        ("Ujian: 28 Agustus", "Ujian: 1 Oktober"),
        ("Ujian: 13/03/2026", "Ujian: 14/03/2026"),
        ("Ujian: 12.03.2026", "Ujian: 10.03.2026"),
        // Another day whichever way it is read.
        ("Ujian: 12/03/2026", "Ujian: 10/03/2026"),
        ("Exam: 02/04/2026", "Exam: 03/04/2026"),
        ("Ujian: 14-03-2026", "Ujian: 03-04-2026"),
        ("Ujian: 12/03", "Ujian: 10/03"),
        // It is tomorrow now, or today: an update is never dated ahead.
        ("Exam: 12 March 2026", "Exam: 31 December 2025"),
        ("Ujian: 12 Maret", "Ujian: 30 Desember"),
        ("Ujian: 14/03/2026", "Ujian: 31/12/2025"),
        ("Exam: 1 January 2026", "Exam: 31 December 2025"),
        // What it was may be two days, and is neither of them now.
        ("Ujian: 12-03-2026", "Ujian: 14-03-2026"),
        ("Exam: 2026-03-12T08:00", "Exam: 2026-03-14T08:00"),
        // One of two dates is enough.
        (
            "Updated 29 December 2025. Exam: 12 March 2026",
            "Updated 30 December 2025. Exam: 14 March 2026",
        ),
    ] {
        assert!(
            news("2025-12-30", &["2025-12-29"], was, now),
            "{was} / {now}"
        );
        assert!(
            !news("2025-12-30", &["2025-12-29"], now, now),
            "{now} did not move"
        );
    }
}

#[test]
fn the_day_of_the_look_and_those_next_to_it_are_no_news() {
    for (was, now) in [
        ("Updated 3 December", "Updated 30 December"),
        ("Updated Dec 3, 2026", "Updated Dec 29, 2026"),
        ("Diperbarui 3 Desember 2026", "Diperbarui 31 Desember 2026"),
        ("Diperbarui 03/12/2026", "Diperbarui 30/12/2026"),
        ("Diperbarui 03/12", "Diperbarui 30/12"),
        ("Diperbarui 30/12", "Diperbarui 31/12"),
        // Tomorrow, where the site is.
        ("Updated 31 December 2026", "Updated 30 December 2026"),
        ("As of 2026-12-03T10:00:00Z", "As of 2026-12-30T09:15:10Z"),
    ] {
        assert!(
            !news("2026-12-30", &["2026-12-20"], was, now),
            "{was} / {now}"
        );
    }
    for now in ["Diperbarui 28 Desember", "Diperbarui 1 Januari"] {
        assert!(
            news("2026-12-30", &["2026-12-20"], "Diperbarui 3 Desember", now),
            "{now}"
        );
    }
}

#[test]
fn a_time_of_day_is_no_news() {
    for (was, now) in [
        ("Exam at 10:00", "Exam at 14:30"),
        ("Opens at 8 am", "Opens at 9 am"),
        ("Ujian pukul 08.00", "Ujian pukul 13.30"),
        ("Diperbarui 3 menit yang lalu", "Diperbarui 2 jam yang lalu"),
        ("Exam: 12 March, 10:00", "Exam: 12 March, 14:30"),
        ("Ujian: 12 Maret, 10:00 WIB", "Ujian: 12 Maret, 14:30 WIB"),
    ] {
        assert!(
            !news("2026-01-13", &["2026-01-12"], was, now),
            "{was} / {now}"
        );
    }
}

#[test]
fn a_date_without_a_year_is_the_nearest_one() {
    for (today, was, now) in [
        ("2026-12-31", "Updated 20 December", "Updated 1 January"),
        ("2027-01-01", "Updated 20 December", "Updated 31 December"),
        (
            "2026-12-31",
            "Diperbarui 20 Desember",
            "Diperbarui 1 Januari",
        ),
        ("2027-01-01", "Diperbarui 20 Des", "Diperbarui 31 Des"),
    ] {
        assert!(!news(today, &[], was, now), "{today}: {was} / {now}");
    }
    // With its year it is another day.
    let (was, now) = ("Ujian: 20 Desember 2026", "Ujian: 1 Januari 2026");
    assert!(news("2026-12-31", &[], was, now));
}

#[test]
fn a_date_that_nobody_can_read_for_sure_is_no_news() {
    for (was, now) in [
        // 3 April or 4 March.
        ("Exam: 4 March 2026", "Exam: 03/04/2026"),
        ("Ujian: 03-04-2026", "Ujian: 3 April 2026"),
        ("Exam: 12 March", "Exam: 31 February"),
        ("Ujian: 12 Maret", "Ujian: 31 Februari"),
        ("Exam on Thursday", "Exam on Saturday"),
        ("Ujian hari Kamis", "Ujian hari Sabtu"),
        ("Posted an hour ago", "Posted yesterday"),
        ("Diunggah hari ini", "Diunggah 12 Maret"),
        ("Posted today", "Posted 12 March"),
        // A number behind the month that is no year.
        ("Exam: 12 March 0800", "Exam: 14 March 0800"),
    ] {
        assert!(
            !news("2026-01-13", &["2026-01-12"], was, now),
            "{was} / {now}"
        );
    }
}

#[test]
fn a_date_that_moves_along_with_the_days_is_no_news() {
    // The computer was off from the 2nd to the 8th.
    for (was, now) in [
        ("Updated 2 January 2027", "Updated 5 January 2027"),
        ("Updated 1 January", "Updated 5 January"),
        ("Diperbarui 2 Januari 2027", "Diperbarui 5 Januari 2027"),
        ("Diperbarui 03/01/2027", "Diperbarui 15/01/2027"),
    ] {
        let looked = ["2026-12-31", "2027-01-02"];
        assert!(!news("2027-01-08", &looked, was, now), "{was} / {now}");
        assert!(
            news("2027-01-08", &["2026-12-20"], was, now),
            "{was} / {now}"
        );
    }
}

#[test]
fn two_numbers_that_are_no_day_are_words() {
    for text in ["Nilai 15/20", "Lapangan 3/4", "Halaman 31/02"] {
        assert_eq!(without(text), text.to_lowercase());
    }
    assert_eq!(without("Diperbarui 30/12"), without("Diperbarui 31/12"));
    assert_eq!(without("Diperbarui 29/02"), without("Diperbarui 31/12"));
}
