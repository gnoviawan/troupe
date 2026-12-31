package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceResult
import dev.usetroupe.android.core.data.domain.DevicesApi
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.domain.PairingResult
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow

/** A computer's devices: it records what it was asked, in order, and answers [result]. */
class FakeDevices(vararg devices: ComputerDevice) : DevicesApi {
    override val state = MutableStateFlow<DevicesState>(DevicesState.Ready(devices.toList()))
    val calls = mutableListOf<String>()
    var result: DeviceResult = DeviceResult.Done
    var pairing: PairingResult = PairingResult.Ready("https://studio.example/#pair=one")

    /** Set to keep the next answer back until it completes. */
    var gate: CompletableDeferred<Unit>? = null

    fun show(vararg devices: ComputerDevice) {
        state.value = DevicesState.Ready(devices.toList())
    }

    private suspend fun answer(call: String): DeviceResult {
        calls += call
        gate?.await()
        return result
    }

    override suspend fun refresh() {
        calls += "refresh"
    }

    override suspend fun approve(id: DeviceId, code: String, access: DeviceAccess) = answer("approve ${id.value} $code ${access.value}")

    override suspend fun reject(id: DeviceId) = answer("reject ${id.value}")

    override suspend fun setAccess(id: DeviceId, access: DeviceAccess) = answer("access ${id.value} ${access.value}")

    override suspend fun remove(id: DeviceId) = answer("remove ${id.value}")

    override suspend fun createPairing(): PairingResult = pairing.also { calls += "pairing" }
}
