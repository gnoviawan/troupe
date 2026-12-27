package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** `POST /mcp-servers/call` as `docs/api-contracts.md` and `src-tauri/src/web/mcp_call_api.rs` describe it. */
class CardToolsApiTest {
    private var reply: WsResult<HttpInvokeReply> = WsResult.Failed(RequestFailure.Malformed)
    private val sent = mutableListOf<HttpInvokeRequest>()
    private val api = CardToolsApi(
        WorkspaceHttp {
            sent += it
            reply
        },
    )

    private fun answers(body: String, status: Int = 200) {
        reply = WsResult.Ok(HttpInvokeReply(status, emptyMap(), Base64.encode(body.encodeToByteArray())))
    }

    private suspend fun call(approved: Boolean = false) =
        api.call("p1", "c1", "mcp__tracker__add", buildJsonObject { put("title", "Fix it") }, approved)

    @Test
    fun `a call names the project and the chat and says whether the reader allowed it`() = runTest {
        answers("""{"success":true,"data":{"result":{"count":3}}}""")

        val answer = call(approved = true)

        assertEquals(buildJsonObject { put("count", 3) }, assertIs<CardToolAnswer.Done>(answer).result)
        val request = sent.single()
        assertEquals("POST /mcp-servers/call", "${request.method} ${request.path}")
        assertEquals(
            Json.parseToJsonElement("""{"projectId":"p1","chatId":"c1","tool":"mcp__tracker__add","arguments":{"title":"Fix it"},"approved":true}"""),
            Json.parseToJsonElement(Base64.decode(request.bodyB64!!).decodeToString()),
        )
    }

    @Test
    fun `a refusal keeps the code and the words of the computer`() = runTest {
        answers("""{"success":false,"error":"add can change things","code":"NEEDS_APPROVAL"}""")
        assertEquals(CardToolAnswer.Refused(CardToolCodes.NEEDS_APPROVAL, "add can change things"), call())

        answers("""{"success":false,"error":"no write access","code":"FORBIDDEN"}""", status = 403)
        assertEquals(CardToolAnswer.Refused(WorkspaceCodes.FORBIDDEN, "no write access"), call())
    }

    @Test
    fun `a computer without the route is told apart from a lost answer`() = runTest {
        reply = WsResult.Err(WsError(WsErrorCode(WorkspaceCodes.ROUTE_REFUSED), "not a route a phone may use"))
        assertEquals(CardToolCodes.ROUTE_MISSING, assertIs<CardToolAnswer.Refused>(call()).code)

        answers("", status = 404)
        assertEquals(CardToolCodes.ROUTE_MISSING, assertIs<CardToolAnswer.Refused>(call()).code)
    }

    @Test
    fun `an answer that does not say whether the tool ran is lost`() = runTest {
        assertEquals(CardToolAnswer.Lost, call())

        answers("<html>bad gateway</html>", status = 502)
        assertEquals(CardToolAnswer.Lost, call())

        answers("cut off", status = 200)
        assertEquals(CardToolAnswer.Lost, call())

        reply = WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_TIMED_OUT"), "too slow"))
        assertEquals(CardToolAnswer.Lost, call())
    }
}
