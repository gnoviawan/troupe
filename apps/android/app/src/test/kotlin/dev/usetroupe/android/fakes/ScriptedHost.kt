package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.model.AgentsDelta
import dev.usetroupe.android.core.model.AgentsWatchEvent
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.session.DomainWorkspace
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.serialization.json.Json

/**
 * A computer by its wire: each request type has the JSON it answers, and one without an answer is
 * unknown to it, as on an older computer. [workspace] is the real domain on top.
 */
class ScriptedHost(private val answers: MutableMap<String, String> = mutableMapOf()) : HostLink {
    data class Call(val type: String, val payload: String)

    val calls = mutableListOf<Call>()
    private val refusals = mutableMapOf<String, WsError>()
    private val held = mutableMapOf<String, CompletableDeferred<Unit>>()
    private val agents = MutableSharedFlow<WatchUpdate>(extraBufferCapacity = 16)

    fun answer(type: String, json: String) {
        refusals -= type
        answers[type] = json
    }

    fun refuse(type: String, code: String, message: String = "refused") {
        refusals[type] = WsError(WsErrorCode(code), message)
    }

    /** [type] waits until the returned gate opens. */
    fun hold(type: String): CompletableDeferred<Unit> = CompletableDeferred<Unit>().also { held[type] = it }

    fun release(type: String) {
        held.remove(type)?.complete(Unit)
    }

    fun payloads(type: String): List<String> = calls.filter { it.type == type }.map { it.payload }

    suspend fun tellAgents(event: String, payload: String) =
        agents.emit(WatchUpdate.AgentsChanged(AgentsDelta(AgentsWatchEvent(event), Json.parseToJsonElement(payload))))

    fun workspace(scope: CoroutineScope, hostId: String = Fixtures.HOST_A, now: Long = Fixtures.NOW) =
        DomainWorkspace(hostId, HostDomain(this, scope, hostId, clock = { now }), this)

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = if (name == WsWatchName.Agents) agents else MutableSharedFlow()

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> {
        val type = method.type.value
        calls += Call(type, method.request("r", payload).payload.toString())
        held[type]?.await()
        refusals[type]?.let { return WsResult.Err(it) }
        val json = answers[type] ?: return WsResult.Err(WsError(WsErrorCode("not_implemented"), "unknown request type"))
        return WsResult.Ok(method.decodeReply(WsReply.Ok("r", Json.parseToJsonElement(json))))
    }

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> = request(method, payload)

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> = WsResult.Failed(RequestFailure.NotConnected)

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream = error("no chat is opened here")
}
