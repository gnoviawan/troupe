package dev.usetroupe.android.drafts

import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.platform.logWarning
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.ui.backBefore
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import okio.IOException

/**
 * Keeps each composer's unsent message in [store]: a moment after the last change, or at once on
 * [flush]. An emptied draft leaves the store at once, so a sent message never comes back. Called on
 * the thread [scope] runs on.
 */
class DraftKeeper(
    private val store: DraftStore,
    private val scope: CoroutineScope,
    private val saveAfterMs: Long = SAVE_AFTER_MS,
    /** Keeps the message [id] from being sent to [hostId] by itself ([Outbox]); false when it is on its way. */
    drop: suspend (hostId: String, id: String) -> Boolean = { _, _ -> true },
    /** Where the chats a waiting message names are put into words. */
    compute: CoroutineDispatcher = Dispatchers.Default,
) {
    /** A draft and the computer it was typed for. */
    private data class Kept(val draft: ComposerDraft, val host: String?)

    /** What the store does not have yet. */
    private val waiting = LinkedHashMap<DraftKey, Kept>()
    private val saves = HashMap<DraftKey, Job>()

    /**
     * The drafts that could not be written, as on a full disk. While one of them has words, no other draft is
     * deleted: the words can have come from there, and then the disk still has them.
     */
    private val unwritten = HashSet<DraftKey>()

    private fun hasWords(key: DraftKey) = waiting[key]?.draft?.isBlank == false
    private val lock = Mutex()
    private val moves = Mutex()

    /** Each host's chats, once it listed them, and the ones it had and deleted. */
    private val listed = HashMap<String, Set<String>>()
    private val deleted = HashSet<DraftKey>()

    private val _rewritten = MutableSharedFlow<DraftKey>()

    /** A draft that was changed by something else than its composer. A composer that shows it reads it again. */
    val rewritten: SharedFlow<DraftKey> = _rewritten.asSharedFlow()

    private val _toHome = MutableStateFlow<Set<String>>(emptySet())

    /** The computers whose Home got words of a project that is gone, until somebody was told ([toldHome]). */
    val toHome: StateFlow<Set<String>> = _toHome.asStateFlow()

    fun toldHome(hostId: String) = _toHome.update { it - hostId }

    /** The messages between Send and their computer. */
    val outbox = Outbox(this, scope, drop, compute)

    /** [host] is the computer [key] does not name itself. */
    fun changed(key: DraftKey, draft: ComposerDraft, host: String? = null) {
        if (key in deleted) return
        waiting[key] = Kept(draft, key.hostId ?: host)
        save(key, if (draft.isBlank) 0 else saveAfterMs)
    }

    /** [changed], written at once. Everything asked for after it is written after it. */
    fun keep(key: DraftKey, draft: ComposerDraft, host: String? = null) {
        changed(key, draft, host)
        if (key in waiting) save(key, 0)
    }

    /** [keep], and waits until it is on the disk. */
    suspend fun kept(key: DraftKey, draft: ComposerDraft) {
        keep(key, draft)
        saves[key]?.join()
    }

    /**
     * Puts [message], which did not go out, back before what is typed there now. [host] as in [changed].
     * The same words are there once: the app can end after they were sent and before they left the field.
     * [behind]: after what is typed there.
     */
    suspend fun giveBack(key: DraftKey, message: ComposerDraft, host: String? = null, behind: Boolean = false) {
        val stored = load(key)
        // Typed while the disk was read: that counts.
        val typed = waiting[key]?.draft ?: stored ?: ComposerDraft()
        val both = when {
            typed.sameAs(message) -> typed
            behind -> typed.backBefore(message)
            else -> message.backBefore(typed)
        }
        keep(key, both, host)
        _rewritten.emit(key)
    }

    /** Puts [words], which were dictated for [key], behind what is typed there. [host] as in [changed]. */
    fun spoken(key: DraftKey, words: String, host: String? = null) {
        scope.launch {
            val stored = load(key)
            keep(key, (waiting[key]?.draft ?: stored ?: ComposerDraft()).dictatedBehind(words), host)
            _rewritten.emit(key)
        }
    }

    /** The messages of [hostId]'s chats that are on their way or waiting, the oldest first. */
    internal suspend fun sentTo(hostId: String): List<DraftKey.Sent> =
        (stored().keys + waiting.filterValues { !it.draft.isBlank }.keys).filterIsInstance<DraftKey.Sent>()
            .filter { it.hostId == hostId && waiting[it]?.draft?.isBlank != true }

    /** When [key] was written; null while it is on its way there. */
    internal suspend fun savedAt(key: DraftKey): Long? = lock.withLock { orNull { store.savedAt(key) } }

    /** The unsent message of [key], which leaves it. */
    suspend fun take(key: DraftKey): ComposerDraft {
        val draft = load(key) ?: return ComposerDraft()
        changed(key, ComposerDraft())
        _rewritten.emit(key)
        return draft
    }

    /**
     * Puts what waits under [from], the oldest first, before the unsent message of [to], and returns
     * what is there then. [to] is written before [from] goes, so the words outlive the app at any moment.
     */
    suspend fun move(from: Collection<DraftKey>, to: DraftKey): ComposerDraft = moves.withLock {
        val stored = (from + to).associateWith { load(it) }
        // Typed or sent while the disk was read: that counts.
        fun now(key: DraftKey) = waiting[key]?.draft ?: stored[key] ?: ComposerDraft()
        val moved = from.filterNot { now(it).isBlank }
        if (moved.isEmpty()) return@withLock now(to)
        val all = (moved + to).map(::now).reduce(ComposerDraft::backBefore)
        changed(to, all, moved.firstNotNullOfOrNull { it.hostId })
        save(to, 0)
        moved.forEach { changed(it, ComposerDraft()) }
        // Not waited for: the caller goes on with [all] before anything else is typed.
        scope.launch { _rewritten.emit(to) }
        all
    }

    /** The unsent message of [key], as it is now. */
    suspend fun load(key: DraftKey): ComposerDraft? {
        val stored = if (key in waiting) null else lock.withLock { orNull { store.read(key) } }
        return (waiting[key]?.draft ?: stored)?.takeUnless(ComposerDraft::isBlank)
    }

    /** The app leaves the screen, so it can be killed from now on. The job ends once every draft is on the disk, or could not be written. */
    fun flush(): Job {
        val keys = waiting.keys.toList()
        keys.forEach { save(it, 0) }
        return scope.launch {
            // Again: a later save takes the place of one, and one that goes well starts those that did not.
            do {
                val open = keys.mapNotNull { saves[it] }.filter { it.isActive }
                open.joinAll()
            } while (open.isNotEmpty())
        }
    }

    private fun save(key: DraftKey, afterMs: Long) {
        saves.remove(key)?.cancel()
        saves[key] = scope.launch {
            if (afterMs > 0) delay(afterMs)
            lock.withLock {
                val kept = waiting[key] ?: return@withLock
                val deletes = kept.draft.isBlank
                if (deletes && unwritten.any { it != key && hasWords(it) }) return@withLock
                // What does not succeed stays here for the next try.
                if (orNull { if (deletes) store.delete(key) else store.write(key, kept.draft, kept.host) } == null) {
                    if (!deletes) unwritten += key
                    return@withLock
                }
                if (waiting[key] === kept) waiting.remove(key)
                val again = when {
                    unwritten.remove(key) && unwritten.none(::hasWords) -> waiting.filterValues { it.draft.isBlank }.keys
                    deletes -> emptySet()
                    // There is room again.
                    else -> unwritten
                }
                again.toList().forEach { save(it, 0) }
            }
        }
    }

    /**
     * Drops the drafts typed for computers that are not in [saved] any more, and every draft when none
     * is left. The first list comes at the start of the app, and the old drafts go then too, after
     * [returnStarts].
     */
    fun followComputers(saved: Flow<Set<String>>) {
        scope.launch {
            returnStarts()
            saved.distinctUntilChanged().collect { hosts ->
                val typedFor = stored() + waiting.mapValues { it.value.host }
                for ((key, host) in typedFor) {
                    val stays = if (host == null) hosts.isNotEmpty() else host in hosts
                    if (stays) continue
                    changed(key, ComposerDraft())
                    _rewritten.emit(key)
                }
            }
        }
    }

    /**
     * What was sent or typed in new chats that never started goes to their projects. For the moment
     * the app or its window opens, when none is starting.
     */
    suspend fun returnStarts() {
        val stored = stored()
        stored[DraftKey.Home]?.let { host -> move(listOf(DraftKey.Home), DraftKey.HomeOn(host)) }
        stored.keys.filterIsInstance<DraftKey.Start>().filter { it !in waiting }
            .groupBy { it.target }
            .forEach { (project, starts) -> move(starts, project) }
    }

    /** The drafts of [hostId]'s projects that are not in [projects] any more go to its Home, where they can be opened. */
    private suspend fun returnFromGone(hostId: String, projects: Set<String>) {
        val kept = stored() + waiting.filterValues { !it.draft.isBlank }.mapValues { it.value.host }
        val gone = kept.filter { (key, host) -> host == hostId && key is DraftKey.Project && key.projectId !in projects }.keys
        if (gone.isEmpty()) return
        move(gone, DraftKey.HomeOn(hostId))
        gone.forEach { _rewritten.emit(it) }
        _toHome.update { it + hostId }
    }

    private suspend fun stored(): Map<DraftKey, String?> = lock.withLock { orNull { store.hosts() } }.orEmpty()

    /** Drops the drafts of the chats that [workspaces]' hosts no longer have. */
    @OptIn(ExperimentalCoroutinesApi::class, FlowPreview::class)
    fun follow(workspaces: Flow<HostWorkspace?>) {
        outbox.follow(workspaces)
        scope.launch {
            workspaces.filterNotNull().collectLatest { ws ->
                // The list this phone kept misses the newest ones. Only the computer's own says what is gone.
                ws.projects.filter { it.live }.map { all -> all.projects.mapTo(HashSet()) { it.id.value } }.distinctUntilChanged()
                    // A list that is still coming has not lost anything.
                    .debounce(LIST_SETTLED_MS)
                    .collect { returnFromGone(ws.hostId, it) }
            }
        }
        scope.launch {
            workspaces.filterNotNull().collectLatest { ws ->
                combine(ws.chats, ws.chatsLive, ws.chatsComplete) { chats, live, complete ->
                    if (live && complete) chats.flatMapTo(HashSet()) { chat -> chat.chainIds.map { it.value } + chat.id.value } else null
                }
                    .distinctUntilChanged()
                    // The list says that it is there a moment before it has the chats.
                    .debounce(LIST_SETTLED_MS)
                    .filterNotNull()
                    .collect { keepOnly(ws.hostId, it) }
            }
        }
    }

    private suspend fun keepOnly(hostId: String, chatIds: Set<String>) {
        val before = listed.put(hostId, chatIds)
        // A chat with a draft typed just now can be newer than the list.
        val stored = stored().keys
        val known = before ?: stored
            .mapNotNull { key -> (key as? DraftKey.Chat)?.takeIf { it.hostId == hostId && it !in waiting }?.chatId }
        chatIds.forEach { deleted -= DraftKey.Chat(hostId, it) }
        for (chatId in known - chatIds) {
            val key = DraftKey.Chat(hostId, chatId)
            changed(key, ComposerDraft())
            deleted += key
            outbox.forget(hostId, chatId, stored)
        }
    }

    private suspend fun <T : Any> orNull(call: suspend () -> T?): T? = try {
        call()
    } catch (e: IOException) {
        logWarning(TAG, "A draft could not be kept: ${e.message}")
        null
    }

    private companion object {
        const val TAG = "DraftKeeper"
        const val SAVE_AFTER_MS = 500L
        const val LIST_SETTLED_MS = 1_000L
    }
}
