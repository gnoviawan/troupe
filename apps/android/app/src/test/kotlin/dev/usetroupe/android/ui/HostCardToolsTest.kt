package dev.usetroupe.android.ui

import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardReply
import dev.usetroupe.android.core.data.workspace.CardToolsApi
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HostCardToolsTest {
    /** A host that keeps the contract of `POST /mcp-servers/call`: only a read-only tool runs without `approved`. */
    private class ToolHost {
        /** What each tool was run with. */
        val ran = mutableListOf<Pair<String, JsonObject>>()
        val asked = mutableListOf<JsonObject>()
        val readOnly = setOf("mcp__tracker__list")

        /** Runs the tool, and then its answer is lost. */
        var losesAnswers = 0
        var hangs = false
        var instead: WsResult<HttpInvokeReply>? = null

        val http = WorkspaceHttp { request -> answer(request) }

        private suspend fun answer(request: HttpInvokeRequest): WsResult<HttpInvokeReply> {
            instead?.let { return it }
            val body = Json.parseToJsonElement(Base64.decode(request.bodyB64!!).decodeToString()).jsonObject
            asked += body
            val tool = body.getValue("tool").jsonPrimitive.content
            if (tool !in readOnly && !body.getValue("approved").jsonPrimitive.boolean) return refuses("NEEDS_APPROVAL", "$tool can change things")
            ran += tool to body.getValue("arguments").jsonObject
            if (hangs) awaitCancellation()
            if (losesAnswers-- > 0) return WsResult.Failed(RequestFailure.Malformed)
            return says("""{"success":true,"data":{"result":"ok"}}""")
        }

        fun refuses(code: String, words: String) = says("""{"success":false,"error":"$words","code":"$code"}""")

        private fun says(body: String): WsResult<HttpInvokeReply> =
            WsResult.Ok(HttpInvokeReply(200, emptyMap(), Base64.encode(body.encodeToByteArray())))
    }

    private val host = ToolHost()
    private var connected = true
    private var project: String? = "p1"
    private val tools = HostCardTools(
        chat = { id -> HostCardTools.Target(CardToolsApi(host.http), "c1", project).takeIf { id == "host/c1" } },
        connected = { connected },
    )

    private val args = buildJsonObject { put("title", "Fix it") }
    private fun list() = CardCall("host/c1/m/0", "", "issues", "mcp__tracker__list", args, mutation = false)
    private fun add() = CardCall("host/c1/m/0", "", "adds", "mcp__tracker__add", args, mutation = true)

    private suspend fun why(call: CardCall = add(), approved: Boolean = true): String =
        (tools.call("host/c1", call, approved) as CardReply.Failed).why

    @Test
    fun `a tool that changes nothing runs at once, in the chat's own project`() = runTest {
        assertEquals(CardReply.Done(JsonPrimitive("ok")), tools.call("host/c1", list(), approved = false))
        assertEquals(listOf("p1", "c1"), listOf("projectId", "chatId").map { host.asked.single().getValue(it).jsonPrimitive.content })
    }

    @Test
    fun `any other tool runs only once the reader allowed it`() = runTest {
        assertEquals(CardReply.Asks, tools.call("host/c1", add(), approved = false))
        assertTrue(host.ran.isEmpty())

        assertEquals(CardReply.Done(JsonPrimitive("ok")), tools.call("host/c1", add(), approved = true))
        assertEquals(listOf("mcp__tracker__add" to args), host.ran)
    }

    @Test
    fun `an allowed call whose answer is lost is never sent again`() = runTest {
        host.losesAnswers = 1
        assertEquals("No answer came back, so it may have run. Check before you try again.", why())
        assertEquals(1, host.ran.size)
    }

    @Test
    fun `an allowed call that hangs ends by itself and is not sent again`() = runTest {
        host.hangs = true
        assertEquals("No answer came back, so it may have run. Check before you try again.", why())
        assertEquals(1, host.ran.size)
        assertEquals(70_000L, currentTime)
    }

    @Test
    fun `a read that lost its answer is asked once more`() = runTest {
        host.losesAnswers = 1
        assertEquals(CardReply.Done(JsonPrimitive("ok")), tools.call("host/c1", list(), approved = false))

        host.losesAnswers = 5
        assertEquals("No answer came back.", why(list(), approved = false))
        assertEquals(4, host.asked.size)
    }

    @Test
    fun `out of reach of the computer an allowed call is not sent`() = runTest {
        connected = false
        assertEquals("The computer is out of reach, so nothing was sent.", why())
        assertTrue(host.asked.isEmpty())
    }

    @Test
    fun `a chat without a project has no tools`() = runTest {
        project = null
        assertEquals("This chat has no project, so its cards have no tools.", why(list(), approved = false))
        assertTrue(host.asked.isEmpty())
    }

    @Test
    fun `a card of another computer's chat calls nothing here`() = runTest {
        assertTrue(tools.call("elsewhere", list(), approved = false) is CardReply.Failed)
        assertTrue(host.asked.isEmpty())
    }

    @Test
    fun `a computer that has no tools for cards says so`() = runTest {
        host.instead = WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_ROUTE_REFUSED"), "route"))
        assertEquals("This computer cannot run tools for cards yet.", why(list(), approved = false))
    }

    @Test
    fun `each refusal has plain words`() = runTest {
        val words = listOf(
            "APPROVE_NOT_ALLOWED" to "This phone may not allow tools on this computer. Allow it on the computer.",
            "FORBIDDEN" to "This computer does not run tools for this phone.",
            "MCP_CALL_INVALID" to "The computer cannot read this call.",
            "MCP_UNAVAILABLE" to "Tools are not available on this computer now.",
            "MCP_SERVER_UNKNOWN" to "This chat has no server for this tool.",
            "MCP_AUTH_REQUIRED" to "The tool's server needs a sign-in. Sign in from Troupe on the computer.",
            "MCP_TOOL_UNKNOWN" to "The server has no such tool.",
            "MCP_INPUT_REQUIRED" to "The tool asked for more input, which a card cannot give.",
            "MCP_TASK" to "The tool started a longer task, which a card cannot follow.",
            "MCP_TOOL_ERROR" to "raw words",
        )
        for ((code, plain) in words) {
            host.instead = host.refuses(code, "raw words")
            assertEquals(code, plain, why())
        }
    }

    @Test
    fun `an allowed call that the server did not finish may have run`() = runTest {
        val maybe = "No answer came back, so it may have run. Check before you try again."
        for ((code, read) in listOf("MCP_TIMEOUT" to "The tool took longer than a minute.", "MCP_SERVER_UNAVAILABLE" to "The tool's server did not answer.")) {
            host.instead = host.refuses(code, "raw words")
            assertEquals(maybe, why())
            assertEquals(read, why(list(), approved = false))
        }
    }

    @Test
    fun `an allowed call whose answer is too large is done`() = runTest {
        host.instead = host.refuses("MCP_RESULT_TOO_LARGE", "raw words")
        assertTrue(tools.call("host/c1", add(), approved = true) is CardReply.Done)
        assertEquals("The answer is too large for a card.", why(list(), approved = false))
    }
}
