#![allow(clippy::unwrap_used)]
//! Whose files wait when a disk does not answer.

use std::sync::mpsc::channel;

use super::*;

#[tokio::test]
async fn a_disk_that_hangs_holds_up_only_the_member_whose_file_it_is() {
    let places = Places::default();
    let hire = |n: usize| (format!("member-{n}"), 1);
    let (soon, late) = (Duration::from_millis(50), Duration::from_secs(20));
    let mut disks = Vec::new();
    for n in 0..READS {
        let (goes_on, hangs) = channel::<()>();
        disks.push(goes_on);
        let own = hire(n);
        let read = places.read(&own, soon, move || hangs.recv().is_ok());
        assert_eq!(read.await, None);
        let next = places.read(&own, soon, || ()).await;
        assert_eq!(next, None, "it waits for the same disk");
    }
    assert_eq!(places.read(&hire(READS), late, || 1).await, Some(1));

    disks.clear();
    assert_eq!(places.read(&hire(0), late, || 1).await, Some(1));
}
