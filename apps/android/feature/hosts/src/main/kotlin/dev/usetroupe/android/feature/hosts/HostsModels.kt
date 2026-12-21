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
    /** The Computers card's Route line: `Relay`, `Same Wi-Fi`, with ` (last time)` while offline. */
    val routeDetail: String? = null,
    /** The Computers card's Last seen line, long form: `Now`, `2 minutes ago`. */
    val lastSeenDetail: String? = null,
    /** When this phone paired with it: `Dec 2`. */
    val pairedLabel: String? = null,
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
// Getting connected (mockup flow A: `ux-mobile-android/mockup/parts/a-onboarding.html`)
// ---------------------------------------------------------------------------------------------

/**
 * Signed in with no computer saved (a-no-computers). Source: `Gate.NoHosts` plus the Connect
 * account (`HostsPort.account`); [watching] is true while the fleet is polled for a new computer.
 */
@Immutable
data class NoComputersUiState(
    val login: String? = null,
    val watching: Boolean = true,
    /** Archived computers stay reachable: each row can be restored. */
    val archived: List<HostRowUi> = emptyList(),
)

sealed interface NoComputersEvent {
    data object AddComputer : NoComputersEvent
    data object SignOut : NoComputersEvent
    /** The avatar: Settings holds the own-server URL and Copy connection log. */
    data object OpenSettings : NoComputersEvent
    data class Restore(val id: String) : NoComputersEvent
}

/** The PWA's three ways to add a computer (`AddComputerSteps.tsx`, `addComputer.tab.*`). */
enum class AddComputerTab { Screen, Server, Link }

/**
 * Add a computer (a-add-computer). Source: the Connect account (`HostsPort.account`) and the
 * tab the user picked. The Link tab embeds the pairing entry ([PairingCodeUiState]).
 */
@Immutable
data class AddHostUiState(
    val tab: AddComputerTab = AddComputerTab.Screen,
    /** The GitHub login, or null when not signed in (then only the Link tab applies). */
    val login: String? = null,
    /** False on a phone with no camera: the Scan button is left out. */
    val scanAvailable: Boolean = true,
    /** Signed in: the fleet is polled, so the Screen tab says it is watching for the computer. */
    val watching: Boolean = true,
)

sealed interface AddHostEvent {
    data object Back : AddHostEvent
    data class SelectTab(val tab: AddComputerTab) : AddHostEvent
    data object ScanQr : AddHostEvent
    /** Share the download link to the computer (system share sheet). */
    data object ShareDownload : AddHostEvent
    /** Copy `troupe-server connect request --for <login>`. */
    data object CopyServerCommand : AddHostEvent
}

/**
 * Pair with a code (a-pair-code), full screen and inside the Link tab. One field takes a pairing
 * link, a bare pairing code or an address (`HostsLogic.parseAddHostInput`); a bare code also
 * needs the computer's address, so [askAddress] shows that field. Source: the form itself;
 * submit goes to `HostsPort.pair` / `pairWithCode` / `openAddress`.
 */
@Immutable
data class PairingCodeUiState(
    val value: String = "",
    val address: String = "",
    val askAddress: Boolean = false,
    val submitting: Boolean = false,
    val error: String? = null,
    val addressError: String? = null,
)

sealed interface PairingCodeEvent {
    data object Back : PairingCodeEvent
    data class ValueChange(val value: String) : PairingCodeEvent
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
    /** A good code was read; pairing runs ("Connecting…"). */
    val connecting: Boolean = false,
    /** The parsed link was refused (damaged, untrusted relay, expired code). Clears on the next scan. */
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

enum class ConnectGateStage { Idle, SigningIn, WaitingInBrowser }

/** Welcome (a-welcome). Source: `SignInPort.state` (`connect/SignInCoordinator.kt`). */
@Immutable
data class ConnectSignInUiState(
    val stage: ConnectGateStage = ConnectGateStage.Idle,
    val error: String? = null,
)

sealed interface ConnectSignInEvent {
    /** "Continue with GitHub": the host opens the authorize page in a browser and polls. */
    data object SignIn : ConnectSignInEvent
    /** "Reopen" while waiting. */
    data object ContinueToGithub : ConnectSignInEvent
    data object CancelSignIn : ConnectSignInEvent
    data object PairInstead : ConnectSignInEvent
    /** "I run my own server": Settings, where the Connect server URL lives. */
    data object OwnServer : ConnectSignInEvent
}

// ---------------------------------------------------------------------------------------------
// Device gates
// ---------------------------------------------------------------------------------------------

enum class DevicePendingStatus { Waiting, Rejected }

/**
 * Allow this phone on <host> (a-device-wait). Source: `LinkState.Pending` / `NeedsPairing(rejected)`
 * of the shown host (`session/LinkState.kt`).
 */
@Immutable
data class DevicePendingUiState(
    val status: DevicePendingStatus = DevicePendingStatus.Waiting,
    val hostName: String = "",
    /** This phone as the host's approval box names it (`Build.MODEL`). */
    val deviceName: String = "",
    /** Six digits, no space; the screen groups them 3 + 3. */
    val approvalCode: String? = null,
    /** When the wait started (epoch ms): the screen counts up from it. */
    val waitingSinceMs: Long? = null,
    /** The "Approve another way" sheet is open. */
    val otherWayOpen: Boolean = false,
    val cancelling: Boolean = false,
    val error: String? = null,
)

sealed interface DevicePendingEvent {
    data object Cancel : DevicePendingEvent
    /** Rejected: "Ask again". */
    data object PairAgain : DevicePendingEvent
    data object UseAnotherComputer : DevicePendingEvent
    data object ApproveAnotherWay : DevicePendingEvent
    data object DismissOtherWay : DevicePendingEvent
    /** Copy `troupe-server devices approve --code <code>`. */
    data object CopyApproveCommand : DevicePendingEvent
}

/** Remote access is off on <host> (a-policy-off). Source: `LinkState.PolicyOff`. */
@Immutable
data class RemotePolicyOffUiState(
    val hostName: String = "",
    val checking: Boolean = false,
    val error: String? = null,
)

sealed interface RemotePolicyOffEvent {
    /** Primary: the computer picker. */
    data object UseAnotherComputer : RemotePolicyOffEvent
    data object CheckAgain : RemotePolicyOffEvent
}

/**
 * Connected (a-paired), where every way to connect ends. Source: the shown host's [LinkState]
 * after an add path or a first sign-in; it follows the link until it is connected.
 */
sealed interface PairedUiState {
    data class Connecting(val hostName: String) : PairedUiState

