package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.domain.AgentsRepository
import dev.usetroupe.android.core.data.domain.ChatActions
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.LiveAgent
import dev.usetroupe.android.core.data.domain.PickerRepository
import dev.usetroupe.android.core.data.domain.PromptRoute
import dev.usetroupe.android.core.data.domain.ReopenMethod
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.domain.awaitOrNull
import dev.usetroupe.android.core.data.domain.errOrNull
import dev.usetroupe.android.core.data.domain.failureLabel
import dev.usetroupe.android.core.data.domain.failureText
import dev.usetroupe.android.core.data.domain.okOrNull
import dev.usetroupe.android.core.data.domain.reopenMethod
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionIdPayload
import dev.usetroupe.android.core.model.WsMethods
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update

/** Which connectors an open chat runs with, compared with what it would start with now. */
enum class ChatConnectorList {
    Current,

    /** The chat still uses the previous connectors: a restart gives it the ones of now. */
    Previous,

    /** The computer cannot say, or no agent holds the chat and its next reopen takes the ones of now. Show nothing. */
    Unknown,
}

/** Why a chat cannot be restarted, with the web app's sentence (`stores/reload-chat.ts`). */
enum class RestartBlock(val reason: String) {
    /** No agent holds it. Opening it again gives it the connectors of now. */
    NotOpen("This chat is not open."),
    Restarting("This chat is reloading."),
    Moving("This chat is moving to another account."),
    Switching("This chat is moving to another agent."),
    BackgroundAgents("Background agents are still running. Wait until they finish, or stop the reply."),
    Busy("Wait until this reply finishes."),
    CannotReopen("This agent cannot reload a chat. Open a new chat to use the new settings."),

    /** The agent is not set up any more, so nothing could open the chat again. */
    AgentMissing("This chat's agent is no longer configured."),
}

/** Whether a chat can be restarted now. */
sealed interface RestartCheck {
    /** With [stopsBackgroundWork] a restart ends agents or commands that still run: ask first. */
    data class Ready(val stopsBackgroundWork: Boolean) : RestartCheck

    data class Blocked(val block: RestartBlock) : RestartCheck
}

/** What came of [ChatConnectors.restart]. */
sealed interface RestartResult {
    /** [notice] says what the agent did not take of what the chat ran on before; then the queue waits for the reader. */
    data class Restarted(val agentId: AgentId, val connectors: LaunchConnectors, val notice: String? = null) : RestartResult

    /** Nothing was touched. */
    data class Blocked(val block: RestartBlock) : RestartResult

    /** Nothing was touched: the chat works in the background, and nobody said yet that this may stop. */
    data object StopsWork : RestartResult

    /** With [closed] the chat was closed and did not open again: opening it is the way on. */
    data class Failed(val code: String?, val message: String?, val closed: Boolean) : RestartResult
}

