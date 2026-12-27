package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CardFlexTest {
    private fun widths(room: Int, vararg items: FlexItem) = flexWidths(items.toList(), room).toList()

    private fun element(name: String, vararg props: Pair<String, CardValue>) = CardElement(name, mapOf(*props))

    @Test
    fun `equal boxes share the row`() {
        val box = FlexItem(basis = 0, least = 20, grow = 1f, shrinks = true)
        assertEquals(listOf(100, 100, 100), widths(300, box, box, box))
    }

    @Test
    fun `the widths of a row add up to it`() {
        val box = FlexItem(basis = 0, least = 0, grow = 1f, shrinks = true)
        assertEquals(100, widths(100, box, box, box).sum())
    }

    @Test
    fun `a box never goes under its longest word`() {
        val long = FlexItem(basis = 0, least = 180, grow = 1f, shrinks = true)
        val short = FlexItem(basis = 0, least = 20, grow = 1f, shrinks = true)
        assertEquals(listOf(180, 60, 60), widths(300, long, short, short))
    }

    @Test
    fun `text gives way and a button does not`() {
        val text = FlexItem(basis = 260, least = 40, shrinks = true)
        val button = FlexItem(basis = 90, least = 90)
        assertEquals(listOf(210, 90), widths(300, text, button))
    }

    @Test
    fun `a row whose words do not fit breaks into lines`() {
        val word = FlexItem(basis = 120, least = 120)
        assertEquals(listOf(0..1, 2..2), flexLines(List(3) { word }, room = 300, gap = 8, wraps = false))
    }

    @Test
    fun `a wrapping row breaks before it squeezes`() {
        val text = FlexItem(basis = 200, least = 40, shrinks = true)
        assertEquals(listOf(0..1), flexLines(listOf(text, text), room = 300, gap = 8, wraps = false))
        assertEquals(listOf(0..0, 1..1), flexLines(listOf(text, text), room = 300, gap = 8, wraps = true))
    }

    @Test
    fun `a grid gives up columns until its cells are wide enough`() {
        assertEquals(4, gridColumns(columns = 4, least = 60, gap = 8, room = 300))
        assertEquals(2, gridColumns(columns = 4, least = 100, gap = 8, room = 300))
        assertEquals(1, gridColumns(columns = 4, least = 280, gap = 8, room = 300))
    }

    @Test
    fun `a row holds a table that has to be measured first`() {
        val table = element("Table")
        assertFalse(knowsSize(element("Col", "children" to CardValue.Items(listOf(table)))))
        assertTrue(knowsSize(element("Col", "children" to CardValue.Items(listOf(element("Caption"))))))
        assertTrue(isWide(element("Col", "children" to CardValue.Items(listOf(table)))))
        assertFalse(isWide(element("Badge")))
    }
}
