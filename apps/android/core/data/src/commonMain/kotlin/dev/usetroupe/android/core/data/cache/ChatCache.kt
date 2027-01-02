package dev.usetroupe.android.core.data.cache

import dev.usetroupe.android.core.data.db.ChatCacheEntity
import dev.usetroupe.android.core.data.db.TranscriptCacheEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.withTransaction
import dev.usetroupe.android.core.data.epochMillis
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map

/** A cached chat row, as the offline list renders it (spec §6.1 offline chats). */
data class CachedChat(
    val hostId: String,
    val sessionId: String,
    val projectId: String?,
    val title: String,
    val agentId: String?,
    val updatedAt: Long,
    /** Cursor of the last event this device rendered in the cached transcript. */
    val lastSeq: Long,
    /** The stream the cursor belongs to; a new epoch resets the cursor. */
    val epoch: String?,
    val unread: Int,
    val status: String,
)

/** One cached rendered event. [eventJson] is exactly what the transcript decoded before. */
data class CachedEvent(val seq: Long, val eventJson: String)

/**
 * The offline chat cache: one row per chat, plus the last [TRANSCRIPT_WINDOW] rendered events
 * of it so a chat opens instantly when the host is unreachable (spec §6.2).
 *
 * The window is bounded because the cache is a convenience, not a transcript archive; 200
 * events is several screens of a conversation and keeps the database small on a phone.
 */
class ChatCache(
    private val db: TroupeDb,
    private val clock: () -> Long = ::epochMillis,
) {
    /** Cached chats of one host, newest first. */
    fun observeChats(hostId: String): Flow<List<CachedChat>> =
        db.chatCacheDao().observeForHost(hostId).map { rows -> rows.map(::toCachedChat) }

    /** The cached transcript of one chat, oldest first: the order it renders in. */
    fun observeTranscript(
        hostId: String,
        sessionId: String,
        limit: Int = TRANSCRIPT_WINDOW,
    ): Flow<List<CachedEvent>> =
        db.transcriptCacheDao()
            .observeNewest(hostId, sessionId, limit)
            .map { rows -> rows.map { CachedEvent(it.seq, it.eventJson) } }

    suspend fun recentEvents(
        hostId: String,
        sessionId: String,
        limit: Int = TRANSCRIPT_WINDOW,
    ): List<CachedEvent> =
        db.transcriptCacheDao()
            .newest(hostId, sessionId, limit)
            .map { CachedEvent(it.seq, it.eventJson) }

    suspend fun findChat(hostId: String, sessionId: String): CachedChat? =
        db.chatCacheDao().find(hostId, sessionId)?.let(::toCachedChat)

    /** Stores or refreshes a chat summary, without touching its cached transcript. */
    suspend fun saveChat(chat: CachedChat) {
        db.chatCacheDao().upsert(toEntity(chat))
    }

    /**
     * Appends rendered events and drops anything older than the newest [keep]. Idempotent: an
     * event re-sent after a reconnect replaces its earlier render instead of duplicating.
     */
    suspend fun appendEvents(
        hostId: String,
        sessionId: String,
        events: List<CachedEvent>,
        keep: Int = TRANSCRIPT_WINDOW,
    ) {
        if (events.isEmpty()) return
        val now = clock()
        db.withTransaction {
            db.transcriptCacheDao().upsertAll(
                events.map {
                    TranscriptCacheEntity(
                        hostId = hostId,
                        sessionId = sessionId,
                        seq = it.seq,
                        eventJson = it.eventJson,
                        recordedAt = now,
                    )
                }
            )
            db.transcriptCacheDao().prune(hostId, sessionId, keep)
        }
    }

    /** Forgets one chat and its transcript. */
    suspend fun deleteChat(hostId: String, sessionId: String) {
        db.withTransaction {
            db.transcriptCacheDao().deleteForSession(hostId, sessionId)
            db.chatCacheDao().delete(hostId, sessionId)
        }
    }

    private fun toCachedChat(row: ChatCacheEntity): CachedChat =
        CachedChat(
            hostId = row.hostId,
            sessionId = row.sessionId,
            projectId = row.projectId,
            title = row.title,
            agentId = row.agentId,
            updatedAt = row.updatedAt,
            lastSeq = row.lastSeq,
            epoch = row.epoch,
            unread = row.unread,
            status = row.status,
        )

    private fun toEntity(chat: CachedChat): ChatCacheEntity =
        ChatCacheEntity(
            hostId = chat.hostId,
            sessionId = chat.sessionId,
            projectId = chat.projectId,
            title = chat.title,
            agentId = chat.agentId,
            updatedAt = chat.updatedAt,
            lastSeq = chat.lastSeq,
            epoch = chat.epoch,
            unread = chat.unread,
            status = chat.status,
        )

    companion object {
        /** How many rendered events one chat keeps for instant open. */
        const val TRANSCRIPT_WINDOW = 200
    }
}
