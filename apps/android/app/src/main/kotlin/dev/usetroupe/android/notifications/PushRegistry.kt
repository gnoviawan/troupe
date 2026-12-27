package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.ComputerRegistration
import dev.usetroupe.android.core.data.push.PushApi
import dev.usetroupe.android.core.data.push.PushReply
import dev.usetroupe.android.core.data.push.PushSettings
import dev.usetroupe.android.core.model.PushSubscription
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

/** Whether a computer can send messages to this phone. */
enum class ComputerPush {
    /** It knows this phone's current endpoint. */
    On,

    /** The phone did not reach it yet. */
    NotReached,

    /** Its Troupe has no push messages. */
    TooOld,

    /** It, or the phone's push service, said no. */
    Failed,
}

/**
 * Keeps each computer's subscription equal to this phone's endpoint for it. [sync] is safe to
 * repeat: the push service answers a repeated registration with the endpoint it has, and the host
 * answers a repeated subscribe with the id it has.
 */
class PushRegistry(
    private val settings: PushSettings,
    private val transport: PushTransport,
    private val reach: HostReach,
    private val endpointWaitMs: Long = 15_000,
) {
    private val _computers = MutableStateFlow<Map<String, ComputerPush>>(emptyMap())
    val computers: StateFlow<Map<String, ComputerPush>> = _computers.asStateFlow()

    /** A sync waiting for the push service, by computer. */
    private val waiting = mutableMapOf<String, CompletableDeferred<PushSubscription?>>()
    private val locks = mutableMapOf<String, Mutex>()

    /** Registers with the push service and tells [hostId] where to send. */
    suspend fun sync(hostId: String): ComputerPush = lock(hostId).withLock {
        val result = reach.with(hostId) { link ->
            val api = PushApi(link)
            when (val key = api.publicKey()) {
                is PushReply.Ok -> register(hostId, key.value)?.let { subscribe(hostId, api, it) } ?: ComputerPush.Failed
                PushReply.TooOld -> ComputerPush.TooOld
                is PushReply.Refused -> ComputerPush.Failed
                PushReply.NoAnswer -> ComputerPush.NotReached
            }
        } ?: ComputerPush.NotReached
        _computers.update { it + (hostId to result) }
        result
    }

    /** The push service gave [hostId] an endpoint. True when nothing is telling the computer yet: call [sync]. */
    suspend fun onEndpoint(hostId: String, subscription: PushSubscription): Boolean {
        val known = settings.registrations.value[hostId] ?: return false
        if (known.subscription != subscription) settings.setRegistration(hostId, known.copy(subscription = subscription))
        val asked = waiting.remove(hostId)
        asked?.complete(subscription)
        return asked == null && known.subscribed != subscription.endpoint
    }

    /** The push service could not answer. An endpoint from before stays good. */
    fun onRefused(hostId: String) {
        waiting.remove(hostId)?.complete(null)
    }

    /** The push service ended [hostId]'s registration itself: the next [sync] asks for a new one. */
    suspend fun onEnded(hostId: String) {
        val known = settings.registrations.value[hostId] ?: return
        settings.setRegistration(hostId, known.copy(subscription = null, subscribed = null))
        _computers.update { it + (hostId to ComputerPush.Failed) }
        onRefused(hostId)
    }

    /**
     * Ends [hostId]'s messages. The push service is told always, so a computer that is out of reach
     * finds its endpoint gone at the next message and drops it (`push/sender.rs`).
     */
    suspend fun drop(hostId: String, tellComputer: Boolean = true) {
        val id = lock(hostId).withLock {
            val known = settings.registrations.value[hostId] ?: return
            transport.unregister(hostId)
            settings.setRegistration(hostId, null)
            _computers.update { it - hostId }
            known.id
        }
        if (id != null && tellComputer) reach.with(hostId, DROP_WAIT_MS) { PushApi(it).unsubscribe(id) }
    }

    private suspend fun register(hostId: String, publicKey: String): PushSubscription? {
        val known = settings.registrations.value[hostId]
        // A new key on the computer needs a new endpoint: the old one only takes the old key.
        if (known == null || known.publicKey != publicKey) settings.setRegistration(hostId, ComputerRegistration(publicKey))
        for (pause in RETRY_PAUSES_MS) {
            delay(pause)
            val answer = CompletableDeferred<PushSubscription?>().also { waiting[hostId] = it }
            if (!transport.register(hostId, publicKey)) return null
            // An endpoint from before is still good; a changed one arrives in [onEndpoint].
            settings.registrations.value[hostId]?.subscription?.let {
                waiting.remove(hostId)
                return it
            }
            withTimeoutOrNull(endpointWaitMs) { answer.await() }?.let { return it }
        }
        return null
    }

    private suspend fun subscribe(hostId: String, api: PushApi, subscription: PushSubscription): ComputerPush {
        val before = settings.registrations.value[hostId]?.id
        return when (val reply = api.subscribe(subscription)) {
            is PushReply.Ok -> {
                if (before != null && before != reply.value) api.unsubscribe(before)
                settings.registrations.value[hostId]?.let {
                    settings.setRegistration(hostId, it.copy(id = reply.value, subscribed = subscription.endpoint))
                }
                ComputerPush.On
            }
            PushReply.TooOld -> ComputerPush.TooOld
            is PushReply.Refused -> ComputerPush.Failed
            PushReply.NoAnswer -> ComputerPush.NotReached
        }
    }

    private fun lock(hostId: String): Mutex = locks.getOrPut(hostId) { Mutex() }

    private companion object {
        const val DROP_WAIT_MS = 3_000L

        /** Google Play services refuse for a moment after the phone started (measured on the emulator). */
        val RETRY_PAUSES_MS = longArrayOf(0, 3_000, 15_000)
    }
}
