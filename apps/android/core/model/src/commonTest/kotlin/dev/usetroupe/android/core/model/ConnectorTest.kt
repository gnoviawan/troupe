package dev.usetroupe.android.core.model

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Entries of `shared/lww/acp/mcp-servers`, with the shapes of `src/renderer/lib/acp-mcp-persistence.test.ts`. */
class ConnectorTest {
    private fun json(text: String) = TroupeJson.parseToJsonElement(text)

    private fun connector(text: String): Connector = assertNotNull(Connector.parse(json(text)))

    private val files = """{"id":"id-1","type":"stdio","name":"files","command":"npx","args":["-y","@example/files@2.0.1","--key=sk-arg"],
        "env":[{"name":"FILES_ROOT","value":"sk-env","note":"mine"}],"enabled":true,
        "catalog":{"source":"mcp-registry","name":"io.github.example/files","version":"2.0.1","kind":"package","index":0,"repositoryId":null,"launchDigest":"abc123"},
        "color":"teal"}"""

    @Test
    fun anOlderEntryWithoutTypeOrSwitchIsAProgramThatIsOn() {
        val legacy = connector("""{"id":"legacy","name":"Legacy","command":"node"}""")
        assertTrue(legacy.enabled)
        assertEquals(ConnectorLaunch.Command("node"), legacy.launch)
        assertEquals(json("""{"type":"stdio","name":"Legacy","command":"node","args":[],"env":[]}"""), legacy.wire())
    }

    @Test
    fun whatAnAgentCannotStartIsNoConnector() {
        for (entry in listOf(
            """{"id":"bad","name":"Bad HTTP","type":"http","url":"not a url"}""",
            """{"id":"bad","name":"No command"}""",
            """{"id":"bad","name":"New kind","type":"grpc","url":"https://example.com"}""",
            """{"id":"bad","name":"Env map","command":"npx","env":{"A":"b"}}""",
            """{"id":"bad","command":"npx"}""",
            "null",
        )) assertNull(Connector.parse(json(entry)), entry)
    }

    @Test
    fun aSwitchKeepsEveryFieldTheAppDoesNotKnow() {
        val off = connector(files).withEnabled(false)
        assertFalse(off.enabled)
        val expected = JsonObject(json(files) as JsonObject + ("enabled" to JsonPrimitive(false)))
        assertEquals(expected, off.stored())
        assertEquals(JsonPrimitive("teal"), off.stored()["color"])
        assertEquals(ConnectorOrigin("io.github.example/files", "2.0.1"), off.origin)
    }

    @Test
    fun anEditToAnAddressDropsTheProgramAndKeepsTheRest() {
        val edited = connector(files).edited("weather", ConnectorLaunch.Remote("https://weather.example/mcp", listOf(ConnectorValue("X-Region", "eu"))))
        assertEquals(setOf("id", "type", "name", "url", "headers", "enabled", "catalog", "color"), edited.stored().keys)
        assertEquals(
            json("""{"type":"http","name":"weather","url":"https://weather.example/mcp","headers":[{"name":"X-Region","value":"eu"}]}"""),
            edited.wire(),
        )
    }

    @Test
    fun noSecretEverPrints() {
        val connector = connector(files)
        val remote = connector.edited("weather", ConnectorLaunch.Remote("https://weather.example/mcp?key=sk-url", listOf(ConnectorValue("Authorization", "sk-header"))))
        val printed = listOf(
            connector,
            connector.launch,
            remote,
            remote.launch,
            CreateSessionPayload(AgentId("a"), mcpServers = listOf(connector.wire())),
            SessionReopenPayload(AgentId("a"), SessionId("s"), "/w", mcpServers = listOf(remote.wire())),
            StoreReadReply(connector.stored(), 1),
            StoreWritePayload(CONNECTORS_STORE_KEY, connector.stored(), 1),
            StoreWriteReply(1, connector.stored()),
            StoreWatchState(true, connector.stored()),
            WatchUpdate.Store(StoreWatchState(true, connector.stored())),
            WsRequest("1", WsRequestType.StoreWrite, connector.stored()),
            WsReply.Ok("1", connector.stored()),
            HttpInvokeRequest("POST", "/mcp-servers/probe", bodyB64 = "sk-body"),
            InstallCommitPayload("plan-1", "digest", mapOf("key" to "sk-secret")),
            AnswerInstallPayload("r", SessionId("s"), InstallDecision.Approve, secretValues = mapOf("key" to "sk-secret")),
            WsMethods.CommitMcpInstall.decodeReply(WsReply.Ok("1", json(COMMITTED))),
        ).map { it.toString() }
        for (line in printed) assertFalse("sk-" in line, line)
    }

    @Test
    fun aPayloadWithConnectorsSaysItMayHoldSecrets() {
        assertFalse(CreateSessionPayload(AgentId("a")).holdsSecrets)
        assertTrue(CreateSessionPayload(AgentId("a"), mcpServers = listOf(connector(files).wire())).holdsSecrets)
        assertFalse(SessionReopenPayload(AgentId("a"), SessionId("s"), "/w").holdsSecrets)
        assertTrue(SessionReopenPayload(AgentId("a"), SessionId("s"), "/w", mcpServers = listOf(connector(files).wire())).holdsSecrets)
    }

