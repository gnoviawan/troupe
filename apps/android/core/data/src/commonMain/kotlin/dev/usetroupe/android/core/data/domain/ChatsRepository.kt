package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.composer.promptTitleText
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChatActivityRecord
import dev.usetroupe.android.core.model.ChatReadMark
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.PersistedSessionSummary
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TitleSource
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** What a chat row shows (`components/sidebar/project-chat-row.tsx:93-115`), in precedence order. */
enum class ChatActivity { Idle, Running, NeedsYou, Unread, Failed }

/** One chat as the drawer lists it: the host index entry plus its live activity. */
data class ChatSummary(
    val id: SessionId,
    val projectId: ProjectId?,
    val title: String,
    val titleSource: TitleSource? = null,
    val createdAt: Long,
    /** `lastActivityAt`: the "updated" time. */
    val updatedAt: Long,
    val cwd: String,
    val status: PersistedSessionStatus,
    /** A turn is open or the agent works outside one (a `chat_activity` record's `busy`). */
    val busy: Boolean = false,
    /** A permission, question or elicitation waits. */
    val needsYou: Boolean = false,
    val unread: Boolean = false,
    /** Pass to [ChatsRepository.markRead] when the newest turn end is on screen. */
    val turnEnd: ChatTurnEnd? = null,
    /** `"quick"`: started without a project. */
    val quick: Boolean = false,
    /** No project and not quick: the drawer's "Older chats" group. */
    val legacy: Boolean = false,
    val resumeEligible: Boolean = true,
    val messageCount: Long = 0,
    val lastSeq: Long = 0,
    val logEpoch: String? = null,
    /** `config:<configId>`: the stored agent config to spawn when reopening. */
    val stableAgentNamespace: String? = null,
    /** The live agent at last record; may be stale. `list_agents` `ownsSession` is authoritative. */
    val runtimeAgentId: AgentId? = null,
    val modelId: String? = null,
    val modelName: String? = null,
    val continuedFrom: SessionId? = null,
    /** The chat's own git worktree (`PersistedSessionSummary.worktreePath`); null in the project folder. */
    val worktreePath: String? = null,
    /** The worktree's branch, when the host recorded it (`worktreeBranch`). */
    val worktreeBranch: String? = null,
    /**
     * The sessions this row stands for, oldest first, when it folds a switch chain
     * ([SwitchChain.foldChains]); empty for a chat that never switched agents.
     */
    val chainIds: List<SessionId> = emptyList(),
) {
    /** What the UI shows when the agent never named the chat. */
    val displayTitle: String get() = promptTitleText(title).ifBlank { DEFAULT_TITLE }

    /**
     * The drawer's status chip: needs input beats running, then unread, and a closed-with-error
     * chat shows failed (`chatSubtitleLabel` in the shell).
     */
    val activity: ChatActivity
        get() = when {
            needsYou -> ChatActivity.NeedsYou
            busy -> ChatActivity.Running
            unread -> ChatActivity.Unread
            status == PersistedSessionStatus.Error -> ChatActivity.Failed
            else -> ChatActivity.Idle
        }

    /** The stored agent config this chat reopens with, from `config:<configId>`. */
    val agentConfigId: String? get() = configIdFromNamespace(stableAgentNamespace)

    companion object {
        const val DEFAULT_TITLE: String = "Agent Chat"
    }
}

/** `config:<configId>` -> `<configId>`; anything else has no stored agent config. */
fun configIdFromNamespace(namespace: String?): String? {
    if (namespace == null || !namespace.startsWith(CONFIG_NAMESPACE_PREFIX)) return null
    return namespace.removePrefix(CONFIG_NAMESPACE_PREFIX).ifBlank { null }
}

/** The `stableAgentNamespace` prefix the host writes for a stored agent config. */
const val CONFIG_NAMESPACE_PREFIX: String = "config:"

/** The outcome of [ChatsRepository.markRead]. */
sealed interface MarkReadResult {
    data object Marked : MarkReadResult

