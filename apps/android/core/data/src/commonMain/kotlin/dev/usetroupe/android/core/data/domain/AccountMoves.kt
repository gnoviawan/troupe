package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.ChatAccountPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsMethods
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

/** What [AccountMoves.goOn] came to. */
sealed interface MoveResult {
    /** The chat runs on [account] and went on with its task. */
    data class Moved(val account: Account) : MoveResult

    /** Somebody else moved the chat first, the computer itself or another device. Nothing was sent. */
    data class MovedElsewhere(val account: Account?) : MoveResult

    /** This phone may look and not change. */
    data object ViewOnly : MoveResult

    /** The account has no working login any more. */
    data class SignedOut(val message: String) : MoveResult

    /** The move stopped half way. Calling again goes on from there. */
    data class Failed(val message: String?) : MoveResult
}

/**
 * "Go on with another account": moves a chat off the account that reached its limit, the way the
 * desktop does (`apps/rune/crates/app/src/composer_accounts.rs` `restart_step`):
 *
 * 1. cancel a continue the computer had scheduled, then `set_chat_*_account`, on the condition that
 *    the chat is still on the old account;
 * 2. `cancel_prompt` when the turn still hangs, and wait for its end;
 * 3. `close_session`, and `kill_agent` unless other chats run on that agent, so the reopen cannot
 *    get the old account's process back;
 * 4. `spawn_agent` for the chat and `resume_session` or `load_session` ([ChatActions.openChat]);
 * 5. `send_prompt` with a notice that tells the agent to go on.
 *
 * It runs in [scope], so leaving the screen does not stop it. A second call for the same chat waits
 * for the first. A call after a failure goes on where that one stopped, and the notice keeps its
 * turn id, so the agent never gets it twice.
 */
