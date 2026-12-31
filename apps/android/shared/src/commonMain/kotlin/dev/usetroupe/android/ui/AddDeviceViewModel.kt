package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DevicesApi
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.domain.PairingResult
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.platform.elapsedRealtime
import dev.usetroupe.android.feature.hosts.AddDeviceStage
import dev.usetroupe.android.feature.hosts.AddDeviceUiState
import dev.usetroupe.android.feature.hosts.DevicesCopy
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/** Makes the link that lets one new device ask, and watches for that device. */
class AddDeviceViewModel(
    private val sessions: SessionPort,
    hosts: HostsPort,
    /** Goes on while the phone sleeps, as the computer's clock does. */
    private val elapsed: () -> Long = ::elapsedRealtime,
) : ViewModel() {
    private val stage = MutableStateFlow<AddDeviceStage>(AddDeviceStage.Making)
    private var hostId: String? = null
    private var job: Job? = null

    private val _arrived = MutableSharedFlow<Arrival>()

    /** A new device asked, or got in where the computer does not ask first: the Devices page shows it. */
    val arrived: SharedFlow<Arrival> = _arrived.asSharedFlow()

    val state: StateFlow<AddDeviceUiState> = combine(stage, sessions.links, sessions.activeHostId, hosts.hosts) { stage, links, id, saved ->
        AddDeviceUiState(saved?.firstOrNull { it.hostId == id }?.name.orEmpty(), links[id] is LinkState.Connected, stage)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), AddDeviceUiState())

    /** The link the page shows, for Copy and Share. */
    val link: String? get() = (stage.value as? AddDeviceStage.Ready)?.url

    /**
     * The page is on the screen. The link that still works stays, so turning the phone does not make
     * another. When this visit was there before ([again]), what came of its link stays too: a new one
     * is made on "New code".
     */
    fun open(again: Boolean = false) {
        val shown = job?.isActive == true || again && (stage.value == AddDeviceStage.Expired || stage.value is AddDeviceStage.Failed)
        if (!shown || hostId != sessions.workspace.value?.hostId) newCode()
    }

    fun newCode() {
        job?.cancel()
        stage.value = AddDeviceStage.Making
        val workspace = sessions.workspace.value
        hostId = workspace?.hostId
        val api = workspace?.devices
        if (api == null) {
            stage.value = AddDeviceStage.Failed(DevicesCopy.ADD_OFFLINE)
            return
        }
        job = viewModelScope.launch { offer(api) }
    }

    private suspend fun offer(api: DevicesApi) {
        val known = api.state.value.ids()
        when (val made = api.createPairing()) {
            is PairingResult.Ready -> {
                val new = merge(newDevices(api, known), countDown(made.url)).first()
                stage.value = AddDeviceStage.Expired
                if (new != null) _arrived.emit(Arrival(DevicesMapping.name(new), waits = new.ask != null))
            }
            PairingResult.NotAllowed -> stage.value = AddDeviceStage.Failed(DevicesCopy.LOST_ACCESS, canRetry = false)
            PairingResult.NoRoute -> stage.value = AddDeviceStage.Failed(DevicesCopy.NO_ROUTE)
            PairingResult.TooOld -> stage.value = AddDeviceStage.Failed(DevicesCopy.updateToAdd(state.value.computer), canRetry = false)
            PairingResult.TooManyWaiting -> stage.value = AddDeviceStage.Failed(DevicesCopy.TOO_MANY)
            is PairingResult.Failed -> stage.value = AddDeviceStage.Failed(made.message ?: DevicesCopy.LINK_FAILED)
        }
    }

    /** Shows the link while it works, then gives null. */
    private fun countDown(url: String): Flow<ComputerDevice?> = flow {
        val end = elapsed() + PairingResult.LIVES_MS
        var left = PairingResult.LIVES_MS
        while (left > 0) {
            stage.value = AddDeviceStage.Ready(url, ((left + 999) / 1_000).toInt())
            delay((left - 1) % 1_000 + 1)
            left = end - elapsed()
        }
        emit(null)
    }

    /** Devices that are not in [known]. Without a list yet its first answer is not taken for new devices. */
    private fun newDevices(api: DevicesApi, known: Set<DeviceId>?): Flow<ComputerDevice?> {
        var before = known
        return api.state.mapNotNull { state ->
            val ids = state.ids() ?: return@mapNotNull null
            val seen = before ?: ids.also { before = it }
            (state as DevicesState.Ready).devices.firstOrNull { it.id !in seen }
        }
    }

    private fun DevicesState.ids(): Set<DeviceId>? = (this as? DevicesState.Ready)?.devices?.map { it.id }?.toSet()

    /** [waits] is false for a device that got in at once. */
    data class Arrival(val name: String, val waits: Boolean)
}
