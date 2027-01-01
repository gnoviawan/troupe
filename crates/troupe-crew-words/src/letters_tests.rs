use super::wide;

fn little(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn big(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// What `bytes` say when they are read as they were found. None when they are no such text.
fn read(bytes: &[u8]) -> Option<String> {
    let (pair, text) = wide(bytes)?;
    let units: Vec<u16> = text.chunks_exact(2).map(|two| pair([two[0], two[1]])).collect();
    Some(String::from_utf16_lossy(&units))
}

#[test]
fn a_text_with_two_bytes_for_each_letter_is_found_with_and_without_its_mark() {
    for text in ["Café;4\r\nPak Budi;6", "Поставка в пятницу, 14 мешков", "Hi"] {
        for (mark, bytes) in [([0xff, 0xfe], little(text)), ([0xfe, 0xff], big(text))] {
            assert_eq!(read(&bytes).as_deref(), Some(text));
            assert_eq!(read(&[&mark[..], &bytes].concat()).as_deref(), Some(text));
        }
    }
    // Where the look ends, a letter of four bytes is cut in two.
    let long = format!("{}😀 and more", "a".repeat(511));
    assert_eq!(read(&little(&long)).as_deref(), Some(long.as_str()));
}

#[test]
fn no_other_file_is_taken_for_one() {
    let others: [&[u8]; 8] = [
        b"",
        b"a",
        b"Hello, Pak Budi",
        b"Hello, Pak Budi\0",
        b"PK\x03\x04\x14\0\x06\0\x08\0",
        b"MZ\x90\0\x03\0\x04\0",
        b"\0\0\x01\0\x01\0\x20\x20",
        &[0; 64],
    ];
    for (n, bytes) in others.into_iter().enumerate() {
        assert_eq!(read(bytes), None, "file {n}");
    }
}
