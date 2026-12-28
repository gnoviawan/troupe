package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.randomUuid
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.mapNotNull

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
 */
class AgentSetup(
    private val link: HostLink,
    private val picker: PickerRepository,
    private val accounts: AccountsRepository,
    private val idFactory: () -> String = ::randomUuid,
) {
    /** @param agentId the catalog's id. Takes minutes; the agents then say it is ready */
    suspend fun install(agentId: String): SetupResult<Unit> {
        val reply = link.command(AgentSetupMethods.Install, InstallAgentPayload(agentId), CommandId(idFactory()))
        // Also after a lost answer: the install may have finished.
        if (reply.errOrNull() == null) picker.refresh()
        return reply.toSetup("install_acp_agent") {}
    }

    /** Starts [configId]'s agent to sign in, on [account]'s own login folder when the agent has accounts. */
    suspend fun start(configId: String, account: AccountId? = null): SetupResult<SpawnOutcome> {
        val provider = AccountProvider.forConfig(configId)
        if (provider != null && account != null) {
            return when (val started = accounts.startAgentSignIn(provider, account)) {
                is AccountResult.Done -> SetupResult.Done(started.value)
                AccountResult.ViewOnly -> SetupResult.ViewOnly
                is AccountResult.SignedOut -> SetupResult.Failed(null, started.message)
                is AccountResult.Failed -> SetupResult.Failed(started.code, started.message.takeIf { started.code != null })
            }
        }
        val config = picker.entryForConfig(configId)?.config ?: return SetupResult.Failed("agent_missing", null)
        return link.command(WsMethods.SpawnAgent, SpawnAgentPayload(config.toAgentConfig()), CommandId(idFactory())).toSetup("spawn_agent") { it }
    }

    /** What [agent] asks of the person from now on. Collect it before [signIn]. */
    fun notices(agent: AgentId): Flow<AgentSignInNotice> = link.watch(WsWatchName.Agents)
        .filterIsInstance<WatchUpdate.AgentsChanged>()
        .mapNotNull { AgentSignInNotice.of(it.delta) }
        .mapNotNull { notice -> notice.takeIf { it.agentId == agent } }

    /** Returns when the sign-in is over, however long the person takes. A dropped connection does not end it. */
    suspend fun signIn(agent: AgentId, methodId: String): SetupResult<Unit> {
        val command = CommandId(idFactory())
        while (true) {
            val reply = link.command(AgentSetupMethods.Authenticate, AuthenticateAgentPayload(agent, methodId), command)
            if (reply.errOrNull()?.code?.value != "command_in_progress") return reply.toSetup("authenticate_agent") {}
            delay(ASK_AGAIN_MS)
        }
    }

    /**
     * Gives [agent] the address its sign-in page ended on, which only the computer can open. Done with
     * false: the agent's listener refused it.
     */
    suspend fun sendBack(agent: AgentId, address: String): SetupResult<Boolean> =
        // Not a journaled command: the journal would keep the login's code in the phone's database.
        link.request(AgentSetupMethods.DeliverRedirect, DeliverRedirectPayload(agent, address.trim())).toSetup("acp_deliver_auth_redirect") { it.accepted }

    /** Tells [agent] the person goes to the page, or calls the sign-in off. */
    suspend fun answer(agent: AgentId, requestId: String, goesOn: Boolean): SetupResult<Unit> {
        val action = if (goesOn) ElicitationAction.Accept else ElicitationAction.Cancel
        return link.request(WsMethods.RespondElicitation, RespondElicitationPayload(agent, requestId, action)).toSetup("respond_elicitation") {}
    }

    /** Ends the agent that was started to sign in. */
    suspend fun stop(agent: AgentId) {
        link.command(WsMethods.KillAgent, KillAgentPayload(agent), CommandId(idFactory())).toSetup("kill_agent") {}
    }

    private companion object {
        const val ASK_AGAIN_MS = 3_000L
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
