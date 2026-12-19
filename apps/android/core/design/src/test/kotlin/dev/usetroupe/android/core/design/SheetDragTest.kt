package dev.usetroupe.android.core.design

import dev.usetroupe.android.core.design.sheet.SheetDrag
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The drag-to-dismiss decision of the phone sheet (`ui/use-sheet-gesture.ts`). */
class SheetDragTest {
    @Test
    fun distanceThresholdIsTheSmallerOf64dpAnd15Percent() {
        assertEquals(64f, SheetDrag.dismissDistance(600f), 0f)
        assertEquals(30f, SheetDrag.dismissDistance(200f), 0.001f)
    }

    @Test
    fun aSlowPullPastTheThresholdDismisses() {
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 65f, sheetHeightDp = 600f, velocityDpPerMs = 0f, msSinceLastMove = 0))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 63f, sheetHeightDp = 600f, velocityDpPerMs = 0f, msSinceLastMove = 0))
        // A short sheet dismisses at 15% of its height.
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 31f, sheetHeightDp = 200f, velocityDpPerMs = 0f, msSinceLastMove = 0))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 29f, sheetHeightDp = 200f, velocityDpPerMs = 0f, msSinceLastMove = 0))
    }

    @Test
    fun aDownwardFlickDismissesFromAnyPositiveOffset() {
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerMs = 0.12f, msSinceLastMove = 16))
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerMs = 0.10f, msSinceLastMove = 16))
        // Flicking while pulled up (rubber band) never dismisses.
        assertFalse(SheetDrag.shouldDismiss(offsetDp = -4f, sheetHeightDp = 600f, velocityDpPerMs = 1f, msSinceLastMove = 16))
    }

    @Test
    fun aHoldBeforeReleaseIsNotAFlick() {
        assertFalse(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerMs = 2f, msSinceLastMove = 101))
        assertTrue(SheetDrag.shouldDismiss(offsetDp = 5f, sheetHeightDp = 600f, velocityDpPerMs = 2f, msSinceLastMove = 100))
    }

    @Test
    fun aCancelledGestureNeverDismisses() {
        assertFalse(SheetDrag.shouldDismiss(500f, 600f, 3f, 0, cancelled = true))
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
