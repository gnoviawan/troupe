package dev.usetroupe.android.core.design.sheet

import kotlin.math.abs
import kotlin.math.min

/**
 * Drag-to-dismiss rules of the phone bottom sheet, as pure functions over dp and ms
 * (`ui/use-sheet-gesture.ts:2-10,103-105,159-205`). One CSS px is one dp.
 */
object SheetDrag {
    /** Movement before a press becomes a drag, so taps on Back and the handle stay taps. */
    const val SLOP_DP = 4f

    /** Pulled up past the rest edge, the sheet follows a fifth of the finger. */
    const val RUBBER_BAND = 0.2f

    /** A release faster than this, downward, dismisses on its own. */
    const val FLICK_DP_PER_S = 500f

    /** A flick on the body counts from here, not from a small quick move of a finger that wants to scroll. */
    const val BODY_FLICK_FROM_DP = 24f

    /** Past the distance, but on the way back up this fast: it stays. */
    const val TURN_BACK_DP_PER_S = 150f

    /** The pull that dismisses: min(64dp, 15% of the sheet height). */
    const val DISMISS_DISTANCE_MAX_DP = 64f
    const val DISMISS_DISTANCE_FRACTION = 0.15f

    /** True once the finger has moved far enough from the press to start a drag. */
    fun passedSlop(dyDp: Float): Boolean = abs(dyDp) >= SLOP_DP

    /** Sheet offset for an unscaled drag position: 1:1 downward, rubber-banded upward. */
    fun offsetFor(rawDp: Float): Float = if (rawDp >= 0f) rawDp else rawDp * RUBBER_BAND

    /** The unscaled drag position behind a live offset, so catching the sheet mid-settle never jumps. */
    fun rawFor(offsetDp: Float): Float = if (offsetDp < 0f) offsetDp / RUBBER_BAND else offsetDp

    fun dismissDistance(sheetHeightDp: Float): Float =
        min(DISMISS_DISTANCE_MAX_DP, sheetHeightDp * DISMISS_DISTANCE_FRACTION)

    /**
     * Whether a release dismisses the sheet.
     *
     * @param offsetDp the sheet's offset at release (positive is down)
     * @param sheetHeightDp the sheet's height when the drag started
     * @param velocityDpPerS the finger's speed at release (positive is down); 0 after a hold
     * @param cancelled the gesture was cancelled by the system, never a dismiss
     * @param flickFromDp the pull from which a flick counts
     */
    fun shouldDismiss(
        offsetDp: Float,
        sheetHeightDp: Float,
        velocityDpPerS: Float,
        cancelled: Boolean = false,
        flickFromDp: Float = 0f,
    ): Boolean {
        if (cancelled || offsetDp <= 0f) return false
        return (velocityDpPerS > FLICK_DP_PER_S && offsetDp > flickFromDp) ||
            (offsetDp > dismissDistance(sheetHeightDp) && velocityDpPerS > -TURN_BACK_DP_PER_S)
    }

    /** Scrim opacity factor while dragged: fades out as the sheet travels its own height. */
    fun scrimFactor(offsetDp: Float, sheetHeightDp: Float): Float {
        if (offsetDp <= 0f) return 1f
        val progress = (offsetDp / sheetHeightDp.coerceAtLeast(1f)).coerceIn(0f, 1f)
        return 1f - progress
    }
}
