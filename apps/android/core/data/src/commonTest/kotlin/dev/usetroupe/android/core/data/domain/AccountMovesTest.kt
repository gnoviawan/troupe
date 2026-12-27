package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AccountChoiceReply
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.ChatAccountPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest

/** Going on with another account at a limit: the frames, their order, and what a repeated call sends. */
@OptIn(ExperimentalCoroutinesApi::class)
class AccountMovesTest : PlatformTest() {
    private val claude = AccountProvider.Claude
    private val chat = SessionId(Fixtures.CHAT)
    private val setChat = claude.methods.setChatAccount.type

    /** A host that keeps the chat's account and which agent has the chat, as the real one does. */
    private class HostState(val link: FakeHostLink, var others: String = "") {
        var own: String? = null
        var owner: String? = Fixtures.AGENT

        init {
            val m = AccountProvider.Claude.methods
            link.on(m.listAccounts.type) {
                WsResult.Ok(AccountFrames.decode(m.listAccounts, AccountFrames.accounts(chats = own?.let { """"${Fixtures.CHAT}":"$it"""" }.orEmpty())))
            }
            link.on(m.setChatAccount.type) { WsResult.Ok(setChat(it as ChatAccountPayload)) }
            link.on(WsRequestType.ListAgents) {
                val old = listOfNotNull(Fixtures.CHAT.takeIf { owner == Fixtures.AGENT }, others.ifEmpty { null }).joinToString(",")
                val rows = Fixtures.agents(agentRow(Fixtures.AGENT, old, AccountProvider.Claude)).filter { old.isNotEmpty() }
                WsResult.Ok(rows + owner.takeIf { it != null && it != Fixtures.AGENT }?.let { Fixtures.agents(agentRow(it, Fixtures.CHAT, AccountProvider.Claude)) }.orEmpty())
            }
            link.on(WsRequestType.CloseSession) { owner = null; WsResult.Ok(Empty) }
            link.on(WsRequestType.LoadSession) { owner = NEW_AGENT; WsResult.Ok(SessionReopenOutcome()) }
        }

        fun setChat(asked: ChatAccountPayload): AccountChoiceReply {
            val applied = asked.expectedAccountId?.value == (own ?: "default")
            if (applied) own = asked.accountId?.value
            return AccountChoiceReply(applied)
        }
    }

    private fun TestScope.host(others: String = "", configure: FakeHostLink.() -> Unit = {}): Pair<AccountHost, HostState> {
        lateinit var state: HostState
        val h = accountHost {
            state = HostState(this, others)
            configure()
        }
        return h to state
    }

    private suspend fun AccountHost.limit(): ChatLimit {
        accounts.load(claude)
        val personal = accounts.loaded(claude)?.default
        return ChatLimit(claude, personal, "5-hour", AccountFrames.RESET)
    }

    private fun AccountHost.moveFrames(): List<String> = frames(MOVE_FRAMES)

    @Test
    fun `the chat gets the account a new agent and the notice in order`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host()

        val result = h.moves.goOn(chat, h.limit(), AccountFrames.WORK)

        assertEquals("Work", assertIs<MoveResult.Moved>(result).account.name)
        assertEquals(listOf("set_chat_claude_account", "close_session", "kill_agent", "spawn_agent", "load_session", "send_prompt"), h.moveFrames())
        assertEquals(
            ChatAccountPayload(ProjectId("fixture-proj-a"), chat, AccountFrames.WORK, AccountFrames.DEFAULT),
            h.link.callsOf(setChat).single().payload,
        )
        assertEquals(KillAgentPayload(AgentId(Fixtures.AGENT)), h.link.callsOf(WsRequestType.KillAgent).single().payload)
        assertEquals(chat, (h.link.callsOf(WsRequestType.SpawnAgent).single().payload as SpawnAgentPayload).sessionId)
        val notice = h.link.sentPrompts.single()
        assertEquals(AgentId(NEW_AGENT), notice.agentId)
        assertEquals(
            "You moved this chat from Claude account Personal to Work because Personal reached its 5-hour limit. " +
                "Continue the task you were working on. Subagents and background commands that were running before the switch " +
                "were stopped; restart the ones that are still needed.",
            notice.text,
        )
        assertEquals(emptyMap(), h.moves.moving.value)
        assertNull(h.agents.agentForConfig(claude.configId), "no new chat joins the chat's own account")
    }

    @Test
    fun `an agent other chats run on stays`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host(others = "sess-other")

        assertIs<MoveResult.Moved>(h.moves.goOn(chat, h.limit(), AccountFrames.WORK))

        assertEquals(listOf("set_chat_claude_account", "close_session", "spawn_agent", "load_session", "send_prompt"), h.moveFrames())
    }

    @Test
    fun `a second tap joins the first and a later one finds the chat moved`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host()
        val limit = h.limit()
        val gate = h.link.hold(setChat)
        val taps = List(2) { async { h.moves.goOn(chat, limit, AccountFrames.WORK) } }
        assertEquals(mapOf(chat to AccountFrames.WORK), h.moves.moving.value)
        gate.complete(Unit)

        assertTrue(taps.awaitAll().all { it is MoveResult.Moved })
        assertEquals("Work", assertIs<MoveResult.MovedElsewhere>(h.moves.goOn(chat, limit, AccountFrames.WORK)).account?.name)
        assertEquals(1, h.link.sentPrompts.size)
        assertEquals(1, h.link.callsOf(setChat).size)
    }

