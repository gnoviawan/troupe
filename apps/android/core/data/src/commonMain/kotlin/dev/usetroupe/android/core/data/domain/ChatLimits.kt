package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.LimitAction
import dev.usetroupe.android.core.model.PlanLimitUpdate
import dev.usetroupe.android.core.model.PlanRateLimit
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TroupeJson
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull

/** Why a chat stopped: its account is out of usage. */
data class ChatLimit(
    /** Null for an agent whose logins are no accounts here: then there is no other account to go on with. */
    val provider: AccountProvider?,
    /** The account that ran out; null until the accounts are read. */
    val account: Account?,
    /** "5-hour", "weekly", "Opus weekly"; null when nothing names the window. */
    val window: String?,
    /** Epoch ms; null when nobody said. */
    val resetsAt: Long?,
    /** The accounts [AccountMoves.goOn] can take, best first. */
    val alternatives: List<Account> = emptyList(),
    /** Epoch ms at which the computer sends the chat on by itself, when that was asked for. */
    val resumeAt: Long? = null,
    /** A usage read since then shows room, as for a chat that stopped yesterday. */
    val roomAgain: Boolean = false,
) {
    /** The same account can go on. */
    fun over(nowMs: Long): Boolean = roomAgain || (resetsAt != null && resetsAt <= nowMs)
}

/**
 * Tells whether a chat stopped at a usage limit, for which account, and until when, from what the
 * host types:
 * - `providerCode` of the failed turn, `provider_quota_exceeded` or `provider_session_limit`
 *   (`src-tauri/src/acp/provider_errors.rs`). It is also in the chat's history.
 * - `usage_update.limitReached`, Claude's window and its reset (`src-tauri/src/acp/events.rs`
 *   `UsageUpdateEvent`). It can come while the turn still hangs.
 * - `agent_error.data.resetsAt` of an Antigravity limit (`events.rs` `antigravity_plan_limit`).
 * - the `*_limit_action` events, for a continue the computer was asked to send later.
 *
 * The reset, where none of these names it, comes from the account's usage window. A new prompt, a turn
 * that ends well, or the computer moving the chat clears what was heard.
 */
