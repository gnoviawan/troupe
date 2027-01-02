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
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

/** What [AccountMoves.goOn] came to. The host's messages name the account, so no `toString` has them. */
sealed interface MoveResult {
    /** The chat runs on [account], and the computer took the message that tells its agent to go on. */
    data class Moved(val account: Account) : MoveResult

    /** Somebody else moved the chat first, the computer itself or another device. Nothing was sent. */
    data class MovedElsewhere(val account: Account?) : MoveResult

    /** This phone may look and not change. */
    data object ViewOnly : MoveResult

    /** The account has no working login any more. */
    data class SignedOut(val message: String) : MoveResult {
        override fun toString(): String = "SignedOut"
    }

    /** The chat did not move or, when it had [started], stopped half way. Calling again goes on from there. */
    data class Failed(val message: String?, val started: Boolean = true) : MoveResult {
        override fun toString(): String = "Failed"
    }
}

/**
 * "Go on with another account": moves a chat off the account that reached its limit, the way the
 * desktop does (`apps/rune/crates/app/src/composer_accounts.rs` `restart_step`):
 *
 * 1. hold the chat's queue, then `set_chat_*_account`, on the condition that the chat is still on the
 *    account it was; a continue the computer had scheduled is cancelled after that;
 * 2. `cancel_prompt` when the turn still hangs, and wait for its end;
 * 3. `kill_agent`, or `close_session` when other chats run on that agent, so the reopen cannot get
 *    the old account's process back;
 * 4. `spawn_agent` for the chat and `resume_session` or `load_session`;
 * 5. `send_prompt` with a notice that tells the agent to go on, then the queue.
 *
 * All of it with the right to say which agent the chat runs on ([ChatActions.decideAgent]): an agent
 * that starts for a typed message or for new connectors is there before the first step, or waits for
 * the last.
 *
 * It runs in [scope], so leaving the screen does not stop it. A second call for the same chat waits
 * for the first. A call after a failure goes on where that one stopped, also to another account than
 * before, after more messages, or after a restart of the app. The notice keeps its turn id, so the
 * agent never gets it twice.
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
    /** What this phone did to move one chat, kept until the chat really moved. */
    private class Attempt {
        /** The accounts it put the chat on, or may have when no answer came. */
        val asked = mutableSetOf<AccountId>()

        val notices = mutableMapOf<Pair<ChatStop, AccountId>, TurnId>()
    }

    private val lock = Mutex()
    private val running = mutableMapOf<SessionId, Deferred<MoveResult>>()
    private val attempts = ConcurrentMap<SessionId, Attempt>()

    private val _moving = MutableStateFlow<Map<SessionId, AccountId>>(emptyMap())

    /** The chats on their way to another account. */
    val moving: StateFlow<Map<SessionId, AccountId>> = _moving.asStateFlow()

    /** Moves [chat] from the account of [limit] to [to], one of its [ChatLimit.alternatives]. */
    suspend fun goOn(chat: SessionId, limit: ChatLimit, to: AccountId): MoveResult {
        val stop = ChatStop(chat, limit.prompt)
        val move = lock.withLock {
            running[chat]?.takeIf { it.isActive } ?: scope.async {
                _moving.update { it + (chat to to) }
                try {
                    move(stop, limit, to)
                } finally {
                    _moving.update { it - chat }
                }
            }.also { running[chat] = it }
        }
        val result = move.awaitOrNull() ?: noAnswer()
        return if (result is MoveResult.Failed) result.copy(started = !attempts[chat]?.asked.isNullOrEmpty()) else result
    }

    private suspend fun move(stop: ChatStop, limit: ChatLimit, to: AccountId): MoveResult {
        val chat = stop.chat
        val row = chats.chats.value.firstOrNull { it.id == chat } ?: return MoveResult.Failed("This chat is not on the computer any more.")
        val provider = AccountProvider.forConfig(row.agentConfigId)
        val project = row.projectId
        val from = limit.account
        if (provider == null || project == null || from == null || limit.alternatives.none { it.id == to }) {
            return MoveResult.Failed("This chat cannot change to that account.")
        }
        // Before the wait: an agent that starts right now may be on the old account, and its message goes behind the notice.
        actions.hold(chat)
        return actions.decideAgent(row) { start ->
            try {
                moveNow(stop, limit, provider, project, from, to, start)
            } finally {
                // The next one in line may send at once, so the queue has to know by then.
                if (attempts[chat]?.asked.isNullOrEmpty()) actions.release(chat) else actions.pause(chat)
            }
        } ?: noAnswer()
    }

    private suspend fun moveNow(
        stop: ChatStop,
        limit: ChatLimit,
        provider: AccountProvider,
        project: ProjectId,
        from: Account,
        to: AccountId,
        start: suspend () -> ReopenResult,
    ): MoveResult {
        val chat = stop.chat
        accounts.list(provider, fresh = true)
        val listed = accounts.loaded(provider) ?: return MoveResult.Failed("The accounts could not be read.")
        val target = listed.find(to) ?: return MoveResult.Failed("That account is not on the computer any more.")
        val current = listed.accountFor(project, chat) ?: return MoveResult.Failed("The accounts could not be read.")
        if (agents.refresh() == null) return noAnswer()
        val owner = agents.agentFor(chat)?.id

        val own = listed.ownAccountOf(chat)
        // The account it was put on ran out in its turn, so that move is behind it.
        if (own?.id == from.id && attempts[chat]?.asked?.contains(from.id) == true) attempts.remove(chat)
        val attempt = attempts.computeIfAbsent(chat) { Attempt() }
        if (own != null && own.id != from.id && own.id !in attempt.asked) {
            val leftBehind = isLeftBehind(stop, owner, own) ?: return noAnswer()
            if (!leftBehind) return movedElsewhere(chat, own)
        }
        if (current.id != to || to !in attempt.asked) {
            if (owner != null) agents.noteAccount(owner, from.id)
            val choice = ChatAccountPayload(project, chat, to, expectedAccountId = current.id)
            choose(provider, choice, to, attempt)?.let { return it }
        }
        if (limits.resumeAt(stop) != null) accounts.setResume(provider, chat, null)

        var holder = agents.agentFor(chat)?.id
        val runsOn = holder?.let(agents::accountOf)
        if (holder != null && runsOn != null && runsOn != to) {
            leaveAgent(provider, chat, holder)?.let { return it }
            holder = null
        }
        val agent = when (val opened = holder?.let { ReopenResult.AlreadyLive(it) } ?: start()) {
            is ReopenResult.AlreadyLive -> {
                actions.settlePicks(chat)?.let { return MoveResult.Failed(it) }
                opened.agentId
            }
            is ReopenResult.Reopened -> opened.agentId.also { agents.noteAccount(it, to) }
            is ReopenResult.ReadOnly -> {
                endUnlessShared(opened.agentId, leaving = null)
                return MoveResult.Failed("This agent cannot open the chat again.")
            }
            is ReopenResult.Failed -> {
                opened.spawned?.let { endUnlessShared(it, leaving = null) }
                return MoveResult.Failed(opened.message)
            }
        }
        agents.retire(provider.configId) { it.id == agent }
        val turn = attempt.notices.getOrPut(stop to to) { TurnId(idFactory()) }
        val refusal = tellToGoOn(chat, agent, notice(from, target, limit.window), turn)
        if (refusal != null) return refusal
        attempts.remove(chat)
        return MoveResult.Moved(target)
    }

    /**
     * The chat was put on [own] and not by this phone, as far as it knows. Somebody else moves it right
     * now, or a move ended after its first step, for example with this app. Only in the second case the
     * chat stays at [stop] with [holder]. Null when the host did not say.
     */
    private suspend fun isLeftBehind(stop: ChatStop, holder: AgentId?, own: Account): Boolean? {
        if (limits.isPast(stop) || holder?.let(agents::accountOf) == own.id) return false
        // The other one waits for a hanging turn first, and without an agent it is starting the new one.
        val wait = if (holder != null && turnOver(stop.chat).first()) SETTLE_MS else WAIT_MS
        val changed = withTimeoutOrNull(wait) { agents.agents.first { agents.agentFor(stop.chat, it)?.id != holder } }
        if (changed != null) return false
        if (agents.refresh() == null) return null
        return agents.agentFor(stop.chat)?.id == holder && !limits.isPast(stop)
    }

    /** Null when the chat is on its new account. */
    private suspend fun choose(
        provider: AccountProvider,
        choice: ChatAccountPayload,
        to: AccountId,
        attempt: Attempt,
    ): MoveResult? {
        // Noted before the request goes out: it can take effect without an answer.
        val firstAsk = attempt.asked.add(to)
        fun nothingChanged(result: MoveResult): MoveResult {
            attempt.asked -= to
            return result
        }
        // Not a journaled command: the host does not remember this one, so a resend by itself would
        // find the chat already moved and read as somebody else's change.
        val reply = link.request(provider.methods.setChatAccount, choice)
        return when (val result = reply.toResult(provider) { it.applied }) {
            is AccountResult.Done -> {
                accounts.list(provider, fresh = true)
                val now = accounts.loaded(provider)?.accountFor(choice.projectId, choice.sessionId)
                // Not applied, but on the right account: the request whose answer got lost landed late.
                if (result.value || (!firstAsk && now?.id == to)) null else movedElsewhere(choice.sessionId, now)
            }
            AccountResult.ViewOnly -> nothingChanged(MoveResult.ViewOnly)
            is AccountResult.SignedOut -> {
                // The list called it signed in a moment ago.
                accounts.list(provider, fresh = true)
                nothingChanged(MoveResult.SignedOut(result.message))
            }
            is AccountResult.Failed -> {
                val failed = MoveResult.Failed(result.message)
                val neverSent = firstAsk && reply.requestFailureOrNull() == RequestFailure.NotConnected
                if (result.code != null || neverSent) nothingChanged(failed) else failed
            }
        }
    }

    /** Null when [agent], which started on another account, let go of the chat. */
    private suspend fun leaveAgent(provider: AccountProvider, chat: SessionId, agent: AgentId): MoveResult? {
        agents.retire(provider.configId) { it.id == agent }
        if (!turnOver(chat).first()) actions.stop(chat)
        val over = turnOver(chat).awaitTrue()
        val ended = endUnlessShared(agent, leaving = chat) ?: return noAnswer()
        if (!ended) {
            // An agent of its own ends with its process; a shared one has to answer the cancel first.
            if (!over) return MoveResult.Failed("The agent did not stop in time.")
            val closed = link.command(WsMethods.CloseSession, AgentSessionPayload(agent, chat), CommandId(idFactory()))
            if (closed.okOrNull() == null) DataLog.warn("close_session before an account change failed: ${closed.failureLabel()}")
        }
        val left = agents.refresh() ?: return noAnswer()
        return if (left.any { it.id == agent && it.owns(chat) }) MoveResult.Failed("The agent did not let go of the chat.") else null
    }

    /**
     * Ends [agent] when it runs no chat but [leaving]. Decided on a list read right before the kill, as
     * the host does in its own move (`src-tauri/src/acp/limit_runtime.rs` `release`), because a chat can
     * join at any time and no watch tells. The list does not show a chat this phone is making right now, so
     * [ChatActions.isJoined] counts too. False when other chats keep it, null when the host did not say.
     */
    private suspend fun endUnlessShared(agent: AgentId, leaving: SessionId?): Boolean? {
        val runs = (agents.refresh() ?: return null).firstOrNull { it.id == agent }?.ownsSession ?: return true
        if (runs.any { it != leaving } || actions.isJoined(agent)) return false
        if (runs == listOfNotNull(leaving)) {
            val killed = link.request(WsMethods.KillAgent, KillAgentPayload(agent))
            if (killed.okOrNull() == null) DataLog.warn("kill_agent in an account change failed: ${killed.failureLabel()}")
        }
        return true
    }

    /** Null when the host took the notice: it answered, or the chat works on that turn. */
    private suspend fun tellToGoOn(chat: SessionId, agent: AgentId, text: String, turn: TurnId): MoveResult? {
        // The list can still call the chat busy with the old agent.
        val busy = chats.chats.map { rows -> rows.any { it.id == chat && it.busy } }
        val idle = busy.map { !it }.awaitTrue()
        val reply = actions.sendFirst(chat, agent, text, turn)
        val works = combine(transcripts.observe(chat) ?: flowOf(null), busy) { model, now -> model?.openTurn == turn || (idle && now) }
        val taken = withTimeoutOrNull(WAIT_MS) { merge(flow { emit(reply.await().okOrNull() != null) }, works.filter { it }).first() }
        return when (taken) {
            true -> null
            false -> MoveResult.Failed(reply.await().failureText())
            null -> noAnswer()
        }
    }

    private fun movedElsewhere(chat: SessionId, account: Account?): MoveResult {
        attempts.remove(chat)
        return MoveResult.MovedElsewhere(account)
    }

    private fun noAnswer() = MoveResult.Failed("The computer did not answer in time.")

    /** Background work does not count: it runs on the exhausted account too, and ends with the agent. */
    private fun turnOver(chat: SessionId): Flow<Boolean> =
        combine(actions.prompt(chat), transcripts.observe(chat) ?: flowOf(null)) { prompt, model -> !prompt.running && model?.openTurn == null }

    private suspend fun Flow<Boolean>.awaitTrue(): Boolean = withTimeoutOrNull(WAIT_MS) { first { it } } != null

    /** The desktop's words (`apps/rune/crates/model/src/settings/limits.rs` `switch_notice`). */
    private fun notice(from: Account, to: Account, window: String?): String =
        "You moved this chat from ${to.provider.label} account ${from.name} to ${to.name} because ${from.name} reached its " +
            "${window ?: "usage"} limit. Continue the task you were working on. Subagents and background commands that were running " +
            "before the switch were stopped; restart the ones that are still needed."

    private companion object {
        const val WAIT_MS = 20_000L

        /** Between the choice of an account and the end of the old agent, on the computer or another phone. */
        const val SETTLE_MS = 5_000L
    }
}
