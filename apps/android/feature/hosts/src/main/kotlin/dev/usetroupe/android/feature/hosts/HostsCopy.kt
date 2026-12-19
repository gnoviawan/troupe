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
 * - `src/renderer/components/onboarding/` (`Onboarding.tsx`, `OnboardingFrame.tsx`, `WelcomeStep.tsx`,
 *   `AgentsStep.tsx`, `AgentSetupRow.tsx`, `ProjectStep.tsx`) — first run
 *
 * Placeholders are `{name}` / `{host}` / `{code}` / `{login}` / `{rel}` / `{n}` / `{device}` and are
 * filled by [fill]. Unknown placeholders stay as written, like the PWA's `fillCopy`.
 */
object HostsCopy {
    // --- Connect sign-in gate -------------------------------------------------
    /** `WebTokenGateScreen.tsx:167` (hosted). */
    const val GATE_HOSTED_TITLE = "Sign in to Troupe Connect"

    /** `WebTokenGateScreen.tsx:169`. */
    const val GATE_HOSTED_BODY =
        "Open your linked computers and GitHub repositories without pasting a server token."

    /** `remote-access-copy.ts` `direct.title`. */
    const val GATE_DIRECT_TITLE = "Open {name}"

    /** `remote-access-copy.ts` `direct.body`. */
    const val GATE_DIRECT_BODY =
        "This page is your Troupe server. Sign in with Troupe Connect to open it, or use its access token below."

    /** `WebTokenGateScreen.tsx:193` / `remote-access-copy.ts` `direct.signIn`. */
    const val SIGN_IN_GITHUB = "Sign in with GitHub"
    const val SIGN_IN_CONNECT = "Sign in with Troupe Connect"

    /** `WebTokenGateScreen.tsx:196` / `remote-access-copy.ts` `direct.signingIn`. */
    const val SIGNING_IN = "Signing in…"

    /** `remote-access-copy.ts` `account.signingIn`. */
    const val FINISH_SIGNING_IN = "Finish signing in in your browser…"

    /** `remote-access-copy.ts` `account.continueToGithub`. */
    const val CONTINUE_TO_GITHUB = "Continue to GitHub"

    /** `remote-access-copy.ts` `account.cancel`. */
    const val CANCEL = "Cancel"

    /** `WebTokenGateScreen.tsx:223`. */
    const val OR = "or"

    /** `WebTokenGateScreen.tsx:236`. */
    const val TOKEN_TITLE = "Server access token required"

    /** `WebTokenGateScreen.tsx:239-240`. */
    const val TOKEN_BODY =
        "This Troupe server requires a token. Paste the token from your bootstrap link or server console."

    /** `WebTokenGateScreen.tsx:252-253`. */
    const val TOKEN_PLACEHOLDER = "Paste token"
    const val TOKEN_LABEL = "Access token"

    /** `WebTokenGateScreen.tsx:269`. */
    const val CONTINUE = "Continue"
    const val VERIFYING = "Verifying…"

    /** `WebTokenGateScreen.tsx:87,119,140,147,149`. */
    const val ERROR_CONNECT_SIGN_IN = "Could not sign in to Troupe Connect."
    const val ERROR_CONNECT_UNREACHABLE = "Could not reach Troupe Connect. Try again."
    const val ERROR_TOKEN_EMPTY = "Enter the access token from your server."
    const val ERROR_TOKEN_INVALID = "Invalid token — check and try again."
    const val ERROR_SERVER_UNREACHABLE = "Could not reach the server. Try again."

    // --- Host picker ----------------------------------------------------------
    /** `remote-access-copy.ts` `picker.title`. */
    const val PICKER_TITLE = "Computers"

    /** `remote-access-copy.ts` `picker.thisWindow`. */
    const val PICKER_THIS_WINDOW = "This window"

    /** `remote-access-copy.ts` `thisComputer.tag`. */
    const val PICKER_THIS_COMPUTER = "This computer"

    /** `remote-access-copy.ts` `computers.lock`. */
    const val LOCK_LABEL = "End-to-end encrypted only"

    /** `remote-access-copy.ts` `devices.lastSeen`. */
    const val LAST_SEEN = "Last seen {rel}"

    /** `shared/remote-access/status.ts:55-59`. */
    const val STATUS_ONLINE = "Online"
    const val STATUS_CONNECTING = "Connecting"
    const val STATUS_OFFLINE = "Offline"
    const val STATUS_NEEDS_YOU = "Needs you"
    const val STATUS_NOT_SET_UP = "Not set up"
    const val STATUS_LINK_LOST = "Link lost"
    const val STATUS_OFF = "Off"

