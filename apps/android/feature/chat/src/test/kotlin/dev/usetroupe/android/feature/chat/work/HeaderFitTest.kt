package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Test

/** What a turn's header leaves out, in order, so that its time and a failure show whole. */
class HeaderFitTest {
    private fun fit(width: Int, optional: Boolean) = headerFit(width, time = 150, failure = 130, short = 90, trailing = 80, trailingOptional = optional)

    @Test
    fun everythingShowsWhereItFits() {
        assertEquals(HeaderFit(shortFailure = false, trailing = true), fit(360, optional = true))
        assertEquals(HeaderFit(shortFailure = false, trailing = true), fit(360, optional = false))
    }

    @Test
    fun noChangesGoesFirst() = assertEquals(HeaderFit(shortFailure = false, trailing = false), fit(359, optional = true))

    @Test
    fun thenTheFailuresShorten() = assertEquals(HeaderFit(shortFailure = true, trailing = false), fit(279, optional = true))

    @Test
    fun realCountsStayWhereTheShortWordsFitBesideThem() = assertEquals(HeaderFit(shortFailure = true, trailing = true), fit(320, optional = false))

    @Test
    fun aFailureComesBeforeTheCounts() {
        assertEquals(HeaderFit(shortFailure = false, trailing = false), fit(319, optional = false))
        assertEquals(HeaderFit(shortFailure = true, trailing = false), fit(279, optional = false))
    }

    @Test
    fun withoutRoomBesideTheTimeAFailureHasItsOwnLine() =
        assertEquals(HeaderFit(shortFailure = false, trailing = false, failureUnder = true), fit(239, optional = false))
}
