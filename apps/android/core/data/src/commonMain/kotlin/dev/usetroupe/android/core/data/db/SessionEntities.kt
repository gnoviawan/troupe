package dev.usetroupe.android.core.data.db

import androidx.room.ColumnInfo
import androidx.room.Entity
import androidx.room.ForeignKey

/**
 * Where one session's stream stood when this device last saw it (protocol.md §4.1, §4.6:
 * persist `(logEpoch, lastSeq)` across process death). The next `subscribe` after a restart
 * replays from here instead of re-reading the whole chat.
 */
@Entity(
    tableName = "session_cursors",
    primaryKeys = ["host_id", "session_id"],
    foreignKeys = [
        ForeignKey(
            entity = HostEntity::class,
            parentColumns = ["host_id"],
            childColumns = ["host_id"],
            onDelete = ForeignKey.CASCADE,
        ),
    ],
)
data class SessionCursorEntity(
    @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "session_id") val sessionId: String,
    @ColumnInfo(name = "log_epoch") val logEpoch: String?,
    @ColumnInfo(name = "last_seq") val lastSeq: Long,
    @ColumnInfo(name = "updated_at") val updatedAt: Long,
)

/**
 * A mutating request the host has not answered yet (protocol.md §4.4; React
 * `command-journal.ts`). Kept until a terminal answer so a `send_prompt` issued just before
 * the process died is re-sent once, with the same [commandId], on the next start; the host's
 * command ledger answers a duplicate with the original outcome or a receipt.
 *
 * [payloadJson] is the request payload exactly as the typed method encodes it. [createdAt] is
 * wall-clock time: entries older than the journal retention (10 min) are dropped on restore.
 */
@Entity(
    tableName = "command_journal",
    primaryKeys = ["host_id", "command_id"],
    foreignKeys = [
        ForeignKey(
            entity = HostEntity::class,
            parentColumns = ["host_id"],
            childColumns = ["host_id"],
            onDelete = ForeignKey.CASCADE,
        ),
    ],
)
data class CommandJournalEntity(
    @ColumnInfo(name = "host_id") val hostId: String,
    @ColumnInfo(name = "command_id") val commandId: String,
    @ColumnInfo(name = "type") val type: String,
    @ColumnInfo(name = "payload_json") val payloadJson: String,
    @ColumnInfo(name = "session_id") val sessionId: String?,
    @ColumnInfo(name = "created_at") val createdAt: Long,
)
