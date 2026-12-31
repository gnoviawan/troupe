package dev.usetroupe.android.feature.hosts

import dev.usetroupe.android.core.model.platform.epochMillis



/**
 * Realistic fake states for previews, screenshots and tests. They mirror the PWA captures in
 * `/root/mobile-research/evidence/ui` and the flows in `connect-relay.md` sections 5 and 6.
 * A wiring unit replaces them with mapped session state; nothing here is reachable at runtime.
 */
object HostsFakes {
    private val archived = listOf(
        HostRowUi(
            id = "host-old-mini",
            name = "old-mini",
            status = HostStatusWord.Offline,
            lastSeenLabel = "2w",
            archived = true,
        ),
    )

    // --- Getting connected (flow A): Studio, Pixel 8, code 482913, login gn ---------
    private const val LOGIN = "gn"
    private const val STUDIO = "Studio"
    private const val PHONE = "Pixel 8"
    private const val CODE = "482913"
    private const val PAIRING_SECRET = "8bJ0m9cQx2rT4vW6yZ1aB3dE5fG7hI9jK0lM2nO4pQ6"

    val signIn: ConnectSignInUiState = ConnectSignInUiState()

    val signInBusy: ConnectSignInUiState = ConnectSignInUiState(stage = ConnectGateStage.SigningIn)

    val signInWaiting: ConnectSignInUiState = ConnectSignInUiState(stage = ConnectGateStage.WaitingInBrowser)

    val signInError: ConnectSignInUiState = ConnectSignInUiState(error = HostsCopy.ERROR_CONNECT_UNREACHABLE)

    val noComputers: NoComputersUiState = NoComputersUiState(login = LOGIN)

    val noComputersArchived: NoComputersUiState = noComputers.copy(archived = archived)

    val addComputer: AddHostUiState = AddHostUiState(login = LOGIN)

    val addComputerServer: AddHostUiState = addComputer.copy(tab = AddComputerTab.Server)

    val addComputerLink: AddHostUiState = addComputer.copy(tab = AddComputerTab.Link)

    val pairingEntry: PairingCodeUiState = PairingCodeUiState()

    val pairingEntryError: PairingCodeUiState = PairingCodeUiState(
        value = "8bJ0",
        error = HostsCopy.ERROR_PAIRING_LINK_DAMAGED,
    )

    /** A bare code: the computer's address is asked for too. */
    val pairingEntryAddress: PairingCodeUiState = PairingCodeUiState(
        value = PAIRING_SECRET,
        address = "studio",
        askAddress = true,
        addressError = HostsCopy.ERROR_INVALID_ADDRESS,
    )

    val scanRationale: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Unknown,
        rationaleVisible = true,
    )

    val scanDenied: ScanQrUiState = ScanQrUiState(permission = CameraPermission.PermanentlyDenied)

    val scanLive: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Granted,
        scanning = true,
        torchAvailable = true,
    )

    val scanError: ScanQrUiState = scanLive.copy(error = HostsCopy.ERROR_PAIRING_LINK_UNTRUSTED)

    val scanConnecting: ScanQrUiState = scanLive.copy(scanning = false, connecting = true)

    val scanUnavailable: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Granted,
        cameraAvailable = false,
    )

    /** Waiting for 24 s; a getter so the timer starts from the moment a capture reads it. */
    val pendingWaiting: DevicePendingUiState
        get() = DevicePendingUiState(
            status = DevicePendingStatus.Waiting,
            hostName = STUDIO,
            deviceName = PHONE,
            approvalCode = CODE,
            waitingSinceMs = epochMillis() - 24_000,
        )

    val pendingOtherWay: DevicePendingUiState
        get() = pendingWaiting.copy(otherWayOpen = true)

    val pendingRejected: DevicePendingUiState = DevicePendingUiState(
        status = DevicePendingStatus.Rejected,
        hostName = STUDIO,
        deviceName = PHONE,
    )

    val policyOff: RemotePolicyOffUiState = RemotePolicyOffUiState(hostName = STUDIO)

    val policyOffChecking: RemotePolicyOffUiState = policyOff.copy(checking = true)

    val pairedConnecting: PairedUiState = PairedUiState.Connecting(STUDIO)

    val pairedConnected: PairedUiState = PairedUiState.Connected(STUDIO, viewOnly = false)

    val pairedViewOnly: PairedUiState = PairedUiState.Connected(STUDIO, viewOnly = true)

    val pairedWaiting: PairedUiState
        get() = PairedUiState.Waiting(pendingWaiting)

    val offlineChats: OfflineHostChatsUi = OfflineHostChatsUi(
        loading = false,
        chats = listOf(
            CachedChatUi(
                id = "chat-1",
                title = "[SUBAGENTS:60] Review the auth flow with two reviewers",
                preview = "Both reviewers finished. The store has one stale selector.",
                ageLabel = "5m",
            ),
            CachedChatUi(
                id = "chat-2",
                title = "Fix the pairing banner",
                preview = "The reconnecting pill never hides.",
                ageLabel = "2h",
            ),
            CachedChatUi(
                id = "chat-3",
                title = "Release notes for 0.9",
                preview = "",
                ageLabel = "3d",
            ),
        ),
    )

    /** Laptop is off; Studio is online, so the strip offers it first. */
    val offlineScreen: OfflineHostUiState = OfflineHostUiState(
        hostName = "Laptop",
        why = OfflineWhy.Offline(lastSeenLabel = "2m"),
        switchTo = HostRowUi(id = "host-studio", name = STUDIO, status = HostStatusWord.Online),
        chats = offlineChats,
    )

    val offlineCantReach: OfflineHostUiState = OfflineHostUiState(
        hostName = STUDIO,
        why = OfflineWhy.CantReach(reason = null),
        chats = offlineChats,
        logCopied = true,
    )

    val offlineNeedsPairing: OfflineHostUiState = offlineCantReach.copy(why = OfflineWhy.NeedsPairing, logCopied = false)

    val offlineReading: OfflineHostUiState = offlineCantReach.copy(
        chats = offlineCantReach.chats.copy(
            reader = CachedChatReaderUi(
                id = "chat-1",
                title = "Review the auth flow with two reviewers",
                messages = listOf(
                    CachedMessageUi(CachedRole.User, "Review the auth flow with two reviewers."),
                    CachedMessageUi(CachedRole.Agent, "Both reviewers finished. The store has one stale selector."),
                ),
            ),
        ),
    )
}
