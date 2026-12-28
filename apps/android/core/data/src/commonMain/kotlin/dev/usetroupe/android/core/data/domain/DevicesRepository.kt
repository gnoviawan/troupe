package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceEvents
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.DeviceIdPayload
import dev.usetroupe.android.core.model.DeviceMethods
import dev.usetroupe.android.core.model.DeviceOrigin
import dev.usetroupe.android.core.model.DevicePublic
import dev.usetroupe.android.core.model.DevicesApprovePayload
import dev.usetroupe.android.core.model.DevicesSetAccessPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PairingCreatePayload
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** What a device waits for. */
enum class DeviceAsk { Connect, MakeChanges }

/**
 * One device that can open the computer, or asks to.
 *
 * @param name what the device calls itself, without characters that change how text reads
 * @param code the six digits the device shows, when this phone was connected as the device asked
 * @param oldLink an old access link: it can only be removed
 * @param mayApprove it may answer what agents ask; null where the computer does not say
 */
data class ComputerDevice(
    val id: DeviceId,
    val name: String,
    val platform: String,
    val lastSeen: Long,
    val access: DeviceAccess,
    val ask: DeviceAsk? = null,
    val code: String? = null,
    val oldLink: Boolean = false,
    val mayApprove: Boolean? = null,
) {
    override fun toString(): String = "ComputerDevice(id=$id, access=$access, ask=$ask, code=${if (code == null) "none" else "<redacted>"})"
}

sealed interface DevicesState {
    /** Not read yet. */
    data object Unknown : DevicesState

    /** This phone may not manage devices. */
    data object NotAllowed : DevicesState

    /** The computer's Troupe has no such request. */
    data object Unsupported : DevicesState

    /** [devices] that can open the computer or ask to; removed and rejected ones are left out. */
    data class Ready(val devices: List<ComputerDevice>) : DevicesState
}

/** What came of a change to a device. */
sealed interface DeviceResult {
    data object Done : DeviceResult

    data object WrongCode : DeviceResult

    /** Removed, answered or changed on another device in the meantime. */
    data object Gone : DeviceResult

    data object NotAllowed : DeviceResult

    /** The computer lets every device only look. */
    data object ViewOnlyPolicy : DeviceResult

    /** The computer is older than the app and does not know this change. */
    data object TooOld : DeviceResult

    /** [message] is the computer's own words, or null when it did not answer. */
    data class Failed(val message: String?) : DeviceResult
}

sealed interface PairingResult {
    /** [url] lets one device connect, for [LIVES_MS]. */
    data class Ready(val url: String) : PairingResult {
        override fun toString(): String = "Ready(url=<redacted>)"
    }

    data object NotAllowed : PairingResult

    /** Nothing outside the computer can reach it: no shared address and no Troupe Connect. */
    data object NoRoute : PairingResult

    data object TooManyWaiting : PairingResult

    /** The computer is older than the app and makes no link for a phone. */
    data object TooOld : PairingResult

    data class Failed(val message: String?) : PairingResult

    companion object {
        /** `PAIRING_TTL_MS` (`auth/pairing.rs`). Counted here, as the phone's clock can differ from the computer's. */
        const val LIVES_MS = 120_000L
    }
}

/** Who may open this computer, and the changes to it. */
interface DevicesApi {
    val state: StateFlow<DevicesState>

    suspend fun refresh()

    /** Lets a waiting device in, or lets a device that asked make changes. [code] is what the device shows. */
    suspend fun approve(id: DeviceId, code: String, access: DeviceAccess): DeviceResult

    /** Turns a waiting device away. One that asked to make changes stays at View only. */
    suspend fun reject(id: DeviceId): DeviceResult

    suspend fun setAccess(id: DeviceId, access: DeviceAccess): DeviceResult

    suspend fun remove(id: DeviceId): DeviceResult

    /** A link for one new device. It gives View only at most, where the computer does not ask first; else that is picked on approval. */
    suspend fun createPairing(): PairingResult
}

/**
 * [DevicesApi] over the host (`src-tauri/src/web/ws/devices.rs`). It sends a device's code once, in
 * `device.paired`, so this collects from the start of the connection and not when the page opens.
 */
class DevicesRepository(private val link: HostLink, private val scope: CoroutineScope) : DevicesApi {
    private val _state = MutableStateFlow<DevicesState>(DevicesState.Unknown)
    override val state: StateFlow<DevicesState> = _state.asStateFlow()

    private val codes = MutableStateFlow<Map<DeviceId, String>>(emptyMap())
    private val reads = Mutex()

    init {
        scope.launch {
            link.hostEvents.collect { event ->
                if (event.type !in DeviceEvents.all) return@collect
                DeviceEvents.paired(event)?.let { paired ->
                    val code = paired.approvalCode
                    codes.update { if (code == null) it - paired.device.id else it + (paired.device.id to code) }
                }
                launch { refresh() }
            }
        }
    }

