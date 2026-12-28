package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.data.domain.OfflineChat
import dev.usetroupe.android.core.data.domain.OfflineChats
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.feature.hosts.AddComputerTab
import dev.usetroupe.android.feature.hosts.AddHostEvent
import dev.usetroupe.android.feature.hosts.AddHostUiState
import dev.usetroupe.android.feature.hosts.CachedChatReaderUi
import dev.usetroupe.android.feature.hosts.CachedChatUi
import dev.usetroupe.android.feature.hosts.CachedMessageUi
import dev.usetroupe.android.feature.hosts.CachedRole
import dev.usetroupe.android.feature.hosts.CameraPermission
import dev.usetroupe.android.feature.hosts.ConnectGateStage
import dev.usetroupe.android.feature.hosts.ConnectSignInEvent
import dev.usetroupe.android.feature.hosts.ConnectSignInUiState
import dev.usetroupe.android.feature.hosts.DevicePendingEvent
import dev.usetroupe.android.feature.hosts.DevicePendingUiState
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.HostPickerUiState
import dev.usetroupe.android.feature.hosts.HostsCopy
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.feature.hosts.NoComputersEvent
import dev.usetroupe.android.feature.hosts.NoComputersUiState
import dev.usetroupe.android.feature.hosts.OfflineHostChatsEvent
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.OfflineHostUiState
import dev.usetroupe.android.feature.hosts.PairedEvent
import dev.usetroupe.android.feature.hosts.PairedUiState
import dev.usetroupe.android.feature.hosts.PairingCodeEvent
import dev.usetroupe.android.feature.hosts.PairingCodeUiState
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.hosts.ReconnectStripEvent
import dev.usetroupe.android.feature.hosts.ReconnectStripUi
import dev.usetroupe.android.feature.hosts.RemotePolicyOffEvent
import dev.usetroupe.android.feature.hosts.RemotePolicyOffUiState
import dev.usetroupe.android.feature.hosts.ScanQrEvent
import dev.usetroupe.android.feature.hosts.ScanQrUiState
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.hosts.OpenHostResult
import dev.usetroupe.android.hosts.PairingDeepLink
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/** The top-level screen the app shows (ui-spec "Boot / gate precedence", phone subset). */
enum class Gate {
    /** Saved hosts not read yet. */
    Loading,

    /** No saved host and not signed in: sign in with GitHub, or pair. */
    SignIn,

    /** Signed in but no computer is saved yet: the picker with Add host. */
    NoHosts,

    /** A computer is saved: the workspace shell. */
    Shell,
}

/** What covers the shell for the shown host, if anything. */
sealed interface HostCover {
    data object None : HostCover

    data class Pending(val state: DevicePendingUiState) : HostCover

    data class PolicyOff(val state: RemotePolicyOffUiState) : HostCover

    /** Out of reach for 30 s, offline, needs pairing again, or refused: the strip and the saved chats. */
    data class Offline(val state: OfflineHostUiState) : HostCover
}

/** Navigation the hosts flows ask for. */
enum class HostsNav {
    AddHost,
    ScanQr,
    PairingCode,
    Settings,
    Back,
    BackToShell,

    /** A computer was added: the connected screen over the workspace root. */
    Paired,

    /** "Add another computer" from the connected screen: the add flow over the workspace root. */
    AddAnother,

    /** The computer picker. */
    SwitchComputer,
}

/**
 * Hosts, Connect sign-in, pairing and the per-host gates. Maps W1's link states, the saved hosts
 * and the Connect fleet onto F2's UiStates, and routes each F2 event to [HostsPort] or [SignInPort].
 *
 * It also opens a host at start: the last one shown (restored after process death), else the
 * first reachable saved host.
 */
