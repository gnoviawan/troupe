package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.HttpOutcome
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** What came back for one tool call. */
sealed interface CardToolAnswer {
    data class Done(val result: JsonElement) : CardToolAnswer

    /** The host answered that it did not finish: a [CardToolCodes] entry, and the host's own words. */
    data class Refused(val code: String, val message: String) : CardToolAnswer

    /** No answer, or none that says whether the tool ran. */
    data object Lost : CardToolAnswer
}

/** The codes of `POST /mcp-servers/call` (`docs/api-contracts.md`, "MCP tool calls for chat cards"). */
object CardToolCodes {
    /** The tool can change things and was not called. */
    const val NEEDS_APPROVAL = "NEEDS_APPROVAL"

    /** This device may not send `approved`. */
    const val APPROVE_NOT_ALLOWED = "APPROVE_NOT_ALLOWED"
    const val CALL_INVALID = "MCP_CALL_INVALID"
    const val UNAVAILABLE = "MCP_UNAVAILABLE"
    const val SERVER_UNKNOWN = "MCP_SERVER_UNKNOWN"
    const val SERVER_UNAVAILABLE = "MCP_SERVER_UNAVAILABLE"
    const val AUTH_REQUIRED = "MCP_AUTH_REQUIRED"
    const val TOOL_UNKNOWN = "MCP_TOOL_UNKNOWN"

    /** The tool ran and failed; the message is its own. */
    const val TOOL_ERROR = "MCP_TOOL_ERROR"
    const val TIMEOUT = "MCP_TIMEOUT"
    const val INPUT_REQUIRED = "MCP_INPUT_REQUIRED"
    const val TASK = "MCP_TASK"

    /** The tool ran, and only its answer cannot be sent. */
    const val RESULT_TOO_LARGE = "MCP_RESULT_TOO_LARGE"

    /** The host does not have the route: an older one, or one that serves it on no route a phone uses. */
    const val ROUTE_MISSING = "ROUTE_MISSING"
}

/**
 * `POST /mcp-servers/call`: one call of a project's MCP tool for a card in a reply, over
 * `http.invoke` like every other workspace request. A tool its server marks as read-only runs at
 * once; any other answers [CardToolCodes.NEEDS_APPROVAL] without being called until the same call
 * comes with `approved`.
 */
class CardToolsApi(private val http: WorkspaceHttp) {
    private val ipc = IpcClient(http)

    @Serializable
    private data class Reply(val result: JsonElement = JsonNull)

    suspend fun call(projectId: String, chatId: String, tool: String, arguments: JsonObject, approved: Boolean): CardToolAnswer {
        val body = buildJsonObject {
            put("projectId", projectId)
            put("chatId", chatId)
            put("tool", tool)
            put("arguments", arguments)
            put("approved", approved)
        }
        val outcome = http.post(ROUTE, body.toString())
        if (outcome is HttpOutcome.Unreachable) return CardToolAnswer.Lost
        return when (val answer = ipc.envelope(outcome, Reply.serializer()) { it.result }) {
            is WorkspaceResult.Ok -> CardToolAnswer.Done(answer.value)
            is WorkspaceResult.Failed -> when {
                answer.code == WorkspaceCodes.ROUTE_REFUSED || answer.code in NO_ROUTE ->
                    CardToolAnswer.Refused(CardToolCodes.ROUTE_MISSING, answer.message)
                answer.code in UNCERTAIN || answer.code.startsWith("HTTP_5") || answer.code.startsWith("HTTP_2") -> CardToolAnswer.Lost
                else -> CardToolAnswer.Refused(answer.code, answer.message)
            }
        }
    }

    private companion object {
        const val ROUTE = "/mcp-servers/call"
        val NO_ROUTE = setOf("HTTP_404", "HTTP_405")

        /** The socket bridge gave up around the route, or its answer cannot be read (`http_bridge.rs`). */
        val UNCERTAIN = setOf(WorkspaceCodes.MALFORMED, "HTTP_INVOKE_TIMED_OUT", "HTTP_INVOKE_FAILED", "HTTP_INVOKE_TOO_LARGE")
    }
}
