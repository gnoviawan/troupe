package dev.usetroupe.android.feature.projects.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The drawer's swipe-to-dismiss decision (`components/ui/use-sheet-gesture.ts:322-445`). */
class DrawerSwipeTest {
    @Test
    fun slopIsEightDpInAnyDirection() {
        assertFalse(DrawerSwipe.passedSlop(-7.9f, 0f))
        assertTrue(DrawerSwipe.passedSlop(-8f, 0f))
        assertTrue(DrawerSwipe.passedSlop(-5f, 6f))
        assertTrue(DrawerSwipe.passedSlop(0f, -9f))
    }

    @Test
    fun theAxisLocksOnlyWhenHorizontalMovementDominates() {
        assertTrue(DrawerSwipe.isHorizontalLock(-20f, 4f))
        assertFalse(DrawerSwipe.isHorizontalLock(-4f, 20f))
        assertFalse(DrawerSwipe.isHorizontalLock(-6f, 6f))
    }

    @Test
    fun aDrawerAtRestOnlyDragsLeftward() {
        assertTrue(DrawerSwipe.canStartAtRest(-12f))
        assertFalse(DrawerSwipe.canStartAtRest(12f))
    }

    @Test
    fun rightwardPullsRubberBandAtAFifthAndRoundTrip() {
        assertEquals(-40f, DrawerSwipe.offsetFor(-40f), 0f)
        assertEquals(8f, DrawerSwipe.offsetFor(40f), 0.001f)
        assertEquals(40f, DrawerSwipe.rawFor(8f), 0.001f)
        assertEquals(-40f, DrawerSwipe.rawFor(-40f), 0f)
    }

    @Test
    fun theDismissDistanceIsTheSmallerOf80dpAnd20Percent() {
        assertEquals(80f, DrawerSwipe.dismissDistance(412f), 0f)
        assertEquals(60f, DrawerSwipe.dismissDistance(300f), 0.001f)
    }

    @Test
    fun aSlowPullPastTheThresholdDismisses() {
        assertTrue(
            DrawerSwipe.shouldDismiss(
                offsetDp = -81f,
                widthDp = 412f,
                velocityDpPerMs = 0f,
                msSinceLastMove = 0,
            ),
        )
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = -79f,
                widthDp = 412f,
                velocityDpPerMs = 0f,
                msSinceLastMove = 0,
            ),
        )
        // A narrow panel dismisses at 20% of its width.
        assertTrue(
            DrawerSwipe.shouldDismiss(
                offsetDp = -61f,
                widthDp = 300f,
                velocityDpPerMs = 0f,
                msSinceLastMove = 0,
            ),
        )
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = -59f,
                widthDp = 300f,
                velocityDpPerMs = 0f,
                msSinceLastMove = 0,
            ),
        )
    }

    @Test
    fun aLeftwardFlickDismissesFromAnyLeftwardOffset() {
        assertTrue(
            DrawerSwipe.shouldDismiss(
                offsetDp = -6f,
                widthDp = 412f,
                velocityDpPerMs = -0.16f,
                msSinceLastMove = 16,
            ),
        )
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = -6f,
                widthDp = 412f,
                velocityDpPerMs = -0.14f,
                msSinceLastMove = 16,
            ),
        )
        // A rightward flick (rubber-banded) never dismisses.
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = 6f,
                widthDp = 412f,
                velocityDpPerMs = 1f,
                msSinceLastMove = 16,
            ),
        )
    }

    @Test
    fun aHoldBeforeReleaseIsNotAFlick() {
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = -6f,
                widthDp = 412f,
                velocityDpPerMs = -2f,
                msSinceLastMove = 101,
            ),
        )
        assertTrue(
            DrawerSwipe.shouldDismiss(
                offsetDp = -6f,
                widthDp = 412f,
                velocityDpPerMs = -2f,
                msSinceLastMove = 100,
            ),
        )
    }

    @Test
    fun aCancelledGestureNeverDismisses() {
        assertFalse(
            DrawerSwipe.shouldDismiss(
                offsetDp = -400f,
                widthDp = 412f,
                velocityDpPerMs = -3f,
                msSinceLastMove = 0,
                cancelled = true,
            ),
        )
    }

    @Test
    fun theScrimFadesAsThePanelLeaves() {
        assertEquals(1f, DrawerSwipe.scrimFactor(-0f, 412f), 0f)
        assertEquals(0.75f, DrawerSwipe.scrimFactor(-103f, 412f), 0.001f)
        assertEquals(0f, DrawerSwipe.scrimFactor(-412f, 412f), 0f)
        // A rightward pull never brightens past the scrim's own opacity.
        assertEquals(1f, DrawerSwipe.scrimFactor(30f, 412f), 0f)
    }
}
