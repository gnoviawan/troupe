//! Properties for the `/fs/raw` body stream (#3012, P1.3r), from 4bb1b6c9d (#2131): the HTTP
//! stack polls a body once more after it ends, and the unfused stream panicked on that poll.
//!
//! For any body length (around the chunk size especially), the chunks put back together are
//! the bytes, every chunk but the last is full and none is empty, every poll after the end
//! answers `None`, and the read slot is freed once the last chunk is out, or as soon as the
//! body is dropped part-way.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use proptest::prelude::*;
use tokio::sync::Semaphore;

use super::{body_holding, hold_slot, CHUNK_BYTES};

/// A body length: empty, around one to three chunk sizes, or anywhere below four chunks.
fn length() -> impl Strategy<Value = usize> {
    prop_oneof![
        1 => Just(0usize),
        4 => (1usize..=3, -2isize..=2).prop_map(|(chunks, off)| (chunks * CHUNK_BYTES).saturating_add_signed(off)),
        2 => 1usize..4 * CHUNK_BYTES,
    ]
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_body_streams_its_bytes_then_stays_ended(len in length(), extra_polls in 1usize..4) {
        let payload: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        runtime().block_on(async {
            let permits = Arc::new(Semaphore::new(1));
            let slot = hold_slot(permits.clone().acquire_owned().await.expect("a permit"), Duration::from_secs(120));
            let mut stream = body_holding(slot, payload.clone()).into_data_stream();
            let mut got = Vec::with_capacity(len);
            let mut sizes = Vec::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.expect("an infallible chunk");
                sizes.push(chunk.len());
                got.extend_from_slice(&chunk);
            }
            prop_assert!(got == payload, "{} bytes came back as {} bytes", len, got.len());
            prop_assert_eq!(sizes.len(), len.div_ceil(CHUNK_BYTES), "chunk count for {} bytes", len);
            if let Some((last, full)) = sizes.split_last() {
                prop_assert!(full.iter().all(|&size| size == CHUNK_BYTES), "{:?}", sizes);
                prop_assert!(*last > 0 && *last <= CHUNK_BYTES, "{:?}", sizes);
            }
            for _ in 0..extra_polls {
                prop_assert!(stream.next().await.is_none(), "a poll after the end of {} bytes", len);
            }
            prop_assert_eq!(permits.available_permits(), 1, "the slot is free once {} bytes are out", len);
            Ok(())
        })?;
    }

    /// Dropped after 0 to 4 chunks: every partial-consumption boundary of a body of up to four
    /// chunks.
    #[test]
    fn a_body_dropped_part_way_frees_its_slot(len in length(), taken in 0usize..5) {
        let payload = vec![7u8; len];
        runtime().block_on(async {
            let permits = Arc::new(Semaphore::new(1));
            let slot = hold_slot(permits.clone().acquire_owned().await.expect("a permit"), Duration::from_secs(120));
            let mut stream = body_holding(slot, payload).into_data_stream();
            let chunks = len.div_ceil(CHUNK_BYTES);
            for _ in 0..taken.min(chunks) {
                prop_assert!(stream.next().await.is_some());
            }
            // Mid-body the slot is still held.
            if taken < chunks {
                prop_assert_eq!(permits.available_permits(), 0, "{} of {} chunks out", taken, chunks);
            }
            drop(stream);
            prop_assert_eq!(permits.available_permits(), 1, "dropped after {} of {} chunks", taken, chunks);
            Ok(())
        })?;
    }
}
