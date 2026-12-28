package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AccountId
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
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.update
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

private fun LiveAgent.runs(config: String): Boolean = configId == config || namespace == CONFIG_NAMESPACE_PREFIX + config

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
 * means "refresh `list_agents`" (protocol.md §3.2). No fact says that an agent got a chat, so
 * `ownsSession` can be behind: [HostDomain] reads the list again when a chat starts to work, and
 * who needs a chat's agent and finds none calls [refresh] first.
 */
class AgentsRepository(
    private val link: HostLink,
    scope: CoroutineScope,
) {
    private val _agents = MutableStateFlow<List<LiveAgent>>(emptyList())
    val agents: StateFlow<List<LiveAgent>> = _agents.asStateFlow()

    /** Agents that may be on another account than a new chat should have ([retire], [keepApart]). */
    private val retired = MutableStateFlow<Set<AgentId>>(emptySet())

    /** By config: which agents, also those still to come, no new chat joins. */
    private val apart = MutableStateFlow<Map<String, (LiveAgent) -> Boolean>>(emptyMap())

    /** By its command: a sign-in agent whose start is not answered, and the agents its config had before. */
    private val signIns = MutableStateFlow<Map<String, SignInStart>>(emptyMap())

    private class SignInStart(val configId: String, val before: Set<AgentId>) {
        fun mayBe(agent: LiveAgent): Boolean = agent.runs(configId) && agent.id !in before
    }

    /** The host does not say which account an agent runs on; this is what an account change on this phone found out. */
    private val accounts = MutableStateFlow<Map<AgentId, AccountId>>(emptyMap())

    /** The agent each chat was last opened on by this phone, or last got a message on from anybody. */
    private val openedOn = mutableMapOf<SessionId, AgentId>()

    init {
        scope.launch {
            link.watch(WsWatchName.Agents)
                .catch { failure -> DataLog.warn("agents watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.AgentsState -> {
                            show(update.agents.map { withItsChats(toLiveAgent(it)) })
                            refresh()
                        }
                        is WatchUpdate.AgentsChanged -> refresh()
                        is WatchUpdate.Malformed -> DataLog.warn("agents frame did not decode: ${update.reason}")
                        else -> Unit
                    }
                }
        }
        scope.launch { refresh() }
    }

    /** Reads the agents again; null when the host did not answer, and [agents] then still shows the last list. */
    suspend fun refresh(): List<LiveAgent>? {
        var reply = link.request(WsMethods.ListAgents, Empty)
        // A phone that wakes up still has its old connection. The next request waits for the new one.
        if (reply is WsResult.Failed && reply.failure == RequestFailure.Closed) reply = link.request(WsMethods.ListAgents, Empty)
        val list = reply.okOrNull()?.map(::toLiveAgent)
        if (list != null) show(list) else DataLog.warn("list_agents failed: ${reply.failureLabel()}")
        return list
    }

    /**
     * The watch's own list never names the chats (`agents_state` in `src-tauri/src/web/watch/sources.rs`).
     * [agent] keeps the ones it had until `list_agents` has said which they are now.
     */
    private fun withItsChats(agent: LiveAgent): LiveAgent {
        val had = _agents.value.firstOrNull { it.id == agent.id }
        if (had == null || agent.ownsSession.isNotEmpty()) return agent
        return agent.copy(ownsSession = had.ownsSession, workingSessions = had.workingSessions, backgroundCommands = had.backgroundCommands)
    }

    private fun show(list: List<LiveAgent>) {
        setApart(list)
        _agents.value = list
    }

    private fun setApart(list: List<LiveAgent>) {
        val ids = apart.value.flatMap { (config, which) -> list.filter { it.runs(config) && which(it) } }.map { it.id }
        if (ids.isNotEmpty()) retired.update { it + ids }
    }

    /**
     * The live agent that owns [chat], if any. An agent that cannot close a chat keeps a copy when
     * the chat moves to another one, and the host then lists both: the one in [openedOn] goes first.
     */
    fun agentFor(chat: SessionId): LiveAgent? = agentFor(chat, _agents.value)

    /** [agentFor] as [list] shows it. */
    internal fun agentFor(chat: SessionId, list: List<LiveAgent>): LiveAgent? {
        val owners = list.filter { it.owns(chat) }
        return owners.firstOrNull { it.id == openedOn[chat] } ?: owners.firstOrNull()
    }

    /** Every agent that lists [chat]. All but [agentFor] have a copy they kept when the chat moved on. */
    internal fun agentsWith(chat: SessionId): List<LiveAgent> = _agents.value.filter { it.owns(chat) }

    /** [chat] was opened again on [agent], or a message of it went there. */
    fun opened(chat: SessionId, agent: AgentId) {
        openedOn[chat] = agent
    }

    /** The account [agent] runs on, when this phone knows it. It never changes while the agent lives. */
    internal fun accountOf(agent: AgentId): AccountId? = accounts.value[agent]

    /** The account the agent of [chat] runs on; null without an agent, or when this phone does not know it. */
    fun accountOn(chat: SessionId): Flow<AccountId?> =
        combine(_agents, accounts) { list, known -> agentFor(chat, list)?.let { known[it.id] } }.distinctUntilChanged()

    /** Notes [accountOf]; what was noted first stays. */
    internal fun noteAccount(agent: AgentId, account: AccountId) = accounts.update { if (agent in it) it else it + (agent to account) }

    /** The live agent started from a stored config, if any: reuse it instead of spawning. */
    fun agentForConfig(configId: String): LiveAgent? = _agents.value.firstOrNull { agent ->
        agent.runs(configId) && agent.id !in retired.value && signIns.value.values.none { it.mayBe(agent) }
    }

    /**
     * [start] starts an agent of [configId] for a sign-in, which ends it again: no new chat joins it. It
     * can be in the list before the start is answered, so until [signInAnswered] none joins any agent
     * that comes up from now on.
     */
    internal fun signInStarts(start: String, configId: String) {
        val before = _agents.value.filter { it.runs(configId) }.map { it.id }.toSet()
        signIns.update { it + (start to SignInStart(configId, before)) }
    }

    /** @param agent null when [start] started none */
    internal fun signInAnswered(start: String, agent: AgentId?) {
        if (agent != null) retired.update { it + agent }
        signIns.update { it - start }
    }

    /** No new chat joins [agent] from now on. */
    internal fun retire(agent: AgentId) = retired.update { it + agent }

    /** Keeps [configId]'s live agents that match [which] for the chats they have: no new chat joins them. */
    fun retire(configId: String, which: (LiveAgent) -> Boolean) {
        val ids = _agents.value.filter { it.runs(configId) && which(it) }.map { it.id }
        if (ids.isNotEmpty()) retired.update { it + ids }
    }

    /** [retire] for every agent of [configId] that matches [which] from now on, until the next call for it. */
    fun keepApart(configId: String, which: (LiveAgent) -> Boolean) {
        apart.update { it + (configId to which) }
        setApart(_agents.value)
    }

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
