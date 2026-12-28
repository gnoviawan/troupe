package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.session.ManagerHostLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** A computer's connection for a short errand, also when it is not the one on screen. */
interface HostReach {
    /** The computers with a live connection now. */
    val connected: StateFlow<Set<String>>

    /**
     * Runs [errand] on [hostId]'s connection, opening one if there is none and closing it again
     * after. Null when the computer did not connect within [waitMs].
     */
    suspend fun <T> with(hostId: String, waitMs: Long = CONNECT_MS, errand: suspend (HostLink) -> T): T?

    companion object {
        const val CONNECT_MS: Long = 8_000
    }
}

/** What an errand needs of the app's connections; a seam so tests see who opens and closes them. */
interface HostSockets {
    val states: StateFlow<Map<String, HostSessionState>>

    /** Safe to repeat: a connection that waits between two tries goes on at once. */
    fun start(hostId: String)

    /** Returns when it is closed. Never closes the computer on screen. */
    suspend fun release(hostId: String)

    fun link(hostId: String): HostLink
}

class ManagerSockets(private val manager: HostSessionManager) : HostSockets {
    override val states: StateFlow<Map<String, HostSessionState>> get() = manager.states

    override fun start(hostId: String) = manager.start(hostId)

    override suspend fun release(hostId: String) = manager.release(hostId)

    override fun link(hostId: String): HostLink = ManagerHostLink(manager, hostId)
}

/** [HostReach] over the app's own connections. Call it from the main thread only. */
class ManagerHostReach(
    private val sockets: HostSockets,
    private val paired: suspend (hostId: String) -> Boolean,
    scope: CoroutineScope,
) : HostReach {
    /** Errands running on a connection this class opened, by computer. */
    private val opened = mutableMapOf<String, Int>()

    /** Opening and closing take turns, so no errand starts on a connection that is on its way out. */
    private val doors = mutableMapOf<String, Mutex>()

    override val connected: StateFlow<Set<String>> = sockets.states
        .map { states -> states.filterValues { it.status is HostStatus.Connected }.keys }
        .stateIn(scope, SharingStarted.Eagerly, emptySet())

    override suspend fun <T> with(hostId: String, waitMs: Long, errand: suspend (HostLink) -> T): T? {
        if (!paired(hostId)) return null
        val door = doors.getOrPut(hostId) { Mutex() }
        val mine = door.withLock {
            (hostId in opened || isStopped(hostId)).also { if (it) opened[hostId] = (opened[hostId] ?: 0) + 1 }
        }
        try {
            sockets.start(hostId)
            withTimeoutOrNull(waitMs) { sockets.states.first { it[hostId]?.status is HostStatus.Connected } } ?: return null
            return errand(sockets.link(hostId))
        } finally {
            if (mine) withContext(NonCancellable) { door.withLock { leave(hostId) } }
        }
    }

    private suspend fun leave(hostId: String) {
        val left = opened.getValue(hostId) - 1
        if (left > 0) opened[hostId] = left else opened.remove(hostId)
        if (left == 0) sockets.release(hostId)
    }

    private fun isStopped(hostId: String): Boolean =
        sockets.states.value[hostId]?.status.let { it == null || it == HostStatus.Offline }
}
