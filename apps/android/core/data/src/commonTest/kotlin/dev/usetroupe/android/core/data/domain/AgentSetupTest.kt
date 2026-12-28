package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountSignInMethods
import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSetupMethods
import dev.usetroupe.android.core.model.AgentSignInNotice
import dev.usetroupe.android.core.model.AgentsDelta
import dev.usetroupe.android.core.model.AgentsWatchEvent
import dev.usetroupe.android.core.model.DeliverRedirectPayload
import dev.usetroupe.android.core.model.InstallAgentPayload
import dev.usetroupe.android.core.model.InstalledAgent
import dev.usetroupe.android.core.model.MayHoldSecrets
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.SubagentSettingsChange
import dev.usetroupe.android.core.model.SubagentSettingsMethods
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** Installing and signing in an agent, and the subagent settings, by what the host is asked and what a screen gets back. */
@OptIn(ExperimentalCoroutinesApi::class)
class AgentSetupTest : PlatformTest() {
    private val agent = AgentId(Fixtures.AGENT)

    private fun catalog(status: String, id: String = "gemini"): AcpCatalog = TroupeJson.decodeFromJsonElement(
        AcpCatalog.serializer(),
        Fixtures.json(
            """{"host":{"os":"linux","arch":"x86_64","runtimes":{"npx":true}},"agents":[{"id":"$id","name":"Gemini CLI","version":"1.0.0",
                "description":"","source":"bundled","distribution":{"npx":{"package":"gemini@1.0.0"}},"runtimeRequirements":["npx"],
                "status":"$status","platformTargets":[]}]}""",
        ),
    )