class ChatLimits(
    private val transcripts: TranscriptRepository,
    private val chats: ChatsRepository,
    private val accounts: AccountsRepository,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
) {
    /** What only the live stream says about one chat's limit. */
    private data class Heard(
        val claude: PlanRateLimit? = null,
        val resetsAt: Long? = null,
        val resumeAt: Long? = null,
    )

    private val heard = MutableStateFlow<Map<String, Heard>>(emptyMap())

    init {
        scope.launch { transcripts.liveEvents.collect { hear(it.chatId, it.event) } }
    }

    /**
     * [chat]'s limit while it is stopped at one, else null. [chat] has to be open. A limit that shows up
     * here reads the accounts again, so the account, the reset and the alternatives follow by themselves.
     */
    @OptIn(ExperimentalCoroutinesApi::class)
    fun of(chat: SessionId): Flow<ChatLimit?> {
        val transcript = transcripts.observe(chat) ?: return flowOf(null)
        return combine(transcript.map { it.lastError }, heard.map { it[chat.value] }, chats.chats) { error, live, rows ->
            if (!isUsageLimit(error) && live?.claude == null) return@combine null
            val row = rows.firstOrNull { it.id == chat }
            Stop(chat, error, live ?: Heard(), AccountProvider.forConfig(row?.agentConfigId), row?.projectId)
        }.distinctUntilChanged().flatMapLatest { stop ->
            when {
                stop == null -> flowOf(null)
                stop.provider == null -> flowOf(limitOf(stop, null, usageIsNew = false))
                else -> withAccounts(stop, stop.provider)
            }
        }.distinctUntilChanged()
    }

    private fun withAccounts(stop: Stop, provider: AccountProvider): Flow<ChatLimit> {
        val usageIsNew = MutableStateFlow(false)
        return combine(accounts.state(provider), usageIsNew) { state, new -> limitOf(stop, (state as? AccountsState.Loaded)?.value, new) }
            .onStart { scope.launch { usageIsNew.value = accounts.loadUsage(provider) } }
    }

    private data class Stop(
        val chat: SessionId,
        val error: TranscriptError?,
        val heard: Heard,
        val provider: AccountProvider?,
        val project: ProjectId?,
    )

    private fun limitOf(stop: Stop, accounts: ProviderAccounts?, usageIsNew: Boolean): ChatLimit {
        val now = clock()
        val account = accounts?.accountFor(stop.project, stop.chat)
        val named = limitName(stop.heard.claude?.kind) ?: windowIn(stop.error?.message)
        // A reset only from the window the limit names; naming none, from the fullest one.
        val window = if (named != null) account?.windows?.firstOrNull { it.name == named } else account?.fullest(now)
        val full = window?.takeIf { it.openAt(now) && it.level != UsageLevel.Normal }
        val told = stop.heard.claude?.resetsAt?.let { it * 1000 } ?: stop.heard.resetsAt
        return ChatLimit(
            provider = stop.provider,
            account = account,
            window = named ?: full?.name,
            resetsAt = told ?: full?.resetsAt,
            roomAgain = usageIsNew && told == null && window != null && full == null,
            // `set_chat_*_account` names the chat's project, so a chat without one stays where it is.
            alternatives = if (stop.project == null) emptyList() else accounts?.alternatives(account?.id, now).orEmpty(),
            resumeAt = stop.heard.resumeAt,
        )
    }

    /** When the computer sends [chat] on by itself, if this phone heard it promise that. */
    internal fun resumeAt(chat: SessionId): Long? = heard.value[chat.value]?.resumeAt

    private fun hear(chat: SessionId, event: SessionEvent) {
        when (event) {
            is SessionEvent.UserPrompt -> forget(chat)
            is SessionEvent.PromptCompleted -> if (event.error == null && event.stopReason == StopReason.EndTurn) forget(chat)
            is SessionEvent.AgentError -> antigravityReset(event.data)?.let { at -> change(chat) { it.copy(resetsAt = at) } }
            else -> hearByName(chat, event)
        }
    }

    /** Read by wire name, whether or not the event has a type of its own in [SessionEvent]. */
    private fun hearByName(chat: SessionId, event: SessionEvent) {
        val name = event.type.value
        if (name == "usage_update") {
            val update = event.read(PlanLimitUpdate.serializer()) ?: return
            if (update.limitReached != null || update.rateLimit != null) change(chat) { it.copy(claude = update.limitReached) }
        } else if (name.endsWith("_limit_action")) {
            val action = event.read(LimitAction.serializer()) ?: return
            when (action.action) {
                "resume_scheduled" -> change(chat) { it.copy(resumeAt = action.at) }
                "resume_cancelled" -> change(chat) { it.copy(resumeAt = null) }
                "switched", "resumed" -> forget(chat)
            }
        }
    }

    private fun <T> SessionEvent.read(serializer: KSerializer<T>): T? =
        runCatching { TroupeJson.decodeFromJsonElement(serializer, SessionEvents.encode(this)) }.getOrNull()

    private fun change(chat: SessionId, edit: (Heard) -> Heard) = heard.update { it + (chat.value to edit(it[chat.value] ?: Heard())) }

    private fun forget(chat: SessionId) = heard.update { it - chat.value }
}

/** The failed turn ran out of usage, by the host's own code. */
fun isUsageLimit(error: TranscriptError?): Boolean =
    error?.providerCode == "provider_quota_exceeded" || error?.providerCode == "provider_session_limit"

/** The window a provider's message names (`apps/rune/crates/model/src/acp/agents.rs` `rejected_rate_limit`). */
private fun windowIn(message: String?): String? = when {
    message == null -> null
    message.contains("5-hour", ignoreCase = true) -> "5-hour"
    message.contains("weekly", ignoreCase = true) -> "weekly"
    else -> null
}

private fun antigravityReset(data: JsonElement?): Long? {
    val fields = data as? JsonObject ?: return null
    if ((fields["agent"] as? JsonPrimitive)?.contentOrNull != AccountProvider.Antigravity.wire) return null
    return (fields["resetsAt"] as? JsonPrimitive)?.longOrNull?.takeIf { it > 0 }
}
