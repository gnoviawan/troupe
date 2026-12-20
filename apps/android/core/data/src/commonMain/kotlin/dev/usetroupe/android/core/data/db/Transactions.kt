package dev.usetroupe.android.core.data.db

/**
 * Runs [block] in one write transaction; the DAO calls inside it share the transaction. On
 * Android this is Room's `withTransaction`, unchanged; on iOS a writer connection's immediate
 * transaction.
 */
internal expect suspend fun <R> TroupeDb.withTransaction(block: suspend () -> R): R
