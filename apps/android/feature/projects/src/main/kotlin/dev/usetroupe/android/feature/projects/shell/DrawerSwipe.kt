package dev.usetroupe.android.feature.projects.shell

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

/**
 * The left drawer's swipe-to-dismiss rules (`components/ui/use-sheet-gesture.ts:322-333,425-445`),
 * as pure functions over dp and ms. One CSS px is one dp. Offsets are negative to the left: the
 * panel leaves the screen to the left, and a rightward pull rubber-bands.
 */
object DrawerSwipe {
    /** Movement before a press becomes a drag, so taps on rows stay taps. */
    const val SLOP_DP = 8f

    /** A rightward pull follows a fifth of the finger. */
    const val RUBBER_BAND = 0.2f

    /** A release faster than this (dp/ms, leftward) dismisses on its own. */
    const val DISMISS_VELOCITY_DP_PER_MS = 0.15f

    /** A last move older than this at release is a hold, not a flick. */
    const val STALE_VELOCITY_MS = 100L

    /** The pull that dismisses: min(80dp, 20% of the screen width). */
    const val DISMISS_DISTANCE_MAX_DP = 80f
    const val DISMISS_DISTANCE_FRACTION = 0.2f

    /** True once the finger has left the slop radius. */
    fun passedSlop(dxDp: Float, dyDp: Float): Boolean = hypot(dxDp, dyDp) >= SLOP_DP

    /** The axis locks to horizontal only when horizontal movement dominates (vertical scroll stays native). */
    fun isHorizontalLock(dxDp: Float, dyDp: Float): Boolean = abs(dxDp) > abs(dyDp)

    /** A drawer at rest only starts a drag leftward; a rightward pull at rest is not a drag. */
    fun canStartAtRest(dxDp: Float): Boolean = dxDp < 0f

    /** Panel offset for an unscaled drag position: 1:1 leftward, rubber-banded rightward. */
    fun offsetFor(rawDp: Float): Float = if (rawDp <= 0f) rawDp else rawDp * RUBBER_BAND

    /** The unscaled drag position behind a live offset, so catching the drawer mid-settle never jumps. */
    fun rawFor(offsetDp: Float): Float = if (offsetDp > 0f) offsetDp / RUBBER_BAND else offsetDp

    fun dismissDistance(widthDp: Float): Float =
        min(DISMISS_DISTANCE_MAX_DP, widthDp * DISMISS_DISTANCE_FRACTION)

    /**
     * Whether a release dismisses the drawer.
     *
     * @param offsetDp the panel's offset at release (negative is left)
     * @param widthDp the panel width when the drag started
     * @param velocityDpPerMs the last move sample (negative is leftward)
     * @param msSinceLastMove time from the last move sample to the release
     * @param cancelled the gesture was cancelled by the system, never a dismiss
     */
    fun shouldDismiss(
        offsetDp: Float,
        widthDp: Float,
        velocityDpPerMs: Float,
        msSinceLastMove: Long,
        cancelled: Boolean = false,
    ): Boolean {
        if (cancelled) return false
        val velocity = if (msSinceLastMove > STALE_VELOCITY_MS) 0f else velocityDpPerMs
        return offsetDp < -dismissDistance(widthDp) ||
            (velocity < -DISMISS_VELOCITY_DP_PER_MS && offsetDp < 0f)
    }

    /** Scrim opacity while dragged: fades as the panel travels its own width. */
    fun scrimFactor(offsetDp: Float, widthDp: Float): Float {
        if (offsetDp >= 0f) return 1f
        val progress = (-offsetDp / widthDp.coerceAtLeast(1f)).coerceIn(0f, 1f)
        return 1f - progress
    }
}