    override suspend fun refresh() {
        reads.withLock {
            val reply = link.request(DeviceMethods.List, Empty)
            val list = reply.okOrNull()
            when {
                list != null -> _state.value = DevicesState.Ready(list.mapNotNull { it.toDevice(codes.value[it.id]) })
                reply.errOrNull()?.code?.value == FORBIDDEN -> _state.value = DevicesState.NotAllowed
                reply.errOrNull()?.code in setOf(WsErrorCode.NotImplemented, WsErrorCode.Unsupported) -> _state.value = DevicesState.Unsupported
                else -> DataLog.warn("devices.list failed: ${reply.failureLabel()}")
            }
        }
    }

    override suspend fun approve(id: DeviceId, code: String, access: DeviceAccess): DeviceResult {
        val reply = link.request(DeviceMethods.Approve, DevicesApprovePayload(id, code, access))
        // The device asked again and shows a new code: the old one must not be offered for comparing. The new one may be here already.
        if (reply.toDeviceResult() == DeviceResult.WrongCode) codes.update { if (it[id] == code) it - id else it }
        return settle(reply) { device, changed -> if (device.id == changed.id) changed.toDevice(null) else device }
    }

    override suspend fun reject(id: DeviceId): DeviceResult = settle(link.request(DeviceMethods.Reject, DeviceIdPayload(id))) { device, _ ->
        when {
            device.id != id -> device
            device.ask == DeviceAsk.MakeChanges -> device.copy(ask = null, code = null)
            else -> null
        }
    }

    override suspend fun setAccess(id: DeviceId, access: DeviceAccess): DeviceResult =
        settle(link.request(DeviceMethods.SetAccess, DevicesSetAccessPayload(id, access))) { device, changed ->
            if (device.id == changed.id) changed.toDevice(null) else device
        }

    override suspend fun remove(id: DeviceId): DeviceResult =
        settle(link.request(DeviceMethods.Revoke, DeviceIdPayload(id))) { device, _ -> device.takeIf { it.id != id } }

    override suspend fun createPairing(): PairingResult {
        val reply = link.request(DeviceMethods.CreatePairing, PairingCreatePayload(DeviceAccess.ViewOnly))
        reply.okOrNull()?.let { return PairingResult.Ready(it.url) }
        return when (reply.errOrNull()?.code?.value) {
            "PAIRING_NOT_AUTHORIZED", "AUTH_NOT_APPROVED", "AUTH_REVOKED" -> PairingResult.NotAllowed
            "PAIRING_UNAVAILABLE", "AUTH_UNAVAILABLE", "REMOTE_POLICY_OFF" -> PairingResult.NoRoute
            "PAIRING_PENDING_LIMIT" -> PairingResult.TooManyWaiting
            WsErrorCode.NotImplemented.value -> PairingResult.TooOld
            else -> PairingResult.Failed(reply.errOrNull()?.message?.ifBlank { null })
        }
    }

    /**
     * Shows an accepted change at once and reads the list again behind it: after a change to this very
     * phone the connection closes, so waiting for that read would keep the answer back.
     */
    private fun <R> settle(reply: WsResult<R>, change: (ComputerDevice, R) -> ComputerDevice?): DeviceResult {
        val ok = reply.okOrNull()
        if (ok != null) _state.update { if (it is DevicesState.Ready) DevicesState.Ready(it.devices.mapNotNull { device -> change(device, ok) }) else it }
        scope.launch { refresh() }
        return reply.toDeviceResult()
    }

    private fun WsResult<*>.toDeviceResult(): DeviceResult {
        if (this is WsResult.Ok) return DeviceResult.Done
        val error = errOrNull() ?: return DeviceResult.Failed(null)
        return when (error.code.value) {
            "DEVICE_APPROVAL_CODE_INVALID" -> DeviceResult.WrongCode
            "DEVICE_NOT_FOUND", "DEVICE_NOT_PENDING", "DEVICE_NOT_APPROVED", "DEVICE_REVOKED" -> DeviceResult.Gone
            FORBIDDEN -> DeviceResult.NotAllowed
            "REMOTE_POLICY_VIEW_ONLY" -> DeviceResult.ViewOnlyPolicy
            WsErrorCode.NotImplemented.value -> DeviceResult.TooOld
            else -> DeviceResult.Failed(error.message.ifBlank { null })
        }
    }

    private companion object {
        const val FORBIDDEN = "DEVICE_MANAGEMENT_FORBIDDEN"
    }
}

private fun DevicePublic.toDevice(code: String?): ComputerDevice? {
    if (revoked || approval == DeviceApproval.Rejected) return null
    val ask = when {
        approval == DeviceApproval.Pending -> DeviceAsk.Connect
        changesRequested -> DeviceAsk.MakeChanges
        else -> null
    }
    return ComputerDevice(
        id = id,
        name = plainName(name),
        platform = plainName(platform),
        lastSeen = lastSeen,
        access = access,
        ask = ask,
        code = code?.takeIf { ask != null },
        oldLink = compat || origin == DeviceOrigin.Compat,
        mayApprove = canApprove,
    )
}

private const val NAME_LIMIT = 80

private val UNSEEN = setOf(CharCategory.CONTROL, CharCategory.FORMAT, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR)

/** A device picks its own name: characters that hide or turn text round would let it look like another. */
internal fun plainName(name: String): String =
    name.map { if (it.category in UNSEEN) ' ' else it }.joinToString("").split(' ').filter { it.isNotBlank() }.joinToString(" ").take(NAME_LIMIT)
