package dev.usetroupe.android.core.data.db

import androidx.room.Dao
import androidx.room.Query
import androidx.room.Upsert
import kotlinx.coroutines.flow.Flow

/** Per-host device credentials, stored as ciphertext (spec §6.2). */
@Dao
interface HostCredentialDao {
    @Query("SELECT * FROM host_credentials WHERE host_id = :hostId")
    suspend fun find(hostId: String): HostCredentialEntity?

    @Query("SELECT * FROM host_credentials WHERE host_id = :hostId")
    fun observe(hostId: String): Flow<HostCredentialEntity?>

    @Query("SELECT host_id FROM host_credentials")
    suspend fun enrolledHostIds(): List<String>

    @Upsert
    suspend fun upsert(credential: HostCredentialEntity)

    @Query("DELETE FROM host_credentials WHERE host_id = :hostId")
    suspend fun delete(hostId: String)
}

/** Cached chats per host (spec §6.1 offline chats, §6.2 `chats`). */
@Dao
interface ChatCacheDao {
    @Query("SELECT * FROM chats_cache WHERE host_id = :hostId ORDER BY updated_at DESC")
    fun observeForHost(hostId: String): Flow<List<ChatCacheEntity>>

    @Query(
        """
        SELECT * FROM chats_cache WHERE host_id = :hostId
        ORDER BY updated_at DESC LIMIT :limit
        """
    )
    suspend fun newestForHost(hostId: String, limit: Int): List<ChatCacheEntity>

    @Query("SELECT * FROM chats_cache WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun find(hostId: String, sessionId: String): ChatCacheEntity?

    @Upsert
    suspend fun upsert(chat: ChatCacheEntity)

    @Upsert
    suspend fun upsertAll(chats: List<ChatCacheEntity>)

    @Query("DELETE FROM chats_cache WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun delete(hostId: String, sessionId: String)

    @Query("DELETE FROM chats_cache WHERE host_id = :hostId")
    suspend fun deleteForHost(hostId: String)

    @Query("SELECT COUNT(*) FROM chats_cache WHERE host_id = :hostId")
    suspend fun countForHost(hostId: String): Int
}

/** The last N rendered events of each cached chat (spec §6.2 transcript cache). */
@Dao
interface TranscriptCacheDao {
    /** The newest [limit] events, oldest first: the order the transcript renders. */
    @Query(
        """
        SELECT * FROM (
            SELECT * FROM transcript_cache
            WHERE host_id = :hostId AND session_id = :sessionId
            ORDER BY seq DESC LIMIT :limit
        ) ORDER BY seq ASC
        """
    )
    suspend fun newest(hostId: String, sessionId: String, limit: Int): List<TranscriptCacheEntity>

    @Query(
        """
        SELECT * FROM (
            SELECT * FROM transcript_cache
            WHERE host_id = :hostId AND session_id = :sessionId
            ORDER BY seq DESC LIMIT :limit
        ) ORDER BY seq ASC
        """
    )
    fun observeNewest(hostId: String, sessionId: String, limit: Int): Flow<List<TranscriptCacheEntity>>

    @Query("SELECT COUNT(*) FROM transcript_cache WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun count(hostId: String, sessionId: String): Int

    /** Re-inserting the same `(host, session, seq)` replaces the earlier render of that event. */
    @Upsert
    suspend fun upsertAll(events: List<TranscriptCacheEntity>)

    /** Keeps the newest [keep] events of one chat and drops the rest. */
    @Query(
        """
        DELETE FROM transcript_cache
        WHERE host_id = :hostId AND session_id = :sessionId AND seq NOT IN (
            SELECT seq FROM transcript_cache
            WHERE host_id = :hostId AND session_id = :sessionId
            ORDER BY seq DESC LIMIT :keep
        )
        """
    )
    suspend fun prune(hostId: String, sessionId: String, keep: Int)

    @Query("DELETE FROM transcript_cache WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun deleteForSession(hostId: String, sessionId: String)

    @Query("DELETE FROM transcript_cache WHERE host_id = :hostId")
    suspend fun deleteForHost(hostId: String)
}
