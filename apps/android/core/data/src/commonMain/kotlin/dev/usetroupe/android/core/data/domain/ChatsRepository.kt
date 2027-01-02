package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.composer.promptTitleText
import dev.usetroupe.android.core.data.epochMillis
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
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onCompletion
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
    /** Lives in no project: a quick chat, or a crew member's home chat, which opens the same way (`no-project-chat.ts`). */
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
    /** The chat whose agent started this one (`start_chat`). */
    val startedBy: SessionId? = null,
    /** Set on a pinned chat; pinned chats list by this key, then by id ([ChatPlace.pinKey]). */
    val pinKey: String? = null,
    /** When the chat was archived, epoch millis. */
    val archivedAt: Long? = null,
) {
    val pinned: Boolean get() = pinKey != null

    /** Out of every list and count, like on the desktop; search finds it. */
    val archived: Boolean get() = archivedAt != null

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

/** How many marks [ChatsRepository.markAllRead] leaves waiting, so the rest of the app keeps its room. */
private const val MARKS_AT_ONCE = 16

/** The outcome of [ChatsRepository.markRead]. */
sealed interface MarkReadResult {
    data object Marked : MarkReadResult

    /** The host has no turn end for the chat, so there is nothing to mark. */
    data object NoMarker : MarkReadResult

    data class Failed(val code: String?, val message: String?) : MarkReadResult
}

/** What [ChatsRepository.markAllRead] left: the chats the computer did not mark. */
data class MarkAllReadResult(val marked: Int, val failed: List<SessionId>)

/**
 * The chat index: `chat_history` (ids only in a delta, so a delta refetches the list) joined with
 * `chat_activity` (busy / needs-you / unread per chat). One repository serves every project;
 * [chatsOf] only filters, so switching project never re-subscribes the connection. [places] adds
 * each chat's pin and archive mark, which every device of the computer shares.
 */
class ChatsRepository(
    private val link: HostLink,
    scope: CoroutineScope,
    private val places: SidebarLayoutRepository? = null,
    private val clock: () -> Long = ::epochMillis,
) {
    private val sessions = MutableStateFlow<Map<String, PersistedSessionSummary>>(emptyMap())
    private val activity = MutableStateFlow<Map<String, ChatActivityRecord>>(emptyMap())
    private val historyLoaded = MutableStateFlow(false)
    private val activityStates = MutableStateFlow(0)
    private val _busyChats = MutableStateFlow<Set<String>?>(null)

    /** The chats something works on, by the `chat_activity` watch; null until its first state, or on a host without it. */
    val busyChats: StateFlow<Set<String>?> = _busyChats

    private val _workStarts = MutableStateFlow(0)

    /** Counts up when a chat starts to work. [busyChats] does not show it when that chat ended just before. */
    val workStarts: StateFlow<Int> = _workStarts

    /** The chats are known, from the host or from what this phone kept: an empty [chats] now means no chats, not "not yet". */
    val loaded: StateFlow<Boolean> = historyLoaded

    private val historyAnswered = MutableStateFlow(false)
    private val activityAnswered = MutableStateFlow(false)

    /** The host itself said which chats there are and what they do. Until then [chats] is what this phone kept. */
    val live: StateFlow<Boolean> = combine(historyAnswered, activityAnswered) { history, activity -> history && activity }
        .stateIn(scope, SharingStarted.Eagerly, false)

    private val _complete = MutableStateFlow(false)

    /** The last list came from a host that keeps its chats ([HostLink.keepsChats]). Only such a list says that a chat is gone. */
    val complete: StateFlow<Boolean> = _complete

    /** The index as the host gave it; null before it did. */
    internal val index: Flow<List<PersistedSessionSummary>?> =
        combine(sessions, historyAnswered) { index, answered -> index.values.toList().takeIf { answered } }

    /** Shows what this phone kept of the index, unless the host was faster. */
    internal fun seed(kept: List<PersistedSessionSummary>) {
        if (historyLoaded.value || kept.isEmpty()) return
        sessions.value = kept.associateBy { it.sessionId.value }
        historyLoaded.value = true
    }

    /**
     * Every chat, newest activity first, one row per switch chain ([SwitchChain.foldChains]).
     * Archived ones too, since an open chat finds its row here: a list leaves [ChatSummary.archived] out.
     */
    val chats: StateFlow<List<ChatSummary>> =
        combine(sessions, activity, places?.layout ?: flowOf(SidebarLayout())) { index, records, layout -> build(index, records, layout) }
            .stateIn(scope, SharingStarted.Eagerly, emptyList())

    /** True when no chat can be pinned or archived yet ([SidebarLayoutRepository.noLayoutYet]). */
    val noLayoutYet: StateFlow<Boolean> = places?.noLayoutYet ?: MutableStateFlow(false)

    /** True when this app is too old to pin or archive on this computer ([SidebarLayoutRepository.isNewer]). */
    val newerLayout: StateFlow<Boolean> = places?.isNewer ?: MutableStateFlow(false)

    init {
        scope.launch {
            link.watch(WsWatchName.ChatHistory)
                .catch { failure -> DataLog.warn("chat_history watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.ChatHistoryState -> {
                            _complete.value = link.keepsChats
                            sessions.value = update.sessions.associateBy { it.sessionId.value }
                            historyLoaded.value = true
                            historyAnswered.value = true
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
                // An older host does not have it: then the index is all there is to wait for.
                .onCompletion { activityAnswered.value = true }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.ChatActivity -> {
                            activity.value = update.state.sessions
                            activityStates.update { it + 1 }
                            activityAnswered.value = true
                            val busy = update.state.sessions.filterValues { it.busy }.keys
                            _busyChats.value = busy
                            if (busy.isNotEmpty()) _workStarts.update { it + 1 }
                        }
                        is WatchUpdate.ChatActivityChanged -> {
                            val delta = update.delta
                            activity.update { it + (delta.sessionId.value to delta.record) }
                            if (delta.busy && _busyChats.value?.contains(delta.sessionId.value) == false) _workStarts.update { it + 1 }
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
            _complete.value = link.keepsChats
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
        listed { it.projectId == projectId && !it.quick }

    /** Chats that live in no project ([ChatSummary.quick]), newest first. */
    val quickChats: Flow<List<ChatSummary>>
        get() = listed { it.quick }

    /** Chats with no project that are not quick: the drawer's "Older chats". */
    val unfiledChats: Flow<List<ChatSummary>>
        get() = listed { it.legacy }

    private fun listed(keep: (ChatSummary) -> Boolean): Flow<List<ChatSummary>> =
        chats.map { list -> list.filter { !it.archived && keep(it) } }

    /** One chat's row, or null when the index does not list it. */
    fun chat(sessionId: SessionId): Flow<ChatSummary?> =
        chats.map { list -> list.firstOrNull { it.id == sessionId } }

    /**
     * Clears the unread marker for [sessionId] with the host's `turnEnd` (idempotent and
     * monotonic, and a view-only device may send it: protocol.md §3.2). The card is shown until
     * the host echoes `unread: false`, but the local flag clears now so the row does not stay
     * bold when the activity watch is unavailable.
     */
    suspend fun markRead(sessionId: SessionId): MarkReadResult =
        activity.value[sessionId.value]?.turnEnd?.let { markReadTo(sessionId, it) } ?: MarkReadResult.NoMarker

    private suspend fun markReadTo(sessionId: SessionId, end: ChatTurnEnd): MarkReadResult {
        val reply = link.request(WsMethods.MarkChatRead, ChatReadMark(sessionId, end.seq, end.logEpoch))
        if (reply.okOrNull() != null) {
            activity.update { records ->
                // A turn that ended while the answer was out is unread again.
                val record = records[sessionId.value]?.takeIf { it.turnEnd == end } ?: return@update records
                records + (sessionId.value to record.copy(unread = false))
            }
            return MarkReadResult.Marked
        }
        val error = reply.errOrNull()
        return MarkReadResult.Failed(error?.code?.value, error?.message ?: reply.failureText())
    }

    /**
     * [markRead] for the unread ones of [sessionIds], each up to the turn it had when this was called: one that
     * ends meanwhile stays unread. The host takes one chat at a time, and refuses a connection's requests past
     * 256 waiting ones (`ws/relay/executor.rs` `MAX_INFLIGHT_REQUESTS`). After a mark that got no answer the
     * rest is not tried: without a connection each would wait out its own reply budget.
     */
    suspend fun markAllRead(sessionIds: Collection<SessionId>): MarkAllReadResult = coroutineScope {
        val ends = sessionIds.distinct().mapNotNull { id ->
            activity.value[id.value]?.takeIf { it.unread }?.turnEnd?.let { id to it }
        }
        val marked = mutableSetOf<SessionId>()
        for (group in ends.chunked(MARKS_AT_ONCE)) {
            val results = group.map { (id, end) -> async { id to markReadTo(id, end) } }.awaitAll()
            marked += results.filter { it.second == MarkReadResult.Marked }.map { it.first }
            if (results.any { (_, result) -> result is MarkReadResult.Failed && result.code == null }) break
        }
        MarkAllReadResult(marked = marked.size, failed = ends.map { it.first }.filterNot { it in marked })
    }

    /** Pins the chat at the end of its project's pinned chats, or takes the pin away, for every device. */
    suspend fun setPinned(sessionId: SessionId, pinned: Boolean): PlaceResult = place(sessionId) { row, id ->
        if (!pinned) return@place SidebarOp.Unpin(id)
        val block = chats.value.filter { !it.archived && it.projectId == row?.projectId && it.quick == row?.quick }
        SidebarOp.Pin(id, after = block.mapNotNull { it.pinKey }.maxOrNull())
    }

    /** Takes the chat out of the lists of every device, or brings it back to its place. */
    suspend fun setArchived(sessionId: SessionId, archived: Boolean): PlaceResult = place(sessionId) { _, id ->
        if (archived) SidebarOp.Archive(id, clock()) else SidebarOp.Restore(id)
    }

    private suspend fun place(sessionId: SessionId, op: (row: ChatSummary?, entryId: String) -> SidebarOp): PlaceResult {
        val places = places ?: return PlaceResult.Failed(null, null)
        val row = chats.value.firstOrNull { it.id == sessionId || sessionId in it.chainIds }
        return places.apply(op(row, row?.let(places.layout.value::entryId) ?: sessionId.value))
    }

    /** Emits now, and again each time a turn ends in [folder] or the host sends its whole activity again. */
    internal fun turnEndsIn(folder: String): Flow<Any> = combine(chats, activityStates) { list, states ->
        states to list.filter { (it.worktreePath ?: it.cwd).isIn(folder) }.mapNotNull { it.turnEnd }.toSet()
    }.distinctUntilChanged()

    private fun String.isIn(folder: String): Boolean = this == folder || startsWith("${folder.trimEnd('/')}/")

    /** The chat's activity record as the watch has it, for a caller that needs `turnEnd` alone. */
    fun activityOf(sessionId: SessionId): ChatActivityRecord? = activity.value[sessionId.value]

    private fun build(
        index: Map<String, PersistedSessionSummary>,
        activity: Map<String, ChatActivityRecord>,
        layout: SidebarLayout,
    ): List<ChatSummary> = SwitchChain.foldChains(rows(index, activity))
        .map { row -> layout.chats[layout.entryId(row)]?.let { row.copy(pinKey = it.pinKey, archivedAt = it.archivedAt) } ?: row }
        .sortedWith(compareByDescending<ChatSummary> { it.updatedAt }.thenBy { it.id.value })

    private fun rows(
        index: Map<String, PersistedSessionSummary>,
        activity: Map<String, ChatActivityRecord>,
    ): List<ChatSummary> = index.values.map { entry ->
        val record = activity[entry.sessionId.value]
        val quick = entry.kind != null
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
            startedBy = entry.startedBy?.let(::SessionId),
        )
    }
}