class AccountMoves(
    private val link: HostLink,
    private val accounts: AccountsRepository,
    private val agents: AgentsRepository,
    private val chats: ChatsRepository,
    private val transcripts: TranscriptRepository,
    private val actions: ChatActions,
    private val limits: ChatLimits,
    private val scope: CoroutineScope,
    private val idFactory: () -> String = ::randomUuid,
) {
    /** One move, kept until it is through. */
    private class Attempt(val from: Account, val to: AccountId, val oldAgent: AgentId?, val turn: TurnId) {
        /** The host was asked, and may have changed the account even when no answer came. */
        var asked = false
    }

    private val lock = Mutex()
    private val running = mutableMapOf<SessionId, Deferred<MoveResult>>()
    private val attempts = ConcurrentMap<String, Attempt>()

    private val _moving = MutableStateFlow<Map<SessionId, AccountId>>(emptyMap())

    /** The chats on their way to another account. */
    val moving: StateFlow<Map<SessionId, AccountId>> = _moving.asStateFlow()

    /** Moves [chat] from the account of [limit] to [to], one of its [ChatLimit.alternatives]. */
    suspend fun goOn(chat: SessionId, limit: ChatLimit, to: AccountId): MoveResult {
        val move = lock.withLock {
            running[chat]?.takeIf { it.isActive } ?: scope.async {
                _moving.update { it + (chat to to) }
                try {
                    move(chat, limit, to)
                } finally {
                    _moving.update { it - chat }
                }
            }.also { running[chat] = it }
        }
        return move.await()
    }

    private suspend fun move(chat: SessionId, limit: ChatLimit, to: AccountId): MoveResult {
        val row = chats.chats.value.firstOrNull { it.id == chat } ?: return MoveResult.Failed("This chat is not on the computer any more.")
        val provider = AccountProvider.forConfig(row.agentConfigId)
        val project = row.projectId
        val from = limit.account
        if (provider == null || project == null || from == null) return MoveResult.Failed("This chat cannot change its account.")
        accounts.list(provider, fresh = true)
        val listed = accounts.loaded(provider) ?: return MoveResult.Failed("The accounts could not be read.")
        val target = listed.find(to) ?: return giveUp(chat, MoveResult.Failed("That account is not on the computer any more."))
        val current = listed.accountFor(project, chat)
        agents.refresh()
        val owner = agents.agentFor(chat)?.id
        val attempt = attempts[chat.value]?.takeIf { it.to == to }
            ?: Attempt(from, to, owner, TurnId(idFactory())).also { attempts[chat.value] = it }

        when (current?.id) {
            attempt.from.id -> chooseAccount(provider, project, chat, attempt)?.let { return it }
            to -> if (!attempt.asked) return giveUp(chat, MoveResult.MovedElsewhere(current))
            else -> return giveUp(chat, MoveResult.MovedElsewhere(current))
        }
        if (owner != null && owner == attempt.oldAgent) stopOldAgent(chat, owner)?.let { return it }

        val agent = when (val opened = actions.openChat(row)) {
            is ReopenResult.AlreadyLive -> opened.agentId
            is ReopenResult.Reopened -> opened.agentId
            is ReopenResult.ReadOnly -> return MoveResult.Failed("This agent cannot open the chat again.")
            is ReopenResult.Failed -> return MoveResult.Failed(opened.message)
        }
        agents.refresh()
        agents.retire(provider.configId) { it.id == agent }
        // The list can still call the chat busy with the old agent, and a prompt sent now would only queue.
        combine(turnOver(chat), chats.chats) { over, rows -> over && rows.none { it.id == chat && it.busy } }.awaitTrue()
        actions.submit(chat, agent, notice(attempt.from, target, limit.window), turnId = attempt.turn)
        attempts.remove(chat.value)
        return MoveResult.Moved(target)
    }

    /** Null when the chat is on its new account. */
    private suspend fun chooseAccount(provider: AccountProvider, project: ProjectId, chat: SessionId, attempt: Attempt): MoveResult? {
        if (limits.resumeAt(chat) != null) accounts.setResume(provider, chat, null)
        val askedBefore = attempt.asked
        attempt.asked = true
        // Not a journaled command: the host does not remember this one, so a resend by itself would
        // find the chat already moved and read as somebody else's change.
        val reply = link.request(provider.methods.setChatAccount, ChatAccountPayload(project, chat, attempt.to, attempt.from.id))
        return when (val result = reply.toResult(provider) { it.applied }) {
            is AccountResult.Done -> {
                accounts.list(provider, fresh = true)
                val now = accounts.loaded(provider)?.accountFor(project, chat)
                // Not applied, but on the right account: the request whose answer got lost landed late.
                if (result.value || (askedBefore && now?.id == attempt.to)) null else giveUp(chat, MoveResult.MovedElsewhere(now))
            }
            AccountResult.ViewOnly -> giveUp(chat, MoveResult.ViewOnly)
            is AccountResult.SignedOut -> giveUp(chat, MoveResult.SignedOut(result.message))
            is AccountResult.Failed -> {
                val failed = MoveResult.Failed(result.message)
                if (result.code == null) failed else giveUp(chat, failed)
            }
        }
    }

    /** Null when the old agent let go of the chat. */
    private suspend fun stopOldAgent(chat: SessionId, agent: AgentId): MoveResult? {
        val shared = agents.agentFor(chat)?.ownsSession.orEmpty().any { it != chat }
        if (!turnOver(chat).first()) actions.stop(chat)
        // An agent of its own ends with its process; a shared one has to answer the cancel first.
        if (!turnOver(chat).awaitTrue() && shared) return MoveResult.Failed("The agent did not stop in time.")
        val closed = link.command(WsMethods.CloseSession, AgentSessionPayload(agent, chat), CommandId(idFactory()))
        if (closed.okOrNull() == null) DataLog.warn("close_session before an account change failed: ${closed.failureLabel()}")
        if (!shared) link.request(WsMethods.KillAgent, KillAgentPayload(agent))
        agents.refresh()
        return if (agents.agentFor(chat)?.id == agent) MoveResult.Failed("The agent did not let go of the chat.") else null
    }

    /** Background work does not count: it runs on the exhausted account too, and ends with the agent. */
    private fun turnOver(chat: SessionId): Flow<Boolean> =
        combine(actions.prompt(chat), transcripts.observe(chat) ?: flowOf(null)) { prompt, model -> !prompt.running && model?.openTurn == null }

    private suspend fun Flow<Boolean>.awaitTrue(): Boolean = withTimeoutOrNull(WAIT_MS) { first { it } } != null

    private fun giveUp(chat: SessionId, result: MoveResult): MoveResult {
        attempts.remove(chat.value)
        return result
    }

    /** The desktop's words (`apps/rune/crates/model/src/settings/limits.rs` `switch_notice`). */
    private fun notice(from: Account, to: Account, window: String?): String =
        "You moved this chat from ${to.provider.label} account ${from.name} to ${to.name} because ${from.name} reached its " +
            "${window ?: "usage"} limit. Continue the task you were working on. Subagents and background commands that were running " +
            "before the switch were stopped; restart the ones that are still needed."

    private companion object {
        const val WAIT_MS = 20_000L
    }
}
