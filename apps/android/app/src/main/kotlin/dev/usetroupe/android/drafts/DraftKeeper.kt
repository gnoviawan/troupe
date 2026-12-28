package dev.usetroupe.android.drafts

import android.util.Log
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.ui.backBefore
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Keeps each composer's unsent message in [store]: a moment after the last change, or at once on
 * [flush]. An emptied draft leaves the store at once, so a sent message never comes back. Called on
 * the thread [scope] runs on.
 */
class DraftKeeper(
    private val store: DraftStore,
    private val scope: CoroutineScope,
    private val saveAfterMs: Long = SAVE_AFTER_MS,
) {
    /** A draft and the computer it was typed for. */
    private data class Kept(val draft: ComposerDraft, val host: String?)

    /** What the store does not have yet. */
    private val waiting = LinkedHashMap<DraftKey, Kept>()
    private val saves = HashMap<DraftKey, Job>()
    private val lock = Mutex()
    private val moves = Mutex()

    /** Each host's chats, once it listed them, and the ones it had and deleted. */
    private val listed = HashMap<String, Set<String>>()
    private val deleted = HashSet<DraftKey>()

    private val _rewritten = MutableSharedFlow<DraftKey>()

    /** A draft that was changed by something else than its composer. A composer that shows it reads it again. */
    val rewritten: SharedFlow<DraftKey> = _rewritten.asSharedFlow()

    /** [host] is the computer [key] does not name itself. */
    fun changed(key: DraftKey, draft: ComposerDraft, host: String? = null) {
        if (key in deleted) return
        waiting[key] = Kept(draft, key.hostId ?: host)
        save(key, if (draft.isBlank) 0 else saveAfterMs)
    }

    /** Puts [message], which did not go out, back before what is typed there now. [host] as in [changed]. */
    suspend fun giveBack(key: DraftKey, message: ComposerDraft, host: String? = null) {
        val typed = load(key) ?: ComposerDraft()
        changed(key, message.backBefore(typed), host)
        _rewritten.emit(key)
    }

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

    /** The app leaves the screen, so it can be killed from now on. */
    fun flush() = waiting.keys.toList().forEach { save(it, 0) }

    private fun save(key: DraftKey, afterMs: Long) {
        saves.remove(key)?.cancel()
        saves[key] = scope.launch {
            if (afterMs > 0) delay(afterMs)
            lock.withLock {
                val kept = waiting[key] ?: return@withLock
                // A draft that cannot be written stays here for the next try.
                orNull { if (kept.draft.isBlank) store.delete(key) else store.write(key, kept.draft, kept.host) } ?: return@withLock
                if (waiting[key] === kept) waiting.remove(key)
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
        stored().keys.filterIsInstance<DraftKey.Start>().filter { it !in waiting }
            .groupBy { it.target }
            .forEach { (project, starts) -> move(starts, project) }
    }

    private suspend fun stored(): Map<DraftKey, String?> = lock.withLock { orNull { store.hosts() } }.orEmpty()

    /** Drops the drafts of the chats that [workspaces]' hosts no longer have. */
    @OptIn(ExperimentalCoroutinesApi::class, FlowPreview::class)
    fun follow(workspaces: Flow<HostWorkspace?>) {
        scope.launch {
            workspaces.filterNotNull().collectLatest { ws ->
                combine(ws.chats, ws.chatsLoaded) { chats, loaded ->
                    if (loaded) chats.flatMapTo(HashSet()) { chat -> chat.chainIds.map { it.value } + chat.id.value } else null
                }
                    .filterNotNull()
                    .distinctUntilChanged()
                    // The list says it loaded a moment before it has the chats.
                    .debounce(LIST_SETTLED_MS)
                    .collect { keepOnly(ws.hostId, it) }
            }
        }
    }

    private suspend fun keepOnly(hostId: String, chatIds: Set<String>) {
        val before = listed.put(hostId, chatIds)
        // A chat with a draft typed just now can be newer than the list.
        val known = before ?: stored().keys
            .mapNotNull { key -> (key as? DraftKey.Chat)?.takeIf { it.hostId == hostId && it !in waiting }?.chatId }
        chatIds.forEach { deleted -= DraftKey.Chat(hostId, it) }
        for (chatId in known - chatIds) {
            val key = DraftKey.Chat(hostId, chatId)
            changed(key, ComposerDraft())
            deleted += key
        }
    }

    private suspend fun <T : Any> orNull(call: suspend () -> T?): T? = try {
        call()
    } catch (e: IOException) {
        Log.w(TAG, "A draft could not be kept: ${e.message}")
        null
    }

    private companion object {
        const val TAG = "DraftKeeper"
        const val SAVE_AFTER_MS = 500L
        const val LIST_SETTLED_MS = 1_000L
    }
}
