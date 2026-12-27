package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.DeviceResult
import dev.usetroupe.android.core.data.domain.DevicesApi
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.feature.hosts.DeviceAskUi
import dev.usetroupe.android.feature.hosts.DeviceConfirm
import dev.usetroupe.android.feature.hosts.DeviceMay
import dev.usetroupe.android.feature.hosts.DeviceRowUi
import dev.usetroupe.android.feature.hosts.DevicesBody
import dev.usetroupe.android.feature.hosts.DevicesCopy
import dev.usetroupe.android.feature.hosts.DevicesEvent
import dev.usetroupe.android.feature.hosts.DevicesUiState
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class DevicesNav {
    Back,
    Add,

    /** This phone was removed: the computer closes, so the app goes back to its first page. */
    Left,
}

/**
 * Who may open the shown computer. Every answer that lets a device do more, takes this phone's own
 * access or removes a device goes through [DevicesUiState.confirm], which keeps the device and the code
 * the user read. What is picked, typed or asked belongs to one computer ([Local.hostId]): after a
 * switch it is gone, so a confirm can never reach another computer.
 */
class DevicesViewModel(
    private val sessions: SessionPort,
    hosts: HostsPort,
    private val clock: () -> Long = System::currentTimeMillis,
) : ViewModel() {
    /** The user's answer so far to one device. A new code starts it over, with View only. */
    private data class Answer(
        val forCode: String?,
        val may: DeviceMay = DeviceMay.ViewOnly,
        val typed: String = "",
        val wrongCode: Boolean = false,
        val busy: Boolean = false,
    )

    private data class Local(
        val hostId: String? = null,
        val answers: Map<String, Answer> = emptyMap(),
        val openedId: String? = null,
        val confirm: DeviceConfirm? = null,
        val busy: Boolean = false,
        val error: String? = null,
    )

    private val local = MutableStateFlow(Local())
    private val _nav = MutableSharedFlow<DevicesNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<DevicesNav> = _nav.asSharedFlow()

    /** This phone's id on each computer, kept over a dropped connection. */
    private val phoneIds = mutableMapOf<String, String>()

    private data class Source(val hostId: String?, val devices: DevicesState)

    @OptIn(ExperimentalCoroutinesApi::class)
    private val source = sessions.workspace.flatMapLatest { ws ->
        ws?.devices?.state?.map { Source(ws.hostId, it) } ?: flowOf(Source(ws?.hostId, DevicesState.Unknown))
    }

    val state: StateFlow<DevicesUiState> = combine(source, sessions.links, hosts.hosts, local) { source, links, saved, all ->
        val link = links[source.hostId] as? LinkState.Connected
        if (source.hostId != null && link?.deviceId != null) phoneIds[source.hostId] = link.deviceId
        val mine = all.takeIf { it.hostId == source.hostId } ?: Local(source.hostId)
        val body = body(source, mine, connected = link != null)
        DevicesUiState(
            computer = saved?.firstOrNull { it.hostId == source.hostId }?.name.orEmpty(),
            connected = link != null,
            body = body,
            changesAllowed = link?.write != false,
            opened = (body as? DevicesBody.Ready)?.devices?.firstOrNull { it.id == mine.openedId },
            confirm = mine.confirm,
            busy = mine.busy || link == null,
            error = mine.error ?: DevicesCopy.OFFLINE.takeIf { link == null && body is DevicesBody.Ready },
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), DevicesUiState())

    private fun body(source: Source, mine: Local, connected: Boolean): DevicesBody = when (val devices = source.devices) {
        DevicesState.Unknown -> if (connected) DevicesBody.Loading else DevicesBody.Note(DevicesCopy.OFFLINE)
        DevicesState.NotAllowed -> DevicesBody.Note(DevicesCopy.NOT_ALLOWED)
        DevicesState.Unsupported -> DevicesBody.Note(DevicesCopy.UNSUPPORTED)
        is DevicesState.Ready -> {
            val now = clock()
            val phoneId = phoneIds[source.hostId]
            DevicesBody.Ready(
                asks = devices.devices.filter { it.ask != null }.sortedByDescending { it.lastSeen }.map { DevicesMapping.ask(it, now).with(mine, connected) },
                devices = devices.devices.filter { it.ask == null }
                    .sortedByDescending { it.lastSeen }
                    .map { DevicesMapping.row(it, thisPhone = it.id.value == phoneId, now = now) }
                    .sortedByDescending { it.thisPhone },
            )
        }
    }

    private fun DeviceAskUi.with(mine: Local, connected: Boolean): DeviceAskUi {
        val answer = mine.answers[id]?.takeIf { it.forCode == code } ?: return copy(busy = !connected)
        return copy(may = answer.may, typed = answer.typed, wrongCode = answer.wrongCode, busy = answer.busy || !connected)
    }

    /** The page opened: what changed while nobody looked. */
    fun refresh() {
        viewModelScope.launch { sessions.workspace.value?.devices?.refresh() }
    }

    fun onEvent(event: DevicesEvent) {
        when (event) {
            DevicesEvent.Back -> _nav.tryEmit(DevicesNav.Back)
            DevicesEvent.Add -> _nav.tryEmit(DevicesNav.Add)
            is DevicesEvent.PickMay -> answer(event.id) { it.copy(may = event.may) }
            is DevicesEvent.TypeCode -> answer(event.id) { it.copy(typed = event.code.filter(Char::isDigit).take(DeviceAskUi.CODE_LENGTH), wrongCode = false) }
            is DevicesEvent.Approve -> {
                val ask = ask(event.id) ?: return
                val code = ask.answerCode ?: return
                edit { it.copy(confirm = DeviceConfirm.LetIn(ask, code), error = null) }
            }
            is DevicesEvent.Reject -> if (ask(event.id) != null) answering(event.id) { it.reject(DeviceId(event.id)) }
            is DevicesEvent.Open -> edit { it.copy(openedId = event.id, error = null) }
            DevicesEvent.CloseDevice -> edit { it.copy(openedId = null, error = null) }
            is DevicesEvent.SetMay -> setMay(event.may)
            DevicesEvent.Remove -> state.value.opened?.let { device -> edit { it.copy(confirm = DeviceConfirm.Remove(device), error = null) } }
            DevicesEvent.Confirm -> confirmed()
            DevicesEvent.DismissConfirm -> edit { it.copy(confirm = null) }
        }
    }

    private fun setMay(may: DeviceMay) {
        val device = state.value.opened ?: return
        when {
            device.may == may || device.oldLink -> Unit
            may == DeviceMay.MakeChanges -> edit { it.copy(confirm = DeviceConfirm.Raise(device), error = null) }
            device.thisPhone -> edit { it.copy(confirm = DeviceConfirm.LowerThisPhone(device), error = null) }
            else -> change { it.setAccess(DeviceId(device.id), DevicesMapping.access(may)) }
        }
    }

    private fun confirmed() {
        val confirm = current().confirm ?: return
        edit { it.copy(confirm = null) }
        when (confirm) {
            is DeviceConfirm.LetIn -> {
                val may = if (confirm.ask.wantsChanges) DeviceMay.MakeChanges else confirm.ask.may
                answering(confirm.ask.id) { it.approve(DeviceId(confirm.ask.id), confirm.code, DevicesMapping.access(may)) }
            }
            is DeviceConfirm.Raise -> change { it.setAccess(confirm.device.deviceId, DevicesMapping.access(DeviceMay.MakeChanges)) }
            is DeviceConfirm.LowerThisPhone -> change { it.setAccess(confirm.device.deviceId, DevicesMapping.access(DeviceMay.ViewOnly)) }
            is DeviceConfirm.Remove -> change(leaves = confirm.device.thisPhone) { it.remove(confirm.device.deviceId) }
        }
    }

    private val DeviceRowUi.deviceId get() = DeviceId(id)

    /** A change to the device whose sheet is open; it closes once the computer took it. */
    private fun change(leaves: Boolean = false, call: suspend (DevicesApi) -> DeviceResult) {
        val api = sessions.workspace.value?.devices ?: return
        if (current().busy) return
        edit { it.copy(busy = true, error = null) }
        viewModelScope.launch {
            val result = call(api)
            edit { it.copy(busy = false, openedId = if (result == DeviceResult.Done) null else it.openedId, error = DevicesMapping.error(result)) }
            if (leaves && result == DeviceResult.Done) _nav.emit(DevicesNav.Left)
        }
    }

    /** An answer to a waiting device. */
    private fun answering(id: String, call: suspend (DevicesApi) -> DeviceResult) {
        val api = sessions.workspace.value?.devices ?: return
        if (current().answers[id]?.busy == true) return
        answer(id) { it.copy(busy = true) }
        edit { it.copy(error = null) }
        viewModelScope.launch {
            val result = call(api)
            // Without its code the card asks for it: the device shows a new one.
            edit {
                it.copy(
                    answers = if (result == DeviceResult.WrongCode) it.answers + (id to Answer(forCode = null, wrongCode = true)) else it.answers - id,
                    error = DevicesMapping.error(result),
                )
            }
        }
    }

    private fun ask(id: String): DeviceAskUi? = (state.value.body as? DevicesBody.Ready)?.asks?.firstOrNull { it.id == id && !it.busy }

    private fun answer(id: String, change: (Answer) -> Answer) {
        val code = (state.value.body as? DevicesBody.Ready)?.asks?.firstOrNull { it.id == id }?.code
        edit { it.copy(answers = it.answers + (id to change(it.answers[id]?.takeIf { a -> a.forCode == code } ?: Answer(code)))) }
    }

    private fun current(): Local = local.value.takeIf { it.hostId == sessions.workspace.value?.hostId } ?: Local(sessions.workspace.value?.hostId)

    private fun edit(change: (Local) -> Local) = local.update { change(current()) }
}
