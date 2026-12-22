//! The elapsed labels the tray and the tool cards share (`formatSubagentElapsed`).

use super::*;

#[test]
fn elapsed_reads_like_react() {
    assert_eq!(elapsed(4_200.0), "4s");
    assert_eq!(elapsed(187_000.0), "3m 07s");
    assert_eq!(elapsed(3_900_000.0), "1h 05m");
    assert_eq!(elapsed(-1.0), "0s");
}
