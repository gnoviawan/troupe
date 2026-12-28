package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.connectors.ChatConnectors
import dev.usetroupe.android.core.data.connectors.ConnectorsRepository
import dev.usetroupe.android.core.data.connectors.RestartBlock
import dev.usetroupe.android.core.data.connectors.RestartResult
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AccountChoiceReply
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.ChatAccountPayload
import dev.usetroupe.android.core.model.ChatActivityDelta
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.ScheduleResumePayload
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** Going on with another account at a limit: the frames, their order, and what a repeated call sends. */
@OptIn(ExperimentalCoroutinesApi::class)
class AccountMovesTest : PlatformTest() {
    private val claude = AccountProvider.Claude
    private val chat = SessionId(Fixtures.CHAT)
    private val setChat = claude.methods.setChatAccount.type
    private val oldAgent = AgentId(Fixtures.AGENT)
    private val newAgent = AgentId(NEW_AGENT)

    /** A host that keeps the chat's account and which agent has the chat, as the real one does. */
    private class HostState(val link: FakeHostLink, var others: String = "") {
        var own: String? = null
        var owner: String? = Fixtures.AGENT
        var listsAgents = true
        var default = "default"

        /** An agent that was started and has no chat. */
        var idle: String? = null

        init {
            val m = AccountProvider.Claude.methods
            link.on(m.listAccounts.type) {
                WsResult.Ok(AccountFrames.decode(m.listAccounts, AccountFrames.accounts(default, chats = own?.let { """"${Fixtures.CHAT}":"$it"""" }.orEmpty())))
            }
            link.on(m.setChatAccount.type) { WsResult.Ok(setChat(it as ChatAccountPayload)) }
            link.on(WsRequestType.ListAgents) { if (listsAgents) WsResult.Ok(agents()) else WsResult.Failed(RequestFailure.Timeout) }
            link.on(WsRequestType.CloseSession) { owner = null; WsResult.Ok(Empty) }
            link.on(WsRequestType.KillAgent) {
                val killed = (it as KillAgentPayload).agentId.value
                if (killed == owner) owner = null
                if (killed == idle) idle = null
                WsResult.Ok(Empty)
            }
            link.on(WsRequestType.LoadSession) { owner = NEW_AGENT; WsResult.Ok(SessionReopenOutcome()) }
            link.respond(WsRequestType.CancelPrompt, Empty)
        }

        private fun agents() = buildList {
            val old = listOfNotNull(Fixtures.CHAT.takeIf { owner == Fixtures.AGENT }, others.ifEmpty { null }).joinToString(",")
            if (old.isNotEmpty()) addAll(Fixtures.agents(agentRow(Fixtures.AGENT, old, AccountProvider.Claude)))
            if (owner == NEW_AGENT) addAll(Fixtures.agents(agentRow(NEW_AGENT, Fixtures.CHAT, AccountProvider.Claude)))
            idle?.let { addAll(Fixtures.agents(agentRow(it, "", AccountProvider.Claude))) }
        }

        fun setChat(asked: ChatAccountPayload): AccountChoiceReply {
            val applied = asked.expectedAccountId?.value == (own ?: default)
            if (applied) own = asked.accountId?.value
            return AccountChoiceReply(applied)
        }
    }

    /** The open chat after its account ran out, with the limit its screen shows. */
    private class Stopped(val h: AccountHost, val state: HostState, private val scope: TestScope, private val limits: List<ChatLimit?>) {
        private var seq = 100L

        val limit: ChatLimit get() = checkNotNull(limits.last())

        val moveFrames: List<String> get() = h.frames(MOVE_FRAMES)

        val row: ChatSummary get() = h.chats.chats.value.single { it.id.value == Fixtures.CHAT }

        /** What the app does with a typed message when it sees no agent: it opens the chat, then sends. */
        suspend fun type(text: String): ReopenResult = h.actions.openChat(row).also { opened ->
            val agent = when (opened) {
                is ReopenResult.AlreadyLive -> opened.agentId
                is ReopenResult.Reopened -> opened.agentId
                else -> return@also
            }
            h.actions.submit(SessionId(Fixtures.CHAT), agent, text)
        }

        /** The host ended the idle agent some time after the limit. */
        suspend fun agentEnds() {
            state.owner = null
            h.agents.refresh()
        }

        suspend fun event(type: String, fields: String) {
            seq++
            h.link.stream(Fixtures.CHAT).event(
                Fixtures.at("""{"sid":"${Fixtures.CHAT}","seq":$seq,"type":"$type","payload":{"agentId":"${state.owner}","sessionId":"${Fixtures.CHAT}",$fields}}"""),
            )
            scope.runCurrent()
        }

        suspend fun userPrompt(turn: String) = event("user_prompt", """"turnId":"$turn","content":[{"type":"text","text":"record fixtures"}]""")

        suspend fun busy(on: Boolean) {
            h.link.watchFlow(WsWatchName.ChatActivity)
                .emit(WatchUpdate.ChatActivityChanged(ChatActivityDelta(SessionId(Fixtures.CHAT), busy = on, needsYou = false, unread = false)))
            scope.runCurrent()
        }

        /** Another device put the chat on [account], and its new agent has the notice. */
        suspend fun movedByAnother(account: AccountId) {
            state.own = account.value
            state.owner = NEW_AGENT
            userPrompt("notice-of-the-other-device")
        }

        /** The turn that hung at the limit ends, as the host reports it after a cancel. */
        suspend fun turnCancelled() {
            event("prompt_complete", """"stopReason":"cancelled","turnId":"${Fixtures.TURN}"""")
            busy(false)
        }
    }

    private suspend fun TestScope.open(
        others: String = "",
        computer: CoroutineScope = backgroundScope,
        configure: FakeHostLink.(HostState) -> Unit = {},
    ): Stopped {
        lateinit var state: HostState
        val h = accountHost(scope = computer) {
            state = HostState(this, others)
            configure(state)
        }
        h.transcripts.open(chat)
        val seen = mutableListOf<ChatLimit?>()
        backgroundScope.launch { h.limits.of(chat).collect { seen += it } }
        runCurrent()
        return Stopped(h, state, this, seen)
    }

    /** The turn failed at the limit and is over. */
    private suspend fun TestScope.stopped(
        others: String = "",
        computer: CoroutineScope = backgroundScope,
        configure: FakeHostLink.(HostState) -> Unit = {},
    ): Stopped = open(others, computer, configure).apply {
        userPrompt(Fixtures.TURN)
        event("prompt_complete", limitError(Fixtures.TURN))
    }

    /** The limit holds the turn this phone started open. */
    private suspend fun TestScope.hanging(others: String = ""): Stopped = open(others).apply {
        val answer = h.link.promptReply
        h.link.promptReply = { if (it.turnId?.value == Fixtures.TURN) awaitCancellation() else answer(it) }
        h.actions.submit(chat, oldAgent, "record fixtures", turnId = TurnId(Fixtures.TURN))
        busy(true)
        userPrompt(Fixtures.TURN)
        event("usage_update", """"used":20000,"size":200000,"limitReached":{"status":"rejected","resetsAt":1798396800,"kind":"five_hour","percent":100.0,"overageInUse":false}""")
    }

    private val SendPromptPayload.start: String get() = text.orEmpty().substringBefore(" from")

    @Test
    fun `the chat gets the account a new agent and the notice in order`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()

        val result = s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)

        assertEquals("Work", assertIs<MoveResult.Moved>(result).account.name)
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
        assertEquals(
            ChatAccountPayload(ProjectId("fixture-proj-a"), chat, AccountFrames.WORK, AccountFrames.DEFAULT),
            s.h.link.callsOf(setChat).single().payload,
        )
        assertEquals(KillAgentPayload(oldAgent), s.h.link.callsOf(WsRequestType.KillAgent).single().payload)
        assertEquals(chat, (s.h.link.callsOf(WsRequestType.SpawnAgent).single().payload as SpawnAgentPayload).sessionId)
        val notice = s.h.link.sentPrompts.single()
        assertEquals(newAgent, notice.agentId)
        assertEquals(
            "You moved this chat from Claude account Personal to Work because Personal reached its 5-hour limit. " +
                "Continue the task you were working on. Subagents and background commands that were running before the switch " +
                "were stopped; restart the ones that are still needed.",
            notice.text,
        )
        assertEquals(emptyMap(), s.h.moves.moving.value)
        assertNull(s.h.agents.agentForConfig(claude.configId), "no new chat joins the chat's own account")
    }

    /** The computer has the chat in plan mode; the agent on the new account starts in its own. */
    private fun FakeHostLink.startsOutsidePlanMode(state: HostState) {
        fun modes(current: String) = SessionModeState(current, listOf(SessionMode("default", "Default"), SessionMode("plan", "Plan")))
        respond(
            WsRequestType.GetSessionPayloadTail,
            MaterializedSessionPayload(SessionPayloadMetadata(chat, messageCount = 0, lastSeq = 1), messages = emptyList(), modes = modes("plan")),
        )
        on(WsRequestType.LoadSession) {
            state.owner = NEW_AGENT
            WsResult.Ok(SessionReopenOutcome(modes = modes("default")))
        }
        respond(WsRequestType.SetMode, Empty)
    }

    @Test
    fun `the new agent gets the mode the chat had before the notice`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { startsOutsidePlanMode(it) }

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        assertEquals(listOf("load_session", "set_mode", "send_prompt"), s.h.frames(setOf("load_session", "set_mode", "send_prompt")))
        assertEquals(SetModePayload(newAgent, chat, "plan"), s.h.link.callsOf(WsRequestType.SetMode).single().payload)
    }

    @Test
    fun `a refused mode holds the notice until the next call`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { startsOutsidePlanMode(it) }
        s.h.link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")

        val failed = assertIs<MoveResult.Failed>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        assertTrue(failed.message.orEmpty().endsWith("Plan mode is off."), failed.message)
        assertTrue(s.h.link.sentPrompts.isEmpty())

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(newAgent, s.h.link.sentPrompts.single().agentId)
        assertEquals(1, s.h.link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a mode picked while a second call finds the agent there is set before the notice`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { startsOutsidePlanMode(it) }
        s.h.link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")
        assertIs<MoveResult.Failed>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        s.h.link.respond(WsRequestType.SetMode, Empty)
        val reads = s.h.link.hold(claude.methods.listAccounts.type)

        val moved = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val picked = async { s.h.actions.pick(chat, ControlPick.Mode("plan")) }
        reads.complete(Unit)

        assertIs<MoveResult.Moved>(moved.await())
        assertEquals(ControlResult.Ok, picked.await())
        assertEquals(listOf("set_mode", "set_mode", "send_prompt"), s.h.frames(setOf("set_mode", "send_prompt")))
    }

    @Test
    fun `an agent other chats run on stays`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped(others = "sess-other")

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        assertEquals(listOf("set_chat_claude_account", "close_session", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
    }

    @Test
    fun `an agent another chat joined during the move stays`() = runTest(UnconfinedTestDispatcher()) {
        val s = hanging()
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals(listOf("send_prompt", "set_chat_claude_account", "cancel_prompt"), s.moveFrames)
        s.state.others = "sess-started-on-the-desktop"
        s.turnCancelled()

        assertIs<MoveResult.Moved>(move.await())

        assertEquals(emptyList(), s.h.link.callsOf(WsRequestType.KillAgent).map { it.payload })
        assertEquals(listOf<Any?>(AgentSessionPayload(oldAgent, chat)), s.h.link.callsOf(WsRequestType.CloseSession).map { it.payload })
    }

    /** The host lists a chat on its agent only after it was made, so nothing but this phone knows of it. */
    @Test
    fun `an agent this phone makes a new chat on stays`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val created = CompletableDeferred<Unit>()
        val making = async { s.h.actions.joining(oldAgent) { created.await() } }

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        assertEquals(listOf("set_chat_claude_account", "close_session", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
        created.complete(Unit)
        making.await()
    }

    @Test
    fun `the account a chat runs on is known after a move and not before`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        assertNull(s.h.agents.accountOn(chat).first())

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        s.h.agents.refresh()
        assertEquals(AccountFrames.WORK, s.h.agents.accountOn(chat).first())
        s.agentEnds()
        assertNull(s.h.agents.accountOn(chat).first(), "the next agent may start on another one")
    }

    @Test
    fun `an agent whose chats cannot be read stays until they can`() = runTest(UnconfinedTestDispatcher()) {
        val s = hanging()
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        s.state.listsAgents = false
        s.turnCancelled()

        assertIs<MoveResult.Failed>(move.await())
        assertEquals(emptyList(), s.h.link.callsOf(WsRequestType.KillAgent).map { it.payload })

        s.state.listsAgents = true
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf<Any?>(KillAgentPayload(oldAgent)), s.h.link.callsOf(WsRequestType.KillAgent).map { it.payload })
    }

    @Test
    fun `an agent that could not be ended keeps the chat until the next call ends it`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        var kills = 0
        s.h.link.on(WsRequestType.KillAgent) {
            kills++
            if (kills == 1) {
                WsResult.Failed(RequestFailure.Timeout)
            } else {
                s.state.owner = null
                WsResult.Ok(Empty)
            }
        }

        assertEquals(MoveResult.Failed("The agent did not let go of the chat."), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account", "kill_agent"), s.moveFrames)

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames.drop(2))
    }

    @Test
    fun `a second tap joins the first and a later one finds the chat moved`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val limit = s.limit
        val gate = s.h.link.hold(setChat)
        val taps = List(2) { async { s.h.moves.goOn(chat, limit, AccountFrames.WORK) } }
        assertEquals(mapOf(chat to AccountFrames.WORK), s.h.moves.moving.value)
        gate.complete(Unit)

        assertTrue(taps.awaitAll().all { it is MoveResult.Moved })
        assertEquals("Work", assertIs<MoveResult.MovedElsewhere>(s.h.moves.goOn(chat, limit, AccountFrames.WORK)).account?.name)
        assertEquals(1, s.h.link.sentPrompts.size)
        assertEquals(1, s.h.link.callsOf(setChat).size)
    }

    @Test
    fun `an answer lost on the way is not mistaken for another device`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.on(setChat) {
            s.state.setChat(it as ChatAccountPayload)
            WsResult.Failed(RequestFailure.Closed)
        }
        assertIs<MoveResult.Failed>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account"), s.moveFrames)

        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
    }

    @Test
    fun `after a refused reopen the limit still names the account that ran out and goes on with the same one`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        assertEquals(listOf("Spare", "Work"), s.limit.alternatives.map { it.name })
        s.h.link.refuse(WsRequestType.SpawnAgent, "acp_error", "no free slot")
        assertEquals(MoveResult.Failed("no free slot"), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        runCurrent()

        assertEquals("Personal", s.limit.account?.name)
        assertEquals(listOf("Work", "Spare"), s.limit.alternatives.map { it.name })

        s.h.link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT)))
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(1, s.h.link.callsOf(setChat).size)
        assertEquals(
            "You moved this chat from Claude account Personal to Work because Personal reached its 5-hour limit.",
            s.h.link.sentPrompts.single().text?.substringBefore(" Continue"),
        )
    }

    @Test
    fun `after a refused reopen a third account can take the chat`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.refuse(WsRequestType.SpawnAgent, "acp_error", "no free slot")
        s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)
        runCurrent()
        s.h.link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT)))

        assertEquals("Spare", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.SPARE)).account.name)

        assertEquals(
            ChatAccountPayload(ProjectId("fixture-proj-a"), chat, AccountFrames.SPARE, expectedAccountId = AccountFrames.WORK),
            s.h.link.callsOf(setChat).last().payload,
        )
        assertEquals("You moved this chat from Claude account Personal to Spare", s.h.link.sentPrompts.single().text?.substringBefore(" because"))
    }

    @Test
    fun `a message typed after a half done move leaves the way to the new account open`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.on(setChat) {
            s.state.listsAgents = false
            WsResult.Ok(s.state.setChat(it as ChatAccountPayload))
        }
        assertIs<MoveResult.Failed>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        s.state.listsAgents = true

        s.h.actions.submit(chat, oldAgent, "continue", turnId = TurnId("turn-typed"))
        s.userPrompt("turn-typed")
        s.event("prompt_complete", limitError("turn-typed"))
        assertEquals("Personal", s.limit.account?.name)
        assertEquals(listOf("Work", "Spare"), s.limit.alternatives.map { it.name })

        assertEquals("Work", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)).account.name)
        assertEquals(listOf("set_chat_claude_account", "send_prompt", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
        assertEquals(newAgent to "You moved this chat", s.h.link.sentPrompts.last().let { it.agentId to it.start })
    }

    @Test
    fun `a move that ended with the app is finished`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { it.own = AccountFrames.WORK.value }
        assertEquals("Personal", s.limit.account?.name)

        assertEquals("Work", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)).account.name)

        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
        assertEquals("You moved this chat from Claude account Personal to Work", s.h.link.sentPrompts.single().text?.substringBefore(" because"))
    }

    @Test
    fun `a move that ended with the app can go to a third account`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { it.own = AccountFrames.WORK.value }

        assertEquals("Spare", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.SPARE)).account.name)

        assertEquals(
            ChatAccountPayload(ProjectId("fixture-proj-a"), chat, AccountFrames.SPARE, expectedAccountId = AccountFrames.WORK),
            s.h.link.callsOf(setChat).single().payload,
        )
        assertEquals(KillAgentPayload(oldAgent), s.h.link.callsOf(WsRequestType.KillAgent).single().payload)
    }

    @Test
    fun `a message typed while the new agent starts goes to that agent behind the notice`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val started = s.h.link.hold(WsRequestType.SpawnAgent)
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent"), s.moveFrames)

        val typed = async { s.type("continue") }
        started.complete(Unit)

        assertIs<MoveResult.Moved>(move.await())
        assertEquals(ReopenResult.AlreadyLive(newAgent), typed.await())
        runCurrent()
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt", "send_prompt"), s.moveFrames)
        assertEquals(listOf(newAgent to "You moved this chat", newAgent to "continue"), s.h.link.sentPrompts.map { it.agentId to it.start })
    }

    @Test
    fun `a message typed while the computer stores the account gets the agent of the move`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.agentEnds()
        val stored = s.h.link.hold(setChat)
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val typed = async { s.type("continue") }
        assertEquals(listOf("set_chat_claude_account"), s.moveFrames)
        stored.complete(Unit)

        assertIs<MoveResult.Moved>(move.await())
        assertEquals(ReopenResult.AlreadyLive(newAgent), typed.await())
        runCurrent()
        assertEquals(listOf("set_chat_claude_account", "spawn_agent", "load_session", "send_prompt", "send_prompt"), s.moveFrames)
        assertEquals(listOf(newAgent to "You moved this chat", newAgent to "continue"), s.h.link.sentPrompts.map { it.agentId to it.start })
    }

    @Test
    fun `a message typed during a move that fails starts an agent and the move can go on`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.agentEnds()
        val limit = s.limit
        var starts = 0
        s.h.link.on(WsRequestType.SpawnAgent) {
            starts++
            if (starts == 1) {
                WsResult.Err(WsError(WsErrorCode("acp_error"), "no free slot"))
            } else {
                WsResult.Ok(Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT)))
            }
        }
        val stored = s.h.link.hold(setChat)
        val move = async { s.h.moves.goOn(chat, limit, AccountFrames.WORK) }
        val typed = async { s.type("continue") }
        stored.complete(Unit)

        assertEquals(MoveResult.Failed("no free slot"), move.await())
        assertEquals(ReopenResult.Reopened(newAgent, ReopenMethod.Load), typed.await())
        runCurrent()
        assertEquals(listOf("set_chat_claude_account", "spawn_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
        assertEquals(listOf(newAgent to "continue"), s.h.link.sentPrompts.map { it.agentId to it.start })

        assertEquals("Work", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, limit, AccountFrames.WORK)).account.name)
        assertEquals(listOf("send_prompt"), s.moveFrames.drop(5))
        assertEquals(newAgent to "You moved this chat", s.h.link.sentPrompts.last().let { it.agentId to it.start })
    }

    @Test
    fun `an agent that starts for a typed message is not taken for one on the new account`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.agentEnds()
        val started = s.h.link.hold(WsRequestType.SpawnAgent)
        val typed = async { s.type("continue") }
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals(listOf("spawn_agent"), s.moveFrames)
        started.complete(Unit)

        assertIs<ReopenResult.Reopened>(typed.await())
        assertIs<MoveResult.Moved>(move.await())
        runCurrent()
        assertEquals(
            listOf("spawn_agent", "load_session", "set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt", "send_prompt"),
            s.moveFrames,
        )
        assertEquals(listOf("You moved this chat", "continue"), s.h.link.sentPrompts.map { it.start })
    }

    /** The connectors of the chat's computer; the chat itself runs without any. */
    private fun TestScope.connectorsOf(h: AccountHost) =
        ChatConnectors(h.link, ConnectorsRepository(h.link, backgroundScope), h.agents, PickerRepository(h.link, backgroundScope), h.actions, backgroundScope)

    @Test
    fun `a restart for connectors during a move takes the agent of the move`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val connectors = connectorsOf(s.h)
        runCurrent()
        val stored = s.h.link.hold(setChat)
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val restart = async { connectors.restart(s.row, SwitchGateInputs()) }
        assertEquals(listOf("set_chat_claude_account"), s.moveFrames)
        stored.complete(Unit)

        assertIs<MoveResult.Moved>(move.await())
        assertEquals(newAgent, assertIs<RestartResult.Restarted>(restart.await()).agentId)
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
    }

    @Test
    fun `a restart for connectors does not cut off the notice of a move`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val connectors = connectorsOf(s.h)
        runCurrent()
        s.h.link.promptReply = { awaitCancellation() }
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val restart = async { connectors.restart(s.row, SwitchGateInputs()) }
        s.userPrompt(checkNotNull(s.h.link.sentPrompts.single().turnId).value)

        assertIs<MoveResult.Moved>(move.await())
        assertEquals(RestartResult.Blocked(RestartBlock.Busy), restart.await())
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
    }

    @Test
    fun `a move during a restart for connectors comes after it`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val connectors = connectorsOf(s.h)
        runCurrent()
        val ended = s.h.link.hold(WsRequestType.KillAgent)
        val restart = async { connectors.restart(s.row, SwitchGateInputs()) }
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals(listOf("kill_agent"), s.moveFrames)
        ended.complete(Unit)

        assertIs<RestartResult.Restarted>(restart.await())
        assertIs<MoveResult.Moved>(move.await())
        assertEquals(
            listOf("kill_agent", "spawn_agent", "load_session", "set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"),
            s.moveFrames,
        )
    }

    @Test
    fun `a move that ends with its computer answers everybody who waits`() = runTest(UnconfinedTestDispatcher()) {
        val computer = CoroutineScope(coroutineContext + Job())
        val s = stopped(computer = computer)
        s.agentEnds()
        s.h.link.hold(setChat)
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val typed = async { s.type("continue") }

        computer.cancel()

        assertEquals(MoveResult.Failed("The computer did not answer in time."), move.await())
        assertEquals(ReopenResult.Failed(null, "The computer did not answer."), typed.await())
    }

    @Test
    fun `leaving the chat does not make a half done move somebody else's`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { it.own = AccountFrames.WORK.value }
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals(emptyList(), s.moveFrames)

        s.h.transcripts.close(chat)

        assertEquals("Work", assertIs<MoveResult.Moved>(move.await()).account.name)
        assertEquals(listOf("set_chat_claude_account", "kill_agent", "spawn_agent", "load_session", "send_prompt"), s.moveFrames)
    }

    @Test
    fun `an agent that did not get the chat back is ended`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.on(WsRequestType.LoadSession) {
            s.state.idle = NEW_AGENT
            WsResult.Err(WsError(WsErrorCode("acp_error"), "no such session"))
        }

        assertEquals(MoveResult.Failed("no such session"), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        assertEquals(listOf<Any?>(KillAgentPayload(oldAgent), KillAgentPayload(newAgent)), s.h.link.callsOf(WsRequestType.KillAgent).map { it.payload })
    }

    @Test
    fun `a chat still on the old default goes on with the new one`() = runTest(UnconfinedTestDispatcher()) {
        val s = open()
        s.state.default = AccountFrames.WORK.value
        s.userPrompt(Fixtures.TURN)
        s.event("prompt_complete", limitError(Fixtures.TURN))
        assertEquals("Personal", s.limit.account?.name)

        assertEquals("Work", assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)).account.name)

