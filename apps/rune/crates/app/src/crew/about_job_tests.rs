use model::crew::MAX_ROLE_BYTES;

use super::room_words;

#[test]
fn a_job_says_nothing_of_its_length_until_little_more_fits() {
    assert_eq!(room_words(0), None);
    assert_eq!(room_words(MAX_ROLE_BYTES * 8 / 10), None);
    assert_eq!(room_words(MAX_ROLE_BYTES * 9 / 10 + 1), Some("Almost full"));
    for bytes in [MAX_ROLE_BYTES - 3, MAX_ROLE_BYTES] {
        assert_eq!(room_words(bytes), Some("The job is as long as it can be"), "a long letter may not have fitted at {bytes}");
    }
}
