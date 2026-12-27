package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow

/** Android's shade, as a map. */
class FakeBoard(override var allowed: Boolean = true) : NoticeBoard {
    val standing = linkedMapOf<ChatPlace, Notice>()
    var shown = 0

    /** Notifications that made a sound. */
    var loud = 0

    override fun show(notice: Notice, quiet: Boolean) {
        shown++
        if (!quiet) loud++
        standing[notice.place] = notice
    }

    override fun clear(place: ChatPlace) {
        standing.remove(place)
    }

    override fun clearComputer(hostId: String) {
        standing.keys.removeAll { it.hostId == hostId }
    }

    override fun needsYou(): List<ChatPlace> = standing.values.filter { it.channel == NoticeChannel.NeedsYou }.map { it.place }
}

class FakeTransport(var available: Boolean = true) : PushTransport {
    /** Registrations as (host id, key). */
    val registered = mutableListOf<Pair<String, String>>()
    val ended = mutableListOf<String>()

    /** Runs as the push service would, after the call. */
    var onRegister: (hostId: String) -> Unit = {}

    override fun available(): Boolean = available

    override fun register(hostId: String, publicKey: String): Boolean {
        registered += hostId to publicKey
        onRegister(hostId)
        return true
    }

    override fun unregister(hostId: String) {
        ended += hostId
    }
}

/** One computer: what it answers, and what it was asked. */
class FakeComputer : HostLink {
    val asked = mutableListOf<Pair<String, Any?>>()
    val replies = mutableMapOf<String, Any>()
    var waiting: List<SessionEvent.PermissionRequested> = emptyList()

    /** How long it takes to say what waits. */
    var readMs = 0L

    fun refuse(type: String, code: String) {
        replies[type] = WsResult.Err(WsError(WsErrorCode(code), "refused"))
    }

    fun payloads(type: String): List<Any?> = asked.filter { it.first == type }.map { it.second }

    @Suppress("UNCHECKED_CAST")
    private fun <R> reply(type: String): WsResult<R> = when (val reply = replies[type]) {
        null -> WsResult.Failed(RequestFailure.Timeout)
        is WsResult<*> -> reply as WsResult<R>
        else -> WsResult.Ok(reply as R)
    }

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = emptyFlow()

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> {
        asked += method.type.value to payload
        return reply(method.type.value)
    }

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> {
        asked += method.type.value to payload
        return reply(method.type.value)
    }

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> = error("not used")

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream = error("not used")

    override suspend fun waitingPermissions(sessionId: SessionId): List<SessionEvent.PermissionRequested> {
        delay(readMs)
        return waiting
    }
}

class FakeReach(val computers: Map<String, FakeComputer>) : HostReach {
    override val connected = MutableStateFlow(emptySet<String>())

    /** Computers that do not answer at all. */
    val away = mutableSetOf<String>()

    override suspend fun <T> with(hostId: String, waitMs: Long, errand: suspend (HostLink) -> T): T? {
        if (hostId in away) return null
        return errand(computers.getValue(hostId))
    }
}
