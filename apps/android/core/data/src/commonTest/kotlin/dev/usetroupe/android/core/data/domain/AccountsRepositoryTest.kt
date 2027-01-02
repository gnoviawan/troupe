package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AccountSignInMethods
import dev.usetroupe.android.core.model.AccountUsageStatus
import dev.usetroupe.android.core.model.ClaudeLoginCode
import dev.usetroupe.android.core.model.ClaudeLoginLink
import dev.usetroupe.android.core.model.ListUsagePayload
import dev.usetroupe.android.core.model.MayHoldSecrets
import dev.usetroupe.android.core.model.ProjectAccountPayload
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** What a screen reads about accounts and usage, from literal host replies, and what each change answers. */
@OptIn(ExperimentalCoroutinesApi::class)
class AccountsRepositoryTest : PlatformTest() {
    private val claude = AccountProvider.Claude
    private val projectA = ProjectId("fixture-proj-a")

    private fun AccountHost.loaded(provider: AccountProvider = claude): ProviderAccounts =
        assertIs<AccountsState.Loaded>(accounts.state(provider).value).value

    @Test
    fun `claude accounts with their plan and windows`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost()
        assertEquals(AccountsState.NotLoaded, h.accounts.state(claude).value)
        assertTrue(h.link.callsOf(claude.methods.listAccounts.type).isEmpty(), "nothing is read before a screen asks")

        h.accounts.load(claude)

