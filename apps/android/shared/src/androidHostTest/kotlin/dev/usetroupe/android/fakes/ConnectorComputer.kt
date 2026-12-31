package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.model.CONNECTORS_STORE_KEY
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StoreWatchState
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.session.HostComposerConnectors
import java.util.Base64
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * A computer that answers in the JSON of the wire and keeps the connector list, under the real data
 * layer: what a page shows and what its taps send is tested against literal frames.
 */
class ConnectorComputer(vararg entries: String) : HostLink {
    /** The list as the computer has it now. */
    var stored: JsonElement = json(list(*entries))
        private set
    private var revision = 1L

    /** The replies by request type: JSON, or a refusal. A request without one finds nobody. */
    val replies = mutableMapOf<String, (JsonObject) -> WsResult<String>>()

    /** The replies of `http.invoke` by path. Without one the computer is from before the connector routes. */
    val routes = mutableMapOf<String, String>()

    /** What came, by request type. */
    val asked = mutableListOf<Pair<String, JsonObject>>()

    /** Refuses writes of the list, as a computer with a full disk does. */
    var refusesWrites = false

    /** Holds every answer to a type until it is completed. */
    val holds = mutableMapOf<String, CompletableDeferred<Unit>>()

    fun reply(type: String, body: String) {
        replies[type] = { WsResult.Ok(body) }
    }

    /** Another device saves this list. The phone hears of it only when it reads again. */
    fun changedElsewhere(vararg entries: String) {
        stored = json(list(*entries))
        revision++
    }

    fun asked(type: String): List<JsonObject> = asked.filter { it.first == type }.map { it.second }

    /** The wire JSON of the connectors that are saved now. */
    fun saved(): String = stored.jsonObject.getValue("data").toString()

    fun on(hostId: String, scope: CoroutineScope): FakeWorkspace {
        val domain = HostDomain(this, scope, hostId)
        return FakeWorkspace(hostId).apply {
            connectors = domain.connectors
            composerConnectors = HostComposerConnectors(domain.connectors, domain.agents)
        }
    }

    override fun watch(name: WsWatchName, scope: String): Flow<WatchUpdate> = flow {
        if (name == WsWatchName.Store && scope == CONNECTORS_STORE_KEY) {
            holds["watch"]?.await()
            emit(WatchUpdate.Store(StoreWatchState(true, stored)))
        }
        awaitCancellation()
    }

    override suspend fun <P, R> request(method: WsMethod<P, R>, payload: P): WsResult<R> {
        val type = method.type.value
        val sent = TroupeJson.encodeToJsonElement(method.payloadSerializer, payload) as? JsonObject ?: JsonObject(emptyMap())
        asked += type to sent
        holds[type]?.await()
        return when (val answer = answer(type, sent)) {
            is WsResult.Ok -> WsResult.Ok(TroupeJson.decodeFromJsonElement(method.replySerializer, json(answer.value)))
            is WsResult.Err -> answer
            is WsResult.Failed -> answer
        }
    }

    private fun answer(type: String, sent: JsonObject): WsResult<String> {
        replies[type]?.let { return it(sent) }
        val ofConnectors = sent["key"]?.jsonPrimitive?.content == CONNECTORS_STORE_KEY
        return when {
            type == "http.invoke" -> {
                val body = routes[sent.getValue("path").jsonPrimitive.content] ?: return refusal("HTTP_INVOKE_ROUTE_REFUSED")
                WsResult.Ok("""{"status":200,"headers":{"content-type":"application/json"},"bodyB64":"${Base64.getEncoder().encodeToString(body.toByteArray())}"}""")
            }
            type == "store_read" && ofConnectors -> WsResult.Ok("""{"value":$stored,"revision":$revision}""")
            type == "store_write" && ofConnectors && refusesWrites -> refusal("INTERNAL")
            type == "store_write" && ofConnectors -> {
                val fresh = sent["baseRevision"]?.jsonPrimitive?.content == revision.toString()
                if (fresh) {
                    stored = sent.getValue("value")
                    revision++
                }
                WsResult.Ok("""{"revision":$revision,"value":$stored,"merged":${!fresh}}""")
            }
            else -> WsResult.Failed(RequestFailure.NotConnected)
        }
    }

    override suspend fun <P, R> command(method: WsMethod<P, R>, payload: P, commandId: CommandId): WsResult<R> = request(method, payload)

    override suspend fun sendPrompt(payload: SendPromptPayload): WsResult<SendPromptReply> = WsResult.Failed(RequestFailure.NotConnected)

    override suspend fun subscribe(sessionId: SessionId, cursor: SessionCursor?): SessionStream = awaitCancellation()

    companion object {
        const val LINEAR =
            """{"id":"id-linear","type":"http","name":"Linear","url":"https://mcp.linear.app/mcp?tenant=sk-in-the-address","headers":[{"name":"Authorization","value":"Bearer sk-1"},{"name":"X-Team","value":"core"}],"enabled":true}"""
        const val FILES =
            """{"id":"id-files","type":"stdio","name":"Files","command":"npx","args":["-y","files-mcp","--token","sk-2"],"env":[{"name":"KEY","value":"sk-3"}],"enabled":false,"color":"teal"}"""

        fun list(vararg entries: String) = """{"_version":1,"savedBy":"desktop","data":[${entries.joinToString(",")}]}"""

        fun json(text: String): JsonElement = TroupeJson.parseToJsonElement(text)

        fun refusal(code: String): WsResult<String> = WsResult.Err(WsError(WsErrorCode(code), "no"))
    }
}
