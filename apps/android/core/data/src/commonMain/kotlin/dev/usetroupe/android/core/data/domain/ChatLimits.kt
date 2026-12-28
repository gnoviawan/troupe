package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AccountId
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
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
    /**
     * The account that ran out. It stays the same for this stop, also when the chat was put on another
     * account since. Null until that is known, and then there are no [alternatives].
     */
    val account: Account?,
    /** "5-hour", "weekly", "Opus weekly"; null when nothing names the window. */
    val window: String?,
    /** Epoch ms; null when nobody said. */
    val resetsAt: Long?,
    /** The accounts [AccountMoves.goOn] can take, best first; one it did not get the chat to yet comes before all. */
    val alternatives: List<Account> = emptyList(),
    /** Epoch ms at which the computer sends the chat on by itself, when that was asked for. */
    val resumeAt: Long? = null,
    /** A usage read since then shows room, as for a chat that stopped yesterday. */
    val roomAgain: Boolean = false,
    /** The message that ran into it: tells this stop from the chat's next one. */
    val prompt: String? = null,
) {
    /** The same account can go on. */
    fun over(nowMs: Long): Boolean = roomAgain || (resetsAt != null && resetsAt <= nowMs)
}

/** One stop of a chat: [prompt] is the key of the last message the user sent before it. */
internal data class ChatStop(val chat: SessionId, val prompt: String?)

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
 * The reset, where none of these names it, comes from the account's usage window. What was heard and
 * which account ran out belong to one [ChatStop], so the next message leaves them behind, also one
 * that arrives in a snapshot and not as an event.
 */
