package dev.usetroupe.android.hosts

import dev.usetroupe.android.core.net.log.ConnectionLog
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.withTimeoutOrNull

/** Does [work] for at most [maxMs]. When it fails, the caller goes on all the same. */
internal suspend fun courtesy(maxMs: Long, work: suspend () -> Unit) {
    try {
        withTimeoutOrNull(maxMs) { work() }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        ConnectionLog.record(null, "a last word to a computer failed: ${e::class.simpleName}")
    }
}
