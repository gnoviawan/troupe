package dev.usetroupe.android.core.net.ws

/**
 * Where one session's stream stands on this client (protocol.md §4.1; React `cursor.ts:24-28`,
 * Rune `cursor.rs:31-41`). [lastSeq] is the last applied seq within [logEpoch]; [headSeq] is
 * the registration frontier of the last subscribe or snapshot. Persist `(logEpoch, lastSeq)`
 * across process death (protocol.md §4.6).
 */
data class SessionCursor(val logEpoch: String? = null, val lastSeq: Long = 0, val headSeq: Long = 0) {
    enum class Verdict { Duplicate, Apply, Gap }

    /**
     * `seq <= lastSeq` is a duplicate; `seq <= headSeq` is replay (holes allowed);
     * `max(lastSeq, headSeq) + 1` is the next live event; anything else is a gap.
     */
    fun judge(seq: Long): Verdict = when {
        seq <= lastSeq -> Verdict.Duplicate
        seq <= headSeq || seq == maxOf(lastSeq, headSeq) + 1 -> Verdict.Apply
        else -> Verdict.Gap
    }

    /** A non-zero seq without the epoch it was issued under cannot be checked: recover instead (`ws-transport.ts:994-1003`). */
    val needsRecovery: Boolean get() = lastSeq > 0 && logEpoch == null
}
