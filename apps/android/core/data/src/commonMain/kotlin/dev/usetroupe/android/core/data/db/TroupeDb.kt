package dev.usetroupe.android.core.data.db

import androidx.room.ConstructedBy
import androidx.room.Database
import androidx.room.RoomDatabase
import androidx.room.RoomDatabaseConstructor

/**
 * The local store: saved hosts, their device credentials, the cached chat/transcript rows
 * (spec §6.2), and the session manager's cursors and command journal. Version 2, schema
 * exported to `core/data/schemas` (`room.schemaLocation`); [TroupeMigrations] carries every
 * earlier version forward.
 *
 * Every secret column holds AES-256-GCM ciphertext, never plaintext, and the device signing
 * keys are in the Android Keystore (the iOS Keychain) rather than here. The whole file is
 * excluded from backup (`res/xml/data_extraction_rules.xml`; on iOS the directory is marked
 * excluded): a restored credential without its key is useless anyway.
 *
 * Each platform opens it in its own source set (`TroupeDb.open`): Android through Room's
 * framework SQLite helper with [TroupeMigrations], iOS through the driver for its own SQLite.
 */
@Database(
    entities = [
        HostEntity::class,
        HostCredentialEntity::class,
        ChatCacheEntity::class,
        TranscriptCacheEntity::class,
        SessionCursorEntity::class,
        CommandJournalEntity::class,
    ],
    version = 2,
    exportSchema = true,
)
@ConstructedBy(TroupeDbConstructor::class)
abstract class TroupeDb : RoomDatabase() {
    abstract fun hostDao(): HostDao

    abstract fun hostCredentialDao(): HostCredentialDao

    abstract fun chatCacheDao(): ChatCacheDao

    abstract fun transcriptCacheDao(): TranscriptCacheDao

    abstract fun sessionCursorDao(): SessionCursorDao

    abstract fun commandJournalDao(): CommandJournalDao

    companion object {
        /** Keep in step with the `@Database(version = …)` literal above. */
        const val VERSION = 2
        const val NAME = "troupe.db"
    }
}

/** Room generates the `actual` for every target. */
@Suppress("KotlinNoActualForExpect")
expect object TroupeDbConstructor : RoomDatabaseConstructor<TroupeDb> {
    override fun initialize(): TroupeDb
}
