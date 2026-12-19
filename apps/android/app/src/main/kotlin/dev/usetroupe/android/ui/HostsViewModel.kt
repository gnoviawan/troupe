package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.data.domain.OfflineChat
import dev.usetroupe.android.core.data.domain.OfflineChats
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.feature.hosts.AddHostEvent
import dev.usetroupe.android.feature.hosts.AddHostUiState
import dev.usetroupe.android.feature.hosts.CachedChatReaderUi
import dev.usetroupe.android.feature.hosts.CachedChatUi
import dev.usetroupe.android.feature.hosts.CachedMessageUi
import dev.usetroupe.android.feature.hosts.CachedRole
import dev.usetroupe.android.feature.hosts.CameraPermission
import dev.usetroupe.android.feature.hosts.ConnectGateMode
import dev.usetroupe.android.feature.hosts.ConnectGateStage
import dev.usetroupe.android.feature.hosts.ConnectSignInEvent
import dev.usetroupe.android.feature.hosts.ConnectSignInUiState
import dev.usetroupe.android.feature.hosts.DevicePendingEvent
import dev.usetroupe.android.feature.hosts.DevicePendingStatus
import dev.usetroupe.android.feature.hosts.DevicePendingUiState
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.HostPickerUiState
import dev.usetroupe.android.feature.hosts.HostsCopy
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.feature.hosts.ManualUrlEvent
import dev.usetroupe.android.feature.hosts.ManualUrlUiState
import dev.usetroupe.android.feature.hosts.OfflineHostChatsEvent
import dev.usetroupe.android.feature.hosts.OfflineHostChatsUi
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.OfflineHostUiState
import dev.usetroupe.android.feature.hosts.PairingCodeEvent
import dev.usetroupe.android.feature.hosts.PairingCodeUiState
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
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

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

    /** Needs pairing again, or refused for good: the offline screen with its action. */
    data class Offline(val state: OfflineHostUiState) : HostCover
}