/** The connectors of chats that already run: which list they have, and a restart to give them the one of now. */
class ChatConnectors(
    private val link: HostLink,
    private val connectors: ConnectorsRepository,
    private val agents: AgentsRepository,
    private val picker: PickerRepository,
    private val actions: ChatActions,
    private val scope: CoroutineScope,
    private val idFactory: () -> String = ::randomUuid,
) {
    private val _restarting = MutableStateFlow<Set<SessionId>>(emptySet())

    /** The chats that restart now. */
    val restarting: StateFlow<Set<SessionId>> = _restarting.asStateFlow()

    /**
     * Compares the ids the host holds for [chatId] (`get_chat_mcp_servers`) with the ones it would
     * get now. The host knows ids only, so a connector whose address changed still reads as current.
     * A computer without that request, like v0.7.0, cannot say; then it is what this phone gave the chat.
     */
    suspend fun listOf(chatId: SessionId): ChatConnectorList {
        val agent = agents.agentFor(chatId) ?: return ChatConnectorList.Unknown
        val now = connectors.forLaunch(agent.capabilities)
        if (now.listUnread) return ChatConnectorList.Unknown
        val held = link.request(WsMethods.GetChatMcpServers, SessionIdPayload(chatId)).okOrNull()?.serverIds
            ?: connectors.givenTo(chatId, agent.id)
            ?: return ChatConnectorList.Unknown
        return if (held.toSet() == now.ids.toSet()) ChatConnectorList.Current else ChatConnectorList.Previous
    }

    /** [listOf], asked again whenever the list or the running agents change or a chat restarted. */
    fun follow(chatId: SessionId): Flow<ChatConnectorList> =
        combine(connectors.state, agents.agents, restarting) { _, _, _ -> }.map { listOf(chatId) }.distinctUntilChanged()

    /** Whether [chat] can restart, from what it is doing ([gate], the same inputs an agent switch reads). */
    fun check(chat: ChatSummary, gate: SwitchGateInputs): RestartCheck {
        val agent = agents.agentFor(chat.id)
        val block = when {
            chat.id in restarting.value -> RestartBlock.Restarting
            gate.moving -> RestartBlock.Moving
            gate.switching -> RestartBlock.Switching
            agent == null -> RestartBlock.NotOpen
            gate.turnRunning || gate.restoring || gate.queued || gate.permission || gate.question ->
                if (gate.backgroundSubagents) RestartBlock.BackgroundAgents else RestartBlock.Busy
            reopenMethod(agent.capabilities) == ReopenMethod.Local -> RestartBlock.CannotReopen
            picker.entryForConfig(chat.agentConfigId)?.config == null -> RestartBlock.AgentMissing
            else -> null
        }
        return block?.let { RestartCheck.Blocked(it) } ?: RestartCheck.Ready(gate.backgroundSubagents || gate.backgroundCommands)
    }

    /**
     * Gives [chat] the connectors of now: ends it on its agent and opens it on a fresh one, with
     * its messages (`reloadAgentChat`). An agent that holds no other chat ends too. It runs in the
     * host's scope, so leaving the screen halfway does not leave the chat closed. While something else
     * decides which agent the chat runs on, like a move to another account, it waits. What is typed
     * until it is over stays in the queue and goes to the agent the chat has then.
     *
     * @param mayStopWork the user knows that work in the background ends with it
     */
    suspend fun restart(chat: ChatSummary, gate: SwitchGateInputs, mayStopWork: Boolean = false): RestartResult =
        scope.async { restartInTurn(chat, gate, mayStopWork) }.awaitOrNull() ?: noAnswer(chat.id)

    private suspend fun restartInTurn(chat: ChatSummary, gate: SwitchGateInputs, mayStopWork: Boolean): RestartResult {
        when (val now = check(chat, gate)) {
            is RestartCheck.Blocked -> return RestartResult.Blocked(now.block)
            is RestartCheck.Ready -> if (now.stopsBackgroundWork && !mayStopWork) return RestartResult.StopsWork
        }
        val asked = agents.agentFor(chat.id) ?: return RestartResult.Blocked(RestartBlock.NotOpen)
        _restarting.update { it + chat.id }
        actions.hold(chat.id)
        try {
            return actions.decideAgent(chat) { start ->
                var result: RestartResult? = null
                try {
                    decided(chat.id, asked.id, mayStopWork, start).also { result = it }
                } finally {
                    // The next one in line may send at once, so the queue has to know by then.
                    if ((result as? RestartResult.Restarted)?.notice == null) actions.release(chat.id) else actions.pause(chat.id)
                }
            } ?: noAnswer(chat.id)
        } finally {
            _restarting.update { it - chat.id }
        }
    }

    /** The restart itself, once nobody else decides which agent [chatId] runs on. */
    private suspend fun decided(chatId: SessionId, asked: AgentId, mayStopWork: Boolean, start: suspend () -> ReopenResult): RestartResult {
        val prompt = actions.prompt(chatId).value
        // Paused with something in it: whoever had the chat before got stuck, and that queue waits for them.
        if (prompt.running || (prompt.route == PromptRoute.Paused && prompt.queued.isNotEmpty())) return RestartResult.Blocked(RestartBlock.Busy)
        // Again: the one before let the queue go.
        actions.hold(chatId)
        // Read right before the agent ends: a new chat can join it at any time, and no watch tells.
        agents.refresh() ?: return noAnswer(chatId)
        val agent = agents.agentFor(chatId) ?: return RestartResult.Blocked(RestartBlock.NotOpen)
        // It came while this waited, and started with the connectors of now.
        if (agent.id != asked) return RestartResult.Restarted(agent.id, connectors.forLaunch(agent.capabilities))
        // The answer can take as long as a lost connection, and anyone can start a turn meanwhile.
        if (actions.busy(chatId) || chatId in agent.workingSessions) return RestartResult.Blocked(RestartBlock.Busy)
        if (!mayStopWork && agent.backgroundIn(chatId)?.commands.orEmpty().any { it.state == BackgroundCommandState.Running }) return RestartResult.StopsWork
        return restartNow(agent, chatId, start)
    }

    private suspend fun restartNow(agent: LiveAgent, chatId: SessionId, start: suspend () -> ReopenResult): RestartResult {
        end(agent, chatId)?.let { return it }
        agents.refresh()
        return when (val opened = start()) {
            is ReopenResult.Reopened -> RestartResult.Restarted(opened.agentId, opened.connectors)
            is ReopenResult.AlreadyLive, is ReopenResult.ReadOnly -> RestartResult.Failed(null, RestartBlock.CannotReopen.reason, closed = true)
            is ReopenResult.Failed -> opened.reopened?.let { RestartResult.Restarted(it.agentId, it.connectors, notice = opened.message) }
                ?: RestartResult.Failed(opened.code, opened.message, closed = true)
        }
    }

    /** The computer went away: whether the chat is closed is what its last agent list said. */
    private fun noAnswer(chatId: SessionId) =
        RestartResult.Failed(null, "The computer did not answer.", closed = agents.agentFor(chatId) == null)

    /** Null once the old agent let go of the chat. A close it refuses is not in the way: the new agent takes the chat over. */
    private suspend fun end(agent: LiveAgent, chatId: SessionId): RestartResult.Failed? {
        val alone = agent.ownsSession.all { it == chatId }
        // First, so that no new chat of this phone joins an agent that is about to end.
        if (alone) agents.retire(agent.id)
        if (!alone || actions.isJoined(agent.id)) {
            val closed = link.command(WsMethods.CloseSession, AgentSessionPayload(agent.id, chatId), CommandId(idFactory()))
            if (closed.okOrNull() == null) DataLog.warn("close_session before a restart failed: ${closed.failureLabel()}")
            return null
        }
        val killed = link.command(WsMethods.KillAgent, KillAgentPayload(agent.id), CommandId(idFactory()))
        if (killed.okOrNull() != null) return null
        DataLog.warn("kill_agent before a restart failed: ${killed.failureLabel()}")
        if (killed.errOrNull() == null) {
            // Only the answer may be missing: the agent list says whether the agent ended.
            agents.refresh()
            if (agents.agentFor(chatId) == null) return null
        }
        return RestartResult.Failed(killed.errOrNull()?.code?.value, killed.failureText(), closed = false)
    }
}
