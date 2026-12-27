package dev.usetroupe.android.drafts

import android.util.Log
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.session.HostWorkspace
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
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
    /** What the store does not have yet. */
    private val waiting = LinkedHashMap<DraftKey, ComposerDraft>()
    private val saves = HashMap<DraftKey, Job>()
    private val lock = Mutex()

    /** Each host's chats, once it listed them, and the ones it had and deleted. */
    private val listed = HashMap<String, Set<String>>()
    private val deleted = HashSet<DraftKey>()

    fun changed(key: DraftKey, draft: ComposerDraft) {
        if (key in deleted) return
        waiting[key] = draft
        save(key, if (draft.isBlank) 0 else saveAfterMs)
    }

    /** The unsent message of [key], as it was last typed. */
    suspend fun load(key: DraftKey): ComposerDraft? {
        waiting[key]?.let { return it.takeUnless(ComposerDraft::isBlank) }
        return lock.withLock { orNull { store.read(key) } }
    }

    /** The app leaves the screen, so it can be killed from now on. */
    fun flush() = waiting.keys.toList().forEach { save(it, 0) }

    private fun save(key: DraftKey, afterMs: Long) {
        saves.remove(key)?.cancel()
        saves[key] = scope.launch {
            if (afterMs > 0) delay(afterMs)
            lock.withLock {
                val draft = waiting[key] ?: return@withLock
                // A draft that cannot be written stays here for the next try.
                orNull { if (draft.isBlank) store.delete(key) else store.write(key, draft) } ?: return@withLock
                if (waiting[key] === draft) waiting.remove(key)
            }
        }
    }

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
        val known = before ?: lock.withLock { orNull { store.keys() } }.orEmpty()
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