    /** The host asks its owner first: the approval wait, then this screen moves on by itself. */
    data class Waiting(val pending: DevicePendingUiState) : PairedUiState

    data class Connected(val hostName: String, val viewOnly: Boolean) : PairedUiState
}

sealed interface PairedEvent {
    data object OpenChats : PairedEvent
    data object AddAnother : PairedEvent
    data class Pending(val event: DevicePendingEvent) : PairedEvent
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

/** Why the shown host is not usable, in the strip's words (a-offline). */
sealed interface OfflineWhy {
    /** Connect says the computer is offline: Troupe isn't running there. */
    data class Offline(val lastSeenLabel: String?) : OfflineWhy

    /** Retried for 30 s with no answer. [reason] is the last attempt's failure, if known. */
    data class CantReach(val reason: String?) : OfflineWhy

    /** The host no longer trusts this phone: the only case in the warning tone. */
    data object NeedsPairing : OfflineWhy

    /** Refused for good (host key changed, protocol mismatch …). */
    data class Refused(val message: String) : OfflineWhy
}

/**
 * The computer is offline or out of reach (a-offline): a strip that says why, then the chats
 * saved on this phone (M5's list, [OfflineHostChatsUi]). Source: the shown host's `LinkState`,
 * the reconnect clock and the Connect fleet's online flags.
 */
@Immutable
data class OfflineHostUiState(
    val hostName: String,
    val why: OfflineWhy,
    /** Another saved computer that is online: the strip's primary "Switch to <name>". */
    val switchTo: HostRowUi? = null,
    val chats: OfflineHostChatsUi,
    /** The connection log was just copied (Details). */
    val logCopied: Boolean = false,
    val error: String? = null,
)

sealed interface OfflineHostEvent {
    data class SwitchHost(val id: String) : OfflineHostEvent
    data object Retry : OfflineHostEvent
    data object PairAgain : OfflineHostEvent
    /** Details: copy the redacted connection log. */
    data object CopyLog : OfflineHostEvent
    /** The computer picker (no online computer to switch to directly). */
    data object SwitchComputer : OfflineHostEvent
    data class Chats(val event: OfflineHostChatsEvent) : OfflineHostEvent
}

// ---------------------------------------------------------------------------------------------
// Reconnecting (a-reconnecting)
// ---------------------------------------------------------------------------------------------

/**
 * The strip under the header while the shown host has been reconnecting for 10 to 30 s
 * (`ReconnectEscalation`). Source: `LinkState.Reconnecting` and the reconnect clock.
 *
 * @param seconds how long it has been reconnecting
 * @param staleSince the clock time the shown chats are from ("9:40")
 */
@Immutable
data class ReconnectStripUi(val hostName: String, val seconds: Int, val staleSince: String)

sealed interface ReconnectStripEvent {
    data object RetryNow : ReconnectStripEvent
    data object SwitchComputer : ReconnectStripEvent
}

/**
 * Timings of the reconnect escalation (a-reconnecting notes): quiet for the first 10 s, the strip
 * from 10 s, and the offline screen with the saved chats from 30 s.
 */
object ReconnectEscalation {
    const val STRIP_AFTER_MS = 10_000L
    const val OFFLINE_AFTER_MS = 30_000L

    enum class Stage { Quiet, Strip, Offline }

    fun stage(reconnectingForMs: Long): Stage = when {
        reconnectingForMs >= OFFLINE_AFTER_MS -> Stage.Offline
        reconnectingForMs >= STRIP_AFTER_MS -> Stage.Strip
        else -> Stage.Quiet
    }
}

// ---------------------------------------------------------------------------------------------
// Chat connection state (`components/chat/AgentChatPanel.tsx:960-1003`)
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
) {
    /**
     * "Ask to make changes" is offered: nothing is open, or the refusal may lift (every one but
     * the two view-only switches; `device-changes-request.ts` `canAskAgain`).
     */
    val canAsk: Boolean
        get() = status == ChangesRequestStatus.Available ||
            (status == ChangesRequestStatus.Refused && refusal != ChangesRefusal.HostViewOnly && refusal != ChangesRefusal.AdminViewOnly)

    /** [code] is a comparison code the owner checks; it stays out of logs. */
    override fun toString(): String =
        "DeviceChangesBannerUi(status=$status, code=${code?.let { "<redacted>" }}, hostName=$hostName, refusal=$refusal)"
}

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
