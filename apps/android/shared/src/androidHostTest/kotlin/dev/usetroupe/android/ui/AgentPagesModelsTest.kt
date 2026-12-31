package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.fakes.AccountFrames
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.ScriptedHost
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.agents.AgentPlace
import dev.usetroupe.android.feature.settings.agents.AgentTask
import dev.usetroupe.android.feature.settings.agents.AgentsEvent
import dev.usetroupe.android.feature.settings.agents.AgentsList
import dev.usetroupe.android.feature.settings.agents.SettingsAgent
import dev.usetroupe.android.feature.settings.agents.SignInEvent
import dev.usetroupe.android.feature.settings.agents.SignInStep
import dev.usetroupe.android.feature.settings.subagents.SubagentsEvent
import dev.usetroupe.android.feature.settings.subagents.SubagentsPage
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The models of Settings, Agents and Settings, Subagents, over a computer that answers on the wire. */
@OptIn(ExperimentalCoroutinesApi::class)
class AgentPagesModelsTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val studio = SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online, inUse = true)
    private val computer = MutableStateFlow<SettingsComputer?>(studio)
    private val workspace = MutableStateFlow<HostWorkspace?>(null)

    private fun TestScope.agents(host: ScriptedHost): AgentsViewModel {
        workspace.value = host.workspace(backgroundScope)
        val vm = AgentsViewModel(workspace, computer)
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        return vm
    }

    private fun AgentsViewModel.agent(name: String): SettingsAgent =
        (state.value.list as AgentsList.Ready).agents.first { it.name == name }

    @Test
    fun eachAgentSaysItsStateInWords() = runTest(main.dispatcher) {
        val vm = agents(AccountFrames.studio())
        val said = (vm.state.value.list as AgentsList.Ready).agents.map { Triple(it.name, it.place, it.says) }
        assertEquals(
            listOf(
                Triple("Claude Code", AgentPlace.InUse, "Signed in, 2 accounts"),
                Triple("Codex", AgentPlace.InUse, "Signed in"),
                Triple("Gemini CLI", AgentPlace.InUse, "Ready"),
                Triple("OpenCode", AgentPlace.NotInstalled, null),
                Triple("Python Agent", AgentPlace.NotInstalled, "Needs uv on the computer"),
            ),
            said,
        )
        assertEquals(AgentTask.Install, vm.agent("OpenCode").task)
        assertNull("nothing this phone can do about uv", vm.agent("Python Agent").task)
        assertTrue(vm.agent("Claude Code").hasAccounts)
        assertTrue("this app cannot tell", vm.agent("Gemini CLI").mayNeedSignIn)
    }

    @Test
    fun withEveryAgentSignedInItsRowHasNothingToSay() = runTest(main.dispatcher) {
        agents(AccountFrames.studio())
        assertEquals(SettingsRow.Nothing, AccountsMapping.agentsRow(workspace.value!!).first { it?.known == true })
    }

    @Test
    fun withNobodySignedInTheAccountsHaveNothingToSay() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        AccountProvider.entries.forEach {
            host.answer(it.methods.listAccounts.type.value, AccountFrames.accounts(AccountFrames.account("default", "Default", signedIn = false)))
            host.answer(it.methods.listUsage.type.value, """{"usage":[]}""")
        }
        agents(host)
        assertEquals(SettingsRow.Nothing, AccountsMapping.accountsRow(workspace.value!!).first { it?.known == true })
    }

    @Test
    fun aSignedOutAgentAsksOnlyWhenItIsUsed() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val codex = AccountProvider.Codex.methods.listAccounts.type.value
        host.answer(codex, AccountFrames.accounts(AccountFrames.account("default", "Default", signedIn = false)))
        val used = agents(host).agent("Codex")
        assertEquals(Triple("Signed out", true, AgentTask.SignIn), Triple(used.says, used.warns, used.task))
        assertEquals(SettingsRow("1 needs sign-in", needsYou = true), AccountsMapping.agentsRow(workspace.value!!).first { it?.value != null })

        host.answer("store_read", AccountFrames.stored("claude-acp"))
        val unused = agents(host).agent("Codex")
        assertEquals(Triple("Signed out", false, AgentTask.SignIn), Triple(unused.says, unused.warns, unused.task))
        assertEquals(AgentPlace.Available, unused.place)
    }

    @Test
    fun anInstallSaysThatItRunsThenThatItIsReadyOrWhyNot() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = agents(host)
        host.refuse("install_acp_agent", "DOWNLOAD_FAILED", "The download failed.")
        host.hold("install_acp_agent")
        vm.onEvent(AgentsEvent.Install("acp-registry:opencode"))
        runCurrent()
        assertEquals("Installing…", vm.agent("OpenCode").says)
        assertNull(vm.agent("OpenCode").task)
        assertEquals(listOf("""{"agentId":"opencode"}"""), host.payloads("install_acp_agent"))

        host.release("install_acp_agent")
        runCurrent()
        assertEquals("The download failed.", vm.agent("OpenCode").says)
        assertEquals(AgentTask.Install, vm.agent("OpenCode").task)

        host.answer("install_acp_agent", """{"command":"opencode","args":[]}""")
        host.answer("list_acp_catalog", AccountFrames.catalog(AccountFrames.agent("opencode", "OpenCode")))
        vm.onEvent(AgentsEvent.Install("acp-registry:opencode"))
        runCurrent()
        assertEquals("Ready", vm.agent("OpenCode").says)
    }

    @Test
    fun theAgentsOfTheLastComputerAreGoneAtOnce() = runTest(main.dispatcher) {
        val vm = agents(AccountFrames.studio())
        computer.value = studio.copy(id = Fixtures.HOST_B, name = "Laptop")
        runCurrent()
        assertEquals(AgentsList.Loading, vm.state.value.list)
        workspace.value = ScriptedHost().workspace(backgroundScope, Fixtures.HOST_B)
        runCurrent()
        assertEquals("it answers nothing", AgentsList.Failed, vm.state.value.list)
    }

    @Test
    fun aSignInWithADeviceCodeShowsTheCodeAndClosesWhenItIsDone() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer("start_codex_account_login", AccountFrames.spawned("chat-gpt", "chat-gpt-device-code"))
        host.answer("authenticate_agent", "{}")
        host.answer("respond_elicitation", "{}")
        host.answer("kill_agent", "{}")
        val vm = agents(host)
        val signIn = { event: SignInEvent -> vm.onEvent(AgentsEvent.InSignIn(event)); runCurrent() }
        val step = { vm.state.value.signIn?.step }

        vm.onEvent(AgentsEvent.SignIn("acp-registry:codex-acp"))
        runCurrent()
        assertEquals("the way that works from a phone first", listOf("chat-gpt-device-code", "chat-gpt"), (step() as SignInStep.Choose).ways.map { it.id })

        host.hold("authenticate_agent")
        signIn(SignInEvent.Pick("chat-gpt-device-code"))
        assertEquals(SignInStep.Waiting, step())
        assertEquals(listOf("""{"agentId":"agent-sign-in","methodId":"chat-gpt-device-code"}"""), host.payloads("authenticate_agent"))

        host.tellAgents("agent_sign_in_request", """{"agentId":"another","requestId":"q0","url":"https://login.invalid/other","message":"no"}""")
        host.tellAgents("agent_sign_in_request", """{"agentId":"agent-sign-in","requestId":"q1","url":"https://login.invalid/device","message":"Enter this code: ABCD-1234"}""")
        runCurrent()
        assertEquals(SignInStep.EnterCode("https://login.invalid/device", "Enter this code", "ABCD-1234"), step())

        signIn(SignInEvent.Opened)
        signIn(SignInEvent.Opened)
        assertTrue((step() as SignInStep.EnterCode).opened)
        assertEquals("told once", listOf("""{"agentId":"agent-sign-in","requestId":"q1","action":"accept"}"""), host.payloads("respond_elicitation"))

        host.release("authenticate_agent")
        runCurrent()
        assertNull(vm.state.value.signIn)
        assertEquals("the agent of the sign-in is ended", listOf("""{"agentId":"agent-sign-in"}"""), host.payloads("kill_agent"))
    }

    @Test
    fun theAddressOfThePageGoesBackToTheComputer() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer("spawn_agent", AccountFrames.spawned("oauth"))
        host.answer("authenticate_agent", "{}")
        host.answer("kill_agent", "{}")
        host.answer("acp_deliver_auth_redirect", """{"status":500}""")
        val vm = agents(host)
        val signIn = { event: SignInEvent -> vm.onEvent(AgentsEvent.InSignIn(event)); runCurrent() }
        val step = { vm.state.value.signIn?.step }
        host.hold("authenticate_agent")

        vm.onEvent(AgentsEvent.SignIn("acp-registry:gemini"))
        runCurrent()
        host.tellAgents("browser_open_request", """{"agentId":"agent-sign-in","url":"https://login.invalid/start"}""")
        runCurrent()
        assertEquals("https://login.invalid/start", (step() as SignInStep.PasteAddress).url)

        signIn(SignInEvent.Typed("https://login.invalid/start"))
        signIn(SignInEvent.Send)
        assertEquals("Paste the address that starts with http://localhost or http://127.0.0.1.", (step() as SignInStep.PasteAddress).error)
        assertTrue(host.payloads("acp_deliver_auth_redirect").isEmpty())

        signIn(SignInEvent.Typed(" http://localhost:1455/?code=abc "))
        assertNull((step() as SignInStep.PasteAddress).error)
        signIn(SignInEvent.Send)
        assertEquals("Gemini CLI did not take this address. Start again and paste the new one.", (step() as SignInStep.PasteAddress).error)
        assertEquals(listOf("""{"agentId":"agent-sign-in","url":"http://localhost:1455/?code=abc"}"""), host.payloads("acp_deliver_auth_redirect"))

        host.answer("acp_deliver_auth_redirect", """{"status":200}""")
        signIn(SignInEvent.Send)
        assertEquals(SignInStep.Waiting, step())
        host.release("authenticate_agent")
        runCurrent()
        assertEquals(SignInStep.Done("Gemini CLI is signed in on Studio."), step())
        signIn(SignInEvent.Close)
        assertNull(vm.state.value.signIn)
    }

    @Test
    fun aSignInThatIsCalledOffEndsItsAgentAlsoOneThatWasStillStarting() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer("spawn_agent", AccountFrames.spawned("oauth"))
        host.answer("kill_agent", "{}")
        val vm = agents(host)
        host.hold("spawn_agent")
        vm.onEvent(AgentsEvent.SignIn("acp-registry:gemini"))
        runCurrent()
        assertEquals(SignInStep.Starting, vm.state.value.signIn?.step)

        vm.onEvent(AgentsEvent.InSignIn(SignInEvent.Close))
        runCurrent()
        assertNull(vm.state.value.signIn)
        host.release("spawn_agent")
        runCurrent()
        assertNull(vm.state.value.signIn)
        assertTrue(host.payloads("authenticate_agent").isEmpty())
        assertEquals(1, host.payloads("kill_agent").size)
    }

    @Test
    fun anAgentThatSignsInOnlyInATerminalSaysSo() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer("spawn_agent", AccountFrames.spawned("login").replace("\"type\":\"agent\"", "\"type\":\"terminal\""))
        host.answer("kill_agent", "{}")
        val vm = agents(host)
        vm.onEvent(AgentsEvent.SignIn("acp-registry:gemini"))
        runCurrent()
        assertEquals(
            SignInStep.Failed("Gemini CLI signs in only on the computer itself. Open Troupe on Studio.", canRetry = false),
            vm.state.value.signIn?.step,
        )
        assertEquals(1, host.payloads("kill_agent").size)
    }

    private fun TestScope.subagents(host: ScriptedHost): SubagentsViewModel {
        workspace.value = host.workspace(backgroundScope)
        val vm = SubagentsViewModel(workspace, computer)
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        return vm
    }

    private val SubagentsViewModel.rules get() = (state.value.page as SubagentsPage.Ready).rules

    @Test
    fun theSubagentSettingsShowTheLastTapAtOnceAndTheComputersAnswerAfter() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = subagents(host)
        assertEquals(Triple(true, 4, 2), Triple(vm.rules.on, vm.rules.atOnce, vm.rules.levels))
        assertEquals(
            listOf("Claude Code" to "Asks first", "reviewer" to "Codex, small, does not ask"),
            vm.rules.profiles.map { it.name to it.detail },
        )
        assertTrue("reviewer is saved and does not ask", vm.rules.asksLess)

        host.answer("subagent_settings_set", AccountFrames.subagents(atOnce = 6))
        host.hold("subagent_settings_set")
        vm.onEvent(SubagentsEvent.SetAtOnce(5))
        vm.onEvent(SubagentsEvent.SetAtOnce(6))
        runCurrent()
        assertEquals(6, vm.rules.atOnce)
        assertEquals("one after the other", listOf("""{"maxRunning":5}"""), host.payloads("subagent_settings_set"))
        host.release("subagent_settings_set")
        runCurrent()
        assertEquals(listOf("""{"maxRunning":5}""", """{"maxRunning":6}"""), host.payloads("subagent_settings_set"))
        assertEquals(6, vm.rules.atOnce)
        assertEquals(SettingsRow("Up to 6"), AccountsMapping.subagentsRow(workspace.value!!.also { host.answer("subagent_settings_get", AccountFrames.subagents(atOnce = 6)) }).first { it?.value != null })
    }

    @Test
    fun aSavedKindWhoseModeAsksLessCountsAlsoWhenItsRequestsAreAsked() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer("subagent_settings_get", AccountFrames.subagents(enabled = false).replace("\"allowAll\"", "\"ask\""))
        assertFalse(subagents(host).rules.asksLess)
        val further = AccountFrames.subagents(enabled = false).replace("\"allowAll\"", "\"ask\"").replace("\"mode\":null", "\"mode\":\"agent-full-access\"")
        host.answer("subagent_settings_get", further)
        assertTrue(subagents(host).rules.asksLess)
    }

    @Test
    fun aPhoneThatMayNotApprovePutsTheSwitchBackAndSaysWhy() = runTest(main.dispatcher) {
        val host = AccountFrames.studio().apply { answer("subagent_settings_get", AccountFrames.subagents(enabled = false)) }
        val vm = subagents(host)
        host.refuse("subagent_settings_set", "APPROVE_NOT_ALLOWED", "this device is not allowed to approve")
        vm.onEvent(SubagentsEvent.SetOn(true))
        runCurrent()
        assertFalse(vm.rules.on)
        assertEquals("Turning this on needs the right to approve, and this phone does not have it on Studio. Turn it on there.", vm.state.value.notSaved)
        vm.onOpened()
        runCurrent()
        assertNull("the next visit", vm.state.value.notSaved)
    }

    @Test
    fun anOlderComputerHasNoSubagentsRowAndThePageSaysSo() = runTest(main.dispatcher) {
        val old = ScriptedHost()
        assertEquals(SubagentsPage.TooOld, subagents(old).state.value.page)
        assertNull(AccountsMapping.subagentsRow(workspace.value!!).first())
        assertNull(AccountsMapping.accountsRow(workspace.value!!).first { it != SettingsRow() })
    }
}
