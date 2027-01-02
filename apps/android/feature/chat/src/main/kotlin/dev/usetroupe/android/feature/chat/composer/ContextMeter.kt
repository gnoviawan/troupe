package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import kotlin.math.roundToInt

/** How full the agent's context window is, as the agent last reported it (`ContextUsageIndicator.tsx`). */
@Immutable
data class ContextMeter(
    /** Tokens in the window, of [size]. */
    val used: Long,
    val size: Long,
    /** What the session cost so far, when the agent says. */
    val cost: ReportedCost? = null,
    /** The agent lists the `compact` command, so [ComposerEvent.Compact] does something. */
    val canCompact: Boolean = false,
) {
    val percent: Int get() = (used * 100.0 / size).coerceIn(0.0, 100.0).roundToInt()

    val left: Long get() = (size - used).coerceAtLeast(0)

    /** The window is nearly full (`CONTEXT_WARN_PERCENT`, `context-usage-utils.ts`). */
    val warning: Boolean get() = percent >= WARN_PERCENT

    private companion object {
        const val WARN_PERCENT = 80
    }
}

/** An amount in the ISO 4217 [currency] the agent named. */
@Immutable
data class ReportedCost(val amount: Double, val currency: String)
