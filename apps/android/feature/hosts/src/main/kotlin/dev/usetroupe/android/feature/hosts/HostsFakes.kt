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

    val addHost: AddHostUiState = AddHostUiState()

    val addHostScanUnavailable: AddHostUiState = AddHostUiState(
        scanAvailable = false,
        scanUnavailableReason = "Needs a web address or same Wi-Fi. Devices signed in with GitHub don't need this.",
    )

    val manualUrl: ManualUrlUiState = ManualUrlUiState(value = "https://box.example.com")

    val manualUrlError: ManualUrlUiState = ManualUrlUiState(
        value = "box.example.com",
        error = HostsCopy.ERROR_INVALID_ADDRESS,
    )

    val manualUrlSubmitting: ManualUrlUiState = ManualUrlUiState(
        value = "https://box.example.com",
        submitting = true,
    )

    val pairingCode: PairingCodeUiState = PairingCodeUiState(
        code = "8bJ0m9cQx2rT4vW6yZ1aB3dE5fG7hI9jK0lM2nO4pQ6",
        address = "https://box.example.com",
    )

    val pairingCodeError: PairingCodeUiState = PairingCodeUiState(
        code = "8bJ0",
        address = "box.example.com",
        addressError = HostsCopy.ERROR_INVALID_ADDRESS,
        error = HostsCopy.ERROR_PAIRING_LINK_DAMAGED,
    )

    val scanRationale: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Unknown,
        rationaleVisible = true,
    )

    val scanDenied: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.PermanentlyDenied,
        error = null,
    )

    val scanLive: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Granted,
        scanning = true,
        torchAvailable = true,
    )

    val scanError: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Granted,
        scanning = true,
        torchAvailable = true,
        error = HostsCopy.ERROR_PAIRING_LINK_UNTRUSTED,
    )

    val scanUnavailable: ScanQrUiState = ScanQrUiState(
        permission = CameraPermission.Granted,
        cameraAvailable = false,
    )

    val gateHosted: ConnectSignInUiState = ConnectSignInUiState(mode = ConnectGateMode.Hosted)

    val gateBusy: ConnectSignInUiState = ConnectSignInUiState(
        mode = ConnectGateMode.Hosted,
        stage = ConnectGateStage.SigningIn,
    )

    val gateWaiting: ConnectSignInUiState = ConnectSignInUiState(
        mode = ConnectGateMode.Hosted,
        stage = ConnectGateStage.WaitingInBrowser,
    )

    val gateWaitingError: ConnectSignInUiState = ConnectSignInUiState(
        mode = ConnectGateMode.Hosted,
        stage = ConnectGateStage.WaitingInBrowser,
        error = HostsCopy.ERROR_CONNECT_UNREACHABLE,
    )

    val gateDirect: ConnectSignInUiState = ConnectSignInUiState(
        mode = ConnectGateMode.Direct,
        serverName = "box.example.com",
    )

    val gateDirectTokenError: ConnectSignInUiState = ConnectSignInUiState(
        mode = ConnectGateMode.Direct,
        serverName = "box.example.com",
        token = "troupe_wrong",
        error = HostsCopy.ERROR_TOKEN_INVALID,
    )

    val pendingWaiting: DevicePendingUiState = DevicePendingUiState(
        status = DevicePendingStatus.Waiting,
        approvalCode = "482913",
    )

    val pendingWaitingNoCode: DevicePendingUiState = DevicePendingUiState(
        status = DevicePendingStatus.Waiting,
        cancelling = true,
    )

    val pendingRejected: DevicePendingUiState = DevicePendingUiState(
        status = DevicePendingStatus.Rejected,
    )

    val policyOff: RemotePolicyOffUiState = RemotePolicyOffUiState()

    val policyOffChecking: RemotePolicyOffUiState = RemotePolicyOffUiState(checking = true)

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

    val offlineChatsReader: OfflineHostChatsUi = offlineChats.copy(
        reader = CachedChatReaderUi(
            id = "chat-1",
            title = "[SUBAGENTS:60] Review the auth flow",
            messages = listOf(
                CachedMessageUi(CachedRole.User, "Review the auth flow with two reviewers"),
                CachedMessageUi(
                    CachedRole.Agent,
                    "Both reviewers finished. The store has one stale selector; the host is clean.",
                ),
            ),
        ),
    )

    val offlineChatsNeedsPairing: OfflineHostChatsUi = offlineChats.copy(
        needsPairing = true,
        chats = emptyList(),
    )

    val offlineChatsReconnecting: OfflineHostChatsUi = offlineChats.copy(reconnecting = true)

    val offlineChatsLoading: OfflineHostChatsUi = OfflineHostChatsUi(hostName = "webapp-16bf", loading = true)

    val offlineChatsEmpty: OfflineHostChatsUi = OfflineHostChatsUi(
        hostName = "webapp-16bf",
        loading = false,
        chats = emptyList(),
        archived = true,
    )

    val offlineChatsArchiveError: OfflineHostChatsUi = offlineChats.copy(
        archiveError = HostsCopy.ERROR_ARCHIVE_STATE,
    )

    val offlineScreen: OfflineHostUiState = OfflineHostUiState(
        hostName = "webapp-16bf",
        activeHostLabel = "webapp-16bf",
        chats = offlineChats,
    )

    val offlineScreenError: OfflineHostUiState = offlineScreen.copy(
        error = HostsCopy.ERROR_ARCHIVE_STATE,
        chats = offlineChatsArchiveError,
    )

    val resumingBanner: ConnectionBannerUiState = ConnectionBannerUiState(resuming = true)

    val reconnectingBanner: ConnectionBannerUiState = ConnectionBannerUiState(
        resuming = true,
        transport = TransportState.Reconnecting,
    )

    val hostOfflineBanner: ConnectionBannerUiState = ConnectionBannerUiState(
        transport = TransportState.HostOffline,
    )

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
