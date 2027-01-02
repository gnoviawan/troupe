package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AgentOverlayPresentation
import dev.usetroupe.android.core.model.AgentOverride
import dev.usetroupe.android.core.model.OverlaySource
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * The agent picker projection, ported from `apps/rune/crates/model/src/selector/entries.rs` and
 * its two test cases (`entries_tests.rs`): a stored config wins over the catalog row, a binary
 * target's env is the fallback for an installed archive agent, and a custom config the catalog
 * does not name is appended.
 */
class ComposerProjectionTest : PlatformTest() {
    @Test
    fun `derive host config keeps the npx package args and env`() {
        val catalog = catalog(
            """{"id":"npx-agent","name":"Npx","version":"1","description":"","source":"bundled","distribution":{"npx":{"package":"pkg-a","args":["--acp"],"env":{"FOO":"1"}}},"runtimeRequirements":["npx"],"status":"ready","platformTargets":[]}""",
        )
        val config = ComposerProjection.deriveHostConfig(catalog.agents.single())
        assertNotNull(config)
        assertEquals("acp-registry:npx-agent", config?.configId)
        assertEquals("acp-registry:npx-agent", config?.id)
        assertEquals("npx", config?.command)
        assertEquals(listOf("-y", "pkg-a", "--acp"), config?.args)
        assertEquals(mapOf("FOO" to "1"), config?.env)
        assertEquals("npx-agent", config?.templateId)
    }

    @Test
    fun `derive host config keeps the uvx package env`() {
        val catalog = catalog(
            """{"id":"uvx-agent","name":"Uvx","version":"1","description":"","source":"bundled","distribution":{"uvx":{"package":"pkg-b","env":{"BAR":"2"}}},"runtimeRequirements":["uvx"],"status":"ready","platformTargets":[]}""",
        )
        val config = ComposerProjection.deriveHostConfig(catalog.agents.single())
        assertEquals("uvx", config?.command)
        assertEquals(listOf("pkg-b"), config?.args)
        assertEquals(mapOf("BAR" to "2"), config?.env)
    }

    @Test
    fun `an installed archive agent takes its binary target env`() {
        // `entries_tests.rs::resolve_catalog_entries_falls_back_to_binary_target_env_for_installed_archive_agents`
        val catalog = catalog(
            """{"id":"vtcode","name":"VT Code","version":"1","description":"","source":"bundled","status":"ready","installed":{"command":"/bin/vtcode","args":["acp"]},"distribution":{"binary":{"linux-x86_64":{"cmd":"vtcode","args":["acp"],"env":{"VT_ACP_ENABLED":"1"}}}},"runtimeRequirements":[],"platformTargets":[]}""",
        )
        val entry = ComposerProjection.entries(catalog, emptyList()).single()
        assertEquals(AgentStatus.Ready, entry.status)
        assertEquals("/bin/vtcode", entry.config?.command)
        assertEquals(listOf("acp"), entry.config?.args)
        assertEquals(mapOf("VT_ACP_ENABLED" to "1"), entry.config?.env)
    }

    @Test
    fun `a stored registry config wins over the catalog row`() {
        val catalog = catalog(
            """{"id":"claude-acp","name":"Claude Agent","version":"2","description":"d","source":"bundled","distribution":{"npx":{"package":"@anthropic/claude@2"}},"runtimeRequirements":["npx"],"status":"ready","platformTargets":[]}""",
        )
        val stored = StoredAgentConfig(
            id = "acp-registry:claude-acp",
            configId = "acp-registry:claude-acp",
            name = "My Claude",
            command = "/opt/claude",
            args = listOf("--acp"),
        )
        val entry = ComposerProjection.entries(catalog, listOf(stored)).single()
        assertEquals(AgentStatus.Ready, entry.status)
        assertEquals("/opt/claude", entry.config?.command)
        // The catalog name replaces the stored one for a generated registry config.
        assertEquals("Claude Agent", entry.config?.name)
        assertEquals("claude-acp", entry.config?.templateId)
    }

    @Test
    fun `a custom stored config the catalog does not name is appended`() {
        val catalog = catalog("""{"id":"amp-acp","name":"Amp","version":"1","description":"d","source":"bundled","distribution":{},"runtimeRequirements":[],"status":"install-required","platformTargets":[]}""")
        val stored = StoredAgentConfig(id = "fake-longrun", name = "Fake Longrun", command = "fake-agent")
        val entries = ComposerProjection.entries(catalog, listOf(stored))
        assertEquals(listOf("amp-acp", "fake-longrun"), entries.map { it.id })
        val amp = entries[0]
        assertEquals(AgentStatus.InstallRequired, amp.status)
        assertTrue(amp.installable)
        assertNull(amp.config)
        assertFalse(amp.ready)
        val custom = entries[1]
        assertEquals(AgentStatus.Ready, custom.status)
        assertTrue(custom.ready)
        assertEquals("fake-longrun", custom.configId)
    }

    @Test
    fun `a missing node runtime explains itself`() {
        val catalog = catalog("""{"id":"needs-node","name":"Needs Node","version":"1","description":"d","source":"bundled","distribution":{"npx":{"package":"pkg"}},"runtimeRequirements":["npx"],"status":"needs-runtime","platformTargets":[]}""")
        val entry = ComposerProjection.entries(catalog, emptyList()).single()
        assertEquals(AgentStatus.NeedsRuntime, entry.status)
        assertEquals("Install Node.js so npx is available on your PATH.", entry.unavailableReason)
        assertEquals("npx", entry.runtimeLauncher)
    }

