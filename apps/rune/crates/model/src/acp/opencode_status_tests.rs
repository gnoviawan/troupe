//! `opencodeStatusLine`: a retry wins over compaction, and a cleared notice says nothing.

use super::{Compaction, OpencodeNotice};

fn notice(compaction: Option<Compaction>, retry_attempt: Option<f64>) -> OpencodeNotice {
    OpencodeNotice { compaction, retry_attempt }
}

#[test]
fn the_status_line_names_a_retry_before_compaction() {
    assert_eq!(notice(Some(Compaction::Started), Some(2.0)).status_line().as_deref(), Some("Retrying, attempt 2"));
    assert_eq!(notice(None, Some(1.5)).status_line().as_deref(), Some("Retrying, attempt 1.5"));
    assert_eq!(notice(Some(Compaction::Started), None).status_line().as_deref(), Some("Compacting context"));
    assert_eq!(notice(Some(Compaction::Failed), None).status_line().as_deref(), Some("Compaction failed"));
    assert_eq!(notice(None, None).status_line(), None);
}