    /** `crates/troupe-protocol/fixtures/handwritten.json` `get_chat_mcp_servers`. */
    @Test
    fun theHostNamesTheConnectorsOfAChatOrSaysItCannot() {
        assertEquals(
            json("""{"sessionId":"sess-fixture"}"""),
            WsMethods.GetChatMcpServers.request("req-chat-mcp-1", SessionIdPayload(SessionId("sess-fixture"))).payload,
        )
        fun reply(ids: String) = WsMethods.GetChatMcpServers.decodeReply(WsReply.Ok("r", json("""{"sessionId":"sess-fixture","serverIds":$ids,"maxServers":64}""")))
        assertNull(reply("null").serverIds)
        assertEquals(listOf("mcp-github", "mcp-linear"), reply("""["mcp-github","mcp-linear"]""").serverIds)
    }

    /** `src/renderer/lib/mcp-catalog-api.test.ts` `page` and `status`. */
    @Test
    fun theCatalogReadsAPageAndItsStatus() {
        val page = WsMethods.SearchMcpCatalog.decodeReply(
            WsReply.Ok(
                "r",
                json(
                    """{"items":[{"name":"to.hooka/mcp","title":null,"description":"Hooka MCP server","version":"0.1.2","status":"active","state":"needs-runtime",
                        "reason":{"code":"needs-runtime","runtime":"npx"},"defaultOption":{"kind":"package","index":0},"repositoryUrl":"https://github.com/hooka/mcp","hasIcon":true}],
                        "nextCursor":"1","total":2,"updatedAt":"2026-10-27T03:13:14.559Z","sample":false}""",
                ),
            ),
        )
        assertEquals("mcp", page.items.single().label)
        assertEquals(CatalogReason("needs-runtime", runtime = "npx"), page.items.single().reason)
        assertEquals(InstallChoice("package", 0), page.items.single().defaultOption)
        assertEquals("1", page.nextCursor)

        val status = WsMethods.GetMcpCatalogStatus.decodeReply(
            WsReply.Ok("r", json("""{"updatedAt":"2026-10-27T03:13:14.559Z","sample":false,"servers":54210,"sync":{"state":"syncing","full":false,"fetched":0}}""")),
        )
        assertEquals(CatalogStatus("2026-10-27T03:13:14.559Z", false, 54_210, CatalogSync("syncing", full = false, fetched = 0)), status)
    }

    /** `src-tauri/src/web/ws/mcp_catalog_tests.rs` `ws_and_http_describe_the_same_form`. */
    @Test
    fun anInstallNamesItsSourceKind() {
        assertEquals(
            json("""{"source":{"kind":"catalog","name":"com.tre-app/tre","version":"0.2.0"}}"""),
            WsMethods.DescribeMcpInstall.request("r1", InstallDescribePayload(InstallSource("com.tre-app/tre", "0.2.0"))).payload,
        )
    }

    /** `handwritten.json` `mcp_install_request`; the source can be pasted JSON and is not kept. */
    @Test
    fun anInstallRequestDropsItsSource() {
        val payload = """{"agentId":"agent-fixture","sessionId":"sess-fixture","requestId":"mcp-install-fixture","name":"fixture-server","title":"Fixture server",
            "transport":"stdio","form":{"source":{"kind":"import","json":"{\"env\":{\"KEY\":\"sk-pasted\"}}"},"choice":null,"title":"Fixture server","fields":[]},
            "consent":null,"planId":"plan-fixture","launchDigest":"sha256-fixture"}"""
        val event = SessionEvents.decode(WsEventType.McpInstallRequest, json(payload)) as SessionEvent.InstallRequested
        assertEquals("mcp-install-fixture", event.requestId)
        assertEquals("plan-fixture", event.planId)
        assertFalse("sk-pasted" in SessionEvents.encode(event).toString())
        assertFalse("sk-pasted" in event.toString())

        assertEquals(listOf("mcp-install-fixture"), listOf(json(payload), json("""{"requestId":7}""")).installRequests().map { it.requestId })
    }

    /** `handwritten.json` `mcp_install_resolved` and `mcp_registry_changed`. */
    @Test
    fun theEndOfAnInstallRequestReads() {
        val resolved = SessionEvents.decode(
            WsEventType.McpInstallResolved,
            json(
                """{"agentId":"agent-fixture","sessionId":"sess-fixture","requestId":"mcp-install-fixture","outcome":"installed","name":"fixture-server",
                    "serverId":"fixture-server","nextSteps":[],"oauth":false}""",
            ),
        ) as SessionEvent.InstallResolved
        assertEquals("installed", resolved.outcome)
        assertEquals("fixture-server", resolved.serverId)
        val changed = SessionEvents.decode(
            WsEventType.McpRegistryChanged,
            json("""{"agentId":"agent-fixture","sessionId":"sess-fixture","serverId":"fixture-server","name":"fixture-server"}"""),
        )
        assertEquals(SessionEvent.ConnectorsChanged(AgentId("agent-fixture"), SessionId("sess-fixture"), "fixture-server", "fixture-server"), changed)
    }

    private companion object {
        /** `src/renderer/hooks/use-mcp-catalog-install.test.ts` `COMMITTED`. */
        const val COMMITTED = """{"name":"weather-tools","config":{"transport":"http","url":"https://weather.example/mcp",
            "headers":[{"name":"Authorization","isSecret":true},{"name":"X-Region","isSecret":false}]},
            "secrets":[{"slot":"header","name":"Authorization","value":"Bearer sk-live"},{"slot":"header","name":"X-Region","value":"eu"}],
            "provenance":{"name":"io.example/weather","version":"1.2.0","kind":"remote","index":0,"repositoryId":"R_1"},"launchDigest":"digest-0123456789abcdef"}"""
    }
}
