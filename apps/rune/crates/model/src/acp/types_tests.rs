use super::{Compaction, OpencodeNotice};

#[test]
fn the_opencode_line_prefers_retry_over_compaction() {
    let line = |compaction, retry_attempt| OpencodeNotice { compaction, retry_attempt }.status_line();
    assert_eq!(line(Some(Compaction::Started), Some(2.0)).as_deref(), Some("Retrying, attempt 2"));
    assert_eq!(line(Some(Compaction::Started), None).as_deref(), Some("Compacting context"));
    assert_eq!(line(Some(Compaction::Failed), None).as_deref(), Some("Compaction failed"));
    assert_eq!(line(None, None), None);
}
