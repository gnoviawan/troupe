//! The unsupported-file view's Show in File Manager is the explorer's reveal, so it follows the
//! same gate: the desktop shell set the openers and the active host is this machine
//! (`isTauriContext()` in React). A missing file never has it (`reason !== 'missing'`).

use model::editor::Event;

use crate::State;
use crate::tests::{present, read_reply, runtime_with, showing_alpha};

const PATH: &str = "/w/alpha/blob.bin";

fn shown(local: bool, code: &str) -> bool {
    // The openers are set once per process: install the counting ones the explorer's tests read,
    // so test order cannot leave a no-op in their place.
    crate::explorer_host_tests::install_openers();
    // Alpha shown with its workspace record and terminals read.
    let mut s: State = showing_alpha();
    s.apply(read_reply(8, serde_json::Value::Null));
    s.apply(read_reply(9, serde_json::Value::Null));
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = local;
    s.open_file(PATH);
    s.session.editors.step(Event::Loaded { path: PATH.to_owned(), result: Err((code.to_owned(), "gone".to_owned())) });
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "editor-copy-path"), "Copy Path is always there");
    present(&rt, "editor-reveal")
}

#[test]
fn show_in_file_manager_needs_a_local_host_and_a_file_that_exists() {
    assert!(shown(true, "BINARY_FILE"), "desktop, local host");
    assert!(!shown(false, "BINARY_FILE"), "a remote host's file is not on this machine");
    assert!(!shown(true, "NOT_FOUND"), "a missing file has nothing to show");
}
