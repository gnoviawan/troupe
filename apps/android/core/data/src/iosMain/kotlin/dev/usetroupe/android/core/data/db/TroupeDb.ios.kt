package dev.usetroupe.android.core.data.db

import androidx.room.Room
import androidx.room.immediateTransaction
import androidx.room.useWriterConnection
import androidx.sqlite.driver.NativeSQLiteDriver
import dev.usetroupe.android.core.data.appDataDirectory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO

/**
 * The app's database, at `Library/Application Support/troupe/troupe.db` on the SQLite of iOS. One that comes
 * with the app asks for the kind of disk a file is on, and Apple has no reason in its list for that.
 * iOS starts at the current schema version, so there is no earlier version to migrate from;
 * the first version bump after the iOS release adds its migration here too.
 */
fun TroupeDb.Companion.open(directory: String = appDataDirectory()): TroupeDb =
    Room.databaseBuilder<TroupeDb>(name = "$directory/${TroupeDb.NAME}")
        .setDriver(NativeSQLiteDriver())
        .setQueryCoroutineContext(Dispatchers.IO)
        .build()

/** A database that lives only as long as the process, for tests and previews. */
fun TroupeDb.Companion.inMemory(): TroupeDb =
    Room.inMemoryDatabaseBuilder<TroupeDb>()
        .setDriver(NativeSQLiteDriver())
        .setQueryCoroutineContext(Dispatchers.IO)
        .build()

internal actual suspend fun <R> TroupeDb.withTransaction(block: suspend () -> R): R =
    useWriterConnection { transactor -> transactor.immediateTransaction { block() } }
