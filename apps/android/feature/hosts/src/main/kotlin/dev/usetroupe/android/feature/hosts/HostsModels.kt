package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Immutable

/**
 * Plain immutable UiState and Event types for the hosts and Connect unit.
 *
 * Nothing here touches the network, the database or a Flow: a later wiring unit maps the session
 * layer (saved hosts, the Connect session, the device-trust gate, the connection channel, the
 * offline chat cache) onto these types and executes the events. Fakes for previews and screenshots
 * live in [HostsFakes].
 */

/** `shared/remote-access/status.ts:55-59`: one status vocabulary, one word per host. */
enum class HostStatusWord { Online, Connecting, Offline, NeedsYou, NotSetUp, LinkLost, Off }

/** `shared/remote-access/status.ts:65-69`: the lamp beside the word. */
enum class HostLamp { Connection, Spinner, Muted, Warning, Success, None }

/** `HostSwitcherRow.tsx`: the one tag a row can carry. */
enum class HostTag { ThisComputer, ThisWindow }

/**
 * One saved or fleet computer (`components/HostSwitcherRow.tsx`).
 *
 * @param lastSeenLabel the PWA's relative time (`5m`, `2h`), shown on an offline row
 * @param routeLabel how the phone reaches it (`Troupe Connect`, `Same Wi-Fi`, a URL). Shown after
 *   the status word, never as the status: `connect-ux/spec.md` section 5.2
 * @param statusDetail why a connecting or failed host is not online yet (`Relay refused (503)`);
 *   when set it follows the status word in place of the route
 */
@Immutable
data class HostRowUi(
    val id: String,
    val name: String,
    val status: HostStatusWord = HostStatusWord.Offline,
    val lastSeenLabel: String? = null,
    val e2eeOnly: Boolean = false,
    val routeLabel: String? = null,
    val tag: HostTag? = null,
    val archived: Boolean = false,
    val isActive: Boolean = false,
    val needsPairing: Boolean = false,
    val statusDetail: String? = null,
)

// ---------------------------------------------------------------------------------------------
// Host picker (`components/HostSwitcher.tsx`)
// ---------------------------------------------------------------------------------------------

@Immutable
data class HostPickerUiState(
    val hosts: List<HostRowUi> = emptyList(),
    val archived: List<HostRowUi> = emptyList(),
    val activeLabel: String? = null,
    val loading: Boolean = false,
    val error: String? = null,
    /** The offline panel the PWA shows inside the popover while the active host is unreachable. */
    val offline: OfflineHostChatsUi? = null,
    val renamingId: String? = null,
    val renameValue: String = "",
    val renameError: String? = null,
    val removeTarget: HostRowUi? = null,
    val removing: Boolean = false,
    val removeError: String? = null,
    /** The connection log was just copied: the row says so until the sheet closes. */
    val logCopied: Boolean = false,
)

sealed interface HostPickerEvent {
    data object Close : HostPickerEvent
    data class SelectHost(val id: String) : HostPickerEvent
    data object Refresh : HostPickerEvent
    data object AddHost : HostPickerEvent
    data object OpenRemoteAccessSettings : HostPickerEvent
    /** Copy the shown host's recent, redacted connection log for a bug report. */
    data object CopyConnectionLog : HostPickerEvent
    data class StartRename(val id: String) : HostPickerEvent
    data class RenameValueChange(val value: String) : HostPickerEvent
    data object SaveRename : HostPickerEvent
    data object CancelRename : HostPickerEvent
    data class ToggleArchive(val id: String) : HostPickerEvent
    data class RequestRemove(val id: String) : HostPickerEvent
    data object ConfirmRemove : HostPickerEvent
    data object DismissRemove : HostPickerEvent
    /** Events of the embedded offline panel, forwarded to the same reducer. */
    data class Offline(val event: OfflineHostChatsEvent) : HostPickerEvent
}

// ---------------------------------------------------------------------------------------------
// Add host paths
// ---------------------------------------------------------------------------------------------

@Immutable
data class AddHostUiState(
    val scanAvailable: Boolean = true,
    /** Why scanning is unavailable (`connect-ux/spec.md` section 4 conflict copy), or null. */
    val scanUnavailableReason: String? = null,
    val connecting: Boolean = false,
    val error: String? = null,
)

sealed interface AddHostEvent {
    data object Back : AddHostEvent
    data object ScanQr : AddHostEvent
    data object EnterPairingCode : AddHostEvent
    data object EnterAddress : AddHostEvent
}

