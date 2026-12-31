package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Immutable

/** What the running turn does, in one line (mockup `c-work`). */
@Immutable
data class WorkingLine(
    /** "Step 3 of 6" while the plan has an active step, else what runs: "Editing", "Working". */
    val text: String,
    /** When the turn started; null when this phone never saw it start. */
    val sinceMs: Long? = null,
    /** Subagents at work now. */
    val subagents: Int = 0,
) {
    fun elapsedMs(nowMs: Long): Long? = sinceMs?.let { (nowMs - it).coerceAtLeast(0) }
}
