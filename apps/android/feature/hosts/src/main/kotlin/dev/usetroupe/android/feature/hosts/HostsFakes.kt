package dev.usetroupe.android.feature.hosts

/**
 * Realistic fake states for previews, screenshots and tests. They mirror the PWA captures in
 * `/root/mobile-research/evidence/ui` and the flows in `connect-relay.md` sections 5 and 6.
 * A wiring unit replaces them with mapped session state; nothing here is reachable at runtime.
 */
object HostsFakes {
    private val fleet = listOf(
        HostRowUi(
            id = "host-webapp-16bf",
            name = "webapp-16bf",
            status = HostStatusWord.Online,
            e2eeOnly = true,
            routeLabel = "Troupe Connect",
            tag = HostTag.ThisComputer,
            isActive = true,
        ),
        HostRowUi(
            id = "host-studio-mac",
            name = "studio-mac",
            status = HostStatusWord.Online,
            e2eeOnly = true,
            routeLabel = "Troupe Connect",
        ),
        HostRowUi(
            id = "host-build-box",
            name = "build-box",
            status = HostStatusWord.Connecting,
            routeLabel = "Troupe Connect",
        ),
        HostRowUi(
            id = "host-lab-nuc",
            name = "lab-nuc",
            status = HostStatusWord.Offline,
            lastSeenLabel = "2h",
            routeLabel = "Same Wi-Fi",
        ),
        HostRowUi(
            id = "host-attic",
            name = "attic-imac",
            status = HostStatusWord.Offline,
            lastSeenLabel = "3d",
        ),
    )

    private val archived = listOf(
        HostRowUi(
            id = "host-old-mini",
            name = "old-mini",
            status = HostStatusWord.Offline,
            lastSeenLabel = "2w",
            archived = true,
        ),
    )

    val picker: HostPickerUiState = HostPickerUiState(
        hosts = fleet,
        archived = archived,
        activeLabel = "webapp-16bf",
    )

    val pickerLoading: HostPickerUiState = picker.copy(loading = true)

    /** Deferred so the offline fakes below are initialised first. */
    val pickerOffline: HostPickerUiState
        get() = picker.copy(offline = offlineChats.copy(loading = false, archived = false))

    val pickerRename: HostPickerUiState = picker.copy(
        renamingId = "host-studio-mac",
        renameValue = "studio-mac",
    )

    val pickerRemove: HostPickerUiState = picker.copy(removeTarget = fleet[3])

    /** A host stuck retrying and one that failed, each showing why (X1 diagnostics). */
    val pickerDiagnostics: HostPickerUiState = picker.copy(
        hosts = listOf(
            fleet[1],
            fleet[2].copy(isActive = true, statusDetail = "Relay refused (503) · relay"),
            HostRowUi(
                id = "host-home",
                name = "home",
                status = HostStatusWord.LinkLost,
                statusDetail = "Handshake failed: host key mismatch · relay",
            ),
        ),
        activeLabel = "build-box",
        logCopied = true,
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
            waitingSinceMs = System.currentTimeMillis() - 24_000,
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

    val reconnectStrip: ReconnectStripUi = ReconnectStripUi(hostName = STUDIO, seconds = 15, staleSince = "9:40")

    val offlineChats: OfflineHostChatsUi = OfflineHostChatsUi(
        hostName = "webapp-16bf",
        loading = false,
        archived = false,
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
        chats = offlineChats.copy(hostName = "Laptop", archived = null),
    )

    val offlineCantReach: OfflineHostUiState = OfflineHostUiState(
        hostName = STUDIO,
        why = OfflineWhy.CantReach(reason = null),
        chats = offlineChats.copy(hostName = STUDIO, archived = null),
        logCopied = true,
    )

    val offlineNeedsPairing: OfflineHostUiState = offlineCantReach.copy(why = OfflineWhy.NeedsPairing, logCopied = false)

    val changesAvailable: DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = ChangesRequestStatus.Available,
        hostName = "webapp-16bf",
    )

    val changesRequested: DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = ChangesRequestStatus.Requested,
        code = "482913",
        hostName = "webapp-16bf",
    )

    val changesAsking: DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = ChangesRequestStatus.Asking,
        hostName = "webapp-16bf",
    )

    val changesRefused: DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = ChangesRequestStatus.Refused,
        refusal = ChangesRefusal.HostViewOnly,
        hostName = "webapp-16bf",
    )

    val welcome: FirstRunUiState = FirstRunUiState()

    val agents: FirstRunUiState = FirstRunUiState(
        step = FirstRunStep.Agents,
        agentsLoading = false,
        agentsFoundLabel = HostsCopy.fill(HostsCopy.AGENTS_FOUND, mapOf("n" to "2")),
        chosenAgentId = "claude",
        agents = listOf(
            FirstRunAgentUi(
                id = "claude",
                name = "Claude Code",
                detail = "Runs with claude",
                status = AgentStatus.Ready,
                actionLabel = HostsCopy.AGENT_SIGN_IN,
            ),
            FirstRunAgentUi(
                id = "codex",
                name = "Codex",
                detail = "v0.48.0 · Found on this computer",
                status = AgentStatus.Ready,
                actionLabel = HostsCopy.AGENT_SIGN_IN,
            ),
            FirstRunAgentUi(
                id = "gemini",
                name = "Gemini CLI",
                detail = "Installed · Not signed in",
                status = AgentStatus.NeedsSignIn,
                actionLabel = HostsCopy.AGENT_SIGN_IN,
            ),
            FirstRunAgentUi(
                id = "amp",
                name = "Amp",
                detail = "Troupe installs it with npm",
                status = AgentStatus.NotInstalled,
                actionLabel = HostsCopy.AGENT_INSTALL,
            ),
        ),
    )

    val agentsLoading: FirstRunUiState = FirstRunUiState(step = FirstRunStep.Agents, agentsLoading = true)

    val project: FirstRunUiState = FirstRunUiState(
        step = FirstRunStep.Project,
        project = FirstRunProjectUi(name = "webapp-16bf", path = "~/code/webapp-16bf", branch = "main"),
    )

    val projectEmpty: FirstRunUiState = FirstRunUiState(step = FirstRunStep.Project)

    val projectOpening: FirstRunUiState = FirstRunUiState(step = FirstRunStep.Project, projectOpening = true)
}
