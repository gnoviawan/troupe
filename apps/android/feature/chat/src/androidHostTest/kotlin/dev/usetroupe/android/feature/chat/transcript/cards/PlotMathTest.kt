package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The desktop's `plot_tests.rs` and `round_tests.rs`, and what a phone's width adds. */
class PlotMathTest {
    private val gap = Double.NaN

    private fun series(vararg values: Double, bar: Int = 0) = Series("", values.toList(), bar = bar)

    private fun spans(vararg ends: Pair<Double, Double>) = ends.map { (from, to) -> Span(from, to) }

    @Test
    fun `an axis ends on whole steps`() {
        assertEquals(listOf(0.0, 25.0, 50.0, 75.0, 100.0), Scale.over(listOf(3.0, 97.0), zero = true).ticks)
        assertEquals(listOf(-5.0, 0.0, 5.0, 10.0), Scale.over(listOf(-4.0, 7.0), zero = true).ticks)
        assertEquals("all zero still has an axis", listOf(0.0, 0.25, 0.5, 0.75, 1.0), Scale.over(listOf(0.0), zero = true).ticks)
        val near = Scale.over(listOf(1000.0, 1010.0), zero = false).ticks
        assertEquals("points need no zero", 1000.0 to 1010.0, near.first() to near.last())
        val one = Scale.over(listOf(1.8e9), zero = false).ticks
        assertTrue("one large number still has an axis: $one", one.first() < 1.8e9 && one.last() > 1.8e9)
        assertTrue("$one", one.zipWithNext().all { (a, b) -> a < b })
    }

    @Test
    fun `stacked values stand on each other and losses hang from zero`() {
        val found = layers(listOf(series(2.0, -1.0), series(3.0, -4.0), series(gap, 5.0)), places = 2, stacked = true)
        assertEquals(listOf(spans(0.0 to 2.0, 0.0 to -1.0), spans(2.0 to 5.0, -1.0 to -5.0)), found.take(2))
        assertEquals(Span(0.0, 5.0), found[2][1])
    }

    @Test
    fun `a missing value is a gap in its own series only`() {
        val found = layers(listOf(series(gap, 2.0), series(3.0, 3.0)), places = 2, stacked = true)
        assertTrue("$found", found[0][0].to.isNaN())
        assertEquals(Span(0.0, 2.0), found[0][1])
        assertEquals(spans(0.0 to 3.0, 2.0 to 5.0), found[1])
    }

    @Test
    fun `each group of a place stacks from zero`() {
        val found = layers(listOf(series(2.0), series(3.0), series(7.0, bar = 1)), places = 1, stacked = true)
        assertEquals(listOf(spans(0.0 to 2.0), spans(2.0 to 5.0), spans(0.0 to 7.0)), found)
    }

    @Test
    fun `a curve meets every value`() {
        val points = listOf(Offset(0f, 0f), Offset(10f, 8f))
        assertEquals(points, Curve.Straight.through(points))
        assertEquals(listOf(Offset(0f, 0f), Offset(5f, 0f), Offset(5f, 8f), Offset(10f, 8f)), Curve.Steps.through(points))
        val smooth = Curve.Smooth.through(points)
        assertEquals(listOf(points.first(), Offset(5f, 4f), points.last()), listOf(smooth.first(), smooth[smooth.size / 2], smooth.last()))
        assertTrue("never past the values: $smooth", smooth.zipWithNext().all { (a, b) -> a.y <= b.y })
    }

    @Test
    fun `slices fill a turn and half a pie fills half of one`() {
        assertEquals(spans(0.0 to 0.25, 0.25 to 1.0), sliceTurns(listOf(1.0, 3.0), half = false, gap = 0f))
        assertEquals(spans(-0.25 to 0.0, 0.0 to 0.25), sliceTurns(listOf(1.0, 1.0), half = true, gap = 0f))
        assertEquals("one slice is a whole ring", spans(0.0 to 1.0), sliceTurns(listOf(5.0), half = false, gap = 0.1f))
        assertTrue("a sliver still shows", sliceTurns(listOf(0.001, 5.0), half = false, gap = 0.1f)[0].let { it.to > it.from })
    }

