//! The part of a picture file that is the picture.

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `bytes` without whatever follows a PNG's `IEND` chunk. Rune's decoder refuses such a file,
/// while browsers show it, and some tools do add data there. Anything that is not a complete
/// PNG comes back whole, for the decoder to judge.
pub fn picture_bytes(bytes: &[u8]) -> &[u8] {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return bytes;
    }
    let mut at = PNG_SIGNATURE.len();
    // A chunk is a big-endian length, a four byte name, the data and a four byte checksum.
    while let Some(&[a, b, c, d, ref name @ ..]) = bytes.get(at..).and_then(|rest| rest.first_chunk::<8>()) {
        let next = usize::try_from(u32::from_be_bytes([a, b, c, d])).ok().and_then(|len| at.checked_add(len)?.checked_add(12));
        let Some(next) = next else { return bytes };
        if name == b"IEND" {
            return bytes.get(..next).unwrap_or(bytes);
        }
        at = next;
    }
    bytes
}

#[cfg(test)]
#[path = "picture_bytes_tests.rs"]
mod tests;
