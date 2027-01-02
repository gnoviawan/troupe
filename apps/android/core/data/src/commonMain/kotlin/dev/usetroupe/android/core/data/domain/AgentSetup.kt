package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.data.session.SignInAgent
import dev.usetroupe.android.core.data.session.SignInAgents
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSetupMethods
import dev.usetroupe.android.core.model.AgentSignInNotice
import dev.usetroupe.android.core.model.AuthenticateAgentPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.DeliverRedirectPayload
import dev.usetroupe.android.core.model.ElicitationAction
import dev.usetroupe.android.core.model.InstallAgentPayload
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.RespondElicitationPayload
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** What a change to the computer's setup came to. */
sealed interface SetupResult<out T> {
    data class Done<T>(val value: T) : SetupResult<T>

    /** This phone may look and not change (`forbidden`). */
    data object ViewOnly : SetupResult<Nothing>

    /** This phone may change things, and this one needs the right to approve too. */
    data object MayNotApprove : SetupResult<Nothing>

    /** The computer's Troupe is older than the request, or runs without the feature. */
    data object Unsupported : SetupResult<Nothing>

    /** @param message the computer's words; null when it did not answer */
    data class Failed(val code: String?, val message: String?) : SetupResult<Nothing> {
        // An agent's own words can name the account.
        override fun toString(): String = "Failed(code=$code)"
    }
}

/**
 * Installs an agent and signs one in. A sign-in is [start], then [signIn] while [notices] says what
 * the person has to do, then [stop]: the agent keeps the login in its own files, so nothing of it
 * passes through this phone but the address given to [sendBack].
 *
 * No chat joins an agent that was started here. One whose sign-in did not come to [stop], or whose start
 * or end was never answered, stays in [kept] until [endLeftovers] ended it.
 */