    @Test
    fun `names go on two lines and then are left out before they touch`() {
        assertEquals(NameSteps(1, wraps = false), nameSteps(5, band = 60f, widest = 40f, word = 40f, gap = 8f))
        assertEquals(NameSteps(1, wraps = true), nameSteps(3, band = 80f, widest = 110f, word = 60f, gap = 8f))
        val few = nameSteps(12, band = 25f, widest = 60f, word = 60f, gap = 8f)
        assertTrue("$few", few.every * 25f - 8f >= 60f && !few.wraps)
    }

    @Test
    fun `no name is broken inside a word that has room somewhere`() {
        // A phone's plot, from three places to a month of days, from a small word to one of the largest text.
        for (count in listOf(3, 6, 14, 31)) for (word in listOf(40f, 78f, 112f)) for (widest in listOf(word, word * 2.5f)) {
            val steps = nameSteps(count, band = 240f / count, widest, word, gap = 8f)
            assertTrue("$count places, $word in $widest: $steps", steps.every * 240f / count - 8f >= word)
            assertTrue("one line holds the whole name", steps.wraps || steps.every * 240f / count - 8f >= widest)
        }
    }

    @Test
    fun `the last name of an axis moves inside it rather than go`() {
        // Five days and three requests on a small phone at the largest text.
        assertEquals(listOf(0, 2, 4), namedPlaces(5, band = 51f, wide = 62f, every = 2, gap = 8f, from = -40f, to = 255f))
        assertEquals(255f - 62f, nameLeft(4, band = 51f, wide = 62f, from = -40f, to = 255f), 0.01f)
        assertEquals(listOf(0, 2), namedPlaces(3, band = 79f, wide = 97f, every = 2, gap = 8f, from = -58f, to = 237f))
    }

    @Test
    fun `the names that stay never touch`() {
        for (count in listOf(5, 6, 14, 31)) for (wide in listOf(40f, 78f, 112f)) {
            val band = 240f / count
            val every = nameSteps(count, band, wide, wide, gap = 8f).every
            val lefts = namedPlaces(count, band, wide, every, gap = 8f, from = -30f, to = 240f).map { nameLeft(it, band, wide, from = -30f, to = 240f) }
            assertTrue("$count names of $wide: $lefts", lefts.isNotEmpty() && lefts.zipWithNext().all { (a, b) -> a + wide + 8f <= b + 0.01f })
        }
    }

    @Test
    fun `a radar is as large as the names beside it let it be`() {
        val names = listOf(300f, 100f, 300f, 60f)
        assertEquals("over and under it a name has the whole width", 300f / 2 - 100f - 14f, spokeReach(300f, names, gap = 14f), 0.01f)
    }

    @Test
    fun `numbers under an axis that would touch are left out from zero on`() {
        val wide = List(6) { it * 40f - 25f..it * 40f + 25f }
        assertEquals(2, tickStep(wide, anchor = 0, gap = 8f))
        val narrow = List(6) { it * 40f - 10f..it * 40f + 10f }
        assertEquals(1, tickStep(narrow, anchor = 0, gap = 8f))
    }

    @Test
    fun `the first spoke points up and the next goes clockwise`() {
        fun near(a: Offset, b: Offset) = (a - b).getDistance() < 0.01f
        assertTrue(near(onSpoke(0, 4, 10f), Offset(0f, -10f)))
        assertTrue(near(onSpoke(1, 4, 10f), Offset(10f, 0f)))
    }

    @Test
    fun `the names around a radar never lie on each other`() {
        // From the shortest radar to the most spokes, and from small words to a phone's largest text.
        for (count in 3..12) for (tall in listOf(18f, 36f, 72f)) for (wide in listOf(30f, 88f)) {
            val names = spokeNames(List(count) { Size(wide, tall) }, reach = 80f, gap = 4f)
            names.forEachIndexed { a, one ->
                names.drop(a + 1).forEachIndexed { b, other ->
                    val across = minOf(one.right, other.right) - maxOf(one.left, other.left)
                    val down = minOf(one.bottom, other.bottom) - maxOf(one.top, other.top)
                    assertFalse("$count spokes of $wide by $tall: $a on ${a + b + 1}", across > 0.01f && down > 0.01f)
                }
            }
        }
    }
}
