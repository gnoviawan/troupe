package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.DevicesApi
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.domain.PairingResult
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.feature.hosts.AddDeviceStage
import dev.usetroupe.android.feature.hosts.AddDeviceUiState
import dev.usetroupe.android.feature.hosts.DevicesCopy
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Makes the link that lets one new device ask, and watches for that device. */
class AddDeviceViewModel(private val sessions: SessionPort, hosts: HostsPort) : ViewModel() {
    private val stage = MutableStateFlow<AddDeviceStage>(AddDeviceStage.Making)
    private var hostId: String? = null
    private var job: Job? = null

    private val _arrived = MutableSharedFlow<Unit>()

    /** A new device asked, or got in where the computer does not ask first: the Devices page shows it. */
    val arrived: SharedFlow<Unit> = _arrived.asSharedFlow()

    val state: StateFlow<AddDeviceUiState> = combine(stage, sessions.links, sessions.activeHostId, hosts.hosts) { stage, links, id, saved ->
        AddDeviceUiState(saved?.firstOrNull { it.hostId == id }?.name.orEmpty(), links[id] is LinkState.Connected, stage)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), AddDeviceUiState())

    /** The link the page shows, for Copy and Share. */
    val link: String? get() = (stage.value as? AddDeviceStage.Ready)?.url

    /** The page opened: the link that still works stays, so turning the phone does not make another. */
    fun open() {
        if (job?.isActive != true || hostId != sessions.workspace.value?.hostId) newCode()
    }

    fun newCode() {
        job?.cancel()
        stage.value = AddDeviceStage.Making
        val workspace = sessions.workspace.value
        hostId = workspace?.hostId
        val api = workspace?.devices
        if (api == null) {
            stage.value = AddDeviceStage.Failed(DevicesCopy.OFFLINE)
            return
        }
        job = viewModelScope.launch { offer(api) }
    }

    private suspend fun offer(api: DevicesApi) {
        var known = api.state.value.ids()
        when (val made = api.createPairing()) {
            is PairingResult.Ready -> {
                val asked = withTimeoutOrNull(PairingResult.LIVES_MS) {
                    val clock = launch { countDown(made.url) }
                    api.state.first { state ->
                        val ids = state.ids()
                        val before = known ?: ids.also { known = it }
                        ids != null && before != null && (ids - before).isNotEmpty()
                    }
                    clock.cancel()
                }
                stage.value = AddDeviceStage.Expired
                if (asked != null) _arrived.emit(Unit)
            }
            PairingResult.NotAllowed -> stage.value = AddDeviceStage.Failed(DevicesCopy.LOST_ACCESS, canRetry = false)
            PairingResult.NoRoute -> stage.value = AddDeviceStage.Failed(DevicesCopy.NO_ROUTE)
            PairingResult.TooManyWaiting -> stage.value = AddDeviceStage.Failed(DevicesCopy.TOO_MANY)
            is PairingResult.Failed -> stage.value = AddDeviceStage.Failed(made.message ?: DevicesCopy.LINK_FAILED)
        }
    }

    private suspend fun countDown(url: String) {
        for (left in (PairingResult.LIVES_MS / 1_000).toInt() downTo 1) {
            stage.value = AddDeviceStage.Ready(url, left)
            delay(1_000)
        }
    }

    /** Null until the list is read, so its first answer is not taken for new devices. */
    private fun DevicesState.ids(): Set<DeviceId>? = (this as? DevicesState.Ready)?.devices?.map { it.id }?.toSet()
}
