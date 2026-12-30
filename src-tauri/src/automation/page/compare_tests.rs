use super::*;

fn page(text: &str) -> Vec<String> {
    text.lines().map(|line| line.trim().to_string()).collect()
}

/// `(was, now)` of each change.
fn told(was: &str, now: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let found = changes(&page(was), &page(now));
    found.into_iter().map(|one| (one.was, one.now)).collect()
}

fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_string()).collect()
}

#[test]
fn a_change_is_the_lines_at_one_place_with_the_line_above() {
    let was = page("Jadwal ujian\nAljabar: ruang 201\nFisika: ruang 105\nKimia: ruang 3");
    let now = page(
        "Jadwal ujian\nAljabar: ruang 204\nFisika: ruang 105\nKimia: ruang 3\nBiologi: ruang 7",
    );
    let found = changes(&was, &now);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].after.as_deref(), Some("Jadwal ujian"));
    assert_eq!(found[0].was, ["Aljabar: ruang 201"]);
    assert_eq!(found[0].now, ["Aljabar: ruang 204"]);
    assert_eq!(found[1].after.as_deref(), Some("Kimia: ruang 3"));
    assert!(found[1].was.is_empty());
    assert_eq!(found[1].now, ["Biologi: ruang 7"]);
}

#[test]
fn a_new_order_is_no_change() {
    assert!(told("a\nb\nc\nd", "d\nb\na\nc").is_empty());
    assert_eq!(told("a\nb\nc", "c\nb\na\nnew").len(), 1);
    // The same line twice is one line more.
    assert_eq!(told("a\nb", "a\nb\nb"), [(vec![], texts(&["b"]))]);
}

#[test]
fn a_new_date_or_time_is_no_change() {
    for (was, now) in [
        (
            "Updated 12 March 2026, 10:04",
            "Updated 13 March 2026, 09:41",
        ),
        ("Updated Mar 3rd, 2026", "Updated Apr 12, 2026"),
        ("Diperbarui 3 menit yang lalu", "Diperbarui 2 jam yang lalu"),
        (
            "Senin, 12/01/2026 pukul 14.05",
            "Selasa, 13/01/2026 pukul 08.30",
        ),
        (
            "Checked 2026-01-12T08:00:00Z",
            "Checked 2026-01-13T08:15:10Z",
        ),
        ("Posted an hour ago", "Posted yesterday"),
    ] {
        assert!(told(was, now).is_empty(), "{was} / {now}");
    }
}

#[test]
fn a_number_that_is_no_date_counts() {
    for (was, now) in [
        ("Stok 14", "Stok 15"),
        ("Rp 14.050", "Rp 14.350"),
        ("Harga 12.50", "Harga 12.90"),
        ("Room 12 is open", "Room 12 is closed"),
        ("Mayor Ana opens the fair", "Mayor Budi opens the fair"),
    ] {
        assert_eq!(told(was, now).len(), 1, "{was} / {now}");
    }
}

#[test]
fn a_restless_place_is_left_out_and_what_stands_around_it_is_not() {
    let was = page("Judul\nPengunjung: 10\nHarga tetap\nPenutup");
    let mut restless = Vec::new();
    leave_out(
        &mut restless,
        &changes(&was, &page("Judul\nPengunjung: 11\nHarga tetap\nPenutup")),
    );
    let (kept, left_out) = steady(&was, &restless);
    assert_eq!(kept, texts(&["Judul", "Harga tetap", "Penutup"]));
    assert_eq!(left_out, 1);
    // Nothing stands there now: nothing is left out in its stead.
    let gone = page("Judul\nHarga tetap\nPenutup");
    assert_eq!(steady(&gone, &restless), (gone.clone(), 0));
    // The line below is new, so this is not that place any more.
    let other = page("Judul\nTutup sampai Senin\nPenutup");
    assert_eq!(steady(&other, &restless), (other.clone(), 0));
}

#[test]
fn a_restless_end_of_the_page_does_not_hide_a_longer_one() {
    let was = page("Judul\nAcak 1");
    let mut restless = Vec::new();
    leave_out(&mut restless, &changes(&was, &page("Judul\nAcak 2")));
    assert_eq!(steady(&page("Judul\nAcak 3"), &restless).0, ["Judul"]);
    let longer = page("Judul\nAcak 3\nToko pindah ke Bandung");
    assert_eq!(steady(&longer, &restless).0, longer);
}

#[test]
fn only_the_changes_that_were_told_become_known() {
    let was = page("a\nb\nc\nd\ne");
    let now = page("a\nB2\nc\nd\ne\nf");
    let found = changes(&was, &now);
    assert_eq!(found.len(), 2);
    let after = with_only(&was, &[&found[0]]);
    assert_eq!(after, page("a\nB2\nc\nd\ne"));
    assert_eq!(changes(&after, &now).len(), 1);
    assert_eq!(with_only(&was, &[&found[0], &found[1]]), now);
}

#[test]
fn two_long_pages_with_nothing_in_common_are_one_change() {
    let lines = |word: &str| -> Vec<String> { (0..3_000).map(|n| format!("{word} {n}")).collect() };
    let found = changes(&lines("lama"), &lines("baru"));
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].was.len(), found[0].now.len()), (3_000, 3_000));
}