        assertEquals(
            ChatAccountPayload(ProjectId("fixture-proj-a"), chat, AccountFrames.WORK, expectedAccountId = AccountFrames.WORK),
            s.h.link.callsOf(setChat).single().payload,
        )
        assertEquals("You moved this chat from Claude account Personal to Work", s.h.link.sentPrompts.single().text?.substringBefore(" because"))
    }

    @Test
    fun `a promised continue is cancelled only after the account took the chat`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped { answer(claude.methods.setResume, "{}") }
        s.event("claude_limit_action", """"projectId":"fixture-proj-a","action":"resume_scheduled","at":1798396800000""")
        s.h.link.refuse(setChat, "claude_account_signed_out", "Work is not signed in.")
        assertIs<MoveResult.SignedOut>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account"), s.moveFrames)

        s.h.link.on(setChat) { WsResult.Ok(s.state.setChat(it as ChatAccountPayload)) }
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf("set_chat_claude_account", "set_claude_resume"), s.moveFrames.drop(1).take(2))
        assertEquals(ScheduleResumePayload(chat), s.h.link.callsOf(claude.methods.setResume.type).single().payload)
    }

    @Test
    fun `a request that never went out does not claim another device's move`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.failWith(setChat, RequestFailure.NotConnected)
        assertFalse(assertIs<MoveResult.Failed>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK)).started)
        val limit = s.limit
        s.movedByAnother(AccountFrames.WORK)

        assertEquals("Work", assertIs<MoveResult.MovedElsewhere>(s.h.moves.goOn(chat, limit, AccountFrames.WORK)).account?.name)
        assertEquals(listOf("set_chat_claude_account"), s.moveFrames)
    }

    @Test
    fun `a chat another phone is moving is not moved a second time`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.state.own = AccountFrames.WORK.value
        s.h.accounts.load(claude, fresh = true)
        runCurrent()

        assertEquals("Personal", s.limit.account?.name)
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.SPARE) }
        s.state.owner = NEW_AGENT
        assertEquals("Work", assertIs<MoveResult.MovedElsewhere>(move.await()).account?.name)
        assertEquals(emptyList(), s.moveFrames)
    }

    @Test
    fun `somebody else moved the chat first`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        val limit = s.limit
        s.movedByAnother(AccountFrames.SPARE)

        assertEquals("Spare", assertIs<MoveResult.MovedElsewhere>(s.h.moves.goOn(chat, limit, AccountFrames.WORK)).account?.name)
        assertEquals(emptyList(), s.moveFrames)
    }

    @Test
    fun `a view-only phone and a signed out account stop before the agent does`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.refuse(setChat, "forbidden", "`set_chat_claude_account` requires write capability; this connection is view-only")
        assertEquals(MoveResult.ViewOnly, s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        s.h.link.refuse(setChat, "claude_account_signed_out", "Work is not signed in.")
        val reads = s.h.link.callsOf(claude.methods.listAccounts.type).size
        assertEquals(MoveResult.SignedOut("Work is not signed in."), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(2, s.h.link.callsOf(claude.methods.listAccounts.type).size - reads, "the list was wrong, so it is read again")

        assertEquals(listOf("set_chat_claude_account", "set_chat_claude_account"), s.moveFrames)
    }

    @Test
    fun `waiting messages follow the notice to the new agent`() = runTest(UnconfinedTestDispatcher()) {
        val s = hanging()
        assertIs<SubmitResult.Queued>(s.h.actions.submit(chat, oldAgent, "also run the tests"))
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        assertEquals("cancel_prompt", s.moveFrames.last())
        s.event("prompt_complete", """"stopReason":"cancelled","turnId":"${Fixtures.TURN}"""")
        assertIs<SubmitResult.Queued>(s.h.actions.submit(chat, oldAgent, "and tell me"))
        s.busy(false)

        assertIs<MoveResult.Moved>(move.await())
        runCurrent()

        assertEquals(
            listOf(
                oldAgent to "record fixtures",
                newAgent to "You moved this chat",
                newAgent to "also run the tests",
                newAgent to "and tell me",
            ),
            s.h.link.sentPrompts.map { it.agentId to it.start },
        )
    }

    @Test
    fun `waiting messages stay while a move is half done and go out behind the notice`() = runTest(UnconfinedTestDispatcher()) {
        val s = hanging()
        s.h.actions.submit(chat, oldAgent, "also run the tests")
        s.h.link.refuse(WsRequestType.SpawnAgent, "acp_error", "no free slot")
        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        s.turnCancelled()
        assertEquals(MoveResult.Failed("no free slot"), move.await())

        assertEquals(listOf("also run the tests"), s.h.actions.prompt(chat).value.queued.map { it.text })
        assertEquals(listOf("record fixtures"), s.h.link.sentPrompts.map { it.text })

        s.h.link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT)))
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        runCurrent()
        assertEquals(
            listOf(newAgent to "You moved this chat", newAgent to "also run the tests"),
            s.h.link.sentPrompts.drop(1).map { it.agentId to it.start },
        )
    }

    @Test
    fun `a move the account refuses leaves the queue to the agent it had`() = runTest(UnconfinedTestDispatcher()) {
        val s = hanging()
        s.h.actions.submit(chat, oldAgent, "also run the tests")
        s.h.link.refuse(setChat, "claude_account_signed_out", "Work is not signed in.")
        assertIs<MoveResult.SignedOut>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))

        s.turnCancelled()

        assertEquals(oldAgent to "also run the tests", s.h.link.sentPrompts.last().let { it.agentId to it.text })
    }

    @Test
    fun `a notice the host refuses is not a move and goes out again with the same turn`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.promptReply = { WsResult.Err(WsError(WsErrorCode("rate_limited"), "a turn is already running")) }

        assertEquals(MoveResult.Failed("a turn is already running"), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        runCurrent()
        assertEquals(emptyList(), s.h.actions.prompt(chat).value.queued)
        assertEquals("Personal", s.limit.account?.name)

        s.h.link.promptReply = { WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn)) }
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(2, s.h.link.sentPrompts.size)
        assertEquals(1, s.h.link.sentPrompts.map { it.turnId }.toSet().size)
        assertEquals(1, s.h.link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `a notice nobody answers in a chat that stays busy is not a move and is not queued`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.busy(true)
        s.h.link.promptReply = { awaitCancellation() }

        assertEquals(MoveResult.Failed("The computer did not answer in time."), s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(emptyList(), s.h.actions.prompt(chat).value.queued)

        s.h.link.promptReply = { WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn)) }
        assertIs<MoveResult.Moved>(s.h.moves.goOn(chat, s.limit, AccountFrames.WORK))
        assertEquals(listOf(newAgent, newAgent), s.h.link.sentPrompts.map { it.agentId })
        assertEquals(1, s.h.link.sentPrompts.map { it.turnId }.toSet().size)
    }

    @Test
    fun `the move is through when the host took the notice`() = runTest(UnconfinedTestDispatcher()) {
        val s = stopped()
        s.h.link.promptReply = { awaitCancellation() }

        val move = async { s.h.moves.goOn(chat, s.limit, AccountFrames.WORK) }
        val notice = s.h.link.sentPrompts.single()
        assertFalse(move.isCompleted, "the host has not said that it has the notice")
        s.userPrompt(checkNotNull(notice.turnId).value)

        assertEquals("Work", assertIs<MoveResult.Moved>(move.await()).account.name)
    }

    private companion object {
        fun limitError(turn: String) = """"stopReason":"error","turnId":"$turn","error":{"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"}"""

        val MOVE_FRAMES = setOf(
            "set_chat_claude_account", "set_claude_resume", "cancel_prompt", "close_session", "kill_agent",
            "spawn_agent", "load_session", "resume_session", "send_prompt",
        )
    }
}
