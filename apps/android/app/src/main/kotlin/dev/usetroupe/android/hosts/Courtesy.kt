package dev.usetroupe.android.hosts

import kotlinx.coroutines.withTimeoutOrNull

/** Does [work] for at most [maxMs]. */
internal suspend fun courtesy(maxMs: Long, work: suspend () -> Unit) {
    withTimeoutOrNull(maxMs) { work() }
}