        val personal = h.loaded().accounts.first()
        assertEquals("Personal", personal.name)
        assertEquals("Max", personal.plan)
        assertTrue(personal.isDefault)
        assertEquals(SignInState.SignedIn, personal.signIn)
        assertEquals(
            listOf(
                UsageWindow("5-hour limit", "5-hour", 100.0, AccountFrames.RESET),
                UsageWindow("Weekly limit", "weekly", 38.0, AccountFrames.WEEKLY_RESET),
                UsageWindow("Opus weekly limit", "Opus weekly", 84.5, AccountFrames.WEEKLY_RESET),
            ),
            personal.windows,
        )
        assertEquals(listOf(UsageLevel.Full, UsageLevel.Normal, UsageLevel.NearLimit), personal.windows.map { it.level })
        assertNull(h.loaded().find(AccountFrames.SPARE)?.windows?.single()?.resetsAt)
    }

    @Test
    fun `codex windows`() = runTest(UnconfinedTestDispatcher()) {
        val codex = AccountProvider.Codex
        val h = accountHost(codex) {
            answer(codex.methods.listAccounts, AccountFrames.CODEX_ACCOUNTS)
            answer(codex.methods.listUsage, AccountFrames.CODEX_USAGE)
        }
        h.accounts.load(codex)

        val account = h.loaded(codex).accounts.single()
        assertEquals("Plus", account.plan)
        assertEquals(
            listOf(UsageWindow("5-hour limit", "5-hour", 12.0, AccountFrames.RESET), UsageWindow("Weekly limit", "weekly", 80.0, AccountFrames.WEEKLY_RESET)),
            account.windows,
        )
        assertEquals("Weekly limit", account.fullest(AccountFrames.NOW)?.title)
        assertTrue(h.loaded(codex).autoSwitch)
    }

    @Test
    fun `antigravity windows keep the agent's words and count what is used`() = runTest(UnconfinedTestDispatcher()) {
        val antigravity = AccountProvider.Antigravity
        val h = accountHost(antigravity) {
            answer(antigravity.methods.listAccounts, AccountFrames.CODEX_ACCOUNTS)
            answer(antigravity.methods.listUsage, AccountFrames.ANTIGRAVITY_USAGE)
        }
        h.accounts.load(antigravity)

        assertEquals(
            listOf(UsageWindow("Gemini Models · Weekly Limit", null, 35.0, AccountFrames.WEEKLY_RESET)),
            h.loaded(antigravity).accounts.single().windows,
        )
    }

    @Test
    fun `a provider the computer does not have`() = runTest(UnconfinedTestDispatcher()) {
        val antigravity = AccountProvider.Antigravity
        val h = accountHost {
            answer(antigravity.methods.listAccounts, AccountFrames.ANTIGRAVITY_EMPTY)
            answer(antigravity.methods.listUsage, AccountFrames.ANTIGRAVITY_SIGNED_OUT)
            refuse(AccountProvider.Codex.methods.listAccounts.type, "not_implemented", "unknown request type")
        }
        h.accounts.load(antigravity)
        h.accounts.load(AccountProvider.Codex)

        assertFalse(h.loaded(antigravity).inUse)
        assertEquals(SignInState.SignedOut, h.loaded(antigravity).accounts.single().signIn)
        assertEquals(AccountsState.Unsupported, h.accounts.state(AccountProvider.Codex).value)
        assertTrue(h.link.callsOf(AccountProvider.Codex.methods.listUsage.type).isEmpty(), "an older computer is not asked again")
    }

    @Test
    fun `a login the provider refused has expired`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost {
            answer(claude.methods.listUsage, """{"usage":[{"accountId":"default","status":"signed_out","subscriptionType":null,"windows":[],"checkedAt":1798383500000,"message":null}]}""")
        }
        h.accounts.load(claude)

        assertEquals(SignInState.Expired, h.loaded().default?.signIn)
    }

    @Test
    fun `usage is kept a minute and read past the host's copy on demand`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost()
        h.accounts.load(claude)
        h.accounts.load(claude)
        assertEquals(listOf<Any?>(ListUsagePayload()), h.link.callsOf(claude.methods.listUsage.type).map { it.payload })

        h.accounts.load(claude, fresh = true)
        assertEquals(listOf<Any?>(ListUsagePayload(), ListUsagePayload(force = true)), h.link.callsOf(claude.methods.listUsage.type).map { it.payload })
    }

    @Test
    fun `accounts show without usage when it cannot be read`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost { failWith(claude.methods.listUsage.type, RequestFailure.Timeout) }
        h.accounts.load(claude)

        assertEquals(listOf("Personal", "Work", "Spare"), h.loaded().accounts.map { it.name })
        assertEquals(AccountUsageStatus.Error, h.loaded().accounts.first().usage, "it says so, and not that nobody asked")
    }

    @Test
    fun `usage of an earlier read says that it is old until the next one arrives`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost()
        h.accounts.load(claude)
        val windows = h.loaded().accounts.first().windows
        assertFalse(h.loaded().accounts.first().usageIsOld)

        h.link.failWith(claude.methods.listUsage.type, RequestFailure.Timeout)
        h.accounts.load(claude, fresh = true)
        assertTrue(h.loaded().accounts.first().usageIsOld)
        assertEquals(windows, h.loaded().accounts.first().windows)

        h.link.answer(claude.methods.listUsage, AccountFrames.CLAUDE_USAGE)
        h.accounts.load(claude, fresh = true)
        assertFalse(h.loaded().accounts.first().usageIsOld)
    }

    @Test
    fun `a sign-in to the account in use keeps new chats off the agents with the old login`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost()
        h.accounts.load(claude)
        assertEquals(Fixtures.AGENT, h.agents.agentForConfig(claude.configId)?.id?.value)

        h.accounts.signedIn(claude)

        assertNull(h.agents.agentForConfig(claude.configId))
        assertEquals(2, h.link.callsOf(claude.methods.listAccounts.type).size)
    }

    @Test
    fun `a view-only phone reads and cannot change`() = runTest(UnconfinedTestDispatcher()) {
        val m = claude.methods
        val h = accountHost {
            for (type in listOf(m.setDefault, m.setProjectAccount, m.setAutoSwitch, m.setResume, m.add, m.rename, m.remove, AccountSignInMethods.StartClaudeLink).map { it.type }) {
                refuse(type, "forbidden", "`$type` requires write capability; this connection is view-only")
            }
        }
        h.accounts.load(claude)
        val before = h.loaded()
        assertEquals(3, before.accounts.size)

        val changes: List<AccountResult<Any>> = listOf(
            h.accounts.setDefault(claude, AccountFrames.WORK),
            h.accounts.setProjectAccount(claude, projectA, AccountFrames.WORK),
            h.accounts.setAutoSwitch(claude, true),
            h.accounts.setResume(claude, SessionId(Fixtures.CHAT), AccountFrames.RESET),
            h.accounts.add(claude, "Another"),
            h.accounts.rename(claude, AccountFrames.WORK, "Another"),
            h.accounts.remove(claude, AccountFrames.WORK),
            h.accounts.startLinkSignIn(AccountFrames.WORK),
        )

        assertEquals(List(8) { AccountResult.ViewOnly }, changes)
        assertEquals(before, h.loaded())
    }

    @Test
    fun `a new default shows and new chats leave the old agent`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost { answer(claude.methods.setDefault, "{}") }
        h.accounts.load(claude)
        assertEquals(Fixtures.AGENT, h.agents.agentForConfig(claude.configId)?.id?.value)

        h.link.answer(claude.methods.listAccounts, AccountFrames.accounts(default = AccountFrames.WORK.value))
        assertEquals(AccountResult.Done(Unit), h.accounts.setDefault(claude, AccountFrames.WORK))

        assertEquals("Work", h.loaded().default?.name)
        assertNull(h.agents.agentForConfig(claude.configId), "that agent still runs on Personal")
        assertEquals(Fixtures.AGENT, h.agents.agentFor(SessionId(Fixtures.CHAT))?.id?.value, "its own chat keeps it")
    }

    @Test
    fun `new chats leave the old agent also when the list after a change does not arrive`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost { answer(claude.methods.setDefault, "{}") }
        h.accounts.load(claude)
        h.link.failWith(claude.methods.listAccounts.type, RequestFailure.Timeout)

        assertEquals(AccountResult.Done(Unit), h.accounts.setDefault(claude, AccountFrames.WORK))
        assertNull(h.agents.agentForConfig(claude.configId), "that agent still runs on Personal")

        h.link.answer(claude.methods.listAccounts, AccountFrames.accounts(default = AccountFrames.WORK.value))
        h.accounts.load(claude)
        assertEquals("Work", h.loaded().default?.name)
    }

    @Test
    fun `an agent that starts later is not shared while a project has its own account`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost {
            answer(claude.methods.listAccounts, AccountFrames.accounts(projects = """"fixture-proj-a":"${AccountFrames.WORK}""""))
        }
        h.accounts.load(claude)

        h.link.respond(WsRequestType.ListAgents, Fixtures.agents(agentRow("agent-of-project-a", "sess-new", claude)))
        h.link.watchFlow(WsWatchName.Agents).emit(WatchUpdate.AgentsState(Fixtures.agents(agentRow("agent-of-project-a", "", claude))))
        runCurrent()

        assertEquals("agent-of-project-a", h.agents.agentFor(SessionId("sess-new"))?.id?.value)
        assertNull(h.agents.agentForConfig(claude.configId))
    }

    @Test
    fun `new chats share no agent while a project has its own account`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost {
            answer(claude.methods.listAccounts, AccountFrames.accounts(projects = """"fixture-proj-c":"${AccountFrames.WORK}""""))
        }
        h.accounts.load(claude)

        assertNull(h.agents.agentForConfig(claude.configId))
    }

    @Test
    fun `a chat's account is its own then its project's then the default`() {
        val snapshot = AccountFrames.decode(
            claude.methods.listAccounts,
            AccountFrames.accounts(projects = """"fixture-proj-a":"${AccountFrames.WORK}"""", chats = """"sess-own":"${AccountFrames.SPARE}""""),
        )
        val value = ProviderAccounts(claude, snapshot)

        assertEquals("Spare", value.accountFor(projectA, SessionId("sess-own"))?.name)
        assertEquals("Work", value.accountFor(projectA, SessionId("sess-other"))?.name)
        assertEquals("Personal", value.accountFor(ProjectId("fixture-proj-c"))?.name)
        assertNull(value.ownAccountOf(ProjectId("fixture-proj-c")))
    }

    @Test
    fun `the other accounts come with the most room first`() {
        val snapshot = AccountFrames.decode(claude.methods.listAccounts, AccountFrames.accounts())
        val value = ProviderAccounts(claude, snapshot, AccountFrames.usage(claude, AccountFrames.CLAUDE_USAGE))

        assertEquals(listOf("Spare", "Work"), value.alternatives(AccountFrames.DEFAULT, AccountFrames.NOW).map { it.name })
        assertEquals(listOf("Spare"), value.alternatives(AccountFrames.WORK, AccountFrames.NOW).map { it.name }, "Personal is full")
        assertEquals(listOf("Personal", "Spare"), value.alternatives(AccountFrames.WORK, AccountFrames.WEEKLY_RESET).map { it.name }, "its windows are over")
    }

    @Test
    fun `a signed out account says so`() = runTest(UnconfinedTestDispatcher()) {
        val message = "The project's Codex account \"Default\" is not signed in. Sign in to it in Settings → Provider, then choose it again."
        val codex = AccountProvider.Codex
        val h = accountHost(codex) { refuse(codex.methods.setProjectAccount.type, "codex_account_signed_out", message) }

        assertEquals(AccountResult.SignedOut(message), h.accounts.setProjectAccount(codex, projectA, null))
        assertEquals(ProjectAccountPayload(projectA), h.link.callsOf(codex.methods.setProjectAccount.type).single().payload)
    }

    @Test
    fun `a name in a refusal and a sign-in link stay out of toString`() = runTest(UnconfinedTestDispatcher()) {
        val refusal = "The Claude account \"me@example.com\" is not signed in."
        val h = accountHost {
            answer(AccountSignInMethods.StartClaudeLink, """{"url":"https://claude.example/authorize?state=secret"}""")
            refuse(claude.methods.setDefault.type, "claude_account_signed_out", refusal)
            refuse(claude.methods.remove.type, "not_found", refusal)
        }
        val texts = listOf(
            h.accounts.setDefault(claude, AccountFrames.WORK),
            h.accounts.remove(claude, AccountFrames.WORK),
            h.accounts.startLinkSignIn(AccountFrames.WORK),
            AccountsState.Failed(refusal),
            MoveResult.SignedOut(refusal),
            MoveResult.Failed(refusal),
        ).map { it.toString() }

        assertEquals(listOf("SignedOut", "Failed(code=not_found)", "Done(value=ClaudeLoginLink)", "Failed", "SignedOut", "Failed"), texts)
    }

    @Test
    fun `claude signs in with a link and a code`() = runTest(UnconfinedTestDispatcher()) {
        val h = accountHost {
            answer(AccountSignInMethods.StartClaudeLink, """{"url":"https://claude.example/authorize"}""")
            refuse(AccountSignInMethods.FinishClaudeLink.type, "claude_login_code_incomplete", "The code is cut short.")
        }
        assertEquals(AccountResult.Done(ClaudeLoginLink("https://claude.example/authorize")), h.accounts.startLinkSignIn(AccountFrames.WORK))

        val short = assertIs<AccountResult.Failed>(h.accounts.finishLinkSignIn(AccountFrames.WORK, "abc"))
        assertTrue(short.signInStillOpen)

        h.link.answer(AccountSignInMethods.FinishClaudeLink, "{}")
        assertEquals(AccountResult.Done(Unit), h.accounts.finishLinkSignIn(AccountFrames.WORK, " abc#def "))
        val sent = h.link.callsOf(AccountSignInMethods.FinishClaudeLink.type).last()
        assertEquals(ClaudeLoginCode(AccountFrames.WORK, "abc#def"), sent.payload)
        assertNotNull(sent.commandId, "the host refuses it without one")
        assertEquals(true, (sent.payload as? MayHoldSecrets)?.holdsSecrets, "the phone keeps no code")
        assertEquals(1, h.link.callsOf(claude.methods.listUsage.type).size, "the new login's usage is read")
    }

    @Test
    fun `a codex sign-in starts the agent of this computer`() = runTest(UnconfinedTestDispatcher()) {
        val codex = AccountProvider.Codex
        val h = accountHost(codex) { answer(AccountSignInMethods.StartCodex, Fixtures.SPAWN_REPLY) }

        val started = assertIs<AccountResult.Done<*>>(h.accounts.startAgentSignIn(codex, AccountId("default")))
        assertEquals(Fixtures.spawn(Fixtures.SPAWN_REPLY), started.value)
        assertEquals("agent_missing", assertIs<AccountResult.Failed>(h.accounts.checkUsage(AccountId("default"))).code)
    }
}
