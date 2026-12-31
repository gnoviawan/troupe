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
    data class Call(val type: String, val payload: String, val commandId: String? = null)

    val calls = mutableListOf<Call>()
    private val refusals = mutableMapOf<String, WsError>()
    private val lost = mutableSetOf<String>()
    private val held = mutableMapOf<String, CompletableDeferred<Unit>>()
    private val agents = MutableSharedFlow<WatchUpdate>(extraBufferCapacity = 16)

    fun answer(type: String, json: String) {
        refusals -= type
        lost -= type
        answers[type] = json
    }

    fun refuse(type: String, code: String, message: String = "refused") {
        refusals[type] = WsError(WsErrorCode(code), message)
    }

    /** The computer does [type], and its answer gets lost. */
    fun lose(type: String) {
        refusals -= type
        answers -= type
        lost += type
    }

    /** [type] waits until the returned gate opens. */
    fun hold(type: String): CompletableDeferred<Unit> = CompletableDeferred<Unit>().also { held[type] = it }

    fun release(type: String) {
        held.remove(type)?.complete(Unit)
    }

    fun payloads(type: String): List<String> = calls.filter { it.type == type }.map { it.payload }

    fun commandIds(type: String): List<String?> = calls.filter { it.type == type }.map { it.commandId }

    suspend fun tellAgents(event: String, payload: String) =
        agents.emit(WatchUpdate.AgentsChanged(AgentsDelta(AgentsWatchEvent(event), Json.parseToJsonElement(payload))))

    fun workspace(scope: CoroutineScope, hostId: String = Fixtures.HOST_A, now: Long = Fixtures.NOW) =
        DomainWorkspace(hostId, HostDomain(this, scope, hostId, clock = { now }), this)

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = if (name == WsWatchName.Agents) agents else MutableSharedFlow()

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> = reply(method, payload, commandId = null)

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> = reply(method, payload, commandId.value)

    private suspend fun <P, R> reply(method: WsMethod<P, R>, payload: P, commandId: String?): WsResult<R> {
        val type = method.type.value
        calls += Call(type, method.request("r", payload).payload.toString(), commandId)
        if (commandId == null && type in NEEDS_AN_ID) return WsResult.Err(WsError(WsErrorCode("invalid_command_id"), "`$type` requires a commandId"))
        held[type]?.await()
        if (type in lost) return WsResult.Failed(RequestFailure.Timeout)
        refusals[type]?.let { return WsResult.Err(it) }
        val json = answers[type] ?: return WsResult.Err(WsError(WsErrorCode("not_implemented"), "unknown request type"))
        return WsResult.Ok(method.decodeReply(WsReply.Ok("r", Json.parseToJsonElement(json))))
    }

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> = WsResult.Failed(RequestFailure.NotConnected)

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream = error("no chat is opened here")

    private companion object {
        /** The ledgered types these pages use (`src-tauri/src/web/command_ledger/class.rs`); without an id the host does not run them. */
        val NEEDS_AN_ID = setOf(
            "acp_deliver_auth_redirect",
            "add_antigravity_account",
            "add_claude_account",
            "add_codex_account",
            "authenticate_agent",
            "check_antigravity_usage",
            "close_session",
            "create_session",
            "dispose_ephemeral_session",
            "finish_claude_link_login",
            "install_acp_agent",
            "load_session",
            "respond_elicitation",
            "resume_session",
            "spawn_agent",
            "start_antigravity_account_login",
            "start_codex_account_login",
        )
    }
}
