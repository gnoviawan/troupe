package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.db.CommandJournalEntity
import dev.usetroupe.android.core.data.db.SessionCursorEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.withTransaction
import dev.usetroupe.android.core.data.epochMillis

/** A persisted session cursor: `(logEpoch, lastSeq)` per chat (protocol.md §4.6). */
data class StoredCursor(val hostId: String, val sessionId: String, val logEpoch: String?, val lastSeq: Long)

/** A persisted unanswered command (protocol.md §4.4). [createdAtMs] is wall-clock time. */
data class JournaledCommand(
    val hostId: String,
    val commandId: String,
    val type: String,
    val payloadJson: String,
    val sessionId: String?,
    val createdAtMs: Long,
)

/** What the session manager keeps across process death. */
interface SessionStore {
    suspend fun cursor(hostId: String, sessionId: String): StoredCursor?

    suspend fun saveCursor(cursor: StoredCursor)

    suspend fun deleteCursor(hostId: String, sessionId: String)

    /** The host's unanswered commands, oldest first. */
    suspend fun journal(hostId: String): List<JournaledCommand>

    suspend fun addCommand(command: JournaledCommand)

    suspend fun removeCommand(hostId: String, commandId: String)

    /** Drops every host's commands issued before [beforeMs]. */
    suspend fun pruneCommands(beforeMs: Long)

    /** Drops the host's journal: after trust was cleared, the old commands must never run. */
    suspend fun clearJournal(hostId: String)
}

/** [SessionStore] on [TroupeDb] (`session_cursors`, `command_journal`). */
class RoomSessionStore(private val db: TroupeDb, private val wallClock: () -> Long = ::epochMillis) :
    SessionStore {
    override suspend fun cursor(hostId: String, sessionId: String): StoredCursor? =
        db.sessionCursorDao().find(hostId, sessionId)?.let { StoredCursor(it.hostId, it.sessionId, it.logEpoch, it.lastSeq) }

    override suspend fun saveCursor(cursor: StoredCursor) {
        db.withTransaction {
            // A cursor for a host that was removed meanwhile is dropped, not an FK crash.
            if (db.hostDao().find(cursor.hostId) == null) return@withTransaction
            db.sessionCursorDao().upsert(
                SessionCursorEntity(cursor.hostId, cursor.sessionId, cursor.logEpoch, cursor.lastSeq, wallClock()),
            )
        }
    }

    override suspend fun deleteCursor(hostId: String, sessionId: String) {
        db.sessionCursorDao().delete(hostId, sessionId)
    }

    override suspend fun journal(hostId: String): List<JournaledCommand> =
        db.commandJournalDao().forHost(hostId).map {
            JournaledCommand(it.hostId, it.commandId, it.type, it.payloadJson, it.sessionId, it.createdAt)
        }

    override suspend fun addCommand(command: JournaledCommand) {
        db.commandJournalDao().upsert(
            CommandJournalEntity(
                hostId = command.hostId,
                commandId = command.commandId,
                type = command.type,
                payloadJson = command.payloadJson,
                sessionId = command.sessionId,
                createdAt = command.createdAtMs,
            ),
        )
    }

    override suspend fun removeCommand(hostId: String, commandId: String) {
        db.commandJournalDao().delete(hostId, commandId)
    }

    override suspend fun pruneCommands(beforeMs: Long) {
        db.commandJournalDao().deleteOlderThan(beforeMs)
    }

    override suspend fun clearJournal(hostId: String) {
        db.commandJournalDao().deleteForHost(hostId)
    }
}