    private fun TestScope.host(configure: FakeHostLink.() -> Unit = {}): Pair<FakeHostLink, HostDomain> {
        val link = FakeHostLink()
        link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json("""{"_version":1,"data":[]}"""), revision = 0))
        link.respond(WsRequestType.ListAcpCatalog, catalog("ready"))
        link.configure()
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        runCurrent()
        return link to domain
    }

    @Test
    fun `an installed agent is ready at once`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { respond(WsRequestType.ListAcpCatalog, catalog("install-required")) }
        assertEquals(AgentStatus.InstallRequired, domain.picker.entries.value.single().status)
        link.on(AgentSetupMethods.Install.type) {
            link.respond(WsRequestType.ListAcpCatalog, catalog("ready"))
            WsResult.Ok(InstalledAgent("npx"))
        }

        assertEquals(SetupResult.Done(Unit), domain.setup.install("gemini"))
        assertEquals(InstallAgentPayload("gemini"), link.callsOf(AgentSetupMethods.Install.type).single().payload)
        assertTrue(domain.picker.entries.value.single().ready)
    }

    @Test
    fun `why an agent was not installed`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { refuse(AgentSetupMethods.Install.type, "DOWNLOAD_FAILED", "The download failed.") }
        assertEquals(SetupResult.Failed("DOWNLOAD_FAILED", "The download failed."), domain.setup.install("gemini"))
        link.refuse(AgentSetupMethods.Install.type, "forbidden")
        assertEquals(SetupResult.ViewOnly, domain.setup.install("gemini"))
        link.failWith(AgentSetupMethods.Install.type, RequestFailure.Timeout)
        assertEquals(SetupResult.Failed(null, null), domain.setup.install("gemini"))
    }

    @Test
    fun `an agent without accounts starts from its own launch command`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY)) }
        val started = assertIs<SetupResult.Done<*>>(domain.setup.start("acp-registry:gemini"))
        assertEquals(Fixtures.spawn(Fixtures.SPAWN_REPLY), started.value)
        assertEquals(1, link.callsOf(WsRequestType.SpawnAgent).size)
        assertEquals("agent_missing", assertIs<SetupResult.Failed>(domain.setup.start("acp-registry:nobody")).code)
    }

    @Test
    fun `an agent with accounts starts on the account's own login`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host {
            respond(WsRequestType.ListAcpCatalog, catalog("ready", id = "codex-acp"))
            respond(AccountSignInMethods.StartCodex.type, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        }
        assertIs<SetupResult.Done<*>>(domain.setup.start("acp-registry:codex-acp", AccountId("spare")))
        assertEquals(1, link.callsOf(AccountSignInMethods.StartCodex.type).size)
        assertTrue(link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }

    @Test
    fun `only this agent's sign-in is told`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host()
        val told = mutableListOf<AgentSignInNotice>()
        backgroundScope.launch { domain.setup.notices(agent).toList(told) }
        suspend fun page(of: String) = link.watchFlow(WsWatchName.Agents).emit(
            WatchUpdate.AgentsChanged(AgentsDelta(AgentsWatchEvent("browser_open_request"), Fixtures.json("""{"agentId":"$of","url":"https://login.invalid/$of"}"""))),
        )
        page("another")
        page(agent.value)
        assertEquals(listOf<AgentSignInNotice>(AgentSignInNotice.OpenPage(agent, "https://login.invalid/${agent.value}")), told)
    }

    @Test
    fun `the address of the sign-in page goes out as a command that stays off the disk`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { answer(AgentSetupMethods.DeliverRedirect, """{"status":200}""") }
        assertEquals(SetupResult.Done(true), domain.setup.sendBack(agent, " http://localhost:1455/?code=abc "))
        val call = link.callsOf(AgentSetupMethods.DeliverRedirect.type).single()
        assertEquals(DeliverRedirectPayload(agent, "http://localhost:1455/?code=abc"), call.payload)
        assertNotNull(call.commandId, "the host refuses it without one")
        assertEquals(true, (call.payload as? MayHoldSecrets)?.holdsSecrets)
        link.answer(AgentSetupMethods.DeliverRedirect, """{"status":500}""")
        assertEquals(SetupResult.Done(false), domain.setup.sendBack(agent, "http://localhost:1455/?code=abc"))
        link.answer(AgentSetupMethods.DeliverRedirect, """{"receipt":"accepted"}""")
        assertEquals(SetupResult.Done(true), domain.setup.sendBack(agent, "http://localhost:1455/?code=abc"), "all a second answer says")
    }

    private fun FakeHostLink.running(vararg ids: String) = respond(
        WsRequestType.ListAgents,
        Fixtures.agents(ids.joinToString(",", "[", "]") { """{"id":"$it","name":"Gemini CLI","configId":"acp-registry:gemini","capabilities":{}}""" }),
    )

    @Test
    fun `no new chat joins the agent of a sign-in`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY)) }
        val signingIn = assertIs<SetupResult.Done<SpawnOutcome>>(domain.setup.start("acp-registry:gemini")).value.agentId
        link.running(signingIn.value)
        domain.agents.refresh()
        assertNull(domain.agents.agentForConfig("acp-registry:gemini"))

        link.running(signingIn.value, "another")
        domain.agents.refresh()
        assertEquals("another", domain.agents.agentForConfig("acp-registry:gemini")?.id?.value)
    }

    @Test
    fun `no new chat joins it either while its start is still on the way`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host {
            respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
            running("before")
        }
        domain.agents.refresh()
        val gate = link.hold(WsRequestType.SpawnAgent)
        backgroundScope.launch { domain.setup.start("acp-registry:gemini") }
        runCurrent()
        link.running("just-started")
        domain.agents.refresh()
        assertNull(domain.agents.agentForConfig("acp-registry:gemini"), "it can be the one of the sign-in")
        link.running("before", "just-started")
        domain.agents.refresh()
        assertEquals("before", domain.agents.agentForConfig("acp-registry:gemini")?.id?.value)
        gate.complete(Unit)
        runCurrent()
        link.running("just-started")
        domain.agents.refresh()
        assertEquals("just-started", domain.agents.agentForConfig("acp-registry:gemini")?.id?.value, "the start's answer named another one")
    }

    @Test
    fun `the subagent settings follow each answer`() = runTest(UnconfinedTestDispatcher()) {
        val (link, domain) = host { answer(SubagentSettingsMethods.Get, """{"enabled":true,"maxRunning":4,"maxDepth":2,"agents":[],"profiles":[]}""") }
        assertNull(domain.subagents.settings.value)
        domain.subagents.read()
        assertEquals(4, domain.subagents.settings.value?.maxRunning)

        link.answer(SubagentSettingsMethods.Set, """{"enabled":true,"maxRunning":5,"maxDepth":2,"agents":[],"profiles":[]}""")
        assertIs<SetupResult.Done<*>>(domain.subagents.change(SubagentSettingsChange(maxRunning = 5)))
        assertEquals(5, domain.subagents.settings.value?.maxRunning)

        for ((code, answer) in mapOf(
            "forbidden" to SetupResult.ViewOnly,
            "APPROVE_NOT_ALLOWED" to SetupResult.MayNotApprove,
            "not_implemented" to SetupResult.Unsupported,
            "unsupported" to SetupResult.Unsupported,
            "VALIDATION_ERROR" to SetupResult.Failed("VALIDATION_ERROR", "refused"),
        )) {
            link.refuse(SubagentSettingsMethods.Set.type, code)
            assertEquals(answer, domain.subagents.change(SubagentSettingsChange(enabled = true)), code)
        }
        assertEquals(5, domain.subagents.settings.value?.maxRunning, "a refusal changes nothing")
    }
}
