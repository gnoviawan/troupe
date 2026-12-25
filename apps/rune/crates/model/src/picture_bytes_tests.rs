use super::picture_bytes;

const PNG: &[u8] = include_bytes!("../../ui/src/viewers/fixtures/red-4x3.png");

#[test]
fn bytes_after_the_end_of_a_png_are_left_out() {
    let mut long = PNG.to_vec();
    long.extend_from_slice(b"added by another tool");
    assert_eq!(picture_bytes(&long), PNG);
}

#[test]
fn a_whole_png_a_cut_png_and_other_files_stay_as_they_are() {
    assert_eq!(picture_bytes(PNG), PNG);
    for end in 0..PNG.len() {
        assert_eq!(picture_bytes(&PNG[..end]), &PNG[..end], "cut at {end}");
    }
    assert_eq!(picture_bytes(b"GIF89a IEND tail"), b"GIF89a IEND tail");
}

#[test]
fn a_chunk_that_claims_more_than_the_file_holds_is_left_to_the_decoder() {
    let mut png = PNG.to_vec();
    png[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(picture_bytes(&png), &png[..]);
}