    /** The host has no turn end for the chat, so there is nothing to mark. */
    data object NoMarker : MarkReadResult

    data class Failed(val code: String?, val message: String?) : MarkReadResult
}

/**
 * The chat index: `chat_history` (ids only in a delta, so a delta refetches the list) joined with
 * `chat_activity` (busy / needs-you / unread per chat). One repository serves every project;
 * [chatsOf] only filters, so switching project never re-subscribes the connection.
 */
class ChatsRepository(
    private val link: HostLink,
    scope: CoroutineScope,
) {
    private val sessions = MutableStateFlow<Map<String, PersistedSessionSummary>>(emptyMap())
    private val activity = MutableStateFlow<Map<String, ChatActivityRecord>>(emptyMap())
    private val historyLoaded = MutableStateFlow(false)
    private val _busyChats = MutableStateFlow<Set<String>?>(null)

    /** The chats something works on, by the `chat_activity` watch; null until its first state, or on a host without it. */
    val busyChats: StateFlow<Set<String>?> = _busyChats

    /** The first `chat_history` state arrived: an empty [chats] now means no chats, not "not yet". */
    val loaded: StateFlow<Boolean> = historyLoaded

    /** Every chat, newest activity first, one row per switch chain ([SwitchChain.foldChains]). */
    val chats: StateFlow<List<ChatSummary>> =
        combine(sessions, activity) { index, records -> build(index, records) }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())

    init {
        scope.launch {
            link.watch(WsWatchName.ChatHistory)
                .catch { failure -> DataLog.warn("chat_history watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.ChatHistoryState -> {
                            sessions.value = update.sessions.associateBy { it.sessionId.value }
                            historyLoaded.value = true
                        }
                        // Ids only: refetch the index (protocol.md §3.2, `loadSessionIndex`).
                        is WatchUpdate.ChatHistoryChanged -> refresh()
                        is WatchUpdate.Malformed -> DataLog.warn("chat_history frame did not decode: ${update.reason}")
                        else -> Unit
                    }
                }
        }
        scope.launch {
            link.watch(WsWatchName.ChatActivity)
                .catch { failure -> DataLog.warn("chat_activity watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.ChatActivity -> {
                            activity.value = update.state.sessions
                            _busyChats.value = update.state.sessions.filterValues { it.busy }.keys
                        }
                        is WatchUpdate.ChatActivityChanged -> {
                            val delta = update.delta
                            activity.value = activity.value + (delta.sessionId.value to delta.record)
                            _busyChats.update { busy -> if (delta.busy) busy?.plus(delta.sessionId.value) else busy?.minus(delta.sessionId.value) }
                        }
                        is WatchUpdate.Malformed -> DataLog.warn("chat_activity frame did not decode: ${update.reason}")
                        else -> Unit
                    }
                }
        }
        scope.launch { refresh() }
    }

    /**
     * Refetches the index with `list_persisted_sessions`. Also the fallback when the host's
     * `chat_history` watch is `unsupported` in `live_only` history mode (protocol.md §3.2).
     */
    suspend fun refresh() {
        val reply = link.request(WsMethods.ListPersistedSessions, Empty)
        val list = reply.okOrNull()
        if (list != null) {
            sessions.value = list.associateBy { it.sessionId.value }
        } else {
            DataLog.warn("list_persisted_sessions failed: ${reply.failureLabel()}")
        }
    }

    /**
     * Shows [title] for [sessionId] at once (`setChatTitle`, `lib/chat-rename.ts`). The next index
     * read replaces it with what the host stored.
     */
    fun showTitle(sessionId: SessionId, title: String, source: TitleSource?) {
        sessions.update { index ->
            val entry = index[sessionId.value] ?: return@update index
            index + (sessionId.value to entry.copy(title = title, titleSource = source))
        }
    }

    /** Drops a chat the host has deleted, before its `chat_history` delta arrives. */
    fun forget(sessionId: SessionId) {
        sessions.update { it - sessionId.value }
        activity.update { it - sessionId.value }
    }

    /** The chats of one project, newest first; quick and unfiled chats are [quickChats] and [unfiledChats]. */
    fun chatsOf(projectId: ProjectId): Flow<List<ChatSummary>> =
        chats.map { list -> list.filter { it.projectId == projectId && !it.quick } }

    /** Chats started without a project (`kind: "quick"`), newest first. */
    val quickChats: Flow<List<ChatSummary>>
        get() = chats.map { list -> list.filter { it.quick } }

    /** Chats with no project that are not quick: the drawer's "Older chats". */
    val unfiledChats: Flow<List<ChatSummary>>
        get() = chats.map { list -> list.filter { it.legacy } }

    /** One chat's row, or null when the index does not list it. */
    fun chat(sessionId: SessionId): Flow<ChatSummary?> =
        chats.map { list -> list.firstOrNull { it.id == sessionId } }

    /**
     * Clears the unread marker for [sessionId] with the host's `turnEnd` (idempotent and
     * monotonic, and a view-only device may send it: protocol.md §3.2). The card is shown until
     * the host echoes `unread: false`, but the local flag clears now so the row does not stay
     * bold when the activity watch is unavailable.
     */
    suspend fun markRead(sessionId: SessionId): MarkReadResult {
        val record = activity.value[sessionId.value] ?: return MarkReadResult.NoMarker
        val end = record.turnEnd ?: return MarkReadResult.NoMarker
        val reply = link.request(WsMethods.MarkChatRead, ChatReadMark(sessionId, end.seq, end.logEpoch))
        if (reply.okOrNull() != null) {
            activity.value = activity.value + (sessionId.value to record.copy(unread = false))
            return MarkReadResult.Marked
        }
        val error = reply.errOrNull()
        return MarkReadResult.Failed(error?.code?.value, error?.message ?: reply.failureText())
    }

    /** The chat's activity record as the watch has it, for a caller that needs `turnEnd` alone. */
    fun activityOf(sessionId: SessionId): ChatActivityRecord? = activity.value[sessionId.value]

    private fun build(
        index: Map<String, PersistedSessionSummary>,
        activity: Map<String, ChatActivityRecord>,
    ): List<ChatSummary> = SwitchChain.foldChains(rows(index, activity))
        .sortedWith(compareByDescending<ChatSummary> { it.updatedAt }.thenBy { it.id.value })

    private fun rows(
        index: Map<String, PersistedSessionSummary>,
        activity: Map<String, ChatActivityRecord>,
    ): List<ChatSummary> = index.values.map { entry ->
        val record = activity[entry.sessionId.value]
        val quick = entry.kind == KIND_QUICK
        ChatSummary(
            id = entry.sessionId,
            projectId = entry.projectId,
            title = entry.title.orEmpty(),
            titleSource = entry.titleSource,
            createdAt = entry.createdAt,
            updatedAt = entry.lastActivityAt,
            cwd = entry.cwd,
            status = entry.status,
            busy = record?.busy == true,
            needsYou = record?.needsYou == true,
            unread = record?.unread == true,
            turnEnd = record?.turnEnd,
            quick = quick,
            legacy = entry.projectId == null && !quick,
            resumeEligible = entry.resumeEligible,
            messageCount = entry.messageCount,
            lastSeq = entry.lastSeq,
            logEpoch = entry.logEpoch,
            stableAgentNamespace = entry.stableAgentNamespace,
            runtimeAgentId = entry.runtimeAgentId,
            modelId = entry.modelId,
            modelName = entry.modelName,
            continuedFrom = entry.continuedFrom,
            worktreePath = entry.worktreePath,
            worktreeBranch = entry.worktreeBranch,
        )
    }

    private companion object {
        /** `PersistedSessionSummary.kind` for a chat started without a project. */
        const val KIND_QUICK: String = "quick"
    }
}
