package dev.usetroupe.android.core.design

import dev.usetroupe.android.core.design.sheet.SheetDrag
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The drag-to-dismiss decision of the phone sheet (`docs/design/motion.md`). */
class SheetDragTest {
    @Test
    fun distanceThresholdIsTheSmallerOf64dpAnd15Percent() {
        assertEquals(64f, SheetDrag.dismissDistance(600f), 0f)
        assertEquals(30f, SheetDrag.dismissDistance(200f), 0.001f)
    }

    @Test
    fun aSlowPullPastTheThresholdDismisses() {
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 65f, sheetHeightDp = 600f, velocityDpPerS = 0f))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 63f, sheetHeightDp = 600f, velocityDpPerS = 0f))
        // A short sheet dismisses at 15% of its height.
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 31f, sheetHeightDp = 200f, velocityDpPerS = 0f))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 29f, sheetHeightDp = 200f, velocityDpPerS = 0f))
    }

    @Test
    fun aDownwardFlickDismissesFromAnyPositiveOffset() {
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerS = 501f))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerS = 499f))
        // Flicking while pulled up (rubber band) never dismisses.
        assertFalse(SheetDrag.shouldDismiss(offsetDp = -4f, sheetHeightDp = 600f, velocityDpPerS = 2000f))
    }

    @Test
    fun aFlickOnTheBodyCountsFrom24dp() {
        fun flick(offsetDp: Float) = SheetDrag.shouldDismiss(offsetDp, 600f, 2000f, flickFromDp = SheetDrag.BODY_FLICK_FROM_DP)
        assertFalse(flick(24f))
        assertTrue(flick(25f))
    }

    @Test
    fun aFingerOnItsWayBackUpKeepsTheSheet() {
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 200f, sheetHeightDp = 600f, velocityDpPerS = -151f))
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 200f, sheetHeightDp = 600f, velocityDpPerS = -149f))
    }

    @Test
    fun aCancelledGestureNeverDismisses() {
        assertFalse(SheetDrag.shouldDismiss(500f, 600f, 3000f, cancelled = true))
    }

    @Test
    fun upwardDragRubberBandsAndRoundTrips() {
        assertEquals(30f, SheetDrag.offsetFor(30f), 0f)
        assertEquals(-4f, SheetDrag.offsetFor(-20f), 0.0001f)
        assertEquals(-20f, SheetDrag.rawFor(SheetDrag.offsetFor(-20f)), 0.0001f)
        assertEquals(12f, SheetDrag.rawFor(12f), 0f)
    }

    @Test
    fun slopIsFourDp() {
        assertFalse(SheetDrag.passedSlop(3.9f))
        assertTrue(SheetDrag.passedSlop(-4f))
    }

    @Test
    fun scrimFadesWithTheDrag() {
        assertEquals(1f, SheetDrag.scrimFactor(-10f, 400f), 0f)
        assertEquals(0.5f, SheetDrag.scrimFactor(200f, 400f), 0.0001f)
        assertEquals(0f, SheetDrag.scrimFactor(800f, 400f), 0f)
    }
}
