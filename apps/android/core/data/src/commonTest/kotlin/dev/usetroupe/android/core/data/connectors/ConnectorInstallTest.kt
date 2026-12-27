package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.list
import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.CatalogItem
import dev.usetroupe.android.core.model.CatalogPage
import dev.usetroupe.android.core.model.CatalogSearchPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.InstallChoice
import dev.usetroupe.android.core.model.InstallCommitPayload
import dev.usetroupe.android.core.model.InstallDescribePayload
import dev.usetroupe.android.core.model.InstallPlanPayload
import dev.usetroupe.android.core.model.InstallSource
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** An install from the catalog, with the frames of `src/renderer/hooks/use-mcp-catalog-install.test.ts`. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorInstallTest : PlatformTest() {
    private val link = FakeHostLink()
    private val source = InstallSource("io.example/weather", "1.2.0")
    private val choice = InstallChoice("remote", 0)
    private val target = InstallTarget("io.example/weather", "1.2.0", "Weather Tools", choice)

    private fun <R : Any> replies(method: WsMethod<*, R>, json: String) =
        link.respond(method.type, method.decodeReply(WsReply.Ok("r", Fixtures.json(json))))

    private fun TestScope.install(fields: String = "$KEY,$REGION"): ConnectorInstall {
        replies(WsMethods.DescribeMcpInstall, """{"outcome":"form","form":{"source":$SOURCE,"choice":{"kind":"remote","index":0},"title":"Weather Tools","fields":[$fields]}}""")
        replies(WsMethods.PlanMcpInstall, """{"outcome":"plan","plan":$PLAN}""")
        replies(WsMethods.CommitMcpInstall, COMMITTED)
        link.respond(WsRequestType.CancelMcpInstall, Empty)
        var ids = 0
        val connectors = ConnectorsRepository(link, backgroundScope, idFactory = { "id-${++ids}" })
        return ConnectorInstall(link, connectors, backgroundScope).also { runCurrent() }
    }

    private fun payloads(type: WsRequestType) = link.callsOf(type).map { it.payload }

    @Test
    fun `an install asks what it needs then shows what will run then adds the approved entry`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val install = install()

        install.start(target)
        assertEquals(listOf<Any?>(InstallDescribePayload(source, choice)), payloads(WsRequestType.DescribeMcpInstall))
        val form = assertIs<InstallState.Form>(install.state.value)
        assertEquals("eu", form.values["header:X-Region"])

        install.submit()
        assertEquals(setOf("header:Authorization:key"), assertIs<InstallState.Form>(install.state.value).missing)
        assertTrue(payloads(WsRequestType.PlanMcpInstall).isEmpty(), "a blank required field asks for no review")

        install.change("header:Authorization:key", "sk-live")
        install.submit()
        assertEquals(
            listOf<Any?>(InstallPlanPayload(source, choice, mapOf("header:X-Region" to "eu"))),
            payloads(WsRequestType.PlanMcpInstall),
            "a secret does not go out for a review",
        )
        val review = assertIs<InstallState.Review>(install.state.value)
        assertEquals(listOf("sends-data-remote"), review.plan.consentView.warnings)
        assertFalse("sk-live" in review.toString())

        install.approve()
        assertEquals(
            listOf<Any?>(InstallCommitPayload("plan-1234abcd", "digest-0123456789abcdef", mapOf("header:Authorization:key" to "sk-live"))),
            payloads(WsRequestType.CommitMcpInstall),
        )
        assertEquals("weather-tools", assertIs<InstallState.Done>(install.state.value).connector.name)
        val entry = """{"id":"id-1","type":"http","name":"weather-tools","url":"https://weather.example/mcp",
            "headers":[{"name":"Authorization","value":"Bearer sk-live"},{"name":"X-Region","value":"eu"}],"enabled":true,
            "catalog":{"source":"mcp-registry","name":"io.example/weather","version":"1.2.0","kind":"remote","index":0,"repositoryId":"R_1","launchDigest":"digest-0123456789abcdef"}}"""
        assertEquals(Fixtures.json(list(FILES, entry)), store.value)
        assertTrue(link.calls.all { it.commandId == null }, "a request with a secret is never journaled")
        assertTrue(payloads(WsRequestType.CancelMcpInstall).isEmpty())
    }

    @Test
    fun `an item without fields goes straight to the review and back is not offered`() = runTest(UnconfinedTestDispatcher()) {
        val install = install(fields = "")
        install.start(target)
        val review = assertIs<InstallState.Review>(install.state.value)
        install.back()
        assertEquals(review, install.state.value)
    }

    @Test
    fun `leaving a review tells the computer and keeps what was typed`() = runTest(UnconfinedTestDispatcher()) {
        val install = install(fields = REGION)
        install.start(target)
        install.change("header:X-Region", "us")
        install.submit()

        install.back()
        assertEquals("us", assertIs<InstallState.Form>(install.state.value).values["header:X-Region"])
        install.submit()
        install.dismiss()

        assertEquals(InstallState.Idle, install.state.value)
        assertEquals(2, payloads(WsRequestType.CancelMcpInstall).size)
        assertTrue(payloads(WsRequestType.CommitMcpInstall).isEmpty())
    }

    @Test
    fun `an expired review ends the install and it can start over`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val install = install(fields = "")
        link.refuse(WsRequestType.CommitMcpInstall, "MCP_PLAN_EXPIRED", "the review expired")
        install.start(target)
        install.approve()

        val failed = assertIs<InstallState.Failed>(install.state.value)
        assertEquals(InstallFailure.Host("MCP_PLAN_EXPIRED", "the review expired"), failed.failure)
        assertTrue(failed.canStartOver)
        assertEquals(Fixtures.json(list(FILES)), store.value)
        install.startOver()
        assertIs<InstallState.Review>(install.state.value)
    }

    @Test
    fun `a field the computer refuses opens the form with its words`() = runTest(UnconfinedTestDispatcher()) {
        val install = install(fields = REGION)
        link.refuse(WsRequestType.PlanMcpInstall, "VALIDATION_ERROR", "Region: pick one of the choices")
        install.start(target)
        install.submit()
        assertEquals("Region: pick one of the choices", assertIs<InstallState.Form>(install.state.value).error)
    }

    @Test
    fun `what the computer cannot run or no longer lists stops the install`() = runTest(UnconfinedTestDispatcher()) {
        val install = install()
        replies(WsMethods.DescribeMcpInstall, """{"outcome":"unsupported","reason":{"code":"needs-runtime","runtime":"uvx"}}""")
        install.start(target)
        val unsupported = assertIs<InstallFailure.Unsupported>(assertIs<InstallState.Failed>(install.state.value).failure)
        assertEquals("uvx", unsupported.reason.runtime)

        link.refuse(WsRequestType.DescribeMcpInstall, "MCP_CATALOG_NOT_FOUND")
        install.startOver()
        assertFalse(assertIs<InstallState.Failed>(install.state.value).canStartOver)
    }

    @Test
    fun `an approved install that the list refuses says so`() = runTest(UnconfinedTestDispatcher()) {
        StoreScript(link, list(FILES))
        val install = install(fields = "")
        link.failWith(WsRequestType.StoreWrite, RequestFailure.Timeout)
        install.start(target)
        install.approve()
        assertIs<InstallFailure.Save>(assertIs<InstallState.Failed>(install.state.value).failure)
    }

    @Test
    fun `an answer to an install that was left does not end the next one`() = runTest(UnconfinedTestDispatcher()) {
        val install = install()
        val form = WsMethods.DescribeMcpInstall.decodeReply(
            WsReply.Ok("r", Fixtures.json("""{"outcome":"form","form":{"source":$SOURCE,"choice":null,"title":"Weather Tools","fields":[$KEY]}}""")),
        )
        val answers = link.hold(WsRequestType.DescribeMcpInstall)
        var asked = 0
        link.on(WsRequestType.DescribeMcpInstall) { if (asked++ == 0) WsResult.Failed(RequestFailure.Timeout) else WsResult.Ok(form) }

        install.start(target)
        install.dismiss()
        install.start(target)
        answers.complete(Unit)
        runCurrent()

        assertEquals(listOf("API key"), assertIs<InstallState.Form>(install.state.value).form.fields.map { it.label })
    }

    @Test
    fun `an install made again after a lost answer is one entry with what was typed last`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val install = install(fields = "")
        store.lostAnswers = 1
        install.start(target)
        install.approve()
        assertIs<InstallState.Failed>(install.state.value)

        install.startOver()
        replies(WsMethods.CommitMcpInstall, COMMITTED.replace("sk-live", "sk-second"))
        install.approve()

        assertEquals("weather-tools", assertIs<InstallState.Done>(install.state.value).connector.name)
        val entries = (store.value.jsonObject["data"] as JsonArray).map { it.jsonObject }
        assertEquals(listOf("Files", "weather-tools"), entries.map { it["name"]?.jsonPrimitive?.content })
        assertTrue("Bearer sk-second" in entries.last().toString())
    }

    /** `acp-mcp-persistence.test.ts` `catalogInstallEntry`. */
    @Test
    fun `an approved program becomes an entry with a free name`() {
        val approved = WsMethods.CommitMcpInstall.decodeReply(
            WsReply.Ok(
                "r",
                Fixtures.json(
                    """{"name":"files","config":{"transport":"stdio","command":"npx","args":["-y","@example/files@2.0.1"],"env":[{"name":"FILES_ROOT","isSecret":false}]},
                        "secrets":[{"slot":"env","name":"FILES_ROOT","value":"/srv/data"}],
                        "provenance":{"name":"io.github.example/files","version":"2.0.1","kind":"package","index":0,"repositoryId":null},"launchDigest":"abc123"}""",
                ),
            ),
        )
        assertEquals(
            Fixtures.json(
                """{"id":"id-1","type":"stdio","name":"files","command":"npx","args":["-y","@example/files@2.0.1"],"env":[{"name":"FILES_ROOT","value":"/srv/data"}],"enabled":true,
                    "catalog":{"source":"mcp-registry","name":"io.github.example/files","version":"2.0.1","kind":"package","index":0,"repositoryId":null,"launchDigest":"abc123"}}""",
            ),
            approved.connector("id-1", emptySet())?.stored() as JsonElement?,
        )
        assertEquals("files-3", approved.connector("id-1", setOf("files", "files-2"))?.name)
        assertNull(approved.copy(secrets = emptyList()).connector("id-1", emptySet()), "a value the computer did not send is no entry")
    }

    @Test
    fun `a search stays within what the computer reads`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(WsRequestType.SearchMcpCatalog, CatalogPage(items = emptyList()))
        val catalog = ConnectorCatalog(link)
        catalog.search("  ")
        catalog.search(" a b  c d e f g h i ", cursor = "50")
        assertEquals(
            listOf<Any?>(CatalogSearchPayload(null, null, 50), CatalogSearchPayload("a b c d e f g h", "50", 50)),
            payloads(WsRequestType.SearchMcpCatalog),
        )
        assertNull(InstallTarget.of(CatalogItem(name = "com.acme/docs", version = "1.0.0", state = "source-only")))
    }

    private companion object {
        const val SOURCE = """{"kind":"catalog","name":"io.example/weather","version":"1.2.0"}"""
        const val KEY = """{"id":"header:Authorization:key","label":"API key","target":{"kind":"header","name":"Authorization"},"variable":"key","isRequired":true,"isSecret":true,
            "format":"string","choices":null,"default":null,"placeholder":null,"description":null}"""
        const val REGION = """{"id":"header:X-Region","label":"Region","target":{"kind":"header","name":"X-Region"},"variable":null,"isRequired":false,"isSecret":false,
            "format":"string","choices":null,"default":"eu","placeholder":null,"description":null}"""
        const val CONFIG = """{"transport":"http","url":"https://weather.example/mcp","headers":[{"name":"Authorization","isSecret":true},{"name":"X-Region","isSecret":false}]}"""
        const val PLAN = """{"planId":"plan-1234abcd","name":"weather-tools","source":$SOURCE,"choice":{"kind":"remote","index":0},"expiresAt":"2026-11-01T00:10:00Z",
            "config":$CONFIG,"form":[$KEY,$REGION],"consentView":{"transport":"http","command":null,"argv":[],"url":"https://weather.example/mcp","env":[],"headers":[],
            "hostMounts":[],"warnings":["sends-data-remote"],"provenance":null},"launchDigest":"digest-0123456789abcdef"}"""
        const val COMMITTED = """{"name":"weather-tools","config":$CONFIG,"secrets":[{"slot":"header","name":"Authorization","value":"Bearer sk-live"},
            {"slot":"header","name":"X-Region","value":"eu"}],"provenance":{"name":"io.example/weather","version":"1.2.0","kind":"remote","index":0,"repositoryId":"R_1"},
            "launchDigest":"digest-0123456789abcdef"}"""
    }
}
