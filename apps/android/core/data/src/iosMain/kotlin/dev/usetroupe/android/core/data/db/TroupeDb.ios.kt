package dev.usetroupe.android.core.data.db

import androidx.room.Room
import androidx.room.immediateTransaction
import androidx.room.useWriterConnection
import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import dev.usetroupe.android.core.data.appDataDirectory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO

/**
 * The app's database, at `Library/Application Support/troupe/troupe.db` on the bundled SQLite.
 * iOS starts at the current schema version, so there is no earlier version to migrate from;
 * the first version bump after the iOS release adds its migration here too.
 */
fun TroupeDb.Companion.open(directory: String = appDataDirectory()): TroupeDb =
    Room.databaseBuilder<TroupeDb>(name = "$directory/${TroupeDb.NAME}")
        .setDriver(BundledSQLiteDriver())
        .setQueryCoroutineContext(Dispatchers.IO)
        .build()

/** A database that lives only as long as the process, for tests and previews. */
fun TroupeDb.Companion.inMemory(): TroupeDb =
    Room.inMemoryDatabaseBuilder<TroupeDb>()
        .setDriver(BundledSQLiteDriver())
        .setQueryCoroutineContext(Dispatchers.IO)
        .build()

internal actual suspend fun <R> TroupeDb.withTransaction(block: suspend () -> R): R =
    useWriterConnection { transactor -> transactor.immediateTransaction { block() } }
