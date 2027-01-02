package dev.usetroupe.android.core.data.db

import android.content.Context
import androidx.room.Room
import androidx.room.withTransaction as roomWithTransaction

/** The app's database, at `databases/troupe.db`. */
fun TroupeDb.Companion.open(context: Context): TroupeDb =
    Room.databaseBuilder(context.applicationContext, TroupeDb::class.java, TroupeDb.NAME)
        .addMigrations(*TroupeMigrations.ALL)
        .build()

/** A database that lives only as long as the process, for tests and previews. */
fun TroupeDb.Companion.inMemory(context: Context): TroupeDb =
    Room.inMemoryDatabaseBuilder(context.applicationContext, TroupeDb::class.java)
        .allowMainThreadQueries()
        .build()

internal actual suspend fun <R> TroupeDb.withTransaction(block: suspend () -> R): R = roomWithTransaction(block)