    /** `HostSwitcherRow.tsx:73`. */
    const val HOST_SAVED = "Saved"

    /** `HostSwitcher.tsx:732`. */
    const val ARCHIVED_GROUP = "Archived (local only)"

    /** `HostSwitcher.tsx:747`. */
    const val ADD_HOST = "Add host"

    /** `HostSwitcher.tsx:753`. */
    const val ADD_HOST_HINT = "Paste a pairing link or server address from another Troupe host."

    /** `HostSwitcher.tsx:759-760`. */
    const val ADD_HOST_PLACEHOLDER = "https://host.example.com/#pair=…"
    const val ADD_HOST_FIELD_LABEL = "Host pairing link or address"

    /** `HostSwitcher.tsx:779`. */
    const val SERVER_QR_SETTINGS = "Server QR & settings"

    /** `HostSwitcher.tsx:785`. */
    const val CONNECT = "Connect"

    /** `remote-access-copy.ts` `popover.settings`. */
    const val REMOTE_ACCESS_SETTINGS = "Remote access settings"

    /** Android only: the diagnostics row under Remote access settings. */
    const val COPY_CONNECTION_LOG = "Copy connection log"
    const val CONNECTION_LOG_COPIED = "Connection log copied"

    /** Android only: the action a screen reader announces on a host row. */
    const val OPEN_HOST_ARIA = "Open {name}"

    /** `HostSwitcher.tsx:581`. */
    const val ERROR_INVALID_ADDRESS = "Enter a valid http:// or https:// host or pairing link."

    /** `HostSwitcher.tsx:484,490,511,558`. */
    const val ERROR_ENTER_HOST_NAME = "Enter a host name."
    const val ERROR_RENAME = "Could not rename this host."
    const val ERROR_ARCHIVE = "Could not update archive state for this host."
    const val ERROR_REMOVE =
        "Could not remove this host. The host was kept so you can try again."

    /** `HostSwitcher.tsx:807-817`. */
    const val REMOVE_TITLE = "Remove host"
    const val REMOVE_MESSAGE =
        "Remove \"{name}\" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected."
    const val REMOVE = "Remove"

    /** `HostSwitcherRow.tsx:225,233-235,247`. */
    const val RENAME = "Rename"
    const val RENAME_HOST_ARIA = "Rename {name}"
    const val ARCHIVE = "Archive"
    const val UNARCHIVE = "Unarchive"

    // --- Add host paths (Android screens; the PWA's add form is the address path) ----
    /** `HostSwitcher.tsx:747-787` grouped as three choices on a phone. */
    const val ADD_HOST_TITLE = "Add host"
    const val ADD_HOST_CHOOSE_HINT = "Choose how to connect to another computer."
    const val ADD_SCAN_TITLE = "Scan QR code"
    const val ADD_SCAN_SUBTITLE = "Use the pairing code shown on the other computer."
    const val ADD_CODE_TITLE = "Enter pairing code"
    const val ADD_CODE_SUBTITLE = "Type the code shown on the other computer."
    const val ADD_ADDRESS_TITLE = "Enter address"
    const val ADD_ADDRESS_SUBTITLE = "A Troupe address such as https://box.example.com."

    /** `apps/rune/crates/app/src/relay_pairing.rs:25-30` (shared with the PWA's link parser copy). */
    const val ERROR_PAIRING_LINK_DAMAGED =
        "This pairing link is damaged. Ask for a new pairing code on the other computer."
    const val ERROR_PAIRING_LINK_UNTRUSTED =
        "This pairing link uses a Troupe Connect server this app does not trust. Ask for a new pairing code on the other computer."

    /** `src-tauri/src/web/ws/pairing.rs:51-63` error codes, worded for the phone. */
    const val ERROR_PAIRING_EXPIRED =
        "That code expired. Ask for a new pairing code on the other computer."
    const val ERROR_PAIRING_CONSUMED =
        "That code was already used. Ask for a new pairing code on the other computer."
    const val ERROR_PAIRING_RATE_LIMITED = "Too many attempts. Wait a minute, then try again."

    const val PAIRING_CODE_LABEL = "Pairing code"
    const val PAIRING_CODE_HINT = "Paste the code shown on the other computer."
    const val PAIRING_CODE_PLACEHOLDER = "Paste pairing code"
    const val PAIRING_ADDRESS_LABEL = "Server address"
    const val PAIRING_ADDRESS_PLACEHOLDER = "https://box.example.com"