    @Test
    fun `an answer lost on the way is not mistaken for another device`() = runTest(UnconfinedTestDispatcher()) {
        val (h, state) = host()
        val limit = h.limit()
        h.link.on(setChat) {
            state.setChat(it as ChatAccountPayload)
            WsResult.Failed(RequestFailure.Closed)
        }
        assertIs<MoveResult.Failed>(h.moves.goOn(chat, limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account"), h.moveFrames())

        assertIs<MoveResult.Moved>(h.moves.goOn(chat, limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account", "close_session", "kill_agent", "spawn_agent", "load_session", "send_prompt"), h.moveFrames())
    }

    @Test
    fun `a failed reopen goes on from there`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host()
        val limit = h.limit()
        val spawned = Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT))
        h.link.refuse(WsRequestType.SpawnAgent, "acp_error", "no free slot")
        assertEquals(MoveResult.Failed("no free slot"), h.moves.goOn(chat, limit, AccountFrames.WORK))

        h.link.respond(WsRequestType.SpawnAgent, spawned)
        assertIs<MoveResult.Moved>(h.moves.goOn(chat, limit, AccountFrames.WORK))
        assertEquals(
            listOf("set_chat_claude_account", "close_session", "kill_agent", "spawn_agent", "spawn_agent", "load_session", "send_prompt"),
            h.moveFrames(),
        )
    }

    @Test
    fun `somebody else moved the chat first`() = runTest(UnconfinedTestDispatcher()) {
        val (h, state) = host()
        val limit = h.limit()
        state.own = AccountFrames.SPARE.value

        assertEquals("Spare", assertIs<MoveResult.MovedElsewhere>(h.moves.goOn(chat, limit, AccountFrames.WORK)).account?.name)
        assertEquals(emptyList(), h.moveFrames())
    }

    @Test
    fun `a view-only phone and a signed out account stop before the agent does`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host()
        val limit = h.limit()
        h.link.refuse(setChat, "forbidden", "`set_chat_claude_account` requires write capability; this connection is view-only")
        assertEquals(MoveResult.ViewOnly, h.moves.goOn(chat, limit, AccountFrames.WORK))
        h.link.refuse(setChat, "claude_account_signed_out", "Work is not signed in.")
        assertEquals(MoveResult.SignedOut("Work is not signed in."), h.moves.goOn(chat, limit, AccountFrames.WORK))

        assertEquals(listOf("set_chat_claude_account", "set_chat_claude_account"), h.moveFrames())
    }

    @Test
    fun `a turn that hangs at the limit is cancelled first`() = runTest(UnconfinedTestDispatcher()) {
        val (h, _) = host()
        val limit = h.limit()
        h.transcripts.open(chat)
        val stream = h.link.stream(Fixtures.CHAT)
        stream.event(Fixtures.at(Fixtures.USER_PROMPT))
        val cancel = WsRequestType.CancelPrompt
        h.link.respond(cancel, Empty)

        val move = async { h.moves.goOn(chat, limit, AccountFrames.WORK) }
        assertEquals(listOf("set_chat_claude_account", "cancel_prompt"), h.moveFrames())
        stream.event(Fixtures.at(Fixtures.PROMPT_COMPLETE.replace("end_turn", "cancelled")))

        assertIs<MoveResult.Moved>(move.await())
        assertEquals("close_session", h.moveFrames()[2])
    }

    private companion object {
        val MOVE_FRAMES = setOf(
            "set_chat_claude_account", "set_claude_resume", "cancel_prompt", "close_session", "kill_agent",
            "spawn_agent", "load_session", "resume_session", "send_prompt",
        )
    }
}
