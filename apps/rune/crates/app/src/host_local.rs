//! Whether the server this window talks to runs on this machine. Desktop-native features that
//! hand the server a local path (attached files, "Open with External App", "Show in File
//! Manager") only make sense then. React gates them with `isTauriContext()`, where the server
//! is always local; Rune's desktop can also be connected to a remote host.

use model::remote_cache::LOCAL_HOST_ID;

use crate::State;

impl State {
    /// True only on the desktop while the active host is the local supervised `troupe-server`.
    /// Always false on the web, whose page may be served by any host. The flag it reads is
    /// rewritten by every host switch (`reload_for_host`), so it follows the active host.
    pub(crate) fn host_is_local(&self) -> bool {
        cfg!(not(target_arch = "wasm32"))
            && self.host_switcher.is_local_supervised
            && self.host_switcher.active_host_id == LOCAL_HOST_ID
    }
}
