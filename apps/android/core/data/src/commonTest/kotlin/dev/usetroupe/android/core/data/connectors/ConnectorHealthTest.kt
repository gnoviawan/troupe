package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.API
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.EVENTS
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.CatalogIcon
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorHealthTest : PlatformTest() {
    private val link = FakeHostLink()
    private val asked = mutableListOf<String>()
    private var icons = """{"success":true,"data":{"icons":{"http":{"dataUri":"data:image/png;base64,AA=="}}}}""" to 200
    private var tries = mutableMapOf(
        "Files" to """{"success":true,"data":{"status":"connected","tools":[{"name":"read"},{"name":"list"}]}}""",
        "HTTP API" to """{"success":true,"data":{"status":"authRequired","tools":[]}}""",
    )
    private var hold: CompletableDeferred<Unit>? = null

    private val files = connector(FILES)
    private val api = connector(API)
    private val events = connector(EVENTS)

    private fun connector(json: String) = assertNotNull(Connector.parse(Fixtures.json(json)))

    private fun TestScope.health() = ConnectorHealth(
        ConnectorServices(WorkspaceHttp(::answer)),
        ConnectorCatalog(link),
        backgroundScope,
        testScheduler.timeSource,
    )

    private suspend fun answer(request: HttpInvokeRequest): WsResult<HttpInvokeReply> {
        if (request.path.endsWith("/icons")) return reply(icons.first, icons.second)
        val body = Base64.decode(request.bodyB64!!).decodeToString()
        val name = tries.keys.first { "\"name\":\"$it\"" in body }
        asked += name
        hold?.await()
        return reply(tries.getValue(name))
    }

    private fun reply(body: String, status: Int = 200) = WsResult.Ok(HttpInvokeReply(status, emptyMap(), Base64.encode(body.encodeToByteArray())))

    @Test
    fun `a screen that opens has the ones that are on tried`() = runTest(UnconfinedTestDispatcher()) {
        val health = health()
        val answers = CompletableDeferred<Unit>().also { hold = it }

        health.look(listOf(files, api, events), dark = true)
        assertEquals(mapOf("stdio" to ConnectorStatus.Checking, "http" to ConnectorStatus.Checking), health.statuses.value)

        answers.complete(Unit)
        assertEquals(mapOf("stdio" to ConnectorStatus.Works(listOf(ConnectorTool("read"), ConnectorTool("list"))), "http" to ConnectorStatus.SignInNeeded), health.statuses.value)
        assertEquals("data:image/png;base64,AA==", health.logos.value["http"]?.dataUri)
        assertEquals(listOf("Files", "HTTP API"), asked)
    }

    @Test
    fun `an answer holds for minutes, but not for an edited connector`() = runTest(UnconfinedTestDispatcher()) {
        val health = health()
        health.look(listOf(files), dark = true)
        health.look(listOf(files), dark = true)
        assertEquals(1, asked.size)

        health.look(listOf(files.edited("Files", ConnectorLaunch.Command("other"))), dark = true)
        assertEquals(2, asked.size)

        testScheduler.advanceTimeBy(5 * 60_000 + 1)
        health.look(listOf(files.edited("Files", ConnectorLaunch.Command("other"))), dark = true)
        assertEquals(3, asked.size)
    }

    @Test
    fun `try again asks at once`() = runTest(UnconfinedTestDispatcher()) {
        tries["Files"] = """{"success":true,"data":{"status":"disconnected","tools":[],"error":"spawn failed"}}"""
        val health = health()
        health.look(listOf(files), dark = true)
        assertEquals(ConnectorStatus.Unreachable, health.statuses.value["stdio"])

        tries["Files"] = """{"success":true,"data":{"status":"connected","tools":[]}}"""
        health.again(files)
        assertEquals(ConnectorStatus.Works(emptyList()), health.statuses.value["stdio"])
    }

    /** `http_bridge.rs` refuses a route it does not know; the catalog's icons come over a request of their own. */
    @Test
    fun `an older computer is asked for no status, and gives the logos of its catalog`() = runTest(UnconfinedTestDispatcher()) {
        val refused = WorkspaceHttp { WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_ROUTE_REFUSED"), "refused")) }
        link.respond(WsRequestType.GetMcpCatalogIcon, CatalogIcon("image/svg+xml", "PHN2Zy8+"))
        val health = ConnectorHealth(ConnectorServices(refused), ConnectorCatalog(link), backgroundScope)
        val listed = connector("""{"id":"h","type":"http","name":"H","url":"https://mcp.example.com","catalog":{"name":"com.example/h","version":"1"},"enabled":true}""")

        health.look(listOf(files, listed), dark = true)

        assertEquals(emptyMap(), health.statuses.value)
        assertEquals(mapOf("h" to ConnectorIcon("data:image/svg+xml;base64,PHN2Zy8+", "catalog")), health.logos.value)
    }

    @Test
    fun `a phone that can only watch sees no status`() = runTest(UnconfinedTestDispatcher()) {
        icons = """{"success":false,"code":"READ_ONLY","error":"Read only"}""" to 403
        val health = health()
        health.look(listOf(files), dark = true)
        assertEquals(emptyMap(), health.statuses.value)
        assertEquals(emptyList(), asked)
    }

    /** An approved phone and an updated computer both answer the next time a screen asks. */
    @Test
    fun `a refusal does not outlive its reason`() = runTest(UnconfinedTestDispatcher()) {
        val served = icons
        icons = """{"success":false,"code":"READ_ONLY","error":"Read only"}""" to 403
        val health = health()
        health.look(listOf(files, api), dark = true)
        assertEquals(emptyMap(), health.statuses.value)

        icons = served
        health.look(listOf(files, api), dark = true)

        assertEquals(mapOf("stdio" to ConnectorStatus.Works(listOf(ConnectorTool("read"), ConnectorTool("list"))), "http" to ConnectorStatus.SignInNeeded), health.statuses.value)
        assertEquals("data:image/png;base64,AA==", health.logos.value["http"]?.dataUri)
    }

    @Test
    fun `a try that lost the computer says nothing about the connector`() = runTest(UnconfinedTestDispatcher()) {
        val lost = WorkspaceHttp { request ->
            if (request.path.endsWith("/icons")) reply(icons.first) else WsResult.Failed(RequestFailure.Closed)
        }
        val health = ConnectorHealth(ConnectorServices(lost), ConnectorCatalog(link), backgroundScope)
        health.look(listOf(files), dark = true)
        assertEquals(emptyMap(), health.statuses.value)
    }
}
