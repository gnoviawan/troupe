package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Test

/** What a turn's header leaves out, in order, so that its time shows whole. */
class HeaderFitTest {
    private fun fit(width: Int, optional: Boolean) = headerFit(width, time = 150, failure = 130, trailing = 80, trailingOptional = optional)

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
    fun realCountsStay() = assertEquals(HeaderFit(shortFailure = true, trailing = true), fit(359, optional = false))
}
