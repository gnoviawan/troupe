package dev.usetroupe.android.core.data.db

import androidx.room.Dao
import androidx.room.Query
import androidx.room.Upsert

/** Persisted session cursors (protocol.md §4.6). */
@Dao
interface SessionCursorDao {
    @Query("SELECT * FROM session_cursors WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun find(hostId: String, sessionId: String): SessionCursorEntity?

    @Query("SELECT * FROM session_cursors WHERE host_id = :hostId")
    suspend fun forHost(hostId: String): List<SessionCursorEntity>

    @Upsert
    suspend fun upsert(cursor: SessionCursorEntity)

    @Query("DELETE FROM session_cursors WHERE host_id = :hostId AND session_id = :sessionId")
    suspend fun delete(hostId: String, sessionId: String)

    @Query("DELETE FROM session_cursors WHERE host_id = :hostId")
    suspend fun deleteForHost(hostId: String)
}

/** The persisted command journal (protocol.md §4.4). */
@Dao
interface CommandJournalDao {
    /** Oldest first: the order the commands were issued, and the order they are re-sent. */
    @Query("SELECT * FROM command_journal WHERE host_id = :hostId ORDER BY created_at ASC, command_id ASC")
    suspend fun forHost(hostId: String): List<CommandJournalEntity>

    @Upsert
    suspend fun upsert(command: CommandJournalEntity)

    @Query("DELETE FROM command_journal WHERE host_id = :hostId AND command_id = :commandId")
    suspend fun delete(hostId: String, commandId: String)

    @Query("DELETE FROM command_journal WHERE host_id = :hostId")
    suspend fun deleteForHost(hostId: String)

    @Query("DELETE FROM command_journal WHERE created_at < :before")
    suspend fun deleteOlderThan(before: Long)
}
