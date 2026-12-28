package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AccountAgentPayload
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountPayload
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AccountSignInMethods
import dev.usetroupe.android.core.model.AddAccountPayload
import dev.usetroupe.android.core.model.AutoSwitchPayload
import dev.usetroupe.android.core.model.CheckAntigravityUsage
import dev.usetroupe.android.core.model.ClaudeLoginCode
import dev.usetroupe.android.core.model.ClaudeLoginLink
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.ListUsagePayload
import dev.usetroupe.android.core.model.ProjectAccountPayload
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.RenameAccountPayload
import dev.usetroupe.android.core.model.ScheduleResumePayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** What this phone knows of one provider's accounts. */
sealed interface AccountsState {
    data object NotLoaded : AccountsState

    /** The computer's Troupe is older than this provider's accounts. */
    data object Unsupported : AccountsState

    data class Loaded(val value: ProviderAccounts) : AccountsState

    data class Failed(val message: String?) : AccountsState {
        override fun toString(): String = "Failed"
    }
}

/** What a change to the accounts came to. The host's messages name the account, so no `toString` has them. */
sealed interface AccountResult<out T> {
    data class Done<T>(val value: T) : AccountResult<T>

    /** This phone may look and not change (`forbidden`). */
    data object ViewOnly : AccountResult<Nothing>

    /** The account has no working login: sign it in first. The choice did not change. */
    data class SignedOut(val message: String) : AccountResult<Nothing> {
        override fun toString(): String = "SignedOut"
    }

    data class Failed(val code: String?, val message: String?) : AccountResult<Nothing> {
        /** The sign-in still waits: the code was cut short, or another one is being checked. */
        val signInStillOpen: Boolean get() = code == "claude_login_code_incomplete" || code == "claude_login_busy"

        override fun toString(): String = "Failed(code=$code)"
    }
}

/**
 * The accounts of Claude, Codex and Antigravity on one host, and how much of each is left. Nothing
 * is read until a screen calls [load], and nothing polls: a read is kept for [KEEP_MS], and every
 * change made here reads the list again. A view-only phone can [load]; each change then answers
 * [AccountResult.ViewOnly].
 *
 * Changing which account runs what does not touch a running chat. It does stop [ChatActions.newChat]
 * from reusing an agent that may have started on another account ([AgentsRepository.retire]).
 */