    // --- Scan QR --------------------------------------------------------------
    const val SCAN_TITLE = "Scan QR code"
    const val SCAN_HINT = "Point the camera at the pairing code on the other computer."
    const val CAMERA_RATIONALE_TITLE = "Camera access"
    const val CAMERA_RATIONALE_BODY =
        "Troupe uses the camera only to scan a pairing QR code. Nothing is recorded or uploaded."
    const val CAMERA_ALLOW = "Allow camera"
    const val CAMERA_NOT_NOW = "Not now"
    const val CAMERA_DENIED_BODY =
        "Camera access is off. Turn it on in Settings to scan a QR code, or enter the code instead."
    const val CAMERA_OPEN_SETTINGS = "Open settings"
    const val SCAN_ENTER_CODE_INSTEAD = "Enter a code instead"
    const val SCAN_QR_INSTEAD = "Scan a QR code instead"
    const val FLASHLIGHT = "Flashlight"

    // --- Device pending / rejected -------------------------------------------
    /** `DEVICE_TRUST_COPY.waitingTitle` / `waitingDescription`. */
    const val WAITING_TITLE = "Waiting for approval"
    const val WAITING_BODY = "Confirm this code matches on a trusted device, then approve access."

    /** `DevicePendingScreen.tsx:86`. */
    const val APPROVAL_CODE_LABEL = "Approval code"

    /** `DevicePendingScreen.tsx:108`. */
    const val CANCELLING = "Cancelling…"

    /** `DEVICE_TRUST_COPY.rejectedTitle` / `rejectedDescription`. */
    const val REJECTED_TITLE = "This device was not approved"
    const val REJECTED_BODY =
        "This pairing request was rejected. Ask a trusted device for a new pairing code to try again."

    const val PAIR_AGAIN = "Pair again"
    const val CLEARING = "Clearing…"

    /** `hooks/device-trust-helpers.ts` `cancelPendingError`. */
    const val ERROR_CANCEL_PENDING =
        "Could not clear the pending device credential. Try again."

    // --- Remote policy off ----------------------------------------------------
    /** `DEVICE_TRUST_COPY.adminOff`. */
    const val POLICY_OFF_TITLE = "Turned off by your administrator"

    /** `RemotePolicyOffScreen.tsx:41-44`. */
    const val POLICY_OFF_BODY =
        "Remote access to this server is disabled by administrator policy. Try again once access is restored."

    /** `RemotePolicyOffScreen.tsx:51-61`. */
    const val TRY_AGAIN = "Try again"
    const val CHECKING = "Checking…"

    // --- Offline host ---------------------------------------------------------
    /** `OfflineHostScreen.tsx:150`. */
    const val OFFLINE_SUBTITLE = "Switch to another host or read chats saved on this device."

    /** `lib/host-management.ts:20`. */
    const val OFFLINE_SAVED_CHATS = "Offline - showing saved chats"

    /** `OfflineHostChats.tsx:95-99`. */
    const val RECONNECTING = "Reconnecting…"
    const val NEEDS_PAIRING =
        "{host} no longer accepts this device's key. Pair again to connect with a new one."
    const val UNREACHABLE = "{host} is currently unreachable."

    /** `remote-access-copy.ts` `devices.legacy.pairAgain`. */
    const val RECONNECT = "Reconnect"

    /** `OfflineHostChats.tsx:139,146,160,171,175,210,218`. */
    const val BACK = "Back"
    const val NO_SAVED_MESSAGES = "No saved messages."
    const val YOU = "You"
    const val AGENT = "Agent"
    const val LOADING_SAVED_CHATS = "Loading saved chats…"
    const val NO_SAVED_CHATS = "No saved chats cached on this device."
    const val ARCHIVE_LOCAL_NOTE = "Archive is local to this device only."
    const val ERROR_ARCHIVE_STATE = "Could not update archive state for this host."

    /** `OfflineHostChats.tsx:78,178`. */
    const val SAVED_CHATS_FOR = "Saved chats for {host}"
    const val CACHED_CHATS = "Cached chats"

    // --- Connection banners ---------------------------------------------------
    /** `AgentChatPanel.tsx:988-1003`. */
    const val TRANSPORT_RECONNECTING = "Reconnecting…"
    const val TRANSPORT_HOST_OFFLINE = "Host offline"

    /** `AgentChatPanel.tsx:960-970`. */
    const val RESUMING_CHAT = "Resuming chat…"

