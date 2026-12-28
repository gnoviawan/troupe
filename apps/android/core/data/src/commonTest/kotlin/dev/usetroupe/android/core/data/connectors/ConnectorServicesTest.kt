package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.model.Connector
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
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlinx.coroutines.test.runTest

/** The `/mcp-servers` routes as `src-tauri/src/web/mcp_probe_api.rs` and `mcp_oauth_api.rs` serve them. */
class ConnectorServicesTest {
    private var reply: WsResult<HttpInvokeReply> = WsResult.Failed(RequestFailure.Malformed)
    private val sent = mutableListOf<HttpInvokeRequest>()
    private val services = ConnectorServices(
        WorkspaceHttp {
            sent += it
            reply
        },
    )
    private val files = assertNotNull(Connector.parse(Fixtures.json(FILES)))
    private val linear = assertNotNull(
        Connector.parse(
            Fixtures.json("""{"id":"h","type":"http","name":"H","url":"https://mcp.example.com","headers":[{"name":"Authorization","value":"sk-h"}],"catalog":{"name":"com.example/h","version":"1"}}"""),
        ),
    )

    private fun answers(body: String, status: Int = 200) {
        reply = WsResult.Ok(HttpInvokeReply(status, emptyMap(), Base64.encode(body.encodeToByteArray())))
    }

    private fun lastCall() = sent.last().let { "${it.method} ${it.path}" to Fixtures.json(Base64.decode(it.bodyB64!!).decodeToString()) }

    @Test
    fun `a check sends the whole server and reads its status and tools`() = runTest {
        answers("""{"success":true,"data":{"status":"connected","tools":[{"name":"read","description":"Read a file"},{"name":"list"}],"tokenGeneration":0}}""")
        assertEquals(
            ConnectorAnswer.Ok(ConnectorCheck.Connected(listOf(ConnectorTool("read", "Read a file"), ConnectorTool("list")))),
            services.check(files),
        )
        assertEquals(
            "POST /mcp-servers/probe" to Fixtures.json("""{"type":"stdio","name":"Files","command":"npx","args":["-y","files"],"env":[{"name":"KEY","value":"sk-1"}]}"""),
            lastCall(),
        )
        answers("""{"success":true,"data":{"status":"authRequired","tools":[],"tokenGeneration":0}}""")
        assertEquals(ConnectorAnswer.Ok(ConnectorCheck.SignInNeeded), services.check(linear))
        answers("""{"success":true,"data":{"status":"disconnected","tools":[],"error":"spawn failed","tokenGeneration":0}}""")
        assertEquals(ConnectorAnswer.Ok(ConnectorCheck.NotConnected("spawn failed")), services.check(files))
    }

    @Test
    fun `icons are asked for without a header or a variable`() = runTest {
        answers("""{"success":true,"data":{"icons":{"stdio":null,"h":{"dataUri":"data:image/png;base64,AA==","source":"catalog"}}}}""")
        assertEquals(ConnectorAnswer.Ok(mapOf("h" to ConnectorIcon("data:image/png;base64,AA==", "catalog"))), services.icons(listOf(files, linear), dark = true))
        assertEquals(
            "POST /mcp-servers/icons" to
                Fixtures.json("""{"servers":[{"id":"stdio","type":"stdio"},{"id":"h","type":"http","url":"https://mcp.example.com","catalogName":"com.example/h"}],"theme":"dark"}"""),
            lastCall(),
        )
    }

    @Test
    fun `a sign-in starts in the browser and ends with the address it came to`() = runTest {
        answers("""{"success":true,"data":{"authUrl":"https://auth.example/authorize?state=abc","redirectUri":"http://127.0.0.1:1/mcp/oauth/callback","tokenGeneration":3}}""")
        val started = assertIs<ConnectorAnswer.Ok<ConnectorSignIn>>(services.startSignIn("https://mcp.example.com")).value
        assertEquals("https://auth.example/authorize?state=abc", started.authUrl)
        assertFalse("abc" in started.toString())
        assertEquals("POST /mcp-servers/oauth/start" to Fixtures.json("""{"projectId":"","serverUrl":"https://mcp.example.com"}"""), lastCall())

        answers("""{"success":false,"error":"not the address of this sign-in","code":"OAUTH_BAD_REDIRECT"}""")
        assertEquals(ConnectorAnswer.Failed("OAUTH_BAD_REDIRECT", "not the address of this sign-in"), services.finishSignIn("https://elsewhere.example"))
        assertEquals("POST /mcp-servers/oauth/complete" to Fixtures.json("""{"projectId":"","callbackUrl":"https://elsewhere.example"}"""), lastCall())

        answers("""{"success":true,"data":{"hasToken":true,"tokenGeneration":4}}""")
        assertEquals(ConnectorAnswer.Ok(true), services.signedIn("https://mcp.example.com", started))
        answers("""{"success":true,"data":{"hasToken":true,"tokenGeneration":3}}""")
        assertEquals(ConnectorAnswer.Ok(false), services.signedIn("https://mcp.example.com", started), "that is the one from before, which may be expired")
        assertEquals(ConnectorAnswer.Ok(true), services.keepsSignIn("https://mcp.example.com"), "but the computer has it")
        assertEquals("POST /mcp-servers/oauth/status" to Fixtures.json("""{"projectId":"","serverUrl":"https://mcp.example.com"}"""), lastCall())
    }

    @Test
    fun `a computer that does not serve this is told apart from a failure`() = runTest {
        reply = WsResult.Err(WsError(WsErrorCode(WorkspaceCodes.ROUTE_REFUSED), "not a route a phone may use"))
        assertEquals(ConnectorAnswer.NotOffered, services.check(files))
        assertEquals(ConnectorAnswer.NotOffered, services.icons(listOf(files), dark = false))
        reply = WsResult.Err(WsError(WsErrorCode("not_implemented"), "http.invoke is not implemented"))
        assertEquals(ConnectorAnswer.NotOffered, services.check(files))
        answers("", status = 404)
        assertEquals(ConnectorAnswer.NotOffered, services.startSignIn("https://mcp.example.com"))
        reply = WsResult.Failed(RequestFailure.Timeout)
        assertIs<ConnectorAnswer.Failed>(services.check(files))
    }
}