class AccountsRepository(
    private val link: HostLink,
    private val agents: AgentsRepository,
    private val picker: PickerRepository,
    private val clock: () -> Long = ::epochMillis,
    private val idFactory: () -> String = ::randomUuid,
) {
    private class Slot {
        val state = MutableStateFlow<AccountsState>(AccountsState.NotLoaded)
        val listLock = Mutex()
        val usageLock = Mutex()
        var listedAt: Long? = null
        var usageAt: Long? = null
    }

    private val slots = AccountProvider.entries.associateWith { Slot() }

    private fun slot(provider: AccountProvider): Slot = slots.getValue(provider)

    fun state(provider: AccountProvider): StateFlow<AccountsState> = slot(provider).state.asStateFlow()

    fun loaded(provider: AccountProvider): ProviderAccounts? = (slot(provider).state.value as? AccountsState.Loaded)?.value

    /**
     * Reads [provider]'s accounts, then their usage; [state] shows the accounts while the usage is
     * still on its way. A read younger than [KEEP_MS] is used as it is, unless [fresh].
     */
    suspend fun load(provider: AccountProvider, fresh: Boolean = false): AccountsState {
        if (list(provider, fresh) is AccountsState.Loaded) readUsage(provider, fresh)
        return slot(provider).state.value
    }

    /** A login of [provider] is new. The agents that run now keep the old one, so no new chat joins them. */
    suspend fun signedIn(provider: AccountProvider): AccountsState {
        choicesChanged(provider)
        return load(provider, fresh = true)
    }

    /** The accounts without their usage. */
    internal suspend fun list(provider: AccountProvider, fresh: Boolean): AccountsState {
        val slot = slot(provider)
        return slot.listLock.withLock {
            val current = slot.state.value
            if (!fresh && current is AccountsState.Loaded && slot.listedAt.isRecent()) return@withLock current
            val reply = link.request(provider.methods.listAccounts, Empty)
            val snapshot = reply.okOrNull()
            if (snapshot != null) {
                val before = loaded(provider)
                val next = (before ?: ProviderAccounts(provider, snapshot)).withSnapshot(snapshot)
                slot.listedAt = clock()
                slot.state.value = AccountsState.Loaded(next)
                retireAgents(provider, before, next)
            } else {
                DataLog.warn("${provider.methods.listAccounts.type} failed: ${reply.failureLabel()}")
                // A list already on the screen stays there; the next load tries again.
                slot.listedAt = null
                if (current !is AccountsState.Loaded) {
                    slot.state.value = when (reply.errOrNull()?.code?.value) {
                        "not_implemented" -> AccountsState.Unsupported
                        else -> AccountsState.Failed(reply.failureText())
                    }
                }
            }
            slot.state.value
        }
    }

    /** False when the usage did not arrive. */
    internal suspend fun readUsage(provider: AccountProvider, fresh: Boolean): Boolean {
        val slot = slot(provider)
        return slot.usageLock.withLock {
            if (!fresh && slot.usageAt.isRecent()) return@withLock true
            val reply = link.request(provider.methods.listUsage, ListUsagePayload(force = true.takeIf { fresh }))
            val usage = reply.okOrNull()
            if (usage != null) {
                slot.usageAt = clock()
                slot.edit { it.withUsage(usage.usage) }
            } else {
                DataLog.warn("${provider.methods.listUsage.type} failed: ${reply.failureLabel()}")
                slot.edit { it.withUnreadUsage() }
            }
            usage != null
        }
    }

    /** New chats use [account] unless their project chose another. */
    suspend fun setDefault(provider: AccountProvider, account: AccountId): AccountResult<Unit> =
        change(provider, provider.methods.setDefault, AccountPayload(account)) { choicesChanged(provider) }

    /** [project]'s chats use [account]; null puts the project back on the default one. */
    suspend fun setProjectAccount(provider: AccountProvider, project: ProjectId, account: AccountId?): AccountResult<Unit> =
        change(provider, provider.methods.setProjectAccount, ProjectAccountPayload(project, account)) { choicesChanged(provider) }

    /** Whether the computer moves a chat to the next account by itself at a limit. */
    suspend fun setAutoSwitch(provider: AccountProvider, on: Boolean): AccountResult<Unit> =
        change(provider, provider.methods.setAutoSwitch, AutoSwitchPayload(on)) {}

    /** The computer sends [chat] on by itself at [atMs]; null cancels that. A new message in the chat cancels it too. */
    suspend fun setResume(provider: AccountProvider, chat: SessionId, atMs: Long?): AccountResult<Unit> =
        link.request(provider.methods.setResume, ScheduleResumePayload(chat, atMs)).toResult(provider) {}

    /**
     * A new, signed out account. Sign it in with [startLinkSignIn] or [startAgentSignIn]. After a lost
     * answer the same [command] with the same [name] answers with the account it already added.
     */
    suspend fun add(provider: AccountProvider, name: String, command: CommandId = CommandId(idFactory())): AccountResult<AccountId> {
        val reply = link.command(provider.methods.add, AddAccountPayload(name.trim()), command)
        // Also after a lost answer: the account may be there.
        if (reply.errOrNull() == null) list(provider, fresh = true)
        return reply.toResult(provider) { it.id }
    }

    suspend fun rename(provider: AccountProvider, account: AccountId, name: String): AccountResult<Unit> =
        change(provider, provider.methods.rename, RenameAccountPayload(account, name.trim())) {}

    /** Removes [account] and its login. Done says how many projects moved back to the default account. */
    suspend fun remove(provider: AccountProvider, account: AccountId): AccountResult<Int> =
        change(provider, provider.methods.remove, AccountPayload(account)) {
            choicesChanged(provider)
            it.movedProjectIds.size
        }

    /** Claude: the page to open on this phone. It then shows a code for [finishLinkSignIn]. */
    suspend fun startLinkSignIn(account: AccountId): AccountResult<ClaudeLoginLink> =
        link.request(AccountSignInMethods.StartClaudeLink, AccountPayload(account)).toResult(AccountProvider.Claude) { it }

    suspend fun finishLinkSignIn(account: AccountId, code: String): AccountResult<Unit> {
        val result = link.command(AccountSignInMethods.FinishClaudeLink, ClaudeLoginCode(account, code.trim()), CommandId(idFactory()))
            .toResult(AccountProvider.Claude) {}
        val answerLost = result is AccountResult.Failed && result.code == null
        if (result is AccountResult.Done || answerLost) load(AccountProvider.Claude, fresh = true)
        return result
    }

    suspend fun cancelLinkSignIn(account: AccountId): AccountResult<Unit> =
        link.request(AccountSignInMethods.CancelClaude, AccountPayload(account)).toResult(AccountProvider.Claude) {}

    /**
     * Codex and Antigravity: an agent running on [account]'s own login folder. The caller signs it in
     * with `authenticate_agent` (`chat-gpt-device-code` works from any device), ends it with
     * `kill_agent`, then calls [load] with `fresh`. The same [command] starts no second agent.
     */
    suspend fun startAgentSignIn(
        provider: AccountProvider,
        account: AccountId,
        command: CommandId = CommandId(idFactory()),
    ): AccountResult<SpawnOutcome> {
        val method = when (provider) {
            AccountProvider.Claude -> return AccountResult.Failed(null, "Claude accounts sign in with a link.")
            AccountProvider.Codex -> AccountSignInMethods.StartCodex
            AccountProvider.Antigravity -> AccountSignInMethods.StartAntigravity
        }
        val payload = agentPayload(provider, account) ?: return missingAgent(provider)
        return link.command(method, payload, command).toResult(provider) { it }
    }

    /** Antigravity tells its usage only when it is started to check it, which can take minutes. */
    suspend fun checkUsage(account: AccountId): AccountResult<Unit> {
        val provider = AccountProvider.Antigravity
        val payload = agentPayload(provider, account) ?: return missingAgent(provider)
        return link.command(CheckAntigravityUsage, payload, CommandId(idFactory())).toResult(provider) { checked ->
            slot(provider).edit { it.withUsage(listOf(checked.usage)) }
        }
    }

    private fun agentPayload(provider: AccountProvider, account: AccountId): AccountAgentPayload? =
        picker.entryForConfig(provider.configId)?.config?.let { AccountAgentPayload(account, it.toAgentConfig()) }

    private fun missingAgent(provider: AccountProvider) =
        AccountResult.Failed("agent_missing", "${provider.label} is not set up on this computer.")

    private suspend fun <P, R, T> change(
        provider: AccountProvider,
        method: WsMethod<P, R>,
        payload: P,
        value: (R) -> T,
    ): AccountResult<T> {
        val reply = link.request(method, payload)
        if (reply.okOrNull() == null) DataLog.warn("${method.type} failed: ${reply.failureLabel()}")
        // Also after a refusal: it often means another device changed the list first.
        val result = reply.toResult(provider, value)
        if (result != AccountResult.ViewOnly) list(provider, fresh = true)
        return result
    }

    /**
     * An agent keeps the account it started on, and the host does not say which that is. So no new chat
     * joins one that may be on another account: after the choices changed, while projects differ in
     * theirs, or when the agent runs a chat that has its own.
     */
    private fun retireAgents(provider: AccountProvider, before: ProviderAccounts?, next: ProviderAccounts) {
        if (before != null && !before.choosesLike(next)) choicesChanged(provider)
        agents.keepApart(provider.configId) { agent -> next.projectsDiffer || agent.ownsSession.any { it.value in next.chatsWithOwnAccount } }
    }

    private fun choicesChanged(provider: AccountProvider) = agents.retire(provider.configId) { true }

    private fun Long?.isRecent(): Boolean = this != null && clock() - this in 0 until KEEP_MS

    private fun Slot.edit(change: (ProviderAccounts) -> ProviderAccounts) =
        state.update { if (it is AccountsState.Loaded) AccountsState.Loaded(change(it.value)) else it }

    private companion object {
        const val KEEP_MS = 60_000L
    }
}

/** The answer of an account request, with the refusals the three providers share told apart. */
internal fun <R, T> WsResult<R>.toResult(provider: AccountProvider, value: (R) -> T): AccountResult<T> {
    okOrNull()?.let { return AccountResult.Done(value(it)) }
    val error = errOrNull()
    return when (error?.code?.value) {
        "forbidden" -> AccountResult.ViewOnly
        "${provider.wire}_account_signed_out" -> AccountResult.SignedOut(error?.message.orEmpty())
        else -> AccountResult.Failed(error?.code?.value, failureText())
    }
}
