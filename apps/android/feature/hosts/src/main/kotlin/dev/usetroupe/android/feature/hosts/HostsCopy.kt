package dev.usetroupe.android.feature.hosts



/**
 * Every user-visible string of the hosts and Connect unit, verbatim from the PWA.
 *
 * Sources, so a string can be checked without hunting:
 * - `src/renderer/components/settings/remote-access/remote-access-copy.ts` (the `REMOTE_ACCESS_COPY`
 *   table; keys in brackets below, same keys as the PWA)
 * - `src/renderer/components/WebTokenGateScreen.tsx` (gate body copy)
 * - `src/renderer/components/HostSwitcher.tsx` and `components/HostSwitcherRow.tsx` (picker)
 * - `src/renderer/components/OfflineHostScreen.tsx` and `components/OfflineHostChats.tsx` (offline)
 * - `src/renderer/hooks/device-trust-helpers.ts` (`DEVICE_TRUST_COPY`) and
 *   `src/renderer/components/DevicePendingScreen.tsx`, `components/RemotePolicyOffScreen.tsx`
 * - `src/renderer/components/chat/AgentChatPanel.tsx` (transport pill)
 * - `src/renderer/components/DeviceChangesBanner.tsx` + `lib/device-changes-request.ts`
 *
 * Placeholders are `{name}` / `{host}` / `{code}` / `{login}` / `{rel}` / `{n}` / `{device}` and are
 * filled by [fill]. Unknown placeholders stay as written, like the PWA's `fillCopy`.
 */
object HostsCopy {
    // --- Connect sign-in gate -------------------------------------------------
    /** `remote-access-copy.ts` `direct.title`. */
    const val GATE_DIRECT_TITLE = "Open {name}"

    /** `WebTokenGateScreen.tsx:87,119,140,147,149`. */
    const val ERROR_CONNECT_SIGN_IN = "Could not sign in to Troupe Connect."
    const val ERROR_CONNECT_UNREACHABLE = "Could not reach Troupe Connect. Try again."

    // --- Host picker ----------------------------------------------------------
    /** `shared/remote-access/status.ts:55-59`. */
    const val STATUS_ONLINE = "Online"
    const val STATUS_CONNECTING = "Connecting"
    const val STATUS_OFFLINE = "Offline"
    const val STATUS_NEEDS_YOU = "Needs you"
    const val STATUS_NOT_SET_UP = "Not set up"
    const val STATUS_LINK_LOST = "Link lost"
    const val STATUS_OFF = "Off"

    /** Android only: the diagnostics row of the computers. */
    const val COPY_CONNECTION_LOG = "Copy connection log"

    /** `HostSwitcher.tsx:581`. */
    const val ERROR_INVALID_ADDRESS = "Enter a valid http:// or https:// address or a pairing link."

    /** `HostSwitcher.tsx:484,490,511,558`. */
    const val ERROR_ENTER_HOST_NAME = "Enter a name."
    const val ERROR_RENAME = "Could not rename this computer."
    const val ERROR_ARCHIVE = "Could not archive or bring back this computer."
    const val ERROR_REMOVE =
        "Could not remove this computer. It was kept, so you can try again."

    // --- Add host paths (Android screens; the PWA's add form is the address path) ----
    /** `apps/rune/crates/app/src/relay_pairing.rs:25-30` (shared with the PWA's link parser copy). */
    const val ERROR_PAIRING_LINK_DAMAGED =
        "This pairing link is damaged. Ask for a new pairing code on the other computer."
    const val ERROR_PAIRING_LINK_UNTRUSTED =
        "This pairing link uses a Troupe Connect server this app does not trust. Ask for a new pairing code on the other computer."

    // --- Offline host ---------------------------------------------------------
    /** `OfflineHostChats.tsx:139,146,160,171,175,210,218`. */
    const val NO_SAVED_MESSAGES = "No saved messages."
    const val YOU = "You"
    const val AGENT = "Agent"
    const val LOADING_SAVED_CHATS = "Loading saved chats…"
    const val NO_SAVED_CHATS = "No saved chats on this phone."

    // --- Connection banners ---------------------------------------------------
    /** `DeviceChangesBanner.tsx:55,77` + `remote-access-copy.ts`. */
    const val CHANGES_REQUESTED =
        "View only for now · approve this code on another device to make changes"

    /** `hooks/device-trust-helpers.ts` `formatChangesStatusLine`. */
    const val CHANGES_AVAILABLE = "View only on {host}"
    const val CHANGES_ASKING = "Asking {host}…"
    const val CHANGES_DENIED = "{host} said no for now. Try again in a few minutes."
    const val CHANGES_TOO_SOON = "Wait a minute, then try again."
    const val CHANGES_HOST_VIEW_ONLY =
        "{host} lets devices view only. Change it on {host} in Settings > Remote access."
    const val CHANGES_ADMIN_VIEW_ONLY = "Limited to view-only by your administrator"
    const val CHANGES_BUSY = "Too many devices are waiting for {host}. Try again later."
    const val CHANGES_FAILED = "Couldn't ask. Try again."
    const val CHANGES_APPROVED = "You can make changes on {host} now."
    const val THIS_COMPUTER = "this computer"

    /** Fill `{placeholder}`s. Unknown placeholders stay as written (`fillCopy`). */
    fun fill(template: String, vars: Map<String, String> = emptyMap()): String =
        Regex("\\{(\\w+)\\}").replace(template) { match ->
            vars[match.groupValues[1]] ?: match.value
        }
}
