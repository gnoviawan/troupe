package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AgentBackgroundCommands
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.launch

/** One live agent process (`list_agents` / the `agents` watch: `WsAgentSummary`). */
data class LiveAgent(
    val id: AgentId,
    val name: String,
    /** The stored agent config it was spawned from. */
    val configId: String? = null,
    val namespace: String? = null,
    val capabilities: AgentCapabilities,
    /** The chats it owns: reuse it instead of spawning (protocol.md §3.2). */
    val ownsSession: List<SessionId> = emptyList(),
    /** Owned chats it works in outside a prompt turn. */
    val workingSessions: List<SessionId> = emptyList(),
    /** The commands it left running, by chat, as of the `list_agents` reply. */
    val backgroundCommands: AgentBackgroundCommands? = null,
) {
    fun owns(chat: SessionId): Boolean = ownsSession.contains(chat)

    /** [chat]'s background commands from the `list_agents` snapshot. */
    fun backgroundIn(chat: SessionId): HeldBackgroundCommands? =
        backgroundCommands?.let { HeldBackgroundCommands(id, it.revision, it.sessions[chat.value].orEmpty()) }
}

/** How a chat with no live agent is reopened (`acp-resume-policy.ts:24-30`). */
enum class ReopenMethod { Resume, Load, Local }

/** The reopen decision, gated on the agent's advertised capabilities. */
fun reopenMethod(capabilities: AgentCapabilities?): ReopenMethod = when {
    capabilities == null -> ReopenMethod.Local
    capabilities.sessionCapabilities?.resume != null -> ReopenMethod.Resume
    capabilities.loadSession == true -> ReopenMethod.Load
    else -> ReopenMethod.Local
}

/**
 * The live agents, from the `agents` watch. A delta names one agent fact; for v1 every delta
 * means "refresh `list_agents`" (protocol.md §3.2), which also keeps `ownsSession` honest.
 */
class AgentsRepository(
    private val link: HostLink,
    private val scope: CoroutineScope,
) {
    private val _agents = MutableStateFlow<List<LiveAgent>>(emptyList())
    val agents: StateFlow<List<LiveAgent>> = _agents.asStateFlow()

    /** The agent this phone last started or opened each chat on. */
    private val openedOn = mutableMapOf<SessionId, AgentId>()

    init {
        scope.launch {
            link.watch(WsWatchName.Agents)
                .catch { failure -> DataLog.warn("agents watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.AgentsState -> _agents.value = update.agents.map(::toLiveAgent)
                        is WatchUpdate.AgentsChanged -> refresh()
                        is WatchUpdate.Malformed -> DataLog.warn("agents frame did not decode: ${update.reason}")
                        else -> Unit
                    }
                }
        }
        scope.launch { refresh() }
    }

    suspend fun refresh() {
        val reply = link.request(WsMethods.ListAgents, Empty)
        val list = reply.okOrNull()
        if (list != null) {
            _agents.value = list.map(::toLiveAgent)
        } else {
            DataLog.warn("list_agents failed: ${reply.failureLabel()}")
        }
    }

    /**
     * The live agent that owns [chat], if any. An agent that cannot close a chat keeps a copy when
     * the chat moves to another one, and the host then lists both: the one it was opened on goes first.
     */
    fun agentFor(chat: SessionId): LiveAgent? {
        val owners = _agents.value.filter { it.owns(chat) }
        return owners.firstOrNull { it.id == openedOn[chat] } ?: owners.firstOrNull()
    }

    /**
     * [chat] was started or opened again on [agent]. The `agents` watch tells of a new agent, before
     * it has the chat, and says nothing once it does, so the list is read again.
     */
    fun opened(chat: SessionId, agent: AgentId) {
        openedOn[chat] = agent
        scope.launch { refresh() }
    }

    /** The live agent started from a stored config, if any: reuse it instead of spawning. */
    fun agentForConfig(configId: String): LiveAgent? =
        _agents.value.firstOrNull { it.configId == configId || it.namespace == CONFIG_NAMESPACE_PREFIX + configId }

    /** The request that reopens [chat] with [agentId], or null when the agent cannot replay history. */
    fun reopenRequest(agent: LiveAgent): WsRequestType? = when (reopenMethod(agent.capabilities)) {
        ReopenMethod.Resume -> WsRequestType.ResumeSession
        ReopenMethod.Load -> WsRequestType.LoadSession
        ReopenMethod.Local -> null
    }

    private fun toLiveAgent(summary: WsAgentSummary): LiveAgent = LiveAgent(
        id = summary.id,
        name = summary.name,
        configId = summary.configId,
        namespace = summary.namespace,
        capabilities = summary.capabilities,
        ownsSession = summary.ownsSession.orEmpty(),
        workingSessions = summary.workingSessions.orEmpty(),
        backgroundCommands = summary.backgroundCommands,
    )
}