class ChatLimits(
    private val transcripts: TranscriptRepository,
    private val chats: ChatsRepository,
    private val agents: AgentsRepository,
    private val accounts: AccountsRepository,
    scope: CoroutineScope,
    private val clock: () -> Long,
) {
    /** What only the live stream says about one stop. */
    private data class Heard(
        val claude: PlanRateLimit? = null,
        val resetsAt: Long? = null,
        val resumeAt: Long? = null,
    )

    private val heard = MutableStateFlow<Map<ChatStop, Heard>>(emptyMap())

    /** The account that ran out, noted once per stop: the chat's own choice changes while it moves. */
    private val ranOut = MutableStateFlow<Map<ChatStop, AccountId>>(emptyMap())

    init {
        scope.launch { transcripts.liveEvents.collect { hear(ChatStop(it.chatId, promptOf(it.chatId, it.seq)), it.event) } }
    }

    /**
     * [chat]'s limit while it is stopped at one, else null. [chat] has to be open. A limit that shows up
     * here reads the accounts again, so the account, the reset and the alternatives follow by themselves.
     */
    @OptIn(ExperimentalCoroutinesApi::class)
    fun of(chat: SessionId): Flow<ChatLimit?> {
        val transcript = transcripts.observe(chat) ?: return flowOf(null)
        return combine(transcript, heard, chats.chats) { model, live, rows ->
            if (!isUsageLimit(model.lastError) && live.keys.none { it.chat == chat }) return@combine null
            val prompt = model.prompt()
            val at = ChatStop(chat, prompt?.key)
            if (!isUsageLimit(model.lastError) && (live[at]?.claude == null || model.endedWell(prompt))) return@combine null
            val row = rows.firstOrNull { it.id == chat }
            Stop(at, prompt?.atMs?.takeIf { it > 0 }, model.lastError, live[at] ?: Heard(), AccountProvider.forConfig(row?.agentConfigId), row?.projectId)
        }.distinctUntilChanged().flatMapLatest { stop ->
            when {
                stop == null -> flowOf(null)
                stop.provider == null -> flowOf(limitOf(stop, null, null, usageIsNew = false))
                else -> withAccounts(stop, stop.provider)
            }
        }.distinctUntilChanged()
    }

    private fun withAccounts(stop: Stop, provider: AccountProvider): Flow<ChatLimit> = channelFlow {
        val usageIsNew = MutableStateFlow(false)
        launch { usageIsNew.value = readAccounts(stop, provider) }
        combine(accounts.state(provider), ranOut.map { it[stop.at] }, usageIsNew, ::Triple).collectLatest { (state, out, new) ->
            val loaded = (state as? AccountsState.Loaded)?.value
            var now = clock()
            send(limitOf(stop, loaded, out, new))
            // An account that is full now can be gone on with once its window starts again.
            for (reset in loaded?.accounts.orEmpty().flatMap { it.windows }.mapNotNull { it.resetsAt }.filter { it > now }.distinct().sorted()) {
                delay(reset - now)
                now = reset
                send(limitOf(stop, loaded, out, new))
            }
        }
    }

    private data class Stop(
        val at: ChatStop,
        /** When its message was sent, epoch ms. */
        val sentAt: Long?,
        val error: TranscriptError?,
        val heard: Heard,
        val provider: AccountProvider?,
        val project: ProjectId?,
    ) {
        val window: String? = limitName(heard.claude?.kind) ?: windowIn(error?.message)
    }

    /** Reads the accounts and their usage, and notes who ran out. False when the usage did not arrive. */
    private suspend fun readAccounts(stop: Stop, provider: AccountProvider): Boolean {
        val first = accounts.list(provider, fresh = true)
        val listed = first as? AccountsState.Loaded ?: accounts.state(provider).filterIsInstance<AccountsState.Loaded>().first()
        val isNew = accounts.readUsage(provider, fresh = true)
        // The choices as of the first read, with the usage of the second.
        val account = whoRanOut(stop, listed.value, accounts.loaded(provider).takeIf { isNew })
        if (account != null) ranOut.update { if (stop.at in it) it else it + (stop.at to account) }
        return isNew
    }

    /**
     * The account the chat's agent runs on, when this phone knows it from a move that stopped half way.
     * The host does not say, only which one the chat would start on now. That is another one when the
     * choice changed after the agent started, or while another phone moves the chat. The usage gives
     * that away: an account with room did not run out, and one whose full window was already open when
     * the message was sent did.
     */
    private fun whoRanOut(stop: Stop, choices: ProviderAccounts, usage: ProviderAccounts?): AccountId? {
        agents.agentFor(stop.at.chat)?.let { agents.accountOf(it.id) }?.let { return it }
        val chosen = choices.accountFor(stop.project, stop.at.chat)?.id ?: return null
        if (usage?.find(chosen)?.hasRoom(stop) != true) return chosen
        val out = usage.accounts.filter { it.wasFullAt(stop) }
        return when {
            out.size == 1 -> out.single().id
            // One of several, or maybe put there by a move that still runs: no second one from here.
            out.isNotEmpty() || choices.ownAccountOf(stop.at.chat) != null -> null
            else -> chosen
        }
    }

    private fun limitOf(stop: Stop, accounts: ProviderAccounts?, out: AccountId?, usageIsNew: Boolean): ChatLimit {
        val now = clock()
        val account = accounts?.find(out)
        val chosen = accounts?.accountFor(stop.project, stop.at.chat)
        val full = account?.full(stop)
        val told = stop.heard.claude?.resetsAt?.let { it * 1000 } ?: stop.heard.resetsAt
        return ChatLimit(
            provider = stop.provider,
            account = account,
            window = stop.window ?: full?.name,
            resetsAt = told ?: full?.resetsAt,
            // `set_chat_*_account` names the chat's project, so a chat without one stays where it is.
            alternatives = if (stop.project == null || accounts == null || account == null) {
                emptyList()
            } else {
                accounts.alternatives(account.id, now).sortedByDescending { it.id == chosen?.id }
            },
            resumeAt = stop.heard.resumeAt,
            roomAgain = usageIsNew && told == null && hasRoomAgain(stop, accounts, account, chosen),
            prompt = stop.at.prompt,
        )
    }

    /** The windows that can have caused [stop]: the one it names, else all. */
    private fun Account.windowsOf(stop: Stop): List<UsageWindow> = if (stop.window == null) windows else windows.filter { it.name == stop.window }

    private fun Account.full(stop: Stop): UsageWindow? =
        windowsOf(stop).filter { it.openAt(clock()) && it.level != UsageLevel.Normal }.maxByOrNull { it.percentUsed }

    /** [wasFullAt], also when nothing says when the message was sent or when the window started. */
    private fun Account.mayHaveRunOut(stop: Stop): Boolean {
        val full = full(stop) ?: return false
        val started = full.startedAt
        return stop.sentAt == null || started == null || stop.sentAt >= started
    }

    private fun Account.wasFullAt(stop: Stop): Boolean {
        val started = full(stop)?.startedAt ?: return false
        return stop.sentAt != null && stop.sentAt >= started
    }

    /** Without a name, an account that is still full may be the one that ran out. */
    private fun hasRoomAgain(stop: Stop, accounts: ProviderAccounts?, out: Account?, chosen: Account?): Boolean =
        if (out != null) out.hasRoom(stop) else chosen?.hasRoom(stop) == true && accounts?.accounts.orEmpty().none { it.mayHaveRunOut(stop) }

    /** Its usage was read and none of the windows is full, or all of them started again. */
    private fun Account.hasRoom(stop: Stop): Boolean = windowsOf(stop).isNotEmpty() && full(stop) == null

    /** When the computer sends the chat of [stop] on by itself, if this phone heard it promise that. */
    internal fun resumeAt(stop: ChatStop): Long? = heard.value[stop]?.resumeAt

    /** A message came after [stop]. Not known, so false, while the chat is not open here. */
    internal fun isPast(stop: ChatStop): Boolean = promptOf(stop.chat, Long.MAX_VALUE).let { it != null && it != stop.prompt }

    private fun promptOf(chat: SessionId, seq: Long): String? = transcripts.observe(chat)?.value?.prompt(seq)?.key

    private fun hear(stop: ChatStop, event: SessionEvent) {
        when (event) {
            is SessionEvent.PromptCompleted -> if (event.error == null && event.stopReason == StopReason.EndTurn) forget(stop)
            is SessionEvent.AgentError -> antigravityReset(event.data)?.let { at -> change(stop) { it.copy(resetsAt = at) } }
            else -> hearByName(stop, event)
        }
    }

    /** Read by wire name, whether or not the event has a type of its own in [SessionEvent]. */
    private fun hearByName(stop: ChatStop, event: SessionEvent) {
        val name = event.type.value
        if (name == "usage_update") {
            val update = event.read(PlanLimitUpdate.serializer()) ?: return
            if (update.limitReached != null || update.rateLimit != null) change(stop) { it.copy(claude = update.limitReached) }
        } else if (name.endsWith("_limit_action")) {
            val action = event.read(LimitAction.serializer()) ?: return
            when (action.action) {
                "resume_scheduled" -> change(stop) { it.copy(resumeAt = action.at) }
                "resume_cancelled" -> change(stop) { it.copy(resumeAt = null) }
                "switched", "resumed" -> forget(stop)
            }
        }
    }

    private fun <T> SessionEvent.read(serializer: KSerializer<T>): T? =
        runCatching { TroupeJson.decodeFromJsonElement(serializer, SessionEvents.encode(this)) }.getOrNull()

    private fun change(stop: ChatStop, edit: (Heard) -> Heard) = heard.update { all ->
        all.filterKeys { it.chat != stop.chat } + (stop to edit(all[stop] ?: Heard()))
    }

    private fun forget(stop: ChatStop) = heard.update { it - stop }
}

/** The last message the user sent, as of [seq]. */
private fun TranscriptModel.prompt(seq: Long = Long.MAX_VALUE): TranscriptItem.UserMessage? =
    items.lastOrNull { it is TranscriptItem.UserMessage && !it.spliced && it.seq <= seq } as TranscriptItem.UserMessage?

/** The turn of [prompt] is over without an error or a stop, as a snapshot shows it. */
private fun TranscriptModel.endedWell(prompt: TranscriptItem.UserMessage?): Boolean =
    prompt?.turnId?.let { it in completedTurns } == true && lastError == null && !stopped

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
