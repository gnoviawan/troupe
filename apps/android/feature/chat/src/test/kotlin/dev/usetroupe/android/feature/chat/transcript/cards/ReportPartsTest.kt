package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardSlot
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Test

class ReportPartsTest {
    private fun words(text: String) = CardValue.Text(text)

    @Test
    fun `a number in brackets links the source it counts to`() {
        val sources = listOf(Source("One", "https://one.test/a"), Source("Two", ""))
        assertEquals("Fast [\\[1\\]](<https://one.test/a>).", cited("Fast [1].", sources))
        for (same in listOf("No address [2]", "No source [3]", "No number [x] [", "A link [1](https://b.test)", "[0]", "[99999999999]")) {
            assertEquals(same, cited(same, sources))
        }
    }

    @Test
    fun `one end of a range pushes the other along`() {
        assertEquals(listOf(6.0, 6.0), movedEnd(listOf(2.0, 4.0), end = 0, at = 6.0))
        assertEquals(listOf(1.0, 1.0), movedEnd(listOf(2.0, 4.0), end = 1, at = 1.0))
        assertEquals(listOf(3.0, 4.0), movedEnd(listOf(2.0, 4.0), end = 0, at = 3.0))
        assertEquals(listOf(5.0), movedEnd(listOf(2.0), end = 0, at = 5.0))
    }

    @Test
    fun `a second press takes a pick back`() {
        assertEquals(CardValue.Items(listOf(words("a"), words("b"))), toggled(listOf("a"), "b", many = true))
        assertEquals(CardValue.Items(listOf(words("a"))), toggled(listOf("a", "b"), "b", many = true))
        assertEquals(words("b"), toggled(listOf("a"), "b", many = false))
        assertEquals(CardValue.Null, toggled(listOf("a"), "a", many = false))
    }

    @Test
    fun `a cell of words is words and one that holds a tag is drawn`() {
        val tag = CardElement("Tag", mapOf("text" to words("New")))
        assertEquals(words("Hi"), cellOf(CardElement("TextContent", mapOf("text" to words("Hi")))))
        assertEquals(words("a, b"), cellOf(CardValue.Items(listOf(words("a"), words("b")))))
        assertEquals(listOf(words("a"), tag), (cellOf(CardValue.Items(listOf(words("a"), tag))) as CardElement).children)
    }

    @Test
    fun `an edited cell says what it was`() {
        fun fields(vararg of: Pair<String, CardValue>) = CardValue.Fields(mapOf(*of))
        val columns = listOf(fields("type" to words("text"), "header" to words("Name")), fields("type" to words("number"), "key" to words("left")))
        val rows = listOf(fields("id" to words("r1"), "values" to CardValue.Items(listOf(words("Nails"), words("5")))))
        val (name, left) = editedCells("t", columns, rows) { if (it == CardSlot.Own("t#r1.1")) CardValue.Num(50.0) else null }.single()
        assertEquals(false to true, name.changed to left.changed)
        assertEquals("r1, left" to "50 (was 5)", left.entry.label to left.entry.value)
    }

    @Test
    fun `a pressed card tells which one it was`() {
        val item = CardElement(
            "SnippetCardItem",
            mapOf(
                "id" to words("x"),
                "lhs" to CardElement("IconText", mapOf("title" to words("Sunny"))),
                "rhs" to CardElement("Text", mapOf("value" to words("31"))),
            ),
        )
        val told = mapOf("itemIndex" to CardValue.Num(0.0), "itemId" to words("x"), "itemTitle" to words("Sunny"), "itemValue" to words("31"))
        assertEquals(told, aboutTile(item, 0))
    }

    @Test
    fun `the main button of a dialog leaves the page its own`() {
        fun card(vararg children: CardElement) = CardElement("Card", mapOf("children" to CardValue.Items(children.toList())))
        val main = CardElement("Button", mapOf("variant" to words("primary")))
        fun filled(card: CardElement) = CardLimits(emptySet()).also { it.keep(card, depth = 1) }.filled
        assertEquals(2, filled(card(main, main)))
        assertEquals(1, filled(card(main, CardElement("Modal", mapOf("children" to CardValue.Items(listOf(main)))))))
    }
}