class AgentSetup(
    private val link: HostLink,
    private val hostId: String,
    private val picker: PickerRepository,
    private val accounts: AccountsRepository,
    private val agents: AgentsRepository,
    private val kept: SignInAgents,
    private val scope: CoroutineScope,
    private val clock: () -> Long = ::epochMillis,
    private val idFactory: () -> String = ::randomUuid,
) {
    /** The starts of the sign-ins that go on now; [stop] ends their agents. */
    private val going = mutableSetOf<String>()

    private val cleaning = Mutex()

    init {
        for (left in kept.of(hostId)) {
            if (left.agentId == null) agents.signInStarts(left.start, left.configId) else agents.signInAnswered(left.start, AgentId(left.agentId))
        }
        endLeftovers()
    }

    /** @param agentId the catalog's id. Takes minutes; the agents then say it is ready */
    suspend fun install(agentId: String): SetupResult<Unit> {
        val reply = link.command(AgentSetupMethods.Install, InstallAgentPayload(agentId), CommandId(idFactory()))
        // Also after a lost answer: the install may have finished.
        if (reply.errOrNull() == null) picker.refresh()
        return reply.toSetup("install_acp_agent") {}
    }

    /** Starts [configId]'s agent to sign in, on [account]'s own login folder when the agent has accounts. */
    suspend fun start(configId: String, account: AccountId? = null): SetupResult<SpawnOutcome> {
        if (picker.entryForConfig(configId)?.config == null) return SetupResult.Failed(AGENT_MISSING, null)
        val agent = SignInAgent(idFactory(), configId, account?.value, startedAtMs = clock())
        going += agent.start
        agents.signInStarts(agent.start, configId)
        kept.put(hostId, agent)
        val started = send(agent)
        if (started !is SetupResult.Done) {
            going -= agent.start
            if (started.isLost) endLeftovers()
        }
        return started
    }

    /** The start of [agent]. Sent again it starts no second one: the host answers with the first. */
    private suspend fun send(agent: SignInAgent): SetupResult<SpawnOutcome> {
        val command = CommandId(agent.start)
        val provider = AccountProvider.forConfig(agent.configId)
        val started = if (provider != null && agent.accountId != null) {
            when (val answer = accounts.startAgentSignIn(provider, AccountId(agent.accountId), command)) {
                is AccountResult.Done -> SetupResult.Done(answer.value)
                AccountResult.ViewOnly -> SetupResult.ViewOnly
                is AccountResult.SignedOut -> SetupResult.Failed("account_signed_out", answer.message)
                is AccountResult.Failed -> SetupResult.Failed(answer.code, answer.message.takeIf { answer.code != null })
            }
        } else {
            val config = picker.entryForConfig(agent.configId)?.config ?: return SetupResult.Failed(AGENT_MISSING, null)
            link.command(WsMethods.SpawnAgent, SpawnAgentPayload(config.toAgentConfig()), command).toSetup("spawn_agent") { it }
        }
        when {
            started is SetupResult.Done -> {
                agents.signInAnswered(agent.start, started.value.agentId)
                kept.put(hostId, agent.copy(agentId = started.value.agentId.value))
            }
            !started.isLost -> {
                agents.signInAnswered(agent.start, null)
                kept.forget(hostId, agent.start)
            }
        }
        return started
    }

    private val SetupResult<*>.isLost: Boolean get() = this is SetupResult.Failed && code == null

    /** What [agent] asks of the person from now on. Collect it before [signIn]. */
    fun notices(agent: AgentId): Flow<AgentSignInNotice> = link.watch(WsWatchName.Agents)
        .filterIsInstance<WatchUpdate.AgentsChanged>()
        .mapNotNull { AgentSignInNotice.of(it.delta) }
        .mapNotNull { notice -> notice.takeIf { it.agentId == agent } }

    /** Returns when the sign-in is over, however long the person takes. A dropped connection does not end it. */
    suspend fun signIn(agent: AgentId, methodId: String): SetupResult<Unit> =
        link.command(AgentSetupMethods.Authenticate, AuthenticateAgentPayload(agent, methodId), CommandId(idFactory())).toSetup("authenticate_agent") {}

    /** The login of [configId]'s agent is new. The ones that run now keep the old one, so no new chat joins them. */
    fun signedIn(configId: String) = agents.retire(configId) { true }

    /**
     * Gives [agent] the address its sign-in page ended on, which only the computer can open. Done with
     * false: the agent's listener refused it.
     */
    suspend fun sendBack(agent: AgentId, address: String): SetupResult<Boolean> =
        link.command(AgentSetupMethods.DeliverRedirect, DeliverRedirectPayload(agent, address.trim()), CommandId(idFactory()))
            .toSetup("acp_deliver_auth_redirect") { it.accepted }

    /** Tells [agent] that the person goes to the page it asked for in [requestId]. */
    suspend fun goesToPage(agent: AgentId, requestId: String): SetupResult<Unit> =
        link.command(WsMethods.RespondElicitation, RespondElicitationPayload(agent, requestId, ElicitationAction.Accept), CommandId(idFactory()))
            .toSetup("respond_elicitation") {}

    /** Ends the agent that was started to sign in. */
    suspend fun stop(agent: AgentId) {
        val signIn = kept.of(hostId).firstOrNull { it.agentId == agent.value }
        if (end(agent) && signIn != null) kept.forget(hostId, signIn.start)
        signIn?.let { going -= it.start }
    }

    /** False when the host did not answer. Any answer will do: an agent it does not know has ended. */
    private suspend fun end(agent: AgentId): Boolean {
        val reply = link.command(WsMethods.KillAgent, KillAgentPayload(agent), CommandId(idFactory()))
        reply.toSetup("kill_agent") {}
        return reply.okOrNull() != null || reply.errOrNull() != null
    }

    /** Ends the agents that a sign-in left on the computer. Call it when the computer is back; what it does not answer stays for the next call. */
    fun endLeftovers() {
        scope.launch {
            cleaning.withLock {
                for (left in kept.of(hostId).filter { it.start !in going }) {
                    val agent = left.agentId?.let(::AgentId) ?: find(left) ?: continue
                    if (end(agent)) kept.forget(hostId, left.start)
                }
            }
        }
    }

    /** The agent of a start that was not answered; null when there is none, or no answer again. */
    private suspend fun find(left: SignInAgent): AgentId? {
        if (clock() - left.startedAtMs > HOST_ENDS_IDLE_AFTER_MS) {
            agents.signInAnswered(left.start, null)
            kept.forget(hostId, left.start)
            return null
        }
        if (picker.entryForConfig(left.configId)?.config == null) picker.refresh()
        if (picker.entryForConfig(left.configId)?.config == null) return null
        return (send(left) as? SetupResult.Done)?.value?.agentId
    }

    private companion object {
        const val AGENT_MISSING = "agent_missing"

        /** `DEFAULT_AGENT_IDLE_WINDOW_SECS` in `src-tauri/src/web/config.rs`: by then the host ended an agent nobody used. */
        const val HOST_ENDS_IDLE_AFTER_MS = 1_800_000L
    }
}

/** The answer of a setup request, with the refusals told apart and a line in the log for each. */
internal fun <R, T> WsResult<R>.toSetup(request: String, value: (R) -> T): SetupResult<T> {
    okOrNull()?.let { return SetupResult.Done(value(it)) }
    val error = errOrNull()
    DataLog.warn("$request failed: ${error?.code?.value ?: failureLabel()}")
    return when (error?.code?.value) {
        "forbidden" -> SetupResult.ViewOnly
        "APPROVE_NOT_ALLOWED" -> SetupResult.MayNotApprove
        "not_implemented", "unsupported" -> SetupResult.Unsupported
        else -> SetupResult.Failed(error?.code?.value, error?.message?.takeIf { it.isNotBlank() })
    }
}
