package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardList
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class CardLimitsTest {
    private fun col(children: List<CardValue>) = CardElement("Col", mapOf("children" to CardValue.Items(children)))

    private fun caption(text: String) = CardElement("Caption", mapOf("text" to CardValue.Text(text)))

    private fun limits() = CardLimits(cardDrawings(CardList.Tool).keys)

    @Test
    fun `an ordinary card is drawn as it is`() {
        val card = col(listOf(caption("One"), caption("Two")))
        val limits = limits()
        assertSame(card, limits.keep(card, depth = 1))
        assertFalse(limits.cut)
    }

    @Test
    fun `a card draws 1500 components and leaves out the rest`() {
        val limits = limits()
        val kept = limits.keep(col(List(2000) { caption("$it") }), depth = 1)!!
        assertEquals(MAX_ELEMENTS - 1, kept.children.count { it is CardElement })
        assertTrue(limits.cut)
    }

    @Test
    fun `a card nests 24 deep and leaves out what is under that`() {
        val limits = limits()
        var card: CardValue = caption("Too deep")
        repeat(40) { card = col(listOf(card)) }
        var levels = 0
        var at: CardValue? = limits.keep(card as CardElement, depth = 1)
        while (at is CardElement) {
            levels++
            at = at.children.firstOrNull()
        }
        assertEquals(MAX_DEPTH, levels)
        assertTrue(limits.cut)
    }

    @Test
    fun `what is left out keeps the places of the others`() {
        var deep: CardValue = caption("Too deep")
        repeat(40) { deep = col(listOf(deep)) }
        val kept = limits().keep(col(listOf(deep, caption("Beside it"))), depth = 1)!!
        assertEquals(caption("Beside it"), kept.children[1])
    }

    @Test
    fun `fields go in the order they are drawn`() {
        assertEquals(listOf("0.1", "0.2", "0.2.1", "0.10"), listOf("0.10", "0.2.1", "0.1", "0.2").sortedWith(::comparePlaces))
    }
}