class HostsViewModel(
    private val hosts: HostsPort,
    private val sessions: SessionPort,
    private val signIn: SignInPort,
    private val lastPlace: LastPlaceStore,
    private val clock: () -> Long = System::currentTimeMillis,
    private val connectionLog: (hostId: String?) -> List<String> = { ConnectionLog.lines(it, ConnectionReport.LOG_LINES) },
    private val offlineChats: OfflineChats = OfflineChats.None,
    /** This phone as a host's approval box names it (`Build.MODEL`). */
    private val deviceName: String = "",
    private val timeLabel: (Long) -> String = ::clockTime,
    private val fleetPollMs: Long = FLEET_POLL_MS,
    /** The computer a tapped notification asks for; it goes before the last one shown. */
    private val askedFor: () -> String? = { null },
) : ViewModel() {
    private val _nav = MutableSharedFlow<HostsNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<HostsNav> = _nav.asSharedFlow()

    private val _clipboard = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Text the screen puts on the clipboard ("Copy connection log"). */
    val clipboard: SharedFlow<String> = _clipboard.asSharedFlow()

    private val _share = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Text to hand to the system share sheet (the download link for another computer). */
    val share: SharedFlow<String> = _share.asSharedFlow()

    val gate: StateFlow<Gate> = combine(hosts.hosts, hosts.account, hosts.fleet) { saved, account, fleet ->
        when {
            saved == null -> Gate.Loading
            saved.any { !it.archived } -> Gate.Shell
            account.signedIn && fleet.loading -> Gate.Loading
            account.signedIn -> Gate.NoHosts
            else -> Gate.SignIn
        }
    }.stateIn(viewModelScope, SharingStarted.Eagerly, Gate.Loading)

    val signInState: StateFlow<ConnectSignInUiState> = signIn.state.map { state ->
        when (state) {
            SignInState.Idle, SignInState.Done -> ConnectSignInUiState()
            SignInState.Starting -> ConnectSignInUiState(stage = ConnectGateStage.SigningIn)
            is SignInState.Waiting -> ConnectSignInUiState(stage = ConnectGateStage.WaitingInBrowser)
            is SignInState.Failed -> ConnectSignInUiState(error = state.message)
        }
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ConnectSignInUiState())

    private val pickerLocal = MutableStateFlow(HostPickerUiState())

    val picker: StateFlow<HostPickerUiState> = combine(
        hosts.hosts,
        hosts.fleet,
        sessions.links,
        sessions.activeHostId,
        pickerLocal,
    ) { saved, fleet, links, activeId, local ->
        val rows = saved.orEmpty().map { ShellMapping.hostRow(it, links[it.hostId], fleet, activeId, clock()) }
        local.copy(
            hosts = HostsLogic.orderHosts(rows.filter { !it.archived }),
            archived = HostsLogic.orderHosts(rows.filter { it.archived }),
            activeLabel = saved?.firstOrNull { it.hostId == activeId }?.name,
            loading = fleet.loading,
            error = local.error ?: fleet.error,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), HostPickerUiState(loading = true))

    /** Polls the Connect fleet while a "Watching @login for a new computer…" line shows. */
    private val fleetWatch: Flow<Unit> = flow {
        while (true) {
            emit(Unit)
            delay(fleetPollMs)
            hosts.refreshFleet()
        }
    }

    val noComputers: StateFlow<NoComputersUiState> = combine(hosts.account, picker, fleetWatch) { account, rows, _ ->
        NoComputersUiState(login = account.login, watching = account.signedIn, archived = rows.archived)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), NoComputersUiState())

    private val coverLocal = MutableStateFlow(ConnectMapping.CoverLocal())

    private val _coverPicker = MutableStateFlow(false)

    /**
     * The computer picker over a cover (offline, remote access off). A cover hides the shell, and
     * with it the shell's own picker, so the cover asks for this one instead.
     */
    val coverPicker: StateFlow<Boolean> = _coverPicker.asStateFlow()

    /** The cached-chat reader and the archive error of the offline screen. */
    private val offlineLocal = MutableStateFlow(OfflineLocal())

    /** When the shown host started waiting for approval: the wait screen counts up from it. */
    private val pendingSince = MutableStateFlow<Pair<String, Long>?>(null)

    /**
     * Counts how long the shown host has been reconnecting, a tick a second, for the escalation
     * (`ReconnectEscalation`): quiet, the strip from 10 s, the saved chats from 30 s.
     */
    @OptIn(ExperimentalCoroutinesApi::class)
    private val reconnectClock: Flow<ReconnectClock?> = combine(sessions.links, sessions.activeHostId) { links, id ->
        id?.takeIf { links[it] is LinkState.Reconnecting }
    }.distinctUntilChanged().transformLatest { hostId ->
        if (hostId == null) {
            emit(null)
            return@transformLatest
        }
        val since = clock()
        var elapsed = 0L
        while (true) {
            emit(ReconnectClock(hostId, since, elapsed))
            delay(TICK_MS)
            elapsed += TICK_MS
        }
    }

    private val shown: Flow<ConnectMapping.Shown> = combine(
        combine(sessions.links, sessions.activeHostId, hosts.hosts) { links, id, saved ->
            saved?.firstOrNull { it.hostId == id } to links[id]
        },
        reconnectClock.map { it?.stage ?: ReconnectEscalation.Stage.Quiet }.distinctUntilChanged(),
        picker,
        pendingSince,
        coverLocal,
    ) { (host, link), stage, rows, since, local ->
        ConnectMapping.Shown(
            host = host,
            link = link,
            stage = stage,
            rows = rows.hosts + rows.archived,
            deviceName = deviceName,
            pendingSinceMs = since?.takeIf { it.first == host?.hostId }?.second,
            local = local,
        )
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    val cover: StateFlow<HostCover> = shown.map { it.host to ConnectMapping.cover(it) }
        .distinctUntilChanged()
        .flatMapLatest { (host, base) ->
            if (host != null && base is HostCover.Offline) withCachedChats(host, base) else flowOf(base)
        }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), HostCover.None)

    /** The reconnecting strip under the workspace header (a-reconnecting). */
    val strip: StateFlow<ReconnectStripUi?> = combine(reconnectClock, sessions.activeHostId, hosts.hosts) { clock, id, saved ->
        ConnectMapping.strip(saved?.firstOrNull { it.hostId == id }, clock, timeLabel)
    }.distinctUntilChanged().stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /** The connected screen (a-paired) for the shown host; null when a cover takes over. */
    /**
     * Null means the link needs the user and the connected screen leaves. Until the link is
     * known the screen reads Connecting: a null start would pop it before the first emission.
     */
    val paired: StateFlow<PairedUiState?> = shown.map { s -> ConnectMapping.paired(s, pairedFallbackName()) }
        .distinctUntilChanged()
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), PairedUiState.Connecting(pairedFallbackName()))

    private fun pairedFallbackName(): String =
        hosts.hosts.value.orEmpty().firstOrNull { !it.archived }?.name ?: ConnectText.YOUR_COMPUTER

    /** Fills the offline screen with the host's cached chats; read only while it shows. */
    private fun withCachedChats(host: SavedHost, cover: HostCover.Offline): Flow<HostCover> = combine(
        offlineChats.chats(host.hostId).map<List<OfflineChat>, List<OfflineChat>?> { it }.onStart { emit(null) },
        offlineLocal,
    ) { cached, local ->
        val now = clock()
        val chats = cover.state.chats
        HostCover.Offline(
            cover.state.copy(
                chats = chats.copy(
                    loading = cached == null,
                    chats = cached.orEmpty().map { chat ->
                        CachedChatUi(
                            id = chat.id,
                            title = chat.title,
                            preview = chat.preview,
                            ageLabel = HostsLogic.relativeAge(chat.updatedAt, now),
                        )
                    },
                    reader = local.reader?.takeIf { it.hostId == host.hostId }?.reader,
                    archiveError = local.archiveError,
                ),
            ),
        )
    }

    private val addTab = MutableStateFlow<AddComputerTab?>(null)

    /** Add a computer: the Screen tab when signed in (it needs no typing), else the Link tab. */
    val addHost: StateFlow<AddHostUiState> = combine(hosts.account, addTab, fleetWatch) { account, tab, _ ->
        AddHostUiState(
            tab = tab ?: if (account.signedIn) AddComputerTab.Screen else AddComputerTab.Link,
            login = account.login,
            watching = account.signedIn,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), AddHostUiState())
    private val _code = MutableStateFlow(PairingCodeUiState())
    val code: StateFlow<PairingCodeUiState> = _code.asStateFlow()
    private val _scan = MutableStateFlow(ScanQrUiState())
    val scan: StateFlow<ScanQrUiState> = _scan.asStateFlow()

    init {
        viewModelScope.launch { openInitialHost() }
        viewModelScope.launch {
            combine(sessions.links, sessions.activeHostId) { links, id -> id to links[id] }
                .map { (id, link) -> id to link?.let { it::class } }
                .distinctUntilChanged()
                .collect { (id, kind) ->
                    pendingSince.value = if (id != null && kind == LinkState.Pending::class) id to clock() else null
                    if (kind != LinkState.Pending::class) coverLocal.update { it.copy(otherWayOpen = false) }
                    if (kind == LinkState.Connected::class) {
                        coverLocal.update { it.copy(logCopied = false) }
                        _coverPicker.value = false
                    }
                }
        }
        viewModelScope.launch {
            sessions.activeHostId.filterNotNull().collect { hostId ->
                val place = lastPlace.load()
                if (place.hostId != hostId) lastPlace.save(LastPlace(hostId = hostId))
            }
        }
    }

    // ---- sign-in -------------------------------------------------------------------------

    fun onSignIn(event: ConnectSignInEvent) {
        when (event) {
            ConnectSignInEvent.SignIn -> signIn.start()
            ConnectSignInEvent.ContinueToGithub -> signIn.reopenBrowser()
            ConnectSignInEvent.CancelSignIn -> signIn.cancel()
            ConnectSignInEvent.PairInstead -> _nav.tryEmit(HostsNav.PairingCode)
            ConnectSignInEvent.OwnServer -> _nav.tryEmit(HostsNav.Settings)
        }
    }

    /** The app came back to the foreground: poll a waiting sign-in, and recheck a policy-off host. */
    fun onResume() {
        signIn.pollNow()
        if (cover.value is HostCover.PolicyOff) sessions.activeHostId.value?.let(::openHost)
    }

    fun onNoComputers(event: NoComputersEvent) {
        when (event) {
            NoComputersEvent.AddComputer -> _nav.tryEmit(HostsNav.AddHost)
            NoComputersEvent.OpenSettings -> _nav.tryEmit(HostsNav.Settings)
            NoComputersEvent.SignOut -> viewModelScope.launch { hosts.signOut() }
            is NoComputersEvent.Restore -> viewModelScope.launch {
                if (!hosts.setArchived(event.id, false)) pickerLocal.update { it.copy(error = HostsCopy.ERROR_ARCHIVE) }
            }
        }
    }

    /** The reconnecting strip. Retry cuts the backoff short (`HostSessionManager.startHost` expedites a running host). */
    fun onStrip(event: ReconnectStripEvent) {
        when (event) {
            ReconnectStripEvent.RetryNow -> sessions.activeHostId.value?.let(::openHost)
            ReconnectStripEvent.SwitchComputer -> switchComputer()
        }
    }

    fun onPaired(event: PairedEvent) {
        when (event) {
            PairedEvent.OpenChats -> _nav.tryEmit(HostsNav.BackToShell)
            PairedEvent.AddAnother -> _nav.tryEmit(HostsNav.AddAnother)
            is PairedEvent.Pending -> onPending(event.event)
        }
    }

    // ---- picker --------------------------------------------------------------------------

    private fun switchComputer() {
        if (cover.value != HostCover.None) _coverPicker.value = true else _nav.tryEmit(HostsNav.SwitchComputer)
    }

    /** Returns true when the event closes the picker (the shell owns its visibility). */
    fun onPicker(event: HostPickerEvent): Boolean = pickerEvent(event).also { closes -> if (closes) _coverPicker.value = false }

    private fun pickerEvent(event: HostPickerEvent): Boolean {
        when (event) {
            HostPickerEvent.Close -> {
                pickerLocal.update { it.copy(logCopied = false) }
                return true
            }
            is HostPickerEvent.SelectHost -> {
                pickerLocal.update { it.copy(logCopied = false) }
                // A chat belongs to one host: switching hosts goes back to the workspace root.
                if (event.id != sessions.activeHostId.value) _nav.tryEmit(HostsNav.BackToShell)
                openHost(event.id)
                return true
            }
            HostPickerEvent.Refresh -> viewModelScope.launch { hosts.refreshFleet() }
            HostPickerEvent.AddHost -> {
                _nav.tryEmit(HostsNav.AddHost)
                return true
            }
            HostPickerEvent.OpenRemoteAccessSettings -> {
                _nav.tryEmit(HostsNav.Settings)
                return true
            }
            HostPickerEvent.CopyConnectionLog -> {
                _clipboard.tryEmit(connectionReport())
                pickerLocal.update { it.copy(logCopied = true) }
            }
            is HostPickerEvent.StartRename -> pickerLocal.update { local ->
                val name = hosts.hosts.value?.firstOrNull { it.hostId == event.id }?.name.orEmpty()
                local.copy(renamingId = event.id, renameValue = name, renameError = null)
            }
            is HostPickerEvent.RenameValueChange -> pickerLocal.update { it.copy(renameValue = event.value) }
            HostPickerEvent.SaveRename -> saveRename()
            HostPickerEvent.CancelRename -> pickerLocal.update { it.copy(renamingId = null, renameValue = "", renameError = null) }
            is HostPickerEvent.ToggleArchive -> viewModelScope.launch {
                val host = hosts.hosts.value?.firstOrNull { it.hostId == event.id } ?: return@launch
                if (!hosts.setArchived(event.id, !host.archived)) pickerLocal.update { it.copy(error = HostsCopy.ERROR_ARCHIVE) }
            }
            is HostPickerEvent.RequestRemove -> pickerLocal.update { local ->
                local.copy(removeTarget = picker.value.let { p -> (p.hosts + p.archived).firstOrNull { it.id == event.id } }, removeError = null)
            }
            HostPickerEvent.ConfirmRemove -> confirmRemove()
            HostPickerEvent.DismissRemove -> pickerLocal.update { it.copy(removeTarget = null, removing = false, removeError = null) }
            is HostPickerEvent.Offline -> Unit
        }
        return false
    }

    private fun connectionReport(): String = ConnectionReport.build(hosts, sessions, connectionLog)

    private fun saveRename() {
        val local = pickerLocal.value
        val id = local.renamingId ?: return
        val name = local.renameValue.trim()
        if (name.isEmpty()) {
            pickerLocal.update { it.copy(renameError = HostsCopy.ERROR_ENTER_HOST_NAME) }
            return
        }
        viewModelScope.launch {
            if (hosts.rename(id, name)) {
                pickerLocal.update { it.copy(renamingId = null, renameValue = "", renameError = null) }
            } else {
                pickerLocal.update { it.copy(renameError = HostsCopy.ERROR_RENAME) }
            }
        }
    }

    private fun confirmRemove() {
        val target = pickerLocal.value.removeTarget ?: return
        pickerLocal.update { it.copy(removing = true, removeError = null) }
        viewModelScope.launch {
            if (hosts.remove(target.id)) {
                pickerLocal.update { it.copy(removeTarget = null, removing = false) }
            } else {
                pickerLocal.update { it.copy(removing = false, removeError = HostsCopy.ERROR_REMOVE) }
            }
        }
    }

    fun openHost(hostId: String) {
        opening(hostId)
    }

    private fun opening(hostId: String): Job = viewModelScope.launch {
        when (val result = hosts.open(hostId)) {
            OpenHostResult.Started -> coverLocal.update { it.copy(error = null) }
            is OpenHostResult.NeedsPairing -> coverLocal.update { it.copy(error = result.message) }
            is OpenHostResult.Failed -> coverLocal.update { it.copy(error = result.message) }
        }
    }

    /** The computer on screen, by host id. */
    val shownHost: StateFlow<String?> get() = sessions.activeHostId

    fun isShown(hostId: String): Boolean = shownHost.value == hostId

    /** Shows [hostId] for a chat on it, and waits until chats can be opened there. False when it is not saved. */
    suspend fun show(hostId: String): Boolean {
        val saved = hosts.hosts.filterNotNull().first()
        if (saved.none { it.hostId == hostId && !it.archived }) return false
        val opening = if (isShown(hostId)) null else opening(hostId)
        val shown = withTimeoutOrNull(SHOW_MS) { sessions.workspace.first { it?.hostId == hostId } } != null
        // Later it would take the screen from under the person.
        if (!shown) opening?.cancel()
        return shown
    }

    // ---- gates ---------------------------------------------------------------------------

    fun onPending(event: DevicePendingEvent) {
        val hostId = sessions.activeHostId.value ?: return
        when (event) {
            DevicePendingEvent.Cancel, DevicePendingEvent.UseAnotherComputer -> viewModelScope.launch { pickOther(hostId) }
            DevicePendingEvent.PairAgain -> _nav.tryEmit(HostsNav.AddHost)
            DevicePendingEvent.ApproveAnotherWay -> coverLocal.update { it.copy(otherWayOpen = true) }
            DevicePendingEvent.DismissOtherWay -> coverLocal.update { it.copy(otherWayOpen = false) }
            DevicePendingEvent.CopyApproveCommand -> {
                val code = (sessions.links.value[hostId] as? LinkState.Pending)?.approvalCode?.filter { !it.isWhitespace() } ?: return
                _clipboard.tryEmit(ConnectText.approveCommand(code))
            }
        }
    }

    fun onPolicyOff(event: RemotePolicyOffEvent) {
        when (event) {
            RemotePolicyOffEvent.UseAnotherComputer -> switchComputer()
            RemotePolicyOffEvent.CheckAgain -> {
                val hostId = sessions.activeHostId.value ?: return
                viewModelScope.launch {
                    coverLocal.update { it.copy(checking = true) }
                    openHost(hostId)
                    // A refusal comes back over the socket; give it a moment before the button settles.
                    delay(CHECK_SETTLE_MS)
                    coverLocal.update { it.copy(checking = false) }
                }
            }
        }
    }

    fun onOffline(event: OfflineHostEvent) {
        when (event) {
            is OfflineHostEvent.SwitchHost -> {
                _nav.tryEmit(HostsNav.BackToShell)
                openHost(event.id)
            }
            OfflineHostEvent.Retry -> sessions.activeHostId.value?.let(::openHost)
            OfflineHostEvent.PairAgain -> _nav.tryEmit(HostsNav.AddHost)
            OfflineHostEvent.SwitchComputer -> switchComputer()
            OfflineHostEvent.CopyLog -> {
                _clipboard.tryEmit(connectionReport())
                coverLocal.update { it.copy(logCopied = true) }
            }
            is OfflineHostEvent.Chats -> when (val chats = event.event) {
                OfflineHostChatsEvent.Reconnect -> {
                    val link = sessions.activeHostId.value?.let { sessions.links.value[it] }
                    if (link is LinkState.NeedsPairing || link is LinkState.Refused || coverLocal.value.error != null) {
                        _nav.tryEmit(HostsNav.AddHost)
                    } else {
                        sessions.activeHostId.value?.let(::openHost)
                    }
                }
                is OfflineHostChatsEvent.OpenChat -> openCachedChat(chats.id)
                OfflineHostChatsEvent.BackToChats -> offlineLocal.update { it.copy(reader = null) }
                OfflineHostChatsEvent.ToggleArchive -> toggleOfflineArchive()
            }
        }
    }

    /** Opens one cached chat in the offline screen's read-only reader (`OfflineHostChats.tsx:128-167`). */
    private fun openCachedChat(chatId: String) {
        val hostId = sessions.activeHostId.value ?: return
        val title = (cover.value as? HostCover.Offline)?.state?.chats?.chats?.firstOrNull { it.id == chatId }?.title ?: chatId
        viewModelScope.launch {
            val messages = offlineChats.messages(hostId, chatId).map { message ->
                CachedMessageUi(if (message.fromUser) CachedRole.User else CachedRole.Agent, message.text)
            }
            offlineLocal.update { it.copy(reader = OpenReader(hostId, CachedChatReaderUi(chatId, title, messages))) }
        }
    }

    private fun toggleOfflineArchive() {
        val hostId = sessions.activeHostId.value ?: return
        val host = hosts.hosts.value?.firstOrNull { it.hostId == hostId } ?: return
        offlineLocal.update { it.copy(archiveError = null) }
        viewModelScope.launch {
            if (!hosts.setArchived(hostId, !host.archived)) offlineLocal.update { it.copy(archiveError = HostsCopy.ERROR_ARCHIVE_STATE) }
        }
    }

    /** Cancel on the pending cover: another saved computer, or Add host when this is the only one. */
    private suspend fun pickOther(hostId: String) {
        val other = hosts.hosts.value.orEmpty().firstOrNull { !it.archived && it.hostId != hostId }
        if (other == null) {
            _nav.tryEmit(HostsNav.AddHost)
            return
        }
        hosts.open(other.hostId)
    }

    // ---- add host ------------------------------------------------------------------------

    fun onAddHost(event: AddHostEvent) {
        when (event) {
            AddHostEvent.Back -> _nav.tryEmit(HostsNav.Back)
            is AddHostEvent.SelectTab -> addTab.value = event.tab
            AddHostEvent.ScanQr -> _nav.tryEmit(HostsNav.ScanQr)
            AddHostEvent.ShareDownload -> _share.tryEmit(ConnectText.DOWNLOAD_URL)
            AddHostEvent.CopyServerCommand -> _clipboard.tryEmit(ConnectText.serverCommand(hosts.account.value.login))
        }
    }

    /**
     * One field for a pairing link, a bare pairing code or an address. A bare code also needs the
     * computer's address (`HostsPort.pairWithCode`), so the address field appears for it.
     */
    fun onPairingCode(event: PairingCodeEvent) {
        when (event) {
            PairingCodeEvent.Back -> _nav.tryEmit(HostsNav.Back)
            PairingCodeEvent.ScanInstead -> _nav.tryEmit(HostsNav.ScanQr)
            is PairingCodeEvent.ValueChange -> _code.update {
                it.copy(value = event.value, askAddress = HostsLogic.pairingCodeValid(event.value), error = null)
            }
            is PairingCodeEvent.AddressChange -> _code.update { it.copy(address = event.address, addressError = null) }
            PairingCodeEvent.Submit -> submitCode()
        }
    }

    private fun submitCode() {
        val state = _code.value
        if (state.submitting) return
        val busy: ((PairingCodeUiState) -> PairingCodeUiState) -> Unit = { f -> _code.update(f) }
        PairingDeepLink.parse(state.value)?.let { link ->
            pairVia<PairingCodeUiState>(link, busy) { s, submitting, error -> s.copy(submitting = submitting, error = error) }
            return
        }
        if (HostsLogic.pairingCodeValid(state.value)) {
            val address = HostsLogic.parseAddHostInput(state.address) as? AddHostInput.Address
            if (address == null) {
                _code.update { it.copy(askAddress = true, addressError = HostsCopy.ERROR_INVALID_ADDRESS) }
                return
            }
            _code.update { it.copy(submitting = true, error = null, addressError = null) }
            viewModelScope.launch {
                finish(hosts.pairWithCode(address.url, state.value.trim())) { error -> _code.update { it.copy(submitting = false, error = error) } }
            }
            return
        }
        when (val input = HostsLogic.parseAddHostInput(state.value)) {
            AddHostInput.Invalid -> _code.update { it.copy(error = HostsCopy.ERROR_INVALID_ADDRESS) }
            is AddHostInput.PairingLink -> pairVia<PairingCodeUiState>(input, busy) { s, submitting, error -> s.copy(submitting = submitting, error = error) }
            is AddHostInput.Address -> {
                _code.update { it.copy(submitting = true, error = null) }
                viewModelScope.launch {
                    finish(hosts.openAddress(input.url)) { error -> _code.update { it.copy(submitting = false, error = error) } }
                }
            }
        }
    }

    fun onScan(event: ScanQrEvent) {
        when (event) {
            ScanQrEvent.Back -> _nav.tryEmit(HostsNav.Back)
            ScanQrEvent.RequestPermission -> _scan.update { it.copy(rationaleVisible = false) }
            ScanQrEvent.PermissionGranted -> _scan.update { it.copy(permission = CameraPermission.Granted, scanning = true, rationaleVisible = false) }
            ScanQrEvent.PermissionDenied -> _scan.update {
                it.copy(
                    permission = if (it.permission == CameraPermission.Denied) CameraPermission.PermanentlyDenied else CameraPermission.Denied,
                    rationaleVisible = false,
                )
            }
            ScanQrEvent.DismissRationale -> _scan.update { it.copy(rationaleVisible = false) }
            ScanQrEvent.OpenSettings -> Unit
            ScanQrEvent.ToggleTorch -> _scan.update { it.copy(torchOn = !it.torchOn) }
            ScanQrEvent.EnterCodeInstead -> _nav.tryEmit(HostsNav.PairingCode)
            is ScanQrEvent.CodeScanned -> {
                if (!_scan.value.scanning || _scan.value.connecting) return
                val link = PairingDeepLink.parse(event.raw)
                if (link == null) {
                    _scan.update { it.copy(error = HostsCopy.ERROR_PAIRING_LINK_DAMAGED) }
                    return
                }
                // A good read clears the last bad one; a refusal shows until the next scan.
                pairVia<ScanQrUiState>(link, { f -> _scan.update(f) }) { s, busy, error ->
                    s.copy(connecting = busy, scanning = true, error = error)
                }
            }
        }
    }

    /** A pairing link from a deep link (App Link or `troupe://pair`). */
    fun onDeepLink(uri: String): Boolean {
        val link = PairingDeepLink.parse(uri) ?: return false
        viewModelScope.launch {
            finish(hosts.pair(link)) { error -> coverLocal.update { it.copy(error = error) } }
        }
        return true
    }

    private fun <S> pairVia(
        link: AddHostInput.PairingLink,
        update: ((S) -> S) -> Unit,
        set: (S, Boolean, String?) -> S,
    ) {
        update { set(it, true, null) }
        viewModelScope.launch {
            finish(hosts.pair(link)) { error -> update { set(it, false, error) } }
        }
    }

    private suspend fun finish(result: OpenHostResult, onError: (String) -> Unit) {
        when (result) {
            OpenHostResult.Started -> {
                resetForms()
                coverLocal.update { it.copy(error = null) }
                _nav.emit(HostsNav.Paired)
            }
            is OpenHostResult.NeedsPairing -> onError(result.message)
            is OpenHostResult.Failed -> onError(result.message)
        }
    }

    private fun resetForms() {
        _code.value = PairingCodeUiState()
        _scan.update { ScanQrUiState(permission = it.permission) }
        addTab.value = null
    }

    private suspend fun openInitialHost() {
        val saved = hosts.hosts.filterNotNull().first()
        if (sessions.activeHostId.value != null) return
        val visible = saved.filter { !it.archived }
        if (visible.isEmpty()) {
            // A first sign-in fills the saved hosts from the fleet; open the first one then.
            hosts.hosts.filterNotNull().first { list -> list.any { !it.archived } }
            return openInitialHost()
        }
        val last = lastPlace.load().hostId.let { askedFor() ?: it }
        val pick = visible.firstOrNull { it.hostId == last }
            ?: visible.firstOrNull { hosts.fleet.value.online[it.hostId] == true }
            ?: visible.first()
        when (val result = hosts.open(pick.hostId)) {
            OpenHostResult.Started -> Unit
            is OpenHostResult.NeedsPairing -> coverLocal.update { it.copy(error = result.message) }
            is OpenHostResult.Failed -> coverLocal.update { it.copy(error = result.message) }
        }
    }

    /** A reader belongs to the host it was opened on. */
    private data class OpenReader(val hostId: String, val reader: CachedChatReaderUi)

    private data class OfflineLocal(val reader: OpenReader? = null, val archiveError: String? = null)

    private companion object {
        const val TICK_MS = 1_000L
        const val FLEET_POLL_MS = 5_000L
        const val CHECK_SETTLE_MS = 1_500L
        const val SHOW_MS = 5_000L
    }
}

private val CLOCK_TIME: DateTimeFormatter = DateTimeFormatter.ofPattern("H:mm")

/** "9:40" in the phone's zone: when the shown chats were last live. */
private fun clockTime(epochMs: Long): String = CLOCK_TIME.format(Instant.ofEpochMilli(epochMs).atZone(ZoneId.systemDefault()))