    /** `DeviceChangesBanner.tsx:55,77` + `remote-access-copy.ts`. */
    const val CHANGES_REQUESTED =
        "View only for now · approve this code on another device to make changes"
    const val CHANGES_HEADLESS = "Or run `troupe-server devices approve --code {code}` on the computer."
    const val MAKE_CHANGES = "Make changes"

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

    // --- First run (onboarding) ----------------------------------------------
    /** `WelcomeStep.tsx:54,57-58`. */
    const val WELCOME_TITLE = "Welcome to Troupe"
    const val WELCOME_BODY =
        "Run Claude Code, Codex and other coding agents side by side, in your own projects. Setup takes about a minute."

    /** `WelcomeStep.tsx:10-12,77,81`. */
    const val WELCOME_STEP_1 = "Check the agents on this computer"
    const val WELCOME_STEP_2 = "Pick a project folder"
    const val WELCOME_STEP_3 = "Send your first message"
    const val APPEARANCE = "Appearance"
    const val APPEARANCE_DARK = "Dark"
    const val APPEARANCE_LIGHT = "Light"
    const val GET_STARTED = "Get started"

    /** `OnboardingFrame.tsx:70`. */
    const val STEP_LINE = "Step {n} of 3"

    /** `AgentsStep.tsx:67-68,104,117,127,135-137,79,87,97`. */
    const val AGENTS_TITLE = "Check your agents"
    const val AGENTS_BODY =
        "Troupe runs the coding agents you already use. Pick the one new chats start with. You can add more later."
    const val AGENTS_LOOKING = "Looking for agents…"
    const val AGENTS_FOUND = "Found {n} ready on this computer"
    const val AGENTS_CHECK_AGAIN = "Check again"
    const val AGENTS_SHOW_FEWER = "Show fewer agents"
    const val AGENTS_SHOW_ALL = "Show all {n} agents"
    const val AGENTS_LOADING_ROW = "Looking for agents on this computer"
    const val AGENTS_CHECKING = "Checking…"
    const val AGENTS_NONE_READY = "Install or sign in to one agent to continue"
    const val AGENTS_SET_UP_LATER = "Set up later"
    const val AGENTS_CONTINUE = "Continue"
    const val AGENTS_CONTINUE_WITH = "Continue with {agent}"

    /** `AgentSetupRow.tsx:39-48`. */
    const val AGENT_READY = "Ready"
    const val AGENT_NEEDS_SIGN_IN = "Needs sign-in"
    const val AGENT_NOT_INSTALLED = "Not installed"
    const val AGENT_NEEDS_UV = "Needs uv"
    const val AGENT_NEEDS_NODE = "Needs Node.js"
    const val AGENT_NOT_AVAILABLE = "Not available here"

    /** `AgentSetupRow.tsx:63-83,130,165,189,195,208-209,221`. */
    const val AGENT_INSTALL = "Install"
    const val AGENT_SIGN_IN = "Sign in"
    const val AGENT_INSTALLING = "Installing…"
    const val AGENT_WAITING_BROWSER = "Waiting for browser…"
    const val AGENT_HOW_TO_INSTALL = "How to install"
    const val AGENT_GET_RUNTIME = "Get {runtime}"

    /** `ProjectStep.tsx:113-114,168,171,186,189,135,143,70`. */
    const val PROJECT_TITLE = "Where should agents work?"
    const val PROJECT_BODY =
        "Pick a folder. Agents start in it, and every chat shows what changed."
    const val PROJECT_OPEN_FOLDER = "Open a folder"
    const val PROJECT_OPEN_SUBTITLE = "A project already on this computer"
    const val PROJECT_CREATE = "Create a new project"
    const val PROJECT_CREATE_SUBTITLE = "An empty folder or a template, with Git"
    const val PROJECT_SKIP = "Skip for now"
    const val PROJECT_SKIP_LONG = "Skip, chat without a project"
    const val PROJECT_CHANGE = "Change"
    const val BACK_LABEL = "Back"

    /** `ProjectStep.tsx:102`. */
    const val ERROR_OPEN_FOLDER = "Could not open the folder"

    // --- Boot loading ---------------------------------------------------------
    /** `WorkspaceLoadingScreen.tsx:12-15`. */
    const val LOADING = "Loading..."

    /** Fill `{placeholder}`s. Unknown placeholders stay as written (`fillCopy`). */
    fun fill(template: String, vars: Map<String, String> = emptyMap()): String =
        Regex("\\{(\\w+)\\}").replace(template) { match ->
            vars[match.groupValues[1]] ?: match.value
        }
}