    @Test
    fun `the stored agent list parses the versioned envelope and skips a broken entry`() {
        val list = StoredAgentList.fromJson(Fixtures.json(Fixtures.STORE_AGENTS))
        assertEquals(1, list.version)
        assertEquals(listOf("fake-longrun", "acp-registry:agoragentic-acp"), list.configs.map { it.id })
        assertEquals(mapOf("FAKE" to "1"), list.configs[0].env)
        assertEquals("fake-longrun", list.configs[0].key)
        assertTrue(list.configs[0].spawnable)

        val broken = StoredAgentList.fromJson(Fixtures.json("""{"_version":1,"data":[{"name":"no id"},{"id":"ok","name":"OK","command":"x"}]}"""))
        assertEquals(listOf("ok"), broken.configs.map { it.id })
    }

    @Test
    fun `a config id overrides the id for a spawn key`() {
        val config = StoredAgentConfig(id = "row-1", configId = "custom-agent", name = "C", command = "c")
        assertEquals("custom-agent", config.key)
        assertEquals("custom-agent", config.toAgentConfig().configId)
        assertEquals("C", config.toAgentConfig().name)
    }

    @Test
    fun `the picker reads the store and the catalog and projects them`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(
            dev.usetroupe.android.core.model.WsRequestType.StoreRead,
            dev.usetroupe.android.core.model.StoreReadReply(
                value = Fixtures.json(Fixtures.STORE_AGENTS),
                revision = 3,
            ),
        )
        link.respond(
            dev.usetroupe.android.core.model.WsRequestType.ListAcpCatalog,
            TroupeJson.decodeFromJsonElement(AcpCatalog.serializer(), Fixtures.json(Fixtures.CATALOG)),
        )
        val picker = PickerRepository(link, backgroundScope)
        runCurrent()

        val entries = picker.entries.value
        assertEquals(listOf("agoragentic-acp", "amp-acp", "fake-longrun"), entries.map { it.id })
        assertTrue(entries[0].ready)
        assertEquals(AgentStatus.InstallRequired, entries[1].status)
        assertEquals("fake-longrun", picker.entryForConfig("fake-longrun")?.configId)
    }

    @Test
    fun `the agents are listed once the host answered for the store and the catalog`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.refuse(WsRequestType.StoreRead, "not_found")
        link.failWith(WsRequestType.ListAcpCatalog, RequestFailure.Closed)
        val picker = PickerRepository(link, backgroundScope)
        runCurrent()
        assertFalse(picker.loaded.value, "the connection went away before the catalog came")

        link.respond(WsRequestType.ListAcpCatalog, TroupeJson.decodeFromJsonElement(AcpCatalog.serializer(), Fixtures.json(Fixtures.CATALOG)))
        picker.refresh()
        assertTrue(picker.loaded.value)
    }

    @Test
    fun `a list that did not come is unread until the next answer`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.refuse(WsRequestType.StoreRead, "not_found")
        link.failWith(WsRequestType.ListAcpCatalog, RequestFailure.Timeout)
        val picker = PickerRepository(link, backgroundScope)
        runCurrent()
        assertTrue(picker.unread.value, "nobody answered for the catalog")

        link.failWith(WsRequestType.ListAcpCatalog, RequestFailure.Closed)
        picker.refresh()
        assertFalse(picker.unread.value, "the connection went away, which the app shows by itself")

        link.refuse(WsRequestType.ListAcpCatalog, "internal")
        picker.refresh()
        assertTrue(picker.unread.value, "the computer refused the catalog")

        link.refuse(WsRequestType.ListAcpCatalog, "not_implemented")
        val answer = link.hold(WsRequestType.ListAcpCatalog)
        backgroundScope.launch { picker.refresh() }
        runCurrent()
        assertTrue(picker.unread.value, "still true while it is read again")
        answer.complete(Unit)
        runCurrent()
        assertFalse(picker.unread.value, "an older computer has no catalog, and that is all there is to say")

        link.respond(WsRequestType.ListAcpCatalog, TroupeJson.decodeFromJsonElement(AcpCatalog.serializer(), Fixtures.json(Fixtures.CATALOG)))
        picker.refresh()
        assertFalse(picker.unread.value)
    }

    @Test
    fun `the host overlay rides on the entry it names`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(
            dev.usetroupe.android.core.model.WsRequestType.ListAcpCatalog,
            TroupeJson.decodeFromJsonElement(AcpCatalog.serializer(), Fixtures.json(Fixtures.CATALOG)),
        )
        val amp = AgentOverride(id = "amp-acp", icon = "<svg/>")
        link.respond(
            dev.usetroupe.android.core.model.WsRequestType.GetAcpAgentOverlay,
            AgentOverlayPresentation(
                overrides = listOf(amp, AgentOverride(id = "amp-acp", name = "Second")),
                source = OverlaySource.Network,
            ),
        )
        val picker = PickerRepository(link, backgroundScope)
        runCurrent()

        val byId = picker.entries.value.associateBy { it.id }
        assertEquals(amp, byId.getValue("amp-acp").hostOverride)
        assertNull(byId.getValue("agoragentic-acp").hostOverride)
    }

    private fun catalog(agent: String): AcpCatalog =
        TroupeJson.decodeFromJsonElement(
            AcpCatalog.serializer(),
            Fixtures.json("""{"host":{"os":"linux","arch":"x86_64","runtimes":{}},"agents":[$agent]}"""),
        )
}
