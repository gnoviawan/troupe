//! Properties for the bounded agent stdout reader (#3012, P1.3u), from 215da3eac (#1598): an
//! agent that writes one huge line, or never a newline, must not make Troupe buffer without
//! bound, and below the cap the reader splits lines exactly like `AsyncBufReadExt::lines`.
//!
//! The oracle is `futures`' own `lines()`, run on the same bytes. Input is generated from
//! pieces (text, `\r`, `\n`, `\r\n`, invalid UTF-8) and read through a `BufReader` of 1 to 8
//! bytes, so lines and terminators split across buffer fills in every way.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use futures::io::{AsyncBufReadExt as _, AsyncRead, BufReader, Cursor};
use futures::StreamExt as _;
use proptest::prelude::*;
use proptest::sample::select;

use super::bounded_lines::bounded_lines;

const PIECES: [&[u8]; 9] = [
    b"a",
    b"{\"id\":1}",
    b"\xc3\xa9",
    b" ",
    b"\n",
    b"\r\n",
    b"\r",
    b"\xff",
    b"\xc3",
];

fn input() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(select(&PIECES[..]), 0..24).prop_map(|pieces| pieces.concat())
}

/// Each item as the text it carries, or the kind of error.
fn outcomes(items: Vec<std::io::Result<String>>) -> Vec<Result<String, std::io::ErrorKind>> {
    items
        .into_iter()
        .map(|item| item.map_err(|error| error.kind()))
        .collect()
}

/// The input as a reader that counts the bytes pulled from it.
struct Counting {
    inner: Cursor<Vec<u8>>,
    pulled: Arc<AtomicUsize>,
}

impl AsyncRead for Counting {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        let read = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(n)) = read {
            this.pulled.fetch_add(n, Ordering::SeqCst);
        }
        read
    }
}

/// The reader's items, and how many input bytes it pulled to produce them.
fn bounded_pulling(
    input: &[u8],
    capacity: usize,
    max: usize,
) -> (Vec<Result<String, std::io::ErrorKind>>, usize) {
    let pulled = Arc::new(AtomicUsize::new(0));
    let reader = BufReader::with_capacity(
        capacity,
        Counting {
            inner: Cursor::new(input.to_vec()),
            pulled: pulled.clone(),
        },
    );
    let items = outcomes(futures::executor::block_on(
        bounded_lines(reader, max).collect(),
    ));
    (items, pulled.load(Ordering::SeqCst))
}

fn bounded(input: &[u8], capacity: usize, max: usize) -> Vec<Result<String, std::io::ErrorKind>> {
    let reader = BufReader::with_capacity(capacity, Cursor::new(input.to_vec()));
    outcomes(futures::executor::block_on(
        bounded_lines(reader, max).collect(),
    ))
}

fn lines(input: &[u8], capacity: usize) -> Vec<Result<String, std::io::ErrorKind>> {
    let reader = BufReader::with_capacity(capacity, Cursor::new(input.to_vec()));
    outcomes(futures::executor::block_on(reader.lines().collect()))
}

/// The length the cap applies to: a line's bytes before its `\n` (a `\r` counts).
fn line_lengths(input: &[u8]) -> Vec<usize> {
    let mut lengths: Vec<usize> = input
        .split(|&byte| byte == b'\n')
        .map(<[u8]>::len)
        .collect();
    // A trailing `\n` ends the last line; it does not start an empty one.
    if input.last() == Some(&b'\n') || input.is_empty() {
        lengths.pop();
    }
    lengths
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// With every line within the cap, the reader yields exactly what `lines()` yields, however
    /// the bytes arrive.
    #[test]
    fn under_the_cap_the_reader_splits_lines_like_async_lines(input in input(), capacity in 1usize..9) {
        let max = line_lengths(&input).into_iter().max().unwrap_or(0);
        prop_assert_eq!(bounded(&input, capacity, max), lines(&input, capacity), "{:?}", String::from_utf8_lossy(&input));
    }

    /// A line over the cap ends the stream with one `InvalidData` error, after exactly the lines
    /// before it; nothing of the long line is yielded, and no more of it is read than the cap
    /// plus one buffer fill.
    #[test]
    fn a_line_over_the_cap_ends_the_stream_after_the_lines_before_it(
        input in input(),
        capacity in 1usize..9,
        cut in any::<proptest::sample::Index>(),
    ) {
        let lengths = line_lengths(&input);
        let longest = lengths.iter().copied().max().unwrap_or(0);
        prop_assume!(longest > 0);
        let max = cut.index(longest);
        let first_over = lengths.iter().position(|&len| len > max).expect("a line over the cap");
        let mut expected: Vec<_> = lines(&input, capacity).into_iter().take(first_over).collect();
        expected.push(Err(std::io::ErrorKind::InvalidData));
        let (items, pulled) = bounded_pulling(&input, capacity, max);
        prop_assert_eq!(items, expected, "cap {} on {:?}", max, String::from_utf8_lossy(&input));
        // The over-cap line starts after the earlier lines and their `\n`s.
        let start: usize = lengths[..first_over].iter().sum::<usize>() + first_over;
        prop_assert!(pulled <= start + max + capacity, "pulled {} bytes; the long line starts at {}, cap {}, buffer {}", pulled, start, max, capacity);
    }
}

/// One production-scale case: a 1 MiB cap read through `BufReader`'s default buffer. A line
/// exactly at the cap passes; one longer than the cap plus two buffers fails after reading at
/// most the cap plus one buffer fill, so a reader that waits for the newline would fail. The properties above use tiny lines and buffers; the logic does not
/// depend on size, and this checks that at scale.
#[test]
fn a_production_scale_line_is_capped_like_a_small_one() {
    const CAP: usize = 1024 * 1024;
    let at_cap = [vec![b'x'; CAP], b"\nnext\n".to_vec()].concat();
    let reader = BufReader::new(Cursor::new(at_cap));
    let items = outcomes(futures::executor::block_on(
        bounded_lines(reader, CAP).collect(),
    ));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].as_ref().map(String::len), Ok(CAP));
    assert_eq!(items[1], Ok("next".to_owned()));

    let default_buffer = 8 * 1024;
    let over = [
        vec![b'x'; CAP + 3 + 2 * default_buffer],
        b"\nnext\n".to_vec(),
    ]
    .concat();
    let pulled = Arc::new(AtomicUsize::new(0));
    let reader = BufReader::new(Counting {
        inner: Cursor::new(over),
        pulled: pulled.clone(),
    });
    let items = outcomes(futures::executor::block_on(
        bounded_lines(reader, CAP).collect(),
    ));
    assert_eq!(items, vec![Err(std::io::ErrorKind::InvalidData)]);
    assert!(
        pulled.load(Ordering::SeqCst) <= CAP + default_buffer,
        "pulled {}",
        pulled.load(Ordering::SeqCst)
    );
}
