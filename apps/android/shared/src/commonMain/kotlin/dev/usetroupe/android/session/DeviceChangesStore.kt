package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.ChangesRequestResult
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/**
 * THIS device's request to make changes on every started host. Each signed sign-in in [states]
 * is noted once ([DeviceChanges.noteAuthenticated]); at most one `devices.request_changes` per
 * host is in flight, and its answer lands on whatever the host's value is by then, so a second
 * ask, a re-noted sign-in or a reconnect while asking sends nothing more.
 *
 * [scope] must be single-threaded (the main dispatcher), like [AppSessions].
 */
class DeviceChangesStore(
    states: Flow<Map<String, HostSessionState>>,
    private val request: suspend (hostId: String) -> ChangesRequestResult,
    private val scope: CoroutineScope,
) {
    private val byHost = MutableStateFlow<Map<String, DeviceChanges>>(emptyMap())
    private val noted = HashMap<String, AuthenticatedSession>()
    private val inFlight = HashMap<String, Job>()

    /** One entry per host with something to show; no entry means [ChangesStatus.None]. */
    val banners: StateFlow<Map<String, DeviceChangesBannerUi>> = byHost
        .map { all -> all.filterValues { it.status != ChangesStatus.None }.mapValues { it.value.toUi() } }
        .stateIn(scope, SharingStarted.Eagerly, emptyMap())

    init {
        scope.launch { states.collect(::onStates) }
    }

    fun ask(hostId: String) = transition(hostId) { it.beginAsk() }

    fun acknowledgeApproved(hostId: String) = transition(hostId) { it.acknowledgeApproved() }

    private fun onStates(states: Map<String, HostSessionState>) {
        for (gone in byHost.value.keys + noted.keys - states.keys) {
            inFlight.remove(gone)?.cancel()
            noted.remove(gone)
            byHost.value -= gone
        }
        for ((hostId, state) in states) {
            val session = (state.status as? HostStatus.Connected)?.session ?: continue
            // A new sign-in is a new session object; the same one re-published is not news.
            if (noted[hostId] === session) continue
            noted[hostId] = session
            transition(hostId) { it.noteAuthenticated(session) }
        }
    }

    private fun transition(hostId: String, next: (DeviceChanges) -> DeviceChanges) {
        val value = next(byHost.value[hostId] ?: DeviceChanges())
        byHost.value += hostId to value
        if (value.awaitsAnswer && inFlight[hostId]?.isActive != true) send(hostId)
    }

    private fun send(hostId: String) {
        val deviceId = byHost.value[hostId]?.deviceId
        inFlight[hostId] = scope.launch {
            val result = request(hostId)
            inFlight.remove(hostId)
            // An answer for a device this phone no longer signs in as is not this device's.
            val current = byHost.value[hostId] ?: return@launch
            if (current.deviceId == deviceId) transition(hostId) { it.applyResult(result) }
        }
    }
}
