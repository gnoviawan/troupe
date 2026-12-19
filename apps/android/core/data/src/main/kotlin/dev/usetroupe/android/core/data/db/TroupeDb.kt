package dev.usetroupe.android.core.data.db

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase

/**
 * The local store: saved hosts, their device credentials, the cached chat/transcript rows
 * (spec §6.2), and the session manager's cursors and command journal. Version 2, schema
 * exported to `core/data/schemas` (`room.schemaLocation`); [TroupeMigrations] carries every
 * earlier version forward.
 *
 * Every secret column holds AES-256-GCM ciphertext, never plaintext, and the device signing
 * keys are in the Android Keystore rather than here. The whole file is excluded from backup
 * (`res/xml/data_extraction_rules.xml`): a restored credential without its Keystore key is
 * useless anyway.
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

        /** The app's database, at `databases/troupe.db`. */
        fun open(context: Context): TroupeDb =
            Room.databaseBuilder(context.applicationContext, TroupeDb::class.java, NAME)
                .addMigrations(*TroupeMigrations.ALL)
                .build()

        /** A database that lives only as long as the process, for tests and previews. */
        fun inMemory(context: Context): TroupeDb =
            Room.inMemoryDatabaseBuilder(context.applicationContext, TroupeDb::class.java)
                .allowMainThreadQueries()
                .build()
    }
}