/** Navigation the hosts flows ask for. */
enum class HostsNav { AddHost, ScanQr, PairingCode, ManualUrl, Back, BackToShell }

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
    private val connectionLog: (hostId: String?) -> List<String> = { ConnectionLog.lines(it, LOG_LINES) },
    private val offlineChats: OfflineChats = OfflineChats.None,
    private val offlineAfterMs: Long = OFFLINE_AFTER_MS,
) : ViewModel() {
    private val _nav = MutableSharedFlow<HostsNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<HostsNav> = _nav.asSharedFlow()

    private val _clipboard = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Text the screen puts on the clipboard ("Copy connection log"). */
    val clipboard: SharedFlow<String> = _clipboard.asSharedFlow()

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
            SignInState.Idle, SignInState.Done -> ConnectSignInUiState(mode = ConnectGateMode.Hosted)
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

    private val coverLocal = MutableStateFlow(CoverLocal())

    /** The cached-chat reader and the archive error of the offline screen. */
    private val offlineLocal = MutableStateFlow(OfflineLocal())

    /**
     * The shown host has been retrying for [offlineAfterMs] without a break: the web client's
     * unreachable budget (`INITIAL_UNREACHABLE_BUDGET_MS`, `ws-transport.ts:369`), after which
     * it shows the offline screen until the host answers again.
     */
    @OptIn(ExperimentalCoroutinesApi::class)
    private val unreachable: Flow<Boolean> = combine(sessions.links, sessions.activeHostId) { links, id ->
        links[id] is LinkState.Reconnecting
    }.distinctUntilChanged().transformLatest { reconnecting ->
        emit(false)
        if (reconnecting) {
            delay(offlineAfterMs)
            emit(true)
        }
    }.distinctUntilChanged()

    @OptIn(ExperimentalCoroutinesApi::class)
    val cover: StateFlow<HostCover> = combine(
        sessions.links,
        sessions.activeHostId,
        hosts.hosts,
        coverLocal,
        unreachable,
    ) { links, activeId, saved, local, away ->
        val host = saved?.firstOrNull { it.hostId == activeId }
        host to cover(links[activeId], host, local, away)
    }.distinctUntilChanged().flatMapLatest { (host, base) ->
        if (host != null && base is HostCover.Offline) withCachedChats(host, base) else flowOf(base)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), HostCover.None)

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
                    archived = host.archived,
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

    private val _addHost = MutableStateFlow(AddHostUiState())
    val addHost: StateFlow<AddHostUiState> = _addHost.asStateFlow()
    private val _manual = MutableStateFlow(ManualUrlUiState())
    val manual: StateFlow<ManualUrlUiState> = _manual.asStateFlow()
    private val _code = MutableStateFlow(PairingCodeUiState())
    val code: StateFlow<PairingCodeUiState> = _code.asStateFlow()
    private val _scan = MutableStateFlow(ScanQrUiState())
    val scan: StateFlow<ScanQrUiState> = _scan.asStateFlow()

    init {
        viewModelScope.launch { openInitialHost() }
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
            // Direct-server access tokens are a compat path the native app does not offer (connect-relay §1.3).
            is ConnectSignInEvent.TokenChange, ConnectSignInEvent.SubmitToken -> Unit
        }
    }

    /** The app came back to the foreground: poll a waiting sign-in at once. */
    fun onResume() = signIn.pollNow()

    // ---- picker --------------------------------------------------------------------------

    /** Returns true when the event closes the picker (the shell owns its visibility). */
    fun onPicker(event: HostPickerEvent): Boolean {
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
            HostPickerEvent.OpenRemoteAccessSettings -> Unit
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

    /**
     * The shown host's connection steps for a bug report: which computer, how it stands, the
     * routes it has, then the newest [LOG_LINES] log lines. Nothing secret is in any of them.
     */
    private fun connectionReport(): String {
        val hostId = sessions.activeHostId.value
        val host = hosts.hosts.value?.firstOrNull { it.hostId == hostId }
        val link = hostId?.let { sessions.links.value[it] }
        val header = buildList {
            add("Troupe connection log")
            add("Computer: ${host?.name ?: "none"} (${hostId ?: "no computer shown"})")
            add("State: ${describe(link)}")
            host?.routes?.forEach { add("Route: ${it.kind.wire} ${it.url}") }
            add("Fleet online: ${hostId?.let { hosts.fleet.value.online[it] } ?: "unknown"}")
        }
        val lines = connectionLog(hostId).ifEmpty { listOf("(no connection steps logged yet)") }
        return ConnectionLog.redact((header + "" + lines).joinToString("\n"))
    }

    private fun describe(link: LinkState?): String = when (link) {
        null -> "not started"
        is LinkState.Reconnecting -> "reconnecting, attempt ${link.attempt}${link.detail?.let { ": $it" }.orEmpty()}"
        is LinkState.Refused -> "refused: ${link.message}"
        LinkState.Offline -> "offline"
        LinkState.Connecting -> "connecting"
        is LinkState.Connected -> "connected, write=${link.write}"
        is LinkState.Pending -> "waiting for approval"
        is LinkState.NeedsPairing -> if (link.rejected) "rejected by the owner" else "needs pairing"
        LinkState.PolicyOff -> "remote access is off"
    }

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
        viewModelScope.launch {
            when (val result = hosts.open(hostId)) {
                OpenHostResult.Started -> coverLocal.update { it.copy(error = null) }
                is OpenHostResult.NeedsPairing -> coverLocal.update { it.copy(error = result.message) }
                is OpenHostResult.Failed -> coverLocal.update { it.copy(error = result.message) }
            }
        }
    }

    // ---- gates ---------------------------------------------------------------------------

    fun onPending(event: DevicePendingEvent) {
        val hostId = sessions.activeHostId.value ?: return
        when (event) {
            DevicePendingEvent.Cancel -> viewModelScope.launch { pickOther(hostId) }
            DevicePendingEvent.PairAgain -> _nav.tryEmit(HostsNav.AddHost)
        }
    }

    fun onPolicyOff(event: RemotePolicyOffEvent) {
        when (event) {
            RemotePolicyOffEvent.TryAgain -> sessions.activeHostId.value?.let(::openHost)
        }
    }

    fun onOffline(event: OfflineHostEvent) {
        when (event) {
            is OfflineHostEvent.SwitchHost -> {
                _nav.tryEmit(HostsNav.BackToShell)
                openHost(event.id)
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

    private suspend fun pickOther(hostId: String) {
        val other = hosts.hosts.value.orEmpty().firstOrNull { !it.archived && it.hostId != hostId } ?: return
        hosts.open(other.hostId)
    }

    // ---- add host ------------------------------------------------------------------------

    fun onAddHost(event: AddHostEvent) {
        when (event) {
            AddHostEvent.Back -> _nav.tryEmit(HostsNav.Back)
            AddHostEvent.ScanQr -> _nav.tryEmit(HostsNav.ScanQr)
            AddHostEvent.EnterPairingCode -> _nav.tryEmit(HostsNav.PairingCode)
            AddHostEvent.EnterAddress -> _nav.tryEmit(HostsNav.ManualUrl)
        }
    }

    fun onManualUrl(event: ManualUrlEvent) {
        when (event) {
            ManualUrlEvent.Back -> _nav.tryEmit(HostsNav.Back)
            ManualUrlEvent.ScanInstead -> _nav.tryEmit(HostsNav.ScanQr)
            is ManualUrlEvent.ValueChange -> _manual.update { it.copy(value = event.value, error = null) }
            ManualUrlEvent.Submit -> submitAddress(_manual.value.value)
        }
    }

    private fun submitAddress(raw: String) {
        when (val input = HostsLogic.parseAddHostInput(raw)) {
            AddHostInput.Invalid -> _manual.update { it.copy(error = HostsCopy.ERROR_INVALID_ADDRESS) }
            is AddHostInput.PairingLink -> pairVia<ManualUrlUiState>(input, { f -> _manual.update(f) }) { s, busy, error -> s.copy(submitting = busy, error = error) }
            is AddHostInput.Address -> {
                _manual.update { it.copy(submitting = true, error = null) }
                viewModelScope.launch {
                    finish(hosts.openAddress(input.url)) { error -> _manual.update { it.copy(submitting = false, error = error) } }
                }
            }
        }
    }

    fun onPairingCode(event: PairingCodeEvent) {
        when (event) {
            PairingCodeEvent.Back -> _nav.tryEmit(HostsNav.Back)
            PairingCodeEvent.ScanInstead -> _nav.tryEmit(HostsNav.ScanQr)
            is PairingCodeEvent.CodeChange -> _code.update { it.copy(code = event.code, error = null) }
            is PairingCodeEvent.AddressChange -> _code.update { it.copy(address = event.address, addressError = null) }
            PairingCodeEvent.Submit -> submitCode()
        }
    }

    private fun submitCode() {
        val state = _code.value
        PairingDeepLink.parse(state.code)?.let { link ->
            pairVia<PairingCodeUiState>(link, { f -> _code.update(f) }) { s, busy, error -> s.copy(submitting = busy, error = error) }
            return
        }
        val codeOk = HostsLogic.pairingCodeValid(state.code)
        val address = HostsLogic.parseAddHostInput(state.address) as? AddHostInput.Address
        if (!codeOk || address == null) {
            _code.update {
                it.copy(
                    error = if (codeOk) null else HostsCopy.ERROR_PAIRING_LINK_DAMAGED,
                    addressError = if (address == null) HostsCopy.ERROR_INVALID_ADDRESS else null,
                )
            }
            return
        }
        _code.update { it.copy(submitting = true, error = null, addressError = null) }
        viewModelScope.launch {
            finish(hosts.pairWithCode(address.url, state.code)) { error -> _code.update { it.copy(submitting = false, error = error) } }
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
                if (!_scan.value.scanning) return
                val link = PairingDeepLink.parse(event.raw)
                if (link == null) {
                    _scan.update { it.copy(error = HostsCopy.ERROR_PAIRING_LINK_DAMAGED) }
                    return
                }
                pairVia<ScanQrUiState>(link, { f -> _scan.update(f) }) { s, busy, error -> s.copy(scanning = !busy && error == null, error = error) }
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
                _nav.emit(HostsNav.BackToShell)
            }
            is OpenHostResult.NeedsPairing -> onError(result.message)
            is OpenHostResult.Failed -> onError(result.message)
        }
    }

    private fun resetForms() {
        _manual.value = ManualUrlUiState()
        _code.value = PairingCodeUiState()
        _scan.update { ScanQrUiState(permission = it.permission) }
        _addHost.value = AddHostUiState()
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
        val last = lastPlace.load().hostId
        val pick = visible.firstOrNull { it.hostId == last }
            ?: visible.firstOrNull { hosts.fleet.value.online[it.hostId] == true }
            ?: visible.first()
        when (val result = hosts.open(pick.hostId)) {
            OpenHostResult.Started -> Unit
            is OpenHostResult.NeedsPairing -> coverLocal.update { it.copy(error = result.message) }
            is OpenHostResult.Failed -> coverLocal.update { it.copy(error = result.message) }
        }
    }

    private data class CoverLocal(val error: String? = null)

    /** A reader belongs to the host it was opened on. */
    private data class OpenReader(val hostId: String, val reader: CachedChatReaderUi)

    private data class OfflineLocal(val reader: OpenReader? = null, val archiveError: String? = null)

    private companion object {
        /** How many log lines "Copy connection log" takes. */
        const val LOG_LINES = 200

        /** `INITIAL_UNREACHABLE_BUDGET_MS` (`lib/acp-transport/ws-transport.ts:369`). */
        const val OFFLINE_AFTER_MS = 10_000L
    }

    private fun cover(link: LinkState?, host: SavedHost?, local: CoverLocal, unreachable: Boolean): HostCover {
        host ?: return HostCover.None
        val name = host.name
        fun offline(needsPairing: Boolean, message: String?, reconnecting: Boolean = false) = HostCover.Offline(
            OfflineHostUiState(
                hostName = name,
                activeHostLabel = name,
                chats = OfflineHostChatsUi(hostName = name, needsPairing = needsPairing, reconnecting = reconnecting),
                error = message,
            ),
        )
        return when (link) {
            is LinkState.Pending -> HostCover.Pending(DevicePendingUiState(DevicePendingStatus.Waiting, approvalCode = link.approvalCode))
            is LinkState.NeedsPairing -> if (link.rejected) {
                HostCover.Pending(DevicePendingUiState(DevicePendingStatus.Rejected))
            } else {
                offline(needsPairing = true, message = local.error)
            }
            LinkState.PolicyOff -> HostCover.PolicyOff(RemotePolicyOffUiState())
            is LinkState.Refused -> offline(needsPairing = false, message = link.message)
            // The link keeps retrying on its own (no Reconnect button for a drop), so the banner
            // reads "Reconnecting…" until the host answers and the cover goes away.
            is LinkState.Reconnecting -> when {
                local.error != null -> offline(needsPairing = true, message = local.error)
                unreachable -> offline(needsPairing = false, message = null, reconnecting = true)
                else -> HostCover.None
            }
            else -> if (local.error != null && link !is LinkState.Connected) offline(needsPairing = true, message = local.error) else HostCover.None
        }
    }
}