/** Manual address entry: the PWA's add-host form (`HostSwitcher.tsx:751-787`). */
@Immutable
data class ManualUrlUiState(
    val value: String = "",
    val submitting: Boolean = false,
    val error: String? = null,
)

sealed interface ManualUrlEvent {
    data object Back : ManualUrlEvent
    data class ValueChange(val value: String) : ManualUrlEvent
    data object Submit : ManualUrlEvent
    data object ScanInstead : ManualUrlEvent
}

/** Enter the pairing secret and, when it is not part of a link, the host address. */
@Immutable
data class PairingCodeUiState(
    val code: String = "",
    val address: String = "",
    val submitting: Boolean = false,
    val error: String? = null,
    val addressError: String? = null,
)

sealed interface PairingCodeEvent {
    data object Back : PairingCodeEvent
    data class CodeChange(val code: String) : PairingCodeEvent
    data class AddressChange(val address: String) : PairingCodeEvent
    data object Submit : PairingCodeEvent
    data object ScanInstead : PairingCodeEvent
}

/** Camera permission, as the scan screen needs it. */
enum class CameraPermission { Unknown, Granted, Denied, PermanentlyDenied }

@Immutable
data class ScanQrUiState(
    val permission: CameraPermission = CameraPermission.Unknown,
    val rationaleVisible: Boolean = false,
    val scanning: Boolean = false,
    val cameraAvailable: Boolean = true,
    val torchAvailable: Boolean = false,
    val torchOn: Boolean = false,
    /** The parsed link was refused (damaged, untrusted relay, expired code). */
    val error: String? = null,
)

sealed interface ScanQrEvent {
    data object Back : ScanQrEvent
    /** Show the rationale, then ask for the permission (`CAMERA_RATIONALE_*`). */
    data object RequestPermission : ScanQrEvent
    data object PermissionGranted : ScanQrEvent
    data object PermissionDenied : ScanQrEvent
    data object DismissRationale : ScanQrEvent
    data object OpenSettings : ScanQrEvent
    data class CodeScanned(val raw: String) : ScanQrEvent
    data object ToggleTorch : ScanQrEvent
    data object EnterCodeInstead : ScanQrEvent
}

// ---------------------------------------------------------------------------------------------
// Connect sign-in gate (`components/WebTokenGateScreen.tsx`)
// ---------------------------------------------------------------------------------------------

/** Hosted fleet client, or a direct server page (which also offers its access token). */
enum class ConnectGateMode { Hosted, Direct }

enum class ConnectGateStage { Idle, SigningIn, WaitingInBrowser, SubmittingToken }

@Immutable
data class ConnectSignInUiState(
    val mode: ConnectGateMode = ConnectGateMode.Hosted,
    /** Direct mode: the server's host name for "Open {name}". */
    val serverName: String? = null,
    val stage: ConnectGateStage = ConnectGateStage.Idle,
    val token: String = "",
    val error: String? = null,
)

sealed interface ConnectSignInEvent {
    /** The host opens the GitHub authorize page in a browser and starts polling. */
    data object SignIn : ConnectSignInEvent
    data object ContinueToGithub : ConnectSignInEvent
    data object CancelSignIn : ConnectSignInEvent
    data class TokenChange(val value: String) : ConnectSignInEvent
    data object SubmitToken : ConnectSignInEvent
}

// ---------------------------------------------------------------------------------------------
// Device gates
// ---------------------------------------------------------------------------------------------

enum class DevicePendingStatus { Waiting, Rejected }

@Immutable
data class DevicePendingUiState(
    val status: DevicePendingStatus = DevicePendingStatus.Waiting,
    val approvalCode: String? = null,
    val cancelling: Boolean = false,
    val clearing: Boolean = false,
    val error: String? = null,
)

sealed interface DevicePendingEvent {
    data object Cancel : DevicePendingEvent
    data object PairAgain : DevicePendingEvent
}

@Immutable
data class RemotePolicyOffUiState(
    val checking: Boolean = false,
    val error: String? = null,
)

sealed interface RemotePolicyOffEvent {
    data object TryAgain : RemotePolicyOffEvent
}

// ---------------------------------------------------------------------------------------------
// Offline host (`components/OfflineHostScreen.tsx`, `components/OfflineHostChats.tsx`)
// ---------------------------------------------------------------------------------------------

enum class CachedRole { User, Agent }

@Immutable
data class CachedMessageUi(val role: CachedRole, val text: String)

@Immutable
data class CachedChatReaderUi(
    val id: String,
    val title: String,
    val messages: List<CachedMessageUi> = emptyList(),
)

