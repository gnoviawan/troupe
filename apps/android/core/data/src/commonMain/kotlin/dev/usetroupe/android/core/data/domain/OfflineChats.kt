package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.cache.ChatCache
import dev.usetroupe.android.core.data.composer.attachmentSummary
import dev.usetroupe.android.core.data.composer.promptCopyText
import dev.usetroupe.android.core.data.composer.promptTitleText
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.withContext
import kotlin.coroutines.CoroutineContext

/** A chat this device cached, as the offline host screen lists it (`OfflineHostChats.tsx`). */
data class OfflineChat(
    val id: String,
    val title: String,
    /** The last user or agent message, or empty. */
    val preview: String,
    val updatedAt: Long,
)

/** One message of a cached chat, read-only. */
data class OfflineMessage(val fromUser: Boolean, val text: String)

/** The chats a host's cache holds, for reading while the host cannot be reached. */
interface OfflineChats {
    /** Cached chats of [hostId], most recently used first. */
    fun chats(hostId: String): Flow<List<OfflineChat>>

    /** The cached transcript of one chat, oldest first. */
    suspend fun messages(hostId: String, chatId: String): List<OfflineMessage>

    /** No cache: the benchmark graphs and screen tests. */
    object None : OfflineChats {
        override fun chats(hostId: String): Flow<List<OfflineChat>> = emptyFlow()

        override suspend fun messages(hostId: String, chatId: String): List<OfflineMessage> = emptyList()
    }
}

/**
 * [OfflineChats] over [ChatCache]: the rows [TranscriptRepository] saves when a chat opens, and
 * the live frames it caches behind the stream, folded the way the chat screen folds them.
 * Thoughts and subagent text are left out, as the web client's summary skips them
 * (`host-management.ts:250-268`).
 */
class CachedOfflineChats(
    private val cache: ChatCache,
    private val compute: CoroutineContext = Dispatchers.Default,
) : OfflineChats {
    @OptIn(ExperimentalCoroutinesApi::class)
    override fun chats(hostId: String): Flow<List<OfflineChat>> = cache.observeChats(hostId)
        .mapLatest { rows ->
            rows.map { row ->
                val messages = fold(row.sessionId, cache.recentEvents(hostId, row.sessionId))
                OfflineChat(
                    id = row.sessionId,
                    title = promptTitleText(row.title).takeUnless { it.isBlank() || it == TranscriptFold.UNTITLED } ?: row.sessionId,
                    preview = messages.lastOrNull()?.text.orEmpty(),
                    updatedAt = row.updatedAt,
                )
            }
        }
        .flowOn(compute)

    override suspend fun messages(hostId: String, chatId: String): List<OfflineMessage> =
        withContext(compute) { fold(chatId, cache.recentEvents(hostId, chatId)) }

    private fun fold(chatId: String, events: List<CachedEvent>): List<OfflineMessage> {
        if (events.isEmpty()) return emptyList()
        val model = TranscriptFold.applyAll(TranscriptModel(SessionId(chatId)), events.mapNotNull(::decode))
        return model.items.mapNotNull { item ->
            when (item) {
                is TranscriptItem.UserMessage -> OfflineMessage(
                    fromUser = true,
                    text = promptCopyText(item.text).ifBlank { attachmentSummary(item.attachments) },
                )
                is TranscriptItem.AssistantText -> OfflineMessage(fromUser = false, text = item.text)
                    .takeUnless { item.key.startsWith(SUBAGENT_TEXT) }
                else -> null
            }?.takeIf { it.text.isNotBlank() }
        }
    }

    private fun decode(event: CachedEvent): Pair<Long, SessionEvent>? = try {
        val wire = WsCodec.decodeServerFrame(event.eventJson) as? WsEvent
        wire?.let { it.seq to it.decode() }
    } catch (malformed: Exception) {
        DataLog.warn("cached event ${event.seq} is not JSON")
        null
    }

    private companion object {
        /** [TranscriptFold]'s key for subagent text that arrived before its card. */
        const val SUBAGENT_TEXT = "sub:"
    }
}