@Immutable
data class CachedChatUi(
    val id: String,
    val title: String,
    val preview: String = "",
    /** Already relative (`now`, `5m`, `2h`): `lib/relative-time.ts:11-33`. */
    val ageLabel: String = "",
)

@Immutable
data class OfflineHostChatsUi(
    val hostName: String,
    val needsPairing: Boolean = false,
    val reconnecting: Boolean = false,
    val loading: Boolean = true,
    /** Null hides the local-only archive row, like the PWA when no saved host record exists. */
    val archived: Boolean? = null,
    val chats: List<CachedChatUi> = emptyList(),
    val reader: CachedChatReaderUi? = null,
    val archiveError: String? = null,
)

sealed interface OfflineHostChatsEvent {
    /** The banner button: `Reconnect`, or `Pair again` while [OfflineHostChatsUi.needsPairing]. */
    data object Reconnect : OfflineHostChatsEvent
    data class OpenChat(val id: String) : OfflineHostChatsEvent
    data object BackToChats : OfflineHostChatsEvent
    data object ToggleArchive : OfflineHostChatsEvent
}

@Immutable
data class OfflineHostUiState(
    val hostName: String,
    val activeHostLabel: String? = null,
    val chats: OfflineHostChatsUi,
    val error: String? = null,
)

sealed interface OfflineHostEvent {
    data object OpenHostPicker : OfflineHostEvent
    data class SwitchHost(val id: String) : OfflineHostEvent
    data class Chats(val event: OfflineHostChatsEvent) : OfflineHostEvent
}

// ---------------------------------------------------------------------------------------------
// Connection banners (`components/chat/AgentChatPanel.tsx:960-1003`)
// ---------------------------------------------------------------------------------------------

enum class TransportState { Reconnecting, HostOffline }

@Immutable
data class ConnectionBannerUiState(
    /** Null hides the pill. The PWA shows it after 1s of reconnecting, at once when offline. */
    val transport: TransportState? = null,
    /** The "Resuming chat…" row above the transcript. */
    val resuming: Boolean = false,
)

/** THIS device's side of a request to make changes (`components/DeviceChangesBanner.tsx`). */
enum class ChangesRequestStatus { None, Available, Asking, Requested, Refused, Approved }

enum class ChangesRefusal { Denied, TooSoon, HostViewOnly, AdminViewOnly, Busy, Failed }

@Immutable
data class DeviceChangesBannerUi(
    val status: ChangesRequestStatus = ChangesRequestStatus.None,
    val code: String? = null,
    val hostName: String? = null,
    val refusal: ChangesRefusal? = null,
)

sealed interface DeviceChangesEvent {
    data object Ask : DeviceChangesEvent
}

// ---------------------------------------------------------------------------------------------
// First run (`components/onboarding/Onboarding.tsx`)
// ---------------------------------------------------------------------------------------------

enum class FirstRunStep { Welcome, Agents, Project }

enum class AgentStatus { Ready, Checking, NeedsSignIn, NotInstalled, NeedsUv, NeedsNode, NotAvailable }

@Immutable
data class FirstRunAgentUi(
    val id: String,
    val name: String,
    val detail: String,
    val status: AgentStatus = AgentStatus.Checking,
    /** `Install`, `Sign in`, `How to install` … or null when the row offers no action. */
    val actionLabel: String? = null,
    val busy: Boolean = false,
)

@Immutable
data class FirstRunProjectUi(
    val name: String,
    val path: String,
    val branch: String? = null,
)

@Immutable
data class FirstRunUiState(
    val step: FirstRunStep = FirstRunStep.Welcome,
    val dark: Boolean = true,
    val agentsLoading: Boolean = true,
    val agentsFoundLabel: String = HostsCopy.AGENTS_LOOKING,
    val agents: List<FirstRunAgentUi> = emptyList(),
    val chosenAgentId: String? = null,
    val project: FirstRunProjectUi? = null,
    val projectOpening: Boolean = false,
    val busy: Boolean = false,
    val error: String? = null,
)

sealed interface FirstRunEvent {
    data object Start : FirstRunEvent
    data class SetAppearance(val dark: Boolean) : FirstRunEvent
    data class ChooseAgent(val id: String) : FirstRunEvent
    data object CheckAgain : FirstRunEvent
    data class InstallAgent(val id: String) : FirstRunEvent
    data object SetUpLater : FirstRunEvent
    data object Back : FirstRunEvent
    data object OpenFolder : FirstRunEvent
    data object CreateProject : FirstRunEvent
    data object ChangeProject : FirstRunEvent
    data object SkipProject : FirstRunEvent
    data object Continue : FirstRunEvent
}
